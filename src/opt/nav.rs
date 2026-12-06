//! «Собрать навигацию»: runs NavGen on the map the editor last built and writes the .nav next to the .bsp, where
//! the game looks for it. Bots and NPCs walk by that file.
//!
//! NavGen is a separate program; its place is a setting. It reads the BSP and the game's content and writes only
//! the .nav and its reports, which go to a folder of their own. What it says (its reports and warnings) is turned
//! here into plain lines, each with the step that fixes it.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

use bevy::prelude::*;
use bevy_egui::egui;
use serde_json::{Value, json};

use crate::actions::{Action, Actions};
use crate::ui::theme;

pub const DEFAULT_EXE: &str = "C:/Users/user/Desktop/gmod-server/AAA_docs/navgen_ext/bin/NavGen.exe";
/// Worker threads NavGen may use: the rest of the machine stays free for the editor.
const WORKERS: usize = 6;

/// What NavGen does not make yet, for the person deciding whether the .nav is enough.
pub const GAPS: &str = "Чего сборщик пока не делает: не отмечает места, где боты прячутся и встречают игроков, и названия мест; не размечает прыжки; считает все двери открытыми; не учитывает воду. Боты будут ходить, но хуже, чем по навигации, собранной самой игрой.";

/// NavGen's report files; the old ones go before a run, so a run that writes none is not read as this one.
const REPORTS: [&str; 6] = ["build.json", "seeds.json", "ladders.json", "warnings.json", "prop_fallbacks.json", "seed_sources.json"];

/// What a line of the result offers to do.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    None,
    /// Take the tool that places a player spawn.
    Spawn,
    /// Fly the camera to this point (Source units).
    Show([f64; 3]),
    /// Open «Настройки сборки», where the game folder is chosen.
    Game,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub text: String,
    pub act: Act,
}

/// The .nav and the map put into the game.
#[derive(Clone, Debug, PartialEq)]
pub enum InGame {
    /// Copied next to the map in the game's maps folder.
    Put(PathBuf),
    /// The game holds another build of this map: the .nav would not fit it.
    Other(PathBuf),
    Failed(String),
}

#[derive(Clone, Debug)]
pub struct Done {
    pub areas: u64,
    pub links: u64,
    pub ladders: u64,
    pub nav: PathBuf,
    pub sec: f64,
    /// Player spawns NavGen found in the map, and how many stand where a player can walk.
    pub spawns: usize,
    pub reached: usize,
    /// No spawn reached a walkable floor: the whole map was kept, places nobody can get to included.
    pub whole: bool,
    /// The game's models were read for their collision shapes; None when NavGen did not say.
    pub models_read: Option<bool>,
    /// Models NavGen did not find and took as boxes.
    pub missing: usize,
    pub notes: Vec<Note>,
    pub in_game: Option<InGame>,
    pub reports: PathBuf,
    /// The map file it was built from, as it was then: rebuilt since, the .nav no longer fits it.
    pub bsp: PathBuf,
    stamp: Option<(u64, std::time::SystemTime)>,
    pub outdated: bool,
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
    /// Runs started so far, and how the last one ended: kept even where `result` is cleared, for the build window
    /// that waits on its own run.
    pub runs: u64,
    pub ended: Option<(u64, Result<Done, String>)>,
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

/// Where NavGen is when no place is set: a NavGen folder beside the editor, else the usual place — only where it
/// really is, elsewhere that is a path of another machine.
pub fn default_exe() -> Option<PathBuf> {
    let beside = std::env::current_exe().ok().and_then(|e| Some(e.parent()?.join("NavGen").join("NavGen.exe")));
    beside.into_iter().chain([PathBuf::from(DEFAULT_EXE)]).find(|p| p.is_file())
}

/// The NavGen to run; empty when none is set and the usual places have none.
pub fn exe_of(st: &crate::settings::Settings) -> PathBuf {
    if st.navgen_exe.trim().is_empty() { default_exe().unwrap_or_default() } else { PathBuf::from(st.navgen_exe.trim()) }
}

/// «Node areas: 12; links: 30; ladders: 0» from NavGen's output.
pub fn parse_counts(line: &str) -> Option<(u64, u64, u64)> {
    let rest = line.trim().strip_prefix("Node areas:")?;
    let mut nums = rest.split(|c: char| !c.is_ascii_digit()).filter(|s| !s.is_empty()).map(|s| s.parse::<u64>().ok());
    Some((nums.next()??, nums.next()??, nums.next()??))
}

/// NavGen's progress line in words, with the share done where it says one.
pub fn stage_words(line: &str) -> Option<String> {
    let l = line.trim();
    if let Some(rest) = l.strip_prefix("Проверено блоков:") {
        let mut it = rest.trim().split('/').map(|s| s.trim().parse::<f64>().ok());
        if let (Some(Some(a)), Some(Some(b))) = (it.next(), it.next()) {
            if b > 0.0 {
                return Some(format!("ищу, где можно ходить: {:.0}%", a / b * 100.0));
            }
        }
        return Some("ищу, где можно ходить".into());
    }
    let w = if l.starts_with("Браши:") || l.starts_with("С ландшафтом:") {
        "читаю карту"
    } else if l.starts_with("Game content:") || l.starts_with("Индекс контента:") || l.starts_with("Ресурсы:") || l.starts_with("DEGRADED CONTENT") {
        "читаю модели игры"
    } else if l.starts_with("Всего тел:") || l.starts_with("Сетка:") {
        "ищу, где можно ходить"
    } else if l.starts_with("Узлы:") || l.starts_with("Связи узлов:") {
        "связываю соседние места"
    } else if l.starts_with("Достижимых узлов:") {
        "убираю места, куда от точки появления не дойти"
    } else if l.starts_with("Building") || l.starts_with("Shared corners") || l.starts_with("Neighbor compaction") || l.starts_with("Rectangles committed") || l.starts_with("Области:") {
        "собираю области"
    } else if l.starts_with("Node areas:") || l.starts_with("Сборка завершена") {
        "записываю файл"
    } else {
        return None;
    };
    Some(w.into())
}

/// The BSP size a .nav was built for, from its header.
pub fn nav_bsp_size(nav: &Path) -> Option<u32> {
    let mut b = [0u8; 16];
    let mut f = std::fs::File::open(nav).ok()?;
    std::io::Read::read_exact(&mut f, &mut b).ok()?;
    let u = |o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap());
    if u(0) != 0xFEED_FACE {
        return None;
    }
    // a sub-version word comes before the size from version 10 on
    let ver = u(4);
    if ver >= 10 {
        Some(u(12))
    } else if ver >= 4 {
        Some(u(8))
    } else {
        None
    }
}

