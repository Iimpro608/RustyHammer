//! Context menus, the bar beside the selection, "where on the map", the command palette, the keys
//! sheet, history and saved variants, problems and statistics.

use std::collections::HashMap;
use std::time::Instant;

use bevy::prelude::*;
use bevy_egui::egui::{self, Color32, Rect, Sense, vec2};

use super::theme::{self, ACCENT, ACCENT_BG, SURFACE, SURFACE_HI, TEXT, TEXT_DIM, TEXT_FAINT, WARN};
use super::{Tab, Tool, UiState, browser, keycap, ortho};
use crate::actions::{Action, Actions};
use crate::assets::Lib;
use crate::catalog::Catalog;
use crate::cmds::{self, Cmd};
use crate::editor::{self, Editor, Ents, History, Selection, ViewState};
use crate::icons::{self, Icon, IconSet};
use crate::scene::{self, to_source};
use crate::settings::Settings;
use crate::work::{self, Finder, Problems, Trouble};
use crate::{MainCam, Places};

pub enum CtxTarget {
    Things,
    /// A brush of the selected structure.
    Structure,
    Ground(Vec3),
}

pub struct CtxMenu {
    pub at: egui::Pos2,
    pub target: CtxTarget,
    /// Everything under the right click, front first.
    pub here: Vec<u64>,
    /// The part of a thing built by a recipe under the click (a road's surface or edge): its record, the part,
    /// and the part in words. Its material is the recipe's, so the menu repaints that part only.
    pub part: Option<(u64, &'static str, String)>,
    /// A side of a house part under the click: the part's entity, its card slot and the slot in words.
    pub house: Option<(u64, &'static str, &'static str)>,
    /// The map's own ground is under the click: the menu offers it as a thing.
    pub ground: bool,
    /// Shown for the first time this frame: the release of the right button that opened it is not a click
    /// elsewhere, even though the menu has no size yet.
    pub fresh: bool,
}

#[derive(Default)]
pub struct Palette {
    pub query: String,
    pub cur: usize,
    pub fresh: bool,
    pub models: (String, Vec<String>),
}

/// Right button down: where, how far the mouse went since (raw counts and cursor pixels), when.
pub struct RightPress {
    pub at: Vec2,
    pub raw: f32,
    pub px: f32,
    pub t: Instant,
    /// Frames seen since the press.
    pub frames: u32,
}

#[derive(Default)]
pub struct ExtraUi {
    /// Commands asked for this frame by keys, buttons and menus.
    pub cmds: Vec<Cmd>,
    pub palette: Option<Palette>,
    pub keys_open: bool,
    /// The key list of «Настройки»: a row waiting for its new key, a question about a taken one.
    pub bind: super::keybind::BindUi,
    pub stats_open: bool,
    pub stats_tab: usize,
    pub stats_by_name: bool,
    pub stats: Option<work::Stats>,
    pub problems_open: bool,
    pub history_open: bool,
    pub variant_name: String,
    pub variant_focus: bool,
    pub variants: Vec<work::VariantInfo>,
    pub bookmarks: Vec<work::Bookmark>,
    /// Frames until bookmarks and variants are read again (an action that changes them runs first).
    pub refresh_in: u8,
    /// A right click without dragging, in window pixels: the menu opens there.
    pub ctx_req: Option<Vec2>,
    pub ctx: Option<CtxMenu>,
    /// The exact things the «delete many» question is about.
    pub confirm_delete: Option<Vec<u64>>,
    /// Where the big parts of the window are.
    pub marks: HashMap<&'static str, Rect>,
    pub rpress: Option<RightPress>,
    pub ortho: ortho::Views,
    /// Turn and size of the next placed copy when placement varies.
    pub jitter: (f32, f32),
    pub finder_sig: (usize, u64),
    pub finder_sites: Vec<(String, usize)>,
    pub scan_seen: Option<(u64, Instant)>,
    pub light_edit: Option<(u64, [u8; 3])>,
    /// Brushes selected last frame, to open the card when a brush selection starts.
    pub brush_seen: usize,
    /// The list under the «Скрыто» chip, outlines of hidden things, the last hide step seen and its plate.
    pub hidden_list: bool,
    pub ghost_hidden: bool,
    pub hide_seen: u64,
    pub hide_plate: Option<(u64, std::time::Instant)>,
    /// Widgets marked last frame, for the control port.
    pub rects: Vec<theme::Mark>,
    /// Key caps drawn last frame by the mark of their button, and the keys of menu rows.
    pub key_caps: Vec<(String, String)>,
    pub menu_keys: Vec<(String, String)>,
    /// The problem whose fix is under the mouse, previewed in the 3D view.
    pub problem_hover: Option<(u64, Trouble)>,
    /// What the view switches on the top bar showed this frame, for the `ui` report.
    pub viewbar: serde_json::Value,
}

// ------------------------------------------------------------------------------------------ commands

/// Commands the interface carries out itself; false sends it on to [`cmds::to_action`].
pub fn ui_command(world: &mut World, c: Cmd) -> bool {
    let was_faces = world.get_resource::<UiState>().is_some_and(|u| u.tool == Tool::Faces);
    let sel_ids: Vec<u64> = world.resource::<Selection>().ids.iter().copied().collect();
    let sel_n = sel_ids.len();
    if let Some(what) = crate::collab::client::unshared_cmd(c) {
        super::modebar::say(world, crate::collab::client::not_shared_text(what), None);
        return true;
    }
    let opt = match c {
        Cmd::OptHidden => Some("hidden"),
        Cmd::OptOverlap => Some("overlap"),
        Cmd::OptDetail => Some("detail"),
        Cmd::OptPortal => Some("portal"),
        Cmd::OptFade => Some("fade"),
        _ => None,
    };
    if c == Cmd::Cordon {
        if world.resource::<ViewState>().mode == crate::modes::Mode::Opt {
            world.resource_mut::<UiState>().tab = Tab::Opt;
        }
        world.resource_mut::<UiState>().tool = Tool::Select;
        if was_faces {
            crate::faces::leave(world);
        }
        world.resource_mut::<Actions>().push(crate::actions::Action::Cordon(crate::cordon::CordonReq { op: "edit".into(), on: Some(true), ..Default::default() }));
        return true;
    }
    if let Some(key) = opt {
        // the tools live in the «Оптимизация» panel: it opens on the tool, which looks at once
        if world.resource::<ViewState>().mode == crate::modes::Mode::Opt {
            world.resource_mut::<UiState>().tab = Tab::Opt;
        }
        crate::opt::summary::go(&mut world.resource_mut::<Actions>(), key);
        return true;
    }
    {
        let Some(mut u) = world.get_resource_mut::<UiState>() else { return false };
        match c {
        Cmd::ToolSelect => u.tool = Tool::Select,
        Cmd::ToolMove => u.tool = Tool::Move,
        Cmd::ToolRotate => u.tool = Tool::Rotate,
        Cmd::ToolLight => u.tool = Tool::Light,
        Cmd::ToolThing => u.tool = Tool::Thing,
        Cmd::ToolErase => u.tool = Tool::Erase,
        Cmd::ToolMeasure => u.tool = Tool::Measure,
        Cmd::ToolFigure => u.tool = Tool::Figure,
        Cmd::ToolFaces => u.tool = Tool::Faces,
        Cmd::ToolTerrain => {
            u.tool = Tool::Terrain;
            if let Some(m) = u.tg.mode_req.take() {
                super::toolgroups::apply_mode(&mut u, m);
            }
        }
        Cmd::ToolBuild => {
            u.tool = Tool::Build;
            let kind = u.tg.mode_req.take().and_then(crate::build::Kind::from_code);
            drop(u);
            if let Some(kind) = kind {
                world.resource_mut::<crate::build::BuildUi>().set_kind(kind);
            }
        }
        Cmd::ToolBlock => u.tool = Tool::Block,
        Cmd::ToolVertex => u.tool = Tool::Vertex,
        Cmd::ToolClip => u.tool = Tool::Clip,
        Cmd::ToolBevel => u.tool = Tool::Bevel,
        Cmd::ToolHole => {
            u.tg.mode_req = None;
            u.shape.take(true);
            u.tool = Tool::ShapeCut;
        }
        Cmd::ToolCutout => u.tool = Tool::Cutout,
        Cmd::ToolModelCut => u.tool = Tool::ModelCut,
        Cmd::ToolCut => {
            let last = u.cut_kind;
            drop(u);
            let k = super::cutpick::pick(last, world.get_resource::<crate::lessons::Lessons>().map_or(&[][..], |l| l.pointing()));
            world.resource_mut::<UiState>().tg.mode_req = k.mode;
            return ui_command(world, k.cmd);
        }
        Cmd::ToolShapeCut => {
            u.tg.mode_req = None;
            u.shape.take(false);
            u.tool = Tool::ShapeCut;
        }
        Cmd::ToolLadder => u.tool = Tool::Ladder,
        Cmd::ToolDecal => u.tool = Tool::Decal,
        Cmd::ToolScatter | Cmd::ToolPlace | Cmd::ToolFoliage => {
            if c == Cmd::ToolScatter {
                u.tool = Tool::Scatter;
            } else if c == Cmd::ToolFoliage {
                u.tool = Tool::Foliage;
            } else if !matches!(u.tool, Tool::Place(_)) {
                // the next catalogue click picks the model to place; a brush left on would take it instead
                u.tool = Tool::Place(String::new());
            }
            u.tab = Tab::Browser;
            u.browser.source = browser::Source::Catalog;
        }
        Cmd::Delete if sel_n > 50 => u.extra.confirm_delete = Some(sel_ids),
        Cmd::Replace => {
            u.browser.replace_for = true;
            u.tab = Tab::Browser;
            u.browser.source = browser::Source::Catalog;
        }
        Cmd::Props => u.tab = Tab::Props,
        Cmd::Settings => u.settings_open = !u.settings_open,
        Cmd::Help => u.help = !u.help,
        Cmd::Keys => u.extra.keys_open = !u.extra.keys_open,
        Cmd::Palette => u.extra.palette = Some(Palette { fresh: true, ..Default::default() }),
        Cmd::Stats => {
            u.extra.stats_open = !u.extra.stats_open;
            u.extra.stats = None;
        }
        Cmd::Heavy => crate::opt::open_window(),
        Cmd::Limits => crate::limits::open_window(),
        Cmd::Problems => u.extra.problems_open = !u.extra.problems_open,
        Cmd::History => {
            u.extra.history_open = !u.extra.history_open;
            u.extra.refresh_in = 1;
        }
        Cmd::Checkpoint => {
            u.extra.history_open = true;
            u.extra.variant_focus = true;
            u.extra.refresh_in = 1;
        }
        Cmd::Search => {
            u.tab = Tab::Browser;
            u.browser.focus_search = true;
        }
        Cmd::Tour => {
            drop(u);
            let mut l = world.resource_mut::<crate::lessons::Lessons>();
            l.picker = true;
            l.ended = None;
        }
        Cmd::GroupThings => u.tg.req = Some(super::toolgroups::Group::Things),
        Cmd::GroupBuild => u.tg.req = Some(super::toolgroups::Group::Build),
        Cmd::GroupGround => u.tg.req = Some(super::toolgroups::Group::Ground),
        Cmd::GroupLight => u.tg.req = Some(super::toolgroups::Group::Light),
        Cmd::GroupGame if super::toolgroups::of(super::toolgroups::Group::Game).next().is_some() => u.tg.req = Some(super::toolgroups::Group::Game),
        Cmd::GroupGame => {}
        Cmd::WorldPanel => {
            u.tab = if u.tab != super::Tab::World { super::Tab::World } else { super::Tab::Props };
        }
        Cmd::SkyPick => {
            u.tab = super::Tab::World;
            drop(u);
            if let Some(mut w) = world.get_resource_mut::<crate::world::WorldUi>() {
                w.sky_pick = true;
                w.sky_scroll = true;
            }
        }
        Cmd::ViewTop => u.extra.ortho.toggle(ortho::Axis::Top),
        Cmd::ViewFront => u.extra.ortho.toggle(ortho::Axis::Front),
        Cmd::ViewSide => u.extra.ortho.toggle(ortho::Axis::Side),
        Cmd::TerrainImage => {
            drop(u);
            let mut h = world.resource_mut::<crate::heightmap::HeightmapState>();
            h.open = true;
            h.made = false;
            h.note = None;
        }
        Cmd::TerrainNew => {
            drop(u);
            world.resource_mut::<Actions>().push(crate::actions::Action::Disp(crate::disp_make::DispReq { op: "draw".into(), on: Some(true), ..Default::default() }));
        }
        Cmd::WaterPoints | Cmd::FlatPoints | Cmd::FencePoints | Cmd::RoadPoints => {
            let what = match c {
                Cmd::WaterPoints => crate::shape::What::Water,
                Cmd::FlatPoints => crate::shape::What::Flat,
                Cmd::RoadPoints => crate::shape::What::Road,
                _ => crate::shape::What::Fence,
            };
            // a brush left in hand keeps its own panel on the right, and the new road's or river's card never
            // shows; the group reopens with its last tool, so «Красить» is often still held here
            if matches!(u.tool, Tool::Terrain | Tool::Foliage | Tool::Scatter | Tool::Erase) {
                u.tool = Tool::Select;
            }
            drop(u);
            world.resource_mut::<Actions>().push(crate::actions::Action::Shape(crate::shape::ShapeReq { op: "arm".into(), what: Some(what), ..Default::default() }));
        }
        Cmd::WaterCreate => {
            drop(u);
            world.resource_mut::<Actions>().push(crate::actions::Action::Water(crate::water::WaterReq { op: "draw".into(), on: Some(true), ..Default::default() }));
        }
        Cmd::TerrainView => {
            drop(u);
            let mut v = world.resource_mut::<crate::terrain::TerrainView>();
            v.on = !v.on;
        }
        Cmd::Legend => {
            drop(u);
            let mut s = world.resource_mut::<Settings>();
            s.legend = !s.legend;
        }
        Cmd::GroundGrid => {
            drop(u);
            let mut s = world.resource_mut::<Settings>();
            s.ground_grid = !s.ground_grid;
        }
        Cmd::Markers => {
            drop(u);
            let mut s = world.resource_mut::<Settings>();
            s.markers = !s.markers;
        }
        Cmd::Daylight => {
            drop(u);
            crate::daylight::toggle(world);
        }
        Cmd::CatalogBig => {
            u.tab = Tab::Browser;
            u.browser.source = browser::Source::Catalog;
            u.browser.big = !u.browser.big;
        }
        _ => return false,
        }
    }
    if was_faces && world.get_resource::<UiState>().is_some_and(|u| u.tool != Tool::Faces) {
        crate::faces::leave(world);
    }
    true
}

/// Runs the frame's commands, opens a requested context menu and keeps the caches of the windows fresh.
pub fn run_cmds(world: &mut World) {
    if world.get_resource::<UiState>().is_none() {
        return;
    }
    let list = std::mem::take(&mut world.resource_mut::<UiState>().extra.cmds);
    for c in list {
        if crate::collab::client::viewer_cmd(world, c) {
            crate::collab::client::viewer_refusal(world);
            continue;
        }
        let (ready, sel, props) = cmds::counts_for(world, c);
        if !cmds::enabled(c, ready, sel, props) {
            let need = match cmds::def(c).need {
                cmds::Need::Sel => "сначала выберите вещь",
                cmds::Need::SelProp => "сначала выберите модель",
                _ => "карта ещё грузится",
            };
            let msg = format!("{}: {need}", cmds::def(c).label);
            world.resource_mut::<Actions>().last_ui = Some(msg.clone());
            // the same refusal twice in a row shows again
            world.resource_mut::<UiState>().toast = Some((msg, Instant::now()));
            continue;
        }
        if matches!(c, cmds::Cmd::Night | cmds::Cmd::Sky) && world.resource::<crate::env::EnvState>().game {
            // the key does nothing here: say so where the person looks, not only in the log
            let msg = format!("{}: {}", cmds::def(c).label, crate::env::GAME_LOCK);
            world.resource_mut::<Actions>().last_ui = Some(msg.clone());
            world.resource_mut::<UiState>().toast = Some((msg, Instant::now()));
            continue;
        }
        if crate::groundsel::command(world, c) || ui_command(world, c) {
            continue;
        }
        if let Some(a) = cmds::to_action(world, c) {
            world.resource_mut::<Actions>().push(a);
        }
    }
    let ready = world.resource::<crate::Loaded>().done && world.get_resource::<Editor>().is_some();
    if !ready {
        return;
    }
    if let Some(p) = world.resource_mut::<UiState>().extra.ctx_req.take() {
        open_ctx(world, p);
    }
    super::things::refresh(world);
    let rev = world.resource::<Editor>().revision;
    // bookmarks and variants, a few frames after something may have changed them
    let r = world.resource::<UiState>().extra.refresh_in;
    if r > 0 {
        if r == 1 {
            let b = work::bookmarks(world);
            let v = work::variants(world);
            let mut u = world.resource_mut::<UiState>();
            u.extra.bookmarks = b;
            u.extra.variants = v;
        }
        world.resource_mut::<UiState>().extra.refresh_in = r - 1;
    }
    let (stats_open, stale) = {
        let u = world.resource::<UiState>();
        (u.extra.stats_open, u.extra.stats.as_ref().is_none_or(|s| s.rev != rev))
    };
    if stats_open && stale {
        let s = work::stats(world);
        world.resource_mut::<UiState>().extra.stats = Some(s);
    }
    // the finder's sites
    let sig = {
        let f = world.resource::<Finder>();
        (f.ids.len(), f.ids.first().copied().unwrap_or(0) ^ f.ids.last().copied().unwrap_or(0))
    };
    if world.resource::<UiState>().extra.finder_sig != sig {
        let ids = world.resource::<Finder>().ids.clone();
        let sites = work::site_counts(world, &ids);
        let mut u = world.resource_mut::<UiState>();
        u.extra.finder_sig = sig;
        u.extra.finder_sites = sites;
    }
    // problems follow the edits, once the edits pause
    let want = world.resource::<UiState>().extra.problems_open || world.resource::<Settings>().problem_marks;
    let at = world.resource::<Problems>().at_rev;
    let loaded_for = world.resource::<crate::Loaded>().at.map(|t| t.elapsed().as_secs_f32()).unwrap_or(0.0);
    if want && at != Some(rev) && loaded_for > 2.0 {
        let seen = world.resource::<UiState>().extra.scan_seen;
        match seen {
            Some((r, t)) if r == rev => {
                if t.elapsed().as_secs_f32() > 0.8 {
                    let _ = work::scan(world);
                }
            }
            _ => world.resource_mut::<UiState>().extra.scan_seen = Some((rev, Instant::now())),
        }
    }
}

fn open_ctx(world: &mut World, p: Vec2) {
    let ray = {
        let mut q = world.query_filtered::<(&Camera, &GlobalTransform), With<MainCam>>();
        let Ok((cam, gt)) = q.single(world) else { return };
        let Ok(r) = cam.viewport_to_world(gt, p) else { return };
        r
    };
    let hit = editor::cast(world, ray.origin, *ray.direction, &std::collections::HashSet::new(), true);
    let here = super::overlay::candidates(world, p, Some(ray));
    let zoom = world.resource::<UiState>().zoom;
    let at = egui::pos2(p.x / zoom, p.y / zoom);
    let hit_t = hit.as_ref().map(|h| h.t);
    let house = match &hit {
        Some(h) if h.id.is_none() => house_side(world, ray.origin, *ray.direction, h.t),
        _ => None,
    };
    let target = match hit {
        Some(h) if h.id.is_some() => {
            let id = h.id.unwrap();
            if !world.resource::<Selection>().ids.contains(&id) {
                let ids = world.resource::<crate::tools::Groups>().expand(&[id]);
                world.resource_mut::<Selection>().ids = ids.into_iter().collect();
            }
            CtxTarget::Things
        }
        Some(h) if selected_brush_at(world, ray.origin, *ray.direction, h.t).is_some() => CtxTarget::Structure,
        Some(_) if house.is_some() => CtxTarget::Structure,
        Some(h) => CtxTarget::Ground(ray.origin + *ray.direction * h.t),
        None => return,
    };
    let part = match (&target, hit_t) {
        (CtxTarget::Structure, Some(t)) => selected_brush_at(world, ray.origin, *ray.direction, t).and_then(|id| {
            let ed = world.resource::<editor::Editor>();
            // a band's material is set in the road's card, row by row
            crate::shape::road_part(ed, id).filter(|(_, part)| *part != "band").map(|(rec, part)| (rec, part, crate::shape::part_words(ed, rec, part)))
        }),
        _ => None,
    };
    let ground = match (&target, hit_t) {
        (CtxTarget::Ground(_), Some(t)) => crate::groundsel::hit(world, ray.origin, *ray.direction).is_some_and(|(_, g)| (g as f32 - t).abs() < 8.0),
        _ => false,
    };
    world.resource_mut::<UiState>().extra.ctx = Some(CtxMenu { at, target, here, part, house, ground, fresh: true });
}

/// The house part side the ray meets no farther than the world hit at `t`; an unselected part is selected,
/// as a right click on a thing selects it.
fn house_side(world: &mut World, o: Vec3, d: Vec3, t: f32) -> Option<(u64, &'static str, &'static str)> {
    crate::build::refresh(world);
    let (os, ds) = (to_source(o), to_source(d));
    let (os, ds) = ([os[0] as f64, os[1] as f64, os[2] as f64], [ds[0] as f64, ds[1] as f64, ds[2] as f64]);
    let b = world.get_resource::<crate::brushes::Brushes>()?;
    let (id, bt) = b.ray(os, ds, &std::collections::HashSet::new(), false)?;
    if bt > t as f64 + 1.0 {
        return None;
    }
    let n = b.entry_normal(id, os, ds)?;
    let g = &b.info.get(&id)?.geo;
    let at = [(g.lo[0] + g.hi[0]) / 2.0, (g.lo[1] + g.hi[1]) / 2.0, (g.lo[2] + g.hi[2]) / 2.0];
    let bs = brush_side(world.resource::<editor::Editor>().doc.solid(id)?, n, at);
    let parts = &world.resource::<crate::build::BuiltCache>().parts;
    let side = crate::build::edit::face_slot(parts, id, n, &bs)?;
    let solids: Vec<u64> = parts.iter().find(|f| f.ent == side.0).map(|f| f.solids.clone()).unwrap_or_default();
    let mut sel = world.resource_mut::<crate::brushes::BrushSel>();
    if !sel.ids.contains(&id) {
        sel.ids = solids.into_iter().collect();
        sel.seed = Some(id);
        sel.reach = None;
    }
    Some(side)
}

/// The material of the side of brush `text` facing `n`, every side's material, and the brush's middle `at`.
fn brush_side(text: &str, n: [f64; 3], at: [f64; 3]) -> crate::build::edit::BrushSide {
    let mut best = (f64::MIN, String::new());
    let mut all = Vec::new();
    for side in crate::brushedit::side_kvs(text) {
        let get = |k: &str| side.iter().find(|(kk, _)| kk.eq_ignore_ascii_case(k)).map(|(_, v)| v.as_str()).unwrap_or("");
        let p = crate::brushedit::plane_points(get("plane"));
        let mat = get("material").to_ascii_uppercase();
        if p.len() == 3 {
            // the same outward normal as the brush's planes
            let (a, b) = ([p[2][0] - p[0][0], p[2][1] - p[0][1], p[2][2] - p[0][2]], [p[1][0] - p[0][0], p[1][1] - p[0][1], p[1][2] - p[0][2]]);
            let c = [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
            let l = (c[0] * c[0] + c[1] * c[1] + c[2] * c[2]).sqrt().max(1e-12);
            let d = (c[0] * n[0] + c[1] * n[1] + c[2] * n[2]) / l;
            if d > best.0 {
                best = (d, mat.clone());
            }
        }
        all.push(mat);
    }
    crate::build::edit::BrushSide { mat: best.1, all, at }
}

/// The selected brush the ray meets no farther than the world hit at `t`.
fn selected_brush_at(world: &World, o: Vec3, d: Vec3, t: f32) -> Option<u64> {
    let sel = world.get_resource::<crate::brushes::BrushSel>()?;
    if sel.ids.is_empty() {
        return None;
    }
    let b = world.get_resource::<crate::brushes::Brushes>()?;
    let (os, ds) = (to_source(o), to_source(d));
    let hit = b.ray([os[0] as f64, os[1] as f64, os[2] as f64], [ds[0] as f64, ds[1] as f64, ds[2] as f64], &std::collections::HashSet::new(), false);
    hit.filter(|(id, bt)| sel.ids.contains(id) && *bt <= t as f64 + 1.0).map(|(id, _)| id)
}

// ------------------------------------------------------------------------------------------ menus

const MENU_W: f32 = 290.0;

fn item(ui: &mut egui::Ui, set: &IconSet, icon: Option<Icon>, label: &str, keys: &str, enabled: bool) -> bool {
    keycap::note_menu(ui.ctx(), format!("ctx:{label}"), keys);
    let col = if enabled { TEXT } else { TEXT_FAINT };
    let text = ui.painter().layout_no_wrap(label.to_string(), egui::FontId::proportional(13.0), col);
    let keys = (!keys.is_empty()).then(|| ui.painter().layout_no_wrap(keys.to_string(), egui::FontId::proportional(11.5), TEXT_FAINT));
    // a long name pushes the menu wider instead of running under its keys
    let need = 30.0 + text.size().x + keys.as_ref().map_or(0.0, |k| 18.0 + k.size().x) + 8.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(MENU_W.max(need).max(ui.available_width()), 24.0), if enabled { Sense::click() } else { Sense::hover() });
    theme::mark(ui.ctx(), format!("ctx:{label}"), rect);
    let p = ui.painter();
    if resp.hovered() && enabled {
        p.rect_filled(rect, 3, SURFACE_HI);
    }
    if let Some(i) = icon {
        icons::paint(p, Rect::from_center_size(rect.left_center() + vec2(13.0, 0.0), vec2(15.0, 15.0)), i, if enabled { TEXT_DIM } else { TEXT_FAINT }, set);
    }
    p.galley(rect.left_center() + vec2(30.0, -text.size().y / 2.0), text, col);
    if let Some(k) = keys {
        p.galley(rect.right_center() - vec2(8.0 + k.size().x, k.size().y / 2.0), k, TEXT_FAINT);
    }
    resp.clicked()
}

fn cmd_item(ui: &mut egui::Ui, set: &IconSet, c: Cmd, enabled: bool, out: &mut Vec<Cmd>) -> bool {
    let d = cmds::def(c);
    let hit = item(ui, set, Some(d.icon), d.label, &keycap::menu(c), enabled);
    if hit {
        out.push(c);
    }
    hit
}

pub struct Cx<'a> {
    pub actions: &'a mut Actions,
    pub ed: &'a Editor,
    pub sel: &'a Selection,
    pub ents: &'a Ents,
    pub view: &'a ViewState,
    pub hist: &'a History,
    pub lib: Option<&'a Lib>,
    pub cat: Option<&'a Catalog>,
    pub settings: &'a mut Settings,
    pub finder: &'a Finder,
    pub problems: &'a Problems,
    pub places: &'a Places,
    pub clip: bool,
    pub groups: &'a crate::tools::Groups,
    pub brush: Option<&'a crate::brushes::BrushView>,
}

