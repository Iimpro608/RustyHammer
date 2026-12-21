//! Editor settings: kept in `settings.json` beside the other caches (or where WF_SETTINGS points),
//! applied to the window, camera and autosave whenever they change.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy::window::{PresentMode, PrimaryWindow};
use serde::{Deserialize, Serialize};

use crate::editor::ViewState;
use crate::{Autosave, CamCtl, MainCam};

#[derive(Serialize, Deserialize, Clone, Default, PartialEq, Debug)]
#[serde(default)]
pub struct SavedServer {
    pub addr: String,
    pub user: String,
    pub server_name: String,
    pub fingerprint: String,
    pub last: u64,
}

#[derive(Resource, Serialize, Deserialize, Clone, PartialEq, Debug)]
#[serde(default)]
pub struct Settings {
    /// Frames per second at most; 0 — no limit.
    pub fps_limit: u32,
    pub vsync: bool,
    /// Limit while the window is not in front; 0 — same as in front.
    pub background_fps: u32,
    /// Lamp shadows are cut while the map is too heavy for them (status line says so); off — never.
    pub shadow_auto_cut: bool,
    /// Normal maps and surface shine in the 3D view; off disables both for all materials so nothing extra loads.
    pub material_relief: bool,
    /// Camera far plane, units.
    pub draw_distance: f32,
    /// Trees and bushes beyond this are not drawn; 0 — all.
    pub foliage_distance: f32,
    /// Picture preset last picked, index into PRESETS plus one; 0 — none picked.
    pub preset: u8,
    /// The first-start pick of the preset is done, or a preset was picked by hand before it.
    pub preset_auto: bool,
    pub mouse_sens: f32,
    pub invert_y: bool,
    /// Flying speed at start, units per second.
    pub fly_speed: f32,
    /// Seconds to reach full speed; 0 — at once.
    pub fly_accel: f32,
    pub fov: f32,
    pub ui_scale: f32,
    pub autosave_min: u32,
    pub markers: bool,
    /// Multiplier on the size of entity markers.
    pub marker_size: f32,
    /// Markers further than this are not drawn, units.
    pub marker_range: f32,
    pub legend: bool,
    /// "default" or "hammer".
    pub hotkeys: String,
    /// Keys the user gave commands over the chosen set.
    pub keys: crate::cmds::UserKeys,
    /// Buttons beside the selection in the 3D view.
    pub float_bar: bool,
    /// Hints in the status line that follow what is going on.
    pub hints: bool,
    /// Buttons show the key that does the same, in a small cap.
    pub key_caps: bool,
    /// The guided tour was seen (finished or skipped).
    pub tour_done: bool,
    /// Where each lesson of «Обучение» stopped.
    pub lessons: crate::lessons::ProgressMap,
    /// A tool taken for the first time offers its lesson. Unset: on, except when the editor is driven
    /// through the control port, so checks of other things never meet the offer.
    pub lesson_offers: Option<bool>,
    /// Tool rows whose lesson was offered already.
    pub lessons_offered: Vec<String>,
    /// A door, a window or any model pushed into a wall gets its opening as it goes in (Shift: not this time).
    pub cut_for_models: bool,
    /// Each placed copy gets its own turn and size.
    pub place_vary: bool,
    /// Up to this many degrees either way.
    pub vary_yaw: f32,
    /// Size spread, share: 0.1 = 0.9 to 1.1.
    pub vary_scale: f32,
    /// A dragged thing slides over the surface under it instead of moving in the air.
    pub surface_snap: bool,
    /// Problem markers over the 3D view.
    pub problem_marks: bool,
    /// Where NavGen.exe is; empty — its usual place.
    pub navgen_exe: String,
    /// «Собрать навигацию» in «Собрать карту»: NavGen makes the .nav after each good build.
    pub build_nav: bool,
    /// A moved or copied building takes the things inside and on it along.
    pub take_along: bool,
    /// Degrees per step when blocks are turned by the ring; Ctrl turns them freely.
    pub block_turn: f32,
    /// The simple layout: the few everyday tools; the rest under «Ещё инструменты» and Ctrl+K.
    pub simple: bool,
    /// Command ids pinned to the tool strip from «Ещё инструменты».
    pub pinned: Vec<String>,
    /// Card sections the owner opened or shut against their default, by the card's name for them.
    pub card_folds: Vec<String>,
    /// Multiplier on the move and turn handles, drawn size and grab area alike.
    pub handle_size: f32,
    /// The layer switches stay on screen as a small window.
    pub layers_pinned: bool,
    /// How the work area is shared: "3d", "top" (the 3D view and the view from above side by side) or "four".
    pub view_layout: String,
    /// The layout with flat views the top bar's switch brings back.
    pub view_layout_split: String,
    /// Width of the docked flat views' column and height of their lower row, points.
    pub view2d_w: f32,
    pub view2d_h: f32,
    /// Last address joined for shared editing, and the name given there.
    pub collab_addr: String,
    pub collab_name: String,
    pub server_addr: String,
    pub server_user: String,
    pub servers: Vec<SavedServer>,
    /// Problem kinds (codes) the owner said are not problems.
    pub problems_ignored_kinds: Vec<String>,
    /// Single things whose problems are not counted, as "id:kind".
    pub problems_ignored: Vec<String>,
    /// Maps open in the even editor light instead of their own night and weather. Never written into a map.
    pub daylight: bool,
    /// The note about editing a dark map in even light was read.
    pub daylight_hint_seen: bool,
    /// The offer to show a map with its own weather in the game light was answered.
    pub game_view_hint_seen: bool,
    /// Lines on the ground of the 3D view every few metres, with the edge of the map.
    pub ground_grid: bool,
    /// While a block is drawn, pulled or moved: a grid of the snapping step where the work goes on, and the point it snaps to.
    pub work_grid: bool,
    /// Length, width and height along the edges of a block drawn, pulled or selected, and how far a move went.
    pub block_sizes: bool,
    /// Folder of «Наборы» picked by the owner; empty — Documents/RustyHammer/packs.
    pub library_dir: String,
    /// «Клавиши сейчас» at the bottom left of the view is open; folded it is one line.
    pub keys_panel: bool,
    /// «не возвращать»: a model taken from the large catalogue closes it for good, not until it is placed.
    pub big_stay_closed: bool,
    /// A dragged or drawn block, side, corner or thing lands flush on a neighbour's face, on its level or on the ground when it comes near; Ctrl ignores it.
    pub stick: bool,
    /// While a drag or a placement is held the camera still flies, turns and zooms.
    pub move_while_placing: bool,
    /// «Рельеф»: blocks stop the brush, the ground behind a wall is not changed.
    pub brush_walls: bool,
    /// The tool column and the side panel go semi-transparent while the pointer is away from them. Unset: on,
    /// except when the editor is driven through the control port, so checks of other things see them opaque.
    pub fade_panels: Option<bool>,
    /// «Порядок» and «Показывать» of the material window, as `faces::MatOrder::code` and `MatShow::code` give them.
    pub mat_order: String,
    pub mat_show: String,
    /// «Rusty Hammer» and what is being done, in the Discord profile.
    pub discord: bool,
    /// The status names the open map by its file name.
    pub discord_map: bool,
    /// «Онлайн»: the others as heads where their cameras are; off — a coloured ball.
    pub peer_heads: bool,
    /// Interface language, "ru" or "en"; unset — see `lang::initial`. Left out of the file while unset.
    #[serde(skip_serializing_if = "Option::is_none", deserialize_with = "lang_field")]
    pub lang: Option<String>,
    /// «Накрыть сверху»: the slab's settings last used.
    pub cover: crate::cover::Opts,
    /// «Сузить кверху»: the insets last used.
    pub taper: crate::taper::Opts,
    /// A helper program on this computer may look at and change the open map (assist.rs). Off until turned on.
    pub assist: bool,
}

