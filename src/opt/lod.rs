//! «Сделать LOD»: lower levels of detail for a static model that has none. scripts/lod_make.py simplifies it and
//! compiles a copy under a new name; «Поставить на карту» puts that copy into the project's resources and switches
//! the map's copies to it in one undo step. The source model and the game folder are never written.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bevy::prelude::*;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::editor::{self, Editor};

/// A unit is 1.905 cm.
pub const METRES_PER_UNIT: f64 = 0.019_05;
/// Smallest model the button is offered for; the script refuses below it too.
pub const MIN_TRIS: usize = 300;
/// Longest the script may run before it is stopped.
const TIMEOUT: Duration = Duration::from_secs(300);

#[derive(Clone, Debug, Deserialize)]
pub struct Level {
    pub tris: usize,
    /// $lod value of the switch to this level.
    #[serde(default)]
    pub switch: Option<f64>,
    /// Distance of the switch on a 1920×1080 screen, units.
    #[serde(default)]
    pub units: Option<f64>,
    /// Size of the model on screen at that distance, px.
    #[serde(default)]
    pub px: Option<f64>,
    pub close: PathBuf,
    /// The level before and this one side by side, at their size on screen at the switch.
    #[serde(default)]
    pub at: Option<PathBuf>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Made {
    pub model: String,
    pub mdl: PathBuf,
    pub src_tris: usize,
    pub size: f64,
    pub levels: Vec<Level>,
    pub bytes: u64,
}

type Slot = Arc<Mutex<Option<Result<Made, String>>>>;

pub struct Lod {
    /// The model the copies use now.
    pub src: String,
    pub job: Option<Slot>,
    started: Option<Instant>,
    pub made: Option<Result<Made, String>>,
}

impl Lod {
    pub fn new(src: &str) -> Self {
        Self { src: src.to_string(), job: None, started: None, made: None }
    }

    pub fn running(&self) -> Option<f32> {
        self.job.as_ref().and(self.started).map(|t| t.elapsed().as_secs_f32())
    }

    pub fn json(&self) -> Value {
        let made = match &self.made {
            Some(Ok(m)) => json!({
                "model": m.model, "src_tris": m.src_tris, "size": m.size, "bytes": m.bytes,
                "levels": m.levels.iter().map(|l| json!({"tris": l.tris, "switch": l.switch, "units": l.units, "px": l.px, "close": l.close, "at": l.at})).collect::<Vec<_>>(),
            }),
            Some(Err(e)) => json!({"error": e}),
            None => Value::Null,
        };
        json!({"src": self.src, "running": self.running(), "made": made})
    }
}

/// The new model's path: in the project's own folder, a name nothing in the game or the project has yet.
pub fn free_name(vfs: &crate::vfs::Vfs, root: &Path, own: &str, src: &str) -> String {
    let stem = src.rsplit('/').next().unwrap_or(src).trim_end_matches(".mdl");
    let base = format!("models/{own}/lod/{stem}");
    let mut name = format!("{base}.mdl");
    let mut k = 2;
    while vfs.exists(&name) || root.join(&name).exists() {
        name = format!("{base}_{k}.mdl");
        k += 1;
    }
    name
}

fn find_uv() -> Option<PathBuf> {
    let exe = if cfg!(windows) { "uv.exe" } else { "uv" };
    let mut c: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).map(|d| d.join(exe)).collect()).unwrap_or_default();
    if let Some(h) = std::env::var_os("USERPROFILE").or_else(|| std::env::var_os("HOME")).map(PathBuf::from) {
        c.push(h.join("AppData/Local/Microsoft/WinGet/Links").join(exe));
        c.push(h.join(".local/bin").join(exe));
        c.push(h.join(".cargo/bin").join(exe));
    }
    c.into_iter().find(|p| p.is_file())
}

