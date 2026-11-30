//! «Собрать» for a map that is not the Widows Field working copy: vbsp, vvis and vrad run straight from here
//! with the game, content and compilers of the map's project, into the project's output folder. Nothing is put
//! into the game. Progress goes into the same job state the build window shows.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use bevy::prelude::*;
use serde_json::{Value, json};

use crate::app::project::{Located, MountKind, ProjectState};
use crate::buildjob::{BuildUi, CompileReq, Job, JobState};
use crate::editor::Editor;

/// Threads each compiler gets: the machine stays usable while it builds.
const THREADS: &str = "6";
const BELOW_NORMAL: u32 = 0x0000_4000;
const NO_WINDOW: u32 = 0x0800_0000;

/// The compiler running now, for «Отменить».
static CURRENT: AtomicU32 = AtomicU32::new(0);

/// Something the build needs and does not have, in words, and which setting finds it.
#[derive(Clone, Debug)]
pub struct Missing {
    /// game, vbsp, vvis, vrad
    pub key: &'static str,
    pub ru: String,
}

#[derive(Clone, Debug)]
pub struct Setup {
    pub game: PathBuf,
    pub tools: [PathBuf; 3],
    pub search: Vec<PathBuf>,
    /// Content that compilers cannot read (VPK and GMA mounts), named for the message.
    pub skipped: Vec<String>,
    pub out: PathBuf,
    pub name: String,
}

fn tools_pp() -> Option<PathBuf> {
    crate::app::resource_dir("../toolsplusplus/tools++_windows", "vbsp++.exe").or_else(|| crate::app::resource_dir("toolsplusplus/tools++_windows", "vbsp++.exe"))
}

/// Where a compiler is: the project's own setting, else tools++ shipped beside the editor, else the game's bin.
pub fn tool_path(l: &Located, stage: &str, gmod: Option<&Path>) -> Option<PathBuf> {
    let set = l.proj.tools.get(stage).map(|s| s.trim().to_string()).unwrap_or_default();
    if !set.is_empty() {
        return Some(l.abs(&set)).filter(|p| p.is_file());
    }
    if let Some(d) = tools_pp() {
        let p = d.join(format!("{stage}++.exe"));
        if p.is_file() {
            return Some(tidy(p));
        }
    }
    gmod.map(|g| g.join("bin").join(format!("{stage}.exe"))).filter(|p| p.is_file()).map(tidy)
}

fn stage_word(s: &str) -> &'static str {
    match s {
        "vbsp" => "геометрии (vbsp)",
        "vvis" => "видимости (vvis)",
        _ => "света (vrad)",
    }
}

/// Where the compiled map goes: WF_OUT_DIR/<map> in test runs, else the project's output, else `out` beside the map.
pub fn out_dir(l: &Located, map: &Path) -> PathBuf {
    let name = map.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "map".into());
    match std::env::var_os("WF_OUT_DIR") {
        Some(o) => PathBuf::from(o).join(&name),
        None if !l.proj.output.trim().is_empty() => l.abs(&l.proj.output),
        None => map.parent().map(|d| d.join("out")).unwrap_or_else(|| PathBuf::from("out")),
    }
}

