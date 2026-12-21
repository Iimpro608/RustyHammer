//! Several maps open as tabs, one of them loaded at a time. The map left behind is parked: its unsaved
//! changes go into a copy in the data folder (never into its own file — that is written only by «Сохранить»),
//! and its camera, selection and undo list are kept. Picking its tab again opens the map from its file and
//! lays the parked changes back over it. The list and the parked copies outlive a restart and a crash; the
//! undo list lives in memory only, so after a restart the changes come back without their old steps.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{Instant, SystemTime};

use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::actions::{Actions, Report};
use crate::app::recent::same_path;
use crate::editor::{Editor, History, Selection};
use crate::{crashcopy, doc, wlog};

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Cam {
    pub pos: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Tab {
    pub path: PathBuf,
    /// Unsaved changes wait in the parked copy.
    #[serde(default)]
    pub parked: bool,
    #[serde(default)]
    pub cam: Option<Cam>,
    #[serde(default)]
    pub points: Vec<u64>,
    #[serde(default)]
    pub solids: Vec<u64>,
    /// The block a pick grew from and how far it reached, so «больше / меньше» go on from there.
    #[serde(default)]
    pub seed: Option<u64>,
    #[serde(default)]
    pub reach: Option<usize>,
    /// A lesson's practice map: not on the strip, closed with its lesson.
    #[serde(default)]
    pub lesson: bool,
    /// The name a map from a server or a room goes by: its file here is a cache with a made-up name.
    #[serde(default)]
    pub label: Option<String>,
    /// That map's file name on the server, for the hover.
    #[serde(default)]
    pub shared_map: Option<String>,
}

impl Tab {
    pub fn title(&self) -> String {
        if let Some(l) = &self.label {
            return l.clone();
        }
        self.path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "карта".into())
    }

    /// What the hover says: the whole name and where the map is.
    pub fn tip(&self) -> String {
        match &self.shared_map {
            Some(m) if !m.is_empty() => format!("{}\nкарта на сервере: {m}", self.title()),
            _ if self.label.is_some() => self.title(),
            _ => self.path.display().to_string(),
        }
    }
}

/// What the tab of a shared map is called: a server by the name its owner gave it, a room by its map. The
/// file name stays for the hover: it is how the server stores the map, not what people call it.
pub fn shared_label(room: bool, server_name: &str, map_name: &str) -> String {
    let name = map_name.trim();
    let name = name.strip_suffix(".vmf").unwrap_or(name);
    let server = server_name.trim();
    match (room, name.is_empty()) {
        (true, false) => format!("Комната: {name}"),
        (true, true) => "Комната".into(),
        (false, _) if !server.is_empty() => server.to_string(),
        (false, _) => "Карта с сервера".into(),
    }
}
#[derive(Default, Serialize, Deserialize)]
struct Saved {
    tabs: Vec<Tab>,
    /// The «undo starts over» note was shown once.
    #[serde(default)]
    told_undo: bool,
    /// The map the person was on when a lesson took the window: it comes back when the lesson ends.
    #[serde(default)]
    back_to: Option<PathBuf>,
}

/// What a tab keeps in memory while another map is loaded: valid only for the very file it was made on.
struct Kept {
    stamp: Option<doc::Stamp>,
    base_hash: u64,
    /// The list ends on unsaved work, which has to be laid back before the list fits again.
    dirty: bool,
    history: History,
    touched: std::collections::HashSet<u64>,
    found: HashMap<u64, Option<doc::Ent>>,
}

#[derive(Default)]
struct State {
    saved: Saved,
    /// When the list file was last read or written here: another editor window shares it.
    seen: Option<SystemTime>,
    kept: HashMap<PathBuf, Kept>,
    /// The load of this map parks the open one (a tab switch, «Открыть»); any other load does not.
    park_for: Option<PathBuf>,
    switch_started: Option<(PathBuf, Instant)>,
    last_switch_s: Option<f32>,
    /// A tab not on screen whose parked changes would be lost by closing it: the question is up.
    ask_close: Option<PathBuf>,
    /// The open map is being closed from the strip: its neighbour comes next, not the start screen.
    neighbour: bool,
    /// The map a close waits a picture for.
    closing: Option<PathBuf>,
    /// The map to open once the open one is closed, before its neighbour (the end of a lesson).
    then_open: Option<PathBuf>,
    /// Whether this window keeps the tab list; None until first asked.
    owner: Option<bool>,
    /// The map open in this window (in one that does not keep the list, its only tab).
    single: Option<PathBuf>,
    /// The running lesson's practice map, in any window.
    practice: Option<PathBuf>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
#[cfg(test)]
static TEST_DIR: Mutex<Option<PathBuf>> = Mutex::new(None);

fn modified(p: &Path) -> Option<SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

/// The list as it is on disk: another window may have changed it since this one last looked.
fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    let mut g: MutexGuard<Option<State>> = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let st = g.get_or_insert_with(State::default);
    // nothing claimed the list: a run without a window, or a test
    if st.owner.is_none() {
        st.owner = Some(false);
    }
    // a window that does not keep the list never reads or writes it
    if st.owner == Some(false) {
        return f(st);
    }
    let now = modified(&list_file());
    if st.seen.is_none() || now != st.seen {
        st.seen = now;
        st.saved = std::fs::read_to_string(list_file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        // a parked copy that is gone (cleaned by hand) leaves nothing to bring back
        for t in &mut st.saved.tabs {
            t.parked = t.parked && parked_file(&t.path).exists();
        }
    }
    f(st)
}

fn dir() -> PathBuf {
    #[cfg(test)]
    if let Some(d) = TEST_DIR.lock().unwrap_or_else(|e| e.into_inner()).clone() {
        return d;
    }
    crashcopy::data_dir().with_file_name("tabs")
}

fn list_file() -> PathBuf {
    dir().join("tabs.json")
}

fn lock_file() -> PathBuf {
    dir().join("tabs.lock")
}

/// The keeper's open handle on the lock file.
static LOCK: Mutex<Option<std::fs::File>> = Mutex::new(None);

/// One editor window keeps the tab list and the parked copies. It holds the lock file open for as long as it
/// runs, and while it does no other window can open the file for writing; the system lets go of it however the
/// window ends, so a lock left by a crashed window is simply taken. The process id in it is for the log only.
fn lock_at(lock: &Path) -> Option<std::fs::File> {
    let mut o = std::fs::OpenOptions::new();
    o.read(true).write(true).create(true).truncate(false);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // others may read who holds it, not write or delete it
        o.share_mode(0x1);
    }
    let mut f = o.open(lock).ok()?;
    let _ = f.set_len(0);
    let _ = std::io::Write::write_all(&mut f, std::process::id().to_string().as_bytes());
    Some(f)
}

/// Once at start: a window takes the tab list unless another window has it; a run without a window (a shot,
/// a bench, headless) never does.
pub fn claim(window: bool) {
    let _ = std::fs::create_dir_all(dir());
    let early = LOCK.lock().unwrap_or_else(|e| e.into_inner()).take();
    let got = if window { early.or_else(|| lock_at(&lock_file())) } else { None };
    let mine = got.is_some();
    if mine {
        wlog!("вкладки: это окно ведёт список ({})", lock_file().display());
    } else if window {
        let other = std::fs::read_to_string(lock_file()).unwrap_or_default();
        wlog!("вкладки: список ведёт другое окно редактора (процесс {}); здесь одна карта", other.trim());
    }
    *LOCK.lock().unwrap_or_else(|e| e.into_inner()) = got;
    let mut g = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let st = g.get_or_insert_with(State::default);
    st.owner = Some(mine);
    st.seen = None;
}
/// Takes the list in `dir` ahead of [`claim`], before the data folder is set up; false when another
/// window has it.
pub fn claim_early(dir: &Path) -> bool {
    let _ = std::fs::create_dir_all(dir);
    let got = lock_at(&dir.join("tabs.lock"));
    let mine = got.is_some();
    *LOCK.lock().unwrap_or_else(|e| e.into_inner()) = got;
    mine
}

pub fn folder() -> PathBuf {
    dir()
}

