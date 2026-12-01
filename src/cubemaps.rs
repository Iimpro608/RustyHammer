//! Reflections («отражения»): shiny materials take their reflection from the nearest env_cubemap. vbsp only puts
//! black 32×32 placeholders in the map for every point (`materials/maps/<map>/c<x>_<y>_<z>.vtf`, and `.hdr.vtf`);
//! the pictures are taken by the game itself (`buildcubemaps`), which renders the map from each point and writes
//! them into the BSP. No compiler of tools++ does it. «Собрать отражения» starts the game windowed on the built
//! map with `-buildcubemaps`, once per light set the map has (HDR, then LDR), and takes the map back when every
//! point holds a picture.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use bevy::prelude::*;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::actions::ActionResult;
use crate::editor::Editor;

/// Shiny = its VMT reflects `env_cubemap`, following `patch` includes. Remembered per content state: another
/// project or an import can give the same name another material.
fn reflects(vfs: &crate::vfs::Vfs, mat: &str) -> bool {
    type Seen = (usize, u64, HashMap<String, bool>);
    static SEEN: Mutex<Option<Seen>> = Mutex::new(None);
    let state = (vfs as *const _ as usize, crate::content::rev());
    let key = crate::vfs::normalize(mat);
    {
        let mut g = SEEN.lock().unwrap();
        let s = g.get_or_insert_with(|| (state.0, state.1, HashMap::new()));
        if (s.0, s.1) != state {
            *s = (state.0, state.1, HashMap::new());
        }
        if let Some(v) = s.2.get(&key) {
            return *v;
        }
    }
    let read = |m: &str| vfs.read(&format!("materials/{}.vmt", m.trim_start_matches("materials/").trim_end_matches(".vmt"))).map(|b| String::from_utf8_lossy(&b).to_ascii_lowercase());
    let mut v = false;
    let mut name = key.clone();
    for _ in 0..4 {
        let Some(t) = read(&name) else { break };
        if says_env_cubemap(&t) {
            v = true;
            break;
        }
        match value_of(&t, "include").filter(|_| t.trim_start().trim_start_matches('"').starts_with("patch")) {
            Some(inc) => name = crate::vfs::normalize(&inc),
            None => break,
        }
    }
    SEEN.lock().unwrap().get_or_insert_with(|| (state.0, state.1, HashMap::new())).2.insert(key, v);
    v
}

fn value_of(t: &str, key: &str) -> Option<String> {
    let q = format!("\"{key}\"");
    let rest = &t[t.find(&q)? + q.len()..];
    let s = &rest[rest.find('"')? + 1..];
    Some(s[..s.find('"')?].to_string())
}

fn says_env_cubemap(t: &str) -> bool {
    t.lines().any(|l| {
        let l = l.trim();
        (l.starts_with("\"$envmap\"") || l.starts_with("$envmap ") || l.starts_with("$envmap\t")) && l.contains("env_cubemap")
    })
}

/// Shiny materials on the map's brushes, by short name.
pub fn shiny(vfs: &crate::vfs::Vfs, doc: &crate::doc::Doc) -> Vec<String> {
    let r = crate::content::refs(doc);
    r.materials.iter().filter(|(_, ids)| ids.iter().any(|id| doc.solid(*id).is_some())).map(|(m, _)| m.clone()).filter(|m| reflects(vfs, m)).collect()
}

pub fn points(doc: &crate::doc::Doc) -> usize {
    doc.heads().iter().filter(|(_, h)| h.class().eq_ignore_ascii_case("env_cubemap")).count()
}

/// vbsp's placeholder: every byte after the header is 0.
pub fn is_blank(vtf: &[u8]) -> bool {
    let Some(hs) = vtf.get(12..16).map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize) else { return true };
    vtf.get(hs..).unwrap_or_default().iter().all(|b| *b == 0)
}

/// The reflections in a built map: points, how many hold a picture in each light set, and whether the map has an
/// HDR set at all (then HDR players read the `.hdr.vtf` pictures).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Built {
    pub points: usize,
    pub taken: usize,
    pub taken_hdr: usize,
    pub hdr: bool,
}