/// Names `bsp`'s size in the .nav's header. NavGen reads the unpacked build, and packing adds only files to the
/// map, not its floor: the game compares this word with the size of the map it loads, the packed one.
fn sign_for(nav: &Path, bsp: &Path) -> std::io::Result<()> {
    use std::io::{Seek, SeekFrom, Write};
    let size = u32::try_from(std::fs::metadata(bsp)?.len()).map_err(std::io::Error::other)?;
    let mut b = [0u8; 8];
    let mut f = std::fs::OpenOptions::new().read(true).write(true).open(nav)?;
    std::io::Read::read_exact(&mut f, &mut b)?;
    let ver = u32::from_le_bytes(b[4..8].try_into().unwrap());
    let at = match ver {
        10.. => 12,
        4.. => 8,
        _ => return Ok(()),
    };
    f.seek(SeekFrom::Start(at))?;
    f.write_all(&size.to_le_bytes())
}

/// The .nav was built for exactly this map file.
pub fn nav_fits(nav: &Path, bsp: &Path) -> bool {
    let size = std::fs::metadata(bsp).map(|m| m.len()).ok();
    nav_bsp_size(nav).is_some_and(|n| Some(n as u64) == size)
}

fn stamp_of(p: &Path) -> Option<(u64, std::time::SystemTime)> {
    std::fs::metadata(p).ok().and_then(|m| Some((m.len(), m.modified().ok()?)))
}

/// The same build: one is a copy of the other (a copy keeps the time it was written).
pub fn same_build(a: &Path, b: &Path) -> bool {
    stamp_of(a).is_some_and(|x| Some(x) == stamp_of(b))
}

/// The map was built again after its navigation: looked at once a second, not every frame.
fn check_outdated() {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    {
        let mut l = LAST.lock().unwrap();
        if l.is_some_and(|t| t.elapsed().as_secs_f32() < 1.0) {
            return;
        }
        *l = Some(Instant::now());
    }
    let Some((bsp, nav, stamp)) = with(|n| n.result.as_ref().and_then(|r| r.as_ref().ok()).map(|d| (d.bsp.clone(), d.nav.clone(), d.stamp))) else { return };
    let now = stamp_of(&bsp);
    if now == stamp {
        return;
    }
    // a build of the same map file size keeps the .nav good: the game checks only the size
    let outdated = !nav_fits(&nav, &bsp);
    with(|n| {
        if let Some(Ok(d)) = n.result.as_mut() {
            d.outdated = outdated;
            d.stamp = now;
        }
    });
}

/// The game's folder (GarrysMod) and the folders the map's models come from, as the compilers see them.
fn content(world: &World) -> (Option<PathBuf>, Vec<PathBuf>) {
    let Some((l, s)) = crate::plainbuild::current(world) else { return (crate::app::project::detect_gmod(), Vec::new()) };
    let game = l.game_dir().map(|g| crate::app::project::game_root(&g).to_path_buf()).filter(|g| crate::app::project::is_gmod(g));
    let roots = match s {
        Ok(s) => s.search,
        Err(_) => Some(l.content_dir()).filter(|d| d.is_dir()).into_iter().collect(),
    };
    (game, roots)
}

/// Where «Положить в игру» put this map, when the open map is a plain project's.
fn installed(world: &World) -> Option<PathBuf> {
    if !crate::app::is_plain(world) {
        return None;
    }
    let (_, s) = crate::plainbuild::current(world)?;
    let s = s.ok()?;
    Some(crate::plainbuild::install_dir(&s).join(format!("{}.bsp", s.name)))
}

#[cfg(windows)]
fn quiet(c: &mut Command) {
    use std::os::windows::process::CommandExt;
    c.creation_flags(0x0800_0000 | crate::bg::BELOW_NORMAL_PRIORITY_CLASS);
}
#[cfg(not(windows))]
fn quiet(_: &mut Command) {}

fn start(world: &mut World) -> Result<u64, String> {
    let bsp = built(world).ok_or("Сначала соберите карту кнопкой «Собрать»: навигация строится по собранной карте.")?;
    let target = installed(world);
    start_for(world, bsp, target)
}

