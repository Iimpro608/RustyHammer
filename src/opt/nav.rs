//! «Собрать навигацию»: runs NavGen on the map the editor last built and writes the .nav next to the .bsp, where
//! the game looks for it. Bots and NPCs walk by that file.
//!
//! NavGen is a separate program; its place is a setting. It reads the BSP and the game's content and writes only
//! the .nav and its reports, which go to a folder of their own.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

use bevy::prelude::*;
use bevy_egui::egui;
use serde_json::{Value, json};

use crate::actions::{Action, Actions};
use crate::editor::Editor;
use crate::ui::theme;

pub const DEFAULT_EXE: &str = "C:/Users/user/Desktop/gmod-server/AAA_docs/navgen_ext/bin/NavGen.exe";
/// Worker threads NavGen may use: the rest of the machine stays free for the editor.
const WORKERS: usize = 6;

/// What NavGen does not make yet, for the person deciding whether the .nav is enough.
pub const GAPS: &str = "Чего сборщик пока не делает: не отмечает места, где боты прячутся и встречают игроков, и названия мест; не размечает прыжки и ступени; считает все двери открытыми; не учитывает воду; лестницы находит только сделанные как лестница. Боты будут ходить, но хуже, чем по навигации, собранной самой игрой.";

#[derive(Clone, Debug)]
pub struct Done {
    pub areas: u64,
    pub links: u64,
    pub ladders: u64,
    pub nav: PathBuf,
    pub sec: f64,
}

#[derive(Default)]
struct Run {
    line: String,
    pid: Option<u32>,
    stopped: bool,
    result: Option<Result<Done, String>>,
}

#[derive(Default)]
pub struct Nav {
    pub running: Option<(Instant, PathBuf)>,
    pub line: String,
    pub result: Option<Result<Done, String>>,
    /// Typed into the setting field, not saved yet.
    pub path_edit: Option<String>,
    /// The running build is of a map no longer open: its end is not shown.
    orphan: bool,
}

fn cell() -> &'static Mutex<Nav> {
    static C: OnceLock<Mutex<Nav>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(Nav::default()))
}

fn job() -> &'static Mutex<Option<Arc<Mutex<Run>>>> {
    static J: OnceLock<Mutex<Option<Arc<Mutex<Run>>>>> = OnceLock::new();
    J.get_or_init(|| Mutex::new(None))
}

pub fn with<R>(f: impl FnOnce(&mut Nav) -> R) -> R {
    f(&mut cell().lock().unwrap())
}

pub fn exe_of(st: &crate::settings::Settings) -> PathBuf {
    if st.navgen_exe.trim().is_empty() { PathBuf::from(DEFAULT_EXE) } else { PathBuf::from(st.navgen_exe.trim()) }
}

/// «Node areas: 12; links: 30; ladders: 0» from NavGen's output.
pub fn parse_counts(line: &str) -> Option<(u64, u64, u64)> {
    let rest = line.trim().strip_prefix("Node areas:")?;
    let mut nums = rest.split(|c: char| !c.is_ascii_digit()).filter(|s| !s.is_empty()).map(|s| s.parse::<u64>().ok());
    Some((nums.next()??, nums.next()??, nums.next()??))
}

/// Player spawns as NavGen's seed points: the walkable places it starts from.
fn seeds(world: &World) -> Value {
    let ed = world.resource::<Editor>();
    let spots: Vec<Value> = ed
        .doc
        .points()
        .filter(|(_, e)| crate::things::is_spawn(e.class()))
        .filter_map(|(id, e)| e.vec3("origin").map(|o| json!({"k": "spawn", "n": format!("spawn_{id}"), "p": [o[0], o[1], o[2] + 8.0]})))
        .collect();
    json!({ "spots": spots })
}

#[cfg(windows)]
fn quiet(c: &mut Command) {
    use std::os::windows::process::CommandExt;
    c.creation_flags(0x0800_0000 | crate::bg::BELOW_NORMAL_PRIORITY_CLASS);
}
#[cfg(not(windows))]
fn quiet(_: &mut Command) {}