/// A hand-edited `lang` that is not a string is dropped alone instead of failing the whole file.
fn lang_field<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Ok(serde_json::Value::deserialize(d)?.as_str().map(str::to_string))
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            fps_limit: 0,
            vsync: true,
            background_fps: 15,
            shadow_auto_cut: true,
            material_relief: true,
            draw_distance: 60000.0,
            foliage_distance: 0.0,
            preset: 0,
            preset_auto: false,
            mouse_sens: 1.0,
            invert_y: false,
            fly_speed: 600.0,
            fly_accel: 0.0,
            fov: 62.0,
            ui_scale: 1.0,
            autosave_min: 3,
            markers: true,
            marker_size: 1.0,
            marker_range: 3500.0,
            legend: false,
            hotkeys: "default".into(),
            keys: Default::default(),
            float_bar: true,
            hints: true,
            key_caps: true,
            tour_done: false,
            lessons: Default::default(),
            lesson_offers: None,
            lessons_offered: Vec::new(),
            cut_for_models: true,
            place_vary: false,
            vary_yaw: 180.0,
            vary_scale: 0.1,
            surface_snap: false,
            problem_marks: true,
            navgen_exe: String::new(),
            build_nav: false,
            take_along: true,
            block_turn: 15.0,
            simple: true,
            pinned: Vec::new(),
            card_folds: Vec::new(),
            handle_size: 1.0,
            layers_pinned: false,
            view_layout: "3d".into(),
            view_layout_split: "top".into(),
            view2d_w: 560.0,
            view2d_h: 340.0,
            collab_addr: String::new(),
            collab_name: String::new(),
            server_addr: String::new(),
            server_user: String::new(),
            servers: Vec::new(),
            problems_ignored_kinds: Vec::new(),
            problems_ignored: Vec::new(),
            daylight: false,
            daylight_hint_seen: false,
            game_view_hint_seen: false,
            ground_grid: false,
            work_grid: true,
            block_sizes: true,
            library_dir: String::new(),
            keys_panel: true,
            big_stay_closed: false,
            stick: true,
            move_while_placing: true,
            brush_walls: true,
            fade_panels: None,
            mat_order: String::new(),
            mat_show: String::new(),
            discord: true,
            discord_map: true,
            peer_heads: true,
            lang: None,
            cover: Default::default(),
            taper: Default::default(),
            assist: false,
        }
    }
}