/// Navigation of the build at `bsp`, put beside `target` (the map in the game) when that is the same build; the
/// run's number, which `Nav::ended` names when it is over.
pub(crate) fn start_for(world: &mut World, bsp: PathBuf, target: Option<PathBuf>) -> Result<u64, String> {
    if with(|n| n.running.is_some()) {
        return Err("навигация уже собирается".into());
    }
    let exe = exe_of(world.resource::<crate::settings::Settings>());
    if exe.as_os_str().is_empty() {
        return Err("Не нашёл сборщик навигации NavGen. Укажите, где лежит NavGen.exe, в поле ниже.".into());
    }
    if !exe.is_file() {
        return Err(format!("Не нашёл сборщик навигации NavGen: {}. Укажите, где лежит NavGen.exe, в поле ниже.", exe.display()));
    }
    let nav = bsp.with_extension("nav");
    // NavGen writes beside it and the file takes its place only whole: a stopped run leaves no half of one
    let part = bsp.with_extension("nav.rh_part");
    let _ = std::fs::remove_file(&part);
    let src = readable(&bsp)?;
    let name = bsp.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "map".into());
    // reports stay in the editor's own folder, not beside the map the game reads
    let reports = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir).join("RustyHammer").join("navgen").join(format!("{name}.{}", std::process::id()));
    std::fs::create_dir_all(&reports).map_err(|e| format!("{}: {e}", reports.display()))?;
    // a report left from the last run would be read as this one's
    for f in REPORTS {
        let p = reports.join(f);
        if p.exists() {
            std::fs::remove_file(&p).map_err(|e| format!("Не удалось убрать прошлый отчёт NavGen {}: {e}", p.display()))?;
        }
    }
    let (game, roots) = content(world);
    let plain = crate::app::is_plain(world);
    let mut c = Command::new(&exe);
    // spawns are read from the map itself: the built file, not the document, which may have moved on since
    c.arg("build").arg("--bsp").arg(&src).arg("--out").arg(&part).arg("--reports").arg(&reports).arg("--workers").arg(WORKERS.to_string());
    if let Some(g) = &game {
        c.arg("--game").arg(g);
    }
    for r in roots.iter().filter(|r| r.is_dir()) {
        c.arg("--content").arg(r);
    }
    c.current_dir(&reports).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    quiet(&mut c);
    let mut child = c.spawn().map_err(|e| format!("NavGen не запустился: {e}"))?;
    let pid = child.id();
    let run = Arc::new(Mutex::new(Run { line: "запускаю…".into(), pid: Some(child.id()), stopped: false, result: None }));
    *job().lock().unwrap() = Some(run.clone());
    let id = with(|n| {
        n.running = Some((Instant::now(), bsp.clone()));
        n.result = None;
        n.line = "запускаю…".into();
        n.runs += 1;
        n.runs
    });
    crate::wlog!("навигация: {} build --bsp {} --game {}", exe.display(), bsp.display(), game.as_ref().map(|g| g.display().to_string()).unwrap_or_else(|| "(не найдена)".into()));
    let out = child.stdout.take();
    let err = child.stderr.take();
    std::thread::Builder::new()
        .name("wfedit-navgen".into())
        .spawn(move || {
            let t = Instant::now();
            let errs = std::thread::spawn(move || err.map(|e| BufReader::new(e).lines().map_while(Result::ok).collect::<Vec<_>>()).unwrap_or_default());
            let mut counts = None;
            let mut lines = Vec::new();
            if let Some(o) = out {
                for l in BufReader::new(o).lines().map_while(Result::ok) {
                    if let Some(c) = parse_counts(&l) {
                        counts = Some(c);
                    }
                    if let Some(w) = stage_words(&l) {
                        run.lock().unwrap().line = w;
                    }
                    // the closing JSON dump is the build.json report, read from the file
                    if !l.starts_with(' ') && !l.starts_with('{') && !l.starts_with('}') {
                        lines.push(l);
                    }
                }
            }
            let status = child.wait();
            let errs = errs.join().unwrap_or_default();
            let stopped = run.lock().unwrap().stopped;
            // None: NavGen wrote no whole file
            let placed = match (&status, counts) {
                (Ok(s), Some(_)) if !stopped && s.success() && fresh(&part) => {
                    let signed = if src == bsp { Ok(()) } else { sign_for(&part, &bsp) };
                    Some(signed.and_then(|_| std::fs::rename(&part, &nav)).map_err(|e| format!("Файл навигации не встал на место {}: {e}", nav.display())))
                }
                _ => None,
            };
            let _ = std::fs::remove_file(&part);
            let r = match (status, counts, placed) {
                _ if stopped => Err("Остановлено — навигация не записана.".into()),
                (_, _, Some(Err(e))) => Err(e),
                (Ok(_), Some((areas, links, ladders)), Some(Ok(()))) => {
                    let facts = Facts::read(&reports, &lines, &errs);
                    let mut d = facts.done(areas, links, ladders, nav.clone(), t.elapsed().as_secs_f64(), reports.clone(), plain);
                    d.in_game = target.as_deref().and_then(|tg| to_game(&bsp, &nav, tg));
                    d.outdated = !nav_fits(&nav, &bsp);
                    d.stamp = stamp_of(&bsp);
                    d.bsp = bsp;
                    Ok(d)
                }
                (Ok(s), _, _) if s.success() => Err("NavGen закончил, но файл навигации не записал.".into()),
                (Ok(s), _, _) => Err(failure(s.code().unwrap_or(-1), &errs, lines.last().map(String::as_str).unwrap_or(""))),
                (Err(e), _, _) => Err(format!("NavGen: {e}")),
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
    Ok(id)
}

/// The .nav goes next to the map in the game when the game holds this very build.
fn to_game(bsp: &Path, nav: &Path, target: &Path) -> Option<InGame> {
    if !target.is_file() {
        return None;
    }
    if !same_build(bsp, target) || !nav_fits(nav, target) {
        return Some(InGame::Other(target.to_path_buf()));
    }
    let to = target.with_extension("nav");
    Some(match crate::plainbuild::replace_with_copy(nav, &to) {
        Ok(()) => {
            crate::wlog!("навигация: положена в игру → {}", to.display());
            InGame::Put(to)
        }
        Err(e) => InGame::Failed(format!("В папку игры не записалась: {}: {e}", to.display())),
    })
}

/// Why NavGen failed, in words: the exception's own sentence, not its stack.
fn failure(code: i32, errs: &[String], last: &str) -> String {
    let said = errs.iter().map(|l| l.trim()).find(|l| !l.is_empty() && !l.starts_with("at ") && !l.starts_with("Warning:")).unwrap_or(last);
    // «System.IO.InvalidDataException: …» — the type name says nothing to a person
    let said = said.split_once(": ").filter(|(ty, _)| ty.contains("Exception")).map(|(_, m)| m).unwrap_or(said);
    if said.contains("Не создано ни одной области") {
        return "NavGen не нашёл на карте пола, по которому можно ходить. Проверьте, что у карты есть пол, а точка появления игрока стоит на нём.".into();
    }
    // its own faults (a report it cannot write, a shape it cannot read) are not the map's to fix
    if ["JsonSerializer", "One or more errors occurred", "Displacement:"].iter().any(|w| said.contains(w)) {
        return format!("Это сбой самой программы NavGen на этой карте, исправлять в карте нечего (код {code}): {said}");
    }
    format!("NavGen закончил с ошибкой (код {code}): {said}")
}

/// What NavGen's reports and output say about one run.
#[derive(Default, Debug)]
struct Facts {
    /// Player spawns of the map: where, and why NavGen could not start from one (None — it could).
    spawns: Vec<(Option<[f64; 3]>, Option<String>)>,
    whole: bool,
    game: Option<String>,
    degraded: bool,
    /// Models NavGen did not find, with the number of copies.
    missing: Vec<(String, usize)>,
    /// Ladders not joined to any floor: their bottom, and what was in the way.
    loose: Vec<(Option<[f64; 3]>, Option<String>)>,
    no_dir: Vec<String>,
    pak_bad: bool,
    other: Vec<String>,
}

fn read_json(p: &Path) -> Option<Value> {
    serde_json::from_str(&std::fs::read_to_string(p).ok()?).ok()
}

fn v3(v: Option<&Value>) -> Option<[f64; 3]> {
    let a = v?.as_array()?;
    Some([a.first()?.as_f64()?, a.get(1)?.as_f64()?, a.get(2)?.as_f64()?])
}

/// «prop=798 models/a/tree_pine05.mdl bbox» → «tree_pine05».
fn model_in(label: &str) -> Option<String> {
    let m = label.split_whitespace().find(|w| w.to_ascii_lowercase().ends_with(".mdl"))?;
    Some(m.rsplit('/').next().unwrap_or(m).trim_end_matches(".mdl").to_string())
}

impl Facts {
    fn read(dir: &Path, out: &[String], err: &[String]) -> Facts {
        let mut f = Facts::default();
        for l in out.iter().chain(err) {
            let l = l.trim();
            if let Some(g) = l.strip_prefix("Game content:") {
                f.game = Some(g.trim().to_string());
            } else if l.starts_with("DEGRADED CONTENT") {
                f.degraded = true;
            } else if l.starts_with("Warning: no seed reached") {
                f.whole = true;
            } else if l.starts_with("Warning") {
                f.other.push(l.to_string());
            }
        }
        if let Some(b) = read_json(&dir.join("build.json")) {
            f.whole |= b.pointer("/generation/seedFallback").is_some_and(|v| !v.is_null());
        }
        for s in read_json(&dir.join("seeds.json")).and_then(|v| v.as_array().cloned()).unwrap_or_default() {
            if !s.get("Key").and_then(|k| k.as_str()).is_some_and(|k| k.starts_with("BSP_")) {
                continue;
            }
            let p = v3(s.get("position"));
            let why = if s.get("node").is_some_and(|n| !n.is_null()) {
                None
            } else {
                let label = s.get("hitLabel").and_then(|x| x.as_str()).unwrap_or("");
                Some(match model_in(label) {
                    Some(m) if s.get("startSolid").and_then(|x| x.as_bool()).unwrap_or(false) => format!("стоит внутри модели {m}"),
                    _ if s.get("startSolid").and_then(|x| x.as_bool()).unwrap_or(false) => "стоит внутри стены".to_string(),
                    _ if !s.get("brushTraceHit").and_then(|x| x.as_bool()).unwrap_or(true) => "висит в воздухе: под ней нет пола".to_string(),
                    _ => "стоит там, где игрок не помещается: низкий потолок или слишком крутой склон".to_string(),
                })
            };
            f.spawns.push((p, why));
        }
        for l in read_json(&dir.join("ladders.json")).and_then(|v| v.as_array().cloned()).unwrap_or_default() {
            if l.get("attached").and_then(|a| a.as_bool()) != Some(false) {
                continue;
            }
            let p = v3(l.get("bottom"));
            let block = l.get("searches").and_then(|s| s.as_array()).and_then(|s| s.iter().filter_map(|x| x.get("reason")?.as_str()).find_map(model_in));
            f.loose.push((p, block));
        }
        for w in read_json(&dir.join("warnings.json")).and_then(|v| v.as_array().cloned()).unwrap_or_default() {
            let Some(w) = w.as_str() else { continue };
            if w.starts_with("DEGRADED CONTENT") {
                f.degraded = true;
            } else if let Some(d) = w.strip_prefix("Нет каталога:") {
                f.no_dir.push(d.trim().to_string());
            } else if w.starts_with("BSP pak lump") {
                f.pak_bad = true;
            } else {
                f.other.push(w.to_string());
            }
        }
        let mut missing: Vec<(String, usize)> = Vec::new();
        for p in read_json(&dir.join("prop_fallbacks.json")).and_then(|v| v.as_array().cloned()).unwrap_or_default() {
            let reason = p.get("Reason").and_then(|x| x.as_str()).unwrap_or("");
            // a model that is there but has no collision shape is solid as its box in the game too
            if !reason.starts_with("Нет MDL") {
                continue;
            }
            let Some(m) = p.get("Model").and_then(|x| x.as_str()) else { continue };
            let m = m.to_ascii_lowercase().replace('\\', "/");
            match missing.iter_mut().find(|x| x.0 == m) {
                Some(x) => x.1 += 1,
                None => missing.push((m, 1)),
            }
        }
        missing.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        f.missing = missing;
        f
    }

    #[allow(clippy::too_many_arguments)]
    fn done(&self, areas: u64, links: u64, ladders: u64, nav: PathBuf, sec: f64, reports: PathBuf, plain: bool) -> Done {
        let reached = self.spawns.iter().filter(|s| s.1.is_none()).count();
        let mut notes = Vec::new();
        if self.spawns.is_empty() {
            notes.push(Note {
                text: "На карте нет точки появления игрока — навигация построена по всей карте, вместе с местами, куда игроку не попасть (крыши, закрытые комнаты). Поставьте точку появления и соберите карту и навигацию ещё раз.".into(),
                act: Act::Spawn,
            });
        } else if self.whole {
            notes.push(Note {
                text: "Ни одна точка появления игрока не стоит на полу, по которому можно ходить, — навигация построена по всей карте, вместе с местами, куда игроку не попасть.".into(),
                act: Act::None,
            });
        }
        for (p, why) in self.spawns.iter().filter_map(|(p, w)| Some((p, w.as_ref()?))).take(3) {
            notes.push(Note { text: format!("Точка появления {why}: отсюда боты путь не начнут. Передвиньте её на открытый пол."), act: p.map_or(Act::None, Act::Show) });
        }
        if self.degraded {
            notes.push(Note {
                text: "Модели игры не прочитаны: NavGen не нашёл Garry's Mod. Вместо формы каждой модели он берёт её коробку — боты обходят вещи шире, чем нужно, или упираются в пустоту. Укажите папку игры и соберите навигацию ещё раз.".into(),
                act: if plain { Act::Game } else { Act::None },
            });
        }
        if !self.missing.is_empty() {
            let n: usize = self.missing.iter().map(|m| m.1).sum();
            let names: Vec<String> = self.missing.iter().take(3).map(|m| model_in(&m.0).unwrap_or_else(|| m.0.clone())).collect();
            let more = if self.missing.len() > 3 { format!(" и ещё {}", crate::names::count(self.missing.len() - 3, "модель", "модели", "моделей")) } else { String::new() };
            notes.push(Note {
                text: format!(
                    "NavGen не нашёл файлы {} ({}{more}) — {} на карте он считает сплошными коробками по месту, которое они занимают. Если модель есть в «Ресурсах» или в подключённой папке, проверьте, что папка подключена в «Настройки сборки».",
                    crate::names::count(self.missing.len(), "модели", "моделей", "моделей"),
                    names.join(", "),
                    crate::names::count(n, "копию", "копии", "копий"),
                ),
                act: if plain { Act::Game } else { Act::None },
            });
        }
        for (i, (p, block)) in self.loose.iter().enumerate().take(3) {
            let why = block.as_ref().map(|m| format!(": у её концов мешает модель {m}")).unwrap_or_else(|| ": у её концов нет пола, на который с неё сойти".into());
            notes.push(Note { text: format!("Лестница {} не подключена — боты по ней не полезут{why}.", i + 1), act: p.map_or(Act::None, Act::Show) });
        }
        if self.loose.len() > 3 {
            notes.push(Note { text: format!("И ещё {} не подключено.", crate::names::count(self.loose.len() - 3, "лестница", "лестницы", "лестниц")), act: Act::None });
        }
        for d in self.no_dir.iter().take(2) {
            notes.push(Note { text: format!("Папки ресурсов нет на диске: {d}. Модели из неё не прочитаны."), act: if plain { Act::Game } else { Act::None } });
        }
        if self.pak_bad {
            notes.push(Note { text: "Файлы, упакованные в карту, не прочитаны: модели из них NavGen считает коробками.".into(), act: Act::None });
        }
        if !self.other.is_empty() {
            notes.push(Note { text: format!("Ещё {} от NavGen — в его отчёте: {}", crate::names::count(self.other.len(), "замечание", "замечания", "замечаний"), reports.display()), act: Act::None });
        }
        let models_read = if self.degraded { Some(false) } else if self.game.is_some() { Some(true) } else { None };
        Done {
            areas,
            links,
            ladders,
            nav,
            sec,
            spawns: self.spawns.len(),
            reached,
            whole: self.whole || self.spawns.is_empty(),
            models_read,
            missing: self.missing.len(),
            notes,
            in_game: None,
            reports,
            bsp: PathBuf::new(),
            stamp: None,
            outdated: false,
        }
    }
}

/// The newest build the editor made of this map, or a .bsp of the same name beside the map file. The light
/// preview override is left out: it may point at a build of another map.
/// A build of only part of the map (the area build) is never taken.
fn built(world: &World) -> Option<PathBuf> {
    let cands = if crate::app::is_plain(world) {
        vec![super::bsp_path(world), world.resource::<crate::editor::Editor>().doc.path.with_extension("bsp")]
    } else {
        let out = crate::limits::out_dir(&world.resource::<crate::AppPaths>().0);
        let name = format!("{}.bsp", crate::limits::TEST_NAME);
        vec![out.join(&name), out.join("final").join(&name)]
    };
    cands.into_iter().filter_map(|p| Some((std::fs::metadata(&p).ok()?.modified().ok()?, p))).max_by_key(|x| x.0).map(|x| x.1)
}

/// What NavGen reads: the packed copy of a full build has compressed parts older NavGen cannot read, so it reads
/// the same build as the compilers left it.
fn readable(bsp: &Path) -> Result<PathBuf, String> {
    if bsp.parent().is_some_and(|d| d.ends_with("final")) {
        return super::same_build_raw(bsp).ok_or_else(|| "Последняя сборка упакована, NavGen её не читает. Соберите карту ещё раз.".into());
    }
    Ok(bsp.to_path_buf())
}

/// The file this run wrote is a nav file (the part file is removed before each run).
fn fresh(nav: &Path) -> bool {
    let magic = std::fs::File::open(nav).ok().and_then(|mut f| {
        let mut b = [0u8; 4];
        std::io::Read::read_exact(&mut f, &mut b).ok().map(|_| u32::from_le_bytes(b))
    });
    magic == Some(0xFEED_FACE)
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
    check_outdated();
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
            n.ended = Some((n.runs, r.clone()));
            if !std::mem::take(&mut n.orphan) {
                n.result = Some(r);
            }
        }
    });
    if with(|n| n.running.is_none()) {
        *job().lock().unwrap() = None;
    }
}