/// What a single selected thing is, for the type-specific buttons.
enum Single {
    Sound(String),
    Light(u64, [u8; 3]),
    Prop(usize, usize),
    Other,
}

fn single(cx: &Cx) -> Single {
    if cx.sel.ids.len() != 1 {
        return Single::Other;
    }
    let id = *cx.sel.ids.iter().next().unwrap();
    let Some(e) = cx.ed.doc.get(id) else { return Single::Other };
    let cls = e.class().to_ascii_lowercase();
    if cls == "ambient_generic" {
        if let Some(m) = e.get("message").filter(|m| !m.trim().is_empty()) {
            let m = m.trim().trim_start_matches(['*', '#', '@', ')', '(', '^', '<', '>', '!', '?', '$', '&', '~', '`', '+', '%']).replace('\\', "/");
            if m.to_ascii_lowercase().ends_with(".wav") || m.to_ascii_lowercase().ends_with(".mp3") || m.to_ascii_lowercase().ends_with(".ogg") {
                return Single::Sound(format!("sound/{m}"));
            }
        }
    }
    if cls.starts_with("light") && cls != "light_environment" {
        let v = e.vec3("_light").unwrap_or([255.0, 220.0, 150.0]);
        return Single::Light(id, [v[0].clamp(0.0, 255.0) as u8, v[1].clamp(0.0, 255.0) as u8, v[2].clamp(0.0, 255.0) as u8]);
    }
    if let Some(m) = scene::prop_model(e) {
        let skins = cx.lib.and_then(|l| l.models.get(&m)).map(|r| r.info.skins).unwrap_or(1);
        let skin = e.get("skin").and_then(|s| s.trim().parse::<usize>().ok()).unwrap_or(0);
        return Single::Prop(skin, skins);
    }
    Single::Other
}

fn set_light_color(actions: &mut Actions, ed: &Editor, id: u64, c: [u8; 3]) {
    let b = ed.doc.get(id).and_then(|e| e.get("_light").and_then(|v| v.split_whitespace().nth(3).map(|x| x.to_string()))).unwrap_or_else(|| "200".into());
    let mut kv = serde_json::Map::new();
    kv.insert("_light".into(), serde_json::Value::String(format!("{} {} {} {b}", c[0], c[1], c[2])));
    actions.push(Action::Set { ids: Some(vec![id]), model: None, skin: None, class: None, kv: Some(kv) });
}

fn place_here(base_yaw: f32, jitter: (f32, f32), cat: Option<&Catalog>, m: &str, p: Vec3, s: &Settings) -> Action {
    let (yaw, scale) = if s.place_vary { jitter } else { (0.0, 1.0) };
    let mut kv = None;
    if (scale - 1.0).abs() > 1e-3 {
        let key = if cat.and_then(|c| c.item(m)).map(|i| i.static_prop).unwrap_or(true) { "uniformscale" } else { "modelscale" };
        let mut map = serde_json::Map::new();
        map.insert(key.into(), serde_json::Value::String(format!("{:.2}", scale)));
        kv = Some(map);
    }
    Action::Place { model: Some(m.to_string()), class: None, pos: Some(to_source(p)), angles: Some([0.0, (base_yaw + yaw).rem_euclid(360.0), 0.0]), skin: None, ground: true, color: None, brightness: None, kv, cut: None }
}