/// Writes beside the target and renames over it, so a failed write leaves the old file whole.
pub fn write_atomic(f: &std::path::Path, text: &str) -> Result<(), String> {
    if let Some(d) = f.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    let tmp = f.with_extension("tmp-write");
    std::fs::write(&tmp, text).map_err(|e| format!("{}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, f).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("{}: {e}", f.display())
    })
}

pub const FPS_CHOICES: [u32; 5] = [30, 60, 120, 144, 0];

/// «Размер интерфейса» range. Past 125 % the tool column and the side panel leave too little of the view at
/// 1280×800; a larger size saved by an older build opens at 125 %.
pub const UI_SCALE_MIN: f32 = 0.75;
pub const UI_SCALE_MAX: f32 = 1.25;

/// Picture presets: name, draw distance, trees and bushes up to (0 — all), shadow setting of
/// «Как в игре (быстро)» (index into `lit::QUALITY`).
pub const PRESETS: [(&str, f32, f32, usize); 3] = [("Низко", 20000.0, 3000.0, 0), ("Средне", 40000.0, 6000.0, 1), ("Высоко", 60000.0, 0.0, 2)];

impl Settings {
    /// The preset whose figures the settings still have.
    pub fn preset_on(&self) -> Option<usize> {
        let i = (self.preset as usize).checked_sub(1)?;
        let p = PRESETS.get(i)?;
        (self.draw_distance == p.1 && self.foliage_distance == p.2).then_some(i)
    }
}

pub fn file() -> PathBuf {
    std::env::var_os("WF_SETTINGS").map(PathBuf::from).unwrap_or_else(|| crate::catalog::cache_dir().join("settings.json"))
}

impl Settings {
    pub fn remember_server(&mut self, server: SavedServer) {
        self.servers.retain(|s| s.addr != server.addr);
        self.servers.insert(0, server);
        self.trim_servers();
    }

    fn trim_servers(&mut self) {
        self.servers.sort_by_key(|s| std::cmp::Reverse(s.last));
        let mut seen = std::collections::HashSet::new();
        self.servers.retain(|s| seen.insert(s.addr.clone()));
        self.servers.truncate(12);
    }

