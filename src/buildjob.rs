//! «Собрать»: the build dialog with its modes (черновик, область, полная), live progress per stage,
//! cancel, and the first error in plain Russian with a jump to the place. The work itself is
//! `edits.py build --mode=…` (build_hammer/tools/buildmodes.py); it reports through `@@ {json}` lines.

use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiPrimaryContextPass, egui};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::actions::{Action, Actions};
use crate::editor::{Editor, Selection};
use crate::icons::Icon;
use crate::ui::{form, theme};

pub const MODES: [(&str, &str, &str); 3] = [
    ("draft", "Черновик", "Быстрый свет без HDR и мягких теней, видимость по-быстрому. Только проверить, как всё стоит, — друзьям такую карту не отдавать."),
    ("area", "Область", "Только кусок карты вокруг камеры или выбранного, запечатанный небом. Быстрый взгляд на одно место."),
    ("full", "Полная", "Полный расчёт видимости и света, обычного и HDR, — дольше всех. Эту собирайте, чтобы играть и отдавать карту друзьям."),
];

fn mode_label(m: &str) -> &'static str {
    MODES.iter().find(|x| x.0 == m).map(|x| x.1).unwrap_or("Сборка")
}

fn stage_label(s: &str) -> &'static str {
    match s {
        "vbsp" => "Геометрия",
        "vvis" => "Видимость",
        "vrad" => "Свет",
        "pack" => "Упаковка файлов",
        "install" => "В игру",
        _ => "Шаг",
    }
}

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct CompileReq {
    /// plan, start, status, cancel, dialog
    #[serde(default)]
    pub op: String,
    #[serde(default)]
    pub mode: Option<String>,
    /// Area box in Source units: x0 y0 z0 x1 y1 z1.
    #[serde(default, rename = "box")]
    pub area: Option<[f32; 6]>,
    /// Several boxes built together, sealed as one (build areas): x0 y0 z0 x1 y1 z1 each.
    #[serde(default)]
    pub areas: Option<Vec<[f32; 6]>>,
    /// The name of the area each of `areas` belongs to, for the build window.
    #[serde(default)]
    pub area_names: Option<Vec<String>>,
    /// Area around: "camera" (default) or "selection".
    #[serde(default)]
    pub around: Option<String>,
    #[serde(default)]
    pub radius: Option<f32>,
    #[serde(default)]
    pub spawn: Option<[f32; 3]>,
    #[serde(default)]
    pub install: Option<bool>,
    /// Open the map in the local Garry's Mod client after a good build.
    #[serde(default)]
    pub launch: Option<bool>,
    /// Idle priority on half the cores: slower, the computer stays usable.
    #[serde(default)]
    pub gentle: Option<bool>,
    /// NavGen makes the map's .nav after a good build (not for «Область»).
    #[serde(default)]
    pub nav: Option<bool>,
    /// open_log: the log file to open.
    #[serde(default)]
    pub path: Option<String>,
}

#[derive(Default, Debug)]
pub struct JobState {
    /// The names of the build's areas, by box, for what the window says about them.
    pub area_names: Vec<String>,
    pub lines: Vec<String>,
    pub stages: Vec<String>,
    pub why: String,
    pub estimate: HashMap<String, f64>,
    pub current: Option<String>,
    pub step: HashMap<String, (String, u32)>,
    pub done: HashMap<String, f64>,
    pub error: Option<Value>,
    pub finished: Option<Value>,
    pub area: Option<Value>,
    pub pak: Option<Value>,
    /// What the compilers threw away and went on, in words.
    pub notes: Vec<String>,
    /// What the build kept from the last one, in words for the window.
    pub reused: Vec<String>,
    pub exit: Option<i32>,
    pub cancelled: bool,
    pub stage_started: Option<Instant>,
    /// A line about the map itself shown on the window, not only in the details; true when it warns.
    pub note: Option<(String, bool)>,
    /// Models the finished build could not load: its static copies are not in the map.
    pub lost: Vec<String>,
    /// The map's name in the game when it differs from its file's.
    pub game_name: Option<String>,
    /// Where the compilers' logs of a plain build are: its work folder while it runs, the output folder after.
    pub log_dir: Option<PathBuf>,
}

/// The line about the map's name in the game, when the file's name could not be it.
fn game_name_words(n: &str) -> String {
    format!("В игре карта будет называться «{n}»: в имени её файла есть буквы или знаки, которых игра не понимает. Сам файл не переименован.")
}

/// The log file of a stage: a plain build keeps them in `log_dir`, the working copy's build in its own output.
fn stage_log(job: &Job, st: &JobState, stage: &str) -> PathBuf {
    if let Some(d) = &st.log_dir {
        return d.join(format!("{stage}.log"));
    }
    let d = std::env::var_os("WF_OUT_DIR").map(PathBuf::from).unwrap_or_else(|| crate::scene::default_paths().wf.join("build_hammer/out"));
    let d = if job.mode == "area" { d.join("area") } else { d };
    d.join(format!("{stage}.log"))
}

fn shown_window(world: &mut World) -> bool {
    let mut q = world.query_filtered::<&bevy::window::Window, With<bevy::window::PrimaryWindow>>();
    q.iter(world).next().is_some_and(|w| w.visible)
}

/// A log in Notepad; a check (WF_LAUNCH_DRY) or a hidden test window only notes what it would open.
fn open_log_file(world: &mut World, path: &str) -> Result<Value, String> {
    let p = PathBuf::from(path);
    if !p.is_file() {
        return Err(format!("Журнала сборки нет: {}", p.display()));
    }
    let dry = std::env::var_os("WF_LAUNCH_DRY").is_some() || !shown_window(world);
    if !dry {
        Command::new("notepad").arg(&p).spawn().map_err(|e| format!("Блокнот не открылся: {e}"))?;
    }
    crate::wlog!("журнал сборки{}: {}", if dry { " (не открывался, проверка)" } else { "" }, p.display());
    world.resource_mut::<BuildUi>().opened_log = Some(p.display().to_string());
    Ok(json!({"opened": p.display().to_string(), "dry": dry}))
}

/// The area line of the window, as shown.
fn area_words(a: &Value) -> String {
    let n = |k: &str| a.get(k).and_then(|x| x.as_u64()).unwrap_or(0);
    let mut s = format!("В области блоков {}, вещей {}", n("solids"), n("entities"));
    if n("linked") > 0 {
        s += &format!(", из них {} взято снаружи: на них ссылается то, что внутри", n("linked"));
    }
    s.push('.');
    let left: Vec<String> = a.get("left_out").and_then(|x| x.as_array()).map(|l| l.iter().filter_map(|x| x.as_str()).map(|x| format!("«{x}»")).collect()).unwrap_or_default();
    if !left.is_empty() {
        let more = left.len().saturating_sub(5);
        s += &format!(" Не вошли, хотя на них ссылается то, что внутри: {}{}.", left[..left.len().min(5)].join(", "), if more > 0 { format!(" и ещё {more}") } else { String::new() });
    }
    for g in a.get("grown").and_then(|x| x.as_array()).into_iter().flatten() {
        let name = g.get("name").and_then(|x| x.as_str()).map_or("Область".to_string(), |n| format!("Область «{n}»"));
        let what = g.get("what").and_then(|x| x.as_str()).unwrap_or("блоки");
        let verb = if what == "блоки" { "проходят" } else { "проходит" };
        s += &format!("\n{name} расширена: через её границу {verb} {what}");
        if g.get("cut").and_then(|x| x.as_bool()) == Some(true) {
            s += ", а что вышло за её новую границу, в сборку не вошло";
        }
        if g.get("past").and_then(|x| x.as_bool()) == Some(true) {
            s += ", землю область взяла целиком";
        }
        s.push('.');
    }
    let gone: Vec<&str> = a.get("dropped").and_then(|x| x.as_array()).map(|l| l.iter().filter_map(|x| x.as_str()).collect()).unwrap_or_default();
    if !gone.is_empty() {
        s += "\n";
        s += &crate::cordon::say_names("Не вошли — ось или точка, вокруг которой они движутся, слишком далеко за областью", &gone);
    }
    if n("portals") > 0 {
        s += &format!("\nРазделение видимости в проёмах ({}) в этой сборке выключено: у вырезанного куска карты с ним сборка не проходит. Сборка всей карты его сохранит.", n("portals"));
    }
    if a.get("fitted").and_then(|x| x.as_bool()) == Some(true) {
        s += " Область выходила за край карты или была тоньше 64 — собрана подогнанная.";
    }
    s
}

pub struct Job {
    pub mode: String,
    pub pid: u32,
    pub started: Instant,
    pub launch: bool,
    pub launched: Option<String>,
    pub state: Arc<Mutex<JobState>>,
    pub nav: crate::buildnav::Step,
}

impl Job {
    pub fn running(&self) -> bool {
        self.state.lock().unwrap().exit.is_none()
    }
}

#[derive(Default)]
pub struct PlanState {
    pub result: Option<Result<Value, String>>,
}

#[derive(Resource)]
pub struct BuildUi {
    pub dialog: bool,
    pub mode: String,
    pub install: bool,
    pub launch: bool,
    pub gentle: bool,
    pub around_selection: bool,
    pub radius: f32,
    pub plan: Option<Arc<Mutex<PlanState>>>,
    pub job: Option<Job>,
    pub show_job: bool,
    pub copied: Option<Instant>,
    /// The open map is not the working copy: built by plainbuild, without area and install.
    pub plain: bool,
    /// Why the last «Собрать» of the open dialog did not start.
    pub refused: Option<String>,
    /// «Собрать навигацию», and why it cannot be ticked here (no NavGen).
    pub nav: bool,
    pub nav_off: Option<String>,
    /// The last log «Открыть журнал» opened (or, in a check, would have).
    pub opened_log: Option<String>,
    /// The command search asked to copy the error of the last build.
    pub copy_asked: bool,
}