fn act_json(a: &Act) -> Value {
    match a {
        Act::None => Value::Null,
        Act::Spawn => json!("spawn"),
        Act::Show(p) => json!({"show": p}),
        Act::Game => json!("game"),
    }
}

pub fn json_of(n: &Nav, exe: &Path) -> Value {
    json!({
        "exe": exe, "exe_found": exe.is_file(),
        "running": n.running.as_ref().map(|(t, b)| json!({"sec": t.elapsed().as_secs(), "bsp": b})),
        "line": n.line,
        "result": n.result.as_ref().map(|r| match r {
            Ok(d) => json!({
                "areas": d.areas, "links": d.links, "ladders": d.ladders, "nav": d.nav, "sec": d.sec,
                "spawns": d.spawns, "reached": d.reached, "whole": d.whole, "models_read": d.models_read, "missing": d.missing,
                "notes": d.notes.iter().map(|x| json!({"text": x.text, "act": act_json(&x.act)})).collect::<Vec<_>>(),
                "in_game": d.in_game.as_ref().map(|g| match g {
                    InGame::Put(p) => json!({"put": p}),
                    InGame::Other(p) => json!({"other": p}),
                    InGame::Failed(e) => json!({"failed": e}),
                }),
                "reports": d.reports, "outdated": d.outdated,
            }),
            Err(e) => json!({"error": e}),
        }),
    })
}