#[cfg(windows)]
fn quiet(c: &mut Command) {
    use std::os::windows::process::CommandExt;
    c.creation_flags(0x0800_0000 | crate::bg::BELOW_NORMAL_PRIORITY_CLASS);
}
#[cfg(not(windows))]
fn quiet(_: &mut Command) {}

/// Copies the source model out of the game's files and starts the script on a worker thread.
pub fn start(world: &mut World, l: &mut Lod) -> Result<(), String> {
    let vfs = world.get_resource::<crate::assets::Lib>().map(|x| x.vfs.clone()).ok_or("карта ещё не открыта")?;
    let (root, own) = {
        let s = crate::content::shared();
        (s.root.clone().ok_or("у карты нет своей папки ресурсов (проекта) — новой модели некуда лечь")?, s.own.clone())
    };
    let script = crate::app::resource_dir("scripts", "lod_make.py").map(|d| d.join("lod_make.py")).ok_or("рядом с программой нет scripts/lod_make.py")?;
    let uv = find_uv().ok_or("не найден uv (запускает Python с numpy и meshoptimizer) — установите его: winget install astral-sh.uv")?;
    let gmod = world.resource::<crate::AppPaths>().0.gmod.clone();
    let model = free_name(&vfs, &root, &own, &l.src);
    let stem = l.src.rsplit('/').next().unwrap_or(&l.src).trim_end_matches(".mdl").to_string();
    let work = std::env::temp_dir().join("rusty-hammer-lod").join(&stem);
    let _ = std::fs::remove_dir_all(&work);
    let src_dir = work.join("src");
    std::fs::create_dir_all(&src_dir).map_err(|e| format!("{}: {e}", src_dir.display()))?;
    let base = l.src.trim_end_matches(".mdl");
    for (ext, need) in [("mdl", true), ("vvd", true), ("dx90.vtx", true), ("dx80.vtx", false), ("sw.vtx", false), ("phy", false)] {
        match vfs.read(&format!("{base}.{ext}")) {
            Some(b) => std::fs::write(src_dir.join(format!("{stem}.{ext}")), b).map_err(|e| e.to_string())?,
            None if need => return Err(format!("у модели нет файла .{ext}")),
            None => {}
        }
    }
    let out = work.join("result.json");
    let mut c = Command::new(uv);
    c.args(["run", "--no-project", "--with", "numpy", "--with", "scipy", "--with", "pillow", "python", "-I"])
        .arg(&script)
        .arg("--src")
        .arg(src_dir.join(format!("{stem}.mdl")))
        .args(["--model", &model])
        .arg("--work")
        .arg(&work)
        .arg("--gmod")
        .arg(&gmod)
        .arg("--out")
        .arg(&out)
        .env("PYTHONIOENCODING", "utf-8")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    quiet(&mut c);
    let mut child = c.spawn().map_err(|e| format!("uv: {e}"))?;
    crate::wlog!("LOD: {} → {model}, pid {}", l.src, child.id());
    let slot: Slot = Arc::new(Mutex::new(None));
    let s2 = slot.clone();
    crate::bg::spawn(move || {
        let t0 = Instant::now();
        let mut err = String::new();
        if let Some(mut e) = child.stderr.take() {
            // drained on its own thread so a chatty run cannot block on a full pipe
            let h = std::thread::spawn(move || {
                let mut s = String::new();
                let _ = std::io::Read::read_to_string(&mut e, &mut s);
                s
            });
            loop {
                match child.try_wait() {
                    Ok(Some(_)) => break,
                    Ok(None) if t0.elapsed() > TIMEOUT => {
                        let _ = child.kill();
                        let _ = child.wait();
                        *s2.lock().unwrap() = Some(Err(format!("упрощение не уложилось в {} с и остановлено", TIMEOUT.as_secs())));
                        return;
                    }
                    Ok(None) => std::thread::sleep(Duration::from_millis(100)),
                    Err(e) => {
                        err = e.to_string();
                        break;
                    }
                }
            }
            err += &h.join().unwrap_or_default();
        }
        let r = std::fs::read_to_string(&out).map_err(|_| last_line(&err)).and_then(|t| {
            let v: Value = serde_json::from_str(&t).map_err(|e| e.to_string())?;
            if v["ok"].as_bool() == Some(true) {
                serde_json::from_value::<Made>(v).map_err(|e| e.to_string())
            } else {
                Err(v["error"].as_str().unwrap_or("неизвестная ошибка").to_string())
            }
        });
        *s2.lock().unwrap() = Some(r);
    });
    l.job = Some(slot);
    l.started = Some(Instant::now());
    l.made = None;
    Ok(())
}