impl Default for BuildUi {
    fn default() -> Self {
        Self { dialog: false, mode: "draft".into(), install: false, launch: false, gentle: false, around_selection: false, radius: 1536.0, plan: None, job: None, show_job: false, copied: None, plain: false, refused: None, nav: false, nav_off: None, opened_log: None, copy_asked: false }
    }
}

/// Set by the toolbar button and F9 without a system parameter; the dialog system picks it up.
static OPEN_REQ: Mutex<bool> = Mutex::new(false);

pub fn open_dialog() {
    *OPEN_REQ.lock().unwrap() = true;
}

/// What the command search can do with the last build.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Last {
    /// A log of it is known.
    pub log: bool,
    /// Its window can be shown again.
    pub job: bool,
    pub error: bool,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ask {
    Log,
    Result,
    CopyError,
}

/// The log of the last build that ran a compiler: the stage that failed, else the last one that ran. Kept
/// after its window is closed and the job is gone.
static LAST_LOG: Mutex<Option<String>> = Mutex::new(None);
static LAST: Mutex<Last> = Mutex::new(Last { log: false, job: false, error: false });
static ASKED: Mutex<Vec<Ask>> = Mutex::new(Vec::new());

pub fn last() -> Last {
    *LAST.lock().unwrap()
}

pub fn ask(a: Ask) {
    ASKED.lock().unwrap().push(a);
}

static BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// For the toolbar: a mode build is running.
pub fn busy() -> bool {
    BUSY.load(std::sync::atomic::Ordering::Relaxed)
}

/// Any build of the working copy still running, mode build or the older plain one.
pub fn running(world: &World) -> bool {
    world.get_resource::<BuildUi>().is_some_and(|b| b.job.as_ref().is_some_and(|j| j.running()))
        || world.get_resource::<Actions>().is_some_and(|a| a.build.as_ref().is_some_and(|b| !b.proc.done()))
}

pub fn add(app: &mut App) {
    app.init_resource::<BuildUi>().add_systems(Update, (open_requests, after_finish)).add_systems(EguiPrimaryContextPass, windows);
}

fn open_requests(mut b: ResMut<BuildUi>, mut actions: ResMut<Actions>) {
    BUSY.store(b.job.as_ref().is_some_and(|j| j.running()), std::sync::atomic::Ordering::Relaxed);
    let mut error = false;
    if let Some(job) = b.job.as_ref() {
        let st = job.state.lock().unwrap();
        error = st.error.is_some();
        let failed = st.error.as_ref().and_then(|e| e.get("log")).and_then(|x| x.as_str()).filter(|l| !l.is_empty()).map(str::to_string);
        let ran = st.current.as_deref().filter(|s| matches!(*s, "vbsp" | "vvis" | "vrad")).map(|s| stage_log(job, &st, s).display().to_string());
        if let Some(l) = failed.or(ran) {
            *LAST_LOG.lock().unwrap() = Some(l);
        }
    }
    *LAST.lock().unwrap() = Last { log: LAST_LOG.lock().unwrap().is_some(), job: b.job.is_some(), error };
    for a in std::mem::take(&mut *ASKED.lock().unwrap()) {
        match a {
            Ask::Log => {
                if let Some(path) = LAST_LOG.lock().unwrap().clone() {
                    push(&mut actions, json!({"cmd": "compile", "op": "open_log", "path": path}));
                }
            }
            Ask::Result => b.show_job = b.job.is_some(),
            Ask::CopyError => {
                b.show_job = b.job.is_some();
                b.copy_asked = true;
            }
        }
    }
    let req = std::mem::take(&mut *OPEN_REQ.lock().unwrap());
    if req {
        if b.job.as_ref().is_some_and(|j| j.running()) {
            b.show_job = true;
        } else {
            // the last result would stay behind the dialog with its title showing over it
            b.show_job = false;
            b.dialog = true;
            b.plan = None;
            if let Ok(a) = serde_json::from_value::<Action>(json!({"cmd": "compile", "op": "plan"})) {
                actions.push(a);
            }
        }
    }
}

/// After a good build: open the map in the game if asked.
fn after_finish(mut b: ResMut<BuildUi>, paths: Res<crate::AppPaths>) {
    let mut gmod = paths.0.gmod.clone();
    let Some(job) = b.job.as_mut() else { return };
    // the game reads the .nav when the map loads: it opens once the navigation is done
    if !job.launch || job.launched.is_some() || job.nav.pending() {
        return;
    }
    let st = job.state.lock().unwrap();
    let Some(fin) = st.finished.clone() else { return };
    drop(st);
    let map = fin.get("map").and_then(|m| m.as_str()).unwrap_or(crate::limits::TEST_NAME).to_string();
    if let Some(g) = fin.get("gmod").and_then(|g| g.as_str()) {
        gmod = g.into();
    }
    job.launched = Some(match launch_game(&gmod, &map) {
        Ok(how) => how,
        Err(e) => format!("не вышло открыть игру ({e}). Запустите Garry's Mod сами и введите в консоли: map {map}"),
    });
}

// ---------------------------------------------------------------- process

#[cfg(windows)]
fn no_window(c: &mut Command) {
    use std::os::windows::process::CommandExt;
    c.creation_flags(0x0800_0000 | crate::bg::BELOW_NORMAL_PRIORITY_CLASS);
}
#[cfg(not(windows))]
fn no_window(_: &mut Command) {}

/// The project's own content folder: the compilers search it first and the packer takes from it. The plan gets
/// it too — what a build may reuse depends on the folders it reads.
const OWN_CONTENT: &str = "WF_PROJECT_CONTENT";

fn spawn(python: &std::path::Path, script: &std::path::Path, args: &[String], own: Option<&std::path::Path>) -> Result<(u32, Arc<Mutex<JobState>>), String> {
    let mut c = Command::new(python);
    c.arg("-u").arg(script).args(args).env("PYTHONIOENCODING", "utf-8").env("PYTHONUTF8", "1");
    if let Some(d) = own {
        c.env(OWN_CONTENT, d);
    }
    if let Some(dir) = script.parent() {
        c.current_dir(dir);
    }
    c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    no_window(&mut c);
    let mut child = c.spawn().map_err(|e| format!("{}: {e}", python.display()))?;
    let pid = child.id();
    let state = Arc::new(Mutex::new(JobState::default()));
    let out = child.stdout.take().unwrap();
    let err = child.stderr.take().unwrap();
    let s1 = state.clone();
    let t1 = crate::bg::spawn(move || {
        for l in BufReader::new(out).lines().map_while(Result::ok) {
            take_line(&s1, l);
        }
    });
    let s2 = state.clone();
    let t2 = crate::bg::spawn(move || {
        for l in BufReader::new(err).lines().map_while(Result::ok) {
            s2.lock().unwrap().lines.push(l);
        }
    });
    let s3 = state.clone();
    crate::bg::spawn(move || {
        let code = child.wait().map(|s| s.code().unwrap_or(-1)).unwrap_or(-1);
        let _ = t1.join();
        let _ = t2.join();
        let out = s3.lock().unwrap().finished.as_ref().and_then(|f| f.get("out")?.as_str().map(std::path::PathBuf::from));
        let lost = out.filter(|_| code == 0).map(|p| crate::opt::lost_of(&p)).unwrap_or_default();
        let mut s = s3.lock().unwrap();
        s.lost = lost;
        s.exit = Some(code);
    });
    Ok((pid, state))
}

fn take_line(st: &Arc<Mutex<JobState>>, l: String) {
    let mut s = st.lock().unwrap();
    let Some(js) = l.strip_prefix("@@ ") else {
        s.lines.push(l);
        return;
    };
    let Ok(v) = serde_json::from_str::<Value>(js) else { return };
    let get = |k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
    match v.get("ev").and_then(|e| e.as_str()).unwrap_or("") {
        "plan" => {
            s.stages = v.get("stages").and_then(|x| x.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
            s.why = get("why");
            if let Some(m) = v.get("estimate").and_then(|e| e.as_object()) {
                for (k, x) in m {
                    if let Some(f) = x.as_f64() {
                        s.estimate.insert(k.clone(), f);
                    }
                }
            }
        }
        "stage" => {
            s.current = Some(get("stage"));
            s.stage_started = Some(Instant::now());
        }
        "pct" => {
            let pct = v.get("pct").and_then(|x| x.as_u64()).unwrap_or(0) as u32;
            s.step.insert(get("stage"), (get("step"), pct));
        }
        "done" => {
            let sec = v.get("sec").and_then(|x| x.as_f64()).unwrap_or(0.0);
            s.done.insert(get("stage"), sec);
        }
        "error" => {
            if s.error.is_none() {
                s.error = Some(v.clone());
            }
        }
        "finished" => s.finished = Some(v.clone()),
        "area" => s.area = Some(v.clone()),
        "pak" => s.pak = Some(v.clone()),
        "reuse" => s.reused.extend(v.get("items").and_then(|x| x.as_array()).into_iter().flatten().filter_map(|x| x.as_str().map(String::from))),
        _ => {}
    }
}

fn kill_tree(pid: u32) {
    let mut c = Command::new("taskkill");
    c.args(["/PID", &pid.to_string(), "/T", "/F"]).stdout(Stdio::null()).stderr(Stdio::null());
    no_window(&mut c);
    let _ = c.status();
}

/// Opens the map in the local client: a running game gets `-hijack +map`, otherwise Steam starts it.
fn launch_game(gmod: &std::path::Path, map: &str) -> Result<String, String> {
    let exe = gmod.join("bin/win64/gmod.exe");
    // the checks stop here: what would start, nothing started
    if std::env::var_os("WF_LAUNCH_DRY").is_some() {
        return Ok(format!("не запускалось (проверка): {} +map {map}", exe.display()));
    }
    let running = Command::new("tasklist")
        .args(["/FI", "IMAGENAME eq gmod.exe", "/NH"])
        .stdin(Stdio::null())
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_ascii_lowercase().contains("gmod.exe"))
        .unwrap_or(false);
    if running && exe.exists() {
        Command::new(&exe).args(["-hijack", "+map", map]).spawn().map_err(|e| e.to_string())?;
        Ok(format!("карта {map} открывается в запущенной игре"))
    } else {
        Command::new("cmd").args(["/C", "start", "", &format!("steam://run/4000//+map {map}/")]).spawn().map_err(|e| e.to_string())?;
        Ok("Steam запускает игру с этой картой".to_string())
    }
}