/// Fresh turn and size for the next varied placement.
pub fn reroll(u: &mut UiState, s: &Settings) {
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos() as u64 ^ d.as_secs()).unwrap_or(1);
    let mut r = crate::tools::Rng::new(t);
    u.extra.jitter = (r.range(-s.vary_yaw, s.vary_yaw), r.range(1.0 - s.vary_scale, 1.0 + s.vary_scale));
}

pub fn context_menu(ctx: &egui::Context, u: &mut UiState, cx: &mut Cx) {
    let Some(menu) = u.extra.ctx.as_ref() else { return };
    let at = menu.at;
    let structure = matches!(menu.target, CtxTarget::Structure);
    let on_ground = menu.ground;
    let ground = match menu.target {
        CtxTarget::Ground(p) => Some(p),
        _ => None,
    };
    let mut close = false;
    let mut out: Vec<Cmd> = Vec::new();
    let mut push: Vec<Action> = Vec::new();
    let mut measure_from = None;
    let mut light_at = None;
    let has_sel = !cx.sel.ids.is_empty();
    let set_ref = &*cx.settings;
    let (base_yaw, jitter) = (u.place_yaw, u.extra.jitter);
    let mut bookmark = false;
    let here = menu.here.clone();
    let road_part = menu.part.clone();
    let house_side = menu.house;
    let mut list_here = false;
    // no fade-in: a half-drawn menu over a card reads as the card's text through the menu
    let resp = egui::Area::new(egui::Id::new("ctx_menu")).order(egui::Order::Foreground).fixed_pos(at).constrain(true).fade_in(false).show(ctx, |ui| {
        egui::Frame::menu(ui.style()).show(ui, |ui| {
            ui.set_max_width(MENU_W);
            ui.spacing_mut().item_spacing.y = 0.0;
            let icons = &u.icons;
            // the menu is pushed up from the bottom edge, so it may take the work area's whole height
            let bottom = ui.cursor().top() + crate::ui::theme::work_rect().height() - 16.0;
            crate::ui::theme::fit_scroll(ui, "ctx_menu", bottom, |ui| {
            match ground {
                None if structure => {
                    let v = cx.brush.cloned().unwrap_or_default();
                    // a right click selects a house part this frame, the view of the selection catches up on the next
                    let title = match (&v.name, v.structure || house_side.is_some(), v.count) {
                        (Some(n), _, _) => n.clone(),
                        (None, true, _) => "Постройка".into(),
                        (None, false, 1) => "Блок".into(),
                        _ => format!("Блоки: {}", v.count),
                    };
                    ui.label(egui::RichText::new(title).strong().size(13.0));
                    ui.add_space(4.0);
                    let req = |op: &str, deg: Option<f64>| Action::Brush(crate::brushes::BrushReq { op: op.into(), deg, ..Default::default() });
                    if !v.structure && item(ui, icons, Some(Icon::Select), "Выбрать всю постройку", &cmds::fill("{mouse:double}"), true) {
                        push.push(Action::Brush(crate::brushes::BrushReq { op: "grow".into(), ..Default::default() }));
                        close = true;
                    }
                    if let Some((rec, part, words)) = road_part.clone() {
                        // a road's material is its recipe's: only the part clicked, and a rebuild keeps it
                        let label = format!("Материал: {words}…");
                        if item(ui, icons, Some(Icon::ToolFaces), &label, "", true) {
                            crate::ui::matrow::ask(&format!("ctx:part:{part}"), move |name| {
                                Action::Shape(crate::shape::ShapeReq { op: "set".into(), rec: Some(rec), part: Some(part.into()), material: Some(name), ..Default::default() })
                            });
                            close = true;
                        }
                        ui.label(theme::faint(format!("Сменится только {words}; остальная дорога останется как есть.")));
                    } else if let Some((ent, slot, words)) = house_side {
                        // a house part is made from its recipe: the slot changes there, and a rebuild keeps it
                        let label = format!("Материал: {words}…");
                        if item(ui, icons, Some(Icon::ToolFaces), &label, "", true) {
                            crate::ui::matrow::ask(&format!("ctx:house:{slot}"), move |name| {
                                let set = crate::build::edit::EditSet { mats: Some([(slot.to_string(), name)].into_iter().collect()), ..Default::default() };
                                Action::House(crate::build::HouseReq { op: "edit".into(), ent: Some(ent), room: Some(false), set: Some(set), ..Default::default() })
                            });
                            close = true;
                        }
                        ui.label(theme::faint(format!("Сменится только {words}; остальное в постройке останется как есть.")));
                    } else if item(ui, icons, Some(Icon::ToolFaces), "Материал и текстура…", "", true) {
                        u.tool = Tool::Faces;
                        close = true;
                    }
                    ui.separator();
                    if let Some(j) = v.join.as_ref() {
                        if item(ui, icons, Some(Icon::Join), "Состыковать: последний встанет встык", "", j.overlap) {
                            push.push(req("join", None));
                            close = true;
                        }
                        if !j.overlap && !j.reach.is_empty() && item(ui, icons, Some(Icon::Reach), "Дотянуть последний до другого", "", true) {
                            push.push(req("reach", None));
                            close = true;
                        }
                    }
                    if let Some(road) = v.road.as_ref() {
                        for (left, label) in [(true, "Полоса вдоль края слева"), (false, "Полоса вдоль края справа")] {
                            if road.bands.len() < crate::road::BANDS_MAX && item(ui, icons, Some(Icon::EdgeStrip), label, "", true) {
                                push.push(Action::Shape(crate::shape::ShapeReq { op: "band_add".into(), rec: Some(road.rec), left: Some(left), ..Default::default() }));
                                close = true;
                            }
                        }
                    } else {
                        // the longest edges, each lit in the view while the pointer is on its row
                        for (k, e) in v.edges.iter().enumerate().take(3) {
                            let top = ui.cursor().min;
                            let label = format!("Полоса вдоль края {} · {}", k + 1, crate::water::metres(e.length()));
                            let hit = item(ui, icons, Some(Icon::EdgeStrip), &label, "", true);
                            if ui.rect_contains_pointer(egui::Rect::from_min_max(top, egui::pos2(top.x + MENU_W, ui.cursor().min.y))) {
                                crate::brushes::hover_edge(k);
                            }
                            if hit {
                                let size = crate::brushes::strip_size(ui.ctx(), e.depth);
                                push.push(Action::Brush(crate::brushes::BrushReq { op: "edge_strip".into(), side: Some(k), size: Some(size), material: v.strip_mat.clone(), ..Default::default() }));
                                close = true;
                            }
                        }
                    }
                    if item(ui, icons, Some(Icon::Rotate), "Повернуть на 90° влево", "", true) {
                        push.push(req("rotate", Some(90.0)));
                        close = true;
                    }
                    if item(ui, icons, Some(Icon::Rotate), "Повернуть на 90° вправо", "", true) {
                        push.push(req("rotate", Some(-90.0)));
                        close = true;
                    }
                    if item(ui, icons, Some(Icon::Ground), "Поставить на землю", "", true) {
                        push.push(req("ground", None));
                        close = true;
                    }
                    if item(ui, icons, Some(Icon::Copy), "Копия рядом", &keycap::menu(Cmd::Duplicate), true) {
                        push.push(req("duplicate", None));
                        close = true;
                    }
                    for c in [Cmd::Copy, Cmd::Cut] {
                        close |= cmd_item(ui, icons, c, true, &mut out);
                    }
                    ui.separator();
                    if item(ui, icons, Some(Icon::Hide), "Скрыть", &keycap::menu(Cmd::Hide), true) {
                        push.push(req("hide", None));
                        close = true;
                    }
                    if item(ui, icons, Some(Icon::Delete), "Удалить", &keycap::menu(Cmd::Delete), true) {
                        push.push(req("delete", None));
                        close = true;
                    }
                    if item(ui, icons, Some(Icon::Close), "Снять выбор", "Esc", true) {
                        push.push(req("clear", None));
                        close = true;
                    }
                }
                None => {
                    let brushes = cx.brush.map_or(0, |b| b.count);
                    let n = cx.sel.ids.len() + brushes;
                    let title = if n == 1 && brushes == 0 {
                        let id = *cx.sel.ids.iter().next().unwrap();
                        super::overlay::title(cx.ed, cx.cat, id)
                    } else {
                        format!("Выбрано: {n}")
                    };
                    ui.label(egui::RichText::new(title).strong().size(13.0));
                    ui.add_space(4.0);
                    if here.len() > 1 && item(ui, icons, Some(Icon::Select), &format!("Что здесь… ({})", here.len()), "", true) {
                        list_here = true;
                        close = true;
                    }
                    for c in [Cmd::Focus, Cmd::Where] {
                        close |= cmd_item(ui, icons, c, true, &mut out);
                    }
                    ui.separator();
                    for c in [Cmd::ToolMove, Cmd::ToolRotate, Cmd::Ground, Cmd::Align, Cmd::Natural, Cmd::RandomYaw] {
                        close |= cmd_item(ui, icons, c, true, &mut out);
                    }
                    match single(cx) {
                        Single::Sound(f) => {
                            if item(ui, icons, Some(Icon::Play), "Прослушать", "", true) {
                                push.push(Action::Sound { entity: None, play: Some(f), looped: false, volume: None, stop: false });
                                close = true;
                            }
                        }
                        Single::Light(id, c) => {
                            ui.horizontal(|ui| {
                                ui.add_space(6.0);
                                let mut rgb = c;
                                ui.label(theme::dim("Цвет света"));
                                if ui.color_edit_button_srgb(&mut rgb).changed() {
                                    u.extra.light_edit = Some((id, rgb));
                                }
                            });
                        }
                        Single::Prop(skin, skins) if skins > 1 => {
                            ui.horizontal(|ui| {
                                ui.add_space(6.0);
                                ui.label(theme::dim("Окраска"));
                                for k in 0..skins.min(12) {
                                    if ui.selectable_label(k == skin, k.to_string()).clicked() {
                                        push.push(Action::Set { ids: None, model: None, skin: Some(k), class: None, kv: None });
                                    }
                                }
                            });
                        }
                        _ => {}
                    }
                    ui.separator();
                    for c in [Cmd::Duplicate, Cmd::Copy, Cmd::Cut, Cmd::Replace, Cmd::SameModel, Cmd::InRadius] {
                        let ok = cmds::enabled(c, true, n, if matches!(single(cx), Single::Prop(..)) || n > 1 { n } else { 0 });
                        close |= cmd_item(ui, icons, c, ok, &mut out);
                    }
                    let grouped = cx.sel.ids.iter().any(|id| cx.groups.of.contains_key(id));
                    close |= cmd_item(ui, icons, if grouped { Cmd::Ungroup } else { Cmd::Group }, n > 1 || grouped, &mut out);
                    ui.separator();
                    for c in [Cmd::Hide, Cmd::Isolate, Cmd::Delete] {
                        close |= cmd_item(ui, icons, c, true, &mut out);
                    }
                }
                Some(p) => {
                    let s = to_source(p);
                    ui.label(egui::RichText::new(format!("Земля · x {:.0}  y {:.0}  z {:.0}", s[0], s[1], s[2])).strong().size(13.0));
                    ui.add_space(4.0);
                    // an empty button that opens the submenu; the row is painted like the others round it
                    let place_btn = egui::Button::new("").frame(false).min_size(vec2(MENU_W.max(ui.available_width()), 24.0));
                    let place_resp = egui::containers::menu::MenuButton::from_button(place_btn).ui(ui, |ui| {
                        ui.set_min_width(240.0);
                        let Some(cat) = cx.cat else {
                            ui.label(theme::dim("каталог ещё не готов"));
                            return;
                        };
                        let mut shown = 0;
                        let mut list = |ui: &mut egui::Ui, title: &str, models: Vec<String>| {
                            if models.is_empty() {
                                return;
                            }
                            ui.label(theme::faint(title));
                            for m in models {
                                if ui.button(cat.display(&m)).on_hover_text(m.as_str()).clicked() {
                                    push.push(place_here(base_yaw, jitter, Some(cat), &m, p, set_ref));
                                    close = true;
                                    ui.close();
                                }
                                shown += 1;
                            }
                        };
                        list(ui, "Недавние", cat.recent.iter().take(8).cloned().collect());
                        list(ui, "Избранное", cat.favorites.iter().take(8).cloned().collect());
                        for (name, models) in &cat.kits {
                            list(ui, &format!("Набор «{name}»"), models.iter().take(8).cloned().collect());
                        }
                        if shown == 0 {
                            ui.label(theme::dim("Недавних и избранных пока нет — выберите модель в каталоге"));
                        }
                    });
                    let r = place_resp.0.rect;
                    if place_resp.0.hovered() || place_resp.1.is_some() {
                        ui.painter().rect_filled(r, 3, SURFACE_HI);
                    }
                    icons::paint(ui.painter(), Rect::from_center_size(r.left_center() + vec2(13.0, 0.0), vec2(15.0, 15.0)), Icon::Place, TEXT_DIM, icons);
                    ui.painter().text(r.left_center() + vec2(30.0, 0.0), egui::Align2::LEFT_CENTER, "Поставить сюда…", egui::FontId::proportional(13.0), TEXT);
                    ui.painter().text(r.right_center() - vec2(8.0, 0.0), egui::Align2::RIGHT_CENTER, "›", egui::FontId::proportional(14.0), TEXT_FAINT);
                    theme::mark(ui.ctx(), "ctx:Поставить сюда…", r);
                    if item(ui, icons, Some(Icon::Paste), "Вставить сюда", &keycap::menu(Cmd::Paste), cx.clip) {
                        push.push(Action::Paste { pos: Some(s) });
                        close = true;
                    }
                    if item(ui, icons, Some(Icon::Move), "Перенести выбранное сюда", "", has_sel) {
                        push.push(Action::Move { ids: None, to: Some(s), delta: None });
                        close = true;
                    }
                    if item(ui, icons, Some(Icon::Copy), "Копию выбранного сюда", &cmds::fill("Alt + {mouse:left}"), has_sel) {
                        push.push(Action::Stamp { pos: s, vary: set_ref.place_vary, seed: None });
                        close = true;
                    }
                    ui.separator();
                    if on_ground {
                        ui.separator();
                        for c in [Cmd::GroundSelect, Cmd::GroundAdd, Cmd::GroundMaterial, Cmd::GroundDelete] {
                            close |= cmd_item(ui, icons, c, true, &mut out);
                        }
                    }
                    if item(ui, icons, Some(Icon::Teleport), "Перелететь сюда", "", true) {
                        push.push(Action::Goto { x: s[0], y: s[1], height: Some(160.0) });
                        close = true;
                    }
                    // the ruler, light, figure and bookmarks are tools of the full layout and of «Ещё»
                    let full = !set_ref.simple;
                    if full && item(ui, icons, Some(Icon::Measure), "Линейка отсюда", "", true) {
                        measure_from = Some(p);
                        close = true;
                    }
                    if full && item(ui, icons, Some(Icon::Light), "Свет здесь", "", true) {
                        light_at = Some(p);
                        close = true;
                    }
                    if full && item(ui, icons, Some(Icon::Figure), "Фигура игрока здесь", "", true) {
                        push.push(Action::Figure { pos: Some(s), clear: false });
                        close = true;
                    }
                    if full && item(ui, icons, Some(Icon::Bookmark), "Запомнить вид камеры", &keycap::menu(Cmd::Bookmark), true) {
                        out.push(Cmd::Bookmark);
                        bookmark = true;
                        close = true;
                    }
                }
            }
            });
        });
    });
    if let Some((id, c)) = u.extra.light_edit.take() {
        set_light_color(cx.actions, cx.ed, id, c);
    }
    if bookmark {
        u.extra.refresh_in = 3;
    }
    for a in push {
        cx.actions.push(a);
    }
    u.extra.cmds.extend(out);
    if let Some(p) = measure_from {
        u.tool = Tool::Measure;
        u.measure = (Some(p), None);
    }
    if let Some(p) = light_at {
        // a ground point has no wall to shine away from: window light goes down as a lantern there
        let mut lamp = u.lamp.clone();
        if lamp.kind == crate::lamp::Kind::Window {
            lamp.pick(crate::lamp::Kind::Lantern);
        }
        cx.actions.push(lamp.place(p, Vec3::Y));
    }
    if list_here {
        let cur = here.iter().position(|id| cx.sel.ids.len() == 1 && cx.sel.ids.contains(id)).unwrap_or(0);
        if cx.sel.ids.len() != 1 || !cx.sel.ids.contains(&here[cur]) {
            cx.actions.push(super::select_one(Some(here[cur]), false));
        }
        u.overlay.cycle = Some(super::overlay::PickList { at, ids: here.clone(), cur });
        u.overlay.pick = Some(super::overlay::PickList { at, ids: here, cur });
    }
    let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));
    let fresh = u.extra.ctx.as_mut().is_some_and(|m| std::mem::replace(&mut m.fresh, false));
    crate::ui::theme::mark(ctx, "ctx_menu", resp.response.rect);
    if close || esc || (!fresh && resp.response.clicked_elsewhere()) {
        u.extra.ctx = None;
    }
}