impl Built {
    pub fn complete(&self) -> bool {
        self.points > 0 && self.taken == self.points && (!self.hdr || self.taken_hdr == self.points)
    }
}

/// A reflection point's picture: Some(true) for the HDR one.
fn point_file(name: &str) -> Option<bool> {
    let n = name.to_ascii_lowercase();
    let file = n.strip_prefix("materials/maps/").and_then(|r| r.rsplit('/').next())?;
    let stem = file.strip_suffix(".vtf")?;
    let (stem, hdr) = match stem.strip_suffix(".hdr") {
        Some(s) => (s, true),
        None => (stem, false),
    };
    stem.strip_prefix('c').is_some_and(|r| r.split('_').count() == 3 && r.split('_').all(|p| p.parse::<i64>().is_ok())).then_some(hdr)
}

/// Read once per file state: the readiness list asks after every edit, and a map can be tens of megabytes.
pub fn built(bsp: &Path) -> Result<Built, String> {
    static LAST: Mutex<Option<((PathBuf, std::time::SystemTime, u64), Built)>> = Mutex::new(None);
    let m = std::fs::metadata(bsp).map_err(|e| format!("{}: {e}", bsp.display()))?;
    let key = (bsp.to_path_buf(), m.modified().unwrap_or(std::time::UNIX_EPOCH), m.len());
    if let Some((k, b)) = LAST.lock().unwrap().as_ref() {
        if *k == key {
            return Ok(*b);
        }
    }
    let files = crate::content::pak::read(bsp, |n| point_file(n).is_some())?;
    // an entry that cannot be read is not counted as a picture
    let taken = |hdr: bool| files.iter().filter(|(n, d)| point_file(n) == Some(hdr) && d.as_ref().is_some_and(|d| !is_blank(d))).count();
    let b = Built { points: files.iter().filter(|(n, _)| point_file(n) == Some(false)).count(), taken: taken(false), taken_hdr: taken(true), hdr: has_hdr(bsp) };
    *LAST.lock().unwrap() = Some((key, b));
    Ok(b)
}

/// The map has HDR light (lump 53).
fn has_hdr(bsp: &Path) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut f) = std::fs::File::open(bsp) else { return false };
    let mut h = [0u8; 16];
    f.seek(SeekFrom::Start(8 + 53 * 16)).and_then(|_| f.read_exact(&mut h)).is_ok() && u32::from_le_bytes(h[4..8].try_into().unwrap()) > 0
}

// ---------------------------------------------------------------- the game run

#[derive(Clone, Debug)]
pub enum Run {
    Running { since: Instant, pass: &'static str },
    /// Reflections taken: points with a picture.
    Done(usize),
    /// What would start; nothing started.
    Dry(String),
    Failed(String),
}

#[derive(Default)]
struct State {
    /// The window is asking, for this map.
    ask: Option<PathBuf>,
    run: Option<Arc<Mutex<Run>>>,
    map: Option<PathBuf>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    f(STATE.lock().unwrap().get_or_insert_with(State::default))
}

/// The window asks about this map.
pub fn asking(map: &Path) -> bool {
    with(|s| s.ask.as_deref() == Some(map))
}

/// The last run, when it was for this map.
pub fn run_for(map: &Path) -> Option<Run> {
    with(|s| s.run.as_ref().filter(|_| s.map.as_deref() == Some(map)).map(|r| r.lock().unwrap().clone()))
}

fn running() -> bool {
    with(|s| s.run.as_ref().is_some_and(|r| matches!(*r.lock().unwrap(), Run::Running { .. })))
}

/// For the readiness list: the game is taking pictures now.
pub fn busy() -> bool {
    running()
}

/// The game's arguments: windowed, no intro, the light set, build the reflections of this map and quit.
pub fn game_args(map: &str, hdr: bool) -> Vec<String> {
    let level = if hdr { "2" } else { "0" };
    ["-windowed", "-w", "1280", "-h", "720", "-novid", "-buildcubemaps", "+mat_hdr_level", level, "+sv_cheats", "1", "+map", map].map(String::from).to_vec()
}

fn game_running() -> bool {
    Command::new("tasklist")
        .args(["/FI", "IMAGENAME eq gmod.exe", "/NH"])
        .stdin(Stdio::null())
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_ascii_lowercase().contains("gmod.exe"))
        .unwrap_or(false)
}