/// Another window still keeps the list. Looked at once a second: the keeper's handle lets nobody else
/// open the lock file for writing.
pub fn other_keeper_alive() -> bool {
    static SEEN: Mutex<Option<(Instant, bool)>> = Mutex::new(None);
    let mut g = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((t, alive)) = *g {
        if t.elapsed().as_secs_f32() < 1.0 {
            return alive;
        }
    }
    #[cfg(windows)]
    let alive = {
        use std::os::windows::fs::OpenOptionsExt;
        std::fs::OpenOptions::new().read(true).write(true).share_mode(0x7).open(lock_file()).is_err() && lock_file().exists()
    };
    #[cfg(not(windows))]
    let alive = true;
    *g = Some((Instant::now(), alive));
    alive
}

/// This window keeps the tab list. One that does not works with its single map, as before tabs, and never
/// touches the list or the parked copies.
pub fn keeper() -> bool {
    with(|st| st.owner == Some(true))
}

/// The keeper lets the list go on the way out.
pub fn release() {
    LOCK.lock().unwrap_or_else(|e| e.into_inner()).take();
}

/// One spelling per file, whatever path it was opened by.
fn norm(p: &Path) -> PathBuf {
    match p.canonicalize() {
        Ok(c) => {
            let s = c.to_string_lossy().to_string();
            match (s.strip_prefix(r"\\?\UNC\"), s.strip_prefix(r"\\?\")) {
                (Some(share), _) => PathBuf::from(format!(r"\\{share}")),
                (None, Some(local)) => PathBuf::from(local),
                _ => c,
            }
        }
        Err(_) => p.to_path_buf(),
    }
}

pub fn parked_file(path: &Path) -> PathBuf {
    dir().join(format!("{}.parked.vmf", crashcopy::key_of(&norm(path))))
}

fn store(st: &mut State) -> bool {
    if st.owner != Some(true) {
        return false;
    }
    let _ = std::fs::create_dir_all(dir());
    let tmp = list_file().with_extension("tmp");
    let text = serde_json::to_string_pretty(&st.saved).unwrap_or_default();
    if std::fs::write(&tmp, text).is_ok() && std::fs::rename(&tmp, list_file()).is_ok() {
        st.seen = modified(&list_file());
        true
    } else {
        wlog!("вкладки: список не записан в {}", list_file().display());
        false
    }
}

fn find(st: &State, path: &Path) -> Option<usize> {
    st.saved.tabs.iter().position(|t| same_path(&t.path, path))
}

fn take_kept(st: &mut State, path: &Path) -> Option<Kept> {
    let key = st.kept.keys().find(|p| same_path(p, path)).cloned()?;
    st.kept.remove(&key)
}

/// The tabs as the strip shows them: a lesson's map only while it is open or holds unsaved work.
pub fn list() -> Vec<Tab> {
    with(|st| match st.owner {
        Some(true) => st.saved.tabs.iter().filter(|t| !t.lesson || t.parked || st.single.as_ref().is_some_and(|c| same_path(c, &t.path))).cloned().collect(),
        _ => st.single.iter().map(|p| Tab { path: p.clone(), ..Default::default() }).collect(),
    })
}

/// The map the person was on when a lesson started (kept as it was when that is itself a lesson's map).
pub fn set_back_to(map: Option<&Path>) {
    with(|st| {
        if map.is_some_and(|m| st.practice.as_ref().is_some_and(|p| same_path(p, m)) || find(st, m).is_some_and(|i| st.saved.tabs[i].lesson)) {
            return;
        }
        st.saved.back_to = map.map(norm);
        store(st);
    });
}

pub fn is_lesson(map: &Path) -> bool {
    with(|st| st.practice.as_ref().is_some_and(|p| same_path(p, map)) || find(st, map).is_some_and(|i| st.saved.tabs[i].lesson))
}

/// The map on screen is the practice map of the lesson that has just started on it.
pub fn mark_lesson(map: &Path) {
    with(|st| {
        st.practice = Some(norm(map));
        if let Some(i) = find(st, map) {
            if !st.saved.tabs[i].lesson {
                st.saved.tabs[i].lesson = true;
                store(st);
            }
        }
    });
}

pub fn asking_close() -> Option<PathBuf> {
    with(|st| st.ask_close.clone())
}

/// The load of `next` parks the open map.
pub fn park_for(next: &Path) {
    with(|st| st.park_for = Some(next.to_path_buf()));
}

/// The map did not load: the open one stays, nothing is parked.
pub fn load_failed() {
    with(|st| {
        st.park_for = None;
        st.switch_started = None;
    });
}

pub fn take_neighbour() -> bool {
    with(|st| {
        st.then_open = None;
        std::mem::take(&mut st.neighbour)
    })
}

pub fn set_closing(path: Option<PathBuf>) {
    with(|st| st.closing = path);
}

pub fn take_closing() -> Option<PathBuf> {
    with(|st| st.closing.take())
}

/// Opening another map with unsaved changes needs no question when they can be parked.
pub fn can_park(world: &World) -> bool {
    keeper()
        && !world.get_resource::<crate::collab::room::Room>().is_some_and(|r| r.stopping())
        && (!crate::collab::active(world) || crate::collab::client::can_park_away(world))
}

/// Removes a tab unconditionally (used when explicitly leaving a parked Online session while on a local tab).
pub fn drop_tab(path: &Path) {
    with(|st| {
        if let Some(i) = find(st, path) {
            st.saved.tabs.remove(i);
            take_kept(st, path);
            let _ = std::fs::remove_file(parked_file(path));
            store(st);
        }
    });
}

/// The tab keeps a camera of its own: the recent list's older view must not move it.
pub fn own_camera(path: &Path) -> bool {
    with(|st| find(st, path).is_some_and(|i| st.saved.tabs[i].cam.is_some()))
}

fn camera(world: &mut World) -> Option<Cam> {
    let (_, tf) = crate::actions::main_cam_pub(world)?;
    let ctl = *world.resource::<crate::CamCtl>();
    Some(Cam { pos: tf.translation.to_array(), yaw: ctl.yaw, pitch: ctl.pitch })
}

fn put_camera(world: &mut World, c: &Cam) {
    let mut q = world.query_filtered::<&mut Transform, With<crate::MainCam>>();
    let Ok(mut tf) = q.single_mut(world) else { return };
    tf.translation = Vec3::from_array(c.pos);
    tf.rotation = Quat::from_euler(EulerRot::YXZ, c.yaw, c.pitch, 0.0);
    let mut ctl = world.resource_mut::<crate::CamCtl>();
    ctl.yaw = c.yaw;
    ctl.pitch = c.pitch;
    ctl.vel = Vec3::ZERO;
    // the first view of a map refits itself for a few seconds; a tab coming back keeps its own
    world.remove_resource::<crate::Refit>();
}

/// The open map is about to be replaced by `next` (its scene has loaded). Parks it, unless the load was not
/// one that parks (a forced open, the user's «Не сохранять»). Returns `Err` if parking critical Online state
/// fails or the active shared map cannot be left safely, so the caller keeps the current editor intact.
pub fn leaving(world: &mut World, next: &Path) -> Result<(), String> {
    // whatever this load is, a wish to park made for another one is over, also when nothing was open
    let wanted = with(|st| st.park_for.take()).is_some_and(|p| same_path(&p, next));
    let Some(path) = world.get_resource::<Editor>().map(|e| e.doc.path.clone()) else { return Ok(()) };
    if same_path(&path, next) {
        return Ok(());
    }
    let loading_shared = crate::collab::client::is_loading_shared(world, next);
    if !keeper() {
        if crate::collab::active(world) && !loading_shared {
            return Err("Не удалось переключить вкладку: онлайн-карта сейчас активна.".into());
        }
        return Ok(());
    }
    // where a slow switch spends its time: the load of the next map runs before this, the parking here
    if let Some(s) = with(|st| st.switch_started.as_ref().filter(|(p, _)| same_path(p, next)).map(|(_, t)| t.elapsed().as_secs_f32())) {
        wlog!("вкладка: {} прочитана и собрана через {s:.2} с после нажатия", next.display());
    }
    let cam = camera(world);
    let points: Vec<u64> = world.get_resource::<Selection>().map(|s| s.ids.iter().copied().collect()).unwrap_or_default();
    let (solids, seed, reach): (Vec<u64>, Option<u64>, Option<usize>) = world.get_resource::<crate::brushes::BrushSel>().map(|b| (b.ids.iter().copied().collect(), b.seed, b.reach)).unwrap_or_default();
    if loading_shared {
        // Initial OpenShared (local -> server) and Full reload (old server copy -> new server copy) are
        // server-driven transitions and must never park the outgoing document over the incoming server cache.
        let old_shared = crate::collab::client::is_server_cache_path(&path)
            || with(|st| find(st, &path).is_some_and(|i| st.saved.tabs[i].label.is_some()));
        if old_shared {
            with(|st| {
                if let Some(i) = find(st, &path) {
                    st.saved.tabs.remove(i);
                    take_kept(st, &path);
                    store(st);
                }
            });
            return Ok(());
        }
        let _ = std::fs::remove_file(parked_file(&path));
        with(|st| {
            let lesson = find(st, &path).is_some_and(|i| st.saved.tabs[i].lesson);
            let (label, shared_map) = find(st, &path).map(|i| (st.saved.tabs[i].label.clone(), st.saved.tabs[i].shared_map.clone())).unwrap_or_default();
            let tab = Tab { path: norm(&path), parked: false, cam, points, solids, seed, reach, lesson, label, shared_map };
            match find(st, &path) {
                Some(i) => st.saved.tabs[i] = tab,
                None => st.saved.tabs.push(tab),
            }
            take_kept(st, &path);
            store(st);
        });
        return Ok(());
    }
    if crate::collab::active(world) {
        if !wanted || !crate::collab::client::can_park_away(world) {
            let msg = "Не удалось переключить вкладку: онлайн-карта сейчас обновляется или не готова к переходу.".to_string();
            wlog!("вкладка {}: {msg}", path.display());
            if let Some(mut a) = world.get_resource_mut::<Actions>() {
                a.report = Some(Report {
                    title: "Не удалось переключить вкладку".into(),
                    lines: vec![msg.clone(), "Текущая онлайн-карта осталась открытой.".into()],
                    warnings: vec![],
                    error: true,
                });
            }
            return Err(msg);
        }
        if let Err(e) = crate::collab::client::park_away(world) {
            wlog!("вкладка {}: онлайн-сессия не отложена: {e}", path.display());
            if let Some(mut a) = world.get_resource_mut::<Actions>() {
                a.report = Some(Report {
                    title: "Не удалось переключить вкладку".into(),
                    lines: vec![
                        format!("Не удалось сохранить состояние онлайн-карты перед переключением: {e}"),
                        "Текущая онлайн-карта, история отмены и правки остались на месте. Исправьте причину и попробуйте снова.".into(),
                    ],
                    warnings: vec![],
                    error: true,
                });
            }
            return Err(e);
        }
        let c = world.resource::<crate::collab::client::Collab>();
        let label = Some(shared_label(c.mode == crate::collab::proto::Mode::Code, &c.server_name, &c.map_name));
        let shared_map = Some(c.map_name.clone());
        with(|st| {
            let tab = Tab { path: norm(&path), parked: false, cam, points, solids, seed, reach, lesson: false, label, shared_map };
            match find(st, &path) {
                Some(i) => st.saved.tabs[i] = tab,
                None => st.saved.tabs.push(tab),
            }
            take_kept(st, &path);
            store(st);
        });
        return Ok(());
    }
    // an old copy opened for a look keeps nothing: it comes back as the copy was
    let park = wanted && !crate::app::history::is_view_copy(&path);
    let dirty = world.resource::<Editor>().doc.is_dirty();
    let file = parked_file(&path);
    let t = Instant::now();
    let mut parked = false;
    let mut failed = false;
    if park && dirty {
        match crashcopy::park(&world.resource::<Editor>().doc, &file) {
            Ok(()) => {
                parked = true;
                wlog!("вкладка {}: несохранённое отложено в {} ({} мс)", path.display(), file.display(), t.elapsed().as_millis());
            }
            Err(e) => {
                failed = true;
                // the crash copy is brought up to this moment instead: it is offered when the map is next opened
                crashcopy::snapshot(&world.resource::<Editor>().doc);
                let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                if !crashcopy::write_now("вкладка не отложена") {
                    // written nowhere: the map stays on screen with its work
                    let msg = format!("Не удалось отложить несохранённые правки карты «{name}»: {e}. Копию на случай сбоя записать тоже не удалось.");
                    wlog!("вкладка {}: {msg}", path.display());
                    world.resource_mut::<Actions>().report = Some(Report {
                        title: "Вкладка не переключена".into(),
                        lines: vec![msg.clone(), "Карта осталась открытой вместе с правками. Сохраните её или освободите место на диске и попробуйте снова.".into()],
                        warnings: vec![],
                        error: true,
                    });
                    return Err(msg);
                }
                wlog!("вкладка {}: несохранённое не отложено: {e}", path.display());
                world.resource_mut::<Actions>().report = Some(Report {
                    title: "Правки не отложены".into(),
                    lines: vec![format!("Не удалось отложить несохранённые правки карты «{name}»: {e}"), "Они записаны в копию на случай сбоя: редактор предложит их, когда эта карта откроется после перезапуска.".into()],
                    warnings: vec![],
                    error: true,
                });
            }
        }
    }
    // a failed parking leaves the last good one where it was
    if !parked && !failed {
        let _ = std::fs::remove_file(&file);
    }
    let parked_now = parked;
    let parked = parked || (failed && file.exists());
    let kept = (park && !failed).then(|| {
        let history = std::mem::take(&mut *world.resource_mut::<History>());
        let mut ed = world.resource_mut::<Editor>();
        Kept { stamp: ed.doc.disk, base_hash: ed.doc.base_hash(), dirty, history, touched: std::mem::take(&mut ed.touched), found: std::mem::take(&mut ed.found) }
    });
    let listed = with(|st| {
        let lesson = find(st, &path).is_some_and(|i| st.saved.tabs[i].lesson);
        let (label, shared_map) = find(st, &path).map(|i| (st.saved.tabs[i].label.clone(), st.saved.tabs[i].shared_map.clone())).unwrap_or_default();
        let tab = Tab { path: norm(&path), parked, cam, points, solids, seed, reach, lesson, label, shared_map };
        match find(st, &path) {
            Some(i) => st.saved.tabs[i] = tab,
            None => st.saved.tabs.push(tab),
        }
        take_kept(st, &path);
        if let Some(k) = kept {
            st.kept.insert(norm(&path), k);
        }
        store(st)
    });
    // only once the work is in a parked copy the list names: the crash copy would offer the same work twice,
    // and without the list the parked copy would be found by nothing
    if parked_now && listed {
        crashcopy::clear(crashcopy::Clear::Saved);
    }
    Ok(())
}

/// A map has loaded and replaced whatever was open: it becomes the current tab, and what was parked for it
/// comes back.
pub fn arrived(world: &mut World) {
    let Some(path) = world.get_resource::<Editor>().map(|e| e.doc.path.clone()) else { return };
    if !keeper() {
        with(|st| st.single = Some(norm(&path)));
        return;
    }
    let shared = world.get_resource::<crate::collab::client::Collab>().filter(|_| crate::collab::active(world));
    let label = shared.map(|c| shared_label(c.mode == crate::collab::proto::Mode::Code, &c.server_name, &c.map_name));
    let shared_map = shared.map(|c| c.map_name.clone());
    let (tab, kept, started) = with(|st| {
        // a lesson's map left behind with nothing unsaved is done with
        let before = st.saved.tabs.len();
        st.saved.tabs.retain(|t| !t.lesson || t.parked || same_path(&t.path, &path));
        // the same shared map comes back under a new cache name after a rejoin or a restart: one tab for it
        if label.is_some() {
            st.saved.tabs.retain(|t| t.parked || same_path(&t.path, &path) || t.label != label || t.shared_map != shared_map);
        }
        if st.saved.tabs.len() != before {
            store(st);
        }
        let tab = match find(st, &path) {
            Some(i) => {
                if label.is_some() && (st.saved.tabs[i].label != label || st.saved.tabs[i].shared_map != shared_map) {
                    st.saved.tabs[i].label = label.clone();
                    st.saved.tabs[i].shared_map = shared_map.clone();
                    store(st);
                }
                st.saved.tabs[i].clone()
            }
            None => {
                let t = Tab { path: norm(&path), label: label.clone(), shared_map: shared_map.clone(), ..Default::default() };
                st.saved.tabs.push(t.clone());
                store(st);
                t
            }
        };
        st.single = Some(norm(&path));
        let started = st.switch_started.take().filter(|(p, _)| same_path(p, &path)).map(|(_, t)| t);
        (tab, take_kept(st, &path), started)
    });
    if crate::collab::client::is_parked_path(world, &path) {
        if let Some(c) = &tab.cam {
            put_camera(world, c);
        }
        reselect(world, &tab);
        crate::collab::client::resume_away(world);
        with(|st| {
            if let Some(t) = started {
                let s = t.elapsed().as_secs_f32();
                st.last_switch_s = Some(s);
                wlog!("вкладка {}: возврат в Онлайн за {:.2} с", path.display(), s);
            }
        });
        return;
    }
    if crate::collab::active(world) {
        return;
    }
    let back = if tab.parked { put_back(world, &path) } else { Back::Nothing };
    let (stamp, hash) = {
        let d = &world.resource::<Editor>().doc;
        (d.disk, d.base_hash())
    };
    let mut kept_history = false;
    // the kept list belongs to exactly this file with exactly the work laid back
    let fits = |k: &Kept| if k.dirty { matches!(back, Back::Laid(_)) } else { matches!(back, Back::Nothing) };
    if let Some(k) = kept.filter(|k| k.stamp == stamp && k.base_hash == hash && fits(k)) {
        *world.resource_mut::<History>() = k.history;
        let mut ed = world.resource_mut::<Editor>();
        ed.touched = k.touched;
        ed.found = k.found;
        kept_history = true;
    }
    let laid = if let Back::Laid(n) = back { n } else { 0 };
    if laid > 0 && !kept_history && !with(|st| st.saved.told_undo) {
        with(|st| {
            st.saved.told_undo = true;
            store(st);
        });
        world.resource_mut::<Actions>().report = Some(Report {
            title: "Правки вкладки на месте".into(),
            lines: vec![
                format!("Несохранённые правки карты «{}» вернулись.", tab.title()),
                "Прежние шаги отмены этой карты после перезапуска не сохраняются: отмена вернёт карту сразу к сохранённому файлу.".into(),
            ],
            warnings: vec![],
            error: false,
        });
    }
    if let Some(c) = &tab.cam {
        put_camera(world, c);
    }
    reselect(world, &tab);
    with(|st| {
        if let Some(t) = started {
            let s = t.elapsed().as_secs_f32();
            st.last_switch_s = Some(s);
            wlog!("вкладка {}: переход {:.2} с, вернулось правок {laid}, список отмены {}", path.display(), s, if kept_history { "сохранён" } else { "начат заново" });
        }
    });
}

enum Back {
    Nothing,
    Laid(usize),
    /// The work did not go back over the map; it is safe elsewhere and the user was told where.
    Elsewhere,
}

/// Lays the parked copy of `path` over the map just opened. The copy stays until the map is saved or its
/// changes are undone (see [`clean`]): a crash before the crash copy is first written loses nothing.
fn put_back(world: &mut World, path: &Path) -> Back {
    let file = parked_file(path);
    if !file.exists() {
        return Back::Nothing;
    }
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let kept = crashcopy::load(&file, &world.resource::<Editor>().doc);
    let parked_at = modified(&file);
    match kept {
        crashcopy::Kept::Same(auto, id) => {
            let c = crate::changes_between(&auto, &world.resource::<Editor>().doc, id.world);
            match crate::lay_back(world, "Правки до перехода на другую вкладку", c) {
                Ok(n) => {
                    // a crash copy left by a dead editor and older than the parked work would take it back
                    // if offered; it goes beside the parked copies instead, kept but not offered
                    for f in crashcopy::find(path, &[]) {
                        if parked_at.is_some_and(|p| f.modified <= p) {
                            let to = aside(&f.file, "older");
                            match std::fs::rename(&f.file, &to) {
                                Ok(()) => wlog!("вкладка {}: копия на случай сбоя старее отложенных правок, убрана в {}", path.display(), to.display()),
                                Err(e) => wlog!("вкладка {}: старую копию {} убрать не удалось: {e}", path.display(), f.file.display()),
                            }
                        }
                    }
                    Back::Laid(n)
                }
                Err(e) => {
                    wlog!("вкладка {}: отложенное не вернулось: {e}", path.display());
                    set_apart(world, path, &file, format!("Отложенные правки карты «{name}» не легли на карту: {e}"));
                    Back::Elsewhere
                }
            }
        }
        // the map was changed on disk meanwhile (another program, another editor): the work is not laid
        // over a map it was not made for; it becomes a map of its own beside it
        crashcopy::Kept::Other { .. } => {
            let to = crashcopy::separate_name(path);
            let made = crashcopy::separate_text(&file, world.resource::<Editor>().doc.source()).and_then(|t| {
                let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&to).map_err(|e| format!("{}: {e}", to.display()))?;
                std::io::Write::write_all(&mut f, t.as_bytes()).map_err(|e| format!("{}: {e}", to.display()))
            });
            match made {
                Ok(()) => {
                    forget_parked(path);
                    world.resource_mut::<Actions>().report = Some(Report {
                        title: "Карта изменилась".into(),
                        lines: vec![
                            format!("Файл карты «{name}» изменился, пока её вкладка ждала, поэтому несохранённые правки не наложены поверх."),
                            format!("Они сохранены отдельной картой: {}", to.display()),
                        ],
                        warnings: vec![],
                        error: false,
                    });
                }
                Err(e) => set_apart(world, path, &file, format!("Файл карты «{name}» изменился, пока её вкладка ждала, а отдельной картой правки записать не удалось: {e}")),
            }
            Back::Elsewhere
        }
        crashcopy::Kept::Unreadable => {
            set_apart(world, path, &file, format!("Отложенные правки карты «{name}» не читаются."));
            Back::Elsewhere
        }
    }
}

