//! Reflections («отражения»): shiny materials take their reflection from the nearest env_cubemap. vbsp only puts
//! black 32×32 placeholders in the map for every point (`materials/maps/<map>/c<x>_<y>_<z>.vtf`); the pictures are
//! taken by the game itself (`buildcubemaps`), which renders the map from each point and writes them into the BSP.
//! No compiler of tools++ does it. «Собрать отражения» starts the game windowed on the built map with
//! `-buildcubemaps`, waits for it to close and takes the map back.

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

/// Shiny = its VMT reflects `env_cubemap`, following one `patch` include.
fn reflects(vfs: &crate::vfs::Vfs, mat: &str) -> bool {
    static SEEN: Mutex<Option<HashMap<String, bool>>> = Mutex::new(None);
    let key = crate::vfs::normalize(mat);
    if let Some(v) = SEEN.lock().unwrap().get_or_insert_with(HashMap::new).get(&key) {
        return *v;
    }
    let read = |m: &str| vfs.read(&format!("materials/{}.vmt", m.trim_start_matches("materials/").trim_end_matches(".vmt"))).map(|b| String::from_utf8_lossy(&b).to_ascii_lowercase());
    let mut v = false;
    if let Some(t) = read(&key) {
        v = says_env_cubemap(&t);
        if !v && t.trim_start().trim_start_matches('"').starts_with("patch") {
            if let Some(inc) = value_of(&t, "include") {
                v = read(&inc).is_some_and(|t| says_env_cubemap(&t));
            }
        }
    }
    SEEN.lock().unwrap().get_or_insert_with(HashMap::new).insert(key, v);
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

/// vbsp's placeholders hold one byte value; a picture the game took does not.
pub fn is_blank(vtf: &[u8]) -> bool {
    let Some(hs) = vtf.get(12..16).map(|b| u32::from_le_bytes(b.try_into().unwrap()) as usize) else { return true };
    let body = vtf.get(hs..).unwrap_or_default();
    body.first().is_none_or(|f| body.iter().all(|b| b == f))
}

/// The reflections in a built map: points, and how many of them hold a picture.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Built {
    pub points: usize,
    pub taken: usize,
}

fn is_point(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    let Some(file) = n.strip_prefix("materials/maps/").and_then(|r| r.rsplit('/').next()) else { return false };
    let Some(stem) = file.strip_suffix(".vtf") else { return false };
    if stem.ends_with(".hdr") {
        return false;
    }
    stem.strip_prefix('c').is_some_and(|r| r.split('_').count() == 3 && r.split('_').all(|p| p.parse::<i64>().is_ok()))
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
    let files = crate::content::pak::read(bsp, is_point)?;
    let b = Built { points: files.len(), taken: files.iter().filter(|(_, b)| !is_blank(b)).count() };
    *LAST.lock().unwrap() = Some((key, b));
    Ok(b)
}

// ---------------------------------------------------------------- the game run

#[derive(Clone, Debug)]
pub enum Run {
    Running { since: Instant },
    /// Reflections taken: points with a picture.
    Done(usize),
    /// What would start; nothing started.
    Dry(String),
    Failed(String),
}

#[derive(Default)]
struct State {
    ask: bool,
    run: Option<Arc<Mutex<Run>>>,
    map: Option<PathBuf>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    f(STATE.lock().unwrap().get_or_insert_with(State::default))
}

pub fn asking() -> bool {
    with(|s| s.ask)
}

pub fn run_state() -> Option<Run> {
    with(|s| s.run.as_ref().map(|r| r.lock().unwrap().clone()))
}

/// The game's arguments: windowed, no intro, build the reflections of this map and quit.
pub fn game_args(map: &str) -> Vec<String> {
    ["-windowed", "-w", "1280", "-h", "720", "-novid", "-buildcubemaps", "+sv_cheats", "1", "+map", map].map(String::from).to_vec()
}