fn start(world: &mut World) -> Result<(), String> {
    if with(|n| n.running.is_some()) {
        return Err("навигация уже собирается".into());
    }
    let exe = exe_of(world.resource::<crate::settings::Settings>());
    if !exe.is_file() {
        return Err(format!("Не нашёл сборщик навигации NavGen: {}. Укажите, где лежит NavGen.exe, в поле ниже.", exe.display()));
    }
    let bsp = built(world).ok_or("Сначала соберите карту кнопкой «Собрать»: навигация строится по собранной карте.")?;
    let nav = bsp.with_extension("nav");
    let was = std::fs::metadata(&nav).and_then(|m| m.modified()).ok();
    let name = bsp.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "map".into());
    // reports stay in the editor's own folder, not beside the map the game reads
    let reports = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("RustyHammer").join("navgen").join(&name);
    std::fs::create_dir_all(&reports).map_err(|e| format!("{}: {e}", reports.display()))?;
    let seed_path = reports.join("seeds.json");
    std::fs::write(&seed_path, seeds(world).to_string()).map_err(|e| e.to_string())?;
    let mut c = Command::new(&exe);
    c.arg("build").arg("--bsp").arg(readable(&bsp)?).arg("--seeds").arg(&seed_path).arg("--out").arg(&nav).arg("--reports").arg(&reports).arg("--workers").arg(WORKERS.to_string());
    c.current_dir(&reports).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    quiet(&mut c);
    let mut child = c.spawn().map_err(|e| format!("NavGen не запустился: {e}"))?;
    let pid = child.id();
    let run = Arc::new(Mutex::new(Run { line: "запускаю…".into(), pid: Some(child.id()), stopped: false, result: None }));
    *job().lock().unwrap() = Some(run.clone());
    with(|n| {
        n.running = Some((Instant::now(), bsp.clone()));
        n.result = None;
        n.line = "запускаю…".into();
    });
    crate::wlog!("навигация: {} build --bsp {}", exe.display(), bsp.display());
    let out = child.stdout.take();
    let err = child.stderr.take();
    std::thread::Builder::new()
        .name("wfedit-navgen".into())
        .spawn(move || {
            let t = Instant::now();
            let errs = std::thread::spawn(move || err.map(|e| BufReader::new(e).lines().map_while(Result::ok).collect::<Vec<_>>()).unwrap_or_default());
            let mut counts = None;
            let mut last = String::new();
            if let Some(o) = out {
                for l in BufReader::new(o).lines().map_while(Result::ok) {
                    if let Some(c) = parse_counts(&l) {
                        counts = Some(c);
                    }
                    if !l.trim().is_empty() {
                        last = l.trim().to_string();
                        run.lock().unwrap().line = last.clone();
                    }
                }
            }
            let status = child.wait();
            let errs = errs.join().unwrap_or_default();
            let stopped = run.lock().unwrap().stopped;
            let r = match (status, counts) {
                _ if stopped => Err("Остановлено — навигация не записана.".into()),
                (Ok(s), Some((areas, links, ladders))) if s.success() && fresh(&nav, was) => Ok(Done { areas, links, ladders, nav, sec: t.elapsed().as_secs_f64() }),
                (Ok(s), _) if s.success() => Err("NavGen закончил, но файл навигации не записал.".into()),
                (Ok(s), _) => Err(format!("NavGen закончил с ошибкой (код {}): {}", s.code().unwrap_or(-1), errs.last().cloned().unwrap_or(last))),
                (Err(e), _) => Err(format!("NavGen: {e}")),
            };
            let mut j = run.lock().unwrap();
            j.pid = None;
            j.result = Some(r);
        })
        .map_err(|e| {
            kill(pid);
            *job().lock().unwrap() = None;
            with(|n| n.running = None);
            e.to_string()
        })?;
    Ok(())
}

/// The newest build the editor made of this map, or a .bsp of the same name beside the map file. The light
/// preview override is left out: it may point at a build of another map.
/// A build of only part of the map (the area build) is never taken.
fn built(world: &World) -> Option<PathBuf> {
    let cands = if crate::app::is_plain(world) {
        vec![super::bsp_path(world), world.resource::<Editor>().doc.path.with_extension("bsp")]
    } else {
        let out = crate::limits::out_dir(&world.resource::<crate::AppPaths>().0);
        let name = format!("{}.bsp", crate::limits::TEST_NAME);
        vec![out.join(&name), out.join("final").join(&name)]
    };
    cands.into_iter().filter_map(|p| Some((std::fs::metadata(&p).ok()?.modified().ok()?, p))).max_by_key(|x| x.0).map(|x| x.1)
}