    pub fn load() -> Settings {
        let text = std::fs::read_to_string(file()).ok();
        let mut s = text.as_deref().and_then(|t| serde_json::from_str::<Settings>(t).ok()).unwrap_or_default().clamped();
        set_material_relief(s.material_relief);
        crate::content::library::choose_root(Some(PathBuf::from(s.library_dir.trim())));
        // a file that is there but unreadable is still an existing user's: no first-start language pick
        let (lang, picked) = crate::lang::initial(s.lang.as_deref(), std::fs::metadata(file()).is_ok());
        crate::lang::set(lang);
        if picked {
            s.lang = Some(lang.code().into());
        }
        s
    }

    pub fn save(&self) -> Result<(), String> {
        write_atomic(&file(), &serde_json::to_string_pretty(self).unwrap_or_default())
    }

    pub fn clamped(mut self) -> Settings {
        self.trim_servers();
        self.draw_distance = self.draw_distance.clamp(2000.0, 200000.0);
        self.foliage_distance = self.foliage_distance.clamp(0.0, 30000.0);
        self.mouse_sens = self.mouse_sens.clamp(0.1, 5.0);
        self.fly_speed = self.fly_speed.clamp(25.0, 20000.0);
        self.fly_accel = self.fly_accel.clamp(0.0, 2.0);
        self.fov = self.fov.clamp(30.0, 110.0);
        self.ui_scale = self.ui_scale.clamp(UI_SCALE_MIN, UI_SCALE_MAX);
        self.autosave_min = self.autosave_min.clamp(1, 60);
        self.marker_size = self.marker_size.clamp(0.5, 2.5);
        self.handle_size = self.handle_size.clamp(0.75, 2.0);
        self.marker_range = self.marker_range.clamp(500.0, 20000.0);
        self.background_fps = self.background_fps.min(144);
        self.vary_yaw = self.vary_yaw.clamp(0.0, 180.0);
        self.vary_scale = self.vary_scale.clamp(0.0, 0.5);
        self.cover = self.cover.clone().clamped();
        self.taper = self.taper.clone().clamped();
        if !matches!(self.view_layout.as_str(), "3d" | "top" | "four") {
            self.view_layout = "3d".into();
        }
        if !matches!(self.view_layout_split.as_str(), "top" | "four") {
            self.view_layout_split = "top".into();
        }
        self.view2d_w = self.view2d_w.clamp(160.0, 4000.0);
        self.view2d_h = self.view2d_h.clamp(120.0, 3000.0);
        if self.hotkeys != "hammer" {
            self.hotkeys = "default".into();
        }
        self.lang = self.lang.as_deref().and_then(crate::lang::Lang::parse).map(|l| l.code().into());
        self
    }

    /// The whole set as JSON for the control port.
    pub fn json(&self) -> serde_json::Value {
        serde_json::to_value(self).unwrap_or_default()
    }

    /// Fields from JSON over this set; unknown keys are an error so a typo does not pass silently.
    pub fn merged(&self, patch: &serde_json::Map<String, serde_json::Value>) -> Result<Settings, String> {
        let mut v = self.json();
        let obj = v.as_object_mut().unwrap();
        for (k, x) in patch {
            if !obj.contains_key(k) && k != "lang" {
                return Err(format!("нет настройки {k}"));
            }
            if k == "lang" && !x.is_null() && x.as_str().and_then(crate::lang::Lang::parse).is_none() {
                return Err(format!("язык {x}: ru или en"));
            }
            obj.insert(k.clone(), x.clone());
        }
        serde_json::from_value::<Settings>(v).map(|s| s.clamped()).map_err(|e| e.to_string())
    }
}