// ------------------------------------------------------------------------------------------ bar beside the selection

/// Where a bar over the selection goes: above the selection's whole box on screen and its handles, under
/// them when there is no room above, beside them when there is none below either; never over the box.
/// `lo`, `hi`: the selection's box in the view's space. None when the box is off the view or behind the eye.
#[allow(clippy::too_many_arguments)]
fn bar_place(ctx: &egui::Context, id: &str, u: &UiState, cam: &Camera, gt: &GlobalTransform, lo: Vec3, hi: Vec3, view: Rect) -> Option<(egui::Pos2, egui::Align2)> {
    let z = u.zoom;
    let mut sb: Option<Rect> = None;
    for k in 0..8 {
        let p = Vec3::new(if k & 1 == 0 { lo.x } else { hi.x }, if k & 2 == 0 { lo.y } else { hi.y }, if k & 4 == 0 { lo.z } else { hi.z });
        if (gt.translation() - p).dot(gt.forward().as_vec3()) > 0.0 {
            continue;
        }
        let Ok(sp) = cam.world_to_viewport(gt, p) else { continue };
        let q = egui::pos2(sp.x / z, sp.y / z);
        sb = Some(sb.map_or(Rect::from_min_max(q, q), |r| r.union(Rect::from_min_max(q, q))));
    }
    let mut b = sb?;
    if !view.shrink(20.0).contains(b.center()) {
        return None;
    }
    if let Some(h) = u.hd.screen_box(z) {
        b = b.union(h);
    }
    let size = ctx.memory(|m| m.area_rect(egui::Id::new(id))).map_or(egui::vec2(420.0, 32.0), |r| r.size());
    let gap = 6.0;
    let x = b.center().x.clamp(view.left() + size.x / 2.0 + 4.0, (view.right() - size.x / 2.0 - 4.0).max(view.left() + size.x / 2.0 + 4.0));
    if b.min.y - gap - size.y >= view.top() + 4.0 {
        return Some((egui::pos2(x, b.min.y - gap), egui::Align2::CENTER_BOTTOM));
    }
    if b.max.y + gap + size.y <= view.bottom() - 4.0 {
        return Some((egui::pos2(x, b.max.y + gap), egui::Align2::CENTER_TOP));
    }
    let y = b.center().y.clamp(view.top() + size.y / 2.0 + 4.0, (view.bottom() - size.y / 2.0 - 4.0).max(view.top() + size.y / 2.0 + 4.0));
    if b.max.x + gap + size.x <= view.right() - 4.0 {
        return Some((egui::pos2(b.max.x + gap, y), egui::Align2::LEFT_CENTER));
    }
    if b.min.x - gap - size.x >= view.left() + 4.0 {
        return Some((egui::pos2(b.min.x - gap, y), egui::Align2::RIGHT_CENTER));
    }
    // the selection fills the view: the bar at its top edge, over the box but clear of the handles' middle
    Some((egui::pos2(x, view.top() + 4.0), egui::Align2::CENTER_TOP))
}

pub fn float_bar(ctx: &egui::Context, u: &mut UiState, cx: &mut Cx, cam: &Camera, gt: &GlobalTransform, view_rect: Rect) {
    if !cx.settings.float_bar || cx.sel.ids.is_empty() || u.drag.is_some() || u.extra.ctx.is_some() || !matches!(u.tool, Tool::Select | Tool::Move | Tool::Rotate) {
        return;
    }
    let mut lo = Vec3::splat(f32::MAX);
    let mut hi = Vec3::splat(f32::MIN);
    for id in cx.sel.ids.iter().take(2000) {
        if let Some(p) = cx.ents.pick.get(id) {
            lo = lo.min(p.lo);
            hi = hi.max(p.hi);
        }
    }
    if let Some(v) = cx.brush.filter(|v| v.count > 0) {
        let (a, b) = (Vec3::from_array(scene::to_bevy(v.lo)), Vec3::from_array(scene::to_bevy(v.hi)));
        lo = lo.min(a.min(b));
        hi = hi.max(a.max(b));
    }
    if lo.x > hi.x {
        return;
    }
    let Some((anchor, pivot)) = bar_place(ctx, "float_bar", u, cam, gt, lo, hi, view_rect) else { return };
    let sgl = single(cx);
    let mut out = Vec::new();
    let mut push: Vec<Action> = Vec::new();
    let set_ref = &*cx.settings;
    let bar = egui::Area::new(egui::Id::new("float_bar")).order(egui::Order::Middle).pivot(pivot).fixed_pos(anchor).constrain_to(view_rect).show(ctx, |ui| {
        egui::Frame::new().fill(theme::OVER_VIEW).corner_radius(6).inner_margin(3).stroke(egui::Stroke::new(1.0, theme::LINE)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 1.0;
                let icons = &u.icons;
                let b = |ui: &mut egui::Ui, c: Cmd, active: bool, out: &mut Vec<Cmd>| {
                    let cap = keycap::cap(c);
                    let r = theme::icon_key_button(ui, icons, cmds::def(c).icon, &cmds::tip(c, set_ref), active, 24.0, cap.as_ref());
                    let mark = format!("bar:{}", cmds::def(c).id);
                    theme::mark(ui.ctx(), mark.clone(), r.rect);
                    if let Some(k) = cap.as_ref().and_then(|c| c.text.as_deref()) {
                        keycap::note(ui.ctx(), mark, k);
                    }
                    if r.clicked() {
                        out.push(c);
                    }
                };
                b(ui, Cmd::ToolMove, u.tool == Tool::Move, &mut out);
                b(ui, Cmd::ToolRotate, u.tool == Tool::Rotate, &mut out);
                b(ui, Cmd::Ground, false, &mut out);
                b(ui, Cmd::Duplicate, false, &mut out);
                if matches!(sgl, Single::Prop(..)) || cx.sel.ids.len() > 1 {
                    b(ui, Cmd::Replace, false, &mut out);
                }
                b(ui, Cmd::Where, false, &mut out);
                match &sgl {
                    Single::Sound(f) => {
                        if theme::icon_button_sized(ui, icons, Icon::Play, "Прослушать", false, true, 24.0).clicked() {
                            push.push(Action::Sound { entity: None, play: Some(f.clone()), looped: false, volume: None, stop: false });
                        }
                    }
                    Single::Light(id, c) => {
                        let mut rgb = *c;
                        if ui.color_edit_button_srgb(&mut rgb).on_hover_text("Цвет света").changed() {
                            u.extra.light_edit = Some((*id, rgb));
                        }
                    }
                    Single::Prop(skin, skins) if *skins > 1 => {
                        let tip = format!("Окраска {} из {} — нажмите: следующая", skin + 1, skins);
                        if theme::icon_button_sized(ui, icons, Icon::Skin, &tip, false, true, 24.0).clicked() {
                            push.push(Action::Set { ids: None, model: None, skin: Some((skin + 1) % skins), class: None, kv: None });
                        }
                    }
                    _ => {}
                }
                arrange_menu(ui, cx.sel.ids.len(), &mut out);
                b(ui, Cmd::Delete, false, &mut out);
            });
        });
    });
    theme::mark(ctx, "bar:area", bar.response.rect);
    if let Some((id, c)) = u.extra.light_edit.take() {
        set_light_color(cx.actions, cx.ed, id, c);
    }
    for a in push {
        cx.actions.push(a);
    }
    u.extra.cmds.extend(out);
}

/// «Расставить» on the bars over a selection: mirror, line up, space out. Each is a command of the search too.
fn arrange_menu(ui: &mut egui::Ui, n: usize, out: &mut Vec<Cmd>) {
    let m = ui.menu_button("Расставить", |ui| {
        ui.set_min_width(330.0);
        ui.label(theme::faint(crate::cmds::fill("X — красная стрелка у выбранного в окне, Y — зелёная. Всё одним шагом: {key:edit.undo} вернёт.")));
        let row = |ui: &mut egui::Ui, title: &str, need: usize, items: &[(Cmd, &str)], out: &mut Vec<Cmd>| {
            ui.horizontal(|ui| {
                ui.add_sized([118.0, 20.0], egui::Label::new(theme::dim(title)));
                for (c, short) in items {
                    let ok = n >= need;
                    let tip = if ok { cmds::def(*c).label.to_string() } else { format!("{} — выберите хотя бы {need}", cmds::def(*c).label) };
                    let r = ui.add_enabled(ok, egui::Button::new(*short)).on_hover_text(&tip).on_disabled_hover_text(&tip);
                    theme::mark(ui.ctx(), format!("arrange:{}", cmds::def(*c).id), r.rect);
                    if r.clicked() {
                        out.push(*c);
                        ui.close();
                    }
                }
            });
        };
        row(ui, "Зеркально", 1, &[(Cmd::MirrorX, "по X"), (Cmd::MirrorY, "по Y"), (Cmd::MirrorZ, "по высоте")], out);
        row(ui, "Выровнять по X", 2, &[(Cmd::AlignXMin, "к хвосту"), (Cmd::AlignXMid, "середины"), (Cmd::AlignXMax, "к острию")], out);
        row(ui, "Выровнять по Y", 2, &[(Cmd::AlignYMin, "к хвосту"), (Cmd::AlignYMid, "середины"), (Cmd::AlignYMax, "к острию")], out);
        row(ui, "По высоте", 2, &[(Cmd::AlignZMin, "низ к низу")], out);
        row(ui, "Поровну", 3, &[(Cmd::SpreadX, "вдоль X"), (Cmd::SpreadY, "вдоль Y")], out);
    });
    theme::mark(ui.ctx(), "bar:arrange", m.response.rect);
    m.response.on_hover_text("Отразить зеркально, выровнять по линии, расставить с равными промежутками");
}

/// Over selected blocks: the things done to a wall, by name.
pub fn brush_bar(ctx: &egui::Context, u: &mut UiState, cx: &mut Cx, cam: &Camera, gt: &GlobalTransform, view_rect: Rect) {
    let Some(v) = cx.brush.filter(|v| v.count > 0) else { return };
    if !cx.settings.float_bar || !cx.sel.ids.is_empty() || u.drag.is_some() || u.extra.ctx.is_some() || !matches!(u.tool, Tool::Select | Tool::Move | Tool::Rotate) {
        return;
    }
    let (a, b) = (Vec3::from_array(scene::to_bevy(v.lo)), Vec3::from_array(scene::to_bevy(v.hi)));
    let Some((anchor, pivot)) = bar_place(ctx, "brush_bar", u, cam, gt, a.min(b), a.max(b), view_rect) else { return };
    let mut out = Vec::new();
    let bar = egui::Area::new(egui::Id::new("brush_bar")).order(egui::Order::Middle).pivot(pivot).fixed_pos(anchor).constrain_to(view_rect).show(ctx, |ui| {
        egui::Frame::new().fill(Color32::from_rgba_unmultiplied(24, 25, 28, 230)).corner_radius(6).inner_margin(3).stroke(egui::Stroke::new(1.0, theme::LINE)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let r = theme::chip(ui, &u.icons, Some(Icon::Cutout), "Проём…", None, false).on_hover_text("Дыра насквозь через стену: окно, дверь, арка, круг");
                theme::mark(ui.ctx(), "bar:cut", r.rect);
                if super::cutout::taken(&r) {
                    out.push(Cmd::ToolCutout);
                }
                let r = theme::chip(ui, &u.icons, Some(Icon::ToolDecal), "Наклейка…", None, false).on_hover_text("Картинка на стену или пол: знак, надпись, пятно");
                theme::mark(ui.ctx(), "bar:decal", r.rect);
                if super::cutout::taken(&r) {
                    out.push(Cmd::ToolDecal);
                }
                let cap = keycap::cap(Cmd::ToolFaces);
                let r = theme::chip_key(ui, &u.icons, Some(Icon::ToolFaces), "Материал…", None, false, cap.as_ref()).on_hover_text("Материал и текстура выбранных блоков");
                theme::mark(ui.ctx(), "bar:faces", r.rect);
                if let Some(k) = cap.as_ref().and_then(|c| c.text.as_deref()) {
                    keycap::note(ui.ctx(), "bar:faces", k);
                }
                if r.clicked() {
                    out.push(Cmd::ToolFaces);
                }
                arrange_menu(ui, v.count, &mut out);
                let n = v.carried_things();
                if n > 0 || !v.take_along {
                    let label = if v.take_along { format!("с вещами внутри: {n}") } else { "без вещей внутри".to_string() };
                    let r = theme::chip(ui, &u.icons, Some(Icon::TakeAlong), &label, None, v.take_along).on_hover_text(crate::brushes::CARRY_TIP);
                    theme::mark(ui.ctx(), "bar:carry", r.rect);
                    if r.hovered() {
                        crate::brushes::show_carry();
                    }
                    if r.clicked() {
                        cx.actions.push(crate::actions::Action::Brush(crate::brushes::BrushReq { op: "take_along".into(), on: Some(!v.take_along), ..Default::default() }));
                    }
                }
            });
        });
    });
    theme::mark(ctx, "bar:area", bar.response.rect);
    u.extra.cmds.extend(out);
}