/// Does what a result line offers.
fn act(world: &mut World, k: usize) -> Result<(), String> {
    let a = with(|n| n.result.as_ref().and_then(|r| r.as_ref().ok()).and_then(|d| d.notes.get(k)).map(|x| x.act)).ok_or("нет такой строки")?;
    match a {
        Act::None => return Err("у этой строки нет действия".into()),
        Act::Spawn => world.resource_mut::<Actions>().tool_req = Some(crate::actions::ToolReq::Thing(Some("spawn".into()), None)),
        Act::Show(p) => {
            world.resource_mut::<super::OptState>().fly = Some(([p[0] - 96.0, p[1] - 96.0, p[2] - 16.0], [p[0] + 96.0, p[1] + 96.0, p[2] + 112.0]));
            // the thing standing there (the spawn) is selected too: its card is where it is moved from
            let near = world.resource::<crate::editor::Editor>().doc.points().find_map(|(id, e)| {
                let o = e.vec3("origin")?;
                ((0..3).all(|k| (o[k] as f64 - p[k]).abs() < 4.0)).then_some(id)
            });
            if let Some(id) = near {
                if let Ok(a) = serde_json::from_value::<Action>(json!({"cmd": "select", "ids": [id], "exact": true})) {
                    world.resource_mut::<Actions>().push(a);
                }
            }
        }
        Act::Game => crate::ui::buildset::set_open(true),
    }
    Ok(())
}

