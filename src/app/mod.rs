//! Rusty Hammer as a program rather than a Widows Field tool: which map is open and in what mode, the
//! start screen, opening and closing maps, «Сохранить как», recent maps, the data folder and the
//! window's name and icon. The map itself is still loaded by `start_reload` and edited by the rest.

pub mod data;
pub mod files;
pub mod history;
pub mod newmap;
pub mod project;
pub mod recent;
pub mod time;
pub mod version;

use std::path::{Path, PathBuf};
use std::sync::{Mutex, mpsc};
use std::time::{Instant, SystemTime};

use bevy::prelude::*;
use bevy::window::{FileDragAndDrop, PrimaryWindow};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::actions::{Action, ActionResult, Actions};
use crate::editor::{EntRoot, Editor, WorldPart};
use crate::{AppPaths, Loaded};

pub const NAME: &str = "Rusty Hammer";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
pub const AUTHOR: &str = "IOBI";
pub const GITHUB: &str = "https://github.com/Iimpro608";

/// A folder shipped with the program (`scripts`, `assets/icons`): next to the exe in an installed copy,
/// a few levels up from a cargo build, else (developer builds only) the source tree it was built from.
/// `probe` is a file that must be inside, so an unrelated folder of the same name is skipped.
pub fn resource_dir(rel: &str, probe: &str) -> Option<PathBuf> {
    let mut c = Vec::new();
    if let Some(exe) = std::env::current_exe().ok().map(|p| p.canonicalize().unwrap_or(p)) {
        c.extend(exe.ancestors().skip(1).take(6).map(|d| d.join(rel)));
    }
    // a published copy carries what it needs; on someone else's machine the build machine's tree means nothing
    if !version::published() {
        c.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(rel));
    }
    c.into_iter().find(|d| d.join(probe).is_file()).map(|d| d.to_string_lossy().trim_start_matches(r"\\?\").into())
}

/// How the open map is saved.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MapMode {
    /// The Widows Field generator's working copy: saving also records the owner's edits (edits.py).
    WorkingCopy,
    /// Any other VMF: written back to its own file, the previous version kept as a backup.
    Plain,
}

impl MapMode {
    pub fn code(self) -> &'static str {
        match self {
            MapMode::WorkingCopy => "working_copy",
            MapMode::Plain => "plain",
        }
    }

    /// Short name for the status line and what it means.
    pub fn label(self) -> (&'static str, &'static str) {
        match self {
            MapMode::WorkingCopy => (
                "Рабочая копия генератора",
                "Карта из генератора Вдовьего поля. «Сохранить» пишет файл и записывает ваши правки, чтобы они пережили пересборку карты",
            ),
            MapMode::Plain => ("Обычная карта", "«Сохранить» пишет прямо в этот файл; прежняя версия уходит в резервные копии. Правки для генератора не записываются"),
        }
    }
}

/// What to do once the unsaved-changes question is answered.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "then", rename_all = "snake_case", deny_unknown_fields)]
pub enum After {
    Open { path: PathBuf },
    WorkingCopy,
    /// The working copy made anew by edits.py from the generator's base and the recorded edits.
    Rebuild,
    Close,
    Quit,
}