/// Delete pressed on blocks with things inside: how much goes, and the choice.
pub fn brush_ask(ctx: &egui::Context, cx: &mut Cx, view_rect: Rect) {
    let Some((blocks, things, with_blocks)) = cx.brush.and_then(|v| v.ask_delete) else { return };
    let req = |on: Option<bool>, op: &str| crate::actions::Action::Brush(crate::brushes::BrushReq { op: op.into(), on, ..Default::default() });
    egui::Window::new("Удалить вместе с тем, что внутри?")
        .id(egui::Id::new("brush_ask"))
        .collapsible(false)
        .resizable(false)
        .pivot(egui::Align2::CENTER_CENTER)
        .fixed_pos(view_rect.center())
        .show(ctx, |ui| {
            ui.label(format!(
                "Уйдут {} и всё, что внутри и на них: {}. {} вернёт всё одним шагом.",
                crate::names::count(blocks, "блок", "блока", "блоков"),
                crate::names::count(things, "вещь", "вещи", "вещей"),
                cmds::kt(Cmd::Undo)
            ));
            if with_blocks > 0 {
                ui.label(format!(
                    "Без этих блоков не останутся наклейки и двери на них: {} — уйдут и с «Только блоки».",
                    crate::names::count(with_blocks, "вещь", "вещи", "вещей")
                ));
            }
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let b = ui.button("Удалить всё");
                theme::mark(ui.ctx(), "ask:all", b.rect);
                if b.clicked() {
                    cx.actions.push(req(Some(true), "delete"));
                }
                let b = ui.button("Только блоки").on_hover_text("Вещи внутри останутся стоять, где стоят");
                theme::mark(ui.ctx(), "ask:blocks", b.rect);
                if b.clicked() {
                    cx.actions.push(req(Some(false), "delete"));
                }
                let b = ui.button("Отмена");
                theme::mark(ui.ctx(), "ask:cancel", b.rect);
                if b.clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    cx.actions.push(req(None, "ask_cancel"));
                }
            });
        });
}

// ------------------------------------------------------------------------------------------ where on the map

/// Beacons over everything the finder found, drawn over trees and walls.
pub fn beacons(ctx: &egui::Context, u: &UiState, f: &Finder, ents: &Ents, cam: &Camera, gt: &GlobalTransform, view_rect: Rect) {
    if !f.active() {
        return;
    }
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, "beacons".into()));
    let p = p.with_clip_rect(view_rect);
    let z = u.zoom;
    let fwd = gt.forward().as_vec3();
    let eye = gt.translation();
    let t = ctx.input(|i| i.time) as f32;
    let pulse = 0.5 + 0.5 * (t * 4.0).sin();
    ctx.request_repaint();
    let cur = f.cur.and_then(|c| f.ids.get(c)).copied();
    for (k, id) in f.ids.iter().enumerate().take(4000) {
        let Some(pi) = ents.pick.get(id) else { continue };
        let top = Vec3::new((pi.lo.x + pi.hi.x) * 0.5, pi.hi.y, (pi.lo.z + pi.hi.z) * 0.5);
        if (top - eye).dot(fwd) <= 0.0 {
            continue;
        }
        let Ok(s) = cam.world_to_viewport(gt, top) else { continue };
        let q = egui::pos2(s.x / z, s.y / z);
        if !view_rect.expand(20.0).contains(q) {
            continue;
        }
        let is_cur = Some(*id) == cur;
        let col = if is_cur { Color32::from_rgb(255, 120, 60) } else { Color32::from_rgb(255, 190, 70) };
        let h = if is_cur { 34.0 } else { 18.0 };
        p.line_segment([q, q - vec2(0.0, h)], egui::Stroke::new(if is_cur { 2.5 } else { 1.5 }, col));
        p.circle_filled(q - vec2(0.0, h), if is_cur { 5.5 } else { 3.5 }, col);
        if is_cur {
            p.circle_stroke(q - vec2(0.0, h), 8.0 + 4.0 * pulse, egui::Stroke::new(1.5, col.gamma_multiply(0.7)));
        } else if k < 200 {
            p.circle_stroke(q, 4.0, egui::Stroke::new(1.0, col.gamma_multiply(0.6)));
        }
    }
}

pub fn finder_bar(ctx: &egui::Context, u: &mut UiState, f: &Finder, actions: &mut Actions, s: &Settings, view_rect: Rect) {
    if !f.active() {
        return;
    }
    let mut step = None;
    let mut all = false;
    let mut close = false;
    egui::Area::new(egui::Id::new("finder_bar")).order(egui::Order::Middle).pivot(egui::Align2::CENTER_TOP).fixed_pos(view_rect.center_top() + vec2(0.0, 8.0)).show(ctx, |ui| {
        egui::Frame::new().fill(Color32::from_rgba_unmultiplied(24, 25, 28, 240)).corner_radius(6).inner_margin(egui::Margin::symmetric(10, 6)).stroke(egui::Stroke::new(1.0, ACCENT)).show(ui, |ui| {
            ui.horizontal(|ui| {
                let icons = &u.icons;
                let (r, _) = ui.allocate_exact_size(vec2(16.0, 16.0), Sense::hover());
                icons::paint(ui.painter(), r, Icon::Where, ACCENT, icons);
                ui.label(egui::RichText::new(&f.label).strong());
                ui.label(theme::dim(format!("на карте: {}", f.ids.len())));
                // the counter keeps its widest size from the start, so the arrows stay under the pointer
                let n = f.ids.len();
                let font = egui::FontId::proportional(13.0);
                let slot = ui.painter().layout_no_wrap(format!("· {n} из {n}"), font.clone(), TEXT_FAINT).size();
                let (r, _) = ui.allocate_exact_size(slot, Sense::hover());
                if let Some(c) = f.cur {
                    ui.painter().text(r.left_center(), egui::Align2::LEFT_CENTER, format!("· {} из {n}", c + 1), font, TEXT_FAINT);
                }
                let step_button = |ui: &mut egui::Ui, icon: Icon, c: Cmd, mark: &str| {
                    let cap = keycap::cap(c);
                    let r = theme::icon_key_button(ui, icons, icon, &cmds::tip(c, s), false, 22.0, cap.as_ref());
                    theme::mark(ui.ctx(), mark.to_string(), r.rect);
                    if let Some(k) = cap.as_ref().and_then(|c| c.text.as_deref()) {
                        keycap::note(ui.ctx(), mark.to_string(), k);
                    }
                    r
                };
                if step_button(ui, Icon::Prev, Cmd::WherePrev, "finder:prev").clicked() {
                    step = Some(-1);
                }
                let next = step_button(ui, Icon::Next, Cmd::WhereNext, "finder:next");
                if next.clicked() {
                    step = Some(1);
                }
                if theme::icon_button_sized(ui, icons, Icon::SelectAll, "Выбрать все найденные", false, true, 22.0).clicked() {
                    all = true;
                }
                if theme::icon_button_sized(ui, icons, Icon::Close, "Закончить поиск (Esc)", false, true, 22.0).clicked() {
                    close = true;
                }
            });
            if !u.extra.finder_sites.is_empty() {
                let txt = u.extra.finder_sites.iter().take(6).map(|(n, c)| format!("{n} {c}")).collect::<Vec<_>>().join(" · ");
                ui.label(theme::faint(txt));
            }
        });
    });
    let none = || Action::Where { ids: None, model: None, class: None, step: None, select_all: false, clear: false, exact: false, tag: None, site: None, layer: None, expr: None };
    if let Some(st) = step {
        // the camera flies off; a «what is here» list would point at the old spot
        u.overlay.pick = None;
        let mut a = none();
        if let Action::Where { step: s, .. } = &mut a {
            *s = Some(st);
        }
        actions.push(a);
    }
    if all {
        let mut a = none();
        if let Action::Where { select_all, .. } = &mut a {
            *select_all = true;
        }
        actions.push(a);
    }
    if close {
        let mut a = none();
        if let Action::Where { clear, .. } = &mut a {
            *clear = true;
        }
        actions.push(a);
    }
}

// ------------------------------------------------------------------------------------------ problems

/// Where a window first opens: a corner of the 3D view, clear of the panels.
fn view_corner(u: &UiState, right: bool) -> egui::Pos2 {
    let v = u.extra.marks.get("view").copied().unwrap_or(Rect::from_min_size(egui::pos2(80.0, 40.0), vec2(1000.0, 700.0)));
    if right { v.right_top() + vec2(-12.0, 56.0) } else { v.left_top() + vec2(12.0, 56.0) }
}

const SEVERE: Color32 = Color32::from_rgb(235, 92, 80);

fn severity_color(k: Trouble) -> Color32 {
    match k.severity() {
        2 => SEVERE,
        1 => WARN,
        _ => TEXT_DIM,
    }
}

fn severity_word(k: Trouble) -> &'static str {
    match k.severity() {
        2 => "мешает в игре",
        1 => "заметно",
        _ => "мелочь",
    }
}

/// What the fix button will do to this one thing, in a sentence.
fn fix_sentence(p: &work::Problem) -> String {
    match (p.kind, p.lift) {
        (Trouble::Floating, Some(l)) => format!("Опустит вещь на {:.0} ед. — до земли под ней.", -l),
        (Trouble::Sunk, Some(l)) => format!("Поднимет вещь на {:.0} ед. — на поверхность.", l),
        (Trouble::Twin, _) => "Удалит эту копию; вторая, такая же, останется на месте.".into(),
        (Trouble::Outside, _) => "Удалит вещь.".into(),
        (Trouble::NotStatic, _) => "Сменит класс на prop_dynamic; модель и место не меняются.".into(),
        (Trouble::NoSpawn, _) => cmds::fill("Возьмёт «Объекты» с точкой появления: нажмите {mouse:left} по земле, где игрок должен появиться."),
        _ => match p.kind.fix() {
            Some(f) => format!("Кнопка: {f}."),
            None => "Одной кнопкой не исправить.".into(),
        },
    }
}

fn first_upper(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

fn ignore_one(s: &mut Settings, p: &work::Problem) {
    let k = work::ignore_key(p.id, p.kind);
    if !s.problems_ignored.contains(&k) {
        s.problems_ignored.push(k);
    }
}

/// Small marks over things with problems. In the simple layout only the owner's own things get them;
/// the selected thing gets [`problem_callout`] instead.
#[allow(clippy::too_many_arguments)]
pub fn problem_marks(ctx: &egui::Context, u: &UiState, pr: &Problems, ents: &Ents, cam: &Camera, gt: &GlobalTransform, view_rect: Rect, range: f32, simple: bool) {
    if pr.items.is_empty() {
        return;
    }
    let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, "problem_marks".into())).with_clip_rect(view_rect);
    let z = u.zoom;
    let eye = gt.translation();
    let fwd = gt.forward().as_vec3();
    let mut drawn = 0;
    for (id, kinds) in &pr.by_id {
        let mut kinds: Vec<&Trouble> = kinds.iter().filter(|k| !pr.off.contains(k)).collect();
        kinds.sort_by_key(|k| std::cmp::Reverse(k.severity()));
        let Some(k) = kinds.first() else { continue };
        if simple && !ents.mine.contains(id) {
            continue;
        }
        let Some(pi) = ents.pick.get(id) else { continue };
        let top = Vec3::new((pi.lo.x + pi.hi.x) * 0.5, pi.hi.y, (pi.lo.z + pi.hi.z) * 0.5);
        let d = top - eye;
        if d.dot(fwd) <= 0.0 || d.length() > range {
            continue;
        }
        let Ok(s) = cam.world_to_viewport(gt, top) else { continue };
        let q = egui::pos2(s.x / z + 10.0, s.y / z - 10.0);
        if !view_rect.contains(q) {
            continue;
        }
        let col = severity_color(**k);
        let r = Rect::from_center_size(q, vec2(16.0, 16.0));
        p.circle_filled(q, 9.0, Color32::from_rgba_unmultiplied(40, 20, 10, 220));
        p.circle_stroke(q, 9.0, egui::Stroke::new(1.0, col));
        icons::paint(&p, r.shrink(2.0), k.icon(), col, &u.icons);
        drawn += 1;
        if drawn > 400 {
            break;
        }
    }
}

/// The twelve edges of a world box on screen, points.
fn box_lines(cam: &Camera, gt: &GlobalTransform, lo: Vec3, hi: Vec3, z: f32) -> Option<Vec<[egui::Pos2; 2]>> {
    let fwd = gt.forward().as_vec3();
    let c = |i: usize| Vec3::new(if i & 1 == 0 { lo.x } else { hi.x }, if i & 2 == 0 { lo.y } else { hi.y }, if i & 4 == 0 { lo.z } else { hi.z });
    let mut pts = [egui::Pos2::ZERO; 8];
    for (i, p) in pts.iter_mut().enumerate() {
        let w = c(i);
        if (w - gt.translation()).dot(fwd) < 1.0 {
            return None;
        }
        let s = cam.world_to_viewport(gt, w).ok()?;
        *p = egui::pos2(s.x / z, s.y / z);
    }
    let mut out = Vec::new();
    for a in 0..8usize {
        for bit in [1usize, 2, 4] {
            if a & bit == 0 {
                out.push([pts[a], pts[a | bit]]);
            }
        }
    }
    Some(out)
}