// ---------------------------------------------------------------- start

fn area_box(world: &mut World, req: &CompileReq) -> Result<([f32; 6], [f32; 3]), String> {
    let cam = crate::actions::main_cam_pub(world).map(|(_, t)| crate::scene::to_source(t.translation));
    if let Some(b) = req.area {
        let parts = req.areas.clone().filter(|p| !p.is_empty()).unwrap_or_else(|| vec![b]);
        let inside = |p: &[f32; 3]| parts.iter().any(|b| (0..3).all(|k| p[k] > b[k] + 16.0 && p[k] < b[k + 3] - 16.0));
        // a spawn outside the boxes would stand in the void past their sky walls
        let spawn = match req.spawn.or(cam).filter(inside) {
            Some(s) => s,
            None => {
                let f = parts[0];
                spawn_on_ground(world, [(f[0] + f[3]) / 2.0, (f[1] + f[4]) / 2.0, f[5] - 32.0], &f)
            }
        };
        return Ok((b, spawn));
    }
    let r = req.radius.unwrap_or(1536.0).clamp(256.0, 8192.0);
    if req.around.as_deref() == Some("selection") {
        let mut lo = [f32::MAX; 3];
        let mut hi = [f32::MIN; 3];
        let ed = world.resource::<Editor>();
        for id in &world.resource::<Selection>().ids {
            if let Some(o) = ed.doc.get(*id).and_then(|e| e.vec3("origin")) {
                for k in 0..3 {
                    lo[k] = lo[k].min(o[k]);
                    hi[k] = hi[k].max(o[k]);
                }
            }
        }
        if let Some(bs) = world.get_resource::<crate::brushes::BrushSel>() {
            for id in &bs.ids {
                if let Some(t) = ed.doc.solid(*id) {
                    let (_, _, c) = crate::limits::solid_stats(t);
                    for k in 0..3 {
                        lo[k] = lo[k].min(c[k] as f32);
                        hi[k] = hi[k].max(c[k] as f32);
                    }
                }
            }
        }
        if lo[0] > hi[0] {
            return Err("ничего не выбрано — область строится вокруг выбранного".into());
        }
        let pad = 512.0;
        let mut b = [lo[0] - pad, lo[1] - pad, lo[2] - pad, hi[0] + pad, hi[1] + pad, hi[2] + pad * 2.0];
        let spawn = match req.spawn {
            Some(s) => s,
            None => {
                let s = spawn_on_ground(world, cam.unwrap_or([(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, hi[2] + 64.0]), &b);
                b[2] = b[2].min(s[2] - 256.0);
                s
            }
        };
        return Ok((b, spawn));
    }
    let c = cam.ok_or("нет камеры")?;
    let mut b = [c[0] - r, c[1] - r, c[2] - r * 0.6, c[0] + r, c[1] + r, c[2] + r * 0.6];
    let spawn = match req.spawn {
        Some(s) => s,
        None => {
            let s = spawn_on_ground(world, c, &b);
            // a camera high over the ground: the box reaches down to the floor the player stands on
            b[2] = b[2].min(s[2] - 256.0);
            s
        }
    };
    Ok((b, spawn))
}

/// Above this, the spawn's feet are on the surface; Hammer's own info_player_start sits the same way.
const SPAWN_LIFT: f32 = 8.0;

/// The surface straight under `p` (Source units), else under the middle of the box from its top; `p` when the
/// box has nothing to stand on.
fn spawn_on_ground(world: &World, p: [f32; 3], b: &[f32; 6]) -> [f32; 3] {
    let skip = std::collections::HashSet::new();
    let inside = p[0] > b[0] && p[0] < b[3] && p[1] > b[1] && p[1] < b[4] && p[2] < b[5];
    let from = if inside { p } else { [(b[0] + b[3]) / 2.0, (b[1] + b[4]) / 2.0, b[5]] };
    let o = crate::scene::to_bevy32(from);
    match crate::ground::surface_at(world, o[0], o[2], o[1], 64.0, &skip) {
        Some(g) => [from[0], from[1], g.y + SPAWN_LIFT],
        None => p,
    }
}

fn start(world: &mut World, mut req: CompileReq) -> Result<Value, String> {
    if world.resource::<BuildUi>().job.as_ref().is_some_and(|j| j.running()) {
        return Err("a build is already running".into());
    }
    if world.resource::<Actions>().build.as_ref().is_some_and(|b| !b.proc.done()) {
        return Err("a build is already running".into());
    }
    if let Some(why) = crate::buildnav::busy(world) {
        return Err(why.into());
    }
    let mut mode = req.mode.clone().unwrap_or_else(|| "draft".into());
    if !MODES.iter().any(|m| m.0 == mode) {
        return Err(format!("mode: draft, area, full (not {mode})"));
    }
    // build areas switched on: only what is inside them is built, sealed with sky as Hammer seals cordons
    let parts = world.get_resource::<crate::cordon::CordonUi>().map(|u| u.c.build_boxes()).unwrap_or_default();
    if !parts.is_empty() && req.area.is_none() && req.areas.is_none() {
        req.areas = Some(parts);
        req.area_names = world.get_resource::<crate::cordon::CordonUi>().map(|u| u.c.build_names());
        mode = "area".into();
    }
    if let Some(p) = req.areas.as_ref().filter(|p| p.len() > crate::plainbuild::MAX_PARTS) {
        return Err(format!("Включено {} коробок областей сборки, а сборка берёт не больше {}. Выключите или уберите лишние области в списке.", p.len(), crate::plainbuild::MAX_PARTS));
    }
    // an area from a file or from the port may reach past the engine's edge or be paper thin
    if let Some(p) = req.areas.as_mut() {
        for b in p.iter_mut() {
            *b = crate::plainbuild::fit_part(b.map(|v| v as f64)).0.map(|v| v as f32);
        }
    }
    if let Some(p) = req.areas.as_ref().filter(|p| !p.is_empty()) {
        mode = "area".into();
        let b = p.iter().skip(1).fold(p[0], |a, x| [a[0].min(x[0]), a[1].min(x[1]), a[2].min(x[2]), a[3].max(x[3]), a[4].max(x[4]), a[5].max(x[5])]);
        req.area = Some(b);
    }
    // ensure files referenced by the map's ground blends (flat normal, companions) exist before packing
    crate::paint::ensure_map_blend_files(world);
    if crate::app::is_plain(world) {
        let area = if mode == "area" { Some(area_box(world, &req)?) } else { None };
        let parts = req.areas.clone().filter(|p| !p.is_empty());
        return crate::plainbuild::start(world, &req, area.map(|(b, s)| (parts.unwrap_or_else(|| vec![b]), s)));
    }
    let paths = &world.resource::<crate::AppPaths>().0;
    let edit_vmf = paths.edit_vmf();
    let (python, script) = (paths.python.clone(), paths.edits_py.clone());
    let backups = paths.edit_dir.join("backups");
    let out = crate::limits::out_dir(paths);
    if world.get_resource::<Editor>().is_none() {
        return Err("the map is not loaded".into());
    }
    let area = if mode == "area" { Some(area_box(world, &req)?) } else { None };
    {
        let ed = world.resource::<Editor>();
        if ed.doc.path.canonicalize().ok() != edit_vmf.canonicalize().ok() {
            return Err("only the working copy can be built".into());
        }
    }
    // edits.py records the edits itself before compiling, so the file only has to be current
    if world.resource::<Editor>().doc.is_dirty() {
        world.resource::<Editor>().doc.check_disk()?;
        let text = world.resource::<Editor>().doc.render();
        crate::doc::write_atomic(&edit_vmf, &text, Some(&backups))?;
        let mut ed = world.resource_mut::<Editor>();
        ed.doc.disk = crate::doc::stamp(&edit_vmf);
        ed.doc.rebase(text)?;
        ed.saved_revision = ed.revision;
    }
    if mode != "area" {
        crate::limits::write_snapshot(&out, &world.resource::<Editor>().doc);
    }
    // nothing goes into the game folder unless asked for
    let install = req.install.unwrap_or(false);
    let launch = req.launch.unwrap_or(false) && install;
    let gentle = req.gentle.unwrap_or(false);
    let mut args = vec!["build".to_string(), format!("--mode={mode}")];
    if install {
        args.push("--install".into());
    }
    if gentle {
        args.push("--gentle".into());
    }
    if let Some((b, s)) = area {
        args.push(format!("--box={},{},{},{},{},{}", b[0], b[1], b[2], b[3], b[4], b[5]));
        args.push(format!("--spawn={},{},{}", s[0], s[1], s[2]));
    }
    let own = crate::content::shared().root.clone().filter(|d| d.is_dir());
    let (pid, state) = spawn(&python, &script, &args, own.as_deref())?;
    // the generator's own build knows nothing of «Материалы модели»
    {
        let swapped = world.resource::<Editor>().doc.points().filter(|(_, e)| !crate::slots::keys_of(e).is_empty()).count();
        if swapped > 0 {
            let ru = format!("У {swapped} моделей заменены материалы, но эта карта собирается своей программой — в игре они будут со своими материалами.");
            let mut s = state.lock().unwrap();
            s.lines.push(format!("внимание: {ru}"));
            s.notes.push(ru);
        }
    }
    // ground or water dug under the map's floor is lost in the game; this flow cannot lower the floor
    {
        let (text, st) = (world.resource::<Editor>().doc.render(), state.clone());
        crate::bg::spawn(move || {
            if let Some(line) = crate::plainbuild::seal_under(&edit_vmf, text).ok().and_then(|(_, u)| u.say_generated()) {
                crate::wlog!("сборка: {line}");
                let mut s = st.lock().unwrap();
                s.lines.push(line.to_string());
                s.note = Some((line.to_string(), true));
            }
        });
    }
    let mut b = world.resource_mut::<BuildUi>();
    b.job = Some(Job { mode: mode.clone(), pid, started: Instant::now(), launch, launched: None, state, nav: crate::buildnav::Step::asked(req.nav.unwrap_or(false), &mode) });
    b.dialog = false;
    b.show_job = true;
    Ok(json!({"started": true, "mode": mode, "install": install, "launch": launch, "gentle": gentle, "box": area.map(|a| a.0), "spawn": area.map(|a| a.1)}))
}

fn plan(world: &mut World) -> Result<Value, String> {
    let plain = crate::app::is_plain(world);
    world.resource_mut::<BuildUi>().plain = plain;
    if plain {
        // the readiness list at the top of the dialog, without the hole test: the build itself finds holes
        crate::ready::scan(world);
        let v = crate::plainbuild::plan(world);
        let mut b = world.resource_mut::<BuildUi>();
        // a map of its own goes into the game only when ticked for this build
        b.install = false;
        b.launch = false;
        b.plan = Some(Arc::new(Mutex::new(PlanState { result: Some(Ok(v.clone())) })));
        return Ok(v);
    }
    let paths = &world.resource::<crate::AppPaths>().0;
    let (python, script) = (paths.python.clone(), paths.edits_py.clone());
    let out = crate::limits::out_dir(paths);
    let Some(ed) = world.get_resource::<Editor>() else { return Err("the map is not loaded".into()) };
    // the document as it is now, saved or not
    let tmp = out.join(".plan.vmf");
    let _ = std::fs::create_dir_all(&out);
    std::fs::write(&tmp, ed.doc.render()).map_err(|e| format!("{}: {e}", tmp.display()))?;
    let own = crate::content::shared().root.clone().filter(|d| d.is_dir());
    let slot = Arc::new(Mutex::new(PlanState::default()));
    let s2 = slot.clone();
    crate::bg::spawn(move || {
        let env: Vec<(&str, &std::path::Path)> = own.iter().map(|d| (OWN_CONTENT, d.as_path())).collect();
        let r = crate::owner::run_env(&python, &script, &["plan", &tmp.display().to_string()], &env).and_then(|(code, lines)| {
            let last = lines.iter().rev().find(|l| l.trim_start().starts_with('{')).cloned().unwrap_or_default();
            if code != 0 {
                return Err(lines.join(" | "));
            }
            serde_json::from_str::<Value>(&last).map_err(|e| format!("plan: {e}"))
        });
        s2.lock().unwrap().result = Some(r);
    });
    world.resource_mut::<BuildUi>().plan = Some(slot);
    Ok(json!({"planning": true}))
}

/// A stage's own time swings by a second or two between runs, so only a clear overrun counts.
fn stage_late(took: f64, estimate: f64) -> bool {
    took > estimate * 1.5 + 2.0
}

/// After the elapsed time in the header: the expected total, or «дольше обычного» once it is well past it.
fn header_tail(st: &JobState, el: f64, running: bool) -> String {
    let total_est: f64 = st.stages.iter().map(|s| st.done.get(s).copied().or_else(|| st.estimate.get(s).copied()).unwrap_or(0.0)).sum();
    // once a stage has run late the whole build has, even though the total then counts that stage's real time
    let late_stage = st.stages.iter().any(|s| {
        let took = st.done.get(s).copied().or_else(|| (st.current.as_deref() == Some(s.as_str())).then(|| st.stage_started.map_or(0.0, |t| t.elapsed().as_secs_f64())));
        matches!((took, st.estimate.get(s)), (Some(t), Some(e)) if stage_late(t, *e))
    });
    // a total is promised only when every stage still to come has a measured time; a stage that ran late is late
    // whatever the others have
    let known = st.stages.iter().all(|s| st.done.contains_key(s) || st.estimate.contains_key(s)) && total_est > 0.0;
    if !running {
        String::new()
    } else if late_stage || (known && el > total_est * 1.2 + 2.0) {
        " · дольше обычного".to_string()
    } else if known {
        format!(" из ≈ {}", secs(total_est.max(1.0)))
    } else {
        String::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_nav_line_says_an_old_one_stays_in_the_game() {
        let said = |v: Value| nav_words(Some(&v)).unwrap();
        assert!(!said(json!({"put": "x.nav"})).1);
        assert!(said(json!({"old": true, "stale": true})).0.contains("остаётся старая"));
        assert!(said(json!({"failed": "x.nav: занят", "stale": true})).0.contains("остаётся старая"));
        assert!(!said(json!({"failed": "x.nav: занят", "stale": false})).0.contains("остаётся старая"));
        assert!(nav_words(Some(&Value::Null)).is_none());
    }

    #[test]
    fn a_late_stage_shows_even_when_a_later_stage_has_no_time() {
        let mut st = JobState { stages: ["vbsp", "vvis", "vrad", "install"].map(String::from).to_vec(), ..Default::default() };
        st.estimate = [("vbsp", 1.0), ("vvis", 1.0), ("vrad", 2.0)].map(|(k, v)| (k.to_string(), v)).into();
        st.done.insert("vbsp".into(), 9.0);
        st.current = Some("vvis".into());
        st.stage_started = Some(Instant::now());
        assert_eq!(header_tail(&st, 9.5, true), " · дольше обычного");
        st.done.insert("vbsp".into(), 1.0);
        assert_eq!(header_tail(&st, 1.5, true), "");
        st.estimate.insert("install".into(), 0.0);
        assert!(header_tail(&st, 1.5, true).starts_with(" из ≈"));
    }
}

/// The running stage's line in plain words, and the compiler's own step name for the hover.
fn running_words(st: &JobState, s: &str) -> (String, Option<String>) {
    let since = st.stage_started.map(|t| t.elapsed().as_secs_f64()).unwrap_or(0.0);
    let slow = st.estimate.get(s).is_some_and(|e| stage_late(since, *e));
    let time = if slow { "дольше обычного".to_string() } else { secs(since) };
    match st.step.get(s) {
        Some((step, pct)) => (format!("считаю… {pct} % · {time}"), Some(step.clone())),
        None => (format!("идёт · {time}"), None),
    }
}

fn status_json(b: &BuildUi) -> Value {
    let plan = b.plan.as_ref().and_then(|p| p.lock().unwrap().result.clone()).map(|r| match r {
        Ok(v) => v,
        Err(e) => json!({"error": e}),
    });
    let job = b.job.as_ref().map(|j| {
        let s = j.state.lock().unwrap();
        json!({
            "mode": j.mode, "running": s.exit.is_none(), "exit": s.exit, "cancelled": s.cancelled,
            "elapsed_s": (j.started.elapsed().as_secs_f32() * 10.0).round() / 10.0,
            "why": s.why, "stages": s.stages, "current": s.current, "done": s.done,
            "step": s.step.iter().map(|(k, (st, p))| (k.clone(), json!({"step": st, "pct": p}))).collect::<serde_json::Map<_, _>>(),
            "estimate": s.estimate, "error": s.error, "finished": s.finished, "area": s.area, "pak": s.pak, "notes": s.notes, "lost": s.lost, "reused": s.reused,
            "launched": j.launched, "nav": crate::buildnav::json(&j.nav), "last_lines": s.lines.iter().rev().take(8).rev().collect::<Vec<_>>(),
            "shown": {
                "header_tail": header_tail(&s, j.started.elapsed().as_secs_f64(), s.exit.is_none()),
                "running": s.current.as_ref().filter(|_| s.exit.is_none()).map(|c| running_words(&s, c).0),
                "area": s.area.as_ref().map(area_words),
                "note": s.note.as_ref().map(|n| &n.0),
                "game_name": s.game_name.as_deref().map(game_name_words),
            },
            "game_name": s.game_name,
        })
    });
    json!({"dialog": b.dialog, "job_window": b.show_job, "mode": b.mode, "install": b.install, "launch": b.launch, "gentle": b.gentle, "nav": b.nav, "nav_off": b.nav_off, "plan": plan, "job": job, "opened_log": b.opened_log})
}

/// `{"cmd":"compile","op":…}`: plan (estimates per mode), start (mode, box/around/radius, spawn, install, launch),
/// status, cancel, dialog (open the window).
pub fn action(world: &mut World, req: CompileReq) -> Result<Value, String> {
    if !world.contains_resource::<BuildUi>() {
        world.init_resource::<BuildUi>();
    }
    match req.op.as_str() {
        "plan" => plan(world),
        "start" | "" => {
            let r = start(world, req);
            // a refusal while the dialog is open is said in the dialog, beside «Собрать»
            let mut b = world.resource_mut::<BuildUi>();
            b.refused = match (&r, b.dialog) {
                (Err(e), true) => Some(crate::log::ru_ui(e)),
                _ => None,
            };
            r
        }
        "status" => Ok(status_json(world.resource::<BuildUi>())),
        "cancel" => {
            let mut b = world.resource_mut::<BuildUi>();
            let Some(j) = b.job.as_mut() else { return Err("no build".into()) };
            if !j.running() {
                return Err("the build is not running".into());
            }
            j.state.lock().unwrap().cancelled = true;
            if j.pid == 0 {
                crate::plainbuild::cancel();
            } else {
                kill_tree(j.pid);
            }
            Ok(json!({"cancelled": true}))
        }
        "dialog" => {
            open_dialog();
            Ok(json!({"dialog": true}))
        }
        "open_log" => open_log_file(world, req.path.as_deref().ok_or("open_log: path")?),
        o => Err(format!("{o}: ops are plan, start, status, cancel, dialog, open_log")),
    }
}

// ---------------------------------------------------------------- windows

fn push(actions: &mut Actions, v: Value) {
    if let Ok(a) = serde_json::from_value::<Action>(v) {
        actions.push(a);
    }
}

fn secs(s: f64) -> String {
    if s >= 90.0 { format!("{:.0} мин {:02.0} с", (s / 60.0).floor(), s % 60.0) } else { format!("{s:.0} с") }
}

fn windows(mut contexts: EguiContexts, mut b: ResMut<BuildUi>, mut actions: ResMut<Actions>, ed: Option<Res<Editor>>, sel: Res<Selection>, ui_state: Option<Res<crate::ui::UiState>>, blocks: Option<Res<crate::brushes::BrushSel>>) -> Result {
    if !b.dialog && b.refused.is_some() {
        b.refused = None;
    }
    if !b.dialog && !b.show_job {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?.clone();
    if b.dialog {
        // a piece is built around selected blocks as well as things (area_box)
        dialog(&ctx, &mut b, &mut actions, ed.as_deref(), sel.ids.len() + blocks.map_or(0, |s| s.ids.len()), ui_state.as_deref().map(|u| &u.icons));
    }
    if b.show_job {
        job_window(&ctx, &mut b, &mut actions, ed.as_deref());
    }
    Ok(())
}

/// Readiness rows shown at the top of the build dialog; the rest are in «Проверить карту».
const READY_ROWS: usize = 4;

fn dialog(ctx: &egui::Context, b: &mut BuildUi, actions: &mut Actions, ed: Option<&Editor>, selected: usize, icons: Option<&crate::icons::IconSet>) {
    let mut open = true;
    let plan = b.plan.as_ref().and_then(|p| p.lock().unwrap().result.clone());
    let mut go = false;
    let mut close_for_settings = false;
    let work = crate::ui::theme::work_rect();
    // the title bar and the «Собрать» row stay on screen; what is between them scrolls when it does not fit
    let body_max = (work.height() - if crate::content::workshop_report().things > 0 { 170.0 } else { 120.0 }).max(160.0);
    let mut missing: Vec<String> = Vec::new();
    let mut over: Vec<String> = Vec::new();
    egui::Window::new("Собрать карту").constrain_to(work).open(&mut open).collapsible(false).resizable(false).default_width(460.0).anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0)).show(ctx, |ui| {
        egui::ScrollArea::vertical().id_salt("build_dialog").max_height(body_max).auto_shrink([false, true]).show(ui, |ui| {
        if b.plain {
            let rows = crate::ready::rows();
            if !rows.is_empty() {
                form::boxed(ui, icons, Some(Icon::Problems), "Перед сборкой", "build:ready_box", |ui| {
                    for r in rows.iter().take(READY_ROWS) {
                        if crate::ui::ready::row(ui, r, &format!("build:ready:{}", r.key)) {
                            crate::ui::ready::run(actions, r);
                            close_for_settings = true;
                        }
                    }
                    let more = rows.len().saturating_sub(READY_ROWS);
                    let r = ui.button(if more > 0 { format!("Ещё {more} — «Проверить карту»") } else { "Проверить карту…".to_string() }).on_hover_text("Весь список, и проверка на дыры наружу");
                    theme::mark(ui.ctx(), "build:ready_open", r.rect);
                    if r.clicked() {
                        actions.push(Action::Ready(crate::ready::ReadyReq { op: Some("open".into()) }));
                        close_for_settings = true;
                    }
                });
            }
        }
        if let Some(c) = ed.and_then(|e| e.doc.cordons_text()).map(|t| crate::cordon::parse(&t)).filter(|c| !c.list.is_empty()) {
            let on: Vec<&str> = if c.active { c.list.iter().filter(|k| k.active).map(|k| k.name.as_str()).collect() } else { Vec::new() };
            if on.is_empty() {
                let r = ui.add(egui::Label::new(theme::faint("Области сборки выключены — соберётся вся карта.")).wrap());
                theme::mark(ui.ctx(), "build:cordon", r.rect);
            } else {
                let text = format!("{} Что вне их, в сборку не попадёт; каждая область закрыта небом.", crate::cordon::say_names("Соберутся только области сборки", &on));
                let r = ui.add(egui::Label::new(egui::RichText::new(text).size(13.0).color(theme::ACCENT)).wrap());
                theme::mark(ui.ctx(), "build:cordon", r.rect);
                // the generator of this map cuts one box: the one around all the areas
                if !b.plain && c.build_boxes().len() > 1 {
                    let r = ui.add(egui::Label::new(theme::faint("Для этой карты сборка возьмёт и место между областями.")).wrap());
                    theme::mark(ui.ctx(), "build:cordon:between", r.rect);
                }
                let tex = icons.and_then(|i| i.tex.get(crate::icons::Icon::OptAreaAll.id()));
                let all = match tex {
                    Some(t) => ui.add(egui::Button::image_and_text(egui::Image::new((t.id(), egui::vec2(16.0, 16.0))).tint(theme::TEXT), "Собирать всю карту")),
                    None => ui.button("Собирать всю карту"),
                }
                .on_hover_text("Области останутся на карте выключенными; включить снова — в «Оптимизации»");
                theme::mark(ui.ctx(), "build:cordon:all", all.rect);
                if all.clicked() {
                    actions.push(Action::Cordon(crate::cordon::CordonReq { op: "off".into(), ..Default::default() }));
                }
            }
            ui.add_space(4.0);
        }
        form::boxed(ui, icons, Some(Icon::Settings), "Как собрать", "build:modes", |ui| {
            let whys: Vec<String> = MODES
                .iter()
                .map(|(id, _, _)| {
                    let why = plan.as_ref().and_then(|p| p.as_ref().ok()).and_then(|p| p.get(*id)).and_then(|m| m.get("why")).and_then(|w| w.as_str()).unwrap_or("");
                    if why.is_empty() || *id == "area" || b.plain { String::new() } else { why.to_string() }
                })
                .collect();
            let list: Vec<form::Tile> = MODES
                .iter()
                .zip(&whys)
                .zip([Icon::BuildDraft, Icon::BuildArea, Icon::BuildFull])
                .map(|(((id, label, about), why), icon)| form::Tile {
                    icon: Some(icon),
                    title: *label,
                    right: match &plan {
                        // before the map's first build the time is only a guess by its size, and often far off
                        Some(Ok(p)) if p.get(*id).and_then(|m| m.get("measured")).and_then(|x| x.as_bool()) == Some(false) => "первая сборка, время уточнится".into(),
                        Some(Ok(p)) => p.get(*id).and_then(|m| m.get("total")).and_then(|t| t.as_f64()).map(|t| format!("≈ {}", secs(t))).unwrap_or_default(),
                        Some(Err(_)) => String::new(),
                        None => "считаю…".into(),
                    },
                    about,
                    faint: why.clone(),
                    mark: format!("build:mode:{id}"),
                })
                .collect();
            let chosen = MODES.iter().position(|m| m.0 == b.mode).unwrap_or(0);
            if let Some(i) = form::tiles(ui, icons, &list, chosen) {
                b.mode = MODES[i].0.to_string();
            }
            if b.mode == "area" {
                form::nested(ui, |ui| {
                    ui.horizontal(|ui| {
                        let r = ui.radio_value(&mut b.around_selection, false, egui::RichText::new("вокруг камеры").size(form::ITEM));
                        theme::mark(ui.ctx(), "build:around:camera", r.rect);
                        ui.add_enabled_ui(selected > 0, |ui| {
                            let r = ui.radio_value(&mut b.around_selection, true, egui::RichText::new(format!("вокруг выбранного ({selected})")).size(form::ITEM));
                            theme::mark(ui.ctx(), "build:around:selection", r.rect);
                        });
                    });
                    if selected == 0 {
                        b.around_selection = false;
                    }
                    if !b.around_selection {
                        ui.add(egui::Slider::new(&mut b.radius, 512.0..=6144.0).text("радиус, единиц").step_by(256.0));
                    }
                });
            }
            if let Some(Err(e)) = &plan {
                ui.colored_label(theme::WARN, format!("Время не посчитать: {}", crate::log::ru(e)));
            } else {
                crate::opt::cost::summary(ui, plan.as_ref().and_then(|p| p.as_ref().ok()), b.plain, actions);
            }
        });
        missing = match (&plan, b.plain) {
            (Some(Ok(p)), true) => p.get("missing").and_then(|m| m.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default(),
            _ => Vec::new(),
        };
        if b.plain && !missing.is_empty() {
            let (_, pressed) = form::warning(ui, icons, None, true, &missing.join("\n"), "Без этого карту не собрать.", "Настройки сборки…", "build:settings", false);
            if pressed {
                crate::ui::buildset::open();
                close_for_settings = true;
            }
        }
        over = crate::limits::over_now();
        if !over.is_empty() {
            let (_, pressed) = form::warning(ui, icons, Some(Icon::Limits), true, &format!("Уже переполнено: {}", over.join(", ")), "Сборка, скорее всего, не пройдёт.", "Открыть «Лимиты движка»", "build:over", false);
            if pressed {
                crate::limits::open_window();
            }
        }
        form::boxed(ui, icons, Some(Icon::BuildAfter), "После сборки", "build:after", |ui| {
            if b.plain {
                let (to, exists) = match &plan {
                    Some(Ok(p)) => (p.get("install_to").and_then(|x| x.as_str()).map(String::from), p.get("install_exists").and_then(|x| x.as_bool()).unwrap_or(false)),
                    _ => (None, false),
                };
                // the folder and the file; the whole path on hover
                let short = to.as_deref().map(std::path::Path::new).map(|p| format!("{}/{}", p.parent().and_then(|d| d.file_name()).map(|d| d.to_string_lossy()).unwrap_or_default(), p.file_name().map(|n| n.to_string_lossy()).unwrap_or_default()));
                ui.add_enabled_ui(to.is_some(), |ui| {
                    let about = short.map(|s| if exists { format!("заменит {s}") } else { format!("в {s}") }).unwrap_or_default();
                    let r = form::check(ui, &mut b.install, "Положить в игру", &about, "build:install");
                    if let Some(t) = &to {
                        r.on_hover_text(t.as_str());
                    }
                    form::nested(ui, |ui| {
                        ui.add_enabled_ui(b.install, |ui| {
                            form::check(ui, &mut b.launch, "Открыть в игре", "запустит Garry's Mod с этой картой", "build:launch").on_hover_text("Без галочек карта остаётся только в папке сборки.");
                        });
                    });
                });
                if !b.install {
                    b.launch = false;
                }
            } else {
                form::check(ui, &mut b.install, "Положить в игру как rp_wf_edit", "", "build:install");
                form::nested(ui, |ui| {
                    ui.add_enabled_ui(b.install, |ui| {
                        form::check(ui, &mut b.launch, "Открыть карту в Garry's Mod после сборки", "", "");
                    });
                });
            }
            form::check(ui, &mut b.gentle, "Щадящий режим", "", "build:gentle")
                .on_hover_text("Сборка идёт в фоне на половине ядер: компьютером можно пользоваться, но собирается в несколько раз дольше.");
            crate::buildnav::row(ui, b, icons);
            if let Some(l) = crate::content::pack_line() {
                let r = form::note(ui, l).on_hover_text("Модели, материалы и звуки из папки проекта, которые стоят на карте: они упакуются в файл карты");
                theme::mark(ui.ctx(), "build:own", r.rect);
            }
        });
        if ed.is_some_and(|e| e.doc.is_dirty()) {
            form::note(ui, "Несохранённые правки сначала запишутся в рабочую копию.");
        }
        });
        // outside the scrolled part: the choice it offers is made right before «Собрать»
        ui.add_space(4.0);
        crate::ui::resources::workshop_block(ui, actions, "build");
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            let label = if over.is_empty() { "Собрать" } else { "Всё равно собрать" };
            if form::primary(ui, icons, Some(Icon::Build), label, missing.is_empty(), "build:go").clicked() {
                go = true;
            }
            form::note(ui, "Игровой сервер не трогается.");
        });
        if let Some(why) = &b.refused {
            let r = ui.add(egui::Label::new(egui::RichText::new(format!("Сборка не началась: {why}")).size(13.5).color(theme::ERROR)).wrap());
            theme::mark(ui.ctx(), "build:refused", r.rect);
            if b.plain {
                let r = ui.button("Настройки сборки…");
                theme::mark(ui.ctx(), "build:settings", r.rect);
                if r.clicked() {
                    crate::ui::buildset::open();
                    close_for_settings = true;
                }
            }
        }
    });
    if go {
        let mut v = json!({"cmd": "compile", "op": "start", "mode": b.mode, "install": b.install, "launch": b.launch && b.install, "gentle": b.gentle, "nav": b.nav && b.nav_off.is_none()});
        if b.mode == "area" {
            v["around"] = json!(if b.around_selection { "selection" } else { "camera" });
            v["radius"] = json!(b.radius);
        }
        // a refusal is said in the dialog itself, not again in the status line
        if let Ok(a) = serde_json::from_value::<Action>(v) {
            actions.push_quiet(a);
        }
    }
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) && !ctx.egui_wants_keyboard_input() {
        open = false;
    }
    if !open || close_for_settings {
        b.dialog = false;
    }
}