fn last_line(s: &str) -> String {
    let l = s.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("скрипт не ответил").trim();
    format!("упрощение не запустилось: {l}")
}

/// Picks up a finished run.
pub fn poll(l: &mut Lod) {
    let Some(slot) = l.job.clone() else { return };
    let Some(r) = slot.lock().unwrap().take() else { return };
    match &r {
        Ok(m) => crate::wlog!("LOD: {} готова, {} уровня, {:?} треуг. за {:.1} с", m.model, m.levels.len(), m.levels.iter().map(|x| x.tris).collect::<Vec<_>>(), l.running().unwrap_or(0.0)),
        Err(e) => crate::wlog!("LOD: {} не сделан: {e}", l.src),
    }
    l.job = None;
    l.made = Some(r);
}

/// The made model goes into the project's resources, the copies switch to it in one undo step.
pub fn apply(world: &mut World, l: &Lod) -> Result<usize, String> {
    let Some(Ok(m)) = &l.made else { return Err("сначала соберите LOD".into()) };
    let r = crate::content::import(world, vec![m.mdl.clone()])?;
    let added: Vec<String> = serde_json::from_value(r["added"].clone()).unwrap_or_default();
    if !added.iter().any(|a| *a == m.model) {
        let why = r["refused"].get(0).and_then(|x| x.get(1)).and_then(Value::as_str).unwrap_or("ресурсы не приняли файл").to_string();
        return Err(why);
    }
    let ed = world.resource::<Editor>();
    let list: Vec<(u64, Option<crate::doc::Ent>)> = ed
        .doc
        .points()
        .filter(|(_, e)| e.get("model").is_some_and(|v| v.to_ascii_lowercase().replace('\\', "/") == l.src))
        .map(|(id, e)| {
            let mut n = e.clone();
            n.set("model", m.model.clone());
            (id, Some(n))
        })
        .collect();
    let n = list.len();
    if n == 0 {
        return Err("на карте больше нет копий этой модели".into());
    }
    editor::apply_mixed(world, "Сделать LOD", list, Vec::new())?;
    Ok(n)
}

/// Metres for a distance in units, rounded the way a person says it.
pub fn metres(units: f64) -> String {
    let m = units * METRES_PER_UNIT;
    if m < 10.0 { format!("{:.1}", m).replace('.', ",") } else { format!("{}", m.round()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn metres_read_naturally() {
        assert_eq!(metres(404.0), "7,7");
        assert_eq!(metres(2021.0), "39");
    }

    #[test]
    fn made_reads_the_script_answer() {
        let t = r#"{"ok": true, "model": "models/rh_x/lod/a.mdl", "mdl": "C:/w/a.mdl", "files": [], "src_tris": 484, "size": 129, "bytes": 1,
            "levels": [{"tris": 484, "close": "c0.png"}, {"tris": 299, "switch": 43.0, "units": 404, "px": 300, "close": "c1.png", "at": "a1.png"}], "checks": {}}"#;
        let m: Made = serde_json::from_str(t).unwrap();
        assert_eq!(m.levels.len(), 2);
        assert_eq!(m.levels[1].units, Some(404.0));
        assert!(m.levels[0].at.is_none());
    }
}