/// Pushes changed settings into the window, camera, view and autosave.
pub fn apply(
    set: Res<Settings>,
    mut last: Local<Option<Settings>>,
    mut win: Query<&mut Window, With<PrimaryWindow>>,
    mut cam: Query<&mut Projection, With<MainCam>>,
    mut view: ResMut<ViewState>,
    mut ctl: ResMut<CamCtl>,
    mut autosave: ResMut<Autosave>,
    mut brush: Option<ResMut<crate::brushes::BrushSel>>,
    mut brushes: Option<ResMut<crate::brushes::Brushes>>,
    lit: Option<ResMut<crate::lit::Lit>>,
) {
    let first = last.is_none();
    if !first && last.as_ref() == Some(&*set) {
        return;
    }
    let prev = last.clone().unwrap_or_default();
    if let Ok(mut w) = win.single_mut() {
        let pm = if set.vsync { PresentMode::AutoVsync } else { PresentMode::AutoNoVsync };
        if w.present_mode != pm {
            w.present_mode = pm;
        }
    }
    for mut p in cam.iter_mut() {
        if let Projection::Perspective(pp) = &mut *p {
            pp.fov = set.fov.to_radians();
            pp.far = set.draw_distance;
        }
    }
    if first || prev.foliage_distance != set.foliage_distance {
        view.foliage_distance = set.foliage_distance;
    }
    if first || prev.fly_speed != set.fly_speed {
        ctl.speed = set.fly_speed;
    }
    // a preset sets the light's shadows once when picked; the light panel may change them after
    if !first && prev.preset != set.preset {
        if let (Some(mut lit), Some(p)) = (lit, (set.preset as usize).checked_sub(1).and_then(|i| PRESETS.get(i))) {
            lit.set_quality(p.3);
        }
    }
    autosave.every = Duration::from_secs(set.autosave_min as u64 * 60);
    if !first && prev.lang != set.lang {
        // cleared: the language the next start would pick for an existing settings file
        let l = set.lang.as_deref().and_then(crate::lang::Lang::parse).unwrap_or_else(|| crate::lang::initial(None, true).0);
        crate::lang::set(l);
    }
    if first || prev.material_relief != set.material_relief {
        set_material_relief(set.material_relief);
    }
    if !first && prev.take_along != set.take_along {
        if let Some(b) = brush.as_mut().filter(|b| b.take_along != set.take_along) {
            b.take_along = set.take_along;
            if let Some(bs) = brushes.as_mut() {
                bs.rev += 1;
            }
        }
    }
    if !first {
        if let Err(e) = set.save() {
            warn!("settings not saved: {e}");
        }
    }
    *last = Some(set.clone());
}

/// True while the first-start preset pick counts frames; keeps the editor drawing.
pub static PICKING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

static MATERIAL_RELIEF: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