/// The game is done: the map it wrote into its maps folder goes back to the build folder only when every point
/// holds a picture in every light set the map has.
pub fn take_back(installed: &Path, out: &Path) -> Result<usize, String> {
    let b = built(installed)?;
    if !b.complete() {
        let taken = if b.hdr { b.taken.min(b.taken_hdr) } else { b.taken };
        return Err(format!(
            "Игра закрылась, а отражения сняты не везде: {taken} из {}. Возможно, она закрылась раньше времени. Нажмите «Собрать отражения» ещё раз и не трогайте окно игры, пока оно не закроется само.",
            b.points
        ));
    }
    crate::plainbuild::replace_with_copy(installed, out).map_err(|e| format!("Отражения сняты, но карта не легла обратно в папку сборки: {e}"))?;
    Ok(b.points)
}

/// Ten minutes a pass is far past any map: the game is stuck or was left open.
const WAIT: std::time::Duration = std::time::Duration::from_secs(600);

fn start(world: &World) -> Result<Arc<Mutex<Run>>, String> {
    let Some((_, s)) = crate::plainbuild::current(world) else { return Err("Карта не открыта.".into()) };
    let setup = s.map_err(|m| m.iter().map(|m| m.ru.clone()).collect::<Vec<_>>().join(" "))?;
    let out = setup.out.join(format!("{}.bsp", setup.name));
    if !out.is_file() {
        return Err("Сначала соберите карту: отражения снимаются в собранной карте.".into());
    }
    let gmod = setup.game.parent().map(Path::to_path_buf).ok_or("Не найдена папка игры.")?;
    // the 64-bit branch keeps it in bin/win64, the default one next to the game folder
    let exe = [gmod.join("bin").join("win64").join("gmod.exe"), gmod.join("gmod.exe"), gmod.join("hl2.exe")].into_iter().find(|p| p.is_file()).unwrap_or_else(|| gmod.join("bin").join("win64").join("gmod.exe"));
    let installed = crate::plainbuild::install_dir(&setup).join(format!("{}.bsp", setup.name));
    let passes: Vec<bool> = if has_hdr(&out) { vec![true, false] } else { vec![false] };
    let dry = std::env::var_os("WF_LAUNCH_DRY").is_some();
    // a dry run never writes into the real game: only into the checks' own maps folder
    let sandboxed = std::env::var_os("WF_INSTALL_DIR").is_some();
    if built(&out).map(|b| b.points).unwrap_or(0) == 0 {
        return Err("В собранной карте нет точек отражений. Поставьте точку и соберите карту снова.".into());
    }
    if crate::buildjob::busy() || crate::buildjob::running(world) {
        return Err("Идёт сборка. Отражения снимаются в готовой карте — дождитесь конца сборки.".into());
    }
    if !dry && game_running() {
        return Err("Garry's Mod уже запущен. Закройте игру: отражения снимаются в отдельном её запуске.".into());
    }
    if !dry && !exe.is_file() {
        return Err(format!("Не найдена игра: {}", exe.display()));
    }
    if !dry || sandboxed {
        crate::plainbuild::replace_with_copy(&out, &installed).map_err(|e| format!("Карта не легла в папку карт игры ({}): {e}", installed.display()))?;
    }
    let stamp = |p: &Path| std::fs::metadata(p).ok().map(|m| (m.modified().ok(), m.len()));
    let built_as = stamp(&out);
    let lines: Vec<String> = passes.iter().map(|h| format!("{} {}", exe.display(), game_args(&setup.name, *h).join(" "))).collect();
    if dry {
        crate::wlog!("отражения: не запускалось (проверка): {}", lines.join(" ; "));
        return Ok(Arc::new(Mutex::new(Run::Dry(lines.join("\n")))));
    }
    let run = Arc::new(Mutex::new(Run::Running { since: Instant::now(), pass: if passes[0] { "яркий свет" } else { "обычный свет" } }));
    let slot = run.clone();
    let name = setup.name.clone();
    std::thread::Builder::new()
        .name("cubemaps".into())
        .spawn(move || {
            let r = (|| -> Result<usize, String> {
                for hdr in passes {
                    *slot.lock().unwrap() = Run::Running { since: Instant::now(), pass: if hdr { "яркий свет" } else { "обычный свет" } };
                    let args = game_args(&name, hdr);
                    crate::wlog!("отражения: запускаю {} {}", exe.display(), args.join(" "));
                    // the first pass did not finish its pictures: a second game start would not help
                    if !hdr && built(&installed).is_ok_and(|b| b.hdr && b.taken_hdr < b.points) {
                        return Err("Игра закрылась раньше, чем сняла отражения. Нажмите «Собрать отражения» ещё раз и не закрывайте окно игры.".into());
                    }
                    let mut child = Command::new(&exe).args(&args).current_dir(&gmod).stdin(Stdio::null()).spawn().map_err(|e| format!("Игра не запустилась: {e}"))?;
                    let t0 = Instant::now();
                    loop {
                        match child.try_wait() {
                            Ok(Some(code)) => {
                                crate::wlog!("отражения: игра закрылась, код {code}");
                                break;
                            }
                            Ok(None) if t0.elapsed() > WAIT => {
                                let _ = child.kill();
                                return Err("Игра не закрылась за 10 минут, редактор закрыл её сам. Нажмите «Собрать отражения» ещё раз.".into());
                            }
                            Ok(None) => std::thread::sleep(std::time::Duration::from_millis(500)),
                            Err(e) => return Err(e.to_string()),
                        }
                    }
                }
                // a build while the game ran made a newer map: the old one with pictures must not replace it
                if stamp(&out) != built_as {
                    return Err("Карту пересобрали, пока игра снимала отражения. Нажмите «Собрать отражения» ещё раз.".into());
                }
                take_back(&installed, &out)
            })();
            crate::wlog!("отражения: {r:?}");
            *slot.lock().unwrap() = match r {
                Ok(n) => Run::Done(n),
                Err(e) => Run::Failed(e),
            };
        })
        .map_err(|e| e.to_string())?;
    Ok(run)
}