/// A parked copy that could not go back is moved out of the way under a name nothing cleans up, and the
/// user is told where it is.
fn set_apart(world: &mut World, path: &Path, file: &Path, why: String) {
    let to = aside(file, "kept");
    let lines = match std::fs::rename(file, &to) {
        Ok(()) => vec![why, format!("Они целы в файле {} — его можно открыть как карту.", to.display())],
        Err(e) => vec![why, format!("Они остались в файле {} ({e}).", file.display())],
    };
    wlog!("вкладка {}: {}", path.display(), lines.join(" "));
    forget_parked(path);
    world.resource_mut::<Actions>().report = Some(Report { title: "Правки не вернулись".into(), lines, warnings: vec![], error: true });
}

/// A free name in the tabs folder for a copy nothing offers or cleans up.
fn aside(file: &Path, what: &str) -> PathBuf {
    let stem = file.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let _ = std::fs::create_dir_all(dir());
    (1..).map(|n| dir().join(format!("{stem}.{what}{n}.vmf"))).find(|p| !p.exists()).unwrap_or_else(|| dir().join(format!("{stem}.{what}.vmf")))
}

fn forget_parked(path: &Path) {
    with(|st| {
        if let Some(i) = find(st, path) {
            st.saved.tabs[i].parked = false;
            store(st);
        }
    });
}