impl After {
    fn text(&self) -> String {
        match self {
            After::Open { path } => format!("открыть {}", path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()),
            After::WorkingCopy => "открыть рабочую копию Вдовьего поля".into(),
            After::Rebuild => "пересобрать рабочую копию Вдовьего поля".into(),
            After::Close => "закрыть карту".into(),
            After::Quit => "выйти".into(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DialogKind {
    Open,
    SaveAs,
    /// The selection into a VMF of its own.
    Export,
    /// Another VMF pasted into the map.
    Import,
}

#[derive(Resource, Default)]
pub struct Session {
    /// The start screen is up instead of the editor.
    pub start: bool,
    pub mode: Option<MapMode>,
    /// The file on screen, once it has loaded.
    pub current: Option<PathBuf>,
    /// The last open that failed, in words.
    pub error: Option<String>,
    pub opening: Option<PathBuf>,
    pub saved_at: Option<SystemTime>,
    pub confirm: Option<After>,
    pub about: bool,
    /// What «Скопировать» in «О программе» put on the clipboard last, and when.
    pub about_copied: Option<(String, std::time::Instant)>,
    /// The version lines «О программе» painted on its last frame; None while it is closed.
    pub about_shown: Option<Vec<String>>,
    pub recent: Vec<recent::Entry>,
    /// A native file dialog is open; its answer comes through here.
    dialog: Option<Mutex<mpsc::Receiver<(DialogKind, Option<PathBuf>)>>>,
    pub dialog_kind: Option<DialogKind>,
    /// A file is being dragged over the window.
    pub drop_hover: Option<PathBuf>,
    /// The generator's named places, kept for when the working copy is open again.
    wf_places: Option<Vec<(String, [f32; 3], [f32; 2])>>,
    seen_load: Option<Instant>,
    /// The `--start` / no-file launch: nothing to load.
    pub launched_empty: bool,
    /// The picture for the recent list is on its way; the close comes after it.
    closing_shot: bool,
    /// The map's revision when that picture was asked for: an edit made while it was taken is not dropped.
    closing_rev: Option<u64>,
    /// The «Новая карта» card is up.
    pub new_map: bool,
    pub new_map_error: Option<String>,
}

impl Session {
    pub fn dialog_open(&self) -> bool {
        self.dialog.is_some()
    }
}

/// Marks a run with no map open: commands that need one fail at once instead of waiting.
#[derive(Resource)]
pub struct NoMap;

/// Commands of the control port that belong here; the UI pushes the same ones.
#[derive(Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum AppReq {
    /// Start screen, mode, open file, recent maps, last save, pending question.
    State,
    /// Open a VMF the way the window does: checks the file, asks about unsaved changes unless `force`
    /// (which drops them).
    Open {
        path: PathBuf,
        #[serde(default)]
        force: bool,
    },
    #[serde(skip)]
    OpenShared { path: PathBuf },
    /// The Widows Field working copy (made by edits.py when missing), as the start screen button does.
    WorkingCopy {
        #[serde(default)]
        force: bool,
        /// Make the copy anew (edits.py open) even when it exists: the way out of a broken copy.
        #[serde(default)]
        rebuild: bool,
    },
    /// Close the map and go back to the start screen.
    Close {
        #[serde(default)]
        force: bool,
    },
    /// Open the native file dialog (it cannot be driven from here; see `dialog_result`).
    Dialog { kind: DialogKind },
    /// What the native dialog would hand back: the same path as a pick in it, or none for «Отмена».
    DialogResult {
        kind: DialogKind,
        #[serde(default)]
        path: Option<PathBuf>,
    },
    /// Answer the unsaved-changes question: save, discard or cancel.
    Answer { choice: String },
    /// Runs what waited for a save, if the save went through.
    Continue { after: After },
    About {
        #[serde(default)]
        show: Option<bool>,
    },
}

#[derive(Deserialize, Debug, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct SaveAsReq {
    pub path: PathBuf,
}

#[derive(Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(deny_unknown_fields)]
pub struct RecentReq {
    #[serde(default)]
    pub remove: Option<PathBuf>,
    #[serde(default)]
    pub clear: bool,
}

/// What `actions` does with an app command.
pub enum AppOut {
    Done(ActionResult),
    /// Load this file; the reply waits for the load.
    Reload(PathBuf),
    /// Run this action in its place, with the same reply.
    Then(Action),
}

/// Any save of the open map, whichever path wrote it, counts for «сохранено N мин назад».
fn saved_now(ed: Option<Res<Editor>>, mut s: ResMut<Session>, mut last: Local<Option<(PathBuf, u64)>>) {
    let Some(ed) = ed else {
        *last = None;
        return;
    };
    let now = (ed.doc.path.clone(), ed.saved_revision);
    if let Some((p, r)) = last.as_ref() {
        if *p == now.0 && *r != now.1 && !ed.doc.is_dirty() {
            s.saved_at = Some(SystemTime::now());
        }
    }
    *last = Some(now);
}

pub fn add(app: &mut App) {
    app.init_resource::<Session>()
        .init_resource::<project::ProjectState>()
        .init_resource::<history::Diffs>()
        .add_systems(Update, (project::track, project::poll_pick, saved_now).after(crate::actions::run_actions))
        .add_systems(Update, (watch_load, poll_dialog, drops).chain().after(crate::actions::run_actions))
        .add_systems(Update, window_title)
        .add_systems(Update, window_icon)
        .add_systems(Last, (crate::drop::on_exit, remember_on_exit).chain());
}

/// Before anything else reads the data folder.
pub fn early_init() -> data::Migration {
    data::migrate()
}

pub fn paths_edit_vmf(world: &World) -> PathBuf {
    world.resource::<AppPaths>().0.edit_vmf()
}

pub fn mode_of(world: &World, path: &Path) -> MapMode {
    if recent::same_path(path, &paths_edit_vmf(world)) { MapMode::WorkingCopy } else { MapMode::Plain }
}

/// The open map is not the generator's working copy.
pub fn is_plain(world: &World) -> bool {
    world.get_resource::<Editor>().map(|e| mode_of(world, &e.doc.path) == MapMode::Plain).unwrap_or(false)
}

fn dirty(world: &World) -> bool {
    world.get_resource::<Editor>().map(|e| e.doc.is_dirty() && !crate::collab::active(world)).unwrap_or(false)
}

pub fn has_map(world: &World) -> bool {
    world.contains_resource::<Editor>() && !world.contains_resource::<NoMap>()
}

pub fn execute(world: &mut World, req: AppReq) -> AppOut {
    match req {
        AppReq::State => AppOut::Done(Ok(state_json(world))),
        AppReq::Open { path, force } => open(world, path, force),
        AppReq::OpenShared { path } => open(world, path, true),
        AppReq::WorkingCopy { force, rebuild } => {
            if dirty(world) && !force {
                return ask(world, if rebuild { After::Rebuild } else { After::WorkingCopy });
            }
            world.resource_mut::<Session>().error = None;
            AppOut::Then(Action::Open { path: None, fresh: rebuild, force: true })
        }
        AppReq::Close { force } => {
            if !has_map(world) {
                return AppOut::Done(Err("no map is open".into()));
            }
            if dirty(world) && !force {
                return ask(world, After::Close);
            }
            close_after_shot(world)
        }
        AppReq::Dialog { kind } => AppOut::Done(native_dialog(world, kind)),
        AppReq::DialogResult { kind, path } => {
            match (kind, path) {
                (_, None) => AppOut::Done(Ok(json!({"cancelled": true}))),
                (DialogKind::Open, Some(p)) => open(world, p, false),
                (DialogKind::SaveAs, Some(p)) => {
                    let r = save_as(world, &p);
                    if let Err(e) = &r {
                        world.resource_mut::<Actions>().report = Some(crate::actions::Report { title: "Не сохранено".into(), lines: vec![e.clone()], warnings: vec![], error: true });
                    }
                    AppOut::Done(r)
                }
                (k @ (DialogKind::Export | DialogKind::Import), Some(p)) => {
                    let (r, title) = if k == DialogKind::Export {
                        (history::export(world, history::ExportReq { path: p, ids: None, brushes: None }), "Выбранное не сохранено")
                    } else {
                        (history::import(world, history::ImportReq { path: p }), "Карта не вставлена")
                    };
                    if let Err(e) = &r {
                        world.resource_mut::<Actions>().report = Some(crate::actions::Report { title: title.into(), lines: vec![e.clone()], warnings: vec![], error: true });
                    }
                    AppOut::Done(r)
                }
            }
        }
        AppReq::Answer { choice } => answer(world, &choice),
        AppReq::Continue { after } => {
            if dirty(world) {
                let e = "the save did not go through; nothing else was done";
                world.resource_mut::<Session>().error = Some("Сохранение не прошло — карта осталась открытой".into());
                return AppOut::Done(Err(e.into()));
            }
            run_after(world, after)
        }
        AppReq::About { show } => {
            let mut s = world.resource_mut::<Session>();
            s.about = show.unwrap_or(!s.about);
            AppOut::Done(Ok(json!({"about": s.about, "name": NAME, "version": VERSION, "build": version::ID, "line": version::line(), "author": AUTHOR, "github": GITHUB})))
        }
    }
}

fn ask(world: &mut World, after: After) -> AppOut {
    world.resource_mut::<Session>().confirm = Some(after.clone());
    AppOut::Done(Ok(json!({"asked": "unsaved changes", "then": after.text()})))
}

fn answer(world: &mut World, choice: &str) -> AppOut {
    let Some(after) = world.resource_mut::<Session>().confirm.take() else {
        return AppOut::Done(Err("nothing is being asked".into()));
    };
    crate::wlog!("несохранённые изменения, ответ «{choice}»: {}", after.text());
    match choice {
        "save" => {
            let mut a = world.resource_mut::<Actions>();
            a.push(Action::Save { path: None });
            a.push(Action::App(AppReq::Continue { after: after.clone() }));
            AppOut::Done(Ok(json!({"saving": true, "then": after.text()})))
        }
        "discard" => {
            crate::drop_autosave(world, true);
            if let Some(p) = world.get_resource::<Editor>().map(|e| e.doc.path.clone()) {
                crate::tabs::clean(&p);
            }
            run_after(world, after)
        }
        "cancel" => {
            crate::tabs::take_neighbour();
            // a lesson waiting for its own map does not start on this one
            crate::lessons::map_refused(world);
            AppOut::Done(Ok(json!({"cancelled": true})))
        }
        other => {
            world.resource_mut::<Session>().confirm = Some(after);
            AppOut::Done(Err(format!("choice is save, discard or cancel, not {other}")))
        }
    }
}

fn run_after(world: &mut World, after: After) -> AppOut {
    match after {
        After::Open { path } => AppOut::Then(Action::App(AppReq::Open { path, force: true })),
        After::WorkingCopy => AppOut::Then(Action::Open { path: None, fresh: false, force: true }),
        After::Rebuild => AppOut::Then(Action::Open { path: None, fresh: true, force: true }),
        After::Close => close_after_shot(world),
        After::Quit => AppOut::Then(Action::Quit),
    }
}

fn open(world: &mut World, path: PathBuf, force: bool) -> AppOut {
    if let Err(e) = files::check_vmf(&path) {
        crate::wlog!("не открыта {}: {e}", path.display());
        if has_map(world) {
            world.resource_mut::<Actions>().report = Some(crate::actions::Report { title: "Карта не открылась".into(), lines: vec![e.clone()], warnings: vec![], error: true });
        } else {
            world.resource_mut::<Session>().error = Some(e.clone());
        }
        return AppOut::Done(Err(e));
    }
    if !force && world.get_resource::<Editor>().is_some_and(|e| !recent::same_path(&e.doc.path, &path)) {
        // another map opens in a tab of its own; the unsaved work of this one waits in its tab
        if crate::tabs::can_park(world) {
            if world.contains_resource::<crate::ui::UiState>() {
                crate::ui::modebar::let_go(world);
            }
            crate::tabs::park_for(&path);
        } else if dirty(world) {
            return ask(world, After::Open { path });
        }
    } else if dirty(world) && !force {
        return ask(world, After::Open { path });
    }
    let mut s = world.resource_mut::<Session>();
    s.error = None;
    s.opening = Some(path.clone());
    AppOut::Reload(path)
}

/// Writes the map to a new file. A viewer keeps working with the server's document.
pub fn save_as(world: &mut World, path: &Path) -> ActionResult {
    if !has_map(world) {
        return Err("Карта не открыта".into());
    }
    let path = if path.extension().is_none() { path.with_extension("vmf") } else { path.to_path_buf() };
    if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("vmf")) {
        return Err(format!("Карта сохраняется только в файл .vmf, а не «{}»", path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()));
    }
    if let Some(d) = path.parent().filter(|d| !d.as_os_str().is_empty() && !d.is_dir()) {
        return Err(format!("Папки {} нет", d.display()));
    }
    let was = world.resource::<Editor>().doc.path.clone();
    // the working copy is written only together with the record of the owner's edits
    if mode_of(world, &path) == MapMode::WorkingCopy && !recent::same_path(&was, &path) {
        return Err("Это файл рабочей копии Вдовьего поля: его нельзя перезаписать другой картой. Выберите другое имя.".into());
    }
    let copy = crate::collab::client::viewer(world);
    let r = files::write_doc(world, &path, project::backups_keep(world), !copy)?;
    if !copy {
        after_write(world, &path);
        crate::tabs::renamed(&was, &path);
    }
    crate::wlog!("сохранено как {} (было {})", path.display(), was.display());
    let mode = mode_of(world, &path);
    Ok(json!({"saved_as": r, "was": was.display().to_string(), "mode": mode.code()}))
}

/// Saving a map that is not the working copy: the file itself, with a backup.
pub fn save_plain(world: &mut World) -> ActionResult {
    let path = world.resource::<Editor>().doc.path.clone();
    let r = files::write_doc(world, &path, project::backups_keep(world), true)?;
    crate::wlog!("сохранено: {}", path.display());
    after_write(world, &path);
    world.resource_mut::<Actions>().last_ui = Some(format!("Сохранено: {}", path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()));
    Ok(json!({"written": r, "mode": "plain"}))
}

/// After the map is written: when, the recent list, its picture, the autosave name.
fn after_write(world: &mut World, path: &Path) {
    crate::content::after_save(world, path);
    let mode = mode_of(world, path);
    {
        let mut s = world.resource_mut::<Session>();
        s.saved_at = Some(SystemTime::now());
        s.current = Some(path.to_path_buf());
        s.mode = Some(mode);
    }
    retarget_autosave(world, path);
    let e = entry_now(world, path, mode);
    world.resource_mut::<Session>().recent = recent::touch(e);
    queue_thumb(world, path);
}

/// The autosave belongs to the file being edited.
pub fn retarget_autosave(world: &mut World, path: &Path) {
    world.resource_mut::<crate::Autosave>().file = crate::crashcopy::file_for(path);
}

fn camera_view(world: &mut World) -> Option<([f32; 3], [f32; 2])> {
    let (_, tf) = crate::actions::main_cam_pub(world)?;
    let ctl = *world.resource::<crate::CamCtl>();
    let cj = crate::actions::camera_json(&tf, &ctl);
    let pos: [f32; 3] = serde_json::from_value(cj["pos"].clone()).ok()?;
    let ang: [f32; 2] = serde_json::from_value(cj["ang"].clone()).ok()?;
    Some((pos, ang))
}

fn entry_now(world: &mut World, path: &Path, mode: MapMode) -> recent::Entry {
    let view = camera_view(world);
    let points = world.get_resource::<Editor>().map(|ed| ed.doc.points().count()).unwrap_or(0);
    let brushes = world.get_resource::<crate::brushes::Brushes>().map(|b| b.info.len()).unwrap_or(0);
    recent::Entry {
        path: path.to_path_buf(),
        opened: time::unix(SystemTime::now()),
        points,
        brushes,
        bytes: std::fs::metadata(path).map(|m| m.len()).unwrap_or(0),
        mode: mode.code().into(),
        view,
    }
}

/// A small picture of the current view for the start screen.
/// Taken beside the command queue, except when closing: then it has to come before the map goes.
fn queue_thumb(world: &mut World, path: &Path) {
    if let Some(shot) = thumb_shot(world, path) {
        world.resource_mut::<Actions>().picture(shot);
    }
}

fn thumb_shot(world: &mut World, path: &Path) -> Option<Action> {
    if world.resource::<crate::Cli>().offscreen && world.resource::<crate::Cli>().control_port.is_none() {
        return None;
    }
    let f = recent::thumb_file(path);
    if let Some(d) = f.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    Some(Action::Shot { path: f, pos: None, ang: None, width: Some(960), height: Some(540), even: true })
}

/// The last view goes into the recent list as a picture, then the map closes.
fn close_after_shot(world: &mut World) -> AppOut {
    let path = world.get_resource::<Editor>().map(|e| e.doc.path.clone());
    let shot_done = std::mem::take(&mut world.resource_mut::<Session>().closing_shot);
    // the close queued behind the picture is for the map the picture was of: a tab switch in between put
    // another one on screen, and that one stays
    if shot_done {
        let rev = world.resource_mut::<Session>().closing_rev.take();
        if rev.is_some() && rev != world.get_resource::<Editor>().map(|e| e.revision) && dirty(world) {
            crate::tabs::take_closing();
            return ask(world, After::Close);
        }
        if let Some(was) = crate::tabs::take_closing() {
            if !path.as_ref().is_some_and(|p| recent::same_path(p, &was)) {
                crate::wlog!("закрытие {} отменено: на экране уже другая карта", was.display());
                crate::tabs::take_neighbour();
                return AppOut::Done(Ok(json!({"closed": false})));
            }
        }
    }
    // a map closed before its scene warmed up keeps the picture from its last save
    let warm = world.resource::<crate::Loaded>().at.is_some_and(|a| a.elapsed() >= world.resource::<Actions>().warmup);
    let shot = path.clone().filter(|_| !shot_done && warm && crate::actions::main_cam_pub(world).is_some()).and_then(|p| thumb_shot(world, &p));
    if let Some(shot) = shot {
        let rev = world.get_resource::<Editor>().map(|e| e.revision);
        let mut s = world.resource_mut::<Session>();
        s.closing_shot = true;
        s.closing_rev = rev;
        crate::tabs::set_closing(path.clone());
        world.resource_mut::<Actions>().push_quiet(shot);
        world.resource_mut::<Actions>().push(Action::App(AppReq::Close { force: true }));
        return AppOut::Done(Ok(json!({"closing": true})));
    }
    close_map(world);
    AppOut::Done(Ok(json!({"closed": true})))
}

/// Back to the start screen: the map's things leave the scene and the editor forgets the document.
pub fn close_map(world: &mut World) {
    crate::actions::drop_picture(world);
    // windows about this map close with it
    crate::leak::set(None);
    crate::ready::set_open(false);
    crate::plainbuild::stop_hole_test();
    crate::content::sendpack::close();
    project::closed(world);
    let mut next_tab = None;
    if let Some(path) = world.get_resource::<Editor>().map(|e| e.doc.path.clone()) {
        if let Some(view) = camera_view(world) {
            world.resource_mut::<Session>().recent = recent::update(&path, |e| e.view = Some(view));
        }
        next_tab = crate::tabs::closed(&path);
    }
    let old: Vec<Entity> = world
        .query_filtered::<Entity, Or<(With<WorldPart>, With<EntRoot>, With<crate::brushes::BrushLive>)>>()
        .iter(world)
        .collect();
    for e in old {
        if let Ok(em) = world.get_entity_mut(e) {
            em.despawn();
        }
    }
    crate::drop::map_replaced(world);
    world.remove_resource::<Editor>();
    world.remove_resource::<crate::brushes::Brushes>();
    world.remove_resource::<crate::Restore>();
    world.insert_resource(crate::brushes::BrushSel::default());
    world.insert_resource(crate::brushes::BrushView::default());
    world.insert_resource(crate::editor::Ents::default());
    world.insert_resource(crate::editor::Selection::default());
    world.insert_resource(crate::editor::History::default());
    world.insert_resource(crate::work::BrushBoxes::default());
    world.insert_resource(crate::work::Problems::default());
    world.insert_resource(crate::work::Finder::default());
    world.resource_mut::<crate::editor::ViewState>().hidden.clear();
    world.insert_resource(crate::hidden::HideSteps::default());
    // windows about this map go with it; a build still running keeps its window
    if let Some(mut w) = world.get_resource_mut::<crate::world::WorldUi>() {
        w.open = false;
    }
    if let Some(mut o) = world.get_resource_mut::<crate::opt::OptState>() {
        o.open = false;
    }
    if let Some(mut b) = world.get_resource_mut::<crate::buildjob::BuildUi>() {
        b.dialog = false;
        if b.job.as_ref().is_none_or(|j| j.state.lock().is_ok_and(|s| s.exit.is_some())) {
            b.show_job = false;
        }
    }
    crate::crashcopy::clear(crate::crashcopy::Clear::Replaced);
    *world.resource_mut::<Loaded>() = Loaded { done: true, ..Default::default() };
    world.insert_resource(NoMap);
    let mut s = world.resource_mut::<Session>();
    s.start = true;
    s.current = None;
    s.mode = None;
    s.saved_at = None;
    s.opening = None;
    s.recent = recent::load();
    crate::wlog!("карта закрыта");
    // a tab closed from the strip or with Ctrl+W hands the window to its neighbour
    let neighbour = crate::tabs::take_neighbour();
    if let Some(next) = next_tab.filter(|_| neighbour) {
        world.resource_mut::<Actions>().push(Action::App(AppReq::Open { path: next, force: true }));
    }
}

fn native_dialog(world: &mut World, kind: DialogKind) -> ActionResult {
    if world.resource::<Session>().dialog_open() {
        return Err("a file dialog is already open".into());
    }
    if kind != DialogKind::Open && !has_map(world) {
        return Err("no map is open".into());
    }
    let cur = world.get_resource::<Editor>().map(|e| e.doc.path.clone());
    let start_dir = cur
        .as_ref()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .or_else(|| world.resource::<Session>().recent.first().and_then(|e| e.path.parent().map(|d| d.to_path_buf())));
    let name = cur.as_ref().and_then(|p| p.file_name().map(|s| s.to_string_lossy().to_string()));
    let (tx, rx) = mpsc::channel();
    std::thread::Builder::new()
        .name("file-dialog".into())
        .spawn(move || {
            let mut d = rfd::FileDialog::new().add_filter(crate::lang::tr("Карта Source (*.vmf)"), &["vmf"]);
            if let Some(dir) = start_dir {
                d = d.set_directory(dir);
            }
            let r = match kind {
                DialogKind::Open => d.set_title(crate::lang::tr("Открыть карту")).pick_file(),
                DialogKind::Import => d.set_title(crate::lang::tr("Вставить карту в открытую")).pick_file(),
                DialogKind::Export => {
                    let stem = name.as_deref().and_then(|n| n.rsplit_once('.')).map(|(s, _)| s.to_string()).unwrap_or_else(|| "map".into());
                    d.set_title(crate::lang::tr("Сохранить выбранное")).set_file_name(format!("{stem}_part.vmf")).save_file()
                }
                DialogKind::SaveAs => {
                    let d = d.set_title(crate::lang::tr("Сохранить карту как"));
                    match name {
                        Some(n) => d.set_file_name(n).save_file(),
                        None => d.save_file(),
                    }
                }
            };
            let _ = tx.send((kind, r));
        })
        .map_err(|e| e.to_string())?;
    let mut s = world.resource_mut::<Session>();
    s.dialog = Some(Mutex::new(rx));
    s.dialog_kind = Some(kind);
    Ok(json!({"dialog": format!("{kind:?}").to_lowercase()}))
}

fn poll_dialog(world: &mut World) {
    let got = {
        let s = world.resource::<Session>();
        let Some(rx) = &s.dialog else { return };
        match rx.lock().unwrap().try_recv() {
            Ok(r) => Some(r),
            Err(mpsc::TryRecvError::Empty) => return,
            Err(mpsc::TryRecvError::Disconnected) => None,
        }
    };
    let mut s = world.resource_mut::<Session>();
    s.dialog = None;
    s.dialog_kind = None;
    if let Some((kind, path)) = got {
        world.resource_mut::<Actions>().push(Action::App(AppReq::DialogResult { kind, path }));
    }
}

#[cfg(test)]
#[test]
fn collab_import_picker_clears_status_when_the_result_is_queued() {
    let mut w = World::new();
    w.init_resource::<Session>();
    w.insert_resource(Actions::new(std::time::Duration::ZERO));
    let (tx, rx) = mpsc::channel();
    let mut s = w.resource_mut::<Session>();
    s.dialog = Some(Mutex::new(rx));
    s.dialog_kind = Some(DialogKind::Import);
    tx.send((DialogKind::Import, Some("picked.vmf".into()))).unwrap();
    poll_dialog(&mut w);
    let s = w.resource::<Session>();
    assert!(s.dialog.is_none() && s.dialog_kind.is_none());
}

/// A .vmf dropped on the window opens like a pick in the file dialog; resources go into the project.
fn drops(mut ev: MessageReader<FileDragAndDrop>, mut s: ResMut<Session>, mut actions: ResMut<Actions>) {
    for e in ev.read() {
        match e {
            FileDragAndDrop::HoveredFile { path_buf, .. } => s.drop_hover = Some(path_buf.clone()),
            FileDragAndDrop::HoveredFileCanceled { .. } => s.drop_hover = None,
            FileDragAndDrop::DroppedFile { path_buf, .. } => {
                s.drop_hover = None;
                if !crate::license::ok() {
                    continue;
                }
                // pictures, models and sounds go into the open map's project; a map file opens
                let vmf = path_buf.extension().is_some_and(|e| e.eq_ignore_ascii_case("vmf"));
                // packs and a teammate's map with its packs are taken with no map open too
                let pack = crate::content::library::is_pack_file(path_buf) || crate::content::library::is_pack_folder(path_buf);
                if (crate::content::accepting() && !vmf) || pack {
                    crate::content::queue_drop(path_buf.clone());
                } else {
                    actions.push(Action::App(AppReq::Open { path: path_buf.clone(), force: false }));
                }
            }
        }
    }
}

/// Notices a finished load: mode, recent list, the view the map was left with, the start screen.
fn watch_load(world: &mut World) {
    let (done, at, error, park_failed) = {
        let l = world.resource::<Loaded>();
        (l.done, l.at, l.error.clone(), l.park_failed)
    };
    if world.resource::<Session>().wf_places.is_none() {
        let p = world.resource::<crate::Places>().0.clone();
        world.resource_mut::<Session>().wf_places = Some(p);
    }
    if !done || at.is_none() || world.resource::<Session>().seen_load == at {
        return;
    }
    world.resource_mut::<Session>().seen_load = at;
    if let Some(e) = error {
        crate::tabs::load_failed();
        let words = if park_failed { e } else { files::parse_error_ru(&crate::log::ru(&e)) };
        let mut s = world.resource_mut::<Session>();
        s.error = Some(words.clone());
        s.opening = None;
        world.resource_mut::<project::ProjectState>().pending = None;
        // a failed load leaves the previous map in place; autosave goes back to it
        match world.get_resource::<Editor>().map(|e| e.doc.path.clone()) {
            Some(old) => {
                world.resource_mut::<Session>().error = None;
                {
                    let mut l = world.resource_mut::<Loaded>();
                    l.error = None;
                    l.park_failed = false;
                }
                retarget_autosave(world, &old);
                // the map that stays may have been left with «не сохранять»: it is edited again, so it is copied again
                crate::crashcopy::unmute();
                if !park_failed || world.resource::<Actions>().report.is_none() {
                    let title = if park_failed { "Не удалось переключить вкладку" } else { "Карта не открылась" };
                    world.resource_mut::<Actions>().report = Some(crate::actions::Report { title: title.into(), lines: vec![words], warnings: vec![], error: true });
                }
            }
            None => close_map(world),
        }
        return;
    }
    world.resource_mut::<Actions>().last_ui = None;
    let Some(path) = world.get_resource::<Editor>().map(|e| e.doc.path.clone()) else { return };
    world.remove_resource::<NoMap>();
    project::loaded(world);
    let mode = mode_of(world, &path);
    let new_map = !world.resource::<Session>().current.as_ref().is_some_and(|c| recent::same_path(c, &path));
    let places = if mode == MapMode::WorkingCopy { world.resource::<Session>().wf_places.clone().unwrap_or_default() } else { Vec::new() };
    world.insert_resource(crate::Places(places));
    if new_map {
        // a tab coming back has put its own camera
        if let Some((pos, ang)) = recent::get(&path).and_then(|e| e.view).filter(|_| !crate::tabs::own_camera(&path)) {
            let _ = crate::actions::set_camera(world, pos, ang);
        }
        retarget_autosave(world, &path);
    }
    let e = entry_now(world, &path, mode);
    let list = recent::touch(e);
    let mut s = world.resource_mut::<Session>();
    s.recent = list;
    s.start = false;
    s.error = None;
    s.opening = None;
    s.current = Some(path.clone());
    s.mode = Some(mode);
    if new_map {
        // the file's own time is not a save: a map just copied or downloaded would read «сохранено только что»
        s.saved_at = None;
        queue_thumb(world, &path);
    }
    crate::wlog!("открыта {} — {}", path.display(), mode.label().0);
}

fn window_title(s: Res<Session>, ed: Option<Res<Editor>>, mut win: Query<&mut Window, With<PrimaryWindow>>) {
    let Ok(mut w) = win.single_mut() else { return };
    let t = match (&ed, s.start) {
        (Some(ed), false) => {
            let name = ed.doc.path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            format!("{}{name} — {NAME}", if ed.doc.is_dirty() { "• " } else { "" })
        }
        _ => NAME.to_string(),
    };
    let t = if crate::input::port_only() { format!("{t} — {}", crate::lang::tr(crate::input::MARK)) } else { t };
    if w.title != t {
        w.title = t;
    }
}

/// The window and taskbar icon from the program's own icon resource.
fn window_icon(mut done: Local<bool>, win: Query<Entity, With<PrimaryWindow>>, _main: bevy::ecs::system::NonSendMarker) {
    if *done {
        return;
    }
    let Ok(entity) = win.single() else { return };
    #[cfg(windows)]
    bevy::winit::WINIT_WINDOWS.with_borrow(|ww| {
        use winit::platform::windows::{IconExtWindows, WindowExtWindows};
        let Some(w) = ww.get_window(entity) else { return };
        if let Ok(icon) = winit::window::Icon::from_resource(1, None) {
            w.set_window_icon(Some(icon));
        }
        if let Ok(icon) = winit::window::Icon::from_resource(1, Some(winit::dpi::PhysicalSize::new(256, 256))) {
            w.set_taskbar_icon(Some(icon));
        }
        *done = true;
    });
    #[cfg(not(windows))]
    {
        let _ = entity;
        *done = true;
    }
}

/// The view the map is left with goes into the recent list.
fn remember_on_exit(world: &mut World, mut ev: Local<bool>) {
    if *ev {
        return;
    }
    let exiting = world.get_resource::<Messages<AppExit>>().is_some_and(|m| !m.is_empty());
    if !exiting {
        return;
    }
    *ev = true;
    let Some((path, clean)) = world.get_resource::<Editor>().map(|e| (e.doc.path.clone(), !e.needs_save())) else { return };
    if let Some(view) = camera_view(world) {
        recent::update(&path, |e| e.view = Some(view));
    }
    if clean {
        crate::drop_autosave(world, false);
    } else if world.resource::<Actions>().discard_on_exit {
        crate::drop_autosave(world, true);
        if let Some(p) = world.get_resource::<Editor>().map(|e| e.doc.path.clone()) {
            crate::tabs::clean(&p);
        }
    }
}

pub fn state_json(world: &World) -> Value {
    let s = world.resource::<Session>();
    let ed = world.get_resource::<Editor>();
    json!({
        "app": NAME, "version": VERSION,
        "start_screen": s.start,
        "map": ed.map(|e| e.doc.path.display().to_string()),
        "mode": s.mode.map(|m| m.code()),
        "mode_text": s.mode.map(|m| m.label().0),
        "unsaved": ed.map(|e| e.doc.is_dirty()).unwrap_or(false),
        "saved": s.saved_at.map(time::ago),
        "opening": s.opening.as_ref().map(|p| p.display().to_string()),
        "error": s.error,
        "asking": s.confirm.as_ref().map(|a| a.text()),
        "about": s.about,
        "about_copied": s.about_copied.as_ref().map(|c| c.0.clone()),
        "about_shown": s.about_shown,
        "build": version::ID,
        "build_line": version::line(),
        "new_map": s.new_map,
        "new_map_error": s.new_map_error,
        "dialog": s.dialog_kind.map(|k| format!("{k:?}").to_lowercase()),
        "drop_hover": s.drop_hover.as_ref().map(|p| p.display().to_string()),
        "data_dir": data::dir().display().to_string(),
        "recent": s.recent.iter().map(|e| json!({"path": e.path.display().to_string(), "exists": e.path.exists(), "opened": e.opened, "points": e.points, "brushes": e.brushes, "bytes": e.bytes, "mode": e.mode, "view": e.view, "thumb": e.thumb().exists()})).collect::<Vec<_>>(),
    })
}

pub fn recent_cmd(world: &mut World, r: RecentReq) -> ActionResult {
    let list = if r.clear {
        recent::clear()
    } else if let Some(p) = &r.remove {
        recent::remove(p)
    } else {
        recent::load()
    };
    world.resource_mut::<Session>().recent = list;
    Ok(state_json(world)["recent"].clone())
}

/// Startup: which file to load, or none for the start screen.
pub fn startup(world: &mut World, empty: bool) {
    let mut s = world.resource_mut::<Session>();
    s.recent = recent::load();
    s.launched_empty = empty;
    if empty {
        s.start = true;
        drop(s);
        world.insert_resource(NoMap);
    }
}