#[derive(Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(deny_unknown_fields)]
pub struct CubeReq {
    /// state (default), ask (the window that says what will happen), cancel, run (start the game; only while the
    /// window asks about the open map), close.
    #[serde(default)]
    pub op: Option<String>,
}

pub fn state_json(world: &World) -> Value {
    let map = world.get_resource::<Editor>().map(|e| e.doc.path.clone());
    let built = crate::plainbuild::current(world).and_then(|(_, s)| s.ok()).map(|s| s.out.join(format!("{}.bsp", s.name))).filter(|p| p.is_file()).and_then(|p| built(&p).ok());
    let run = map.as_deref().and_then(run_for).map(|r| match r {
        Run::Running { since, pass } => json!({"state": "running", "secs": since.elapsed().as_secs(), "pass": pass}),
        Run::Done(n) => json!({"state": "done", "taken": n}),
        Run::Dry(l) => json!({"state": "dry", "line": l}),
        Run::Failed(e) => json!({"state": "failed", "error": e}),
    });
    let ask = map.as_deref().is_some_and(asking);
    json!({"ask": ask, "run": run, "built": built.map(|b| json!({"points": b.points, "taken": b.taken, "taken_hdr": b.taken_hdr, "hdr": b.hdr}))})
}

pub fn op(world: &mut World, r: CubeReq) -> ActionResult {
    let map = world.get_resource::<Editor>().map(|e| e.doc.path.clone());
    match r.op.as_deref().unwrap_or("state") {
        "state" => {}
        "ask" => with(|s| s.ask = map.clone()),
        "cancel" => with(|s| s.ask = None),
        "close" => with(|s| {
            s.ask = None;
            if s.run.as_ref().is_some_and(|r| !matches!(*r.lock().unwrap(), Run::Running { .. })) {
                s.run = None;
            }
        }),
        "run" => {
            if running() {
                return Err("Отражения уже снимаются.".into());
            }
            // the game starts only from the window that said what will happen, for the map it said it about
            if map.is_none() || !asking(map.as_deref().unwrap()) {
                return Err("Сначала откройте окно «Собрать отражения» для этой карты.".into());
            }
            let run = match start(world) {
                Ok(r) => r,
                Err(e) => Arc::new(Mutex::new(Run::Failed(e))),
            };
            with(|s| {
                s.ask = None;
                s.run = Some(run);
                s.map = map;
            });
        }
        o => return Err(format!("cubemaps: unknown op {o}")),
    }
    Ok(state_json(world))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vtf(fill: &[u8]) -> Vec<u8> {
        let mut v = vec![0u8; 80];
        v[0..4].copy_from_slice(b"VTF\0");
        v[12..16].copy_from_slice(&80u32.to_le_bytes());
        v.extend(fill);
        v
    }

    #[test]
    fn placeholders_are_blank() {
        assert!(is_blank(&vtf(&[0; 64])));
        assert!(!is_blank(&vtf(&[0, 0, 9, 0])));
        assert!(!is_blank(&vtf(&[7; 64])), "one colour taken by the game is still a picture");
    }

    #[test]
    fn point_names() {
        assert_eq!(point_file("materials/maps/m/c0_0_64.vtf"), Some(false));
        assert_eq!(point_file("materials/maps/m/c-512_128_-64.vtf"), Some(false));
        assert_eq!(point_file("materials/maps/m/c0_0_64.hdr.vtf"), Some(true));
        assert_eq!(point_file("materials/maps/m/cubemapdefault.vtf"), None);
        assert_eq!(point_file("materials/maps/m/tile/floor_0_0_64.vmt"), None);
    }

    #[test]
    fn envmap_lines() {
        assert!(says_env_cubemap("\"lightmappedgeneric\"\n{\n\t\"$envmap\" \"env_cubemap\"\n}"));
        assert!(!says_env_cubemap("\"lightmappedgeneric\"\n{\n\t\"$envmap\" \"maps/x/c0_0_0\"\n}"));
        assert_eq!(value_of("\"patch\"\n{\n\t\"include\"\t\"materials/tile/a.vmt\"\n}", "include").as_deref(), Some("materials/tile/a.vmt"));
    }

    #[test]
    fn the_game_map_comes_back_only_with_every_picture() {
        let dir = std::env::temp_dir().join(format!("rh_cube_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (game, out) = (dir.join("game.bsp"), dir.join("out.bsp"));
        let mut b = vec![0u8; 1036];
        b[0..4].copy_from_slice(b"VBSP");
        std::fs::write(&game, &b).unwrap();
        std::fs::write(&out, &b).unwrap();
        let blank = vtf(&[0; 32]);
        let pic = vtf(&[3, 9, 27, 81]);
        crate::content::pak::add(&game, &[("materials/maps/m/c0_0_64.vtf".into(), blank.clone()), ("materials/maps/m/c64_0_64.vtf".into(), blank.clone())]).unwrap();
        assert!(take_back(&game, &out).is_err());
        crate::content::pak::add(&game, &[("materials/maps/m/c0_0_64.vtf".into(), pic.clone())]).unwrap();
        assert!(take_back(&game, &out).is_err(), "one of two points is not enough");
        assert_eq!(built(&out).unwrap(), Built::default());
        crate::content::pak::add(&game, &[("materials/maps/m/c64_0_64.vtf".into(), pic)]).unwrap();
        assert_eq!(take_back(&game, &out).unwrap(), 2);
        assert_eq!(built(&out).unwrap(), Built { points: 2, taken: 2, taken_hdr: 0, hdr: false });
        let _ = std::fs::remove_dir_all(dir);
    }
}