/// The open map has nothing unsaved any more (saved, undone to its file, or thrown away): nothing of it
/// stays parked.
pub fn clean(path: &Path) {
    with(|st| {
        let Some(i) = find(st, path) else { return };
        if st.saved.tabs[i].parked {
            st.saved.tabs[i].parked = false;
            let _ = std::fs::remove_file(parked_file(path));
            store(st);
        }
    });
}

/// «Сохранить как»: the tab now holds the new file; what was parked for the old one is in it.
pub fn renamed(was: &Path, now: &Path) {
    if same_path(was, now) {
        return;
    }
    if !keeper() {
        with(|st| st.single = Some(norm(now)));
        return;
    }
    with(|st| {
        let _ = std::fs::remove_file(parked_file(was));
        take_kept(st, was);
        if let Some(i) = find(st, now) {
            // the new file had a tab of its own: it is this one now; what was parked for it no longer fits
            // the file, so it is kept aside, not thrown away
            let old = parked_file(now);
            if old.exists() {
                let to = aside(&old, "kept");
                match std::fs::rename(&old, &to) {
                    Ok(()) => wlog!("вкладка {}: файл записан поверх, её отложенные правки убраны в {}", now.display(), to.display()),
                    Err(e) => wlog!("вкладка {}: отложенные правки остались в {} ({e})", now.display(), old.display()),
                }
            }
            take_kept(st, now);
            st.saved.tabs.remove(i);
        }
        match find(st, was) {
            Some(i) => {
                st.saved.tabs[i].path = norm(now);
                st.saved.tabs[i].parked = false;
            }
            None => st.saved.tabs.push(Tab { path: norm(now), ..Default::default() }),
        }
        st.single = Some(norm(now));
        store(st);
    });
}