fn tidy(p: PathBuf) -> PathBuf {
    p.canonicalize().map(|c| PathBuf::from(c.to_string_lossy().trim_start_matches(r"\\?\").to_string())).unwrap_or(p)
}

/// What a build of this map would use, or what is missing.
pub fn setup(l: &Located, map: &Path) -> Result<Setup, Vec<Missing>> {
    let mut miss = Vec::new();
    let gmod = l.game_dir();
    let game = gmod.as_ref().map(|g| g.join("garrysmod")).filter(|g| g.join("gameinfo.txt").is_file());
    if game.is_none() {
        miss.push(Missing {
            key: "game",
            ru: match &gmod {
                Some(_) => "В указанной папке нет Garry's Mod (нет garrysmod/gameinfo.txt). Укажите папку игры.".into(),
                None => "Не найдена папка Garry's Mod: ни в настройках проекта, ни в библиотеках Steam. Укажите её.".into(),
            },
        });
    }
    let mut tools: Vec<PathBuf> = Vec::new();
    for stage in ["vbsp", "vvis", "vrad"] {
        match tool_path(l, stage, gmod.as_deref()) {
            Some(p) => tools.push(p),
            None => {
                let set = l.proj.tools.get(stage).map(|s| s.trim().to_string()).unwrap_or_default();
                miss.push(Missing {
                    key: match stage {
                        "vbsp" => "vbsp",
                        "vvis" => "vvis",
                        _ => "vrad",
                    },
                    ru: if set.is_empty() {
                        format!("Не найдена программа сборки {}: её нет ни рядом с редактором, ни в папке игры. Укажите файл {stage}.exe.", stage_word(stage))
                    } else {
                        format!("Программа сборки {} не найдена там, где указано в проекте. Укажите файл заново.", stage_word(stage))
                    },
                });
            }
        }
    }
    let mut search = Vec::new();
    let mut skipped = Vec::new();
    // the project's own resources come first, as in the editor
    let own = l.content_dir();
    if own.is_dir() {
        search.push(own);
    }
    for m in l.proj.mounts.iter().filter(|m| m.on) {
        let p = l.abs(&m.path);
        match m.kind {
            MountKind::Folder => search.push(p),
            MountKind::MountCfg => {
                if !p.is_file() {
                    miss.push(Missing { key: "mount", ru: "Не найден mount.cfg проекта: без него сборка не увидит модели и текстуры.".into() });
                }
                search.extend(crate::vfs::read_mount_cfg(&p));
            }
            MountKind::Addons => {
                if let Ok(rd) = std::fs::read_dir(&p) {
                    search.extend(rd.flatten().map(|e| e.path()).filter(|d| d.is_dir()));
                }
            }
            MountKind::Vpk | MountKind::Gma => skipped.push(p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()),
        }
    }
    if !miss.is_empty() {
        return Err(miss);
    }
    let name = map.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "map".into());
    let out = out_dir(l, map);
    let [a, b, c]: [PathBuf; 3] = tools.try_into().map_err(|_| Vec::new())?;
    Ok(Setup { game: game.unwrap(), tools: [a, b, c], search, skipped, out, name })
}

/// The open map's project and what a build would use.
pub fn current(world: &World) -> Option<(Located, Result<Setup, Vec<Missing>>)> {
    let l = world.get_resource::<ProjectState>()?.get()?;
    let map = world.get_resource::<Editor>()?.doc.path.clone();
    let s = setup(&l, &map);
    Some((l, s))
}

fn args(setup: &Setup, stage: usize, mode: &str, base: &Path) -> Vec<String> {
    let exe = &setup.tools[stage];
    let pp = exe.file_name().is_some_and(|n| n.to_string_lossy().contains("++"));
    let mut a = vec!["-threads".to_string(), THREADS.into(), "-game".into(), setup.game.display().to_string()];
    if pp && !setup.search.is_empty() {
        a.push("-insert_search_path".into());
        a.push(setup.search.iter().map(|p| p.display().to_string()).collect::<Vec<_>>().join(","));
    }
    match (stage, mode) {
        (1, "draft") => a.push("-fast".into()),
        (2, "draft") => a.extend(["-ldr", "-fast", "-bounce", "2", "-noextra", "-fastambient"].map(String::from)),
        (2, _) => a.extend(["-both", "-final", "-smooth", "45"].map(String::from)),
        _ => {}
    }
    if stage == 2 && pp {
        a.push("-noskyboxrecurse".into());
    }
    a.push(base.display().to_string());
    a
}

/// vbsp alone on `vmf`, the BSP and vbsp.log beside it: for check builds that only need the geometry lumps.
pub fn vbsp_only(setup: &Setup, vmf: &Path) -> Result<(i32, Vec<String>), String> {
    let base = vmf.with_extension("");
    let st = Arc::new(Mutex::new(JobState::default()));
    let log = vmf.parent().map(|d| d.join("vbsp.log")).unwrap_or_else(|| PathBuf::from("vbsp.log"));
    run(&st, "vbsp", &setup.tools[0], &args(setup, 0, "draft", &base), &log)
}

fn fatal(line: &str) -> bool {
    let l = line.to_ascii_lowercase();
    (l.contains("leaked") || l.contains("error") || l.contains("exceeded")) && !l.contains("warning") && !l.contains("culling")
}

/// Runs one compiler, its log beside the map, progress from its 0...1...2 dots.
fn run(st: &Arc<Mutex<JobState>>, stage: &str, exe: &Path, args: &[String], log: &Path) -> Result<(i32, Vec<String>), String> {
    let mut c = Command::new(exe);
    c.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    if let Some(d) = exe.parent() {
        c.current_dir(d);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(NO_WINDOW | BELOW_NORMAL);
    }
    let mut child = c.spawn().map_err(|e| format!("{}: {e}", exe.display()))?;
    CURRENT.store(child.id(), Ordering::Relaxed);
    let mut out = child.stdout.take().unwrap();
    let mut file = std::fs::File::create(log).map_err(|e| format!("{}: {e}", log.display()))?;
    let (mut line, mut lines, mut buf) = (String::new(), Vec::new(), [0u8; 4096]);
    loop {
        let n = out.read(&mut buf).unwrap_or(0);
        if n == 0 {
            break;
        }
        let _ = std::io::Write::write_all(&mut file, &buf[..n]);
        for &b in &buf[..n] {
            if b == b'\n' || b == b'\r' {
                if !line.trim().is_empty() {
                    lines.push(std::mem::take(&mut line).trim().to_string());
                    st.lock().unwrap().lines.push(lines.last().unwrap().clone());
                }
                line.clear();
                continue;
            }
            line.push(b as char);
            if b == b'.' && line.ends_with("...") {
                let body = line.trim_end_matches('.');
                let digits: String = body.chars().rev().take_while(|c| c.is_ascii_digit()).collect::<Vec<_>>().into_iter().rev().collect();
                if let Ok(k) = digits.parse::<u32>() {
                    let step = body[..body.len() - digits.len()].split("...").next().unwrap_or("").trim().trim_end_matches(':').to_string();
                    st.lock().unwrap().step.insert(stage.into(), (step, (k * 10).min(100)));
                }
            }
        }
    }
    let code = child.wait().map(|s| s.code().unwrap_or(-1)).unwrap_or(-1);
    CURRENT.store(0, Ordering::Relaxed);
    if !line.trim().is_empty() {
        lines.push(line.trim().to_string());
    }
    Ok((code, lines))
}

fn explain(stage: &str, lines: &[String], base: &Path) -> Value {
    let first = lines.iter().find(|l| fatal(l)).cloned().unwrap_or_default();
    let mut e = json!({"stage": stage, "line": first});
    if lines.iter().any(|l| l.to_ascii_lowercase().contains("leaked")) {
        e["ru"] = json!("Карта не замкнута: из неё есть дыра наружу, в пустоту. Дорожка утечки ведёт к дыре — закройте её брашем или небом.");
        if let Ok(t) = std::fs::read_to_string(base.with_extension("lin")) {
            let pts: Vec<Vec<f64>> = t.lines().map(|l| l.split_whitespace().take(3).filter_map(|x| x.parse().ok()).collect::<Vec<f64>>()).filter(|p| p.len() == 3).collect();
            if let Some(h) = pts.get(1).or(pts.first()) {
                e["hole"] = json!(h);
            }
        }
    } else if first.contains("material") || first.contains("Material") {
        e["ru"] = json!(format!("Нет материала: {first}"));
    } else if !first.is_empty() {
        e["ru"] = json!(format!("{stage} остановился с ошибкой."));
    } else {
        e["ru"] = json!(format!("{stage} завершился с ошибкой — подробности в журнале."));
    }
    e
}

/// Starts the build; the build window follows the returned job.
pub fn start(world: &mut World, req: &CompileReq) -> Result<Value, String> {
    let mode = req.mode.clone().unwrap_or_else(|| "draft".into());
    if mode == "area" {
        return Err("«Область» собирается только у рабочей копии Вдовьего поля; соберите черновик всей карты".into());
    }
    if req.install == Some(true) {
        return Err("эта карта не кладётся в игру из редактора: готовый файл лежит в папке сборки".into());
    }
    let Some((_, s)) = current(world) else { return Err("the map is not loaded".into()) };
    let setup = s.map_err(|m| m.iter().map(|m| m.ru.clone()).collect::<Vec<_>>().join(" "))?;
    std::fs::create_dir_all(&setup.out).map_err(|e| format!("не создать папку сборки {}: {e}", setup.out.display()))?;
    let base = setup.out.join(&setup.name);
    let text = world.resource::<Editor>().doc.render();
    std::fs::write(base.with_extension("vmf"), text).map_err(|e| format!("{}: {e}", base.display()))?;
    let _ = std::fs::remove_file(base.with_extension("bsp"));
    let _ = std::fs::remove_file(base.with_extension("lin"));
    let own = crate::content::pack_files(world);
    let state = Arc::new(Mutex::new(JobState::default()));
    {
        let mut s = state.lock().unwrap();
        s.stages = vec!["vbsp".into(), "vvis".into(), "vrad".into()];
        s.why = format!("в папку {}", setup.out.display());
        if !setup.skipped.is_empty() {
            s.lines.push(format!("сборка не читает VPK и GMA из проекта: {}", setup.skipped.join(", ")));
        }
    }
    let st = state.clone();
    let m = mode.clone();
    std::thread::Builder::new()
        .name("plain-build".into())
        .spawn(move || {
            let t0 = Instant::now();
            for (k, stage) in ["vbsp", "vvis", "vrad"].iter().enumerate() {
                if st.lock().unwrap().cancelled {
                    st.lock().unwrap().exit = Some(-1);
                    return;
                }
                {
                    let mut s = st.lock().unwrap();
                    s.current = Some(stage.to_string());
                    s.stage_started = Some(Instant::now());
                }
                let t = Instant::now();
                let a = args(&setup, k, &m, &base);
                st.lock().unwrap().lines.push(format!("{} {}", setup.tools[k].display(), a.join(" ")));
                let r = run(&st, stage, &setup.tools[k], &a, &setup.out.join(format!("{stage}.log")));
                let mut s = st.lock().unwrap();
                match r {
                    Err(e) => {
                        s.error = Some(json!({"stage": stage, "ru": format!("Не запустилась программа сборки: {e}"), "line": e}));
                        s.exit = Some(1);
                        return;
                    }
                    Ok((code, lines)) => {
                        if s.cancelled {
                            s.exit = Some(-1);
                            return;
                        }
                        // the compilers exit non-zero on a real error; «Error! … Deleted.» and plane culling go on.
                        // A leak still writes a map, without visibility.
                        let bad = lines.iter().any(|l| l.to_ascii_lowercase().contains("leaked"));
                        if code != 0 || bad || (k == 0 && !base.with_extension("bsp").is_file()) {
                            s.error = Some(explain(stage, &lines, &base));
                            s.exit = Some(if code == 0 { 1 } else { code });
                            return;
                        }
                        s.done.insert(stage.to_string(), (t.elapsed().as_secs_f64() * 10.0).round() / 10.0);
                    }
                }
            }
            let bsp = base.with_extension("bsp");
            if !own.is_empty() {
                let files: Result<Vec<(String, Vec<u8>)>, String> = own.iter().map(|(rel, p)| std::fs::read(p).map(|b| (rel.clone(), b)).map_err(|e| format!("{}: {e}", p.display()))).collect();
                let r = files.and_then(|f| crate::content::pak::add(&bsp, &f));
                let mut s = st.lock().unwrap();
                match r {
                    Ok(bytes) => {
                        s.lines.push(format!("в карту упакованы свои ресурсы: {} файлов, {}", own.len(), crate::content::mb(bytes)));
                        s.pak = Some(json!({"own_files": own.len(), "own_bytes": bytes}));
                    }
                    Err(e) => {
                        s.error = Some(json!({"stage": "pack", "ru": format!("Свои ресурсы не упаковались в карту: {e}"), "line": e}));
                        s.exit = Some(1);
                        return;
                    }
                }
            }
            let mb = std::fs::metadata(&bsp).map(|m| m.len() as f64 / 1e6).unwrap_or(0.0);
            let mut s = st.lock().unwrap();
            save_times(&setup.out, &m, &s.done);
            s.finished = Some(json!({"ev": "finished", "mode": m, "out": bsp.display().to_string(), "map": setup.name, "installed": null, "mb": (mb * 10.0).round() / 10.0, "sec": t0.elapsed().as_secs()}));
            s.exit = Some(0);
        })
        .map_err(|e| e.to_string())?;
    let mut b = world.resource_mut::<BuildUi>();
    b.job = Some(Job { mode: mode.clone(), pid: 0, started: Instant::now(), launch: false, launched: None, state });
    b.dialog = false;
    b.show_job = true;
    Ok(json!({"started": true, "mode": mode, "plain": true, "install": false}))
}

/// Seconds of each stage of the last good build per mode, beside the map's output.
const TIMES: &str = ".plaintimes.json";

fn save_times(out: &Path, mode: &str, done: &std::collections::HashMap<String, f64>) {
    let p = out.join(TIMES);
    let mut all: serde_json::Map<String, Value> = std::fs::read_to_string(&p).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    all.insert(mode.to_string(), json!(done));
    let _ = std::fs::write(&p, Value::Object(all).to_string());
}

/// Seconds the modes would take: this map's last builds when there were any, else a guess by its size.
pub fn plan(world: &World) -> Value {
    let n = world.get_resource::<crate::brushes::Brushes>().map_or(0, |b| b.info.len()) as f64;
    let guess = |mode: &str| -> serde_json::Map<String, Value> {
        let (b, v, r) = if mode == "full" { (4.0 + n * 0.02, 4.0 + n * 0.05, 12.0 + n * 0.03) } else { (2.0 + n * 0.01, 1.0 + n * 0.002, 3.0 + n * 0.008) };
        [("vbsp", b), ("vvis", v), ("vrad", r)].into_iter().map(|(k, x)| (k.to_string(), json!((x * 10.0_f64).round() / 10.0))).collect()
    };
    let cur = current(world);
    let seen: serde_json::Map<String, Value> =
        cur.as_ref().and_then(|(_, s)| s.as_ref().ok()).and_then(|s| std::fs::read_to_string(s.out.join(TIMES)).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let missing = cur.and_then(|(_, s)| s.err()).map(|m| m.into_iter().map(|m| m.ru).collect::<Vec<_>>());
    let mode = |m: &str, why: &str| {
        let (est, measured) = match seen.get(m).and_then(|v| v.as_object()).filter(|o| o.len() == 3) {
            Some(o) => (o.clone(), true),
            None => (guess(m), false),
        };
        let total: f64 = est.values().filter_map(|v| v.as_f64()).sum();
        json!({"why": why, "stages": ["vbsp", "vvis", "vrad"], "estimate": est, "measured": measured, "total": total.round()})
    };
    json!({
        "plain": true,
        "draft": mode("draft", "вся карта, быстрый свет"),
        "full": mode("full", "вся карта, полный свет"),
        "missing": missing,
    })
}

/// What «Настройки сборки» shows, for the control port.
pub fn settings_json(world: &World) -> Value {
    let open = crate::ui::buildset::is_open();
    let Some((l, s)) = current(world) else { return json!({"open": open, "map": null}) };
    let gmod = l.game_dir();
    let tools: serde_json::Map<String, Value> = ["vbsp", "vvis", "vrad"].iter().map(|k| (k.to_string(), json!(tool_path(&l, k, gmod.as_deref()).map(|p| p.display().to_string())))).collect();
    match s {
        Ok(s) => json!({"open": open, "ok": true, "game": s.game.display().to_string(), "tools": tools, "search": s.search, "skipped": s.skipped, "out": s.out.display().to_string(), "missing": []}),
        Err(m) => json!({"open": open, "ok": false, "game": gmod.map(|g| g.display().to_string()), "tools": tools,
                         "missing": m.iter().map(|m| json!({"key": m.key, "ru": m.ru})).collect::<Vec<_>>()}),
    }
}

/// Stops the compiler of a plain build.
pub fn cancel() {
    let pid = CURRENT.load(Ordering::Relaxed);
    if pid != 0 {
        let mut c = Command::new("taskkill");
        c.args(["/PID", &pid.to_string(), "/T", "/F"]).stdout(Stdio::null()).stderr(Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            c.creation_flags(NO_WINDOW);
        }
        let _ = c.status();
    }
}