/// What NavGen reads: the packed copy of a full build has compressed parts it cannot read, so it reads the same
/// build as the compilers left it.
fn readable(bsp: &Path) -> Result<PathBuf, String> {
    if bsp.parent().is_some_and(|d| d.ends_with("final")) {
        return super::same_build_raw(bsp).ok_or_else(|| "Последняя сборка упакована, NavGen её не читает. Соберите карту ещё раз.".into());
    }
    Ok(bsp.to_path_buf())
}

/// The .nav was written by this run: a nav file, newer than whatever lay there before.
fn fresh(nav: &Path, was: Option<std::time::SystemTime>) -> bool {
    let Ok(m) = std::fs::metadata(nav) else { return false };
    let newer = match (was, m.modified().ok()) {
        (Some(a), Some(b)) => b > a,
        (None, _) => true,
        _ => false,
    };
    let magic = std::fs::File::open(nav).ok().and_then(|mut f| {
        let mut b = [0u8; 4];
        std::io::Read::read_exact(&mut f, &mut b).ok().map(|_| u32::from_le_bytes(b))
    });
    newer && magic == Some(0xFEED_FACE)
}

fn kill(pid: u32) {
    // only the NavGen this editor started, by its own process id
    let mut c = Command::new("taskkill");
    c.args(["/PID", &pid.to_string(), "/T", "/F"]);
    quiet(&mut c);
    let _ = c.status();
}

fn stop() -> Result<(), String> {
    let pid = job()
        .lock()
        .unwrap()
        .as_ref()
        .and_then(|r| {
            let mut r = r.lock().unwrap();
            r.stopped = true;
            r.pid
        })
        .ok_or("навигация не собирается")?;
    kill(pid);
    Ok(())
}

fn drive() {
    let Some(run) = job().lock().unwrap().clone() else { return };
    let (line, result) = {
        let mut r = run.lock().unwrap();
        (r.line.clone(), r.result.take())
    };
    with(|n| {
        if !n.orphan {
            n.line = line;
        }
        if let Some(r) = result {
            match &r {
                Ok(d) => crate::wlog!("навигация: {} областей, {} связей, {:.0} с → {}", d.areas, d.links, d.sec, d.nav.display()),
                Err(e) => crate::wlog!("навигация: {e}"),
            }
            n.running = None;
            if !std::mem::take(&mut n.orphan) {
                n.result = Some(r);
            }
        }
    });
    if with(|n| n.running.is_none()) {
        *job().lock().unwrap() = None;
    }
}

pub fn json_of(n: &Nav, exe: &Path) -> Value {
    json!({
        "exe": exe, "exe_found": exe.is_file(),
        "running": n.running.as_ref().map(|(t, b)| json!({"sec": t.elapsed().as_secs(), "bsp": b})),
        "line": n.line,
        "result": n.result.as_ref().map(|r| match r {
            Ok(d) => json!({"areas": d.areas, "links": d.links, "ladders": d.ladders, "nav": d.nav, "sec": d.sec}),
            Err(e) => json!({"error": e}),
        }),
    })
}

pub fn op(world: &mut World, op: &str, path: Option<String>) -> Result<Value, String> {
    match op {
        "nav" => {}
        "nav_build" => {
            if let Err(e) = start(world) {
                with(|n| n.result = Some(Err(e.clone())));
                return Err(e);
            }
        }
        "nav_stop" => stop()?,
        "nav_path" => {
            let p = path.unwrap_or_default();
            let mut st = world.resource_mut::<crate::settings::Settings>();
            st.navgen_exe = if p.trim() == DEFAULT_EXE { String::new() } else { p.trim().to_string() };
            st.save().map_err(|e| format!("настройки не записаны: {e}"))?;
            with(|n| {
                n.path_edit = None;
                n.result = None;
            });
        }
        o => return Err(format!("unknown nav op {o}")),
    }
    let exe = exe_of(world.resource::<crate::settings::Settings>());
    Ok(with(|n| json_of(n, &exe)))
}