/// In the 3D view: what the fix under the mouse will do — the box where the thing goes, or a cross over
/// what will be deleted.
pub fn problem_preview(ctx: &egui::Context, u: &UiState, pr: &Problems, ents: &Ents, cam: &Camera, gt: &GlobalTransform, view_rect: Rect) {
    let Some((id, kind)) = u.extra.problem_hover else { return };
    let Some(p) = pr.items.iter().find(|p| p.id == id && p.kind == kind) else { return };
    let Some(pi) = ents.pick.get(&id) else { return };
    let z = u.zoom;
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, "problem_preview".into())).with_clip_rect(view_rect);
    let Some(now) = box_lines(cam, gt, pi.lo, pi.hi, z) else { return };
    let cur = severity_color(kind);
    for l in &now {
        painter.line_segment(*l, egui::Stroke::new(1.5, cur));
    }
    let label_at = now.iter().flat_map(|l| l.iter()).fold(egui::pos2(f32::MAX, f32::MAX), |a, p| egui::pos2(a.x.min(p.x), a.y.min(p.y)));
    let mut say = fix_sentence(p);
    match (kind, p.lift) {
        (Trouble::Floating | Trouble::Sunk, Some(l)) => {
            let ok = Color32::from_rgb(110, 220, 120);
            let d = Vec3::Y * l;
            if let Some(after) = box_lines(cam, gt, pi.lo + d, pi.hi + d, z) {
                for (k, seg) in after.iter().enumerate() {
                    // dashed, so the old and new place are told apart
                    let n = 6;
                    for i in (0..n).step_by(2) {
                        let a = seg[0] + (seg[1] - seg[0]) * (i as f32 / n as f32);
                        let b = seg[0] + (seg[1] - seg[0]) * ((i + 1) as f32 / n as f32);
                        painter.line_segment([a, b], egui::Stroke::new(2.0, ok));
                    }
                    let _ = k;
                }
            }
            let base = Vec3::new((pi.lo.x + pi.hi.x) * 0.5, pi.lo.y, (pi.lo.z + pi.hi.z) * 0.5);
            if let (Ok(a), Ok(b)) = (cam.world_to_viewport(gt, base), cam.world_to_viewport(gt, base + d)) {
                let (a, b) = (egui::pos2(a.x / z, a.y / z), egui::pos2(b.x / z, b.y / z));
                painter.arrow(a, b - a, egui::Stroke::new(2.0, ok));
            }
        }
        (Trouble::Twin | Trouble::Outside, _) => {
            let r = now.iter().flat_map(|l| l.iter().copied()).fold(Rect::NOTHING, |r, p| r.union(Rect::from_pos(p)));
            painter.line_segment([r.left_top(), r.right_bottom()], egui::Stroke::new(3.0, SEVERE));
            painter.line_segment([r.right_top(), r.left_bottom()], egui::Stroke::new(3.0, SEVERE));
        }
        _ => {}
    }
    if kind.fix().is_none() {
        say = kind.why().to_string();
    }
    let g = painter.layout(say, egui::FontId::proportional(13.0), TEXT, 320.0);
    let at = egui::pos2(label_at.x.min(view_rect.right() - g.size().x - 14.0).max(view_rect.left() + 6.0), (label_at.y - g.size().y - 12.0).max(view_rect.top() + 6.0));
    let r = Rect::from_min_size(at, g.size()).expand2(vec2(8.0, 4.0));
    painter.rect(r, 5, Color32::from_rgba_unmultiplied(20, 21, 24, 235), egui::Stroke::new(1.0, cur), egui::StrokeKind::Inside);
    painter.galley(at, g, TEXT);
}

/// A note at the one selected thing when it has a problem, with its fix a click away.
#[allow(clippy::too_many_arguments)]
pub fn problem_callout(ctx: &egui::Context, u: &mut UiState, pr: &Problems, ents: &Ents, sel: &Selection, settings: &mut Settings, actions: &mut Actions, cam: &Camera, gt: &GlobalTransform, view_rect: Rect) {
    if sel.ids.len() != 1 || u.drag.is_some() || u.extra.ctx.is_some() || !matches!(u.tool, Tool::Select | Tool::Move | Tool::Rotate) {
        return;
    }
    let id = *sel.ids.iter().next().unwrap();
    let Some(p) = pr.items.iter().filter(|p| p.id == id && !pr.off.contains(&p.kind)).max_by_key(|p| p.kind.severity()).cloned() else { return };
    let Some(pi) = ents.pick.get(&id) else { return };
    let Some(lines) = box_lines(cam, gt, pi.lo, pi.hi, u.zoom) else { return };
    let r = lines.iter().flat_map(|l| l.iter().copied()).fold(Rect::NOTHING, |r, p| r.union(Rect::from_pos(p)));
    if !view_rect.intersects(r) {
        return;
    }
    // under the thing and its handles: the bar beside the selection sits above it
    let bottom = u.hd.screen_box(u.zoom).map_or(r.bottom(), |h| h.bottom().max(r.bottom()));
    // a view narrower than the callout (a large interface): keep the low bound, clamp would panic on min > max
    let lo = view_rect.left_top() + vec2(6.0, 6.0);
    let at = egui::pos2(r.center().x - 150.0, bottom + 10.0).clamp(lo, (view_rect.right_bottom() - vec2(310.0, 90.0)).max(lo));
    let mut fix = false;
    let mut ignore = false;
    let mut hover = false;
    let col = severity_color(p.kind);
    egui::Area::new(egui::Id::new("problem_callout")).order(egui::Order::Middle).fixed_pos(at).constrain_to(view_rect).show(ctx, |ui| {
        egui::Frame::popup(ui.style()).inner_margin(8).stroke(egui::Stroke::new(1.0, col)).show(ui, |ui| {
            ui.set_max_width(300.0_f32.min(view_rect.width() - 28.0).max(160.0));
            ui.horizontal(|ui| {
                let (ir, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                icons::paint(ui.painter(), ir, p.kind.icon(), col, &u.icons);
                ui.label(egui::RichText::new(format!("{} {}", first_upper(p.kind.label()), p.detail)).strong().color(TEXT));
            });
            ui.label(theme::dim(p.kind.why()));
            ui.horizontal(|ui| {
                if let Some(f) = p.kind.fix() {
                    let b = ui.add(egui::Button::new(egui::RichText::new(first_upper(f)).color(Color32::BLACK)).fill(ACCENT)).on_hover_text(format!("{} Отменить — {}", fix_sentence(&p), cmds::kt(Cmd::Undo)));
                    theme::mark(ui.ctx(), "problem:fix", b.rect);
                    hover |= b.hovered();
                    fix = b.clicked();
                }
                let b = ui.small_button("Это не проблема").on_hover_text("Больше не отмечать эту вещь за это");
                theme::mark(ui.ctx(), "problem:ignore", b.rect);
                ignore = b.clicked();
            });
        });
    });
    if hover {
        u.extra.problem_hover = Some((p.id, p.kind));
    }
    if fix {
        actions.push(Action::Problems { fix: Some(vec![p.id]), kind: Some(p.kind.code().to_string()) });
    }
    if ignore {
        ignore_one(settings, &p);
        actions.push(Action::Problems { fix: None, kind: None });
    }
}

pub fn problems_window(ctx: &egui::Context, u: &mut UiState, cx: &mut Cx, bu: &mut crate::build::BuildUi) {
    if !u.extra.problems_open {
        return;
    }
    let mut open = true;
    let mut focus = None;
    let mut fix: Option<(Vec<u64>, Option<Trouble>)> = None;
    let mut rescan = false;
    let mut toggle = None;
    let mut hover: Option<(u64, Trouble)> = None;
    let mut ignore_kind: Option<Trouble> = None;
    let mut ignore_item: Option<work::Problem> = None;
    let mut restore = false;
    egui::Window::new("Проблемы").constrain_to(crate::ui::theme::work_rect()).id(egui::Id::new("problems")).open(&mut open).pivot(egui::Align2::RIGHT_TOP).default_pos(view_corner(u, true)).default_size(crate::ui::theme::fit_size([500.0, 480.0])).resizable(true).show(ctx, |ui| {
        let pr = cx.problems;
        let icons = &u.icons;
        ui.horizontal(|ui| {
            if pr.at_rev.is_none() {
                ui.spinner();
                ui.label(theme::dim("проверяю…"));
            } else {
                ui.label(theme::dim(format!("{} на {} {}", crate::names::count(pr.items.len(), "проблема", "проблемы", "проблем"), pr.by_id.len(), crate::names::plural(pr.by_id.len(), "вещи", "вещах", "вещах"))));
            }
            if ui.button("Проверить заново").clicked() {
                rescan = true;
            }
        });
        ui.label(theme::faint(cmds::fill("То, что в игре будет выглядеть или работать неправильно. Наведите на кнопку — в 3D-виде видно, что она сделает. Любое исправление отменяется {key:edit.undo}.")));
        ui.checkbox(&mut cx.settings.problem_marks, "Значки над вещами в 3D-виде");
        if let Some(text) = bu.heal_offer.clone() {
            ui.add_space(4.0);
            ui.label(theme::dim(text));
            let r = ui.button("Выровнять все").on_hover_text(cmds::fill("Стены пересоберутся по своим рецептам, без швов; один шаг {key:edit.undo}"));
            theme::mark(ui.ctx(), "problems:heal", r.rect);
            if r.clicked() {
                bu.heal_now = true;
            }
        }
        crate::ui::resources::workshop_block(ui, cx.actions, "problems");
        crate::ui::packs::problems_block(ui, cx.actions);
        let mut by_kind: HashMap<Trouble, Vec<&work::Problem>> = HashMap::new();
        for p in &pr.items {
            by_kind.entry(p.kind).or_default().push(p);
        }
        let mut kinds: Vec<Trouble> = Trouble::ALL.to_vec();
        kinds.sort_by_key(|k| std::cmp::Reverse(k.severity()));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            for k in &kinds {
                let n = by_kind.get(k).map(|v| v.len()).unwrap_or(0);
                if theme::chip(ui, icons, Some(k.icon()), k.label(), Some(n), !pr.off.contains(k) && n > 0).on_hover_text("Нажмите — показывать или прятать этот вид").clicked() {
                    toggle = Some(*k);
                }
            }
        });
        ui.separator();
        if pr.items.is_empty() && pr.at_rev.is_some() {
            ui.label(theme::dim("Ничего не найдено."));
        }
        egui::ScrollArea::vertical().auto_shrink([false, false]).max_height(theme::fit_h(360.0, 260.0)).show(ui, |ui| {
            for k in &kinds {
                let Some(list) = by_kind.get(k) else { continue };
                if pr.off.contains(k) {
                    continue;
                }
                let col = severity_color(*k);
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let (ir, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                    icons::paint(ui.painter(), ir, k.icon(), col, icons);
                    ui.label(egui::RichText::new(format!("{} — {}", first_upper(k.label()), list.len())).strong().color(TEXT));
                    ui.label(egui::RichText::new(severity_word(*k)).small().color(col));
                });
                ui.label(theme::dim(k.why()));
                ui.horizontal(|ui| {
                    if let Some(f) = k.fix() {
                        let b = ui.button(format!("{} — все {}", first_upper(f), list.len())).on_hover_text(cmds::fill("Одним шагом; отменить — {key:edit.undo}"));
                        if b.clicked() {
                            fix = Some((list.iter().map(|p| p.id).collect(), Some(*k)));
                        }
                    }
                    if ui.small_button("Не считать это проблемой").on_hover_text("Этот вид больше не проверяется; вернуть — внизу окна").clicked() {
                        ignore_kind = Some(*k);
                    }
                });
                for p in list.iter().take(200) {
                    let row = ui.horizontal(|ui| {
                        ui.add_space(22.0);
                        let name = if p.id == 0 { "Вся карта".to_string() } else { super::overlay::title(cx.ed, cx.cat, p.id) };
                        let name = name.strip_prefix("Вещь: ").unwrap_or(&name).to_string();
                        // the buttons on the right keep their room; the name is cut before them, not under them
                        let sp = ui.spacing().item_spacing.x;
                        let fix_w = p.kind.fix_short().map_or(0.0, |f| ui.painter().layout_no_wrap(f.to_string(), egui::TextStyle::Small.resolve(ui.style()), TEXT).size().x + 2.0 * ui.spacing().button_padding.x + sp);
                        let w = (ui.available_width() - fix_w - 2.0 * (18.0 + sp) - 4.0).max(40.0);
                        let resp = ui.add_sized([w, 18.0], egui::Label::new(format!("{name} — {}", p.detail)).truncate().halign(egui::Align::LEFT).sense(Sense::click())).on_hover_text(format!("№{} · нажмите — показать", p.id));
                        theme::mark(ui.ctx(), format!("problem:row:{}", p.id), resp.rect);
                        if resp.clicked() {
                            focus = Some(p.id);
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let skip = theme::icon_button_sized(ui, icons, Icon::Close, "Это не проблема — больше не отмечать эту вещь", false, true, 18.0);
                            theme::mark(ui.ctx(), format!("problem:skip:{}", p.id), skip.rect);
                            if skip.clicked() {
                                ignore_item = Some((*p).clone());
                            }
                            if theme::icon_button_sized(ui, icons, Icon::Focus, "Показать", false, true, 18.0).clicked() {
                                focus = Some(p.id);
                            }
                            if let Some(f) = p.kind.fix_short() {
                                let b = ui.small_button(f).on_hover_text(format!("{} Отменить — {}", fix_sentence(p), cmds::kt(Cmd::Undo)));
                                theme::mark(ui.ctx(), format!("problem:fix:{}", p.id), b.rect);
                                if b.hovered() {
                                    hover = Some((p.id, p.kind));
                                }
                                if b.clicked() {
                                    fix = Some((vec![p.id], Some(p.kind)));
                                }
                            }
                        });
                    });
                    if row.response.hovered() && hover.is_none() {
                        hover = Some((p.id, p.kind));
                    }
                }
                if list.len() > 200 {
                    ui.label(theme::faint(format!("и ещё {}", list.len() - 200)));
                }
            }
        });
        if let Some(b) = cx.brush {
            crate::brushes::problems_section(ui, icons, cx.actions, b);
        }
        let ignored = cx.settings.problems_ignored_kinds.len() + cx.settings.problems_ignored.len();
        if ignored > 0 {
            ui.horizontal(|ui| {
                let kinds: Vec<&str> = cx.settings.problems_ignored_kinds.iter().filter_map(|c| Trouble::from_code(c)).map(|k| k.label()).collect();
                let mut t = format!("Не считаются проблемой: {} вещ.", cx.settings.problems_ignored.len());
                if !kinds.is_empty() {
                    t += &format!(", виды: {}", kinds.join(", "));
                }
                ui.label(theme::faint(t));
                if ui.small_button("Вернуть всё").clicked() {
                    restore = true;
                }
            });
        }
        ui.collapsing("Как проверяется", |ui| {
            ui.label(theme::faint("Висит — низ выше земли под серединой больше чем на 12 ед. и под ним ничего нет; лампы, флаги, верёвки и подобное висеть могут. Утонула — в земле больше 60 % высоты (камни, пни и корни — больше 95 %); проверяются только ваши вещи: генератор закапывает камни и руины нарочно. Двойник — та же модель ближе 2 ед. За краем — дальше 512 ед. от блоков карты."));
        });
    });
    if hover.is_some() {
        u.extra.problem_hover = hover;
    }
    if !open {
        u.extra.problems_open = false;
    }
    if let Some(k) = toggle {
        cx.actions.push(Action::Ui(crate::actions::UiReq { problems_off: Some(vec![k.code().to_string()]), ..Default::default() }));
    }
    if let Some(k) = ignore_kind {
        if !cx.settings.problems_ignored_kinds.iter().any(|c| c == k.code()) {
            cx.settings.problems_ignored_kinds.push(k.code().to_string());
        }
        rescan = true;
    }
    if let Some(p) = ignore_item {
        ignore_one(cx.settings, &p);
        rescan = true;
    }
    if restore {
        cx.settings.problems_ignored.clear();
        cx.settings.problems_ignored_kinds.clear();
        rescan = true;
    }
    if rescan {
        cx.actions.push(Action::Problems { fix: None, kind: None });
    }
    // a map without a spawn has nothing to show: the click takes the tool that places one
    if focus == Some(0) || fix.as_ref().is_some_and(|f| f.1 == Some(Trouble::NoSpawn)) {
        super::things::take(u, "spawn", None);
        u.tab = super::Tab::Props;
        focus = None;
        fix = None;
    }
    // a door or a button made of blocks is selected by its blocks
    if let Some(id) = focus.filter(|id| !cx.ed.doc.is_point(*id)) {
        cx.actions.push(Action::Mech(crate::mech::MechReq::Select { id, focus: true }));
        focus = None;
    }
    if let Some(id) = focus {
        cx.actions.push(Action::Select { ids: Some(vec![id]), add: false, remove: false, toggle: false, clear: false, min: None, max: None, exact: true });
        cx.actions.push(Action::Focus { ids: Some(vec![id]) });
    }
    if let Some((ids, kind)) = fix {
        cx.actions.push(Action::Problems { fix: Some(ids), kind: kind.map(|k| k.code().to_string()) });
    }
}