pub fn material_relief() -> bool {
    MATERIAL_RELIEF.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn set_material_relief(on: bool) {
    MATERIAL_RELIEF.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// Below this at Средне the first start falls back to Низко; 50 leaves room for 60 Hz vsync.
const PICK_MIN_FPS: f32 = 50.0;

#[derive(Default)]
pub struct Pick {
    from: Option<Instant>,
    last: Option<Instant>,
    frames: Vec<f32>,
}

/// First start: Средне, then 2 seconds of frames once the map is up; a machine whose median frame
/// is slower than PICK_MIN_FPS there gets Низко (the median, so a stray hitch does not decide it). Высоко is never picked by itself: «Как в игре (быстро)» at Высоко
/// costs several times Средне. Rigs with a fixed light quality or a hidden window are left alone
/// unless WF_AUTO_PRESET=1.
pub fn auto_preset(
    mut st: Local<Pick>,
    mut set: ResMut<Settings>,
    loaded: Res<crate::Loaded>,
    lit: Option<Res<crate::lit::Lit>>,
    win: Query<&Window, With<PrimaryWindow>>,
) {
    use std::sync::atomic::Ordering;
    if set.preset_auto {
        return;
    }
    let allowed = match std::env::var("WF_AUTO_PRESET").ok().as_deref() {
        Some("1") => true,
        Some("0") => false,
        _ => std::env::var_os("WF_LIGHT_QUALITY").is_none() && win.single().is_ok_and(|w| w.visible),
    };
    if !allowed {
        return;
    }
    if set.preset != 0 && st.from.is_none() {
        set.preset_auto = true;
        return;
    }
    let Some(at) = loaded.at else { return };
    if !loaded.done || at.elapsed() < Duration::from_secs(1) || lit.as_ref().is_some_and(|l| l.busy()) {
        return;
    }
    let Some(from) = st.from else {
        let p = PRESETS[1];
        set.preset = 2;
        set.draw_distance = p.1;
        set.foliage_distance = p.2;
        st.from = Some(Instant::now() + Duration::from_millis(500));
        PICKING.store(true, Ordering::Relaxed);
        return;
    };
    if Instant::now() < from {
        return;
    }
    let now = Instant::now();
    if let Some(t) = st.last.replace(now) {
        st.frames.push(now.duration_since(t).as_secs_f32());
    }
    if from.elapsed() < Duration::from_secs(2) || st.frames.is_empty() {
        return;
    }
    st.frames.sort_by(f32::total_cmp);
    let fps = 1.0 / st.frames[st.frames.len() / 2].max(1e-4);
    let min = std::env::var("WF_AUTO_PRESET_MIN_FPS").ok().and_then(|v| v.parse().ok()).unwrap_or(PICK_MIN_FPS);
    if fps < min {
        let p = PRESETS[0];
        set.preset = 1;
        set.draw_distance = p.1;
        set.foliage_distance = p.2;
    }
    set.preset_auto = true;
    PICKING.store(false, Ordering::Relaxed);
    info!("first-start preset: {} at {fps:.0} fps", PRESETS[set.preset as usize - 1].0);
}

/// Sleeps out the rest of the frame when a limit is set: in front the FPS limit, behind other windows
/// or minimised the background one.
pub fn limit(set: Res<Settings>, win: Query<&Window, With<PrimaryWindow>>, mut last: Local<Option<Instant>>) {
    let focused = win.single().map(crate::input::in_front).unwrap_or(true);
    // the first-start pick measures the machine, not the limit
    let picking = PICKING.load(std::sync::atomic::Ordering::Relaxed);
    let fps = if picking { 0 } else if !focused && set.background_fps > 0 { set.background_fps } else { set.fps_limit };
    let now = Instant::now();
    if fps > 0 {
        if let Some(t) = *last {
            let want = Duration::from_secs_f64(1.0 / fps as f64);
            let spent = now.duration_since(t);
            if spent < want {
                std::thread::sleep(want - spent);
            }
        }
    }
    *last = Some(Instant::now());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn merge_rejects_unknown() {
        let s = Settings::default();
        let mut m = serde_json::Map::new();
        m.insert("fps_limt".into(), 60.into());
        assert!(s.merged(&m).is_err());
        let mut m = serde_json::Map::new();
        m.insert("fov".into(), 500.0.into());
        assert_eq!(s.merged(&m).unwrap().fov, 110.0);
    }

    #[test]
    fn old_file_without_fields_loads() {
        let s: Settings = serde_json::from_str(r#"{"fps_limit": 60}"#).unwrap();
        assert_eq!(s.fps_limit, 60);
        assert_eq!(s.fov, 62.0);
        assert!(s.material_relief);
        assert!(s.discord && s.discord_map, "the Discord status is on until turned off");
    }

    #[test]
    fn material_relief_toggles_through_merge() {
        let mut m = serde_json::Map::new();
        m.insert("material_relief".into(), false.into());
        let s = Settings::default().merged(&m).unwrap();
        assert!(!s.material_relief);
    }

    #[test]
    fn view_layout_is_kept_and_a_wrong_one_opens_as_3d_only() {
        let s: Settings = serde_json::from_str(r#"{"view_layout": "four", "view2d_w": 10}"#).unwrap();
        let s = s.clamped();
        assert_eq!((s.view_layout.as_str(), s.view2d_w), ("four", 160.0));
        let s: Settings = serde_json::from_str(r#"{"view_layout": "sideways", "view_layout_split": "3d"}"#).unwrap();
        let s = s.clamped();
        assert_eq!((s.view_layout.as_str(), s.view_layout_split.as_str()), ("3d", "top"));
        assert_eq!(Settings::default().view_layout, "3d");
    }

    #[test]
    fn interface_size_over_125_opens_at_125() {
        for (saved, opens) in [(1.5, 1.25), (2.0, 1.25), (1.25, 1.25), (1.1, 1.1), (0.5, 0.75)] {
            let s: Settings = serde_json::from_str(&format!(r#"{{"ui_scale": {saved}}}"#)).unwrap();
            assert_eq!(s.clamped().ui_scale, opens, "saved {saved}");
        }
        let mut m = serde_json::Map::new();
        m.insert("ui_scale".into(), 1.5.into());
        assert_eq!(Settings::default().merged(&m).unwrap().ui_scale, UI_SCALE_MAX);
    }
}