/// The models a build could not load, as the build window says it.
fn lost_words(lost: &[String]) -> String {
    let names: Vec<&str> = lost.iter().take(3).map(|m| m.rsplit('/').next().unwrap_or(m).trim_end_matches(".mdl")).collect();
    let more = if lost.len() > 3 { format!(" и ещё {}", lost.len() - 3) } else { String::new() };
    format!(
        "Программа сборки не нашла {} ({}{more}) — в игре {} на карте не будет. Обычно это модель, файлов которой нет ни в игре, ни в «Ресурсах».",
        crate::names::count(lost.len(), "модель", "модели", "моделей"),
        names.join(", "),
        if lost.len() == 1 { "её" } else { "их" }
    )
}

/// What the build put into the map from addons, mounted folders and other games, with the files by addon on
/// demand; what stayed out, and what a friend sees in its place.
fn addons_said(ui: &mut egui::Ui, a: &Value) {
    let count = |x: Option<&Value>| x.and_then(|x| x.as_u64()).unwrap_or(0);
    let n = count(a.get("files")) as usize;
    let from: Vec<&Value> = a.get("from").and_then(|x| x.as_array()).map(|v| v.iter().collect()).unwrap_or_default();
    let left: Vec<&Value> = a.get("left").and_then(|x| x.as_array()).map(|v| v.iter().collect()).unwrap_or_default();
    let s = |v: &Value, k: &str| v.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
    if n > 0 {
        let text = format!(
            "В карту положено {} из {}, {} — друзьям эти дополнения не нужны.",
            crate::names::count(n, "файл", "файла", "файлов"),
            crate::names::count(from.len(), "дополнения", "дополнений", "дополнений"),
            crate::content::mb(count(a.get("bytes")))
        );
        let r = ui.add(egui::Label::new(theme::dim(text)).wrap());
        theme::mark(ui.ctx(), "job:addons", r.rect);
        let h = egui::CollapsingHeader::new(theme::dim("Какие файлы")).id_salt("job_addons_list").show(ui, |ui| {
            egui::ScrollArea::vertical().id_salt("job_addons_scroll").max_height(160.0).show(ui, |ui| {
                const SHOWN: usize = 20;
                for f in &from {
                    let files: Vec<&str> = f.get("files").and_then(|x| x.as_array()).map(|v| v.iter().filter_map(|x| x.as_str()).collect()).unwrap_or_default();
                    ui.label(egui::RichText::new(format!("«{}» — {}, {}", s(f, "title"), crate::names::count(files.len(), "файл", "файла", "файлов"), crate::content::mb(count(f.get("bytes"))))).size(12.5).color(theme::TEXT));
                    for file in files.iter().take(SHOWN) {
                        ui.label(theme::faint(*file));
                    }
                    if files.len() > SHOWN {
                        ui.label(theme::faint(format!("и ещё {}", files.len() - SHOWN)));
                    }
                }
            });
        });
        theme::mark(ui.ctx(), "job:addons:list", h.header_response.rect);
    }
    if !left.is_empty() {
        let mut text = format!("Не положено в карту: {}.", crate::names::count(left.len(), "файл", "файла", "файлов"));
        for l in left.iter().take(3) {
            text += &format!("\n{} — {}. У друга будет {}.", s(l, "rel"), s(l, "why"), s(l, "see"));
        }
        if left.len() > 3 {
            text += &format!("\nИ ещё {} — в «Подробностях».", left.len() - 3);
        }
        let r = ui.add(egui::Label::new(egui::RichText::new(text).color(theme::WARN).size(12.5)).wrap());
        theme::mark(ui.ctx(), "job:addons:left", r.rect);
    }
}

