//! Several maps open as tabs, one of them loaded at a time. The map left behind is parked: its unsaved
//! changes go into a copy in the data folder (never into its own file — that is written only by «Сохранить»),
//! and its camera, selection and undo list are kept. Picking its tab again opens the map from its file and
//! lays the parked changes back over it. The list and the parked copies outlive a restart and a crash; the
//! undo list lives in memory only, so after a restart the changes come back as one undo step.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::Instant;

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

#[derive(Clone, Debug, Serialize, Deserialize)]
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
}

impl Tab {
    pub fn title(&self) -> String {
        self.path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "карта".into())
    }
}

#[derive(Default, Serialize, Deserialize)]
struct Saved {
    tabs: Vec<Tab>,
    /// The «undo starts over» note was shown once.
    #[serde(default)]
    told_undo: bool,
}

/// What a tab keeps in memory while another map is loaded: valid only while its file stays as it was.
struct Kept {
    stamp: Option<doc::Stamp>,
    history: History,
    touched: std::collections::HashSet<u64>,
    found: HashMap<u64, Option<doc::Ent>>,
}

#[derive(Default)]
struct State {
    loaded: bool,
    saved: Saved,
    kept: HashMap<PathBuf, Kept>,
    /// The next map that replaces the open one parks it (a tab switch, «Открыть» with changes); without it
    /// the changes were thrown away on purpose.
    park_next: bool,
    switch_started: Option<Instant>,
    pub last_switch_s: Option<f32>,
    /// A tab not on screen whose parked changes would be lost by closing it: the question is up.
    pub ask_close: Option<PathBuf>,
    /// The open map is being closed from the strip: its neighbour comes next, not the start screen.
    neighbour: bool,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    let mut g: MutexGuard<Option<State>> = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let st = g.get_or_insert_with(State::default);
    if !st.loaded {
        st.loaded = true;
        st.saved = std::fs::read_to_string(list_file()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        // a parked copy that is gone (cleaned by hand) leaves nothing to bring back
        for t in &mut st.saved.tabs {
            t.parked = t.parked && parked_file(&t.path).exists();
        }
    }
    f(st)
}

fn dir() -> PathBuf {
    crashcopy::data_dir().with_file_name("tabs")
}

fn list_file() -> PathBuf {
    dir().join("tabs.json")
}

pub fn parked_file(path: &Path) -> PathBuf {
    dir().join(format!("{}.parked.vmf", crashcopy::key_of(path)))
}

fn store(st: &State) {
    let _ = std::fs::create_dir_all(dir());
    let tmp = list_file().with_extension("tmp");
    let text = serde_json::to_string_pretty(&st.saved).unwrap_or_default();
    if std::fs::write(&tmp, text).is_ok() {
        let _ = std::fs::rename(&tmp, list_file());
    }
}

fn find(st: &State, path: &Path) -> Option<usize> {
    st.saved.tabs.iter().position(|t| same_path(&t.path, path))
}

/// The tabs as the strip shows them.
pub fn list() -> Vec<Tab> {
    with(|st| st.saved.tabs.clone())
}

pub fn asking_close() -> Option<PathBuf> {
    with(|st| st.ask_close.clone())
}

/// The next load of another map parks the open one.
pub fn park_next() {
    with(|st| st.park_next = true);
}

/// The map did not load: the open one stays, nothing is parked.
pub fn load_failed() {
    with(|st| {
        st.park_next = false;
        st.switch_started = None;
    });
}

pub fn take_neighbour() -> bool {
    with(|st| std::mem::take(&mut st.neighbour))
}

/// Opening another map with unsaved changes needs no question when they can be parked.
pub fn can_park(world: &World) -> bool {
    !crate::collab::active(world)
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

/// The open map is about to be replaced by `next` (its scene has loaded). Parks it unless its changes were
/// thrown away on purpose.
pub fn leaving(world: &mut World, next: &Path) {
    let Some(path) = world.get_resource::<Editor>().map(|e| e.doc.path.clone()) else { return };
    if same_path(&path, next) {
        return;
    }
    let park = with(|st| std::mem::take(&mut st.park_next));
    let shared = crate::collab::active(world);
    let cam = camera(world);
    let points: Vec<u64> = world.resource::<Selection>().ids.iter().copied().collect();
    let solids: Vec<u64> = world.get_resource::<crate::brushes::BrushSel>().map(|b| b.ids.iter().copied().collect()).unwrap_or_default();
    let dirty = world.resource::<Editor>().doc.is_dirty();
    let file = parked_file(&path);
    let t = Instant::now();
    let parked = if park && dirty && !shared {
        match crashcopy::park(&world.resource::<Editor>().doc, &file) {
            Ok(()) => {
                // the parked copy holds the work now; the crash copy of it would only offer it twice
                crashcopy::clear(crashcopy::Clear::Saved);
                wlog!("вкладка {}: несохранённое отложено в {} ({} мс)", path.display(), file.display(), t.elapsed().as_millis());
                true
            }
            Err(e) => {
                wlog!("вкладка {}: несохранённое не отложено: {e}", path.display());
                world.resource_mut::<Actions>().report = Some(Report {
                    title: "Правки не отложены".into(),
                    lines: vec![format!("Не удалось сохранить несохранённые правки карты «{}» в запасную копию: {e}", path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()), "Они остались в копии на случай сбоя и будут предложены, когда вы снова откроете эту карту.".into()],
                    warnings: vec![],
                    error: true,
                });
                false
            }
        }
    } else {
        let _ = std::fs::remove_file(&file);
        false
    };
    let kept = (park && !shared).then(|| {
        let history = std::mem::take(&mut *world.resource_mut::<History>());
        let mut ed = world.resource_mut::<Editor>();
        Kept { stamp: ed.doc.disk, history, touched: std::mem::take(&mut ed.touched), found: std::mem::take(&mut ed.found) }
    });
    with(|st| {
        let tab = Tab { path: path.clone(), parked, cam, points, solids };
        match find(st, &path) {
            Some(i) => st.saved.tabs[i] = tab,
            None => st.saved.tabs.push(tab),
        }
        st.kept.retain(|p, _| !same_path(p, &path));
        if let Some(k) = kept {
            st.kept.insert(path.clone(), k);
        }
        store(st);
    });
}

/// A map has loaded and replaced whatever was open: it becomes the current tab, and what was parked for it
/// comes back.
pub fn arrived(world: &mut World) {
    let Some(path) = world.get_resource::<Editor>().map(|e| e.doc.path.clone()) else { return };
    let (tab, kept, started) = with(|st| {
        let tab = match find(st, &path) {
            Some(i) => st.saved.tabs[i].clone(),
            None => {
                let t = Tab { path: path.clone(), parked: false, cam: None, points: Vec::new(), solids: Vec::new() };
                st.saved.tabs.push(t.clone());
                store(st);
                t
            }
        };
        let k = st.kept.iter().position(|(p, _)| same_path(p, &path)).and_then(|_| {
            let key = st.kept.keys().find(|p| same_path(p, &path)).cloned()?;
            st.kept.remove(&key)
        });
        (tab, k, st.switch_started.take())
    });
    if crate::collab::active(world) {
        return;
    }
    let mut laid = 0;
    if tab.parked {
        laid = put_back(world, &path);
    }
    let stamp = world.resource::<Editor>().doc.disk;
    let mut kept_history = false;
    if let Some(k) = kept.filter(|k| k.stamp == stamp) {
        *world.resource_mut::<History>() = k.history;
        let mut ed = world.resource_mut::<Editor>();
        ed.touched = k.touched;
        ed.found = k.found;
        kept_history = true;
    }
    if laid > 0 && !kept_history && !with(|st| st.saved.told_undo) {
        with(|st| {
            st.saved.told_undo = true;
            store(st);
        });
        world.resource_mut::<Actions>().report = Some(Report {
            title: "Правки вкладки на месте".into(),
            lines: vec![
                format!("Несохранённые правки карты «{}» вернулись.", tab.title()),
                "Список отмены этой карты после перезапуска начинается заново: все вернувшиеся правки отменяются одним шагом Ctrl+Z.".into(),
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

/// Lays the parked copy of `path` over the map just opened. The copy stays until the map is saved or its
/// changes are undone (see [`clean`]): a crash before the crash copy is first written loses nothing. Returns
/// how many changes came back.
fn put_back(world: &mut World, path: &Path) -> usize {
    let file = parked_file(path);
    if !file.exists() {
        return 0;
    }
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let kept = crashcopy::load(&file, &world.resource::<Editor>().doc);
    match kept {
        crashcopy::Kept::Same(auto, id) => {
            let c = crate::changes_between(&auto, &world.resource::<Editor>().doc, id.world);
            match crate::lay_back(world, "Правки до перехода на другую вкладку", c) {
                Ok(n) => n,
                Err(e) => {
                    wlog!("вкладка {}: отложенное не вернулось: {e}", path.display());
                    world.resource_mut::<Actions>().report = Some(Report { title: "Правки не вернулись".into(), lines: vec![format!("Отложенные правки карты «{name}» не легли на карту: {e}"), format!("Они целы в файле {}", file.display())], warnings: vec![], error: true });
                    0
                }
            }
        }
        // the map was changed on disk meanwhile (another program, another editor): the work is not laid
        // over a map it was not made for; it becomes a map of its own beside it
        crashcopy::Kept::Other { .. } => {
            let to = crashcopy::separate_name(path);
            let r = crashcopy::separate_text(&file, world.resource::<Editor>().doc.source()).and_then(|t| std::fs::write(&to, t).map_err(|e| e.to_string()));
            let lines = match r {
                Ok(()) => {
                    let _ = std::fs::remove_file(&file);
                    vec![
                        format!("Файл карты «{name}» изменился, пока её вкладка ждала, поэтому несохранённые правки не наложены поверх."),
                        format!("Они сохранены отдельной картой: {}", to.display()),
                    ]
                }
                Err(e) => vec![format!("Файл карты «{name}» изменился, пока её вкладка ждала. Отложенные правки остались в {}: {e}", file.display())],
            };
            world.resource_mut::<Actions>().report = Some(Report { title: "Карта изменилась".into(), lines, warnings: vec![], error: false });
            0
        }
        crashcopy::Kept::Unreadable => {
            wlog!("вкладка {}: отложенная копия не читается: {}", path.display(), file.display());
            0
        }
    }
}

/// The open map has nothing unsaved any more (saved, or undone to its file): nothing of it stays parked.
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

fn reselect(world: &mut World, tab: &Tab) {
    let doc = &world.resource::<Editor>().doc;
    let solids: Vec<u64> = tab.solids.iter().copied().filter(|id| doc.solid(*id).is_some()).collect();
    let points: std::collections::BTreeSet<u64> = tab.points.iter().copied().filter(|id| doc.get(*id).is_some()).collect();
    if !solids.is_empty() {
        crate::brushes::select(world, solids.clone(), false, solids.first().copied(), None);
    } else if !points.is_empty() {
        world.resource_mut::<Selection>().ids = points;
    }
}

/// The open map closed (back to the start screen): its tab goes, and so does anything parked for it.
pub fn closed(path: &Path) -> Option<PathBuf> {
    with(|st| {
        let i = find(st, path)?;
        st.saved.tabs.remove(i);
        st.kept.retain(|p, _| !same_path(p, path));
        let _ = std::fs::remove_file(parked_file(path));
        store(st);
        // the neighbour takes its place, as in a browser
        st.saved.tabs.get(i).or_else(|| st.saved.tabs.last()).map(|t| t.path.clone())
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
    /// Close a tab. The open one asks about unsaved changes the usual way; one not on screen with parked
    /// changes asks here, and `choice` (open / discard / cancel) answers.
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
    let tabs: Vec<Value> = list()
        .iter()
        .map(|t| {
            let on = cur.as_ref().is_some_and(|c| same_path(c, &t.path));
            json!({"path": t.path.display().to_string(), "title": t.title(), "active": on, "unsaved": if on { dirty } else { t.parked }, "parked": t.parked})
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

/// Why switching away is not possible now, in words for the user.
fn held(world: &World) -> Option<&'static str> {
    if crate::collab::active(world) {
        return Some("Сейчас вы правите карту вместе с другими. Чтобы перейти на другую вкладку, сначала выйдите из совместной правки («Онлайн» → «Выйти»).");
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
    with(|st| {
        st.park_next = true;
        st.switch_started = Some(Instant::now());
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

pub fn execute(world: &mut World, req: TabsReq) -> Out {
    match req {
        TabsReq::State => Out::Done(Ok(state_json(world))),
        TabsReq::Switch { index, path } => match pick(index, path).and_then(|p| switch(world, &p)) {
            Ok(Some(p)) => Out::Load(p),
            Ok(None) => Out::Done(Ok(state_json(world))),
            Err(e) => Out::Done(Err(e)),
        },
        TabsReq::Next { back } => {
            let tabs = list();
            let Some(cur) = current(world) else { return Out::Done(Err("no map is open".into())) };
            let Some(i) = tabs.iter().position(|t| same_path(&t.path, &cur)) else { return Out::Done(Err("the open map has no tab".into())) };
            if tabs.len() < 2 {
                return Out::Done(Ok(state_json(world)));
            }
            let j = if back { (i + tabs.len() - 1) % tabs.len() } else { (i + 1) % tabs.len() };
            match switch(world, &tabs[j].path) {
                Ok(Some(p)) => Out::Load(p),
                Ok(None) => Out::Done(Ok(state_json(world))),
                Err(e) => Out::Done(Err(e)),
            }
        }
        TabsReq::Close { index, path, choice } => {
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
                    match switch(world, &p) {
                        Ok(Some(p)) => Out::Load(p),
                        Ok(None) => Out::Done(Ok(state_json(world))),
                        Err(e) => Out::Done(Err(e)),
                    }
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
mod tests {
    use super::*;

    #[test]
    fn a_tab_list_reads_back() {
        let s = Saved { tabs: vec![Tab { path: "C:/maps/a.vmf".into(), parked: true, cam: Some(Cam { pos: [1.0, 2.0, 3.0], yaw: 0.5, pitch: -0.2 }), points: vec![4], solids: vec![9, 10] }], told_undo: true };
        let back: Saved = serde_json::from_str(&serde_json::to_string(&s).unwrap()).unwrap();
        assert_eq!(back.tabs.len(), 1);
        assert_eq!(back.tabs[0].cam, s.tabs[0].cam);
        assert_eq!(back.tabs[0].solids, vec![9, 10]);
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
        let _ = std::fs::remove_dir_all(&dir);
    }
}