fn reselect(world: &mut World, tab: &Tab) {
    let doc = &world.resource::<Editor>().doc;
    let solids: Vec<u64> = tab.solids.iter().copied().filter(|id| doc.solid(*id).is_some()).collect();
    let points: std::collections::BTreeSet<u64> = tab.points.iter().copied().filter(|id| doc.get(*id).is_some()).collect();
    // the editor keeps one kind picked at a time (a thing picked ends a block pick, brushes::system): blocks,
    // with the block the pick grew from and how far it reached, or things
    if !solids.is_empty() {
        let seed = tab.seed.filter(|s| solids.contains(s)).or(solids.first().copied());
        crate::brushes::select(world, solids, false, seed, tab.reach.filter(|r| *r < crate::brushes::REACH.len()));
    } else if !points.is_empty() {
        world.resource_mut::<Selection>().ids = points;
    }
}

/// The open map closed (back to the start screen): its tab goes, and so does anything parked for it.
pub fn closed(path: &Path) -> Option<PathBuf> {
    with(|st| {
        let on_screen = st.single.as_ref().is_some_and(|c| same_path(c, path));
        if on_screen {
            st.single = None;
        }
        if st.owner != Some(true) {
            return None;
        }
        // the way back belongs to the map on screen; a tab closed from the strip beside it leaves it alone
        let then = if on_screen { st.then_open.take() } else { None };
        let i = find(st, path)?;
        st.saved.tabs.remove(i);
        take_kept(st, path);
        let _ = std::fs::remove_file(parked_file(path));
        store(st);
        if let Some(t) = then {
            return find(st, &t).map(|_| t);
        }
        // the neighbour takes its place, as in a browser
        let shown: Vec<&Tab> = st.saved.tabs.iter().filter(|t| !t.lesson || t.parked).collect();
        shown.get(i.min(shown.len().saturating_sub(1))).map(|t| t.path.clone())
    })
}

fn current(world: &World) -> Option<PathBuf> {
    world.get_resource::<Editor>().filter(|_| crate::app::has_map(world)).map(|e| e.doc.path.clone())
}

/// Requests of the strip, the keys and the control port.
#[derive(Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum TabsReq {
    State,
    /// Go to this tab (by its place in the strip or its file).
    Switch {
        #[serde(default)]
        index: Option<usize>,
        #[serde(default)]
        path: Option<PathBuf>,
    },
    /// The next tab, or the one before with `back`.
    Next {
        #[serde(default)]
        back: bool,
    },
    /// Close a tab (the open one when neither is given). The open one asks about unsaved changes the usual
    /// way; one not on screen with parked changes asks here, and `choice` (open / discard / cancel) answers.
    /// The lesson is over: its practice map closes and the map the person was on before it comes back.
    LessonOver,
    Close {
        #[serde(default)]
        index: Option<usize>,
        #[serde(default)]
        path: Option<PathBuf>,
        #[serde(default)]
        choice: Option<String>,
    },
}

pub fn state_json(world: &World) -> Value {
    let cur = current(world);
    let dirty = world.get_resource::<Editor>().is_some_and(|e| e.doc.is_dirty());
    let collab = world.get_resource::<crate::collab::client::Collab>();
    let tabs: Vec<Value> = list()
        .iter()
        .map(|t| {
            let on = cur.as_ref().is_some_and(|c| same_path(c, &t.path));
            let online = crate::collab::client::is_online_tab(world, &t.path);
            let online_phase = if online { collab.map(|c| c.phase.code()) } else { None };
            let online_away = online && collab.is_some_and(|c| c.away());
            let unsaved = if online { false } else if on { dirty } else { t.parked };
            json!({
                "path": t.path.display().to_string(),
                "title": t.title(),
                "active": on,
                "unsaved": unsaved,
                "parked": t.parked,
                "online": online,
                "online_phase": online_phase,
                "online_away": online_away,
            })
        })
        .collect();
    json!({"tabs": tabs, "last_switch_s": with(|st| st.last_switch_s), "asking_close": asking_close().map(|p| p.display().to_string()), "loading": !world.resource::<crate::Loaded>().done})
}

fn pick(index: Option<usize>, path: Option<PathBuf>) -> Result<PathBuf, String> {
    let tabs = list();
    match (index, path) {
        (Some(i), _) => tabs.get(i).map(|t| t.path.clone()).ok_or_else(|| format!("no tab {i}")),
        (None, Some(p)) => tabs.iter().find(|t| same_path(&t.path, &p)).map(|t| t.path.clone()).ok_or_else(|| format!("no tab for {}", p.display())),
        (None, None) => Err("give index or path".into()),
    }
}

pub const LESSON_HELD: &str = "Сейчас идёт урок на этой карте. Чтобы перейти на другую вкладку, сначала закончите или закройте урок.";

/// Why leaving the open map is not possible now, in words for the user.
pub fn held(world: &World) -> Option<&'static str> {
    if world.get_resource::<crate::collab::room::Room>().is_some_and(|r| r.stopping()) {
        return Some("Подождите, пока комната закончит сохранять карту.");
    }
    if crate::collab::active(world) && !crate::collab::client::can_park_away(world) {
        return Some("Подождите, пока завершится подключение к общей карте.");
    }
    if world.get_resource::<crate::lessons::Lessons>().is_some_and(|l| l.active()) {
        return Some(LESSON_HELD);
    }
    if !world.resource::<crate::Loaded>().done {
        return Some("Карта ещё открывается.");
    }
    None
}

pub fn switch(world: &mut World, to: &Path) -> Result<Option<PathBuf>, String> {
    if current(world).is_some_and(|c| same_path(&c, to)) {
        return Ok(None);
    }
    if let Some(why) = held(world) {
        world.resource_mut::<Actions>().last_ui = Some(why.into());
        return Err(why.into());
    }
    crate::app::files::check_vmf(to)?;
    if world.contains_resource::<crate::ui::UiState>() {
        crate::ui::modebar::let_go(world);
    }
    with(|st| {
        st.park_for = Some(to.to_path_buf());
        st.switch_started = Some((to.to_path_buf(), Instant::now()));
    });
    wlog!("вкладка: переход на {}", to.display());
    Ok(Some(to.to_path_buf()))
}

/// What the request did, or the map to load next.
pub enum Out {
    Done(Result<Value, String>),
    Load(PathBuf),
    Then(crate::actions::Action),
}

fn load_or(world: &World, r: Result<Option<PathBuf>, String>) -> Out {
    match r {
        Ok(Some(p)) => Out::Load(p),
        Ok(None) => Out::Done(Ok(state_json(world))),
        Err(e) => Out::Done(Err(e)),
    }
}