fn game_running() -> bool {
    Command::new("tasklist")
        .args(["/FI", "IMAGENAME eq gmod.exe", "/NH"])
        .stdin(Stdio::null())
        .output()
        .map(|o| String::from_utf8_lossy(&o.stdout).to_ascii_lowercase().contains("gmod.exe"))
        .unwrap_or(false)
}

/// The game is done: the map it wrote into its maps folder goes back to the build folder when it holds pictures.
pub fn take_back(installed: &Path, out: &Path) -> Result<usize, String> {
    let b = built(installed)?;
    if b.taken == 0 {
        return Err("Игра закрылась, но отражений в карте нет. Возможно, она закрылась раньше времени. Попробуйте ещё раз и не трогайте окно игры, пока оно само не закроется.".into());
    }
    crate::plainbuild::replace_with_copy(installed, out).map_err(|e| format!("Отражения сняты, но карта не легла обратно в папку сборки: {e}"))?;
    Ok(b.taken)
}

/// Ten minutes is far past any map: the game is stuck or was left open.
const WAIT: std::time::Duration = std::time::Duration::from_secs(600);

fn start(world: &World) -> Result<Arc<Mutex<Run>>, String> {
    let Some((_, s)) = crate::plainbuild::current(world) else { return Err("Карта не открыта.".into()) };
    let setup = s.map_err(|m| m.iter().map(|m| m.ru.clone()).collect::<Vec<_>>().join(" "))?;
    let out = setup.out.join(format!("{}.bsp", setup.name));
    if !out.is_file() {
        return Err("Сначала соберите карту: отражения снимаются в собранной карте.".into());
    }
    let gmod = setup.game.parent().map(Path::to_path_buf).ok_or("Не найдена папка игры.")?;
    let exe = gmod.join("bin/win64/gmod.exe");
    let installed = crate::plainbuild::install_dir(&setup).join(format!("{}.bsp", setup.name));
    let args = game_args(&setup.name);
    let dry = std::env::var_os("WF_LAUNCH_DRY").is_some();
    // a dry run never writes into the real game: only into the checks' own maps folder
    let sandboxed = std::env::var_os("WF_INSTALL_DIR").is_some();
    if !dry && game_running() {
        return Err("Garry's Mod уже запущен. Закройте игру: отражения снимаются в отдельном её запуске.".into());
    }
    if !dry && !exe.is_file() {
        return Err(format!("Не найдена игра: {}", exe.display()));
    }
    if !dry || sandboxed {
        crate::plainbuild::replace_with_copy(&out, &installed).map_err(|e| format!("Карта не легла в папку карт игры ({}): {e}", installed.display()))?;
    }
    let line = format!("{} {}", exe.display(), args.join(" "));
    if dry {
        crate::wlog!("отражения: не запускалось (проверка): {line}");
        return Ok(Arc::new(Mutex::new(Run::Dry(line))));
    }
    crate::wlog!("отражения: запускаю {line}");
    let mut child = Command::new(&exe).args(&args).current_dir(&gmod).stdin(Stdio::null()).spawn().map_err(|e| format!("Игра не запустилась: {e}"))?;
    let run = Arc::new(Mutex::new(Run::Running { since: Instant::now() }));
    let slot = run.clone();
    std::thread::Builder::new()
        .name("cubemaps".into())
        .spawn(move || {
            let t0 = Instant::now();
            let r = loop {
                match child.try_wait() {
                    Ok(Some(_)) => break take_back(&installed, &out),
                    Ok(None) if t0.elapsed() > WAIT => break Err("Игра не закрылась за 10 минут. Закройте её сами; если отражения успели сняться, нажмите «Собрать отражения» ещё раз позже.".into()),
                    Ok(None) => std::thread::sleep(std::time::Duration::from_millis(500)),
                    Err(e) => break Err(e.to_string()),
                }
            };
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
    /// state (default), ask (the window that says what will happen), cancel, run (start the game), close.
    #[serde(default)]
    pub op: Option<String>,
}

pub fn state_json(world: &World) -> Value {
    let map = world.get_resource::<Editor>().map(|e| e.doc.path.clone());
    let built = crate::plainbuild::current(world).and_then(|(_, s)| s.ok()).map(|s| s.out.join(format!("{}.bsp", s.name))).filter(|p| p.is_file()).and_then(|p| built(&p).ok());
    let run = run_state().filter(|_| with(|s| s.map == map)).map(|r| match r {
        Run::Running { since } => json!({"state": "running", "secs": since.elapsed().as_secs()}),
        Run::Done(n) => json!({"state": "done", "taken": n}),
        Run::Dry(l) => json!({"state": "dry", "line": l}),
        Run::Failed(e) => json!({"state": "failed", "error": e}),
    });
    json!({"ask": asking(), "run": run, "built": built.map(|b| json!({"points": b.points, "taken": b.taken}))})
}

pub fn op(world: &mut World, r: CubeReq) -> ActionResult {
    match r.op.as_deref().unwrap_or("state") {
        "state" => {}
        "ask" => with(|s| s.ask = true),
        "cancel" => with(|s| s.ask = false),
        "close" => with(|s| {
            s.ask = false;
            if s.run.as_ref().is_some_and(|r| !matches!(*r.lock().unwrap(), Run::Running { .. })) {
                s.run = None;
            }
        }),
        "run" => {
            if with(|s| s.run.as_ref().is_some_and(|r| matches!(*r.lock().unwrap(), Run::Running { .. }))) {
                return Err("Отражения уже снимаются.".into());
            }
            let map = world.get_resource::<Editor>().map(|e| e.doc.path.clone());
            let run = match start(world) {
                Ok(r) => r,
                Err(e) => Arc::new(Mutex::new(Run::Failed(e))),
            };
            with(|s| {
                s.ask = false;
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
    }

    #[test]
    fn point_names() {
        assert!(is_point("materials/maps/m/c0_0_64.vtf"));
        assert!(is_point("materials/maps/m/c-512_128_-64.vtf"));
        assert!(!is_point("materials/maps/m/c0_0_64.hdr.vtf"));
        assert!(!is_point("materials/maps/m/cubemapdefault.vtf"));
        assert!(!is_point("materials/maps/m/tile/floor_0_0_64.vmt"));
    }

    #[test]
    fn envmap_lines() {
        assert!(says_env_cubemap("\"lightmappedgeneric\"\n{\n\t\"$envmap\" \"env_cubemap\"\n}"));
        assert!(!says_env_cubemap("\"lightmappedgeneric\"\n{\n\t\"$envmap\" \"maps/x/c0_0_0\"\n}"));
        assert_eq!(value_of("\"patch\"\n{\n\t\"include\"\t\"materials/tile/a.vmt\"\n}", "include").as_deref(), Some("materials/tile/a.vmt"));
    }

    #[test]
    fn the_game_map_comes_back_only_with_pictures() {
        let dir = std::env::temp_dir().join(format!("rh_cube_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (game, out) = (dir.join("game.bsp"), dir.join("out.bsp"));
        let mut b = vec![0u8; 1036];
        b[0..4].copy_from_slice(b"VBSP");
        std::fs::write(&game, &b).unwrap();
        std::fs::write(&out, &b).unwrap();
        crate::content::pak::add(&game, &[("materials/maps/m/c0_0_64.vtf".into(), vtf(&[0; 32]))]).unwrap();
        assert!(take_back(&game, &out).is_err());
        assert_eq!(built(&out).unwrap(), Built::default());
        crate::content::pak::add(&game, &[("materials/maps/m/c0_0_64.vtf".into(), vtf(&[3, 9, 27, 81]))]).unwrap();
        assert_eq!(take_back(&game, &out).unwrap(), 1);
        assert_eq!(built(&out).unwrap(), Built { points: 1, taken: 1 });
        let _ = std::fs::remove_dir_all(dir);
    }
}