pub fn add(app: &mut App) {
    app.add_systems(Update, drive).add_systems(Last, stop_on_exit);
}

/// Another map's result is not this map's; a build still running for it is stopped.
pub fn forget() {
    let running = with(|n| {
        n.result = None;
        n.line.clear();
        n.orphan = n.running.is_some();
        n.orphan
    });
    if running {
        let _ = stop();
    }
}

/// NavGen is not left working after the editor closes.
fn stop_on_exit(exit: Option<Res<Messages<bevy::app::AppExit>>>) {
    if exit.is_some_and(|m| !m.is_empty()) {
        let _ = stop();
    }
}

pub fn panel(ui: &mut egui::Ui, st: &crate::settings::Settings, ready_ui: bool, actions: &mut Actions) {
    let send = |actions: &mut Actions, op: &str, path: Option<String>| {
        actions.push(Action::Opt(super::OptReq { op: op.into(), path, ..Default::default() }));
    };
    let exe = exe_of(st);
    let mut n = cell().lock().unwrap();
    ui.label(egui::RichText::new("Навигация для ботов").strong());
    ui.label(theme::faint("Боты и NPC ходят по карте навигации (.nav). Её строит программа NavGen по собранной карте и кладёт рядом с ней."));
    let running = n.running.is_some();
    let b = ui.add_enabled(ready_ui && !running, egui::Button::new("Собрать навигацию").min_size(egui::vec2(ui.available_width(), 28.0))).on_hover_text("По последней сборке карты. На большой карте — несколько минут.");
    theme::mark(ui.ctx(), "opt:nav:build", b.rect);
    if b.clicked() {
        // a path typed but not confirmed yet is the one to use
        if let Some(p) = n.path_edit.take() {
            send(actions, "nav_path", Some(p));
        }
        send(actions, "nav_build", None);
    }
    if let Some((t, _)) = &n.running {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(format!("Собираю… {} с", t.elapsed().as_secs()));
            let s = ui.button("Остановить");
            theme::mark(ui.ctx(), "opt:nav:stop", s.rect);
            if s.clicked() {
                send(actions, "nav_stop", None);
            }
        });
        ui.label(theme::dim(&n.line));
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(500));
    }
    match &n.result {
        Some(Ok(d)) => {
            ui.label(format!("Готово за {:.0} с: областей, по которым ходят боты, — {}; переходов между ними — {}.", d.sec, crate::limits::fmt_n(d.areas as f64), crate::limits::fmt_n(d.links as f64)));
            let r = ui.label(format!("Файл навигации: {}. Игра берёт его только рядом с картой в своей папке maps (garrysmod/maps): положите его туда вместе с .bsp.", d.nav.display()));
            theme::mark(ui.ctx(), "opt:nav:where", r.rect);
            ui.label(theme::faint(GAPS));
        }
        Some(Err(e)) => {
            let r = ui.label(egui::RichText::new(e).color(theme::WARN));
            theme::mark(ui.ctx(), "opt:nav:error", r.rect);
        }
        None => {}
    }
    ui.label(theme::dim("Где лежит NavGen.exe:"));
    let mut text = n.path_edit.clone().unwrap_or_else(|| exe.display().to_string());
    let r = ui.add(egui::TextEdit::singleline(&mut text).desired_width(ui.available_width()));
    theme::mark(ui.ctx(), "opt:nav:path", r.rect);
    if r.changed() {
        n.path_edit = Some(text.clone());
    }
    if r.lost_focus() && n.path_edit.is_some() {
        send(actions, "nav_path", Some(text));
    }
    if !exe.is_file() {
        ui.label(egui::RichText::new("Здесь NavGen.exe нет.").color(theme::WARN));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_counts_line_is_read() {
        assert_eq!(parse_counts("Node areas: 2271; links: 8034; ladders: 3"), Some((2271, 8034, 3)));
        assert_eq!(parse_counts("Проверено блоков 10/20"), None);
    }
}