pub fn op(world: &mut World, op: &str, path: Option<String>, index: Option<usize>) -> Result<Value, String> {
    match op {
        "nav" => {}
        "nav_build" => {
            if let Err(e) = start(world).map(|_| ()) {
                with(|n| n.result = Some(Err(e.clone())));
                return Err(e);
            }
        }
        "nav_stop" => stop()?,
        "nav_act" => act(world, index.ok_or("index")?)?,
        "nav_path" => {
            let p = path.unwrap_or_default();
            let mut st = world.resource_mut::<crate::settings::Settings>();
            st.navgen_exe = if default_exe().is_some_and(|d| d == Path::new(p.trim())) { String::new() } else { p.trim().to_string() };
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

fn act_label(a: &Act) -> Option<&'static str> {
    match a {
        Act::None => None,
        Act::Spawn => Some("Поставить точку появления"),
        Act::Show(_) => Some("Показать"),
        Act::Game => Some("Настройки сборки"),
    }
}

pub fn panel(ui: &mut egui::Ui, st: &crate::settings::Settings, ready_ui: bool, actions: &mut Actions) {
    let send = |actions: &mut Actions, op: &str, path: Option<String>, index: Option<usize>| {
        actions.push(Action::Opt(super::OptReq { op: op.into(), path, index, ..Default::default() }));
    };
    let exe = exe_of(st);
    let mut n = cell().lock().unwrap();
    ui.label(egui::RichText::new("Навигация для ботов").strong());
    ui.label(theme::faint("Боты и NPC ходят по карте навигации (.nav). Её строит программа NavGen по собранной карте и кладёт рядом с ней."));
    let running = n.running.is_some();
    let b = ui.add_enabled(ready_ui && !running, egui::Button::new("Собрать навигацию").min_size(egui::vec2(ui.available_width(), 28.0))).on_hover_text("По последней сборке карты. Карта средней величины — от 10 секунд до минуты; редактором можно пользоваться.");
    theme::mark(ui.ctx(), "opt:nav:build", b.rect);
    if b.clicked() {
        // a path typed but not confirmed yet is the one to use
        if let Some(p) = n.path_edit.take() {
            send(actions, "nav_path", Some(p), None);
        }
        send(actions, "nav_build", None, None);
    }
    if let Some((t, _)) = &n.running {
        ui.horizontal(|ui| {
            ui.spinner();
            let r = ui.label(format!("Собираю… {} с", t.elapsed().as_secs()));
            theme::mark(ui.ctx(), "opt:nav:time", r.rect);
            let s = ui.button("Остановить");
            theme::mark(ui.ctx(), "opt:nav:stop", s.rect);
            if s.clicked() {
                send(actions, "nav_stop", None, None);
            }
        });
        let r = ui.label(theme::dim(&n.line));
        theme::mark(ui.ctx(), "opt:nav:stage", r.rect);
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(500));
    }
    match &n.result {
        Some(Ok(d)) => {
            let ladders = if d.ladders > 0 { format!("; лестниц — {}", d.ladders) } else { String::new() };
            let r = ui.label(format!(
                "Готово за {:.0} с: областей, по которым ходят боты, — {}; переходов между ними — {}{ladders}.",
                d.sec.max(1.0),
                crate::limits::fmt_n(d.areas as f64),
                crate::limits::fmt_n(d.links as f64)
            ));
            theme::mark(ui.ctx(), "opt:nav:done", r.rect);
            if d.outdated {
                let r = ui.add(egui::Label::new(egui::RichText::new("Карту собрали заново после этой навигации — к новой сборке она не подходит. Соберите навигацию ещё раз.").color(theme::WARN)).wrap());
                theme::mark(ui.ctx(), "opt:nav:outdated", r.rect);
            }
            if d.reached > 0 && !d.whole {
                ui.label(theme::dim(format!(
                    "Начало — от {}: места, куда от них не дойти, в навигацию не вошли.",
                    crate::names::count(d.reached, "точки появления игрока", "точек появления игрока", "точек появления игрока")
                )));
            }
            match d.models_read {
                Some(true) if d.missing == 0 => {
                    ui.label(theme::dim("Модели игры прочитаны: боты обходят вещи по их настоящей форме."));
                }
                Some(_) => {}
                None => {
                    ui.label(theme::faint("NavGen не сказал, прочитал ли он модели игры."));
                }
            }
            for (k, note) in d.notes.iter().enumerate() {
                let r = ui.add(egui::Label::new(egui::RichText::new(&note.text).color(theme::WARN).size(12.5)).wrap());
                theme::mark(ui.ctx(), format!("opt:nav:note:{k}"), r.rect);
                if let Some(label) = act_label(&note.act) {
                    let b = ui.small_button(label);
                    theme::mark(ui.ctx(), format!("opt:nav:act:{k}"), b.rect);
                    if b.clicked() {
                        send(actions, "nav_act", None, Some(k));
                    }
                }
            }
            let r = ui.label(format!("Файл навигации: {}.", d.nav.display()));
            theme::mark(ui.ctx(), "opt:nav:where", r.rect);
            let game = match &d.in_game {
                _ if d.outdated => theme::dim("Игра берёт навигацию только рядом с картой в своей папке maps (garrysmod/maps)."),
                Some(InGame::Put(p)) =>egui::RichText::new(format!("Положена и в игру, рядом с картой: {}.", p.display())).color(theme::AXIS[1]),
                Some(InGame::Other(p)) => egui::RichText::new(format!(
                    "В игре ({}) лежит другая сборка этой карты — навигация туда не положена. Соберите карту с «Положить в игру» и навигацию ещё раз.",
                    p.display()
                ))
                .color(theme::WARN),
                Some(InGame::Failed(e)) => egui::RichText::new(e).color(theme::WARN),
                None => theme::dim("Игра берёт её только рядом с картой в своей папке maps (garrysmod/maps). Соберите карту с «Положить в игру» — навигация, собранная по ней, ляжет туда же."),
            };
            let r = ui.add(egui::Label::new(game).wrap());
            theme::mark(ui.ctx(), "opt:nav:game", r.rect);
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
        send(actions, "nav_path", Some(text), None);
    }
    if exe.as_os_str().is_empty() && n.path_edit.is_none() {
        ui.label(egui::RichText::new("NavGen не найден — впишите, где лежит NavGen.exe.").color(theme::WARN));
    } else if !exe.is_file() {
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

    #[test]
    fn progress_is_said_in_words() {
        assert_eq!(stage_words("Проверено блоков: 512/2048").as_deref(), Some("ищу, где можно ходить: 25%"));
        assert_eq!(stage_words("Game content: C:\\Steam\\GarrysMod").as_deref(), Some("читаю модели игры"));
        assert_eq!(stage_words("{"), None);
    }

    fn dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rh_nav_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn a_map_without_spawn_offers_to_place_one() {
        let d = dir("nospawn");
        std::fs::write(d.join("build.json"), r#"{"generation":{"seedFallback":"keep_all_no_seed_reached_nodes"}}"#).unwrap();
        std::fs::write(d.join("seeds.json"), "[]").unwrap();
        let f = Facts::read(&d, &["Game content: C:\\G".into()], &["Warning: no seed reached the sampled walkable mesh; keeping every sampled node.".into()]);
        let r = f.done(4, 8, 0, d.join("m.nav"), 1.0, d.clone(), true);
        assert!(r.whole && r.spawns == 0 && r.models_read == Some(true));
        assert!(r.notes[0].text.starts_with("На карте нет точки появления игрока — навигация построена по всей карте"));
        assert_eq!(r.notes[0].act, Act::Spawn);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn warnings_become_lines_with_a_step() {
        let d = dir("warn");
        std::fs::write(d.join("seeds.json"), r#"[{"Key":"BSP_3","position":[1,2,3],"startSolid":true,"brushTraceHit":true,"hitLabel":"prop=7 models/a/tree_pine04.mdl bbox","node":null},{"Key":"BSP_4","position":[5,6,7],"node":12}]"#).unwrap();
        std::fs::write(d.join("ladders.json"), r#"[{"attached":false,"bottom":[10,20,30],"searches":[{"reason":"преграда: prop=8 models/b/deko_02.mdl bbox"}]},{"attached":true,"bottom":[0,0,0]}]"#).unwrap();
        std::fs::write(d.join("prop_fallbacks.json"), "[{\"Model\":\"models/x/oak.mdl\",\"Reason\":\"Нет MDL и PHY\"},{\"Model\":\"models/x/oak.mdl\",\"Reason\":\"Нет MDL и PHY\"},{\"Model\":\"models/x/box.mdl\",\"Reason\":\"Неподдерживаемый solid\"}]").unwrap();
        std::fs::write(d.join("warnings.json"), "[\"DEGRADED CONTENT: no loose or VPK model MDL/PHY entries were indexed\", \"Нет каталога: D:/gone\"]").unwrap();
        let f = Facts::read(&d, &[], &[]);
        let r = f.done(10, 20, 1, d.join("m.nav"), 3.0, d.clone(), true);
        assert_eq!((r.spawns, r.reached, r.whole, r.models_read), (2, 1, false, Some(false)));
        let texts: Vec<&str> = r.notes.iter().map(|n| n.text.as_str()).collect();
        assert!(texts.iter().any(|t| t.starts_with("Точка появления стоит внутри модели tree_pine04")), "{texts:?}");
        assert!(r.notes.iter().any(|n| n.act == Act::Show([1.0, 2.0, 3.0])));
        assert!(texts.iter().any(|t| t.starts_with("Модели игры не прочитаны")));
        assert!(texts.iter().any(|t| t.contains("oak") && t.contains("2 копии")), "{texts:?}");
        assert!(texts.iter().any(|t| t.contains("Лестница 1 не подключена") && t.contains("deko_02")));
        assert!(r.notes.iter().any(|n| n.act == Act::Show([10.0, 20.0, 30.0])));
        assert!(texts.iter().any(|t| t.contains("D:/gone")));
        assert!(!texts.iter().any(|t| t.contains("box")));
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_failure_says_the_sentence_not_the_stack() {
        let errs = vec![
            "System.IO.InvalidDataException: Не создано ни одной области. Укажите --seeds".to_string(),
            "   at NavGen.Program.Main(String[] args)".to_string(),
        ];
        assert!(failure(1, &errs, "").starts_with("NavGen не нашёл на карте пола"));
        assert_eq!(failure(1, &["System.Exception: плохо".into(), "   at X".into()], ""), "NavGen закончил с ошибкой (код 1): плохо");
        assert!(failure(1, &["System.ArgumentException: .NET number values such as positive and negative infinity cannot be written as valid JSON. … 'JsonSerializer' …".into()], "").starts_with("Это сбой самой программы NavGen"));
    }

    #[test]
    fn the_nav_header_holds_the_map_size() {
        let d = dir("hdr");
        let mut b = Vec::new();
        for v in [0xFEED_FACEu32, 16, 0, 71504] {
            b.extend_from_slice(&v.to_le_bytes());
        }
        std::fs::write(d.join("m.nav"), &b).unwrap();
        assert_eq!(nav_bsp_size(&d.join("m.nav")), Some(71504));
        std::fs::write(d.join("m.bsp"), vec![0u8; 71504]).unwrap();
        assert!(nav_fits(&d.join("m.nav"), &d.join("m.bsp")));
        std::fs::write(d.join("m.bsp"), vec![0u8; 71505]).unwrap();
        assert!(!nav_fits(&d.join("m.nav"), &d.join("m.bsp")));
        // the packed map is the one the game loads
        b.extend_from_slice(b"areas");
        std::fs::write(d.join("m.nav"), &b).unwrap();
        sign_for(&d.join("m.nav"), &d.join("m.bsp")).unwrap();
        assert!(nav_fits(&d.join("m.nav"), &d.join("m.bsp")));
        assert_eq!(&std::fs::read(d.join("m.nav")).unwrap()[16..], b"areas");
        let _ = std::fs::remove_dir_all(&d);
    }
}