// ------------------------------------------------------------------------------------------ statistics

pub fn stats_window(ctx: &egui::Context, u: &mut UiState, cx: &mut Cx) {
    if !u.extra.stats_open {
        return;
    }
    let mut open = true;
    let mut find: Option<Action> = None;
    let where_q = |ids: Option<Vec<u64>>, model: Option<String>, class: Option<String>, tag: Option<String>, site: Option<String>, layer: Option<String>, expr: Option<String>| Action::Where {
        ids,
        model,
        class,
        step: Some(1),
        select_all: false,
        clear: false,
        exact: false,
        tag,
        site,
        layer,
        expr,
    };
    egui::Window::new("Статистика карты").constrain_to(crate::ui::theme::work_rect()).id(egui::Id::new("stats")).open(&mut open).default_pos(view_corner(u, false)).default_size(crate::ui::theme::fit_size([480.0, 480.0])).resizable(true).show(ctx, |ui| {
        let Some(st) = u.extra.stats.clone() else {
            ui.spinner();
            return;
        };
        ui.label(format!("Всего вещей: {} · от генератора {} · моих: добавлено {}, изменено {}, удалено {}", st.total, st.generated, st.added, st.changed, st.removed));
        ui.horizontal(|ui| {
            for (k, t) in ["По видам", "По моделям", "По меткам", "По местам", "Мои правки"].iter().enumerate() {
                let r = ui.selectable_label(u.extra.stats_tab == k, *t);
                theme::mark(ui.ctx(), format!("stats:tab:{k}"), r.rect);
                if r.clicked() {
                    u.extra.stats_tab = k;
                }
            }
        });
        ui.separator();
        ui.label(theme::faint("Нажмите строку — показать все на карте"));
        let row = |ui: &mut egui::Ui, name: &str, n: usize, extra: Option<String>| -> bool {
            let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::click());
            theme::mark(ui.ctx(), format!("stats:row:{name}"), rect);
            if resp.hovered() {
                ui.painter().rect_filled(rect, 3, SURFACE_HI);
            }
            let clip = Rect::from_min_max(rect.min, egui::pos2(rect.right() - 110.0, rect.bottom()));
            ui.painter().with_clip_rect(clip).text(rect.left_center() + vec2(6.0, 0.0), egui::Align2::LEFT_CENTER, name, egui::FontId::proportional(13.0), TEXT);
            ui.painter().text(rect.right_center() - vec2(8.0, 0.0), egui::Align2::RIGHT_CENTER, n.to_string(), egui::FontId::proportional(13.0), ACCENT);
            if let Some(e) = extra {
                ui.painter().text(rect.right_center() - vec2(56.0, 0.0), egui::Align2::RIGHT_CENTER, e, egui::FontId::proportional(11.0), TEXT_DIM);
            }
            resp.clicked()
        };
        egui::ScrollArea::vertical().auto_shrink([false, false]).max_height(theme::fit_h(380.0, 150.0)).show(ui, |ui| match u.extra.stats_tab {
            0 => {
                for (l, n) in &st.by_layer {
                    if row(ui, l.label(), *n, None) {
                        find = Some(where_q(None, None, None, None, None, Some(l.code().to_string()), None));
                    }
                }
            }
            1 => {
                ui.horizontal(|ui| {
                    ui.label(theme::dim(format!("{} разных", st.by_model.len())));
                    if ui.selectable_label(!u.extra.stats_by_name, "по числу").clicked() {
                        u.extra.stats_by_name = false;
                    }
                    if ui.selectable_label(u.extra.stats_by_name, "по имени").clicked() {
                        u.extra.stats_by_name = true;
                    }
                });
                let mut rows: Vec<(String, usize, usize, String)> = st.by_model.iter().map(|(k, n, m)| (k.clone(), *n, *m, work::kind_title(k, cx.cat))).collect();
                if u.extra.stats_by_name {
                    rows.sort_by(|a, b| a.3.to_lowercase().cmp(&b.3.to_lowercase()));
                }
                for (k, n, m, title) in rows.iter().take(1500) {
                    let extra = (*m > 0).then(|| format!("моих {m}"));
                    if row(ui, title, *n, extra) {
                        find = Some(match k.strip_prefix("class:") {
                            Some(c) => where_q(None, None, Some(c.to_string()), None, None, None, None),
                            None => where_q(None, Some(k.clone()), None, None, None, None, None),
                        });
                    }
                }
            }
            2 => {
                if st.by_tag.is_empty() {
                    ui.label(theme::dim("Метки появятся, когда каталог разметит модели."));
                }
                for (t, n) in &st.by_tag {
                    if row(ui, &crate::tagger::label(t), *n, None) {
                        find = Some(where_q(None, None, None, Some(t.clone()), None, None, None));
                    }
                }
            }
            3 => {
                for (s, n) in &st.by_site {
                    if row(ui, s, *n, None) {
                        find = Some(where_q(None, None, None, None, Some(s.clone()), None, None));
                    }
                }
                ui.label(theme::faint("Место — ближайшее из списка мест в пределах 3200 ед."));
            }
            _ => {
                if row(ui, "Добавлено или изменено мной", st.added + st.changed, None) {
                    find = Some(where_q(None, None, None, None, None, None, Some("mine=true".into())));
                }
                if row(ui, "От генератора, не тронуто", st.total - st.added - st.changed, None) {
                    find = Some(where_q(None, None, None, None, None, None, Some("mine=false".into())));
                }
                ui.label(theme::faint(format!("Удалено мной: {} — их на карте уже нет", st.removed)));
                if !st.built.is_empty() {
                    ui.add_space(6.0);
                    ui.label(theme::dim("Постройки «Строить» (блоки, в «вещи» не входят)"));
                    for (k, n, b) in &st.built {
                        row(ui, k, *n, Some(format!("{b} бл.")));
                    }
                }
            }
        });
    });
    if !open {
        u.extra.stats_open = false;
    }
    if let Some(a) = find {
        cx.actions.push(a);
    }
}

// ------------------------------------------------------------------------------------------ history and variants

fn ago(t: u64) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(t);
    let m = now.saturating_sub(t) / 60;
    match m {
        0 => "только что".into(),
        1..=59 => format!("{m} мин назад"),
        60..=1439 => format!("{} ч назад", m / 60),
        _ => format!("{} дн назад", m / 1440),
    }
}

pub fn history_window(ctx: &egui::Context, u: &mut UiState, cx: &mut Cx) {
    if !u.extra.history_open {
        return;
    }
    let mut open = true;
    let mut goto = None;
    egui::Window::new("История").constrain_to(crate::ui::theme::work_rect()).id(egui::Id::new("history")).open(&mut open).pivot(egui::Align2::RIGHT_TOP).default_pos(view_corner(u, true)).default_size(crate::ui::theme::fit_size([360.0, 480.0])).resizable(true).show(ctx, |ui| {
        let h = cx.hist;
        ui.label(theme::dim(format!("Шагов: {} · отменено и можно вернуть: {}", h.undo.len(), h.redo.len())));
        ui.label(theme::faint("Нажмите шаг — вернуть карту к нему; дальше идти тоже можно"));
        egui::ScrollArea::vertical().id_salt("hist").max_height(260.0).auto_shrink([false, true]).show(ui, |ui| {
            let now = h.undo.len();
            let mut line = |ui: &mut egui::Ui, k: usize, label: &str, n: usize, done: bool| {
                let cur = k == now;
                let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), Sense::click());
                if cur {
                    ui.painter().rect_filled(rect, 3, ACCENT_BG);
                } else if resp.hovered() {
                    ui.painter().rect_filled(rect, 3, SURFACE_HI);
                }
                let col = if done { TEXT } else { TEXT_FAINT };
                ui.painter().text(rect.left_center() + vec2(6.0, 0.0), egui::Align2::LEFT_CENTER, label, egui::FontId::proportional(13.0), col);
                if n > 0 {
                    ui.painter().text(rect.right_center() - vec2(6.0, 0.0), egui::Align2::RIGHT_CENTER, format!("{n} шт."), egui::FontId::proportional(11.0), TEXT_DIM);
                }
                if resp.clicked() && !cur {
                    goto = Some(k);
                }
            };
            line(ui, 0, "Начало: карта как открыта", 0, true);
            for (i, g) in h.undo.iter().enumerate() {
                line(ui, i + 1, &g.label, g.changes.len() + g.solids.len(), true);
            }
            for (i, g) in h.redo.iter().rev().enumerate() {
                line(ui, now + i + 1, &g.label, g.changes.len() + g.solids.len(), false);
            }
        });
        ui.separator();
        ui.label(egui::RichText::new("Варианты карты").strong());
        ui.label(theme::faint("Снимок всех вещей; вернуть вариант — один шаг, его можно отменить"));
        ui.horizontal(|ui| {
            let r = ui.add(egui::TextEdit::singleline(&mut u.extra.variant_name).hint_text("название, например «до леса»").desired_width(200.0));
            if std::mem::take(&mut u.extra.variant_focus) {
                r.request_focus();
            }
            let go = ui.button("Сохранить вариант").on_hover_text(cmds::tip(Cmd::Checkpoint, cx.settings)).clicked() || (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
            if go {
                cx.actions.push(Action::Variant { save: Some(u.extra.variant_name.trim().to_string()), restore: None, delete: None, force: false });
                u.extra.variant_name.clear();
                u.extra.refresh_in = 3;
            }
        });
        if u.extra.variants.is_empty() {
            ui.label(theme::dim("Сохранённых вариантов нет."));
        }
        let mut del = None;
        let mut back = None;
        for v in &u.extra.variants {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(&v.name).size(13.0));
                ui.label(theme::faint(format!("{} · {}", ago(v.time), crate::names::count(v.count, "вещь", "вещи", "вещей"))));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if theme::icon_button_sized(ui, &u.icons, Icon::Delete, "Удалить вариант", false, true, 20.0).clicked() {
                        del = Some(v.name.clone());
                    }
                    if ui.small_button("Вернуть").clicked() {
                        back = Some(v.name.clone());
                    }
                });
            });
        }
        if let Some(n) = back {
            cx.actions.push(Action::Variant { save: None, restore: Some(n), delete: None, force: false });
        }
        if let Some(n) = del {
            cx.actions.push(Action::Variant { save: None, restore: None, delete: Some(n), force: false });
            u.extra.refresh_in = 3;
        }
        ui.label(theme::faint(format!("Хранится до {} последних", work::MAX_VARIANTS))).on_hover_text(work::state_dir().join("variants").display().to_string());
    });
    if !open {
        u.extra.history_open = false;
    }
    if let Some(k) = goto {
        cx.actions.push(Action::History { goto: Some(k) });
    }
}

// ------------------------------------------------------------------------------------------ confirm mass delete

pub fn confirm_delete(ctx: &egui::Context, u: &mut UiState, actions: &mut Actions) {
    let Some(ids) = u.extra.confirm_delete.clone() else { return };
    let n = ids.len();
    let mut done = false;
    egui::Modal::new(egui::Id::new("confirm_delete")).show(ctx, |ui| {
        ui.label(egui::RichText::new("Удалить много вещей?").strong().size(16.0));
        ui.label(format!("Выбрано {n}. Удалить все? Отменить можно будет {} или в истории.", cmds::kt(Cmd::Undo)));
        ui.horizontal(|ui| {
            let b = ui.button(egui::RichText::new(format!("Удалить {n}")).color(theme::ERROR));
            theme::mark(ui.ctx(), "delete_many:yes", b.rect);
            if b.clicked() {
                actions.push(Action::Delete { ids: Some(ids.clone()) });
                done = true;
            }
            let c = ui.button("Отмена");
            theme::mark(ui.ctx(), "delete_many:no", c.rect);
            if c.clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                done = true;
            }
        });
    });
    if done {
        u.extra.confirm_delete = None;
    }
}

// ------------------------------------------------------------------------------------------ command palette