/// What happened to the map's .nav when the map was put into the game; true when it asks for a step.
fn nav_words(nav: Option<&Value>) -> Option<(String, bool)> {
    let nav = nav.filter(|v| v.is_object())?;
    const AGAIN: &str = "Соберите её заново: «Оптимизация» → «Собрать навигацию» — она сама ляжет в игру рядом с картой.";
    let stale = nav.get("stale").and_then(|x| x.as_bool()).unwrap_or(false);
    if nav.get("put").is_some() {
        return Some(("Навигация для ботов положена в игру вместе с картой.".into(), false));
    }
    let mut s = if nav.get("old").is_some() {
        format!("Навигация в игру не положена: она собрана по прошлой сборке карты. {AGAIN}")
    } else if let Some(e) = nav.get("failed").and_then(|x| x.as_str()) {
        format!("Навигация в игру не записалась: {e}.")
    } else {
        format!("В игре лежит навигация от прошлой сборки этой карты — боты будут ходить по ней. {AGAIN}")
    };
    if stale && (nav.get("old").is_some() || nav.get("failed").is_some()) {
        s += " Пока в игре остаётся старая — боты ходят по ней.";
    }
    Some((s, true))
}

fn job_window(ctx: &egui::Context, b: &mut BuildUi, actions: &mut Actions, ed: Option<&Editor>) {
    let copy_now = std::mem::take(&mut b.copy_asked);
    let Some(job) = b.job.as_ref() else {
        b.show_job = false;
        return;
    };
    let st = job.state.lock().unwrap();
    let running = st.exit.is_none();
    let ok = st.exit == Some(0) && st.error.is_none();
    let title = if running {
        format!("Сборка: {}", mode_label(&job.mode))
    } else if st.cancelled {
        "Сборка отменена".into()
    } else if ok {
        "Сборка готова".into()
    } else {
        "Сборка не удалась".into()
    };
    let mut open = true;
    let mut cancel = false;
    let mut close = false;
    let mut jumps: Vec<Value> = Vec::new();
    let mut copy = None;
    let mut copy_error: Option<String> = None;
    let mut open_log: Option<String> = None;
    let mut launch_now = false;
    let mut aside = false;
    // «Что тяжёлое» opens at the left of the 3D view; this window keeps clear of it at the view's bottom right
    // the anchor counts from the work area the window is kept in
    let right = crate::ui::theme::view_rect().right() - crate::ui::theme::work_rect().right() - 16.0;
    let (corner, off) = if crate::opt::shown() { (egui::Align2::RIGHT_BOTTOM, egui::vec2(if right.is_finite() { right.min(-16.0) } else { -16.0 }, -48.0)) } else { (egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -48.0)) };
    let win = crate::ui::theme::fit_window(ctx, egui::Window::new(title).constrain_to(crate::ui::theme::work_rect()).id(egui::Id::new("wf_build_job")).open(&mut open).collapsible(true).resizable(false).default_width(440.0).anchor(corner, off), egui::Id::new("wf_build_job")).show(ctx, |ui| {
        ui.set_width(440.0);
        let el = job.started.elapsed().as_secs_f64();
        // a finished build keeps only what the user acts on: where the files went and the steps are a hover away
        let brief = !running && ok;
        ui.horizontal(|ui| {
            if running {
                ui.spinner();
            }
            let tail = header_tail(&st, el, running);
            let r = ui.label(format!("{} · {}{tail}", mode_label(&job.mode), secs(if running { el } else { st.done.values().sum::<f64>().max(0.0).max(if st.finished.is_some() { 0.0 } else { el }) })));
            if brief && !st.why.is_empty() {
                r.on_hover_text(&st.why);
            }
        });
        if !brief && !st.why.is_empty() {
            ui.add(egui::Label::new(theme::faint(&st.why)).wrap());
        }
        if let Some(n) = st.game_name.as_ref().filter(|_| !brief) {
            let r = ui.add(egui::Label::new(theme::dim(format!("Имя карты в игре: {n}"))).wrap()).on_hover_text(game_name_words(n));
            theme::mark(ui.ctx(), "job:game_name", r.rect);
        }
        for r in &st.reused {
            ui.label(theme::faint(format!("· {r}")));
        }
        if let Some(a) = &st.area {
            let r = ui.label(theme::faint(area_words(a)));
            theme::mark(ui.ctx(), "job:area", r.rect);
        }
        if let Some((n, warn)) = st.note.as_ref().filter(|(_, warn)| *warn || !brief) {
            let r = ui.label(if *warn { egui::RichText::new(n).size(12.5).color(theme::WARN) } else { theme::dim(n) });
            theme::mark(ui.ctx(), "job:note", r.rect);
        }
        for s in st.stages.iter().filter(|_| !brief) {
            // after a failure the steps that never began say nothing: the error and its lines get the room
            if !running && st.error.is_some() && !st.done.contains_key(s) && st.current.as_deref() != Some(s.as_str()) {
                continue;
            }
            // the compiler's own step name («ComputeLeafAmbientGPU») only on hover, the line says it plainly
            let mut raw_step = None;
            ui.horizontal(|ui| {
                let (txt, col) = if let Some(d) = st.done.get(s) {
                    (format!("готово, {}", secs(*d)), theme::AXIS[1])
                } else if st.current.as_deref() == Some(s.as_str()) && running {
                    let (words, raw) = running_words(&st, s);
                    raw_step = raw;
                    (words, theme::ACCENT)
                } else if st.current.as_deref() == Some(s.as_str()) {
                    ("остановлено".to_string(), theme::ERROR)
                } else {
                    (st.estimate.get(s).map(|e| format!("ждёт, ≈ {}", secs(*e))).unwrap_or_else(|| "ждёт".into()), theme::TEXT_FAINT)
                };
                ui.label(egui::RichText::new(stage_label(s)).size(13.0));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let r = ui.label(egui::RichText::new(txt).size(12.5).color(col));
                    if let Some(step) = &raw_step {
                        r.on_hover_text(format!("Шаг программы {s}: {step}"));
                    }
                });
            });
            if st.current.as_deref() == Some(s.as_str()) && running {
                // stages without their own percentage (pack) move by the expected time, never reaching the end
                let frac = match (st.step.get(s), st.estimate.get(s)) {
                    (Some((_, pct)), _) => *pct as f32 / 100.0,
                    (None, Some(e)) if *e > 0.0 => (st.stage_started.map(|t| t.elapsed().as_secs_f64()).unwrap_or(0.0) / e).min(0.95) as f32,
                    _ => 0.0,
                };
                ui.add(egui::ProgressBar::new(frac).desired_height(6.0).fill(theme::ACCENT));
            }
        }
        crate::buildnav::step(ui, &job.nav, actions);
        if let Some(e) = &st.error {
            theme::rule(ui);
            let ru = e.get("ru").and_then(|x| x.as_str()).unwrap_or("Ошибка");
            let r = ui.colored_label(theme::ERROR, egui::RichText::new(ru).size(13.5));
            theme::mark(ui.ctx(), "job:error", r.rect);
            let tail: Vec<&str> = e.get("tail").and_then(|x| x.as_array()).map(|a| a.iter().filter_map(|x| x.as_str()).collect()).unwrap_or_default();
            let log = e.get("log").and_then(|x| x.as_str()).filter(|l| !l.is_empty());
            if tail.is_empty() {
                if let Some(line) = e.get("line").and_then(|x| x.as_str()).filter(|l| !l.is_empty()) {
                    ui.label(theme::faint(format!("из журнала: {line}")));
                }
            } else {
                ui.label(theme::dim("Последние строки журнала сборки:"));
                let joined = tail.join("\n");
                // a &str buffer: selectable and copyable, not editable
                let mut text: &str = &joined;
                let r = egui::ScrollArea::vertical()
                    .id_salt("job_error_tail")
                    .max_height(112.0)
                    .stick_to_bottom(true)
                    .show(ui, |ui| ui.add(egui::TextEdit::multiline(&mut text).font(egui::FontId::monospace(11.5)).desired_width(f32::INFINITY).desired_rows(2)))
                    .inner;
                theme::mark(ui.ctx(), "job:tail", r.rect);
            }
            ui.horizontal_wrapped(|ui| {
                if let Some(l) = log {
                    let r = ui.button("Открыть журнал").on_hover_text(l);
                    theme::mark(ui.ctx(), "job:open_log", r.rect);
                    if r.clicked() {
                        open_log = Some(l.to_string());
                    }
                }
                let r = ui.button("Скопировать ошибку").on_hover_text("Текст ошибки и последние строки журнала — в буфер обмена, чтобы вставить в сообщение.");
                theme::mark(ui.ctx(), "job:copy_error", r.rect);
                if r.clicked() || copy_now {
                    let mut t = ru.to_string();
                    if !tail.is_empty() {
                        t += &format!("\n\nПоследние строки журнала ({}):\n{}", e.get("stage").and_then(|x| x.as_str()).unwrap_or(""), tail.join("\n"));
                    }
                    if let Some(l) = log {
                        t += &format!("\n\nЖурнал: {l}");
                    }
                    copy_error = Some(t);
                }
                if b.copied.is_some_and(|t| t.elapsed().as_secs_f32() < 2.5) {
                    ui.label(theme::dim("скопировано"));
                }
            });
            ui.horizontal_wrapped(|ui| {
                if let Some(at) = e.get("at").and_then(|x| x.as_array()) {
                    let p: Vec<f64> = at.iter().filter_map(|x| x.as_f64()).collect();
                    if p.len() == 3 {
                        let r = ui.button("Показать место");
                        theme::mark(ui.ctx(), "job:at", r.rect);
                        if r.clicked() {
                            jumps.push(json!({"cmd": "camera", "pos": [p[0], p[1], p[2] + 64.0]}));
                        }
                    }
                }
                if e.get("trail").is_some() && crate::leak::get().is_some() {
                    let r = ui.button("Показать, где").on_hover_text("Яркая линия в виде пройдёт от вещи до дыры, вид встанет у дыры. Линия останется до следующей сборки или «Скрыть».");
                    theme::mark(ui.ctx(), "job:leak_show", r.rect);
                    if r.clicked() {
                        jumps.push(json!({"cmd": "leak", "op": "show"}));
                        // the window would hide the hole; the card over the view carries on
                        aside = true;
                    }
                    if crate::leak::shown() {
                        let r = ui.button("Скрыть линию");
                        theme::mark(ui.ctx(), "job:leak_hide", r.rect);
                        if r.clicked() {
                            jumps.push(json!({"cmd": "leak", "op": "hide"}));
                        }
                    }
                } else if let Some(p) = e.get("hole").and_then(|x| x.as_array()) {
                    let p: Vec<f64> = p.iter().filter_map(|x| x.as_f64()).collect();
                    if p.len() == 3 && ui.button("К дыре").clicked() {
                        jumps.push(json!({"cmd": "camera", "pos": [p[0], p[1], p[2] + 64.0]}));
                    }
                }
                // the compilers' copy has blocks of the build's own (the sky shell): only the map's are offered
                if let Some(id) = e.get("brush").and_then(|x| x.as_u64()).filter(|id| ed.is_none_or(|e| e.doc.solid(*id).is_some())) {
                    let r = ui.button(format!("Выбрать блок {id}"));
                    theme::mark(ui.ctx(), "job:brush", r.rect);
                    if r.clicked() {
                        jumps.push(json!({"cmd": "brush", "op": "select", "ids": [id]}));
                        if let Some(c) = ed.and_then(|e| e.doc.solid(id)).map(crate::limits::solid_stats).map(|s| s.2) {
                            jumps.push(json!({"cmd": "camera", "pos": [c[0], c[1] - 256.0, c[2] + 160.0]}));
                        }
                    }
                }
                if let Some(id) = e.get("entity").and_then(|x| x.as_u64()) {
                    if ui.button(format!("Выбрать вещь {id}")).clicked() {
                        jumps.push(json!({"cmd": "select", "ids": [id], "exact": true}));
                        jumps.push(json!({"cmd": "focus", "ids": [id]}));
                    }
                }
                let mut models: Vec<String> = e.get("model").and_then(|x| x.as_str()).map(|m| vec![m.to_string()]).unwrap_or_default();
                models.extend(e.get("models").and_then(|x| x.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect::<Vec<_>>()).unwrap_or_default());
                if !models.is_empty() && ui.button("Выбрать вещи с этой моделью").clicked() {
                    if let Some(ed) = ed {
                        let want: Vec<String> = models.iter().map(|m| m.to_ascii_lowercase().replace('\\', "/")).collect();
                        let ids: Vec<u64> = ed.doc.points().filter(|(_, e)| e.get("model").is_some_and(|m| want.contains(&m.to_ascii_lowercase().replace('\\', "/")))).map(|(id, _)| id).collect();
                        jumps.push(json!({"cmd": "select", "ids": ids, "exact": true}));
                        jumps.push(json!({"cmd": "focus", "ids": ids}));
                    }
                }
                if e.get("limits").and_then(|x| x.as_bool()).unwrap_or(false) && ui.button("Лимиты движка").clicked() {
                    crate::limits::open_window();
                }
            });
        }
        if let Some(f) = &st.finished {
            theme::rule(ui);
            let map = f.get("map").and_then(|x| x.as_str()).unwrap_or(crate::limits::TEST_NAME);
            let mb = f.get("mb").and_then(|x| x.as_f64()).map(|m| format!(", {m:.0} МБ")).unwrap_or_default();
            ui.label(egui::RichText::new(format!("Карта собрана{mb}.")).color(theme::AXIS[1]));
            if let Some(n) = st.pak.as_ref().and_then(|p| p.get("own_files")).and_then(|n| n.as_u64()) {
                let bytes = st.pak.as_ref().and_then(|p| p.get("own_bytes")).and_then(|n| n.as_u64()).unwrap_or(0);
                let r = ui.label(theme::dim(format!("Свои ресурсы в карте: {}, {}", crate::names::count(n as usize, "файл", "файла", "файлов"), crate::content::mb(bytes))));
                theme::mark(ui.ctx(), "job:own", r.rect);
            }
            if let Some(a) = st.pak.as_ref().and_then(|p| p.get("addons")) {
                addons_said(ui, a);
            }
            if matches!(job.mode.as_str(), "draft" | "area") {
                let r = ui.add(egui::Label::new(egui::RichText::new("Это черновик: свет упрощён и без HDR. Чтобы играть и отдать карту друзьям, соберите «Полную».").color(theme::WARN).size(12.5)).wrap());
                theme::mark(ui.ctx(), "job:draft", r.rect);
            }
            for (k, n) in st.notes.iter().enumerate() {
                let r = ui.add(egui::Label::new(egui::RichText::new(n).color(theme::WARN).size(12.5)).wrap());
                theme::mark(ui.ctx(), format!("job:note:{k}"), r.rect);
            }
            if !st.lost.is_empty() {
                let r = ui.add(egui::Label::new(egui::RichText::new(lost_words(&st.lost)).color(theme::WARN).size(12.5)).wrap());
                theme::mark(ui.ctx(), "job:lost", r.rect);
                let b = ui.small_button("Какие модели и где они стоят");
                theme::mark(ui.ctx(), "job:lost:show", b.rect);
                if b.clicked() {
                    crate::opt::open_models();
                }
            }
            if let Some(p) = &st.pak {
                if p.get("cache").and_then(|x| x.as_str()) == Some("hit") {
                    ui.label(theme::faint("Файлы карты не менялись — упаковка взята из прошлой сборки."));
                }
            }
            if f.get("installed").and_then(|x| x.as_str()).is_some() {
                ui.label(theme::dim("Открыть в игре — команда для консоли:"));
                ui.horizontal(|ui| {
                    if ui.small_button("Копировать").clicked() {
                        copy = Some(format!("map {map}"));
                    }
                    // a long name is cut with «…» instead of pushing the window wider; the whole of it is on hover
                    ui.add(egui::Label::new(egui::RichText::new(format!("map {map}")).monospace().size(12.5)).truncate()).on_hover_text(format!("map {map}"));
                });
                if f.get("replaced").and_then(|x| x.as_bool()) == Some(true) {
                    let text = format!("Карта в игре заменена новой. У кого уже есть прошлая {map}.bsp, пусть удалит её из папок garrysmod/maps и garrysmod/download/maps — иначе у них останется старая.");
                    let r = ui.add(egui::Label::new(theme::dim(text)).wrap());
                    theme::mark(ui.ctx(), "job:stale", r.rect);
                }
                if let Some((text, warn)) = nav_words(f.get("nav")).filter(|_| !job.nav.tells_game()) {
                    let r = ui.add(egui::Label::new(if warn { egui::RichText::new(text).color(theme::WARN).size(12.5) } else { theme::dim(text) }).wrap());
                    theme::mark(ui.ctx(), "job:nav", r.rect);
                }
                if job.launched.is_none() && !job.launch {
                    let r = ui.button("Открыть в игре");
                    theme::mark(ui.ctx(), "build:open_game", r.rect);
                    if r.clicked() {
                        launch_now = true;
                    }
                }
            } else if job.pid == 0 {
                ui.label(theme::dim(format!("Готовый файл: {}", f.get("out").and_then(|x| x.as_str()).unwrap_or(""))));
            } else {
                ui.label(theme::faint(format!("Не положена в игру: {}", f.get("out").and_then(|x| x.as_str()).unwrap_or(""))));
            }
            if let Some(l) = &job.launched {
                ui.label(theme::dim(l));
            }
        }
        if !running && !ok && st.error.is_none() && !st.cancelled {
            ui.colored_label(theme::ERROR, "Сборка оборвалась без объяснения — последние строки журнала ниже.");
        }
        egui::CollapsingHeader::new(theme::dim("Подробности")).id_salt("build_log").default_open(!running && !ok && st.error.is_none()).show(ui, |ui| {
            egui::ScrollArea::vertical().max_height(180.0).stick_to_bottom(true).show(ui, |ui| {
                for l in st.lines.iter().rev().take(200).rev() {
                    ui.label(egui::RichText::new(l).size(12.0).color(theme::TEXT_DIM));
                }
            });
            if let Some(stage) = st.current.as_deref().filter(|s| matches!(*s, "vbsp" | "vvis" | "vrad")) {
                if ui.small_button(format!("Открыть журнал {stage}")).clicked() {
                    open_log = Some(stage_log(job, &st, stage).display().to_string());
                }
            }
        });
        ui.horizontal(|ui| {
            if running {
                let r = ui.button(crate::lang::tr_in("Отменить", "сборка").into_owned());
                theme::mark(ui.ctx(), "build:cancel", r.rect);
                if r.clicked() {
                    cancel = true;
                }
            } else {
                let r = ui.button("Закрыть");
                theme::mark(ui.ctx(), "job:close", r.rect);
                if r.clicked() {
                    close = true;
                }
                if ui.button("Собрать ещё раз").clicked() {
                    open_dialog();
                    close = true;
                }
            }
        });
    });
    if let Some(w) = &win {
        theme::mark(ctx, "job:win", w.response.rect);
    }
    // a finished build's window goes with Esc like the other windows; a running one stays, Esc does not cancel
    if !running && !ctx.egui_wants_keyboard_input() && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        close = true;
    }
    drop(st);
    if let Some(c) = copy {
        ctx.copy_text(c);
        b.copied = Some(Instant::now());
    }
    if let Some(t) = copy_error {
        match crate::mapclip::put_system(&t) {
            Ok(()) => b.copied = Some(Instant::now()),
            Err(e) => crate::wlog!("ошибка сборки не скопирована: {e}"),
        }
    }
    if launch_now {
        if let Some(j) = b.job.as_mut() {
            j.launch = true;
        }
    }
    for j in jumps {
        push(actions, j);
    }
    if let Some(path) = open_log {
        push(actions, json!({"cmd": "compile", "op": "open_log", "path": path}));
    }
    if cancel {
        if let Some(j) = b.job.as_ref() {
            j.state.lock().unwrap().cancelled = true;
            if j.pid == 0 {
                crate::plainbuild::cancel();
            } else {
                kill_tree(j.pid);
            }
        }
    }
    if aside {
        b.show_job = false;
    }
    if close || !open {
        b.show_job = false;
        // the navigation still to come keeps the job: its end puts the .nav into the game and opens the game
        if close && !b.job.as_ref().is_some_and(|j| j.nav.pending()) {
            b.job = None;
        }
    }
}