pub fn execute(world: &mut World, req: TabsReq) -> Out {
    match req {
        TabsReq::State => Out::Done(Ok(state_json(world))),
        TabsReq::Switch { index, path } => {
            let r = pick(index, path).and_then(|p| switch(world, &p));
            load_or(world, r)
        }
        TabsReq::Next { back } => {
            let tabs = list();
            let Some(cur) = current(world) else { return Out::Done(Err("no map is open".into())) };
            let Some(i) = tabs.iter().position(|t| same_path(&t.path, &cur)) else { return Out::Done(Err("the open map has no tab".into())) };
            if tabs.len() < 2 {
                return Out::Done(Ok(state_json(world)));
            }
            let j = if back { (i + tabs.len() - 1) % tabs.len() } else { (i + 1) % tabs.len() };
            let r = switch(world, &tabs[j].path);
            load_or(world, r)
        }
        TabsReq::LessonOver => {
            let Some(cur) = current(world).filter(|c| is_lesson(c)) else { return Out::Done(Ok(state_json(world))) };
            // a save that failed leaves the practice map open, with its way back, and says why itself
            if world.resource::<Editor>().doc.is_dirty() {
                return Out::Done(Err("the lesson's map is not saved: it stays open".into()));
            }
            let keeps = keeper();
            let back = with(|st| {
                st.practice = None;
                let b = st.saved.back_to.take().filter(|b| !same_path(b, &cur) && b.exists() && (!keeps || find(st, b).is_some()));
                store(st);
                b
            });
            // begun from the start screen there is nothing to go back to: the practice map stays the one map open,
            // and goes from the strip once another map takes the window
            let Some(back) = back else { return Out::Done(Ok(state_json(world))) };
            wlog!("урок закончен: его карта {} закрывается, назад к {}", cur.display(), back.display());
            if !keeps {
                // one map in this window: the person's map opens in place of the saved practice map
                return Out::Then(crate::actions::Action::App(crate::app::AppReq::Open { path: back, force: false }));
            }
            with(|st| {
                st.then_open = Some(back);
                st.neighbour = true;
            });
            Out::Then(crate::actions::Action::App(crate::app::AppReq::Close { force: false }))
        }
        TabsReq::Close { index, path, choice } => {
            if !world.resource::<crate::Loaded>().done {
                return Out::Done(Err("a map is loading".into()));
            }
            // neither: the open map
            let p = match (index, path) {
                (None, None) => match current(world) {
                    Some(c) => c,
                    None => return Out::Done(Err("no map is open".into())),
                },
                (i, p) => match pick(i, p) {
                    Ok(p) => p,
                    Err(e) => return Out::Done(Err(e)),
                },
            };
            if crate::collab::client::is_online_tab(world, &p) {
                crate::collab::room::ask_leave_or_stop(world);
                return Out::Done(Ok(json!({"asked": "leave_online", "tab": p.display().to_string()})));
            }
            if current(world).is_some_and(|c| same_path(&c, &p)) {
                // the usual question about unsaved changes comes first; «Отмена» drops the flag
                with(|st| st.neighbour = true);
                return Out::Then(crate::actions::Action::App(crate::app::AppReq::Close { force: false }));
            }
            let parked = list().iter().any(|t| same_path(&t.path, &p) && t.parked);
            match choice.as_deref() {
                None if parked => {
                    with(|st| st.ask_close = Some(p.clone()));
                    Out::Done(Ok(json!({"asked": "unsaved changes", "tab": p.display().to_string()})))
                }
                None | Some("discard") => {
                    with(|st| st.ask_close = None);
                    closed(&p);
                    wlog!("вкладка {} закрыта{}", p.display(), if parked { ", отложенные правки выброшены" } else { "" });
                    Out::Done(Ok(state_json(world)))
                }
                Some("open") => {
                    with(|st| st.ask_close = None);
                    let r = switch(world, &p);
                    load_or(world, r)
                }
                Some("cancel") => {
                    with(|st| st.ask_close = None);
                    Out::Done(Ok(json!({"cancelled": true})))
                }
                Some(other) => Out::Done(Err(format!("choice is open, discard or cancel, not {other}"))),
            }
        }
    }
}

#[cfg(test)]
static TEST_LOCK: Mutex<()> = Mutex::new(());

#[cfg(test)]
pub(crate) struct TabsTestGuard {
    _lock: MutexGuard<'static, ()>,
    pub(crate) dir: PathBuf,
}