enum PalItem {
    Cmd(Cmd),
    Online(crate::collab::room::Pick, &'static str),
    Place(String),
    Bookmark(String),
    Setting(&'static str),
    Model(String),
    Thing(u64),
    Structure(String),
    Mode(crate::modes::Mode),
}

const SETTING_WORDS: &[(&str, &str)] = &[
    ("Кадры в секунду, синхронизация", "fps кадры частота vsync"),
    ("Дальность прорисовки", "дальность туман прорисовка"),
    ("Чувствительность мыши", "мышь чувствительность инверсия"),
    ("Скорость полёта и разгон", "полёт скорость разгон камера"),
    ("Поле зрения", "fov обзор угол"),
    ("Размер интерфейса", "масштаб шрифт интерфейс крупнее"),
    ("Значки сущностей", "значки иконки маркеры"),
    ("Автокопия", "автосохранение автокопия"),
    ("Клавиши: как в Hammer", "hammer горячие клавиши раскладка"),
    ("Разброс при расстановке", "разброс случайно поворот размер копия"),
];

/// Every word of the query starts some word of the text; better when they start the label.
/// In English the label and words are matched as shown too, so either language finds a command.
fn score(q: &[String], label: &str, words: &str) -> Option<i32> {
    let ru = score_in(q, label, words);
    if !crate::lang::en() {
        return ru;
    }
    ru.max(score_in(q, &crate::lang::tr(label), &crate::lang::tr(words)))
}

fn score_in(q: &[String], label: &str, words: &str) -> Option<i32> {
    let l = label.to_lowercase();
    let w = words.to_lowercase();
    let lw: Vec<&str> = l.split(|c: char| !c.is_alphanumeric()).filter(|x| !x.is_empty()).collect();
    let ww: Vec<&str> = w.split(|c: char| !c.is_alphanumeric()).filter(|x| !x.is_empty()).collect();
    let mut s = 0;
    for t in q {
        if lw.iter().any(|x| x.starts_with(t.as_str())) {
            s += 10;
        } else if ww.iter().any(|x| x.starts_with(t.as_str())) {
            s += 6;
        } else if t.chars().count() >= 3 && (l.contains(t.as_str()) || w.contains(t.as_str())) {
            s += 2;
        } else {
            return None;
        }
    }
    if l.starts_with(q.first().map(|x| x.as_str()).unwrap_or("")) {
        s += 3;
    }
    Some(s)
}

pub fn palette(ctx: &egui::Context, u: &mut UiState, cx: &mut Cx, ready: bool) {
    let Some(pal) = u.extra.palette.as_mut() else { return };
    let q: Vec<String> = pal.query.to_lowercase().split_whitespace().map(|s| s.to_string()).collect();
    let (sel_n, props) = (cx.sel.ids.len(), cx.sel.ids.iter().filter(|id| cx.ed.doc.get(**id).and_then(scene::prop_model).is_some()).count());
    let mut items: Vec<(i32, PalItem, String, String, bool)> = Vec::new();
    for d in cmds::DEFS {
        let n = if cmds::brush_verb(d.cmd) { sel_n + cx.brush.map_or(0, |b| b.count) } else { sel_n };
        let ok = cmds::enabled(d.cmd, ready, n, props);
        let sc = if q.is_empty() { Some(0) } else { score(&q, d.label, d.words) };
        if let Some(s) = sc {
            // a tool of another mode is found too, and taking it switches there
            let label = match crate::modes::home_of_cmd(cx.view.mode, d.cmd) {
                Some(m) => format!("{} — переключиться в режим «{}»", d.label, m.def().label),
                None => d.label.to_string(),
            };
            items.push((s + if ok { 1 } else { -5 }, PalItem::Cmd(d.cmd), label, cmds::keys_text(d.cmd, cx.settings), ok));
        }
    }
    for m in crate::modes::MODES {
        if m.mode == cx.view.mode {
            continue;
        }
        let words = crate::mouse::words(&format!("режим работа {} {}", m.words, m.about));
        if let Some(s) = if q.is_empty() { None } else { score(&q, m.label, &words) } {
            items.push((s + 2, PalItem::Mode(m.mode), format!("Переключиться в режим «{}»", m.label), m.mode.key_text(), true));
        }
    }
    if !q.is_empty() {
        crate::collab::room::menu_items(ctx, |mark, text, enabled, tip, pick| {
            let label = format!("Онлайн → {text}");
            let words = format!("править вместе общая правка сеть {tip}");
            if let Some(s) = score(&q, &label, &words) {
                items.push((s + if enabled { 1 } else { -5 }, PalItem::Online(pick, mark), label, String::new(), enabled));
            }
        });
        for (key, _, _) in &cx.places.0 {
            let l = crate::place_label(key);
            if let Some(s) = score(&q, l, "место перелететь телепорт") {
                items.push((s, PalItem::Place(key.clone()), format!("Место: {l}"), String::new(), true));
            }
        }
        for b in &u.extra.bookmarks {
            crate::lang::keep(&b.name);
            if let Some(s) = score(&q, &b.name, "закладка вид камера") {
                items.push((s, PalItem::Bookmark(b.name.clone()), format!("Закладка: {}", b.name), String::new(), true));
            }
        }
        for (l, w) in SETTING_WORDS {
            if let Some(s) = score(&q, l, w) {
                items.push((s - 1, PalItem::Setting(l), format!("Настройка: {l}"), String::new(), true));
            }
        }
        if let Ok(id) = pal.query.trim().trim_start_matches('№').parse::<u64>() {
            if cx.ed.doc.get(id).is_some() && cx.ed.doc.is_point(id) {
                items.push((50, PalItem::Thing(id), format!("№{id}: {}", super::overlay::title(cx.ed, cx.cat, id)), String::new(), true));
            }
        }
        if let Some(cat) = cx.cat {
            for n in cat.structures.keys() {
                crate::lang::keep(n);
                if let Some(s) = score(&q, n, "постройка блоки здание имя") {
                    items.push((s, PalItem::Structure(n.clone()), format!("Постройка: {n}"), String::new(), ready));
                }
            }
            let qs = pal.query.trim().to_lowercase();
            if qs.chars().count() >= 2 {
                if pal.models.0 != qs {
                    let found: Vec<String> = cat.search(&qs, "", "", false).into_iter().take(8).map(|i| i.path.clone()).collect();
                    pal.models = (qs.clone(), found);
                }
                for m in &pal.models.1 {
                    items.push((1, PalItem::Model(m.clone()), format!("Поставить: {}", cat.display(m)), String::new(), ready));
                }
            }
        }
    }
    items.sort_by(|a, b| b.0.cmp(&a.0));
    items.truncate(14);
    if pal.cur >= items.len() {
        pal.cur = items.len().saturating_sub(1);
    }
    let (down, up, enter, esc) = ctx.input(|i| (i.key_pressed(egui::Key::ArrowDown), i.key_pressed(egui::Key::ArrowUp), i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
    if down {
        pal.cur = (pal.cur + 1).min(items.len().saturating_sub(1));
    }
    if up {
        pal.cur = pal.cur.saturating_sub(1);
    }
    let mut chosen: Option<usize> = enter.then_some(pal.cur);
    let mut close = esc;
    let fresh = std::mem::take(&mut pal.fresh);
    let cur = pal.cur;
    egui::Window::new("Найти команду").constrain_to(crate::ui::theme::work_rect()).id(egui::Id::new("palette")).order(egui::Order::Foreground).title_bar(false).collapsible(false).resizable(false).fixed_size([540.0, 10.0]).anchor(egui::Align2::CENTER_TOP, vec2(0.0, 70.0)).show(ctx, |ui| {
        let pal = u.extra.palette.as_mut().unwrap();
        let r = ui.add(egui::TextEdit::singleline(&mut pal.query).hint_text("что сделать или найти: «на землю», «ночь», «хутор», «бочка», «№1234»").desired_width(f32::INFINITY));
        if fresh {
            r.request_focus();
        }
        if r.changed() {
            pal.cur = 0;
        }
        ui.add_space(4.0);
        for (k, (_, item, label, keys, ok)) in items.iter().enumerate() {
            let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
            if let PalItem::Online(_, mark) = item {
                theme::mark(ctx, format!("palette:together:{mark}"), rect);
            }
            if k == cur {
                ui.painter().rect_filled(rect, 3, ACCENT_BG);
            } else if resp.hovered() {
                ui.painter().rect_filled(rect, 3, SURFACE);
            }
            ui.painter().text(rect.left_center() + vec2(8.0, 0.0), egui::Align2::LEFT_CENTER, label, egui::FontId::proportional(13.5), if *ok { TEXT } else { TEXT_FAINT });
            if !keys.is_empty() {
                ui.painter().text(rect.right_center() - vec2(8.0, 0.0), egui::Align2::RIGHT_CENTER, keys, egui::FontId::proportional(11.5), TEXT_DIM);
            }
            if resp.clicked() {
                chosen = Some(k);
            }
        }
        if items.is_empty() {
            ui.label(theme::dim("Ничего не нашлось."));
        }
        ui.label(theme::faint("↑ ↓ — выбрать, Enter — сделать, Esc — закрыть"));
    });
    if let Some(k) = chosen {
        if let Some((_, it, _, _, ok)) = items.into_iter().nth(k) {
            if ok {
                match it {
                    PalItem::Cmd(c) => {
                        match crate::modes::home_of_cmd(cx.view.mode, c) {
                            // the switch puts down whatever is in hand, so the tool is taken after it
                            Some(m) => {
                                u.mode_req = Some(m);
                                u.mode_then = Some(c);
                            }
                            None => u.extra.cmds.push(c),
                        }
                    }
                    PalItem::Online(pick, _) => crate::collab::room::choose(ctx, pick),
                    PalItem::Mode(m) => u.mode_req = Some(m),
                    PalItem::Place(key) => cx.actions.push(Action::Teleport { name: Some(key) }),
                    PalItem::Bookmark(n) => cx.actions.push(Action::Bookmark { save: None, go: Some(n), delete: None }),
                    PalItem::Structure(n) => cx.actions.push(Action::Brush(crate::brushes::BrushReq { op: "select_named".into(), name: Some(n), ..Default::default() })),
                    PalItem::Setting(l) => {
                        if l.contains("Hammer") {
                            u.extra.keys_open = true;
                        } else {
                            u.settings_open = true;
                        }
                    }
                    PalItem::Model(m) => {
                        u.tool = Tool::Place(m);
                        u.tab = Tab::Browser;
                        u.browser.source = browser::Source::Catalog;
                    }
                    PalItem::Thing(id) => {
                        cx.actions.push(Action::Select { ids: Some(vec![id]), add: false, remove: false, toggle: false, clear: false, min: None, max: None, exact: false });
                        cx.actions.push(Action::Focus { ids: Some(vec![id]) });
                    }
                }
                close = true;
            }
        }
    }
    if close {
        u.extra.palette = None;
    }
}

// ------------------------------------------------------------------------------------------ keys sheet

pub const MOUSE: &[(&str, &str)] = &[
    ("{mouse:rdrag}", "осмотреться"),
    ("{mouse:rdrag} + W A S D", "лететь; E/Q или пробел — вверх и вниз, Shift — быстрее"),
    ("{mouse:right}", "меню действий для того, что под курсором"),
    ("{mouse:wheel}", "скорость полёта; при «Поставить» — поворот вещи"),
    ("Ctrl + {mouse:wheel}", "размер кисти"),
    ("Shift + {mouse:left}", "добавить к выбору; рамка — выбрать несколько"),
    ("Alt + {mouse:left}", "копия выбранного в это место; пока держите Alt, каждое нажатие ставит ещё одну"),
    ("Tab", "следующее из того, что под курсором"),
    ("Z / X", "повернуть ставимую вещь"),
    ("Esc", "закрыть меню, закончить инструмент или поиск, снять выбор"),
    ("F12", "снимок экрана"),
];

/// Every key the editor has, by group, in the chosen set.
pub fn sheet_grid(ui: &mut egui::Ui, s: &Settings, salt: &str) {
    key_grid(ui, salt, &key_matches(s, ""));
}

/// Groups of the key sheet: title, then keys and what they do.
pub type KeyRows = Vec<(&'static str, Vec<(String, &'static str)>)>;

/// The lines of the key sheet whose keys, action or its other words hold every word of `find`; groups
/// left empty are dropped.
pub fn key_matches(s: &Settings, find: &str) -> KeyRows {
    let words: Vec<String> = find.split_whitespace().map(str::to_lowercase).collect();
    let fits = |text: String| words_match(&text, &words);
    let mut out: KeyRows = vec![("Мышь и особые", MOUSE.iter().filter(|(k, v)| fits(crate::mouse::words(&format!("{k} {v}")))).map(|(k, v)| (cmds::fill(k), *v)).collect())];
    for g in super::keybind::GROUPS {
        let rows = cmds::DEFS
            .iter()
            .filter(|d| super::keybind::in_group(d, g))
            .map(|d| (cmds::keys_text(d.cmd, s), d))
            .filter(|(k, d)| fits(if crate::lang::en() { format!("{k} {} {} {} {}", d.label, d.words, crate::lang::tr(d.label), crate::lang::tr(d.words)) } else { format!("{k} {} {}", d.label, d.words) }))
            .map(|(k, d)| (k, d.label))
            .collect();
        out.push((g.0, rows));
    }
    out.retain(|g| !g.1.is_empty());
    out
}

/// Every word of `words` (lower case) starts a word of `text`: «тени» finds «тени ламп», not «растения».
/// A word with a sign in it, like «ctrl+s», is looked for anywhere.
pub fn words_match(text: &str, words: &[String]) -> bool {
    let t = text.to_lowercase();
    let own: Vec<&str> = t.split_whitespace().map(|w| w.trim_start_matches(|c: char| !c.is_alphanumeric())).collect();
    words.iter().all(|w| own.iter().any(|o| o.starts_with(w.as_str())) || (w.chars().any(|c| !c.is_alphanumeric()) && t.contains(w.as_str())))
}

pub fn key_grid(ui: &mut egui::Ui, salt: &str, rows: &KeyRows) {
    // the key column takes what it needs; the words wrap in the rest instead of widening the window
    let room = ui.available_width();
    egui::Grid::new(salt).num_columns(2).spacing([16.0, 4.0]).max_col_width((room - 150.0).max(160.0)).striped(true).show(ui, |ui| {
        for (title, lines) in rows {
            ui.label(egui::RichText::new(*title).strong().color(ACCENT));
            ui.end_row();
            for (k, label) in lines {
                ui.label(if k.is_empty() { theme::faint("—") } else { egui::RichText::new(k).strong().size(13.0) });
                let r = ui.add(egui::Label::new(egui::RichText::new(*label).size(13.0)).wrap());
                theme::mark(ui.ctx(), format!("{salt}:key:{label}"), r.rect);
                ui.end_row();
            }
        }
    });
}

pub fn keys_window(ctx: &egui::Context, u: &mut UiState, s: &mut Settings) {
    if !u.extra.keys_open {
        return;
    }
    let mut open = true;
    let shown = egui::Window::new("Клавиши").constrain_to(crate::ui::theme::work_rect()).id(egui::Id::new("keys_sheet")).open(&mut open).default_pos(view_corner(u, false)).default_size(crate::ui::theme::fit_size([560.0, 560.0])).resizable(true).show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.label(theme::dim("Набор клавиш"));
            if ui.selectable_label(s.hotkeys != "hammer", "Обычные").clicked() {
                s.hotkeys = "default".into();
            }
            if ui.selectable_label(s.hotkeys == "hammer", "Как в Hammer").on_hover_text("Клавиши Hammer: Shift+S, Shift+E, H / Ctrl+H / U, Ctrl+E, Ctrl+U, Alt+P, Alt+Enter, [ ]. Свои клавиши — в «Настройках», раздел «Клавиши»").clicked() {
                s.hotkeys = "hammer".into();
            }
        });
        egui::ScrollArea::vertical().auto_shrink([false, false]).max_height(theme::fit_h(500.0, 110.0)).show(ui, |ui| sheet_grid(ui, s, "sheet"));
    });
    if let Some(w) = shown {
        theme::mark(ctx, "keys:sheet", w.response.rect);
    }
    if !open {
        u.extra.keys_open = false;
    }
}

// ------------------------------------------------------------------------------------------ hints

/// What to tell in the status line now, from the tool and the selection.
pub fn hint(u: &UiState, sel: usize, finder: bool, s: &Settings, mode: crate::modes::Mode) -> Option<String> {
    if !s.hints {
        return None;
    }
    let k = |c: Cmd| cmds::keys_text(c, s);
    if finder {
        return Some(format!("{} и {} — к следующему и предыдущему · Esc — закончить поиск", k(Cmd::WhereNext), k(Cmd::WherePrev)));
    }
    // in a work mode with nothing in hand: its number keys
    if u.tool == Tool::Select && sel == 0 {
        if let Some(line) = super::modebar::keys_line(mode, u.simple && !u.mode_more) {
            return Some(cmds::fill(&line));
        }
    }
    let line = match &u.tool {
        Tool::Select | Tool::Move | Tool::Rotate => match sel {
            0 => format!("{{mouse:left}} по вещи — выбрать · {{mouse:right}} — меню · {} — найти команду", k(Cmd::Palette)),
            1 => format!(
                "{} двигать · {} вращать · {} на землю · {} где ещё такие · {{mouse:right}} — всё остальное",
                k(Cmd::ToolMove),
                k(Cmd::ToolRotate),
                k(Cmd::Ground),
                k(Cmd::Where)
            ),
            n => format!("{n} выбрано · {} группа · Alt + {{mouse:left}} — копия сюда · {{mouse:right}} — «сделать естественно»", k(Cmd::Group)),
        },
        Tool::Place(m) if m.is_empty() => "Выберите модель в каталоге справа, потом нажимайте {mouse:left} по земле".into(),
        Tool::Place(_) => format!(
            "{{mouse:left}} — поставить · {{mouse:wheel}}, Z/X — поворот · {} · Esc — хватит",
            if s.place_vary { "разброс включён" } else { "разброс поворота и размера — в настройках" }
        ),
        _ => return None,
    };
    Some(cmds::fill(&line))
}