#[cfg(test)]
impl TabsTestGuard {
    pub(crate) fn new(name: &str) -> Self {
        let lock = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let dir = std::env::temp_dir().join(format!("rh_tabs_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let tabs_dir = dir.join("tabs");
        std::fs::create_dir_all(&tabs_dir).unwrap();
        *TEST_DIR.lock().unwrap_or_else(|e| e.into_inner()) = Some(tabs_dir);
        *STATE.lock().unwrap_or_else(|e| e.into_inner()) = Some(State { owner: Some(true), ..Default::default() });
        Self { _lock: lock, dir }
    }

    pub(crate) fn set_keeper(&self, keeps: bool) {
        with(|st| st.owner = Some(keeps));
    }

    pub(crate) fn set_tabs(&self, tabs: Vec<Tab>) {
        with(|st| {
            st.saved.tabs = tabs;
            store(st);
        });
    }
}

#[cfg(test)]
impl Drop for TabsTestGuard {
    fn drop(&mut self) {
        *STATE.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *TEST_DIR.lock().unwrap_or_else(|e| e.into_inner()) = None;
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn a_shared_map_tab_goes_by_the_maps_name_not_its_cache_file() {
        assert_eq!(shared_label(false, "Сервер карт", "obschaya_karta"), "Сервер карт");
        assert_eq!(shared_label(false, " ", "obschaya_karta.vmf"), "Карта с сервера");
        assert_eq!(shared_label(true, "", "together"), "Комната: together");
        let t = Tab { path: PathBuf::from("C:/x/data/together/ab/shared-dcb142d2.vmf"), label: Some(shared_label(false, "Мельница", "m1")), shared_map: Some("m1".into()), ..Default::default() };
        assert_eq!(t.title(), "Мельница");
        // the file name only in the hover
        assert_eq!(t.tip(), "Мельница\nкарта на сервере: m1");
        // a tab list written before labels reads as before
        let old: Tab = serde_json::from_str(r#"{"path":"C:/maps/a.vmf"}"#).unwrap();
        assert_eq!(old.title(), "a");
    }

    #[test]
    fn one_window_holds_the_lock_and_it_is_free_once_that_window_lets_go() {
        let d = std::env::temp_dir().join(format!("rh_tabs_lock_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&d);
        let lock = d.join("tabs.lock");
        // a lock left by a window that crashed
        std::fs::write(&lock, "999999").unwrap();
        let first = lock_at(&lock).expect("a stale lock is taken over");
        assert_eq!(std::fs::read_to_string(&lock).unwrap(), std::process::id().to_string());
        #[cfg(windows)]
        {
            assert!(lock_at(&lock).is_none(), "a second window gets no lock while the first holds it");
            assert!(std::fs::remove_file(&lock).is_err(), "nor can it delete it");
        }
        drop(first);
        assert!(lock_at(&lock).is_some(), "free once the first lets go");
        let _ = std::fs::remove_dir_all(&d);
    }
    #[test]
    fn a_tab_list_reads_back() {
        let s = Saved { tabs: vec![Tab { path: "C:/maps/a.vmf".into(), parked: true, cam: Some(Cam { pos: [1.0, 2.0, 3.0], yaw: 0.5, pitch: -0.2 }), points: vec![4], solids: vec![9, 10], seed: Some(9), reach: Some(2), lesson: true, label: None, shared_map: None }], told_undo: true, back_to: Some("C:/maps/b.vmf".into()) };
        assert!(serde_json::to_string(&s).unwrap().contains("back_to"));
        let back: Saved = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back.tabs.len(), 1);
        assert_eq!(back.tabs[0].cam, s.tabs[0].cam);
        assert_eq!(back.tabs[0].solids, vec![9, 10]);
        assert_eq!((back.tabs[0].seed, back.tabs[0].reach, back.tabs[0].lesson), (Some(9), Some(2), true));
        assert!(back.told_undo && back.tabs[0].parked);
        // an older list without the newer fields still reads
        let old: Saved = serde_json::from_str(r#"{"tabs":[{"path":"b.vmf"}]}"#).unwrap();
        assert_eq!(old.tabs[0].title(), "b");
        assert!(!old.tabs[0].parked);
    }

    #[test]
    fn parked_work_comes_back_as_the_same_map() {
        let dir = std::env::temp_dir().join(format!("rh_tabs_test_{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let map = dir.join("a.vmf");
        let text = "versioninfo\n{\n}\nworld\n{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n}\nentity\n{\n\t\"id\" \"2\"\n\t\"classname\" \"info_target\"\n\t\"targetname\" \"t\"\n\t\"origin\" \"0 0 0\"\n}\n";
        std::fs::write(&map, text).unwrap();
        let open = || {
            let mut d = doc::Doc::from_text(map.clone(), text.to_string()).unwrap();
            d.disk = doc::stamp(&map);
            d
        };
        let mut d = open();
        let mut e = d.get(2).unwrap().clone();
        e.set("origin", "64 0 0");
        d.put(2, Some(e)).unwrap();
        let parked = dir.join("a.parked.vmf");
        crashcopy::park(&d, &parked).unwrap();
        let fresh = open();
        let crashcopy::Kept::Same(auto, id) = crashcopy::load(&parked, &fresh) else { panic!("the parked copy does not fit its map") };
        let c = crate::changes_between(&auto, &fresh, id.world);
        assert_eq!(c.states.len(), 1);
        assert_eq!(c.states[0].1.as_ref().and_then(|e| e.get("origin")), Some("64 0 0"));
        // the map's file is never what the parking writes
        assert_eq!(std::fs::read_to_string(&map).unwrap(), text);
        // the same map changed on disk meanwhile: the parked work does not fit it any more
        std::fs::write(&map, text.replace("\"t\"", "\"t2\"")).unwrap();
        let changed = doc::Doc::from_text(map.clone(), std::fs::read_to_string(&map).unwrap()).unwrap();
        assert!(matches!(crashcopy::load(&parked, &changed), crashcopy::Kept::Other { .. }));
        let _ = std::fs::remove_dir_all(&dir);
    }

    pub(crate) fn vmf_with_marker(marker: &str) -> String {
        format!(
            "versioninfo\n{{\n}}\nworld\n{{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n}}\nentity\n{{\n\t\"id\" \"2\"\n\t\"classname\" \"info_target\"\n\t\"targetname\" \"{marker}\"\n}}\n"
        )
    }

    pub(crate) fn editor_of(doc: doc::Doc) -> Editor {
        let bvh = std::sync::Arc::new(crate::pick::Bvh::new(Vec::new()));
        Editor {
            doc,
            world_bvh: bvh.clone(),
            water_bvh: bvh,
            revision: 0,
            saved_revision: 0,
            touched: Default::default(),
            found: Default::default(),
        }
    }

    pub(crate) fn test_world(doc: doc::Doc) -> World {
        let mut w = World::new();
        w.insert_resource(editor_of(doc));
        w.init_resource::<crate::collab::client::Collab>();
        w.init_resource::<Selection>();
        w.init_resource::<crate::editor::Ents>();
        w.init_resource::<crate::editor::ViewState>();
        w.init_resource::<History>();
        w.init_resource::<crate::objhist::ObjHist>();
        w.init_resource::<crate::app::Session>();
        w.insert_resource(Actions::new(std::time::Duration::ZERO));
        w.insert_resource(crate::Loaded { done: true, ..Default::default() });
        w
    }

    pub(crate) fn open_doc(path: &Path) -> doc::Doc {
        let mut d = doc::Doc::from_text(path.to_path_buf(), std::fs::read_to_string(path).unwrap()).unwrap();
        d.disk = doc::stamp(path);
        d
    }

    #[test]
    fn tabs_leaving_refuses_switch_on_park_write_failure_and_preserves_state() {
        use crate::collab::client::{Collab, Phase};
        use crate::collab::proto::{Peer, Role};

        let g = TabsTestGuard::new("park_fail");
        let local = g.dir.join("local.vmf");
        let cache = g.dir.join("shared.vmf");
        std::fs::write(&local, vmf_with_marker("local_doc")).unwrap();
        std::fs::write(&cache, vmf_with_marker("online_orig")).unwrap();

        let mut w = test_world(open_doc(&local));
        arrived(&mut w);

        let mut shared_doc = open_doc(&cache);
        shared_doc.track_net(true);
        shared_doc.give_lease(500, 600);
        w.insert_resource(editor_of(shared_doc));
        {
            let mut c = w.resource_mut::<Collab>();
            c.phase = Phase::Lost;
            c.cache = Some(cache.clone());
            c.map_name = "room.vmf".into();
            c.me = Some(Peer { id: 1, name: "Ян".into(), color: [0; 3], user: "Ян".into(), role: Role::Editor });
        }
        arrived(&mut w);

        // Create an unsent pending edit on the disconnected Online map.
        let mut e2 = w.resource::<Editor>().doc.get(2).unwrap().clone();
        e2.set("targetname", "online_unsent_edit");
        crate::editor::apply(&mut w, "Имя", vec![(2, Some(e2))]).unwrap();
        assert_eq!(w.resource::<History>().undo.len(), 1);
        assert_eq!(w.resource::<Editor>().doc.net_touched_any(), 1);

        // Inject write failure by replacing the cache file path with a directory.
        std::fs::remove_file(&cache).unwrap();
        std::fs::create_dir_all(&cache).unwrap();

        let Out::Load(next) = execute(&mut w, TabsReq::Switch { index: None, path: Some(local.clone()) }) else {
            panic!("expected switch to local tab");
        };
        let err = leaving(&mut w, &next).unwrap_err();
        assert!(err.contains("Не удалось записать снимок"), "{err}");
        assert!(w.resource::<Actions>().report.as_ref().is_some_and(|r| r.error));
        assert!(crate::collab::active(&w) && !crate::collab::client::away(&w));
        assert!(same_path(&w.resource::<Editor>().doc.path, &cache));
        assert_eq!(w.resource::<Editor>().doc.get(2).unwrap().get("targetname"), Some("online_unsent_edit"));
        assert_eq!(w.resource::<Editor>().doc.net_touched_any(), 1);
        assert_eq!(w.resource::<Editor>().doc.lease_left(), Some(100));
        assert_eq!(w.resource::<History>().undo.len(), 1);

        // Fix the blocking directory and retry through the real tab command.
        std::fs::remove_dir(&cache).unwrap();
        let Out::Load(next) = execute(&mut w, TabsReq::Switch { index: None, path: Some(local.clone()) }) else {
            panic!("expected retry switch to local tab");
        };
        leaving(&mut w, &next).unwrap();
        assert!(!crate::collab::active(&w) && crate::collab::client::away(&w));
        assert!(std::fs::read_to_string(&cache).unwrap().contains("online_unsent_edit"));
    }

    #[test]
    fn initial_join_with_local_map_open_never_parks_local_over_shared_cache() {
        use crate::collab::client::{Collab, Phase};
        use crate::collab::proto::ToClient;

        let g = TabsTestGuard::new("initial_join");
        let local = g.dir.join("local.vmf");
        let shared_new = g.dir.join("shared-new.vmf");
        std::fs::write(&local, vmf_with_marker("local_marker")).unwrap();
        std::fs::write(&shared_new, vmf_with_marker("server_marker")).unwrap();

        let mut w = test_world(open_doc(&local));
        arrived(&mut w);
        // Put a local undo step in History to prove it is never combined with the incoming server scene.
        let mut e2 = w.resource::<Editor>().doc.get(2).unwrap().clone();
        e2.set("targetname", "local_marker_edited");
        crate::editor::apply(&mut w, "Имя", vec![(2, Some(e2))]).unwrap();
        assert_eq!(w.resource::<History>().undo.len(), 1);

        // Simulate on_map having written shared_new and entered Phase::Loading, with a queued remote message.
        {
            let mut c = w.resource_mut::<Collab>();
            c.phase = Phase::Loading;
            c.cache = Some(shared_new.clone());
            c.map_name = "server_map.vmf".into();
        }
        crate::collab::client::test_on_msg(&mut w, ToClient::Left { peer: 9 });
        assert_eq!(crate::collab::client::test_waiting_len(&w), 1);

        // OpenShared runs with force=true (no park_for): leaving must NOT park local over shared_new.
        leaving(&mut w, &shared_new).unwrap();
        assert!(!crate::collab::client::away(&w));
        assert!(!crate::collab::client::is_parked_path(&w, &shared_new));
        let disk = std::fs::read_to_string(&shared_new).unwrap();
        assert!(disk.contains("server_marker") && !disk.contains("local_marker"), "{disk}");
        assert_eq!(crate::collab::client::test_waiting_len(&w), 1, "remote queue must not be discarded");

        // Loader installs the server scene and calls arrived: must NOT trigger resume_away or leak local History.
        w.insert_resource(editor_of(open_doc(&shared_new)));
        w.insert_resource(History::default());
        arrived(&mut w);
        assert!(!crate::collab::client::away(&w));
        assert_eq!(w.resource::<Collab>().phase, Phase::Loading);
        assert_eq!(crate::collab::client::test_waiting_len(&w), 1);
        assert!(w.resource::<History>().undo.is_empty());
        assert_eq!(list().len(), 2);
    }

    #[test]
    fn full_reload_never_parks_old_server_doc_over_new_cache() {
        use crate::collab::client::{Collab, Phase};
        use crate::collab::proto::{Peer, Role, ToClient};

        let g = TabsTestGuard::new("full_reload");
        let local = g.dir.join("local.vmf");
        let shared_old = g.dir.join("shared-old.vmf");
        let shared_new = g.dir.join("shared-new.vmf");
        std::fs::write(&local, vmf_with_marker("local_marker")).unwrap();
        std::fs::write(&shared_old, vmf_with_marker("old_server_marker")).unwrap();
        std::fs::write(&shared_new, vmf_with_marker("new_server_marker")).unwrap();

        let mut old_doc = open_doc(&shared_old);
        old_doc.track_net(true);
        let mut w = test_world(old_doc);
        {
            let mut c = w.resource_mut::<Collab>();
            c.phase = Phase::Live;
            c.cache = Some(shared_old.clone());
            c.map_name = "arena.vmf".into();
            c.me = Some(Peer { id: 1, name: "Ян".into(), color: [0; 3], user: "Ян".into(), role: Role::Editor });
        }
        arrived(&mut w);

        // Full reload: on_map already pointed c.cache to shared_new and switched to Phase::Loading while Editor is still shared_old.
        {
            let mut c = w.resource_mut::<Collab>();
            c.phase = Phase::Loading;
            c.cache = Some(shared_new.clone());
        }
        crate::collab::client::test_on_msg(&mut w, ToClient::Left { peer: 7 });
        assert_eq!(crate::collab::client::test_waiting_len(&w), 1);

        // Even a deliberate switch to a local tab during Phase::Loading must be refused rather than parking old over new.
        park_for(&local);
        assert!(leaving(&mut w, &local).is_err());
        assert!(!crate::collab::client::away(&w));
        assert_eq!(crate::collab::client::test_waiting_len(&w), 1);

        // The actual OpenShared full reload transition succeeds without parking old_server_marker over shared_new.
        leaving(&mut w, &shared_new).unwrap();
        assert!(!crate::collab::client::away(&w));
        assert!(!crate::collab::client::is_parked_path(&w, &shared_new));
        let disk = std::fs::read_to_string(&shared_new).unwrap();
        assert!(disk.contains("new_server_marker") && !disk.contains("old_server_marker"), "{disk}");
        assert_eq!(crate::collab::client::test_waiting_len(&w), 1);

        w.insert_resource(editor_of(open_doc(&shared_new)));
        w.insert_resource(History::default());
        arrived(&mut w);
        assert!(!crate::collab::client::away(&w));
        assert_eq!(w.resource::<Collab>().phase, Phase::Loading);
        assert_eq!(crate::collab::client::test_waiting_len(&w), 1);
        let tabs = list();
        assert_eq!(tabs.len(), 1);
        assert!(same_path(&tabs[0].path, &shared_new));
    }

    #[test]
    fn real_tab_commands_round_trip_online_and_local() {
        use crate::collab::client::{Collab, Phase};
        use crate::collab::proto::{Peer, Role};

        let g = TabsTestGuard::new("round_trip");
        let local = g.dir.join("local.vmf");
        let shared = g.dir.join("shared.vmf");
        std::fs::write(&local, vmf_with_marker("local_orig")).unwrap();
        std::fs::write(&shared, vmf_with_marker("online_orig")).unwrap();

        // Start on local tab, then join shared map via Loading -> arrived -> Live.
        let mut w = test_world(open_doc(&local));
        arrived(&mut w);
        {
            let mut c = w.resource_mut::<Collab>();
            c.phase = Phase::Loading;
            c.cache = Some(shared.clone());
            c.map_name = "room.vmf".into();
            c.me = Some(Peer { id: 1, name: "Ян".into(), color: [0; 3], user: "Ян".into(), role: Role::Editor });
        }
        leaving(&mut w, &shared).unwrap();
        let mut sdoc = open_doc(&shared);
        sdoc.track_net(true);
        sdoc.give_lease(400, 500);
        w.insert_resource(editor_of(sdoc));
        w.insert_resource(History::default());
        arrived(&mut w);
        w.resource_mut::<Collab>().phase = Phase::Live;

        // TabsReq::State reports Online phase code cleanly.
        let Out::Done(Ok(st)) = execute(&mut w, TabsReq::State) else { panic!("expected state") };
        let tabs_arr = st["tabs"].as_array().unwrap();
        assert_eq!(tabs_arr.len(), 2);
        let online_entry = tabs_arr.iter().find(|t| t["online"] == true).unwrap();
        assert_eq!(online_entry["online_phase"], "live");
        assert_eq!(online_entry["online_away"], false);

        // Edit the Online map, then switch to local via real TabsReq::Next.
        let mut e2 = w.resource::<Editor>().doc.get(2).unwrap().clone();
        e2.set("targetname", "online_changed");
        crate::editor::apply(&mut w, "Имя", vec![(2, Some(e2))]).unwrap();

        let Out::Load(to_local) = execute(&mut w, TabsReq::Next { back: false }) else {
            panic!("expected Next to switch to local tab");
        };
        assert!(same_path(&to_local, &local));
        leaving(&mut w, &to_local).unwrap();
        w.insert_resource(editor_of(open_doc(&local)));
        w.insert_resource(History::default());
        arrived(&mut w);
        assert!(crate::collab::client::away(&w) && !crate::collab::active(&w));

        let Out::Done(Ok(st_away)) = execute(&mut w, TabsReq::State) else { panic!("expected state") };
        let away_entry = st_away["tabs"].as_array().unwrap().iter().find(|t| t["online"] == true).unwrap();
        assert_eq!(away_entry["online_phase"], "live");
        assert_eq!(away_entry["online_away"], true);

        // Edit local map, then return to Online via real TabsReq::Next.
        let mut le2 = w.resource::<Editor>().doc.get(2).unwrap().clone();
        le2.set("targetname", "local_changed");
        crate::editor::apply(&mut w, "Имя", vec![(2, Some(le2))]).unwrap();

        let Out::Load(to_online) = execute(&mut w, TabsReq::Next { back: false }) else {
            panic!("expected Next to return to online tab");
        };
        assert!(same_path(&to_online, &shared));
        leaving(&mut w, &to_online).unwrap();
        w.insert_resource(editor_of(open_doc(&shared)));
        w.insert_resource(History::default());
        arrived(&mut w);

        assert!(crate::collab::active(&w) && !crate::collab::client::away(&w));
        assert_eq!(w.resource::<Editor>().doc.get(2).unwrap().get("targetname"), Some("online_changed"));
        assert_eq!(w.resource::<History>().undo.len(), 1);
        assert_eq!(w.resource::<Editor>().doc.lease_left(), Some(100));
    }
}
