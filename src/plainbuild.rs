//! «Собрать» for a map that is not the Widows Field working copy: vbsp, vvis and vrad run straight from here
//! with the game, content and compilers of the map's project, into the project's output folder. Nothing is put
//! into the game. Progress goes into the same job state the build window shows.

use std::collections::BTreeSet;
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

#[path = "plainbuild_scale.rs"]
mod scale;

/// Threads each compiler gets: the machine stays usable while it builds.
const THREADS: &str = "6";
const BELOW_NORMAL: u32 = 0x0000_4000;
const IDLE: u32 = 0x0000_0040;

/// «Щадящий режим»: idle priority and a quarter of the cores, so the game and the editor keep theirs.
fn gentle_threads() -> String {
    let n = std::thread::available_parallelism().map_or(8, |n| n.get());
    (n / 4).max(2).to_string()
}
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
    /// The key for «Сделать деталью» in the active key table, for the build's advice; empty when unbound.
    pub tie_key: String,
    /// The stand-in game folder the game's own compilers get instead of `game` (see `gameview`).
    pub view: Option<PathBuf>,
    /// The map has the editor's roofs and is small enough to light them without -fast (`ATTICS_MAX`).
    pub attics: bool,
    /// The staged VMF has at least one `prop_static` with a valid non-unit `uniformscale`.
    pub scaled_static_props: bool,
    /// The work folder through an ASCII path, when its own is not one (see `mapname`).
    pub ascii: Option<Arc<crate::mapname::Alias>>,
}

/// A part of the editor's roofs in the map's text, however its key and value are spaced.
fn has_roof_part(text: &str) -> bool {
    text.match_indices("\"rh_part\"").any(|(i, k)| text[i + k.len()..].trim_start_matches([' ', '\t']).starts_with("\"roof"))
}

const STOCK_STATIC_PROP_SCALE_WARN: &str = "В карте есть статические модели (prop_static) с изменённым масштабом, но стандартный vbsp не сохраняет их размер — в игре они будут в масштабе 100 %. Укажите vbsp++ в «Настройки сборки».";
const UNSUPPORTED_STATIC_PROP_FORMAT_ERR: &str = "Программа сборки геометрии не поддерживает флаг -staticpropformat 11, который нужен для сохранения масштаба статических моделей (prop_static). Укажите актуальный vbsp++ в «Настройки сборки» или верните статическим моделям масштаб 100 %.";

/// Valid `uniformscale` value that differs from 1.0 (matches `editor::ent_scale` validity).
fn is_scaled_static_value(raw: &str) -> bool {
    raw.trim().parse::<f32>().ok().is_some_and(|v| v.is_finite() && v > 0.0 && (v - 1.0).abs() > 1e-4)
}

/// True when the staged VMF contains at least one `prop_static` with a valid non-unit `uniformscale`.
fn has_scaled_static_prop(vmf: &str) -> bool {
    let b = vmf.as_bytes();
    let mut i = 0usize;
    let mut depth = 0usize;
    let mut in_entity = false;
    let mut pending_word: Option<&str> = None;
    let mut pending_key: Option<&str> = None;
    let mut is_static = false;
    let mut scale: Option<&str> = None;

    while i < b.len() {
        match b[i] {
            b' ' | b'\t' => i += 1,
            b'\r' | b'\n' => {
                pending_key = None;
                i += 1;
            }
            b'/' if b.get(i + 1) == Some(&b'/') => {
                i += 2;
                while i < b.len() && b[i] != b'\n' {
                    i += 1;
                }
            }
            b'"' => {
                let start = i + 1;
                i += 1;
                while i < b.len() && b[i] != b'"' && b[i] != b'\n' && b[i] != b'\r' {
                    i += 1;
                }
                let val = &vmf[start..i];
                if i < b.len() && b[i] == b'"' {
                    i += 1;
                }
                if depth == 0 {
                    pending_word = Some(val);
                } else if depth == 1 && in_entity {
                    if let Some(k) = pending_key.take() {
                        if k.eq_ignore_ascii_case("classname") {
                            is_static = val.eq_ignore_ascii_case("prop_static");
                        } else if k.eq_ignore_ascii_case("uniformscale") {
                            scale = Some(val);
                        }
                    } else {
                        pending_key = Some(val);
                    }
                }
            }
            b'{' => {
                if depth == 0 {
                    in_entity = pending_word.take().is_some_and(|w| w.eq_ignore_ascii_case("entity"));
                    is_static = false;
                    scale = None;
                    pending_key = None;
                } else if depth == 1 {
                    pending_key = None;
                }
                depth += 1;
                i += 1;
            }
            b'}' => {
                if depth == 1 {
                    if in_entity && is_static && scale.is_some_and(is_scaled_static_value) {
                        return true;
                    }
                    in_entity = false;
                    is_static = false;
                    scale = None;
                    pending_key = None;
                    pending_word = None;
                }
                depth = depth.saturating_sub(1);
                i += 1;
            }
            _ => {
                let start = i;
                while i < b.len() && !matches!(b[i], b' ' | b'\t' | b'\r' | b'\n' | b'{' | b'}' | b'"') {
                    if b[i] == b'/' && b.get(i + 1) == Some(&b'/') {
                        break;
                    }
                    i += 1;
                }
                let word = &vmf[start..i];
                if depth == 0 {
                    pending_word = Some(word);
                } else if depth == 1 && in_entity {
                    pending_key = None;
                }
            }
        }
    }
    false
}

/// True when a compiler output line specifically rejects `-staticpropformat`.
fn is_static_prop_format_error(line: &str) -> bool {
    let l = line.to_ascii_lowercase();
    (l.contains("staticpropformat") || l.contains("static prop format"))
        && (l.contains("unknown")
            || l.contains("unrecognized")
            || l.contains("invalid")
            || l.contains("unsupported")
            || l.contains("error")
            || l.contains("bad")
            || l.contains("not supported")
            || l.contains("must be")
            || l.contains("expected")
            || l.contains("usage")
            || l.contains("failed"))
}

/// True when a compiler output line reports an unknown/invalid command-line option or usage text.
fn is_cli_option_error(line: &str) -> bool {
    let l = line.to_ascii_lowercase();
    l.contains("unknown option") || l.contains("unrecognized option") || l.contains("invalid option") || l.contains("unknown command line") || l.contains("usage:")
}

/// When a `vbsp++` build requested static prop format 11, verify the compiled `sprp` lump did not silently
/// fall back to an older unscaled format.
fn check_static_prop_format(bsp: &Path) -> Option<String> {
    let parsed = crate::bsp::Bsp::read(bsp).ok()?;
    let props = parsed.static_props()?;
    if props.count > 0 && (props.version < 11 || (props.version == 11 && props.stride < 80)) {
        return Some(format!(
            "Программа сборки геометрии не сохранила масштаб статических моделей (prop_static): записан формат версии {} вместо 11. Укажите актуальный vbsp++ в «Настройки сборки» или верните статическим моделям масштаб 100 %.",
            props.version
        ));
    }
    None
}

/// Generated active material-slot bundle metadata captured before `preflight_scaled_static_props`
/// so post-mutation BSP static-prop counts and final pak checks cover only the actual generated
/// slot models and companion files of this build.
#[derive(Clone, Debug, Default)]
struct SlotExpectations {
    /// Normalized `models/rh_slots/...mdl` paths actually generated in this build.
    models: BTreeSet<String>,
    /// Normalized relative paths of all generated slot files (models + companion materials).
    pak_entries: Vec<String>,
}

impl SlotExpectations {
    fn from_files(files: &[(String, Vec<u8>)]) -> Self {
        let mut models = BTreeSet::new();
        let mut pak_entries = Vec::with_capacity(files.len());
        let mut seen = BTreeSet::new();
        for (rel, _) in files {
            let norm = crate::vfs::normalize(rel);
            if norm.ends_with(".mdl") {
                models.insert(norm.clone());
            }
            if seen.insert(norm.clone()) {
                pak_entries.push(norm);
            }
        }
        Self { models, pak_entries }
    }

    fn is_empty(&self) -> bool {
        self.models.is_empty() && self.pak_entries.is_empty()
    }
}

/// After all staged VMF mutations (`slots::retarget`, `prepare`/`cut_area`, and
/// `scale::preflight_scaled_static_props`), merges expected BSP `prop_static` counts for still-active
/// generated slot aliases and generated slot pak paths into `expected`.
fn merge_slot_expectations(
    staged_vmf: &Path,
    slot_expect: &SlotExpectations,
    packed_extra: &[(String, Vec<u8>)],
    expected: &mut scale::ScaledExpectations,
) -> Result<(), String> {
    if slot_expect.is_empty() {
        return Ok(());
    }
    let mut staged_counts: std::collections::BTreeMap<String, usize> =
        std::collections::BTreeMap::new();
    if !slot_expect.models.is_empty() {
        let text = std::fs::read_to_string(staged_vmf)
            .map_err(|e| format!("{}: {e}", staged_vmf.display()))?;
        let doc = crate::doc::Doc::from_text(staged_vmf.to_path_buf(), text)
            .map_err(|e| format!("{}: {e}", staged_vmf.display()))?;
        for (_, ent) in doc.points() {
            if !ent
                .get("classname")
                .is_some_and(|c| c.eq_ignore_ascii_case("prop_static"))
            {
                continue;
            }
            if let Some(raw_model) = ent.get("model") {
                let norm = crate::vfs::normalize(raw_model.trim());
                if slot_expect.models.contains(&norm) {
                    *staged_counts.entry(norm).or_insert(0) += 1;
                }
            }
        }
    }
    let staged_stems: BTreeSet<String> = staged_counts
        .keys()
        .map(|m| m.trim_end_matches(".mdl").to_string())
        .collect();
    for (model, count) in staged_counts {
        if count > 0 {
            expected.models.insert(model, count);
        }
    }
    let packed_keys: BTreeSet<String> = packed_extra
        .iter()
        .map(|(rel, _)| crate::vfs::normalize(rel))
        .collect();
    let mut seen_pak: BTreeSet<String> = expected
        .pak_entries
        .iter()
        .map(|p| crate::vfs::normalize(p))
        .collect();
    for rel in &slot_expect.pak_entries {
        let include = packed_keys.contains(rel)
            || rel.starts_with("materials/")
            || staged_stems
                .iter()
                .any(|stem| rel.strip_prefix(stem.as_str()).is_some_and(|rest| rest.starts_with('.')));
        if include && seen_pak.insert(rel.clone()) {
            expected.pak_entries.push(rel.clone());
        }
    }
    Ok(())
}

/// When preflight generated scaled static prop variants or active material-slot aliases, verify VBSP
/// wrote every expected model path and instance count into the compiled BSP's `sprp` lump. Does
/// nothing when `expected_models` is empty.
fn check_scaled_static_props(
    bsp: &Path,
    expected_models: &std::collections::BTreeMap<String, usize>,
) -> Option<String> {
    if expected_models.is_empty() {
        return None;
    }
    let parsed = match crate::bsp::Bsp::read(bsp) {
        Ok(b) => b,
        Err(e) => {
            return Some(format!(
                "Не удалось проверить подготовленные статические модели (prop_static) после сборки геометрии ({e}). Соберите карту снова или откройте журнал сборки (vbsp.log)."
            ));
        }
    };
    let Some(props) = parsed.static_props() else {
        return Some(
            "Программа сборки геометрии не записала статические модели (prop_static) в карту: подготовленные модели потеряны. Откройте журнал сборки (vbsp.log) и соберите карту снова."
                .to_string(),
        );
    };
    let mut actual: std::collections::BTreeMap<String, usize> = std::collections::BTreeMap::new();
    for (name, &count) in props.names.iter().zip(&props.per_model) {
        *actual.entry(crate::vfs::normalize(name)).or_default() += count;
    }
    for (model, &want) in expected_models {
        let key = crate::vfs::normalize(model);
        let got = actual.get(&key).copied().unwrap_or(0);
        if got != want {
            let kind = if key.starts_with("models/rh_slots/") {
                "модель с заменёнными материалами"
            } else {
                "сгенерированную масштабированную модель"
            };
            return Some(format!(
                "Программа сборки геометрии не сохранила {kind} «{key}»: ожидалось {want}, в карте оказалось {got}. Откройте журнал сборки (vbsp.log) и соберите карту снова."
            ));
        }
    }
    None
}

/// After all packing completes, verify every expected generated scaled companion or material-slot
/// file is present in the compiled BSP's pak lump (read-only). Does nothing when `expected_entries`
/// is empty.
fn check_scaled_pak_entries(bsp: &Path, expected_entries: &[String]) -> Option<String> {
    if expected_entries.is_empty() {
        return None;
    }
    let names = match crate::content::pak::list(bsp) {
        Ok(n) => n,
        Err(e) => {
            return Some(format!(
                "Не удалось проверить упакованные файлы подготовленных моделей в карте ({e}). Соберите карту снова."
            ));
        }
    };
    let packed: BTreeSet<String> = names.into_iter().map(|n| crate::vfs::normalize(&n)).collect();
    let mut missing: Vec<String> = Vec::new();
    for entry in expected_entries {
        let key = crate::vfs::normalize(entry);
        if !packed.contains(&key) && !missing.contains(&key) {
            missing.push(key);
        }
    }
    if let Some(first) = missing.first() {
        let more = missing.len().saturating_sub(1);
        let kind = if first.starts_with("models/rh_slots/") || first.starts_with("materials/models/rh_slots/") {
            "модели с заменёнными материалами"
        } else {
            "масштабированной модели"
        };
        return Some(if more == 0 {
            format!("В упаковке карты не хватает файла {kind} «{first}». Соберите карту снова.")
        } else {
            format!("В упаковке карты не хватает файла {kind} «{first}» и ещё {more}. Соберите карту снова.")
        });
    }
    None
}

/// Brushes up to which a quick build with the editor's roofs lights without -fast. That costs vrad some 2.3 times
/// its -fast time (gm_bigcity, 7300 brushes: 100 s with -fast, 234 s so); here a minute at most.
const ATTICS_MAX: usize = 2000;

/// tools++ folder: WF_TOOLSPP when set (the checks; "none" builds with the game's own), else shipped beside the editor.
fn tools_pp() -> Option<PathBuf> {
    if std::env::var_os("WF_TOOLSPP").is_some_and(|v| v == "none") {
        return None;
    }
    if let Some(d) = std::env::var_os("WF_TOOLSPP").map(PathBuf::from).filter(|d| d.join("vbsp++.exe").is_file()) {
        return Some(d);
    }
    crate::app::resource_dir("../toolsplusplus/tools++_windows", "vbsp++.exe").or_else(|| crate::app::resource_dir("toolsplusplus/tools++_windows", "vbsp++.exe"))
}

/// Where a compiler is: the project's own setting, else tools++ beside the editor, else the game's own (they
/// refuse several stock GMod skies, so tools++ goes first when it is there).
pub fn tool_path(l: &Located, stage: &str) -> Option<PathBuf> {
    let set = l.proj.tools.get(stage).map(|s| s.trim().to_string()).unwrap_or_default();
    if !set.is_empty() {
        return Some(l.abs(&set)).filter(|p| p.is_file());
    }
    tools_pp().map(|d| d.join(format!("{stage}++.exe"))).filter(|p| p.is_file()).or_else(|| game_tool(l, stage)).map(tidy)
}

/// Source SDK installs whose compilers take a GMod map when Garry's Mod's own bin lacks them.
const SDK_DIRS: [&str; 2] = ["Source SDK Base 2013 Multiplayer", "Source SDK Base 2013 Singleplayer"];

/// `<stage>.exe` from the found game's bin, else from a Source SDK in the same Steam libraries.
fn game_tool(l: &Located, stage: &str) -> Option<PathBuf> {
    let exe = format!("{stage}.exe");
    let mut c = Vec::new();
    let game = l.game_dir();
    if let Some(g) = &game {
        c.push(g.join("bin").join(&exe));
    }
    let mut common: Vec<PathBuf> = crate::app::project::steam_libraries().into_iter().map(|lib| lib.join("steamapps/common")).collect();
    // the game may sit in a library Steam does not list (copied by hand, or a project's own setting)
    if let Some(parent) = game.as_ref().and_then(|g| g.parent()) {
        common.insert(0, parent.to_path_buf());
    }
    for d in &common {
        for sdk in SDK_DIRS {
            c.push(d.join(sdk).join("bin").join(&exe));
        }
    }
    c.into_iter().find(|p| p.is_file())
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
    let p = match std::env::var_os("WF_OUT_DIR") {
        Some(o) => PathBuf::from(o).join(&name),
        None if !l.proj.output.trim().is_empty() => l.abs(&l.proj.output),
        None => map.parent().map(|d| d.join("out")).unwrap_or_else(|| PathBuf::from("out")),
    };
    std::path::absolute(&p).unwrap_or(p)
}

/// A path's parts, absolute and lower case, `.` and `..` resolved without touching the disk.
fn parts(p: &Path) -> Vec<String> {
    let a = std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
    let mut v: Vec<String> = Vec::new();
    for c in a.components() {
        match c {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                v.pop();
            }
            c => v.push(c.as_os_str().to_string_lossy().trim_end_matches(['\\', '/']).to_lowercase()),
        }
    }
    v
}

/// `a` is `b` or somewhere under it.
fn within(a: &Path, b: &Path) -> bool {
    let (a, b) = (parts(a), parts(b));
    a.len() >= b.len() && a[..b.len()] == b[..]
}

/// Why this project's output folder cannot take a build of `map`: it is the map's folder or above it, or the
/// map's own resources. The compilers write files named after the map there, and an «Область» build writes a
/// cut-down copy of the map.
pub fn output_refused(l: &Located, map: &Path) -> Option<String> {
    let out = out_dir(l, map);
    let folder = map.parent().unwrap_or(Path::new("."));
    if within(folder, &out) {
        return Some(
            "Папка сборки — это папка карты или папка над ней: сборка писала бы свои файлы рядом с файлом карты. Укажите в «Настройки сборки» отдельную папку, например «out» внутри папки карты."
                .to_string(),
        );
    }
    let content = l.content_dir();
    if within(&out, &content) || within(&content, &out) {
        return Some("Папка сборки совпадает с папкой своих ресурсов карты. Укажите в «Настройки сборки» отдельную папку, например «out» внутри папки карты.".to_string());
    }
    None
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
                Some(_) => "В выбранной папке нет Garry's Mod. Нажмите «Найти…» в строке Garry's Mod в «Настройки сборки» и выберите папку GarrysMod — обычно Steam\\steamapps\\common\\GarrysMod.".into(),
                None => "Garry's Mod не нашёлся сам. Нажмите «Найти…» в строке Garry's Mod в «Настройки сборки» и выберите папку GarrysMod — обычно Steam\\steamapps\\common\\GarrysMod.".into(),
            },
        });
    }
    let mut tools: Vec<PathBuf> = Vec::new();
    let unset = |stage: &str| l.proj.tools.get(stage).is_none_or(|s| s.trim().is_empty());
    let found: Vec<Option<PathBuf>> = ["vbsp", "vvis", "vrad"].iter().map(|s| tool_path(l, s)).collect();
    // nothing anywhere: one plain sentence instead of three about each program
    let none = found.iter().all(|f| f.is_none()) && ["vbsp", "vvis", "vrad"].iter().all(|s| unset(s));
    if none {
        miss.push(Missing {
            key: "tools",
            ru: "Не найдены программы сборки карты (vbsp, vvis, vrad). Редактор берёт их из папки bin игры Garry's Mod — проверьте, что игра установлена через Steam и найдена в строке «Garry's Mod». Либо нажмите «Найти…» в строках «Геометрия», «Видимость» и «Свет» и выберите vbsp.exe, vvis.exe и vrad.exe."
                .into(),
        });
    }
    for (stage, f) in ["vbsp", "vvis", "vrad"].into_iter().zip(found) {
        match f {
            Some(p) => tools.push(p),
            None if none => {}
            None => {
                let set = l.proj.tools.get(stage).map(|s| s.trim().to_string()).unwrap_or_default();
                miss.push(Missing {
                    key: match stage {
                        "vbsp" => "vbsp",
                        "vvis" => "vvis",
                        _ => "vrad",
                    },
                    ru: if set.is_empty() {
                        format!(
                            "Не найдена программа сборки {}: ни рядом с редактором, ни в папке bin игры нет {stage}.exe. Нажмите «Найти…» в этой строке и выберите {stage}.exe.",
                            stage_word(stage)
                        )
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
    // then the library's enabled packs, in the order the editor reads them
    search.extend(crate::content::library::mounted().into_iter().map(|(_, _, dir)| dir));
    // the compilers see what the editor shows: the launch mount.cfg stands in for the project's, or adds its folders
    let content = crate::app::project::content(l);
    let cli_mount = crate::app::project::cli().0.clone();
    // garrysmod/ and its addon folders the compilers find through gameinfo.txt
    let game_dir = l.game_dir();
    search.extend(content.borrowed.iter().filter(|p| game_dir.as_ref().is_none_or(|g| !p.starts_with(g))).cloned());
    for m in l.proj.mounts.iter().filter(|m| m.on) {
        let p = l.abs(&m.path);
        match m.kind {
            MountKind::Folder => search.push(p),
            MountKind::MountCfg => {
                let p = cli_mount.clone().unwrap_or(p);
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
    if let Some(why) = output_refused(l, map) {
        miss.push(Missing { key: "output", ru: why });
    }
    if !miss.is_empty() {
        return Err(miss);
    }
    let name = crate::mapname::of(map);
    let out = out_dir(l, map);
    let [a, b, c]: [PathBuf; 3] = tools.try_into().map_err(|_| Vec::new())?;
    Ok(Setup { game: game.unwrap(), tools: [a, b, c], search, skipped, out, name, tie_key: String::new(), view: None, attics: false, scaled_static_props: false, ascii: None })
}

/// The open map's project and what a build would use.
pub fn current(world: &World) -> Option<(Located, Result<Setup, Vec<Missing>>)> {
    let l = world.get_resource::<ProjectState>()?.get()?;
    let map = world.get_resource::<Editor>()?.doc.path.clone();
    let s = setup(&l, &map);
    Some((l, s))
}

fn is_pp(exe: &Path) -> bool {
    exe.file_name().is_some_and(|n| n.to_string_lossy().contains("++"))
}

fn args(setup: &Setup, stage: usize, mode: &str, base: &Path, gentle: bool) -> Vec<String> {
    let pp = is_pp(&setup.tools[stage]);
    let threads = if gentle { gentle_threads() } else { THREADS.into() };
    let to = |p: &Path| setup.ascii.as_ref().map_or_else(|| p.to_path_buf(), |a| a.map(p)).display().to_string();
    let game = if pp { &setup.game } else { setup.view.as_ref().unwrap_or(&setup.game) };
    let mut a = vec!["-threads".to_string(), threads, "-game".into(), to(game)];
    if pp && !setup.search.is_empty() {
        a.push("-insert_search_path".into());
        a.push(setup.search.iter().map(|p| to(p)).collect::<Vec<_>>().join(","));
    }
    if stage == 0 && pp && setup.scaled_static_props {
        a.push("-staticpropformat".into());
        a.push("11".into());
    }
    match (stage, mode) {
        (1, "draft" | "area") => a.push("-fast".into()),
        // no -noextra: Garry's Mod's own vrad without supersampling leaves the last luxel row and column of every
        // displacement black, a dark grid along the ground squares in the game
        (2, "draft" | "area") if !setup.attics => a.extend(["-ldr", "-fast", "-bounce", "2", "-fastambient"].map(String::from)),
        // no -fast under the editor's roofs: -fast lights the luxel row past a face's edge where it stands, and there
        // that row is out over the slope: a closed attic came out lit along every gable and eave. Patches up to 32
        // where light is even buy back most of the time (a village of 25 roofed houses: 4 s with -fast, 5-6 s so,
        // 10 s with the default patches). -chop stays fine: at 16 the inner corner of an L-shaped room took light.
        (2, "draft" | "area") => a.extend(["-ldr", "-bounce", "2", "-fastambient", "-chop", "4", "-maxchop", "32"].map(String::from)),
        (2, _) => a.extend(["-both", "-final", "-smooth", "45"].map(String::from)),
        _ => {}
    }
    // without it vrad marks every static prop "no per-vertex lighting" and the game lights each from one point:
    // a boat half under a pier came out black beside planks in the lamplight. vrad++ bakes it on the video card
    // in no time (89 props: under 0.1 s); the game's own vrad does it on the processor, so only in a full build
    if stage == 2 && (pp || !matches!(mode, "draft" | "area")) {
        a.push("-StaticPropLighting".into());
    }
    if stage == 2 && pp {
        a.push("-noskyboxrecurse".into());
    }
    a.push(to(base));
    a
}

/// The work folder through an ASCII path when its own has other letters: vbsp++ does not open the map there.
fn reach(setup: &mut Setup, work: &Path) -> Result<(), String> {
    if crate::mapname::compiler_safe(work) {
        return Ok(());
    }
    let a = crate::mapname::Alias::of(work).map_err(|e| crate::mapname::alias_failed(&setup.out, &e))?;
    setup.ascii = Some(Arc::new(a));
    Ok(())
}

/// vbsp alone on `vmf`, the BSP and vbsp.log beside it: for check builds that only need the geometry lumps.
pub fn vbsp_only(setup: &Setup, vmf: &Path) -> Result<(i32, Vec<String>), String> {
    let mut setup = setup.clone();
    let text = std::fs::read_to_string(vmf).map_err(|e| format!("{}: {e}", vmf.display()))?;
    setup.scaled_static_props = has_scaled_static_prop(&text);
    let base = vmf.with_extension("");
    if let Some(d) = vmf.parent() {
        reach(&mut setup, d)?;
    }
    let st = Arc::new(Mutex::new(JobState::default()));
    let log = vmf.parent().map(|d| d.join("vbsp.log")).unwrap_or_else(|| PathBuf::from("vbsp.log"));
    let requested_v11 = setup.scaled_static_props && is_pp(&setup.tools[0]);
    let (code, lines) = run(&st, "vbsp", &setup.tools[0], &args(&setup, 0, "draft", &base, false), &log, false)?;
    if requested_v11 {
        let bsp = base.with_extension("bsp");
        let leaked = says_leaked(&lines);
        if (code != 0 || !bsp.is_file()) && !leaked {
            let e = explain_with_format("vbsp", &lines, &base, &setup.tie_key, true);
            if e["ru"].as_str() == Some(UNSUPPORTED_STATIC_PROP_FORMAT_ERR) {
                return Err(UNSUPPORTED_STATIC_PROP_FORMAT_ERR.to_string());
            }
        } else if code == 0 && !leaked && bsp.is_file() {
            if let Some(ru) = check_static_prop_format(&bsp) {
                return Err(ru);
            }
        }
    }
    Ok((code, lines))
}

/// What vbsp alone said about a copy of the map: whether it is sealed.
#[derive(Clone, Debug)]
pub struct HoleTest {
    pub leak: bool,
    pub portal: bool,
    /// The areaportal brush that touches only one area, by its id in the file.
    pub portal_brush: Option<u64>,
    /// Areaportal brushes that touch only one area: they hide nothing.
    pub lonely_portals: Vec<u64>,
    /// The thing the trail starts at: plain name and class.
    pub thing: Option<(String, String)>,
    pub trail: Option<crate::leak::Trail>,
    /// vbsp failed for another reason: its first fatal line in words.
    pub error: Option<String>,
    pub secs: f64,
}

pub type HoleSlot = Arc<Mutex<Option<Result<HoleTest, String>>>>;

static HOLE_STOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Stops a running hole test: its vbsp is killed and the test ends with «остановлено».
pub fn stop_hole_test() {
    HOLE_STOP.store(true, std::sync::atomic::Ordering::SeqCst);
}

/// vbsp of a hole test that runs longer than this is stuck.
const HOLE_WAIT: std::time::Duration = std::time::Duration::from_secs(300);

/// vbsp on a copy of the open map, in its own work folder that is removed after, for «Проверить карту».
/// Neither the output folder nor the last build is touched.
pub fn hole_test(world: &World) -> Result<HoleSlot, String> {
    let Some((_, s)) = current(world) else { return Err("карта не открыта".into()) };
    let mut setup = s.map_err(|m| m.iter().map(|m| m.ru.clone()).collect::<Vec<_>>().join(" "))?;
    let source = world.resource::<Editor>().doc.path.clone();
    let text = world.resource::<Editor>().doc.render();
    let sky_room = crate::sky3d::room_box(world);
    let work = new_work(&setup.out, &setup.game)?;
    reach(&mut setup, &work)?;
    let slot: HoleSlot = Arc::new(Mutex::new(None));
    let out = slot.clone();
    HOLE_STOP.store(false, std::sync::atomic::Ordering::SeqCst);
    std::thread::Builder::new()
        .name("hole-test".into())
        .spawn(move || {
            let t0 = Instant::now();
            let r = (|| -> Result<HoleTest, String> {
                let text = stage_still_props(&source, crate::shape::strip_records(&text))?;
                let (text, _) = seal_under(&source, text)?;
                setup.scaled_static_props = has_scaled_static_prop(&text);
                let requested_v11 = setup.scaled_static_props && is_pp(&setup.tools[0]);
                let base = work.join(&setup.name);
                std::fs::write(base.with_extension("vmf"), &text).map_err(|e| format!("{}: {e}", base.display()))?;
                let log = work.join("vbsp.log");
                let file = std::fs::File::create(&log).map_err(|e| format!("{}: {e}", log.display()))?;
                let mut c = Command::new(&setup.tools[0]);
                c.args(args(&setup, 0, "draft", &base, false)).stdin(Stdio::null()).stdout(file).stderr(Stdio::null());
                if let Some(d) = setup.tools[0].parent() {
                    c.current_dir(d);
                }
                #[cfg(windows)]
                {
                    use std::os::windows::process::CommandExt;
                    c.creation_flags(NO_WINDOW | BELOW_NORMAL);
                }
                let mut child = c.spawn().map_err(|e| format!("{}: {e}", setup.tools[0].display()))?;
                let code = loop {
                    if let Some(s) = child.try_wait().map_err(|e| e.to_string())? {
                        break s.code().unwrap_or(-1);
                    }
                    let stop = HOLE_STOP.load(std::sync::atomic::Ordering::SeqCst);
                    if stop || t0.elapsed() > HOLE_WAIT {
                        let _ = child.kill();
                        let _ = child.wait();
                        return Err(if stop { "проверка остановлена".into() } else { "сборка копии не закончилась за 5 минут".into() });
                    }
                    std::thread::sleep(std::time::Duration::from_millis(100));
                };
                let said = String::from_utf8_lossy(&std::fs::read(&log).unwrap_or_default()).into_owned();
                let lines: Vec<String> = said.lines().map(|l| l.trim().to_string()).filter(|l| !l.is_empty()).collect();
                let leak = says_leaked(&lines);
                let e = explain_with_format("vbsp", &lines, &base, &setup.tie_key, requested_v11);
                let portal = e["portal"].as_bool().unwrap_or(false);
                let trail = if leak {
                    let lin = std::fs::read_to_string(base.with_extension("lin")).ok();
                    lin.and_then(|l| {
                        crate::leak::trail_vmf(&l, &text, sky_room).map(|(pts, hole, bounds)| crate::leak::Trail { pts, hole, map: source.clone(), portal, shown: false, bounds })
                    })
                } else {
                    None
                };
                let bsp = base.with_extension("bsp");
                let error = if !leak && (code != 0 || !bsp.is_file()) {
                    Some(e["ru"].as_str().unwrap_or("").to_string())
                } else if !leak && requested_v11 && bsp.is_file() {
                    check_static_prop_format(&bsp)
                } else {
                    None
                };
                Ok(HoleTest {
                    leak,
                    portal,
                    portal_brush: e["brush"].as_u64(),
                    lonely_portals: lines.iter().filter(|l| l.contains("doesn't touch two areas")).filter_map(|l| l.split("Brush ").nth(1)?.split(':').next()?.trim().parse().ok()).collect(),
                    thing: e["thing"].as_str().map(|t| (t.to_string(), e["thing_class"].as_str().unwrap_or("").to_string())),
                    trail,
                    error,
                    secs: t0.elapsed().as_secs_f64(),
                })
            })();
            drop(work);
            *out.lock().unwrap() = Some(r);
        })
        .map_err(|e| e.to_string())?;
    Ok(slot)
}

/// Lines vbsp stops on without the word «error» in them.
const STOPS: [&str; 9] = ["no such file or directory", "unexpected end of file", "bad normal", "unbounded volume", "mixed face contents", "max_map_", "plane with no normal", "invalid plane", "has no sides"];

/// `**** ERROR ****` and the like: the message is on the next line.
fn banner(l: &str) -> bool {
    let core = l.trim_matches(|c: char| c == '*' || c == '-' || c == '=' || c.is_whitespace());
    core.is_empty() || core.eq_ignore_ascii_case("error")
}

fn fatal(line: &str) -> bool {
    if is_static_prop_format_error(line) {
        return true;
    }
    let l = line.to_ascii_lowercase();
    if STOPS.iter().any(|k| l.contains(k)) {
        return true;
    }
    (l.contains("leaked") || l.contains("error") || l.contains("exceeded") || l.contains("too many")) && !l.contains("warning") && !l.contains("culling") && !l.contains("deleted.") && !banner(&l)
}

/// vbsp reported a leak. The map's own path in «Loading …» may hold the word too.
fn says_leaked<S: AsRef<str>>(lines: &[S]) -> bool {
    lines.iter().any(|l| {
        let l = l.as_ref().trim_start().to_ascii_lowercase();
        l.contains("leaked") && !l.starts_with("loading ")
    })
}

/// The block id vbsp names in «Brush 12: FloatPlane: bad normal».
fn brush_of(line: &str) -> Option<u64> {
    line.trim().strip_prefix("Brush ")?.split(':').next()?.trim().parse().ok()
}

/// The point vbsp names in «BSP node with unbounded volume (material: <none>, near 256 -65536 272)», when it is
/// inside the engine's world.
fn near_of(line: &str) -> Option<[f64; 3]> {
    let rest = line.split(" near ").nth(1)?;
    let v: Vec<f64> = rest.trim_end_matches([')', '.']).split_whitespace().take(3).filter_map(|x| x.parse().ok()).collect();
    (v.len() == 3 && v.iter().all(|x| x.abs() <= 16384.0)).then(|| [v[0], v[1], v[2]])
}

/// The file in «File C:\…\map.vmf, line 1: No such file or directory».
fn file_of(line: &str) -> Option<&str> {
    let r = line.trim().strip_prefix("File ")?;
    Some(r.rsplit_once(", line ").map_or(r, |(f, _)| f).trim())
}

/// A limit's name in words: «MAX_MAP_ENTITIES» is too many things.
fn limit_words(line: &str) -> Option<String> {
    let up = line.to_ascii_uppercase();
    let at = up.find("MAX_MAP_")?;
    let key: String = up[at..].chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
    let what = match &key["MAX_MAP_".len()..] {
        "ENTITIES" => "вещей",
        "BRUSHES" => "блоков",
        "BRUSHSIDES" => "сторон блоков",
        "PLANES" => "плоскостей",
        "VERTS" => "вершин",
        "FACES" | "ORIGFACES" => "граней",
        "TEXINFO" => "раскладок текстур",
        "TEXDATA" | "TEXDATA_STRING_DATA" | "TEXDATA_STRING_TABLE" => "текстур",
        "OVERLAYS" | "WATEROVERLAYS" => "наклеек",
        "LIGHTS" | "WORLDLIGHTS" => "источников света",
        "ENTSTRING" => "текста у вещей",
        "DISPINFO" | "DISP_VERTS" | "DISP_TRIS" => "земли",
        "LIGHTING" => "света",
        _ => return Some(key),
    };
    Some(format!("слишком много {what}, {key}"))
}

/// The compiler's last lines that say something: no banner, settings or progress, at most `n`.
pub fn tail(lines: &[String], n: usize) -> Vec<String> {
    let noise = |l: &String| {
        let x = l.to_ascii_lowercase();
        x.starts_with("cpu:")
            || x.starts_with("gamedir:")
            || x.starts_with("---")
            || x.starts_with("breadworks")
            || x.starts_with("valve software")
            || x.starts_with("parsing gamedata")
            || x.starts_with("locating gamedata")
            || x.contains("...1...2...")
            || banner(&x)
    };
    let v: Vec<String> = lines.iter().filter(|l| !noise(l)).cloned().collect();
    v[v.len().saturating_sub(n)..].to_vec()
}

/// Compiler messages in plain words: a piece of the line (lowercase) and what it means and what to do. `{}` is
/// the name the line carries, where there is one. The first that matches wins, so the specific ones go first.
const SAID: &[(&str, &str)] = &[
    (
        "too many brushes in one leaf",
        "В одном месте карты слишком много блоков, сложенных друг в друга: сборка не может их разобрать. Так бывает, когда сотни мелких блоков стоят в одной комнате или всё накрыто одним огромным блоком. Сделайте мелкие блоки деталями: выделите их и в «Свойства» нажмите «Сделать деталью» (в полном виде — «В сущность» с func_detail){tie}. Или уберите лишнее, затем соберите снова.",
    ),
    (
        "must be used on a dynamic entity",
        "Модель {} не может стоять неподвижной вещью (prop_static): она сделана для физики. Сборка её выбросила — поставьте её как физическую (prop_physics) или динамическую (prop_dynamic).",
    ),
    ("error loading studio model", "Нет модели {}: её файла нет ни в игре, ни в подключённом содержимом. Сборка её выбросила — поставьте другую модель или добавьте её файлы."),
    ("max_map_", LIMIT_HIT),
    ("texture axis perpendicular", "У стороны {brush} сбита раскладка текстуры. Выделите блок и заново примените материал."),
    ("has no sides", "В карте есть пустой блок без сторон{brush_n} — его не собрать. Нажмите «Выбрать блок» и удалите его."),
    ("no visible sides", "У {brush} нет ни одной видимой стороны, сборка его не берёт. Удалите этот блок."),
    ("plane with no normal", "У {brush} испорчена сторона: у неё нет направления. Нажмите «Выбрать блок», удалите его и нарисуйте заново."),
    ("bad normal", "У {brush} испорчена сторона: три её точки лежат на одной прямой, и у стороны нет направления. Нажмите «Выбрать блок», удалите его и нарисуйте заново."),
    ("invalid plane", "У {brush} испорчена сторона. Нажмите «Выбрать блок», удалите его и нарисуйте заново."),
    ("mixed face contents", "У {brush} стороны разного рода: часть из них — вода или другой особый материал, часть — обычный. Нажмите «Выбрать блок» и дайте всем его сторонам один материал."),
    (
        "unbounded volume",
        "В карте есть испорченный блок, который сборка не может замкнуть{brush_n}. Обычно это блок без сторон или с перекрученными сторонами. Нажмите «Выбрать блок» или «Показать место», удалите этот блок и нарисуйте заново.",
    ),
    ("unexpected end of file", "Файл карты, который получили программы сборки, обрывается на середине: {}. Сохраните карту и соберите снова; если ошибка повторится, нажмите «Скопировать ошибку» и пришлите текст разработчикам."),
    (
        "no such file or directory",
        "Программа сборки не смогла открыть файл {}. Так бывает, когда в пути к нему есть русские буквы или точки в имени, или когда папку не дают читать. Проверьте, что папка сборки в «Настройки сборки» существует и в неё можно писать.",
    ),
    ("exceeded", LIMIT_HIT),
    ("too many", LIMIT_HIT),
    ("out of memory", "Программе сборки не хватило памяти. Закройте лишние программы или соберите «Область» вместо всей карты."),
    ("couldn't open", "Программа сборки не смогла открыть файл: {}. Проверьте, что карта сохранена и папка сборки доступна."),
    ("error opening", "Программа сборки не смогла открыть файл: {}. Проверьте, что карта сохранена и папка сборки доступна."),
    ("no entities in open", "В карте нет ни одной точки появления игрока внутри — сборке не от чего отсчитать, что внутри карты. Поставьте точку появления (info_player_start) внутри."),
];

/// Said with the «Лимиты движка» button under it (`"limits": true` in the error).
const LIMIT_HIT: &str = "Карта упёрлась в предел движка ({}). Нажмите «Лимиты движка» под этим текстом — там видно, что его ест и как освободить.";

/// The name a compiler line carries: the first quoted word, else what follows the last colon.
fn named(line: &str) -> String {
    let q: Vec<&str> = line.split('"').collect();
    if q.len() >= 3 && !q[1].trim().is_empty() {
        return q[1].trim().to_string();
    }
    if let Some(m) = line.split_whitespace().find(|w| w.to_ascii_lowercase().ends_with(".mdl")) {
        return m.trim_matches(|c: char| c == '(' || c == ')' || c == ',').to_string();
    }
    line.rsplit(':').next().unwrap_or(line).trim().to_string()
}

/// The plain sentence for a compiler line, when it is one we know. `tie` is the key bound to «Сделать деталью» in
/// the active key table, empty when none is (the default table has none).
pub fn say_line(line: &str, tie: &str) -> Option<String> {
    say_line_about(line, tie, None)
}

/// As `say_line`, with the block the error is about when the line itself does not name it.
fn say_line_about(line: &str, tie: &str, brush: Option<u64>) -> Option<String> {
    let l = line.to_ascii_lowercase();
    if let Some(m) = missing_material(line) {
        return Some(format!("Программы сборки не нашли материал «{m}»: на поверхностях с ним не будет света. Проверьте, что его файлы есть в игре или в папке карты."));
    }
    let (_, ru) = SAID.iter().find(|(k, _)| l.contains(k))?;
    let brush = brush_of(line).or(brush);
    let ru = ru
        .replace("{tie}", &if tie.is_empty() { String::new() } else { format!(", клавиша {tie}") })
        .replace("{brush}", &brush.map_or("одного из блоков".to_string(), |b| format!("блока №{b}")))
        .replace("{brush_n}", &brush.map(|b| format!(" (блок №{b})")).unwrap_or_default());
    if !ru.contains("{}") {
        return Some(ru);
    }
    let what = if ru == LIMIT_HIT { limit_words(line).unwrap_or_else(|| named(line)) } else { file_of(line).map(|f| format!("«{f}»")).unwrap_or_else(|| format!("«{}»", named(line))) };
    Some(ru.replace("{}", &what))
}

/// vbsp dropping a model the editor does read («Error loading studio model», or «Bad geometry on» when its .vvd or
/// .vtx is missing), when the compilers were given every place it reads from (`seen`: the stand-in or tools++): the
/// words say what is wrong with the model instead of «no file».
fn refused_model(line: &str, vfs: &crate::vfs::Vfs, seen: bool) -> Option<String> {
    let l = line.to_ascii_lowercase();
    if !l.contains("error loading studio model") && !l.contains("bad geometry on") {
        return None;
    }
    let m = crate::vfs::normalize(&named(line));
    // without the stand-in the game's vbsp sees nothing outside the game folder: «no file» is the truth then
    if !seen || !m.ends_with(".mdl") || !vfs.exists(&m) {
        return None;
    }
    let from = crate::content::from_words(vfs, &m);
    Some(match crate::content::model_gap(vfs, &m) {
        Some(part) => format!("Модель «{m}» {from} не попала в карту: у неё нет файла {}. Поставьте другую модель или добавьте этот файл.", part.rsplit('/').next().unwrap_or(&part)),
        None => format!("Модель «{m}» {from} на месте, но программа сборки её не приняла и выбросила. Поставьте другую модель или эту же как динамическую вещь (prop_dynamic)."),
    })
}

/// Runs one compiler, its log beside the map, progress from its 0...1...2 dots.
fn run(st: &Arc<Mutex<JobState>>, stage: &str, exe: &Path, args: &[String], log: &Path, gentle: bool) -> Result<(i32, Vec<String>), String> {
    let mut c = Command::new(exe);
    c.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
    if let Some(d) = exe.parent() {
        c.current_dir(d);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(NO_WINDOW | if gentle { IDLE } else { BELOW_NORMAL });
    }
    // the log first: a compiler is never left running with nobody reading it
    let mut file = std::fs::File::create(log).map_err(|e| format!("{}: {e}", log.display()))?;
    let mut child = c.spawn().map_err(|e| format!("{}: {e}", exe.display()))?;
    CURRENT.store(child.id(), Ordering::Relaxed);
    let mut out = child.stdout.take().unwrap();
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

/// A thing standing in the void beyond every wall: vbsp calls it a leak too, but there is no hole to close.
pub fn outside_words(thing: Option<&str>) -> String {
    let what = thing.map(|t| format!("Вещь «{t}»")).unwrap_or_else(|| "Одна из вещей".into());
    format!("{what} стоит снаружи карты, в пустоте за стенами. Пока она там, карта собирается без расчёта видимости и в игре будет тормозить. Нажмите «Показать, где»: вид встанет у этой вещи. Перенесите её внутрь карты или удалите и соберите снова.")
}

/// The thing vbsp names in «Entity info_player_start (0.00 0.00 8.00) leaked!»: its plain name and class.
fn leaked_thing(line: &str) -> Option<(String, String)> {
    let rest = line.trim().strip_prefix("Entity ")?;
    if !line.to_ascii_lowercase().contains("leaked") {
        return None;
    }
    let class = rest.split_whitespace().next()?.to_string();
    Some((crate::names::class_ru(&class), class))
}

#[cfg(test)]
fn explain(stage: &str, lines: &[String], base: &Path, tie: &str) -> Value {
    explain_with_format(stage, lines, base, tie, false)
}

fn explain_with_format(stage: &str, lines: &[String], _base: &Path, tie: &str, requested_v11: bool) -> Value {
    let first = lines.iter().find(|l| fatal(l)).cloned().unwrap_or_default();
    let mut e = json!({"stage": stage, "line": first, "tail": tail(lines, 12)});
    let leaked = says_leaked(&lines);
    let limit = first.to_ascii_lowercase().contains("max_map_");
    // the block a stop is about: on its own line, or on a warning before it («no visible sides» before
    // «unbounded volume»); a limit's line names whatever block vbsp read last
    let brush = if limit || leaked || first.is_empty() { None } else { brush_of(&first).or_else(|| lines.iter().filter(|_| !first.contains("No such file")).take_while(|l| **l != first).filter_map(|l| brush_of(l)).last()) };
    if let Some(b) = brush {
        e["brush"] = json!(b);
    }
    if let Some(p) = near_of(&first).filter(|_| !leaked) {
        e["at"] = json!(p);
    }
    if leaked {
        // an areaportal leak is not a hole to the void: the portal does not close its doorway, the map is sealed
        let portal = lines.iter().any(|l| l.to_ascii_lowercase().contains("areaportal leak"));
        let brush = lines.iter().find_map(|l| l.split("Brush ").nth(1).and_then(|r| r.split(':').next()).filter(|_| l.contains("areaportal")).map(str::to_string));
        let thing = lines.iter().find_map(|l| leaked_thing(l));
        e["ru"] = json!(if portal {
            format!(
                "Заслонка видимости (func_areaportal{}) не закрывает свой проём целиком: в обход неё есть щель между двумя частями карты. Нажмите «Показать, где» — линия приведёт к щели. Закройте её блоком или растяните заслонку на весь проём.",
                brush.as_ref().map(|b| format!(", блок №{}", b.trim())).unwrap_or_default()
            )
        } else {
            format!(
                "В карте дыра наружу, в пустоту{}. Пока она есть, карта собирается без расчёта видимости и в игре будет тормозить. Нажмите «Показать, где»: яркая линия пройдёт от вещи до дыры, вид встанет у дыры. Закройте дыру блоком или небом и соберите снова.",
                thing.as_ref().map(|t| format!(": к ней есть путь от вещи «{}»", t.0)).unwrap_or_default()
            )
        });
        e["portal"] = json!(portal);
        if let Some(b) = brush.as_deref().and_then(|b| b.trim().parse::<u64>().ok()) {
            e["brush"] = json!(b);
        }
        if let Some((what, class)) = thing {
            e["thing"] = json!(what);
            e["thing_class"] = json!(class);
        }
    } else if first.contains("Skybox vtf files") {
        // the game's own vbsp refuses several stock GMod skies; vbsp++ builds them
        let sky = first.split("skybox/").nth(1).and_then(|s| s.split_whitespace().next()).unwrap_or("");
        e["ru"] = json!(format!(
            "Программа сборки из игры не принимает небо «{sky}». Укажите vbsp++ в «Настройки сборки» или выберите другое небо в окне «Мир»."
        ));
    } else if stage == "vbsp" && (is_static_prop_format_error(&first) || (requested_v11 && lines.iter().any(|l| is_static_prop_format_error(l)))) {
        if first.is_empty() {
            if let Some(l) = lines.iter().find(|l| is_static_prop_format_error(l)) {
                e["line"] = json!(l);
            }
        }
        e["ru"] = json!(UNSUPPORTED_STATIC_PROP_FORMAT_ERR);
    } else if let Some(ru) = say_line_about(&first, tie, brush) {
        // the first fatal line, the one `line` shows: later errors often follow from it
        if ru.contains("«Лимиты движка»") {
            e["limits"] = json!(true);
        }
        e["ru"] = json!(ru);
    } else if stage == "vbsp" && requested_v11 && lines.iter().any(|l| is_cli_option_error(l)) {
        if first.is_empty() {
            if let Some(l) = lines.iter().find(|l| is_cli_option_error(l)) {
                e["line"] = json!(l);
            }
        }
        e["ru"] = json!(UNSUPPORTED_STATIC_PROP_FORMAT_ERR);
    } else if first.contains("material") || first.contains("Material") {
        e["ru"] = json!(format!("Нет материала: {first}"));
    } else if !first.is_empty() {
        e["ru"] = json!(format!("Сборка {} остановилась на строке «{first}». Эту ошибку редактор пока не объясняет: её последние строки — ниже, весь журнал откроет кнопка «Открыть журнал». Если карта открыта из другого редактора, сначала проверьте её там.", stage_word(stage)));
    } else if let Some(last) = tail(lines, 1).pop() {
        // no line looks like an error: the last thing it said is where it stopped
        e["ru"] = json!(format!("Сборка {} остановилась без сообщения об ошибке, последней была строка «{last}». Последние строки — ниже, весь журнал откроет кнопка «Открыть журнал».", stage_word(stage)));
        e["line"] = json!(last);
    } else {
        e["ru"] = json!(format!("Сборка {} завершилась с ошибкой, не сказав почему: программа не написала ни строки. Соберите ещё раз; если повторится, проверьте в «Настройки сборки», что программы сборки найдены.", stage_word(stage)));
    }
    e
}

/// Where «Положить в игру» puts the map: the game's maps folder, or WF_INSTALL_DIR (the checks use a sandbox).
pub fn install_dir(setup: &Setup) -> PathBuf {
    match std::env::var_os("WF_INSTALL_DIR") {
        Some(d) => PathBuf::from(d),
        None => setup.game.join("maps"),
    }
}

/// Lowest and highest plane point of a brush; Hammer writes plane points on the face corners.
fn solid_box(t: &str) -> Option<([f64; 3], [f64; 3])> {
    let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
    for line in t.lines().filter(|l| l.trim_start().starts_with("\"plane\"")) {
        for p in line.split('(').skip(1) {
            let v: Vec<f64> = p.split(')').next().unwrap_or("").split_whitespace().filter_map(|x| x.parse().ok()).collect();
            if v.len() == 3 {
                for k in 0..3 {
                    lo[k] = lo[k].min(v[k]);
                    hi[k] = hi[k].max(v[k]);
                }
            }
        }
    }
    (lo[0] <= hi[0]).then_some((lo, hi))
}

/// Entities that act on the whole map and stay in an area build wherever they stand.
pub const GLOBAL: [&str; 7] = ["light_environment", "env_fog_controller", "shadow_control", "env_tonemap_controller", "env_sun", "env_skypaint", "color_correction"];

/// The box around all `parts`.
fn bound(parts: &[[f32; 6]]) -> [f32; 6] {
    parts.iter().skip(1).fold(parts.first().copied().unwrap_or_default(), |a, x| [a[0].min(x[0]), a[1].min(x[1]), a[2].min(x[2]), a[3].max(x[3]), a[4].max(x[4]), a[5].max(x[5])])
}

/// Thickness of the sky walls around a cut, Source units.
const SEAL: f64 = 16.0;

/// Boxes that wrap the union of `parts` in a shell `t` thick and nothing else: the union grown by `t` less
/// the union itself, on the grid of their faces, merged into as few boxes as that grid allows. Overlapping or
/// touching parts make one room; parts apart make sealed rooms of their own.
pub fn union_shell(parts: &[[f64; 6]], t: f64) -> Vec<([f64; 3], [f64; 3])> {
    if !(t >= 1.0) || parts.len() > MAX_PARTS * 2 || parts.iter().flatten().any(|v| !v.is_finite()) {
        return Vec::new();
    }
    // out to whole units: a wall thinner than vbsp's epsilon is dropped by it, and two faces a hair apart
    // put a wall across what should be one room
    let t = t.round();
    let parts: Vec<[f64; 6]> = parts
        .iter()
        .map(|p| [0, 1, 2, 3, 4, 5].map(|i| if i < 3 { p[i].min(p[i + 3]).floor() } else { p[i].max(p[i - 3]).ceil() }))
        .filter(|p| (0..3).all(|k| p[k + 3] > p[k]))
        .collect();
    if parts.is_empty() {
        return Vec::new();
    }
    let parts = &parts[..];
    let mut cuts: [Vec<f64>; 3] = Default::default();
    for p in parts {
        for k in 0..3 {
            cuts[k].extend([p[k] - t, p[k], p[k + 3], p[k + 3] + t]);
        }
    }
    for c in &mut cuts {
        c.sort_by(f64::total_cmp);
        c.dedup();
    }
    let n = [cuts[0].len() - 1, cuts[1].len() - 1, cuts[2].len() - 1];
    let mid = |k: usize, i: usize| (cuts[k][i] + cuts[k][i + 1]) / 2.0;
    let within = |q: [f64; 3], grow: f64| parts.iter().any(|p| (0..3).all(|k| q[k] > p[k] - grow && q[k] < p[k + 3] + grow));
    let idx = |i: usize, j: usize, l: usize| (l * n[1] + j) * n[0] + i;
    let mut shell = vec![false; n[0] * n[1] * n[2]];
    for l in 0..n[2] {
        for j in 0..n[1] {
            for i in 0..n[0] {
                let q = [mid(0, i), mid(1, j), mid(2, l)];
                shell[idx(i, j, l)] = within(q, t) && !within(q, 0.0);
            }
        }
    }
    let mut out = Vec::new();
    for l in 0..n[2] {
        for j in 0..n[1] {
            for i in 0..n[0] {
                if !shell[idx(i, j, l)] {
                    continue;
                }
                // grow along x, then whole rows along y, then whole layers along z
                let mut i1 = i + 1;
                while i1 < n[0] && shell[idx(i1, j, l)] {
                    i1 += 1;
                }
                let mut j1 = j + 1;
                while j1 < n[1] && (i..i1).all(|x| shell[idx(x, j1, l)]) {
                    j1 += 1;
                }
                let mut l1 = l + 1;
                while l1 < n[2] && (j..j1).all(|y| (i..i1).all(|x| shell[idx(x, y, l1)])) {
                    l1 += 1;
                }
                for z in l..l1 {
                    for y in j..j1 {
                        for x in i..i1 {
                            shell[idx(x, y, z)] = false;
                        }
                    }
                }
                out.push(([cuts[0][i], cuts[1][j], cuts[2][l]], [cuts[0][i1], cuts[1][j1], cuts[2][l1]]));
            }
        }
    }
    out
}

/// The true extent of a brush: its corners; for ground, the vertices of its displaced sides only, as the
/// engine keeps nothing else of such a brush. None when it does not parse.
fn piece_box(t: &str) -> Option<([f64; 3], [f64; 3])> {
    let solid = crate::brushedit::parse(t)?;
    let (faces, _) = crate::brush::solid_faces(&solid);
    let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
    let mut grow = |v: [f64; 3]| {
        for k in 0..3 {
            lo[k] = lo[k].min(v[k]);
            hi[k] = hi[k].max(v[k]);
        }
    };
    let disp = faces.iter().any(|f| solid.sides.get(f.side_index).is_some_and(|s| s.dispinfo.is_some()));
    for f in &faces {
        match solid.sides.get(f.side_index).and_then(|s| s.dispinfo.as_ref()) {
            Some(info) => match crate::brush::build_disp(f, info) {
                Some(m) => m.pos.iter().for_each(|v| grow(*v)),
                None => f.verts.iter().for_each(|v| grow(*v)),
            },
            None if !disp => f.verts.iter().for_each(|v| grow(*v)),
            None => {}
        }
    }
    (lo[0] <= hi[0]).then_some((lo, hi))
}

/// A brush's faces as polygons; None when it does not parse.
fn hull(t: &str) -> Option<Vec<Vec<[f64; 3]>>> {
    let solid = crate::brushedit::parse(t)?;
    let polys: Vec<Vec<[f64; 3]>> = crate::brush::solid_faces(&solid).0.into_iter().map(|f| f.verts).filter(|v| v.len() >= 3).collect();
    (polys.len() >= 4).then_some(polys)
}

/// The part of a convex body (its faces) on the side `s * x[k] <= s * v` of an axis plane, closed with the cut.
fn cut_axis(polys: &[Vec<[f64; 3]>], k: usize, s: f64, v: f64) -> Vec<Vec<[f64; 3]>> {
    let inside = |p: &[f64; 3]| s * (p[k] - v) <= 1e-7;
    let mut out = Vec::new();
    let mut cap: Vec<[f64; 3]> = Vec::new();
    for poly in polys {
        let mut q = Vec::new();
        for i in 0..poly.len() {
            let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
            if inside(&a) {
                q.push(a);
                if (a[k] - v).abs() <= 1e-7 {
                    cap.push(a);
                }
            }
            if inside(&a) != inside(&b) {
                let f = (v - a[k]) / (b[k] - a[k]);
                let mut m = [0.0; 3];
                for j in 0..3 {
                    m[j] = a[j] + (b[j] - a[j]) * f;
                }
                m[k] = v;
                q.push(m);
                cap.push(m);
            }
        }
        if q.len() >= 3 {
            out.push(q);
        }
    }
    if cap.len() >= 3 {
        // the cut's corners around their middle, in the plane's own two axes
        let (i, j) = ((k + 1) % 3, (k + 2) % 3);
        let n = cap.len() as f64;
        let c = (cap.iter().map(|p| p[i]).sum::<f64>() / n, cap.iter().map(|p| p[j]).sum::<f64>() / n);
        cap.sort_by(|a, b| (a[j] - c.1).atan2(a[i] - c.0).total_cmp(&(b[j] - c.1).atan2(b[i] - c.0)));
        cap.dedup_by(|a, b| (0..3).all(|x| (a[x] - b[x]).abs() < 1e-6));
        if cap.len() >= 3 {
            out.push(cap);
        }
    }
    out
}

/// The box around what of a convex brush lies inside box `b`; None when no more than a sliver does.
fn part_in(polys: &[Vec<[f64; 3]>], b: &[f64; 6]) -> Option<([f64; 3], [f64; 3])> {
    let mut body = polys.to_vec();
    for k in 0..3 {
        for (s, v) in [(1.0, b[k + 3]), (-1.0, b[k])] {
            body = cut_axis(&body, k, s, v);
            if body.len() < 4 {
                return None;
            }
        }
    }
    let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
    for p in body.iter().flatten() {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    (0..3).all(|k| hi[k] - lo[k] > 0.1).then_some((lo, hi))
}

/// How far from the engine's edge an area may reach: the sky walls go outside it.
pub const EDGE: f64 = 16384.0 - SEAL - 16.0;
/// The thinnest an area is built, Source units; a thinner one from a file is widened around its middle.
pub const THIN: f64 = 64.0;

/// An area as the build can take it: inside the engine's edge with room for the sky walls, at least
/// [`THIN`] on every axis. The second value says whether it had to change.
pub fn fit_part(b: [f64; 6]) -> ([f64; 6], bool) {
    let mut o = b;
    for k in 0..3 {
        let (mut lo, mut hi) = (o[k].min(o[k + 3]), o[k].max(o[k + 3]));
        if !lo.is_finite() || !hi.is_finite() {
            (lo, hi) = (-THIN / 2.0, THIN / 2.0);
        }
        lo = lo.clamp(-EDGE, EDGE - THIN);
        hi = hi.clamp(-EDGE + THIN, EDGE);
        if hi - lo < THIN {
            let m = ((lo + hi) / 2.0).clamp(-EDGE + THIN / 2.0, EDGE - THIN / 2.0);
            (lo, hi) = (m - THIN / 2.0, m + THIN / 2.0);
        }
        o[k] = lo;
        o[k + 3] = hi;
    }
    let moved = (0..6).any(|i| !b[i].is_finite() || (o[i] - b[i]).abs() > 1e-6);
    (o, moved)
}

/// The most boxes one build takes: each one costs the sky shell's grid.
pub const MAX_PARTS: usize = 32;

/// How far past what was drawn an area grows for what crosses its edge, Source units on a side.
pub const REACH: f64 = 1024.0;

/// The brush cut down to the box `b` (nothing of it outside), its new faces tool nodraw: they face the sky
/// walls. None when it does not reach into the box or does not parse.
fn clip_to(t: &str, b: &[f64; 6]) -> Option<String> {
    // a brush all of one tool (player clip, npc clip, trigger…) keeps it on the cut, else it would turn solid
    let mats: Vec<&str> = materials(t).collect();
    let face = match mats.first() {
        Some(m) if m.to_ascii_uppercase().starts_with("TOOLS/") && mats.iter().all(|x| x.eq_ignore_ascii_case(m)) => m.to_string(),
        _ => "TOOLS/TOOLSNODRAW".to_string(),
    };
    let mut out = t.to_string();
    for k in 0..3 {
        for (s, v) in [(1.0, b[k + 3]), (-1.0, b[k])] {
            let (lo, hi) = piece_box(&out)?;
            if (s > 0.0 && hi[k] <= v + 0.01) || (s < 0.0 && lo[k] >= v - 0.01) {
                continue;
            }
            let mut n = [0.0; 3];
            n[k] = s;
            // three points on the plane with Source's normal (p2 - p0) x (p1 - p0) along n
            let (i, j) = ((k + 1) % 3, (k + 2) % 3);
            let mut p0 = [0.0; 3];
            p0[k] = v;
            let (mut p1, mut p2) = (p0, p0);
            p1[j] += 256.0;
            p2[i] += 256.0;
            let cross = |a: [f64; 3], c: [f64; 3]| [a[1] * c[2] - a[2] * c[1], a[2] * c[0] - a[0] * c[2], a[0] * c[1] - a[1] * c[0]];
            let d = |a: [f64; 3]| [a[0] - p0[0], a[1] - p0[1], a[2] - p0[2]];
            if cross(d(p2), d(p1))[k] * s < 0.0 {
                std::mem::swap(&mut p1, &mut p2);
            }
            let plane = [p0, p1, p2].iter().map(|q| format!("({} {} {})", crate::doc::fmt_num(q[0] as f32), crate::doc::fmt_num(q[1] as f32), crate::doc::fmt_num(q[2] as f32))).collect::<Vec<_>>().join(" ");
            let mut kv = crate::brushedit::side_kvs(&out).into_iter().next()?;
            let (u, w) = crate::reshape::world_axes(n, "", "");
            for (key, val) in kv.iter_mut() {
                match key.as_str() {
                    "plane" => *val = plane.clone(),
                    "material" => *val = face.clone(),
                    "uaxis" => *val = u.clone(),
                    "vaxis" => *val = w.clone(),
                    "rotation" => *val = "0".into(),
                    _ => {}
                }
            }
            out = crate::reshape::with_extra_side(&out, kv)?;
        }
    }
    Some(out)
}

/// What [`cut_area`] kept and left out.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Cut {
    pub text: String,
    pub solids: usize,
    pub entities: usize,
    /// Things outside the areas brought in because kept things are wired to them (relays, counters, timers…).
    pub linked: usize,
    /// Things outside the areas that kept things are wired to and that stay out: brush things, models,
    /// lights. Their name, else their class.
    pub left_out: Vec<String>,
    /// Some area reached past the engine's edge or was thinner than [`THIN`] and was fitted.
    pub fitted: bool,
    /// Areas built noticeably larger than drawn: the area's index, what crosses its edge (a long wall, the
    /// ground, blocks), whether a block was cut at [`REACH`], whether ground went past it whole.
    pub grown: Vec<(usize, &'static str, bool, bool)>,
    /// What the cut changed in «По счёту», for the build window.
    pub notes: Vec<String>,
    /// Visibility portals (func_areaportal, func_areaportalwindow) turned off in this copy.
    pub portals: usize,
    /// Brush things left out because the point they turn or move about is too far past the areas.
    pub dropped: Vec<String>,
}

fn spawnish(class: &str) -> bool {
    matches!(class.to_ascii_lowercase().as_str(), "info_player_start" | "info_player_deathmatch" | "sky_camera")
}

/// Point classes that are only wiring: where they stand changes nothing, so one outside an area may be moved
/// into it. Whatever else is wired to the area from outside (sounds, soundscapes, targets, teleport ends,
/// templates, effects) is placed by its position and stays out.
/// Checked against garrysmod.fgd / halflife2.fgd / base.fgd: ai_relationship is left out (its «Radius for subject»
/// is measured from where it stands); point_servercommand / point_clientcommand are off in GMod.
pub const WIRING_PREFIX: [&str; 3] = ["logic_", "math_", "filter_"];
pub const WIRING: [&str; 10] = [
    "env_global", "env_fade", "env_screenoverlay", "env_hudhint", "env_texturetoggle", "game_text", "game_end", "game_score", "game_ui",
    "game_player_equip",
];

/// Of those, the ones that do go by where they stand.
const PLACED: [&str; 1] = ["logic_active_autosave"];

fn wiring(h: &crate::doc::Head) -> bool {
    let c = h.class().to_ascii_lowercase();
    !PLACED.contains(&c.as_str()) && (WIRING_PREFIX.iter().any(|p| c.starts_with(p)) || WIRING.contains(&c.as_str()))
}

/// Acts on the whole map wherever it stands: one of [`GLOBAL`], a colour correction only without a reach.
fn global(h: &crate::doc::Head) -> bool {
    let c = h.class().to_ascii_lowercase();
    GLOBAL.contains(&c.as_str()) && (c != "color_correction" || h.get("maxfalloff").is_some_and(|v| v.trim().parse::<f64>().is_ok_and(|x| x < 0.0)))
}

/// Brush things whose origin only frames their own brushes: vbsp builds them about it and the game puts them
/// back at it, so moved onto their brushes they stand and move the same (a door's or a mover's way comes
/// from its angles). Any other keeps its origin: a hinge, a path's start, a pivot, a centre of mass.
fn moves_with_brushes(class: &str) -> bool {
    class.starts_with("trigger_")
        || matches!(
            class,
            "func_brush" | "func_wall" | "func_wall_toggle" | "func_illusionary" | "func_detail" | "func_lod" | "func_door" | "func_movelinear" | "func_button" | "func_breakable" | "func_breakable_surf" | "func_clip_vphysics" | "func_occluder" | "func_dustmotes" | "func_dustcloud" | "func_smokevolume" | "func_precipitation"
        )
}

/// The union of `boxes` as boxes that do not overlap: each one less what those before it cover.
fn disjoint(boxes: &[[f64; 6]]) -> Vec<[f64; 6]> {
    let minus = |p: [f64; 6], c: &[f64; 6]| -> Vec<[f64; 6]> {
        if !(0..3).all(|k| p[k] < c[k + 3] && c[k] < p[k + 3]) {
            return vec![p];
        }
        let (mut out, mut rest) = (Vec::new(), p);
        for k in 0..3 {
            if rest[k] < c[k] {
                let mut s = rest;
                s[k + 3] = c[k];
                out.push(s);
                rest[k] = c[k];
            }
            if rest[k + 3] > c[k + 3] {
                let mut s = rest;
                s[k] = c[k + 3];
                out.push(s);
                rest[k + 3] = c[k + 3];
            }
        }
        out
    };
    let mut cells: Vec<[f64; 6]> = Vec::new();
    for b in boxes {
        let mut parts = vec![*b];
        for c in &cells {
            parts = parts.into_iter().flat_map(|p| minus(p, c)).collect();
        }
        cells.extend(parts);
    }
    cells
}

/// The names an entity is wired to: its outputs' targets and any keyvalue (target, parentname, filtername,
/// template01…) naming an entity of the map.
fn wired_to(h: &crate::doc::Head, named: &dyn Fn(&str) -> bool) -> Vec<String> {
    let mut out: Vec<String> = crate::outputs::rows(&h.conn).into_iter().map(|r| r.target).filter(|t| !t.is_empty() && !t.starts_with('!')).collect();
    for (k, v) in &h.kv {
        let k = k.to_ascii_lowercase();
        if matches!(k.as_str(), "id" | "classname" | "targetname" | "origin" | "angles" | "model") || v.is_empty() || v.starts_with('!') {
            continue;
        }
        if named(v) {
            out.push(v.clone());
        }
    }
    out
}

/// The map cut to `parts` and sealed with sky: brushes and things that reach into any of them, the
/// whole-map entities, a spawn at `spawn`. The 3D sky camera goes, its room is outside the parts.
/// A brush or a ground patch crossing an area's edge is kept whole and the sky walls go around it, so
/// nothing reaches out through the sky; only a slab of the map's own sealing shell across an edge is left out. Wiring outside the areas comes along into the nearest area: a
/// thing outside is kept exactly when it is wired to something kept or something kept is wired to it. A counter
/// of «По счёту» is the one exception: it is kept exactly when what it opens is kept, and its count is cut to
/// the presses kept (the build window says so in `notes`).
pub fn cut_area(path: &Path, text: String, parts: &[[f32; 6]], spawn: [f32; 3]) -> Result<Cut, String> {
    if parts.len() > MAX_PARTS {
        return Err(format!("Сборка берёт не больше {MAX_PARTS} коробок областей, а включено {}. Выключите или уберите лишние области.", parts.len()));
    }
    let mut d = crate::doc::Doc::from_text(path.to_path_buf(), text)?;
    let mut fitted = false;
    let presses_of = |d: &crate::doc::Doc, name: &str| {
        d.heads().into_iter().filter(|(_, h)| crate::outputs::rows(&h.conn).iter().any(|r| r.input.eq_ignore_ascii_case("Add") && crate::outputs::names(&r.target, name))).count()
    };
    let counted: Vec<(u64, usize)> = d.points().filter(|(_, e)| crate::mechcount::backstage(e)).map(|(id, e)| (id, e.get("targetname").unwrap_or("").to_string())).collect::<Vec<_>>().into_iter().map(|(id, n)| (id, presses_of(&d, &n))).collect();
    // out to whole units, so the sky walls stand on them (see union_shell)
    let parts: Vec<[f64; 6]> = parts
        .iter()
        .map(|b| {
            let (p, f) = fit_part(b.map(|v| v as f64));
            fitted |= f;
            [0, 1, 2, 3, 4, 5].map(|i| if i < 3 { p[i].floor().max(-EDGE) } else { p[i].ceil().min(EDGE) })
        })
        .collect();
    if parts.is_empty() {
        return Err("no area to cut".into());
    }
    aim_suns(&mut d)?;
    let hits = |b: &[f64; 6], a: [f64; 3], z: [f64; 3]| (0..3).all(|k| a[k] <= b[k + 3] && z[k] >= b[k]);
    // into a room, not along its face: ground patches side by side only touch
    let reaches = |b: &[f64; 6], a: [f64; 3], z: [f64; 3]| (0..3).all(|k| a[k] < b[k + 3] - 0.01 && z[k] > b[k] + 0.01);
    let within = |b: &[f64; 6], a: [f64; 3], z: [f64; 3]| (0..3).all(|k| a[k] >= b[k] - 0.01 && z[k] <= b[k + 3] + 0.01);
    // each area grows to what crosses its edge, and what then reaches into the grown room comes too, until
    // nothing more does; a block grows it never past REACH beyond what was drawn, each area on its own
    let cap: Vec<[f64; 6]> = parts.iter().map(|p| [0, 1, 2, 3, 4, 5].map(|i| if i < 3 { (p[i] - REACH).max(-EDGE) } else { (p[i] + REACH).min(EDGE) })).collect();
    let mut room = parts.clone();
    // what draws more in: the drawn area grown by blocks only; ground grows the room for the sky walls, but
    // what stands on a big patch beside the area is not the area's
    let mut pull = parts.clone();
    // who is who before anything goes: a brush thing whose brushes all go is still a name to report
    let heads = d.heads();
    let points: BTreeSet<u64> = d.points().map(|(id, _)| id).collect();
    let class_of = |id: u64| heads.iter().find(|(i, _)| *i == id).map(|(_, h)| h.class().to_ascii_lowercase()).unwrap_or_default();
    // visibility portals of a building cut in two let the air round them through and fail the build
    let portal_ents: BTreeSet<u64> = heads.iter().filter(|(id, h)| !points.contains(id) && h.class().to_ascii_lowercase().starts_with("func_areaportal")).map(|(id, _)| *id).collect();
    // the map's own shell: world slabs of tool texture on its outer edge
    let mut ext = ([f64::MAX; 3], [f64::MIN; 3]);
    for (id, o) in d.solids() {
        if matches!(o, crate::doc::SolidOwner::World) {
            if let Some((a, z)) = d.solid(id).and_then(solid_box) {
                for k in 0..3 {
                    ext.0[k] = ext.0[k].min(a[k]);
                    ext.1[k] = ext.1[k].max(z[k]);
                }
            }
        }
    }
    let shell = shell_ids(&d);
    struct Piece {
        id: u64,
        owner: Option<u64>,
        lo: [f64; 3],
        hi: [f64; 3],
        disp: bool,
        sealing: bool,
        body: Option<Vec<Vec<[f64; 3]>>>,
    }
    let mut pending: Vec<Piece> = Vec::new();
    let mut portals = BTreeSet::new();
    for (id, owner) in d.solids().map(|(id, o)| (id, o.entity())).collect::<Vec<_>>() {
        let Some(t) = d.solid(id) else { continue };
        if owner.is_some_and(|o| portal_ents.contains(&o)) {
            portals.extend(owner);
            d.put_solid(id, None)?;
            continue;
        }
        let Some((lo, hi)) = piece_box(t).or_else(|| solid_box(t)) else {
            d.put_solid(id, None)?;
            continue;
        };
        let disp = crate::brushedit::has_disp(t);
        let whole_in = parts.iter().any(|b| within(b, lo, hi));
        // a slab across nearly all of the map one way and thin the other, on its outer edge
        let span: Vec<f64> = (0..3).map(|k| (hi[k] - lo[k]) / (ext.1[k] - ext.0[k]).max(1.0)).collect();
        let slab = ext.0[0] <= ext.1[0] && span.iter().filter(|x| **x >= 0.9).count() >= 2 && span.iter().any(|x| *x <= 0.125);
        let on_edge = slab && (0..3).any(|k| lo[k] <= ext.0[k] + 1.0 || hi[k] >= ext.1[k] - 1.0);
        let sealing = owner.is_none() && !whole_in && (on_edge || shell.contains(&id)) && shell_piece(t);
        let body = if disp { None } else { hull(t) };
        pending.push(Piece { id, owner, lo, hi, disp, sealing, body });
    }
    // what of a piece is inside box b: ground and what does not parse by its box, a block by its body
    let meets = |p: &Piece, b: &[f64; 6]| -> Option<([f64; 3], [f64; 3])> {
        if !reaches(b, p.lo, p.hi) {
            return None;
        }
        match &p.body {
            Some(body) if !p.disp && !within(b, p.lo, p.hi) => part_in(body, b),
            _ => Some((p.lo, p.hi)),
        }
    };
    let mut kept_solids = 0;
    let mut keep: BTreeSet<u64> = BTreeSet::new();
    let mut kept: Vec<Piece> = Vec::new();
    let mut grown: Vec<(usize, &'static str, bool, bool)> = Vec::new();
    let note = |grown: &mut Vec<(usize, &'static str, bool, bool)>, i: usize, what: &'static str, cut: bool, past: bool| match grown.iter_mut().find(|g| g.0 == i) {
        Some(g) => {
            // the ground or a long wall says more than blocks
            if what != "блоки" {
                g.1 = what;
            }
            g.2 |= cut;
            g.3 |= past;
        }
        None => grown.push((i, what, cut, past)),
    };
    let size_word = |p: &Piece| if p.disp { "земля" } else if (0..3).map(|k| p.hi[k] - p.lo[k]).fold(0.0, f64::max) > REACH { "длинная стена" } else { "блоки" };
    loop {
        let mut joined = false;
        let mut i = 0;
        while i < pending.len() {
            let touched: Vec<usize> = (0..pull.len()).filter(|r| meets(&pending[i], &pull[*r]).is_some()).collect();
            if touched.is_empty() {
                i += 1;
                continue;
            }
            let p = pending.swap_remove(i);
            if p.sealing {
                d.put_solid(p.id, None)?;
                continue;
            }
            joined = true;
            kept_solids += 1;
            if let Some(o) = p.owner {
                keep.insert(o);
            }
            for r in touched {
                // a block grows its area by what of it lies within that area's reach; ground whole, to the edge
                let (lo, hi) = if p.disp { (p.lo, p.hi) } else { meets(&p, &cap[r]).unwrap_or((p.lo, p.hi)) };
                let edge = if p.disp { GROUND_EDGE } else { EDGE };
                let was = room[r];
                for k in 0..3 {
                    if !p.disp {
                        pull[r][k] = pull[r][k].min(lo[k]).max(-EDGE);
                        pull[r][k + 3] = pull[r][k + 3].max(hi[k]).min(EDGE);
                    }
                    room[r][k] = room[r][k].min(lo[k]).max(-edge);
                    room[r][k + 3] = room[r][k + 3].max(hi[k]).min(edge);
                }
                let past = (0..3).any(|k| room[r][k] < cap[r][k] - 0.01 || room[r][k + 3] > cap[r][k + 3] + 0.01);
                // noticeably larger than drawn: more than a few steps past a side
                let more = (0..3).any(|k| parts[r][k] - room[r][k] > 64.0 || room[r][k + 3] - parts[r][k + 3] > 64.0);
                if more && room[r] != was {
                    note(&mut grown, r, size_word(&p), false, past);
                }
            }
            kept.push(p);
        }
        if !joined {
            break;
        }
    }
    for p in pending {
        d.put_solid(p.id, None)?;
    }
    let origin_of = |h: &crate::doc::Head| {
        h.get("origin").map(|s| s.split_whitespace().filter_map(|x| x.parse::<f64>().ok()).collect::<Vec<_>>()).filter(|v| v.len() >= 3).map(|v| [v[0], v[1], v[2]])
    };
    // vbsp floods from every origin but 0 0 0: one out in the void leaks the map
    let in_room = |room: &[[f64; 6]], o: [f64; 3], m: f64| room.iter().any(|b| (0..3).all(|k| o[k] > b[k] + m && o[k] < b[k + 3] - m));
    let nearest = |room: &[[f64; 6]], o: [f64; 3]| {
        (0..room.len()).min_by(|a, b| {
            let d2 = |r: &[f64; 6]| (0..3).map(|k| (o[k] - o[k].clamp(r[k], r[k + 3])).powi(2)).sum::<f64>();
            d2(&room[*a]).total_cmp(&d2(&room[*b]))
        })
    };
    // a brush thing whose origin means something (a hinge, a path's start, a pivot) keeps it: the room takes
    // it in within its area's reach; past that the thing is not built, rather than the map leak
    let fixed: Vec<(u64, [f64; 3])> = keep
        .iter()
        .filter(|o| !moves_with_brushes(&class_of(**o)))
        .filter_map(|o| d.head(*o).and_then(|h| origin_of(&h)).map(|v| (*o, v)))
        .filter(|(_, v)| *v != [0.0; 3] && !in_room(&room, *v, 1.0))
        .collect();
    let mut dropped: Vec<u64> = Vec::new();
    for (o, v) in fixed {
        match (0..room.len()).find(|r| (0..3).all(|k| v[k] - 16.0 >= cap[*r][k] && v[k] + 16.0 <= cap[*r][k + 3])) {
            Some(r) => {
                for k in 0..3 {
                    room[r][k] = room[r][k].min(v[k] - 16.0);
                    room[r][k + 3] = room[r][k + 3].max(v[k] + 16.0);
                }
            }
            None => {
                for id in d.solids().filter(|(_, w)| w.entity() == Some(o)).map(|(id, _)| id).collect::<Vec<_>>() {
                    d.put_solid(id, None)?;
                    kept_solids -= 1;
                }
                keep.remove(&o);
                dropped.push(o);
            }
        }
    }
    for r in room.iter_mut() {
        for k in 0..3 {
            r[k] = r[k].floor();
            r[k + 3] = r[k + 3].ceil();
        }
    }
    // blocks that reach past the rooms they end in are cut at them, in this copy only: a piece for each part
    // of the rooms' union that it reaches, the parts not overlapping, so nothing of it is left outside and
    // nothing of it is there twice
    let cells = disjoint(&room);
    for p in &kept {
        if p.disp {
            continue;
        }
        let rs: Vec<usize> = (0..room.len()).filter(|r| meets(p, &room[*r]).is_some()).collect();
        if rs.iter().any(|r| within(&room[*r], p.lo, p.hi)) {
            continue;
        }
        let Some(t) = d.solid(p.id).map(str::to_string) else { continue };
        let pieces: Vec<String> = cells.iter().filter(|c| meets(p, c).is_some()).filter_map(|c| clip_to(&t, c)).collect();
        let Some((first, more)) = pieces.split_first() else {
            d.put_solid(p.id, None)?;
            kept_solids -= 1;
            continue;
        };
        d.put_solid(p.id, Some(first.clone()))?;
        for extra in more {
            let sid = d.alloc_id();
            let fresh: Vec<u64> = (0..extra.matches("side").count() + 1).map(|_| d.alloc_id()).collect();
            let mut it = fresh.into_iter();
            let text = crate::reshape::with_new_ids(extra, sid, || it.next().unwrap_or(0));
            let owner = match p.owner {
                Some(o) => crate::doc::SolidOwner::Entity(o),
                None => crate::doc::SolidOwner::World,
            };
            d.add_solid(sid, text, owner)?;
            kept_solids += 1;
        }
        for r in rs {
            note(&mut grown, r, size_word(p), true, false);
        }
    }
    // any other brush thing out in the void is set on its own brushes: they stand where they are
    for o in keep.iter().filter(|o| moves_with_brushes(&class_of(**o))) {
        let Some(mut h) = d.head(*o) else { continue };
        let Some(v) = origin_of(&h).filter(|v| *v != [0.0; 3] && !in_room(&room, *v, 1.0)) else { continue };
        let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
        for t in d.solids().filter(|(_, w)| w.entity() == Some(*o)).filter_map(|(id, _)| d.solid(id)) {
            if let Some((a, z)) = piece_box(t) {
                for k in 0..3 {
                    lo[k] = lo[k].min(a[k]);
                    hi[k] = hi[k].max(z[k]);
                }
            }
        }
        let mid = if lo[0] <= hi[0] { [0, 1, 2].map(|k| (lo[k] + hi[k]) / 2.0) } else { v };
        let Some(r) = nearest(&room, mid) else { continue };
        let at = [0, 1, 2].map(|k| mid[k].clamp(room[r][k] + 2.0, (room[r][k + 3] - 2.0).max(room[r][k] + 2.0)).round());
        h.set("origin", crate::doc::fmt_vec3(at.map(|x| x as f32)));
        d.set_head(*o, &h)?;
    }
    let inside = |a: [f64; 3], z: [f64; 3]| pull.iter().any(|b| hits(b, a, z));
    let is_counter = |id: u64| counted.iter().any(|c| c.0 == id);
    for (id, h) in &heads {
        // a counter is kept by what it opens, below, wherever it stands
        if !points.contains(id) || is_counter(*id) {
            continue;
        }
        let o = origin_of(h);
        let here = o.is_some_and(|o| inside(o, o));
        // the 3D sky's camera stays only when an area takes its room in
        if spawnish(h.class()) && !(here && h.class().eq_ignore_ascii_case("sky_camera")) {
            continue;
        }
        if global(h) || here {
            keep.insert(*id);
        }
    }
    // the wiring, both ways, until nothing more joins; outputs may address things by their class
    let names: Vec<(u64, String)> = heads.iter().filter_map(|(id, h)| h.get("targetname").filter(|n| !n.is_empty()).map(|n| (*id, n.to_string()))).collect();
    let named = |v: &str| names.iter().any(|(_, n)| crate::outputs::names(v, n));
    let links: Vec<(u64, Vec<String>)> = heads.iter().map(|(id, h)| (*id, wired_to(h, &named))).collect();
    let outs: Vec<(u64, Vec<String>)> = heads.iter().map(|(id, h)| (*id, crate::outputs::rows(&h.conn).into_iter().map(|r| r.target).filter(|t| !t.is_empty() && !t.starts_with('!')).collect())).collect();
    let name_of = |id: u64| names.iter().find(|(i, _)| *i == id).map(|(_, n)| n.as_str());
    let addressed = |t: &str, id: u64| name_of(id).is_some_and(|n| crate::outputs::names(t, n));
    let by_class = |t: &str, id: u64| {
        let c = class_of(id);
        !c.is_empty() && crate::outputs::names(t, &c)
    };
    let mut by_link: Vec<u64> = Vec::new();
    let mut left_out: Vec<u64> = Vec::new();
    loop {
        let mut grew = false;
        for (id, h) in &heads {
            if keep.contains(id) || portal_ents.contains(id) || dropped.contains(id) {
                continue;
            }
            if counted.iter().any(|c| c.0 == *id) {
                let opens = crate::outputs::rows(&h.conn).into_iter().filter(|r| r.event.eq_ignore_ascii_case("OnHitMax")).any(|r| names.iter().any(|(i, n)| i != id && keep.contains(i) && crate::outputs::names(&r.target, n)));
                if opens {
                    keep.insert(*id);
                    by_link.push(*id);
                    grew = true;
                }
                continue;
            }
            // what only presses a counter is the counter's to count, not wiring the piece needs
            let mine = |v: &[(u64, Vec<String>)]| v.iter().find(|(i, _)| i == id).map(|(_, l)| l.clone()).unwrap_or_default();
            let to_kept = mine(&links).iter().any(|t| keep.iter().filter(|k| !is_counter(**k)).any(|k| addressed(t, *k))) || mine(&outs).iter().any(|t| keep.iter().filter(|k| !is_counter(**k)).any(|k| by_class(t, *k)));
            let from_kept = links.iter().any(|(i, l)| keep.contains(i) && l.iter().any(|t| addressed(t, *id))) || outs.iter().any(|(i, l)| keep.contains(i) && l.iter().any(|t| by_class(t, *id)));
            if !to_kept && !from_kept {
                continue;
            }
            if points.contains(id) && wiring(h) {
                keep.insert(*id);
                by_link.push(*id);
                grew = true;
            } else if from_kept && !left_out.contains(id) {
                left_out.push(*id);
            }
        }
        if !grew {
            break;
        }
    }
    let mut kept_points = 0;
    for &id in &points {
        if !keep.contains(&id) {
            d.put(id, None)?;
            continue;
        }
        kept_points += 1;
        let Some(e) = d.get(id) else { continue };
        let Some(o) = e.vec3("origin") else { continue };
        let of = o.map(|v| v as f64);
        let moved = by_link.contains(&id) || heads.iter().find(|(i, _)| *i == id).is_some_and(|(_, h)| global(h));
        // anything not well inside the sky walls would leak the map or sit in a wall: into the nearest area
        if !moved && in_room(&room, of, 1.0) {
            continue;
        }
        let into = |b: &[f64; 6]| {
            [0, 1, 2].map(|k| {
                let (lo, hi) = (b[k] + 8.0, b[k + 3] - 8.0);
                let v = o[k] as f64;
                (if lo <= hi { v.clamp(lo, hi) } else { (b[k] + b[k + 3]) / 2.0 }) as f32
            })
        };
        let c = room.iter().map(into).min_by(|a, b| {
            let d2 = |p: &[f32; 3]| (0..3).map(|k| (p[k] - o[k]).powi(2)).sum::<f32>();
            d2(a).total_cmp(&d2(b))
        });
        if let Some(c) = c.filter(|c| *c != o) {
            let mut e = e.clone();
            e.set("origin", crate::doc::fmt_vec3(c));
            d.put(id, Some(e))?;
        }
    }
    // what a kept counter opens is in the piece but not all its presses: the piece is for trying the place, so
    // the presses that are there are enough, and with none there it stands open from the start
    let mut notes = Vec::new();
    let sep = d.output_sep();
    for (id, before) in counted.iter().copied().filter(|c| keep.contains(&c.0)) {
        let Some(mut e) = d.get(id).cloned() else { continue };
        let hits: Vec<crate::outputs::Output> = crate::outputs::rows(&e.conn()).into_iter().filter(|r| r.event.eq_ignore_ascii_case("OnHitMax")).collect();
        let name = e.get("targetname").unwrap_or("").to_string();
        let now = presses_of(&d, &name);
        if now == before {
            continue;
        }
        let what = hits.iter().find_map(|r| d.heads().into_iter().find(|(_, h)| h.get("targetname").is_some_and(|n| crate::outputs::names(&r.target, n))).map(|(_, h)| crate::mech::shown_name(&h)));
        let what = what.unwrap_or_else(|| name.clone());
        if now == 0 {
            d.put(id, None)?;
            kept_points -= 1;
            let rows = at_start(&d, &hits, sep);
            if !rows.is_empty() {
                let mut a = crate::doc::Ent { kv: Vec::new(), subs: String::new() };
                a.set("classname", "logic_auto");
                a.set("origin", e.get("origin").unwrap_or("0 0 0"));
                a.set("spawnflags", "1");
                a.set_conn(&crate::outputs::splice("", &rows, nl_of(&d), sep));
                let aid = d.alloc_id();
                d.put(aid, Some(a))?;
                kept_points += 1;
            }
            notes.push(format!("«По счёту» у «{what}»: в кусок не попала ни одна кнопка или рычаг — в пробной сборке действие выполнится само в начале игры."));
        } else if e.get(crate::mechcount::MODE_KEY) == Some("all") || e.get("max").and_then(|m| m.trim().parse::<f64>().ok()) == Some(before as f64) {
            e.set("max", &now.to_string());
            d.put(id, Some(e))?;
            notes.push(format!("«По счёту» у «{what}»: в кусок попали {now} из {before} кнопок и рычагов — в пробной сборке хватит попавших."));
        }
    }
    let nl = d.line_break();
    for (a, z) in union_shell(&room, SEAL) {
        let sid = d.alloc_id();
        let sides: Vec<u64> = (0..6).map(|_| d.alloc_id()).collect();
        let t = crate::water::box_text(sid, &sides, a, z, "TOOLS/TOOLSSKYBOX", nl).replace("TOOLS/TOOLSNODRAW", "TOOLS/TOOLSSKYBOX");
        d.add_solid(sid, t, crate::doc::SolidOwner::World)?;
    }
    // the player starts in a room, whatever point was asked
    let sp = spawn.map(|v| v as f64);
    let start = match nearest(&room, sp) {
        Some(r) if !in_room(&room, sp, 1.0) => [0, 1, 2].map(|k| sp[k].clamp(room[r][k] + 16.0, (room[r][k + 3] - 16.0).max(room[r][k] + 16.0)) as f32),
        _ => spawn,
    };
    let id = d.alloc_id();
    let mut e = crate::doc::Ent { kv: Vec::new(), subs: String::new() };
    e.set("classname", "info_player_start");
    e.set("origin", crate::doc::fmt_vec3(start));
    e.set("angles", "0 0 0");
    d.put(id, Some(e))?;
    let left_out = left_out.iter().filter(|id| !keep.contains(id)).filter_map(|id| heads.iter().find(|(i, _)| i == id)).map(|(_, h)| h.get("targetname").filter(|n| !n.is_empty()).unwrap_or(h.class()).to_string()).collect();
    grown.sort_by_key(|g| g.0);
    let dropped_names = dropped.iter().filter_map(|id| heads.iter().find(|(i, _)| i == id)).map(|(_, h)| h.get("targetname").filter(|n| !n.is_empty()).unwrap_or(h.class()).to_string()).collect();
    Ok(Cut { text: d.render(), solids: kept_solids, entities: kept_points, linked: by_link.len(), left_out, fitted, grown, notes, portals: portals.len(), dropped: dropped_names })
}

/// The counter's actions done once at map start instead: a toggle becomes what it would do to a thing standing
/// at rest (a door opens, a lamp lights, a wheel starts), and an action the map already does at start to the same
/// thing is not done twice (two toggles would cancel).
fn at_start(d: &crate::doc::Doc, hits: &[crate::outputs::Output], sep: char) -> Vec<crate::outputs::Output> {
    let heads = d.heads();
    let class_of = |target: &str| heads.iter().find(|(_, h)| h.get("targetname").is_some_and(|n| crate::outputs::names(target, n))).map(|(_, h)| h.class().to_ascii_lowercase());
    let already: Vec<crate::outputs::Output> = heads
        .iter()
        .flat_map(|(_, h)| crate::outputs::rows(&h.conn))
        .filter(|r| r.event.eq_ignore_ascii_case("OnMapSpawn") || r.event.eq_ignore_ascii_case("OnNewGame"))
        .collect();
    let mut out: Vec<crate::outputs::Output> = Vec::new();
    for r in hits {
        let input = match (r.input.to_ascii_lowercase().as_str(), class_of(&r.target).as_deref()) {
            ("toggle", Some(c)) if c.starts_with("func_door") || c == "prop_door_rotating" || c == "func_movelinear" => "Open".to_string(),
            ("toggle", Some(c)) if c.starts_with("light") => "TurnOn".to_string(),
            ("toggle", Some("func_rotating")) => "Start".to_string(),
            _ => r.input.clone(),
        };
        let same_thing = |o: &crate::outputs::Output| o.target.eq_ignore_ascii_case(&r.target);
        if already.iter().any(|o| same_thing(o) && (o.input.eq_ignore_ascii_case(&input) || o.input.eq_ignore_ascii_case(&r.input))) || out.iter().any(|o| same_thing(o) && o.input.eq_ignore_ascii_case(&input)) {
            continue;
        }
        out.push(crate::outputs::Output { event: "OnMapSpawn".into(), input, sep, ..r.clone() });
    }
    out
}

/// The brushes of every whole shell the map is sealed with: floor, walls and ceiling.
fn shell_ids(d: &crate::doc::Doc) -> BTreeSet<u64> {
    let ps: Vec<Piece> = d
        .solids()
        .filter(|(_, o)| matches!(o, crate::doc::SolidOwner::World))
        .filter_map(|(id, _)| d.solid(id).filter(|t| shell_piece(t)).and_then(|t| solid_box(t).map(|(lo, hi)| Piece { id, text: String::new(), lo, hi })))
        .collect();
    let mut out = BTreeSet::new();
    for sh in shells(&ps) {
        let f = &ps[sh.floor];
        out.insert(f.id);
        out.extend(sh.walls.iter().map(|w| ps[*w].id));
        out.extend(ps.iter().filter(|p| near(p.lo[2], sh.top) && (0..2).all(|k| p.lo[k] <= f.lo[k] + 1.0 && p.hi[k] >= f.hi[k] - 1.0)).map(|p| p.id));
    }
    out
}

fn nl_of(d: &crate::doc::Doc) -> &'static str {
    d.line_break()
}

/// How far ground may reach: its sky wall stands right outside, at the engine's edge.
const GROUND_EDGE: f64 = 16384.0 - SEAL;

/// A sun aimed at a target is aimed by its angles instead, so it may stand anywhere: where its target was,
/// it points the same way.
fn aim_suns(d: &mut crate::doc::Doc) -> Result<(), String> {
    let suns: Vec<(u64, crate::doc::Ent)> = d
        .points()
        .filter(|(_, e)| e.class().eq_ignore_ascii_case("env_sun") && e.get("use_angles") != Some("1") && e.get("target").is_some_and(|t| !t.is_empty()))
        .map(|(id, e)| (id, e.clone()))
        .collect();
    for (id, mut e) in suns {
        let Some(o) = e.vec3("origin") else { continue };
        let name = e.get("target").unwrap_or_default().to_string();
        let Some(t) = d.points().find(|(_, x)| x.get("targetname").is_some_and(|n| n.eq_ignore_ascii_case(&name))).and_then(|(_, x)| x.vec3("origin")) else { continue };
        let v = [0, 1, 2].map(|k| (t[k] - o[k]) as f64);
        let flat = v[0].hypot(v[1]);
        if flat == 0.0 && v[2] == 0.0 {
            continue;
        }
        let pitch = (-v[2]).atan2(flat).to_degrees();
        let yaw = if flat == 0.0 { 0.0 } else { v[1].atan2(v[0]).to_degrees() };
        e.set("angles", format!("{} {} 0", crate::doc::fmt_num(pitch as f32), crate::doc::fmt_num(yaw as f32)));
        e.set("use_angles", "1");
        e.remove("target");
        d.put(id, Some(e))?;
    }
    Ok(())
}

/// Room left between the lowest ground or water and the floor of the map's shell.
const UNDER: f64 = 64.0;

fn materials(t: &str) -> impl Iterator<Item = &str> {
    t.lines().filter_map(|l| l.trim().strip_prefix("\"material\" \"").and_then(|r| r.strip_suffix('"')))
}

/// Every side a nodraw or sky tool texture, no displacement: a piece of the shell the map is sealed with.
fn shell_piece(t: &str) -> bool {
    !crate::brushedit::has_disp(t) && materials(t).all(|m| m.eq_ignore_ascii_case("TOOLS/TOOLSNODRAW") || m.eq_ignore_ascii_case("TOOLS/TOOLSSKYBOX"))
}

/// What the build did about ground and water below the map's floor.
#[derive(Debug, Clone, PartialEq)]
pub enum Under {
    /// Nothing is below the floor.
    Fine,
    /// The floor's top went from the first height to the second.
    Lowered(f64, f64),
    /// Ground or water went through a floor-like slab that is not part of a whole shell (floor, four walls, ceiling).
    NoShell,
    /// The floor cannot go low enough: the engine's lower edge, or another sealed room under the map.
    NoRoom,
}

impl Under {
    /// The line for the build window, in plain words.
    pub fn say(&self) -> Option<&'static str> {
        match self {
            Under::Fine => None,
            Under::Lowered(..) => Some("Земля или вода опущены ниже дна карты — для сборки дно опущено под них, файл карты не изменён."),
            Under::NoShell => Some(
                "Не нашёл дно карты — вода и земля ниже него в игру не попадут. Поднимите дно канавы и воду выше самого низа карты или закройте карту снизу целиком.",
            ),
            Under::NoRoom => Some(
                "Канава или вода слишком глубоко: ниже дно карты не опустить (там край мира или другая закрытая комната). То, что ниже, в игру не попадёт — сделайте канаву мельче.",
            ),
        }
    }

    /// The same for a map the generator builds: its shell comes from the generator and is not lowered.
    pub fn say_generated(&self) -> Option<&'static str> {
        match self {
            Under::Lowered(..) => Some(
                "Земля или вода опущены ниже дна карты. Эту карту собирает генератор, дно здесь не опускается — то, что ниже, в игру не попадёт. Поднимите дно канавы и воду.",
            ),
            other => other.say(),
        }
    }
}

struct Piece {
    id: u64,
    text: String,
    lo: [f64; 3],
    hi: [f64; 3],
}

/// A sealed box around the map: a floor slab, walls standing on it along all four edges up to one height,
/// and a ceiling over them.
struct Shell {
    floor: usize,
    walls: Vec<usize>,
    top: f64,
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 1.0
}

fn thin(p: &Piece) -> bool {
    p.hi[2] - p.lo[2] < (p.hi[0] - p.lo[0]).min(p.hi[1] - p.lo[1])
}

/// Every floor among the shell pieces that has a whole shell on it.
fn shells(ps: &[Piece]) -> Vec<Shell> {
    // pieces by the height of their underside, so a floor looks only at what starts at its own heights
    let mut by_bottom: std::collections::HashMap<i64, Vec<usize>> = std::collections::HashMap::new();
    for (i, p) in ps.iter().enumerate() {
        by_bottom.entry(p.lo[2].round() as i64).or_default().push(i);
    }
    let starting_at = |z: f64| {
        let k = z.round() as i64;
        (k - 1..=k + 1).filter_map(|k| by_bottom.get(&k)).flatten().copied().filter(move |&i| near(ps[i].lo[2], z))
    };
    let mut out = Vec::new();
    for (fi, f) in ps.iter().enumerate().filter(|(_, p)| thin(p)) {
        let mut at: Vec<usize> = starting_at(f.hi[2]).chain(starting_at(f.lo[2])).collect();
        at.sort_unstable();
        at.dedup();
        let on_floor: Vec<usize> = at
            .into_iter()
            .filter(|&i| {
                let p = &ps[i];
                i != fi
                    && p.hi[2] > f.hi[2] + 1.0
                    && (near(p.lo[2], f.hi[2]) || near(p.lo[2], f.lo[2]))
                    && {
                        // a wall stands on the floor or beside it, as thick as it is
                        let w = (p.hi[0] - p.lo[0]).min(p.hi[1] - p.lo[1]) + 1.0;
                        (0..2).all(|k| p.lo[k] >= f.lo[k] - w && p.hi[k] <= f.hi[k] + w)
                    }
            })
            .collect();
        let mut walls = Vec::new();
        let mut tops = Vec::new();
        let mut whole = true;
        // the four edges: x low, x high, y low, y high
        for (axis, high) in [(0, false), (0, true), (1, false), (1, true)] {
            let along = 1 - axis;
            let mut spans: Vec<(f64, f64, usize)> = on_floor
                .iter()
                .map(|&i| (i, &ps[i]))
                .filter(|(_, p)| {
                    let edge = if high { f.hi[axis] } else { f.lo[axis] };
                    near(if high { p.hi[axis] } else { p.lo[axis] }, edge) || near(if high { p.lo[axis] } else { p.hi[axis] }, edge)
                })
                .filter(|(_, p)| p.hi[axis] - p.lo[axis] < (f.hi[axis] - f.lo[axis]) / 4.0)
                .map(|(i, p)| (p.lo[along], p.hi[along], i))
                .collect();
            spans.sort_by(|a, b| a.0.total_cmp(&b.0));
            // a wall may stop where the walls across the corner stand
            let inset = spans.iter().map(|s| ps[s.2].hi[axis] - ps[s.2].lo[axis]).fold(0.0, f64::max) + 1.0;
            let (from, to) = (f.lo[along] + inset, f.hi[along] - inset);
            let mut reach = from;
            for s in &spans {
                if s.0 <= reach + 1.0 {
                    reach = reach.max(s.1);
                }
            }
            if spans.is_empty() || reach < to {
                whole = false;
                break;
            }
            for s in &spans {
                walls.push(s.2);
                tops.push(ps[s.2].hi[2]);
            }
        }
        if !whole {
            continue;
        }
        let top = tops.iter().copied().fold(f64::MIN, f64::max);
        if tops.iter().any(|t| !near(*t, top)) {
            continue;
        }
        let ceiling = starting_at(top).any(|i| (0..2).all(|k| ps[i].lo[k] <= f.lo[k] + 1.0 && ps[i].hi[k] >= f.hi[k] - 1.0));
        if ceiling {
            walls.sort_unstable();
            walls.dedup();
            out.push(Shell { floor: fi, walls, top });
        }
    }
    out
}

/// The ground stands on the floor slab of its shell, and displacements neither seal nor fill: ground dug
/// below that floor (a ditch, a pond) and water put there are outside the map. vbsp then drops the water
/// and vrad leaves that ground black, and a player walks on the floor over it. The copy that is built gets
/// the floor and the shell walls that stand on it lowered under the lowest such ground and water.
pub fn seal_under(path: &Path, text: String) -> Result<(String, Under), String> {
    let mut d = crate::doc::Doc::from_text(path.to_path_buf(), text.clone())?;
    let ps: Vec<Piece> = d
        .solids()
        .filter(|(_, o)| matches!(o, crate::doc::SolidOwner::World))
        .filter_map(|(id, _)| {
            let t = d.solid(id)?;
            if !shell_piece(t) {
                return None;
            }
            let (lo, hi) = solid_box(t)?;
            Some(Piece { id, text: t.to_string(), lo, hi })
        })
        .collect();
    // the displaced surfaces themselves, whatever block they were made from, and the water
    let mut ground: Vec<([f64; 3], [f64; 3])> = Vec::new();
    let mut water: Vec<([f64; 3], [f64; 3])> = Vec::new();
    for (id, _) in d.solids() {
        let Some(t) = d.solid(id) else { continue };
        if crate::brushedit::has_disp(t) {
            ground.extend(crate::terrain::patches_of(id, t).iter().map(|p| (p.lo, p.hi)));
        } else if materials(t).any(|m| crate::layers::of_world(m) == crate::layers::Layer::Water) {
            water.extend(solid_box(t));
        }
    }
    // a surface or water over this floor that reaches above its underside and starts under `top`
    let inside = |f: &Piece, b: &([f64; 3], [f64; 3]), top: f64| {
        let c = [(b.0[0] + b.1[0]) / 2.0, (b.0[1] + b.1[1]) / 2.0];
        c[0] > f.lo[0] && c[0] < f.hi[0] && c[1] > f.lo[1] && c[1] < f.hi[1] && b.1[2] > f.lo[2] && b.0[2] < top
    };
    let lowest = |f: &Piece, top: f64| ground.iter().chain(&water).filter(|b| inside(f, b, top)).map(|b| b.0[2]).fold(f64::MAX, f64::min);
    // the shell holding most of the ground and water; of equals the lowest
    let all = shells(&ps);
    let shell = all
        .iter()
        .map(|s| (s, ground.iter().chain(&water).filter(|b| inside(&ps[s.floor], b, s.top)).count()))
        .filter(|(_, n)| *n > 0)
        .max_by(|a, b| a.1.cmp(&b.1).then(ps[b.0.floor].hi[2].total_cmp(&ps[a.0.floor].hi[2])))
        .map(|(s, _)| s);
    let Some(shell) = shell else {
        // a floor-like slab the ground or water stands on and is dug through, with no whole shell to lower
        let area = |p: &Piece| (p.hi[0] - p.lo[0]) * (p.hi[1] - p.lo[1]);
        let slab = ps
            .iter()
            .filter(|p| thin(p) && ground.iter().chain(&water).any(|b| inside(p, b, f64::MAX) && b.1[2] > p.hi[2] - 1.0))
            .max_by(|a, b| area(a).total_cmp(&area(b)).then(b.hi[2].total_cmp(&a.hi[2])));
        let lost = slab.is_some_and(|f| lowest(f, f64::MAX) < f.hi[2] - 1.0);
        return Ok((text, if lost { Under::NoShell } else { Under::Fine }));
    };
    let f = &ps[shell.floor];
    let low = lowest(f, shell.top);
    if low >= f.hi[2] - 1.0 {
        return Ok((text, Under::Fine));
    }
    let thick = f.hi[2] - f.lo[2];
    let top = ((low - UNDER) / 16.0).floor() * 16.0;
    let bottom = top - thick;
    // the engine's world ends at -16384; another sealed room under the map (a 3D sky) must stay apart
    let ours = |i: usize| i == shell.floor || shell.walls.contains(&i);
    let blocked = bottom < -crate::app::newmap::ENGINE_LIMIT
        || ps.iter().enumerate().any(|(i, p)| !ours(i) && p.hi[2] > bottom && p.lo[2] < f.lo[2] && (0..2).all(|k| p.lo[k] < f.hi[k] && p.hi[k] > f.lo[k]));
    if blocked {
        return Ok((text, Under::NoRoom));
    }
    for (i, p) in ps.iter().enumerate() {
        let moved = if i == shell.floor {
            crate::water::move_coord(&p.text, 2, &[(f.hi[2], top), (f.lo[2], bottom)])
        } else if shell.walls.contains(&i) {
            let to = if near(p.lo[2], f.hi[2]) { top } else { bottom };
            crate::water::move_coord(&p.text, 2, &[(p.lo[2], to)])
        } else {
            continue;
        };
        d.put_solid(p.id, Some(moved.ok_or("brush text not understood")?))?;
    }
    Ok((d.render(), Under::Lowered(f.hi[2], top)))
}

/// Each build runs in a folder of its own under `<out>/.rh_build`, made new for it and removed after it; only the
/// finished map and the compilers' logs come out of it, by rename. Nothing else in the output folder, and nothing
/// beside the map, is written or deleted by a build.
const WORK: &str = ".rh_build";
/// Marks a work folder as made by a build: only such folders are ever removed.
const MARK: &str = ".rh_job";

/// A build's work folder, `<stamp>-<pid>-<k>`: its mark held open while the build runs, so no other build sweeps
/// it, and the folder removed when it is dropped, also on an error or a panic. A stand-in game folder in it points
/// into the game; the removal never goes through a link.
type Work = crate::gameview::Owned;

/// Names a build tries for its work folder: `<stamp>-<pid>-0` … `-99`.
const WORK_NAMES: u32 = 100;

/// `<ms since 1970>-<pid>-<k>`, exactly as `new_work` writes it.
fn work_name(n: &str) -> bool {
    use crate::gameview::field;
    let p: Vec<&str> = n.split('-').collect();
    matches!(p[..], [stamp, pid, k] if field(stamp, u64::MAX.into()) && field(pid, u32::MAX.into()) && field(k, (WORK_NAMES - 1).into()))
}

/// The work folders' root, refused when it is a link or lies in the game's own folder: builds make and remove
/// folders there.
fn work_root(out: &Path, game: &Path) -> Result<PathBuf, String> {
    let root = out.join(WORK);
    std::fs::create_dir_all(&root).map_err(|e| no_room(out, &e))?;
    let install = game.parent().unwrap_or(game);
    let real = |p: &Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    if !crate::gameview::plain_dir(&root) || within(&real(&root), &real(install)) {
        return Err(format!(
            "Папка сборки {} лежит в папке игры или ведёт в неё ссылкой: сборка не будет делать и удалять там свои временные папки. Выберите другую: «Настройки сборки» → «Другая папка…».",
            out.display()
        ));
    }
    Ok(root)
}

fn new_work(out: &Path, game: &Path) -> Result<Work, String> {
    let root = work_root(out, game)?;
    // leftovers of builds cut short by a crash or a power loss: our name, a day old, the mark held by nobody
    crate::gameview::sweep_named(&root, MARK, work_name);
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
    for k in 0..WORK_NAMES {
        match Work::create(&root, &format!("{stamp}-{}-{k}", std::process::id()), MARK) {
            Ok(w) => return Ok(w),
            // the folder must not have existed
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(no_room(out, &e)),
        }
    }
    Err(no_room(out, &std::io::Error::from(std::io::ErrorKind::AlreadyExists)))
}

fn no_room(out: &Path, e: &std::io::Error) -> String {
    use std::io::ErrorKind as K;
    crate::wlog!("папка сборки {}: {e}", out.display());
    let why = match e.kind() {
        K::PermissionDenied => "нет прав на запись".to_string(),
        K::AlreadyExists | K::NotADirectory => "на пути к ней лежит файл, а не папка".to_string(),
        K::StorageFull | K::QuotaExceeded => "на диске нет места".to_string(),
        K::NotFound => "нет такого диска или папки".to_string(),
        _ => format!("ошибка системы: {e}"),
    };
    format!("В папку сборки {} не записать ({why}). Выберите другую: «Настройки сборки» → «Другая папка…».", out.display())
}

/// The map's name in the game when it is not the file's own, for the build window.
pub fn renamed(map: &Path, name: &str) -> Option<String> {
    let stem = map.file_stem()?.to_string_lossy().to_lowercase();
    (stem != name).then(|| name.to_string())
}

/// vbsp's log of the published `<name>.bsp`, beside it.
pub fn vbsp_log_name(name: &str) -> String {
    format!("{name}.vbsp.log")
}

/// The compilers' logs into the output folder, then the work folder away.
fn close_work(work: Work, out: &Path, name: &str) {
    for f in ["vbsp.log", "vvis.log", "vrad.log", &format!("{name}.log"), &format!("{name}.lin")] {
        let p = work.join(f);
        if p.is_file() {
            let _ = std::fs::rename(&p, out.join(f));
        }
    }
    drop(work);
}

/// `to` replaced by `from` only once the new file is whole: a copy beside it, then a rename over it.
pub(crate) fn replace_with_copy(from: &Path, to: &Path) -> std::io::Result<()> {
    if let Some(d) = to.parent() {
        std::fs::create_dir_all(d)?;
    }
    let ext = to.extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_default();
    let part = to.with_extension(format!("{ext}.rh_part"));
    let r = std::fs::copy(from, &part).and_then(|n| if n == std::fs::metadata(from)?.len() { Ok(()) } else { Err(std::io::Error::other("копия неполная")) });
    match r.and_then(|_| std::fs::rename(&part, to)) {
        Ok(()) => Ok(()),
        Err(e) => {
            let _ = std::fs::remove_file(&part);
            Err(e)
        }
    }
}

/// Starts the build; the build window follows the returned job. `area` cuts the map to a box first.
pub fn start(world: &mut World, req: &CompileReq, area: Option<(Vec<[f32; 6]>, [f32; 3])>) -> Result<Value, String> {
    let mode = req.mode.clone().unwrap_or_else(|| "draft".into());
    let r = begin(world, req, area);
    match &r {
        Ok(_) => crate::wlog!("сборка «{mode}» начата"),
        Err(e) => crate::wlog!("сборка «{mode}» не начата: {e}"),
    }
    r
}

fn begin(world: &mut World, req: &CompileReq, area: Option<(Vec<[f32; 6]>, [f32; 3])>) -> Result<Value, String> {
    let mode = req.mode.clone().unwrap_or_else(|| "draft".into());
    // switched-on build areas cut even a «Полная» to a piece of the map, and a piece gets no navigation
    let nav = crate::buildnav::Step::asked(req.nav.unwrap_or(false), if area.is_some() { "area" } else { &mode });
    // the game holds the built map while it takes reflections; a new build would race it for the same file
    if crate::cubemaps::busy() {
        return Err("Игра сейчас снимает отражения в этой карте. Дождитесь, пока она закроется, и соберите снова.".into());
    }
    if mode == "area" && area.is_none() {
        return Err("для «Области» нужен кусок карты".into());
    }
    let install = req.install.unwrap_or(false);
    let launch = install && req.launch.unwrap_or(false);
    let gentle = req.gentle.unwrap_or(false);
    let Some((_, s)) = current(world) else { return Err("the map is not loaded".into()) };
    let mut setup = s.map_err(|m| m.iter().map(|m| m.ru.clone()).collect::<Vec<_>>().join(" "))?;
    setup.tie_key = crate::cmds::keys_text(crate::cmds::Cmd::TieEntity, world.resource::<crate::settings::Settings>());
    let source = world.resource::<Editor>().doc.path.clone();
    let published = setup.out.join(format!("{}.bsp", setup.name));
    let target = install.then(|| install_dir(&setup).join(format!("{}.bsp", setup.name)));
    if let Some(t) = &target {
        if parts(t) == parts(&published) || parts(t) == parts(&source) {
            return Err(format!("Папка «в игру» {} — это папка сборки или папка карты. Укажите папку игры в «Настройки сборки».", t.display()));
        }
    }
    let work = new_work(&setup.out, &setup.game)?;
    if let Err(e) = reach(&mut setup, &work) {
        close_work(work, &setup.out, &setup.name);
        return Err(e);
    }
    let base = work.join(&setup.name);
    if parts(&base.with_extension("vmf")) == parts(&source) {
        close_work(work, &setup.out, &setup.name);
        return Err("сборка писала бы в файл карты".into());
    }
    // the floor search and the cut read the whole map: done in the build's thread, the window opens at once
    let text = world.resource::<Editor>().doc.render();
    setup.attics = has_roof_part(&text) && world.get_resource::<crate::brushes::Brushes>().map_or(0, |b| b.info.len()) <= ATTICS_MAX;
    let sky_room = crate::sky3d::room_box(world);
    let cut = area.as_ref().map(|(b, spawn)| json!({"box": bound(b), "parts": b, "spawn": spawn}));
    let game_root = setup.game.parent().map(Path::to_path_buf);
    let prepared = unpack_addon_models(world, &work.join(".rh_addon_models"));
    match prepared {
        Ok(n) if n > 0 => setup.search.push(work.join(".rh_addon_models")),
        Ok(_) => {}
        Err(e) => {
            close_work(work, &setup.out, &setup.name);
            return Err(e);
        }
    }
    let (copies, slot_files, slot_props, slot_notes) = slot_copies(world);
    let prop_light = crate::proplight::gather(world);
    let slot_search_lease = match stage_slot_copies(&setup, &source, work.path(), &copies, &slot_files) {
        Ok(Some((root, lease))) => {
            setup.search.push(root);
            lease
        }
        Ok(None) => None,
        Err(e) => {
            close_work(work, &setup.out, &setup.name);
            return Err(e);
        }
    };
    drop(copies);
    let own = crate::content::pack_files(world);
    let held = crate::content::workshop_held(world);
    let vfs = world.get_resource::<crate::assets::Lib>().map(|l| l.vfs.clone());
    let mut stages: Vec<String> = vec!["vbsp".into(), "vvis".into(), "vrad".into()];
    if !own.is_empty() || vfs.is_some() {
        stages.push("pack".into());
    }
    if install {
        stages.push("install".into());
    }
    // the trail of the last build is about the map as it was then
    crate::leak::set(None);
    let state = Arc::new(Mutex::new(JobState { area_names: req.area_names.clone().unwrap_or_default(), ..Default::default() }));
    {
        let mut s = state.lock().unwrap();
        s.estimate = saved_times(&setup.out, &mode, &stages);
        s.stages = stages;
        s.game_name = renamed(&source, &setup.name);
        s.log_dir = Some(work.path().to_path_buf());
        s.why = match &target {
            Some(t) => format!("в папку {}, затем в игру: {}", setup.out.display(), t.display()),
            None => format!("в папку {}", setup.out.display()),
        };
        if !setup.skipped.is_empty() {
            s.lines.push(format!("сборка не читает VPK и GMA из проекта: {}", setup.skipped.join(", ")));
        }
        for n in slot_notes {
            s.lines.push(format!("внимание: {n}"));
            s.notes.push(n);
        }
    }
    let st = state.clone();
    let m = mode.clone();
    let nav_follows = nav.pending();
    let spawned = std::thread::Builder::new()
        .name("plain-build".into())
        .spawn(move || {
            let mut setup = setup;
            // the map's own files as they are now: one changed or removed while the compilers run is packed as it was
            let own = snapshot(&own);
            let text = match crate::slots::retarget(&source, text, &slot_props) {
                Ok(t) => t,
                Err(e) => {
                    let mut s = st.lock().unwrap();
                    s.error = Some(json!({"stage": "vbsp", "ru": format!("Модели с заменёнными материалами не подставились в карту: {e}"), "line": e}));
                    s.exit = Some(1);
                    drop(s);
                    drop(slot_search_lease);
                    close_work(work, &setup.out, &setup.name);
                    return;
                }
            };
            let text = match &prop_light {
                Some(input) => {
                    let plan = crate::proplight::plan(input, &crate::proplight::illum_reader(vfs.as_deref()));
                    match crate::proplight::say(&plan) {
                        None => text,
                        Some(line) => match crate::proplight::stage(&source, text.clone(), &plan) {
                            Ok(t) => {
                                st.lock().unwrap().lines.push(line);
                                t
                            }
                            Err(e) => {
                                crate::wlog!("свет моделей для сборки: {e}");
                                text
                            }
                        },
                    }
                }
                None => text,
            };
            // only vbsp++ is told where else to look for materials
            let (text, short_files) = match vfs.as_deref().filter(|_| is_pp(&setup.tools[0])) {
                Some(v) => crate::shortmat::stage(text, &setup.name, &|m| crate::material::param(v, m, "$envmap"), &|m| {
                    v.read(&format!("materials/{}.vmt", crate::vfs::normalize(m).trim_start_matches("materials/").trim_end_matches(".vmt")))
                }),
                None => (text, Vec::new()),
            };
            if !short_files.is_empty() {
                let root = work.path().join(".rh_short");
                let wrote = short_files.iter().try_for_each(|(rel, bytes)| {
                    let p = root.join(rel);
                    std::fs::create_dir_all(p.parent().unwrap_or(&root)).and_then(|_| std::fs::write(&p, bytes))
                });
                match wrote {
                    Ok(()) => setup.search.push(root),
                    Err(e) => crate::wlog!("короткие имена материалов для сборки: {e}"),
                }
            }
            let code = match prepare(&st, &source, text, area, &base) {
                Ok(None) => -1,
                Ok(Some(_scaled_static_props)) => {
                    let slot_expect = SlotExpectations::from_files(&slot_files);
                    let mut packed_extra = slot_files;
                    match scale::preflight_scaled_static_props(
                        &st,
                        &mut setup,
                        &work,
                        &base,
                        &source,
                        gentle,
                        &own,
                        &slot_props,
                        vfs.as_deref(),
                        &held,
                        &mut packed_extra,
                    ) {
                        Ok(None) => -1,
                        Ok(Some(preflight)) => {
                            let scale::PreflightResult { scaled_static_props, search_lease, mut expected } = preflight;
                            if let Err(e) = merge_slot_expectations(&base.with_extension("vmf"), &slot_expect, &packed_extra, &mut expected) {
                                drop(search_lease);
                                st.lock().unwrap().error = Some(json!({"stage": "vbsp", "ru": e, "line": ""}));
                                1
                            } else {
                                setup.scaled_static_props = scaled_static_props;
                                if let Some(v) = vfs.as_deref() {
                                    match crate::content::glow::write_beside(&base, v) {
                                        Ok(g) if !g.is_empty() => {
                                            let names: Vec<String> = g.iter().map(|g| crate::content::material_title(&g.material).unwrap_or_else(|| g.material.clone())).collect();
                                            st.lock().unwrap().lines.push(format!("Светят вокруг: {}", names.join(", ")));
                                        }
                                        Ok(_) => {}
                                        Err(e) => {
                                            crate::wlog!("свечение своих текстур: {e}");
                                            let line = format!("Светящиеся текстуры не будут освещать вокруг: {e}");
                                            let mut s = st.lock().unwrap();
                                            s.lines.push(line.clone());
                                            s.note = Some((line, true));
                                        }
                                    }
                                }
                                // removed when dropped, also if the build panics; `search_lease` and
                                // `slot_search_lease` outlive `stand_in`, `build` (compilers + packing),
                                // and `drop(view)` before being dropped
                                let view = stand_in(&st, &mut setup, &work);
                                packed_extra.extend(short_files);
                                let code = build(&st, &setup, &source, sky_room, &work, &base, &m, gentle, &own, &packed_extra, vfs.as_deref(), &held, target.as_deref(), game_root.as_deref(), nav_follows, &expected);
                                drop(view);
                                drop(search_lease);
                                code
                            }
                        }
                        Err(e) => {
                            st.lock().unwrap().error = Some(json!({"stage": "vbsp", "ru": e, "line": ""}));
                            1
                        }
                    }
                }
                Err(e) => {
                    st.lock().unwrap().error = Some(json!({"stage": "vbsp", "ru": e, "line": ""}));
                    1
                }
            };
            drop(slot_search_lease);
            close_work(work, &setup.out, &setup.name);
            let mut s = st.lock().unwrap();
            s.log_dir = Some(setup.out.clone());
            let how =if s.cancelled { "отменена".to_string() } else if code == 0 { "готова".to_string() } else { format!("не удалась, код {code}") };
            crate::wlog!("сборка «{m}» {how}{}", s.error.as_ref().and_then(|e| e.get("ru")).and_then(|x| x.as_str()).map(|e| format!(": {e}")).unwrap_or_default());
            s.exit = Some(code);
        })
        .map_err(|e| e.to_string());
    spawned?;
    let mut b = world.resource_mut::<BuildUi>();
    b.job = Some(Job { mode: mode.clone(), pid: 0, started: Instant::now(), launch, launched: None, state, nav });
    b.dialog = false;
    b.show_job = true;
    Ok(json!({"started": true, "mode": mode, "plain": true, "install": install, "launch": launch, "area": cut}))
}

/// Sandbox per-entity physgun policy key (`GM:EntityKeyValue` checks exact lowercase `"gmod_allowphysgun"`).
const GMOD_ALLOWPHYSGUN_KEY: &str = "gmod_allowphysgun";

/// Prepares staged VMF text for stationary fallback props before compilers run:
/// - Fast no-marker path skips parsing when `rh_still` does not appear.
/// - For staged point entities carrying `rh_still` (case-insensitive):
///   - Valid `things::is_still_override` rows receive a single exact lowercase
///     `gmod_allowphysgun` = `"0"` (removing any prior casing/duplicate aliases) and have
///     `rh_still` stripped.
///   - Invalid, stale, or conflicted rows carrying `rh_still` only have `rh_still` stripped
///     without adding or modifying `gmod_allowphysgun`.
/// - All other entities, comments, connections, `editor` subblocks, and `gmod_allowtools`
///   remain untouched.
fn stage_still_props(path: &Path, text: String) -> Result<String, String> {
    let key = crate::things::STILL_KEY.as_bytes();
    if !text.as_bytes().windows(key.len()).any(|w| w.eq_ignore_ascii_case(key)) {
        return Ok(text);
    }
    let mut doc = crate::doc::Doc::from_text(path.to_path_buf(), text)?;
    let updates: Vec<(u64, crate::doc::Ent)> = doc
        .points()
        .filter_map(|(id, ent)| {
            if !ent.kv.iter().any(|(k, _)| k.eq_ignore_ascii_case(crate::things::STILL_KEY)) {
                return None;
            }
            let still_override = crate::things::is_still_override(ent);
            let mut next = ent.clone();
            next.remove(crate::things::STILL_KEY);
            if still_override {
                next.remove(GMOD_ALLOWPHYSGUN_KEY);
                next.set(GMOD_ALLOWPHYSGUN_KEY, "0");
            }
            Some((id, next))
        })
        .collect();
    if updates.is_empty() {
        return Ok(doc.source().to_string());
    }
    for (id, ent) in updates {
        doc.put(id, Some(ent))?;
    }
    Ok(doc.render())
}

/// The copy of the map the compilers get: the floor lowered under dug ground, the area cut out. `None` when the
/// build was cancelled meanwhile: nothing is written then. Otherwise whether the staged VMF has scaled static props.
fn prepare(st: &Arc<Mutex<JobState>>, source: &Path, text: String, area: Option<(Vec<[f32; 6]>, [f32; 3])>, base: &Path) -> Result<Option<bool>, String> {
    // no compiler runs yet, so a cancel is only this flag
    let cancelled = || st.lock().unwrap().cancelled;
    if cancelled() {
        return Ok(None);
    }
    let text = stage_still_props(source, crate::shape::strip_records(&text))?;
    let (text, lowered) = seal_under(source, text)?;
    let mut text = crate::build::with_light_covers(source, text)?;
    if lowered != Under::Fine {
        crate::wlog!("дно карты для сборки: {lowered:?}");
    }
    if let Some(line) = lowered.say() {
        let mut s = st.lock().unwrap();
        s.lines.push(line.to_string());
        s.note = Some((line.to_string(), !matches!(lowered, Under::Lowered(..))));
    }
    if cancelled() {
        return Ok(None);
    }
    if let Some((b, spawn)) = area {
        let cut = cut_area(source, text, &b, spawn)?;
        text = cut.text;
        let names = st.lock().unwrap().area_names.clone();
        let grown: Vec<Value> = cut.grown.iter().map(|(i, what, cut, past)| json!({"name": names.get(*i), "what": what, "cut": cut, "past": past})).collect();
        st.lock().unwrap().area = Some(json!({"ev": "area", "box": bound(&b), "parts": b, "spawn": spawn, "solids": cut.solids, "entities": cut.entities, "linked": cut.linked, "left_out": cut.left_out, "fitted": cut.fitted, "grown": grown, "notes": cut.notes, "portals": cut.portals, "dropped": cut.dropped}));
        let mut s = st.lock().unwrap();
        for n in cut.notes {
            s.lines.push(n.clone());
            s.note = Some(match s.note.take() {
                Some((old, warn)) => (format!("{old} {n}"), warn),
                None => (n, false),
            });
        }
    }
    if cancelled() {
        return Ok(None);
    }
    let scaled_static_props = has_scaled_static_prop(&text);
    std::fs::write(base.with_extension("vmf"), text).map_err(|e| format!("{}: {e}", base.display()))?;
    Ok(Some(scaled_static_props))
}

/// The game's own compilers see only their game folder: when the map brings content of its own (or the project
/// mounts more), they get the stand-in of `gameview` instead. tools++ takes the folders as search paths.
fn stand_in(st: &Arc<Mutex<JobState>>, setup: &mut Setup, work: &Path) -> Option<crate::gameview::StandIn> {
    if setup.search.is_empty() || setup.tools.iter().all(|t| is_pp(t)) {
        return None;
    }
    match crate::gameview::make(&setup.game, &setup.search, work) {
        Ok(s) => {
            setup.view = Some(s.path().to_path_buf());
            Some(s)
        }
        Err(e) => {
            let mut s = st.lock().unwrap();
            s.lines.push(format!("программы игры не увидят свои материалы и модели карты: {e}"));
            // every place was tried, the last one copying the game's VPKs: what is left is a full or locked disk
            s.notes.push(format!(
                "Сборка не смогла подготовить папку игры для программ сборки, и модели из дополнений и свои материалы карты могут не попасть в карту. Ей нужен примерно 1 ГБ свободного места во временной папке ({}). Освободите место и соберите снова.",
                std::env::temp_dir().display()
            ));
            None
        }
    }
}

/// What vrad had to light in a BSP and what it wrote.
#[derive(Debug, PartialEq)]
struct Light {
    /// Bytes of baked light: LDR (lump 8) and HDR (lump 53) together.
    bytes: u64,
    /// Faces that take a lightmap: not sky, nodraw or nolight; every displacement.
    faces: u64,
}

/// Faces (lump 7, else the HDR set in lump 58, 56 bytes each) whose texinfo (lump 6, 72 bytes, flags at 64) takes
/// light. A map of only the sky shell and nodraw has none, and vrad rightly writes no light for it.
fn lit_faces(faces: &[u8], texinfo: &[u8]) -> u64 {
    const SURF_NO_LIGHTMAP: i32 = 0x2 | 0x4 | 0x80 | 0x400;
    let at = |b: &[u8], i: usize| [b[i], b[i + 1]];
    let flags: Vec<i32> = texinfo.chunks_exact(72).map(|t| i32::from_le_bytes(t[64..68].try_into().unwrap())).collect();
    faces
        .chunks_exact(56)
        .filter(|f| {
            let (tex, disp) = (i16::from_le_bytes(at(f, 10)), i16::from_le_bytes(at(f, 12)));
            disp >= 0 || usize::try_from(tex).ok().and_then(|t| flags.get(t)).is_some_and(|fl| fl & SURF_NO_LIGHTMAP == 0)
        })
        .count() as u64
}

/// The light vrad wrote into a BSP and the faces it had to light, each lump checked to lie in the file.
fn light_of(bsp: &Path) -> Result<Light, String> {
    // ident, version, 64 lumps of 16 bytes, map revision
    const HEAD: usize = 8 + 64 * 16 + 4;
    let mut f = std::fs::File::open(bsp).map_err(|e| e.to_string())?;
    let size = f.metadata().map_err(|e| e.to_string())?.len();
    let mut head = [0u8; HEAD];
    f.read_exact(&mut head).map_err(|_| "файл короче заголовка".to_string())?;
    if &head[..4] != b"VBSP" {
        return Err("это не файл карты".into());
    }
    let word = |at: usize| u32::from_le_bytes(head[at..at + 4].try_into().unwrap()) as u64;
    // Source 2006–2013 maps; Garry's Mod writes 20
    if !(19..=21).contains(&word(4)) {
        return Err(format!("версия файла карты {} не та", word(4)));
    }
    let place = |i: usize| -> Result<(u64, u64), String> {
        let (ofs, len) = (word(8 + i * 16), word(12 + i * 16));
        if len > 0 && (ofs < HEAD as u64 || ofs + len > size) {
            return Err(format!("раздел {i} выходит за файл"));
        }
        Ok((ofs, len))
    };
    let mut read = |i: usize| -> Result<Vec<u8>, String> {
        let (ofs, len) = place(i)?;
        let mut b = vec![0u8; len as usize];
        std::io::Seek::seek(&mut f, std::io::SeekFrom::Start(ofs)).map_err(|e| e.to_string())?;
        f.read_exact(&mut b).map_err(|e| e.to_string())?;
        Ok(b)
    };
    let bytes = place(8)?.1 + place(53)?.1;
    let texinfo = read(6)?;
    let faces = match read(7)? {
        f if f.is_empty() => read(58)?,
        f => f,
    };
    Ok(Light { bytes, faces: lit_faces(&faces, &texinfo) })
}

/// The map was built with the draft's light: baked light without its HDR set (lump 53), which only «Полная» bakes.
pub fn draft_light(bsp: &Path) -> bool {
    let mut head = [0u8; 8 + 64 * 16];
    let ok = std::fs::File::open(bsp).and_then(|mut f| f.read_exact(&mut head)).is_ok();
    let len = |i: usize| u32::from_le_bytes(head[12 + i * 16..16 + i * 16].try_into().unwrap());
    ok && &head[..4] == b"VBSP" && len(8) > 0 && len(53) == 0
}

/// A light vrad bakes: the sun or a lamp of the map.
fn has_lights(vmf: &str) -> bool {
    vmf.lines().filter(|l| !l.trim_start().starts_with("//")).any(|l| {
        let q: Vec<&str> = l.trim().split('"').collect();
        q.len() >= 4 && q[1].eq_ignore_ascii_case("classname") && ["light", "light_spot", "light_environment"].iter().any(|c| q[3].eq_ignore_ascii_case(c))
    })
}

/// The material a vbsp line says is missing: «material "x" not found.» (the game's), «Failed to find material on
/// disk: x» (vbsp++).
fn missing_material(line: &str) -> Option<&str> {
    let l = line.trim();
    if let Some(m) = l.strip_prefix("Failed to find material on disk:") {
        return Some(m.trim()).filter(|m| !m.is_empty());
    }
    let q: Vec<&str> = l.split('"').collect();
    (q.len() >= 3 && q[0].trim().eq_ignore_ascii_case("material") && q[2].trim().eq_ignore_ascii_case("not found.") && !q[1].is_empty()).then(|| q[1])
}

/// The missing materials of vbsp's lines, each once.
fn missing_materials(vbsp: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for m in vbsp.iter().filter_map(|l| missing_material(l)) {
        if !out.iter().any(|o| o.eq_ignore_ascii_case(m)) {
            out.push(m.to_string());
        }
    }
    out
}

/// vrad ran to the end and wrote no light although the map has some: the sentence for the build window. vrad (the game's
/// and tools++ alike) does that, without a word, when vbsp did not find a material that takes light.
fn unlit(vmf: &str, light: &Light, vbsp: &[String]) -> Option<String> {
    if light.bytes != 0 || light.faces == 0 || !has_lights(vmf) {
        return None;
    }
    let miss = missing_materials(vbsp);
    let why = match miss.as_slice() {
        [] => "Программа света не назвала причину — подробности в журнале сборки (vrad.log).".to_string(),
        [m] => format!("Программы сборки не нашли материал «{m}»: проверьте, что его файлы есть в игре или в папке карты, и соберите снова."),
        [m, rest @ ..] => format!(
            "Программы сборки не нашли материал «{m}» и ещё {}: проверьте, что их файлы есть в игре или в папке карты, и соберите снова.",
            crate::names::count(rest.len(), "материал", "материала", "материалов")
        ),
    };
    Some(format!("Свет не посчитан: карта собралась без освещения, в игре она будет тёмной. {why}"))
}

/// The map's own files read once, at the start of a build: (path in the map, bytes or why they did not read).
type Snapshot = Vec<(String, Result<Vec<u8>, String>)>;

fn snapshot(own: &[(String, PathBuf)]) -> Snapshot {
    own.iter().map(|(rel, p)| (rel.clone(), std::fs::read(p).map_err(|e| format!("{}: {e}", p.display())))).collect()
}

/// What goes into the map's pak from a snapshot; the first file that did not read stops it.
fn snapshot_files(own: &Snapshot) -> Result<Vec<(String, Vec<u8>)>, String> {
    own.iter().map(|(rel, b)| b.clone().map(|b| (rel.clone(), b))).collect()
}

/// The compilers, packing, publishing and install of one build in its work folder; the exit code.
#[allow(clippy::too_many_arguments)]
fn build(st: &Arc<Mutex<JobState>>, setup: &Setup, source: &Path, sky_room: Option<crate::leak::Bounds>, work: &Path, base: &Path, m: &str, gentle: bool, own: &Snapshot, slot_files: &[(String, Vec<u8>)], vfs: Option<&crate::vfs::Vfs>, held: &BTreeSet<String>, target: Option<&Path>, game_root: Option<&Path>, nav_follows: bool, expected: &scale::ScaledExpectations) -> i32 {
    let t0 = Instant::now();
    let mut vbsp_lines = Vec::new();
    if setup.scaled_static_props && !is_pp(&setup.tools[0]) {
        let mut s = st.lock().unwrap();
        s.lines.push(format!("внимание: {STOCK_STATIC_PROP_SCALE_WARN}"));
        s.notes.push(STOCK_STATIC_PROP_SCALE_WARN.to_string());
    }
    for (k, stage) in ["vbsp", "vvis", "vrad"].iter().enumerate() {
        if st.lock().unwrap().cancelled {
            return -1;
        }
        {
            let mut s = st.lock().unwrap();
            s.current = Some(stage.to_string());
            s.stage_started = Some(Instant::now());
        }
        let t = Instant::now();
        let requested_v11 = k == 0 && setup.scaled_static_props && is_pp(&setup.tools[0]);
        let a = args(setup, k, m, base, gentle);
        st.lock().unwrap().lines.push(format!("{} {}", setup.tools[k].display(), a.join(" ")));
        let r = run(st, stage, &setup.tools[k], &a, &work.join(format!("{stage}.log")), gentle);
        let mut s = st.lock().unwrap();
        match r {
            Err(e) => {
                s.error = Some(json!({"stage": stage, "ru": format!("Не запустилась программа сборки: {e}"), "line": e}));
                return 1;
            }
            Ok((code, lines)) => {
                if s.cancelled {
                    return -1;
                }
                // the compilers exit non-zero on a real error; «Error! … Deleted.» and plane culling go on.
                // A leak still writes a map, without visibility.
                let bad = says_leaked(&lines);
                if code != 0 || bad || (k == 0 && !base.with_extension("bsp").is_file()) {
                    let mut e = explain_with_format(stage, &lines, base, &setup.tie_key, requested_v11);
                    // where close_work puts it when the build ends
                    e["log"] = json!(setup.out.join(format!("{stage}.log")).display().to_string());
                    if bad {
                        let lin = std::fs::read_to_string(base.with_extension("lin")).ok();
                        let vmf = std::fs::read_to_string(base.with_extension("vmf")).ok();
                        if let Some(t) = crate::leak::after_build(source, lin.as_deref(), vmf.as_deref(), sky_room, e["portal"].as_bool().unwrap_or(false)) {
                            e["hole"] = json!(t.pts[t.hole]);
                            e["trail"] = json!(t.pts.len());
                            if t.thing_outside() {
                                e["outside"] = json!(true);
                                e["ru"] = json!(outside_words(e["thing"].as_str()));
                            }
                        }
                    }
                    s.error = Some(e);
                    return if code == 0 { 1 } else { code };
                }
                if requested_v11 {
                    if let Some(ru) = check_static_prop_format(&base.with_extension("bsp")) {
                        s.error = Some(json!({"stage": stage, "ru": ru, "line": ""}));
                        return 1;
                    }
                }
                if k == 0 && !expected.models.is_empty() {
                    if let Some(ru) = check_scaled_static_props(&base.with_extension("bsp"), &expected.models) {
                        crate::wlog!("подготовленные модели после vbsp: {ru}");
                        s.error = Some(json!({"stage": stage, "ru": ru, "line": ""}));
                        return 1;
                    }
                }
                // what the compiler threw away and went on: said in words, a few of each
                let mut said: Vec<String> = Vec::new();
                let seen = setup.view.is_some() || is_pp(&setup.tools[0]);
                for l in &lines {
                    let ru = vfs.and_then(|v| refused_model(l, v, seen)).or_else(|| say_line(l, &setup.tie_key));
                    if let Some(ru) = ru.filter(|r| !said.contains(r)) {
                        said.push(ru);
                    }
                }
                let more = said.len().saturating_sub(5);
                for ru in said.into_iter().take(5) {
                    s.lines.push(format!("внимание: {ru}"));
                    s.notes.push(ru);
                }
                if more > 0 {
                    s.lines.push(format!("и ещё {more} таких предупреждений — в журнале"));
                }
                s.done.insert(stage.to_string(), (t.elapsed().as_secs_f64() * 10.0).round() / 10.0);
                if k == 0 {
                    vbsp_lines = lines;
                }
            }
        }
    }
    let bsp = base.with_extension("bsp");
    let vmf = std::fs::read_to_string(base.with_extension("vmf")).unwrap_or_default();
    let light = match light_of(&bsp) {
        Ok(l) => l,
        Err(e) => {
            crate::wlog!("свет не проверить: {}: {e}", bsp.display());
            st.lock().unwrap().error = Some(json!({"stage": "vrad", "ru": format!("Карта собралась, но её файл не читается ({e}), и свет в ней не проверить. Соберите снова; если повторится, откройте журнал сборки (vrad.log)."), "line": ""}));
            return 1;
        }
    };
    if let Some(ru) = unlit(&vmf, &light, &vbsp_lines) {
        let line = vbsp_lines.iter().find(|l| missing_material(l).is_some()).cloned().unwrap_or_default();
        crate::wlog!("свет не посчитан: {ru}");
        st.lock().unwrap().error = Some(json!({"stage": "vrad", "ru": ru, "line": line, "log": setup.out.join("vrad.log").display().to_string()}));
        return 1;
    }
    // the model copies of «Материалы модели» and generated scaled static prop variants go in first: the walk below
    // reads them from the map itself and brings what they name, the swapped materials and the model's own
    if let Err(e) = crate::content::pak::add(&bsp, slot_files) {
        st.lock().unwrap().error = Some(json!({"stage": "pack", "ru": format!("Подготовленные модели не упаковались в карту: {e}"), "line": e}));
        return 1;
    }
    if st.lock().unwrap().cancelled {
        return -1;
    }
    if !own.is_empty() || vfs.is_some() {
        {
            let mut s = st.lock().unwrap();
            s.current = Some("pack".into());
            s.stage_started = Some(Instant::now());
        }
        let t = Instant::now();
        let skip: BTreeSet<String> = own.iter().map(|(rel, _)| crate::vfs::normalize(rel)).collect();
        // the own files go in before the walk: it reads materials from the map first, so what it follows is the
        // snapshot that ships, not a file changed on disk since the build began
        let own_bytes_in: u64 = own.iter().filter_map(|(_, b)| b.as_ref().ok()).map(|b| b.len() as u64).sum();
        if let Err(e) = snapshot_files(own).and_then(|f| crate::content::pak::add(&bsp, &f)) {
            st.lock().unwrap().error = Some(json!({"stage": "pack", "ru": format!("Модели и материалы не упаковались в карту: {e}"), "line": e}));
            return 1;
        }
        // what the map uses from addons, mounted folders and other games, read from the built map itself; when the
        // walk fails the map still ships with its own files, and the build says so
        // a damaged lump can panic the BSP reader; the build thread must still report its end
        let walk = |v: &crate::vfs::Vfs| std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| crate::content::addonpack::gather(v, &bsp, &setup.name, &skip, held))).unwrap_or_else(|_| Err("файл карты не прочитался".into()));
        let extra = match vfs.map(walk) {
            Some(Ok(g)) => g,
            Some(Err(e)) => {
                crate::wlog!("что положить из дополнений, не узнать: {e}");
                let ru = format!("Не удалось проверить, что из дополнений нужно положить в карту ({e}). У друга без ваших дополнений часть вещей может быть шахматкой или ERROR.");
                let mut s = st.lock().unwrap();
                s.lines.push(format!("внимание: {ru}"));
                s.notes.push(ru);
                Default::default()
            }
            None => Default::default(),
        };
        if st.lock().unwrap().cancelled {
            return -1;
        }
        let own_bytes = own_bytes_in + extra.own.1;
        let r = crate::content::pak::add(&bsp, &extra.files);
        let mut s = st.lock().unwrap();
        match r {
            Ok(_) => {
                let mut pak = json!({});
                let own_n = own.len() + extra.own.0;
                if own_n > 0 {
                    s.lines.push(format!("в карту упакованы свои ресурсы: {own_n} файлов, {}", crate::content::mb(own_bytes)));
                    pak["own_files"] = json!(own_n);
                    pak["own_bytes"] = json!(own_bytes);
                }
                if extra.count() > 0 || !extra.left.is_empty() {
                    s.lines.push(format!("в карту положено из дополнений: {} файлов из {}, {}", extra.count(), extra.from.len(), crate::content::mb(extra.bytes())));
                    for f in &extra.from {
                        s.lines.push(format!("  «{}»: {} файлов, {}", f.title, f.files.len(), crate::content::mb(f.bytes)));
                    }
                    for l in &extra.left {
                        s.lines.push(format!("  не положено: {} — {}", l.rel, l.why));
                    }
                    pak["addons"] = extra.json();
                }
                s.pak = Some(pak);
                s.done.insert("pack".into(), (t.elapsed().as_secs_f64() * 10.0).round() / 10.0);
            }
            Err(e) => {
                s.error = Some(json!({"stage": "pack", "ru": format!("Модели и материалы не упаковались в карту: {e}"), "line": e}));
                return 1;
            }
        }
    }
    if st.lock().unwrap().cancelled {
        return -1;
    }
    if !expected.pak_entries.is_empty() {
        if let Some(ru) = check_scaled_pak_entries(&bsp, &expected.pak_entries) {
            crate::wlog!("упаковка подготовленных моделей: {ru}");
            st.lock().unwrap().error = Some(json!({"stage": "pack", "ru": ru, "line": ""}));
            return 1;
        }
    }
    // the last good map stays until the new one is whole: one rename on the same disk replaces it
    let published = setup.out.join(format!("{}.bsp", setup.name));
    if let Err(e) = std::fs::rename(&bsp, &published) {
        st.lock().unwrap().error = Some(json!({"stage": "vrad", "ru": format!("Карта собрана, но не легла в папку сборки: {}: {e}", published.display()), "line": e.to_string()}));
        return 1;
    }
    // vbsp.log of the output folder is the last run of any map built there; this one stays with the map
    let _ = std::fs::copy(work.join("vbsp.log"), setup.out.join(vbsp_log_name(&setup.name)));
    let lost = crate::opt::lost_of(&published);
    st.lock().unwrap().lost = lost;
    // an area build is cut out and sealed anew: its water says nothing of the whole map's
    let whole = st.lock().unwrap().area.is_none();
    if whole {
        crate::ready::set_dry(source, crate::opt::dry_water_of(&published));
    }
    let mb = std::fs::metadata(&published).map(|m| m.len() as f64 / 1e6).unwrap_or(0.0);
    let mut installed = None;
    let mut nav_said = Value::Null;
    // a copy of an earlier build of this map may already be at players' who got it before
    let replaced = target.is_some_and(Path::is_file);
    if let Some(t) = target {
        {
            let mut s = st.lock().unwrap();
            s.current = Some("install".into());
            s.stage_started = Some(Instant::now());
        }
        let t1 = Instant::now();
        let r = replace_with_copy(&published, t);
        let mut s = st.lock().unwrap();
        if let Err(e) = r {
            let maps = t.parent().map(|p| p.display().to_string()).unwrap_or_default();
            let why = match e.kind() {
                std::io::ErrorKind::PermissionDenied => format!(
                    "Windows не дала записать карту в {maps}. Если в игре открыта эта карта, выйдите из неё и нажмите «Собрать ещё раз»; если нет, проверьте папку игры в «Настройки сборки»."
                ),
                std::io::ErrorKind::AlreadyExists | std::io::ErrorKind::NotADirectory | std::io::ErrorKind::NotFound => format!(
                    "На месте папки карт игры ({maps}) не папка. Проверьте папку игры в «Настройки сборки»: в ней должна быть папка garrysmod с папкой maps."
                ),
                std::io::ErrorKind::StorageFull | std::io::ErrorKind::QuotaExceeded => "На диске с игрой нет места. Освободите место и нажмите «Собрать ещё раз».".to_string(),
                _ => format!("Карту не удалось записать в {maps}. Проверьте папку игры в «Настройки сборки» и нажмите «Собрать ещё раз»."),
            };
            s.lines.push(format!("в игру не легла: {}: {e}", t.display()));
            s.error = Some(json!({"stage": "install", "ru": format!("Карта собрана и лежит в папке сборки, но в игру не легла. {why}"), "line": ""}));
            return 1;
        }
        drop(s);
        // a .nav of an earlier build can match this one's size by chance; the navigation to come brings its own
        let nav = if nav_follows {
            let to = t.with_extension("nav");
            if to.is_file() && !crate::opt::nav::nav_fits(&to, t) { json!({"stale": true}) } else { Value::Null }
        } else {
            nav_to_game(&published, t)
        };
        let mut s = st.lock().unwrap();
        s.done.insert("install".into(), (t1.elapsed().as_secs_f64() * 10.0).round() / 10.0);
        installed = Some(t.display().to_string());
        nav_said = nav;
    }
    let mut s = st.lock().unwrap();
    save_times(&setup.out, m, &s.done);
    s.finished = Some(json!({"ev": "finished", "mode": m, "out": published.display().to_string(), "map": setup.name, "installed": installed, "replaced": replaced && installed.is_some(), "nav": nav_said, "gmod": game_root.map(|g| g.display().to_string()), "mb": (mb * 10.0).round() / 10.0, "sec": t0.elapsed().as_secs()}));
    0
}

/// The .nav beside the build goes into the game with the map when it was made for this very map file; a .nav of an
/// earlier build is left where it is and said. The game takes a .nav of another build without a word, so an old
/// one already in the game is said too.
fn nav_to_game(published: &Path, target: &Path) -> Value {
    let nav = published.with_extension("nav");
    let to = target.with_extension("nav");
    let stale = to.is_file() && !crate::opt::nav::nav_fits(&to, target);
    if !nav.is_file() {
        return if stale { json!({"stale": true}) } else { Value::Null };
    }
    if !crate::opt::nav::nav_fits(&nav, published) {
        return json!({"old": true, "stale": stale});
    }
    match replace_with_copy(&nav, &to) {
        Ok(()) => json!({"put": to.display().to_string()}),
        Err(e) => json!({"failed": format!("{}: {e}", to.display()), "stale": stale}),
    }
}

/// «Материалы модели»: collects the copies of the swapped props' models without writing them to
/// disk, their files for staging and pak, the props pointed at them for the compilers' copy of the
/// map, and what could not be swapped.
#[allow(clippy::type_complexity)]
fn slot_copies(
    world: &World,
) -> (
    Vec<crate::slots::Copy>,
    Vec<(String, Vec<u8>)>,
    Vec<(u64, crate::doc::Ent)>,
    Vec<String>,
) {
    let (Some(lib), Some(ed)) = (world.get_resource::<crate::assets::Lib>(), world.get_resource::<Editor>()) else {
        return Default::default();
    };
    let ents: Vec<(u64, crate::doc::Ent)> = ed
        .doc
        .points()
        .filter(|(_, e)| e.kv.iter().any(|(k, _)| crate::slots::index_of(k).is_some()))
        .map(|(id, e)| (id, e.clone()))
        .collect();
    if ents.is_empty() {
        return Default::default();
    }
    let (copies, props, notes) = crate::slots::for_build(&lib.vfs, &ents);
    let files: Vec<(String, Vec<u8>)> = copies.iter().flat_map(|c| c.files.iter().cloned()).collect();
    (copies, files, props, notes)
}

fn try_fallback_slot_root<FCheck>(
    work: &Path,
    fallback: &Path,
    copies: &[crate::slots::Copy],
    files: &[(String, Vec<u8>)],
    temp_err: &str,
    mut check_paths: FCheck,
) -> Result<(PathBuf, Option<crate::gameview::Owned>), String>
where
    FCheck: FnMut(&Path, &[(String, Vec<u8>)]) -> Result<(), String>,
{
    crate::wlog!(
        "короткая папка моделей с заменёнными материалами не подошла ({temp_err}), пробую {}",
        fallback.display()
    );
    let check_res = match check_paths(fallback, files) {
        Ok(()) => Ok(()),
        Err(first_err) if std::fs::symlink_metadata(fallback).is_err() && crate::gameview::plain_dir(work) => {
            if std::fs::create_dir(fallback).is_ok() {
                match check_paths(fallback, files) {
                    Ok(()) => Ok(()),
                    Err(e) => {
                        let _ = std::fs::remove_dir(fallback);
                        Err(e)
                    }
                }
            } else {
                Err(first_err)
            }
        }
        Err(e) => Err(e),
    };
    if let Err(work_err) = check_res {
        crate::wlog!(
            "не удалось разместить модели с заменёнными материалами ни во временной папке ({temp_err}), ни в рабочей папке ({work_err})"
        );
        return Err(format!(
            "Не удалось подготовить папку для моделей с заменёнными материалами: временная папка не подошла ({temp_err}), а путь в папке сборки недоступен или слишком длинный ({work_err}). Выберите более короткий путь папки сборки в «Настройки сборки» или освободите временную папку системы."
        ));
    }
    if let Err(write_err) = crate::slots::write(fallback, copies) {
        return Err(format!(
            "Не удалось записать подготовленные модели с заменёнными материалами в {}: {write_err}",
            fallback.display()
        ));
    }
    Ok((fallback.to_path_buf(), None))
}

/// Chooses a compiler-safe search root for generated active material-slot copies and writes their
/// exact bytes under it via `crate::slots::write`.
///
/// When `files` is empty, does nothing and returns `Ok(None)`.
/// Otherwise prefers a protected short native root; if that fails, falls back to `work/.rh_slots`
/// only when it passes `check_paths`; if neither is usable, returns a clear error before building.
fn stage_slot_copies_with<FCreate, FCheck>(
    work: &Path,
    copies: &[crate::slots::Copy],
    files: &[(String, Vec<u8>)],
    create_short: FCreate,
    check_paths: FCheck,
) -> Result<Option<(PathBuf, Option<crate::gameview::Owned>)>, String>
where
    FCreate: FnOnce(&[(String, Vec<u8>)]) -> Result<crate::gameview::Owned, String>,
    FCheck: FnMut(&Path, &[(String, Vec<u8>)]) -> Result<(), String>,
{
    if files.is_empty() {
        return Ok(None);
    }
    let fallback = work.join(".rh_slots");
    let (chosen_root, lease) = match create_short(files) {
        Ok(owned) => {
            let root = owned.path().to_path_buf();
            match crate::slots::write(&root, copies) {
                Ok(()) => (root, Some(owned)),
                Err(write_err) => {
                    drop(owned);
                    try_fallback_slot_root(work, &fallback, copies, files, &write_err, check_paths)?
                }
            }
        }
        Err(temp_err) => {
            try_fallback_slot_root(work, &fallback, copies, files, &temp_err, check_paths)?
        }
    };
    for c in copies {
        crate::wlog!("материалы модели: {} → {}", c.src, c.model);
    }
    Ok(Some((chosen_root, lease)))
}

fn stage_slot_copies(
    setup: &Setup,
    source: &Path,
    work: &Path,
    copies: &[crate::slots::Copy],
    files: &[(String, Vec<u8>)],
) -> Result<Option<(PathBuf, Option<crate::gameview::Owned>)>, String> {
    stage_slot_copies_with(
        work,
        copies,
        files,
        |f| scale::create_short_slot_search_dir(setup, source, work, f),
        scale::check_slot_search_file_paths,
    )
}

/// vbsp and vrad read static props from disk, and a model of a workshop or addons .gma is not on disk: the map's
/// such models are written out into the build's own work folder (`dir` is new and goes with it) and that folder
/// goes on the compilers' search path.
fn unpack_addon_models(world: &World, dir: &Path) -> Result<usize, String> {
    let Some(lib) = world.get_resource::<crate::assets::Lib>() else { return Ok(0) };
    // the models of the file the compilers get, not of what is spawned in the view: a brush's plants may not be
    let models: Vec<String> = world.get_resource::<Editor>().map(|ed| crate::content::refs(&ed.doc).models.into_keys().collect()).unwrap_or_default();
    unpack_models(&lib.vfs, &models, dir)
}

/// Every file the view reads a model from (see `model::load`) goes out with it, each read through the same lookup.
const UNPACKED_PARTS: [&str; 7] = [".mdl", ".vvd", ".phy", ".vtx", ".dx90.vtx", ".dx80.vtx", ".sw.vtx"];

fn unpack_models(vfs: &crate::vfs::Vfs, models: &[String], dir: &Path) -> Result<usize, String> {
    let mut n = 0;
    for m in models {
        let stem = m.trim_end_matches(".mdl");
        // part by part: a loose .mdl may take its .vvd or .vtx from a package
        let mut any = false;
        for ext in UNPACKED_PARTS {
            let rel = format!("{stem}{ext}");
            if !vfs.in_package(&rel) {
                continue;
            }
            let Some(b) = vfs.read(&rel) else { continue };
            write_unpacked(dir, &rel, &b)?;
            any = true;
        }
        n += any as usize;
    }
    Ok(n)
}

/// One file of a package's model into `dir`: only a plain name under models/, and only a file that is not there yet,
/// so a package's names cannot reach outside the work folder or over anything in it.
fn write_unpacked(dir: &Path, rel: &str, b: &[u8]) -> Result<(), String> {
    let rel = crate::vfs::normalize(rel);
    if !rel.starts_with("models/") || !crate::vfs::safe_rel(&rel) {
        return Err(format!("модель пакета с недопустимым именем «{rel}» не выгружена"));
    }
    let f = dir.join(&rel);
    if let Some(p) = f.parent() {
        std::fs::create_dir_all(p).map_err(|e| format!("{}: {e}", p.display()))?;
    }
    match std::fs::OpenOptions::new().write(true).create_new(true).open(&f) {
        Ok(mut o) => std::io::Write::write_all(&mut o, b).map_err(|e| format!("{}: {e}", f.display())),
        // the same file under a name differing only in case: written once
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
        Err(e) => Err(format!("{}: {e}", f.display())),
    }
}

/// Seconds of each stage of the last good build per mode, beside the map's output.
const TIMES: &str = ".plaintimes.json";

fn save_times(out: &Path, mode: &str, done: &std::collections::HashMap<String, f64>) {
    let p = out.join(TIMES);
    let mut all: serde_json::Map<String, Value> = std::fs::read_to_string(&p).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    all.insert(mode.to_string(), json!(done));
    let _ = std::fs::write(&p, Value::Object(all).to_string());
}

/// This map's last times of the mode for each of `stages` that has one; none before the compilers have been timed
/// (a guess by size is too rough to show).
fn saved_times(out: &Path, mode: &str, stages: &[String]) -> std::collections::HashMap<String, f64> {
    let seen: serde_json::Map<String, Value> = std::fs::read_to_string(out.join(TIMES)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    let Some(m) = seen.get(mode).and_then(|v| v.as_object()) else { return Default::default() };
    if !["vbsp", "vvis", "vrad"].iter().all(|k| m.get(*k).is_some_and(|x| x.is_f64())) {
        return Default::default();
    }
    stages.iter().filter_map(|s| Some((s.clone(), m.get(s)?.as_f64()?))).collect()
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
    let target = cur.as_ref().and_then(|(_, s)| s.as_ref().ok()).map(|s| install_dir(s).join(format!("{}.bsp", s.name)));
    let missing = cur.and_then(|(_, s)| s.err()).map(|m| m.into_iter().map(|m| m.ru).collect::<Vec<_>>());
    const STAGES: [&str; 3] = ["vbsp", "vvis", "vrad"];
    let mode = |m: &str, why: &str| {
        // the saved times may also hold «cut» and «install»; the estimate is the three compilers only
        let measured: Option<serde_json::Map<String, Value>> = seen
            .get(m)
            .and_then(|v| v.as_object())
            .filter(|o| STAGES.iter().all(|k| o.get(*k).is_some_and(|x| x.is_f64())))
            .map(|o| STAGES.iter().map(|k| (k.to_string(), o[*k].clone())).collect());
        let (est, measured) = match measured {
            Some(o) => (o, true),
            None => (guess(m), false),
        };
        let total: f64 = est.values().filter_map(|v| v.as_f64()).sum();
        json!({"why": why, "stages": STAGES, "estimate": est, "measured": measured, "total": total.round()})
    };
    json!({
        "plain": true,
        "draft": mode("draft", "вся карта, быстрый свет"),
        "full": mode("full", "вся карта, полный свет"),
        "area": mode("area", "кусок вокруг камеры или выбранного, быстрый свет"),
        "install_to": target.as_ref().map(|t| t.display().to_string()),
        "install_exists": target.as_ref().is_some_and(|t| t.is_file()),
        "missing": missing,
    })
}

/// What «Настройки сборки» shows, for the control port.
pub fn settings_json(world: &World) -> Value {
    let open = crate::ui::buildset::is_open();
    let Some((l, s)) = current(world) else { return json!({"open": open, "map": null}) };
    let gmod = l.game_dir();
    let tools: serde_json::Map<String, Value> = ["vbsp", "vvis", "vrad"].iter().map(|k| (k.to_string(), json!(tool_path(&l, k).map(|p| p.display().to_string())))).collect();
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::project::{Kind, Project};

    #[test]
    fn own_files_are_packed_as_they_were_when_the_build_began() {
        let dir = std::env::temp_dir().join(format!("rh_snap_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (a, b) = (dir.join("water_normal.vtf"), dir.join("water.vmt"));
        std::fs::write(&a, b"ripples").unwrap();
        std::fs::write(&b, b"old").unwrap();
        let own = vec![("materials/m/water_normal.vtf".to_string(), a.clone()), ("materials/m/water.vmt".to_string(), b.clone())];
        let snap = snapshot(&own);
        // the water goes back to the game's ripples while the compilers run: its map is removed, its text rewritten
        std::fs::remove_file(&a).unwrap();
        std::fs::write(&b, b"new").unwrap();
        let files = snapshot_files(&snap).unwrap();
        assert_eq!(files, vec![("materials/m/water_normal.vtf".to_string(), b"ripples".to_vec()), ("materials/m/water.vmt".to_string(), b"old".to_vec())]);
        // a file already gone at the start still stops the pack with its name
        let late = snapshot(&own[..1]);
        assert!(snapshot_files(&late).unwrap_err().contains("water_normal.vtf"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_piece_keeps_a_counter_with_what_it_opens() {
        let ent = |id: u32, class: &str, name: &str, at: &str, more: &str| {
            format!("entity\n{{\n\t\"id\" \"{id}\"\n\t\"classname\" \"{class}\"\n\t\"targetname\" \"{name}\"\n\t\"origin\" \"{at}\"\n{more}}}\n")
        };
        let counter = |id: u32, name: &str, target: &str| {
            ent(id, "math_counter", name, "900 900 0", &format!("\t\"rh_count\" \"all\"\n\t\"max\" \"2\"\n\tconnections\n\t{{\n\t\t\"OnHitMax\" \"{target},TurnOn,,0,-1\"\n\t}}\n"))
        };
        let text = format!(
            "world\n{{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n}}\n{}{}{}{}",
            ent(2, "light", "inside", "0 0 0", ""),
            ent(3, "light", "outside", "2000 0 0", ""),
            counter(4, "c_in", "inside"),
            counter(5, "c_out", "outside")
        );
        let out = cut_area(Path::new("t.vmf"), text, &[[-100.0, -100.0, -100.0, 100.0, 100.0, 100.0]], [0.0, 0.0, 0.0]).unwrap().text;
        assert!(out.contains("\"c_in\""), "the counter of a lamp in the piece stays, though it stands outside");
        assert!(!out.contains("\"c_out\"") && !out.contains("\"outside\""), "the counter of a lamp left out goes with it");
    }

    #[test]
    fn a_piece_counts_the_presses_it_holds() {
        let ent = |id: u32, class: &str, name: &str, at: &str, more: &str| {
            format!("entity
{{
	\"id\" \"{id}\"
	\"classname\" \"{class}\"
	\"targetname\" \"{name}\"
	\"origin\" \"{at}\"
{more}}}
")
        };
        let press = |id: u32, at: &str| ent(id, "logic_relay", &format!("k{id}"), at, "	connections
	{
		\"OnTrigger\" \"c,Add,1,0,-1\"
	}
");
        let counter = ent(9, "math_counter", "c", "0 0 0", "	\"rh_count\" \"all\"
	\"max\" \"3\"
	connections
	{
		\"OnHitMax\" \"gate,Open,,0,-1\"
	}
");
        let head = "world
{
	\"id\" \"1\"
	\"classname\" \"worldspawn\"
}
".to_string() + &ent(2, "light", "gate", "0 0 0", "") + &counter;
        let bx = [-100.0, -100.0, -100.0, 100.0, 100.0, 100.0];
        let two_in = head.clone() + &press(3, "10 0 0") + &press(4, "20 0 0") + &press(5, "900 0 0");
        let Cut { text: out, notes, .. } = cut_area(Path::new("t.vmf"), two_in, &[bx], [0.0; 3]).unwrap();
        assert!(out.contains("\"max\" \"2\""), "{out}");
        assert!(notes.len() == 1 && notes[0].contains("2 из 3"), "{notes:?}");
        let none_in = head + &press(3, "900 0 0");
        let Cut { text: out, notes, .. } = cut_area(Path::new("t.vmf"), none_in, &[bx], [0.0; 3]).unwrap();
        assert!(!out.contains("math_counter") && out.contains("logic_auto") && out.contains("OnMapSpawn"), "{out}");
        assert_eq!(notes.len(), 1);
    }

    /// The counter of «По счёту» and the wiring rule as one: a counter goes with what it opens, wherever either
    /// stands; what only presses it stays out and the count is cut; other wiring outside comes in.
    #[test]
    fn counters_and_wiring_in_one_cut() {
        let ent = |id: u32, class: &str, name: &str, at: &str, more: &str| {
            format!("entity
{{
	\"id\" \"{id}\"
	\"classname\" \"{class}\"
	\"targetname\" \"{name}\"
	\"origin\" \"{at}\"
{more}}}
")
        };
        let conn = |rows: &[&str]| format!("	connections
	{{
{}	}}
", rows.iter().map(|r| format!("		{r}
")).collect::<String>());
        let counter = |id: u32, name: &str, at: &str, max: u32, target: &str| ent(id, "math_counter", name, at, &format!("	\"rh_count\" \"all\"
	\"max\" \"{max}\"
{}", conn(&[&format!("\"OnHitMax\" \"{target},Open,,0,-1\"")])));
        let world = "world
{
	\"id\" \"1\"
	\"classname\" \"worldspawn\"
}
".to_string();
        let text = world
            // a counter inside whose door is outside: both stay out
            + &ent(2, "func_door", "far_door", "3000 0 0", "")
            + &counter(3, "c_far", "10 0 0", 1, "far_door")
            + &ent(4, "logic_relay", "p_far", "20 0 0", &conn(&["\"OnTrigger\" \"c_far,Add,1,0,-1\""]))
            // a door inside counted by two presses outside: the counter comes, the presses stay out, nothing to
            // count is left, so the door opens at start
            + &ent(5, "func_door", "gate", "0 0 0", "")
            + &counter(6, "c_gate", "3000 0 0", 2, "gate")
            + &ent(7, "logic_relay", "p1", "3000 100 0", &conn(&["\"OnTrigger\" \"c_gate,Add,1,0,-1\""]))
            + &ent(8, "logic_relay", "p2", "3000 200 0", &conn(&["\"OnTrigger\" \"c_gate,Add,1,0,-1\""]))
            // a relay outside that opens the door inside: wiring, it comes in
            + &ent(9, "logic_relay", "opener", "3000 300 0", &conn(&["\"OnTrigger\" \"gate,Open,,0,-1\""]));
        let cut = cut_area(Path::new("t.vmf"), text, &[[-100.0, -100.0, -100.0, 100.0, 100.0, 100.0]], [0.0; 3]).unwrap();
        let out = crate::doc::Doc::from_text(PathBuf::from("t.vmf"), cut.text.clone()).unwrap();
        let has = |n: &str| out.points().any(|(_, e)| e.get("targetname") == Some(n));
        assert!(!has("c_far"), "a counter goes when what it opens is left out, though it stands inside");
        assert!(!has("p1") && !has("p2"), "what only presses a counter stays out");
        assert!(!has("c_gate") && cut.text.contains("\"OnMapSpawn\" \"gate,Open,,0,-1\""), "no press in the piece: the door opens at start
{}", cut.text);
        assert!(has("opener"), "a relay wired to the door comes in");
        let o = out.points().find(|(_, e)| e.get("targetname") == Some("opener")).and_then(|(_, e)| e.vec3("origin")).unwrap();
        assert!(o.iter().all(|v| v.abs() <= 100.0), "and stands inside the area: {o:?}");
        assert_eq!(cut.notes.len(), 1, "{:?}", cut.notes);
    }

    #[test]
    fn a_piece_opens_at_start_once() {
        let ent = |id: u32, class: &str, name: &str, at: &str, more: &str| {
            format!("entity\n{{\n\t\"id\" \"{id}\"\n\t\"classname\" \"{class}\"\n\t\"targetname\" \"{name}\"\n\t\"origin\" \"{at}\"\n{more}}}\n")
        };
        let world = "world\n{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n}\n".to_string();
        let counter = |input: &str| ent(9, "math_counter", "c", "0 0 0", &format!("\t\"rh_count\" \"all\"\n\t\"max\" \"1\"\n\tconnections\n\t{{\n\t\t\"OnHitMax\" \"gate,{input},,0,-1\"\n\t}}\n"));
        let press = ent(3, "logic_relay", "k", "900 0 0", "\tconnections\n\t{\n\t\t\"OnTrigger\" \"c,Add,1,0,-1\"\n\t}\n");
        let gate = ent(2, "func_door_rotating", "gate", "0 0 0", "");
        let bx = [-100.0, -100.0, -100.0, 100.0, 100.0, 100.0];
        let starts = |out: &str| out.matches("\"OnMapSpawn\" \"gate").count();
        // a toggle at start is an opening: a door at rest only opens
        let out = cut_area(Path::new("t.vmf"), world.clone() + &gate + &counter("Toggle") + &press, &[bx], [0.0; 3]).unwrap().text;
        assert!(out.contains("\"OnMapSpawn\" \"gate,Open,,0,-1\"") && starts(&out) == 1, "{out}");
        // the map opens the gate at start itself: not a second time
        let auto = ent(7, "logic_auto", "", "0 0 0", "\tconnections\n\t{\n\t\t\"OnMapSpawn\" \"gate,Toggle,,0,-1\"\n\t}\n");
        let out = cut_area(Path::new("t.vmf"), world + &gate + &auto + &counter("Toggle") + &press, &[bx], [0.0; 3]).unwrap().text;
        assert_eq!(starts(&out), 1, "{out}");
    }

    fn proj(output: &str) -> Located {
        let proj = Project { output: output.into(), ..Default::default() };
        Located { file: PathBuf::from("C:/maps/castle/castle.rhproj"), kind: Kind::Found, exists: false, proj }
    }

    #[test]
    fn areaportal_leak_is_not_a_hole() {
        let lines: Vec<String> = ["Processing areas...Brush 9873: areaportal brush doesn't touch two areas", "Areaportal leak ! File: x.lin", "--- AREAPORTAL LEAKED ---"].iter().map(|s| s.to_string()).collect();
        let e = explain("vbsp", &lines, Path::new("nowhere/x"), "");
        let ru = e["ru"].as_str().unwrap();
        assert!(ru.contains("func_areaportal, блок №9873"), "{ru}");
        assert!(!ru.contains("пустоту"), "{ru}");
    }

    #[test]
    fn compiler_lines_in_words() {
        let r = say_line("Too many brushes in one leaf, max = 65536", "").unwrap();
        assert!(r.contains("слишком много блоков") && r.contains("«Сделать деталью»") && !r.contains("клавиша") && !r.contains("{tie}"), "{r}");
        let r = say_line("Too many brushes in one leaf, max = 65536", "Ctrl+T").unwrap();
        assert!(r.contains("клавиша Ctrl+T"), "{r}");
        let r = say_line("Error! prop_static using model \"models/props_c17/oildrum001_explosive.mdl\", which must be used on a dynamic entity (i.e. prop_physics). Deleted.", "").unwrap();
        assert!(r.contains("«models/props_c17/oildrum001_explosive.mdl»"), "{r}");
        assert!(!fatal("Error! prop_static using model \"m.mdl\", which must be used on a dynamic entity (i.e. prop_physics). Deleted."));
        assert!(fatal("Too many brushes in one leaf, max = 65536"));
        let e = explain("vbsp", &["Processing areas...".into(), "Too many brushes in one leaf, max = 65536".into()], Path::new("C:/none/x"), "");
        assert!(e["ru"].as_str().unwrap().contains("слишком много блоков"));
        assert!(say_line("Processing areas...", "").is_none());
    }

    #[test]
    fn the_first_fatal_line_is_the_one_explained() {
        let lines: Vec<String> = ["Too many brushes in one leaf, max = 65536", "Error opening x.prt"].iter().map(|s| s.to_string()).collect();
        let e = explain("vbsp", &lines, Path::new("C:/none/x"), "");
        assert_eq!(e["line"], lines[0]);
        assert!(e["ru"].as_str().unwrap().contains("слишком много блоков"), "{}", e["ru"]);
        let lines: Vec<String> = ["MAX_MAP_BRUSHES exceeded", "Error opening x.prt"].iter().map(|s| s.to_string()).collect();
        let e = explain("vbsp", &lines, Path::new("C:/none/x"), "");
        assert!(e["ru"].as_str().unwrap().contains("Лимиты движка") && e["limits"] == true, "{e}");
    }

    fn said(lines: &[&str]) -> Value {
        let head = ["Breadworks - vbsp++ (Oct 26 2026)", "CPU: AMD Ryzen 7 9800X3D 8-Core Processor (6 threads)", "---------------", "gamedir: c:\\program files (x86)\\steam\\steamapps\\common\\GarrysMod\\garrysmod\\", "---------------"];
        let all: Vec<String> = head.iter().chain(lines).map(|s| s.to_string()).collect();
        explain("vbsp", &all, Path::new("C:/none/x"), "")
    }

    // the lines are vbsp++'s own, from maps broken on purpose
    #[test]
    fn stops_without_the_word_error_are_explained() {
        let e = said(&[r"File C:\maps\out\.rh_build\1-2-0\obschaya_karta-копия-20261209-0, line 1: No such file or directory"]);
        let ru = e["ru"].as_str().unwrap();
        assert!(ru.contains("не смогла открыть файл «C:\\maps\\out\\.rh_build\\1-2-0\\obschaya_karta-копия-20261209-0»"), "{ru}");
        assert!(!ru.contains("не сказав почему"), "{ru}");
        assert_eq!(e["tail"].as_array().unwrap().len(), 1, "{e}");

        let e = said(&[r"Loading C:\m\bad.vmf", "Brush 2: FloatPlane: bad normal", "Side 0", "Texture: DEV/DEV_MEASUREGENERIC01"]);
        assert_eq!(e["brush"], 2, "{e}");
        assert!(e["ru"].as_str().unwrap().contains("блока №2"), "{e}");
        assert_eq!(e["line"], "Brush 2: FloatPlane: bad normal");
        let tail: Vec<&str> = e["tail"].as_array().unwrap().iter().map(|x| x.as_str().unwrap()).collect();
        assert_eq!(tail, [r"Loading C:\m\bad.vmf", "Brush 2: FloatPlane: bad normal", "Side 0", "Texture: DEV/DEV_MEASUREGENERIC01"]);

        let e = said(&["Brush 77: no visible sides on brush", "Brush 77: no visible sides on brush", "ProcessBlock:        0...1...2...3...4...5...6...7...8...9...10 (0.0 s)", "BSP node with unbounded volume (material: <none>, near -16392 16392 100015).", "Check suspicious brushes near this coordinate"]);
        assert_eq!(e["brush"], 77, "{e}");
        assert!(e.get("at").is_none(), "a point beyond the world is no place to go: {e}");
        assert!(e["ru"].as_str().unwrap().contains("(блок №77)"), "{e}");
        let e = said(&["BSP node with unbounded volume (material: <none>, near 256 -512 272)."]);
        assert_eq!(e["at"], json!([256.0, -512.0, 272.0]), "{e}");
        assert!(e.get("brush").is_none());

        let e = said(&[r"File C:\m\cut.vmf, line 184: unexpected end of file", "fixing up env_cubemap materials on brush sides..."]);
        assert!(e["ru"].as_str().unwrap().contains("обрывается на середине"), "{e}");

        let e = said(&["Brush 7: num_entities == MAX_MAP_ENTITIES", "Side 5", "Texture: DEV/DEV_MEASUREGENERIC01"]);
        let ru = e["ru"].as_str().unwrap();
        assert!(ru.contains("слишком много вещей, MAX_MAP_ENTITIES") && e["limits"] == true, "{ru}");
        assert!(e.get("brush").is_none(), "the block of a limit is whichever vbsp read last: {e}");

        let e = said(&["Brush 5: mixed face contents", "Side 2"]);
        assert!(e["ru"].as_str().unwrap().contains("стороны разного рода") && e["brush"] == 5, "{e}");
        assert!(said(&["************ ERROR ************", "Brush 9: plane with no normal"])["ru"].as_str().unwrap().contains("блока №9"));
    }

    #[test]
    fn a_build_with_output_and_no_error_line_says_its_last_line() {
        let e = said(&["Building Physics collision data..."]);
        let ru = e["ru"].as_str().unwrap();
        assert!(ru.contains("«Building Physics collision data...»") && !ru.contains("не сказав почему"), "{ru}");
        let e = explain("vbsp", &[], Path::new("C:/none/x"), "");
        assert!(e["ru"].as_str().unwrap().contains("не сказав почему"), "{e}");
        // the banner alone is no output
        let e = said(&[]);
        assert!(e["ru"].as_str().unwrap().contains("не сказав почему"), "{e}");
    }

    #[test]
    fn a_leak_offers_no_block_of_a_warning() {
        let e = said(&["Brush 4: no visible sides on brush", "**** leaked ****", "Entity info_player_start (0.00 0.00 16.00) leaked!", "--- MAP LEAKED ---"]);
        assert!(e.get("brush").is_none() && e["ru"].as_str().unwrap().contains("дыра"), "{e}");
    }

    #[test]
    fn the_staged_map_and_the_game_take_an_ascii_name() {
        let p = Path::new(r"C:\Users\user\Documents\RustyHammer\maps\obschaya_karta\obschaya_karta-копия-20261209-030918(test).vmf");
        let n = crate::mapname::of(p);
        assert!(n.is_ascii() && !n.contains(['(', ')', ' ', '.']), "{n}");
        assert_eq!(renamed(p, &n), Some(n.clone()));
        assert_eq!(renamed(Path::new("C:/maps/Castle.vmf"), "castle"), None);
        assert_eq!(vbsp_log_name(&n), format!("{n}.vbsp.log"));
    }

    #[test]
    fn output_beside_or_above_the_map_is_refused() {
        if std::env::var_os("WF_OUT_DIR").is_some() {
            return;
        }
        let map = Path::new("C:/maps/castle/castle.vmf");
        for o in [".", "./", "..", "C:/maps", "C:/MAPS/Castle", "content", "content/materials", "C:/maps/castle/x/.."] {
            assert!(output_refused(&proj(o), map).is_some(), "{o}");
        }
        for o in ["", "out", "build/out", "C:/builds/castle", "../castle_out"] {
            assert!(output_refused(&proj(o), map).is_none(), "{o}");
        }
    }

    fn new_map() -> String {
        use crate::app::newmap::{NewMapReq, Spec, vmf_text};
        vmf_text(&Spec::of(&NewMapReq::default()).unwrap()).unwrap()
    }

    fn shell(t: &str) -> Vec<([f64; 3], [f64; 3])> {
        let d = crate::doc::Doc::from_text(PathBuf::from("m.vmf"), t.to_string()).unwrap();
        d.solids().filter_map(|(id, _)| d.solid(id)).filter(|t| shell_piece(t)).filter_map(solid_box).collect()
    }

    #[test]
    fn ground_dug_through_the_floor_gets_the_floor_under_it() {
        let path = Path::new("m.vmf");
        let t = new_map();
        let (same, moved) = seal_under(path, t.clone()).unwrap();
        assert_eq!(moved, Under::Fine);
        assert_eq!(same, t);
        let before = shell(&t);
        let (_, old_top) = before.iter().map(|(lo, hi)| (lo[2], hi[2])).fold((0.0, f64::MAX), |a, b| if b.1 < a.1 { b } else { a });

        // a ditch: one ground vertex 200 under the ground
        let dug = t.replacen("\"row4\" \"0 0 0 0 0 0 0 0 0\"", "\"row4\" \"0 0 0 0 -200 0 0 0 0\"", 1);
        assert_ne!(dug, t);
        let (out, moved) = seal_under(path, dug.clone()).unwrap();
        let Under::Lowered(from, to) = moved else { panic!("{moved:?}") };
        assert_eq!(from, old_top);
        assert!(to <= -200.0 - UNDER, "{to}");
        let after = shell(&out);
        assert_eq!(after.len(), before.len());
        let floor_top = after.iter().map(|(_, hi)| hi[2]).fold(f64::MAX, f64::min);
        assert_eq!(floor_top, to);
        // the four sky walls stand on the new floor, the roof stays
        assert_eq!(after.iter().filter(|(lo, _)| lo[2] == to).count(), 4);
        assert_eq!(after.iter().map(|(_, hi)| hi[2]).fold(f64::MIN, f64::max), before.iter().map(|(_, hi)| hi[2]).fold(f64::MIN, f64::max));

        // water under the floor
        let mut d = crate::doc::Doc::from_text(path.to_path_buf(), t).unwrap();
        let sid = d.alloc_id();
        let sides: Vec<u64> = (0..6).map(|_| d.alloc_id()).collect();
        let nl = d.line_break();
        d.add_solid(sid, crate::water::box_text(sid, &sides, [0.0, 0.0, -196.0], [256.0, 256.0, -68.0], "nature/water_coast01", nl), crate::doc::SolidOwner::World).unwrap();
        let (_, moved) = seal_under(path, d.render()).unwrap();
        assert!(matches!(moved, Under::Lowered(_, to) if to <= -196.0 - UNDER), "{moved:?}");
    }

    fn with_box(t: &str, lo: [f64; 3], hi: [f64; 3], mat: &str) -> String {
        let mut d = crate::doc::Doc::from_text(PathBuf::from("m.vmf"), t.to_string()).unwrap();
        let sid = d.alloc_id();
        let sides: Vec<u64> = (0..6).map(|_| d.alloc_id()).collect();
        let nl = d.line_break();
        let b = crate::water::box_text(sid, &sides, lo, hi, mat, nl).replace("TOOLS/TOOLSNODRAW", mat);
        d.add_solid(sid, b, crate::doc::SolidOwner::World).unwrap();
        d.render()
    }

    fn dug() -> String {
        new_map().replacen("\"row4\" \"0 0 0 0 0 0 0 0 0\"", "\"row4\" \"0 0 0 0 -200 0 0 0 0\"", 1)
    }

    /// WF_SEAL_TIME=<map;map…>: how long the build spends on `seal_under` for each.
    #[test]
    #[ignore]
    fn seal_time_of_maps_on_disk() {
        let Some(list) = std::env::var_os("WF_SEAL_TIME") else { return };
        for p in list.to_string_lossy().split(';').filter(|s| !s.is_empty()).map(PathBuf::from) {
            let t = std::fs::read_to_string(&p).unwrap();
            let t0 = Instant::now();
            let d = crate::doc::Doc::from_text(p.clone(), t.clone()).unwrap();
            let parse = t0.elapsed().as_secs_f64();
            let n = d.solids().filter(|(id, _)| d.solid(*id).is_some_and(shell_piece)).count();
            let t1 = Instant::now();
            let (_, u) = seal_under(&p, t).unwrap();
            let seal = t1.elapsed().as_secs_f64();
            let t2 = Instant::now();
            let size = d.render().len() as f64 / 1e6;
            println!("{}: {size:.1} MB, {n} tool blocks, parse {parse:.2} s, render {:.2} s, seal_under {seal:.2} s, {u:?}", p.display(), t2.elapsed().as_secs_f64());
        }
    }

    /// WF_SEAL_VMF=<map>: how that map is sealed underneath and whether anything is below its floor.
    #[test]
    #[ignore]
    fn seal_of_a_map_on_disk() {
        let Some(p) = std::env::var_os("WF_SEAL_VMF").map(PathBuf::from) else { return };
        let t = std::fs::read_to_string(&p).unwrap();
        let d = crate::doc::Doc::from_text(p.clone(), t.clone()).unwrap();
        let ps: Vec<Piece> = d
            .solids()
            .filter(|(_, o)| matches!(o, crate::doc::SolidOwner::World))
            .filter_map(|(id, _)| d.solid(id).filter(|t| shell_piece(t)).and_then(|t| solid_box(t).map(|(lo, hi)| Piece { id, text: String::new(), lo, hi })))
            .collect();
        for s in shells(&ps) {
            let f = &ps[s.floor];
            println!("shell: floor {} {:?}..{:?}, {} walls, top {}", f.id, f.lo, f.hi, s.walls.len(), s.top);
        }
        println!("as it is: {:?}", seal_under(&p, t.clone()).unwrap().1);
        // the same map with one ground vertex dug far down
        // ground of the map itself, not of its 3D sky room far below
        let start = t
            .match_indices("\"startposition\" \"[")
            .map(|(i, m)| i + m.len())
            .find(|&i| t[i..].split(']').next().and_then(|v| v.split_whitespace().nth(2)?.parse::<f64>().ok()).is_some_and(|z| z > -1000.0))
            .unwrap();
        let at = start + t[start..].find("distances").unwrap();
        let row = t[at..].find("\"row4\" \"").unwrap() + at + 8;
        let end = row + t[row..].find('"').unwrap();
        for down in [4000.0, 6000.0] {
            let mut v: Vec<String> = t[row..end].split_whitespace().map(String::from).collect();
            v[4] = format!("{}", v[4].parse::<f64>().unwrap() - down);
            let dug = format!("{}{}{}", &t[..row], v.join(" "), &t[end..]);
            let dd = crate::doc::Doc::from_text(p.clone(), dug.clone()).unwrap();
            let low = dd.solids().filter_map(|(id, _)| dd.solid(id).map(|t| (id, t))).filter(|(_, t)| crate::brushedit::has_disp(t)).flat_map(|(id, t)| crate::terrain::patches_of(id, t)).map(|p| p.lo[2]).fold(f64::MAX, f64::min);
            let (_, u) = seal_under(&p, dug).unwrap();
            println!("ground down to {low:.0}: {u:?} -> {:?}", u.say_generated());
        }
    }

    #[test]
    fn ground_on_a_thicker_block_counts_by_its_surface() {
        // a block made elsewhere: its underside is not on the floor's top
        let t = dug();
        let mut d = crate::doc::Doc::from_text(PathBuf::from("m.vmf"), t).unwrap();
        let ids: Vec<u64> = d.solids().map(|(id, _)| id).filter(|id| d.solid(*id).is_some_and(crate::brushedit::has_disp)).collect();
        for id in ids {
            let moved = crate::water::move_coord(d.solid(id).unwrap(), 2, &[(-64.0, -32.0)]).unwrap();
            d.put_solid(id, Some(moved)).unwrap();
        }
        let (_, moved) = seal_under(Path::new("m.vmf"), d.render()).unwrap();
        assert!(matches!(moved, Under::Lowered(_, to) if to <= -264.0), "{moved:?}");
    }

    #[test]
    fn only_a_whole_shell_is_lowered() {
        let path = Path::new("m.vmf");
        // a wider nodraw slab far under the map is not its floor and stays where it is
        let decoy = with_box(&dug(), [-9000.0, -9000.0, -6016.0], [9000.0, 9000.0, -6000.0], "TOOLS/TOOLSNODRAW");
        let (out, moved) = seal_under(path, decoy).unwrap();
        assert!(matches!(moved, Under::Lowered(-64.0, _)), "{moved:?}");
        assert!(shell(&out).iter().any(|(lo, hi)| lo[2] == -6016.0 && hi[2] == -6000.0));
        // a sealed room right under the map (a 3D sky) keeps the floor where it is
        let sky = with_box(&dug(), [-512.0, -512.0, -200.0], [512.0, 512.0, -184.0], "TOOLS/TOOLSSKYBOX");
        assert_eq!(seal_under(path, sky.clone()).unwrap(), (sky, Under::NoRoom));
        // a shell without one of its walls is no shell: nothing moves, the build says so
        let mut d = crate::doc::Doc::from_text(path.to_path_buf(), dug()).unwrap();
        let wall = d.solids().map(|(id, _)| id).find(|id| d.solid(*id).is_some_and(|t| shell_piece(t) && solid_box(t).is_some_and(|(lo, hi)| hi[0] - lo[0] < 32.0))).unwrap();
        d.put_solid(wall, None).unwrap();
        let open = d.render();
        assert_eq!(seal_under(path, open.clone()).unwrap(), (open, Under::NoShell));
    }

    #[test]
    fn a_cancel_while_preparing_writes_nothing() {
        let dir = std::env::temp_dir().join(format!("pb_prep_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let base = dir.join("m");
        let st = Arc::new(Mutex::new(JobState::default()));
        st.lock().unwrap().cancelled = true;
        assert_eq!(prepare(&st, Path::new("m.vmf"), dug(), None, &base), Ok(None));
        assert!(!base.with_extension("vmf").exists());
        // cancelled while the floor is searched: the line about it may come, the copy does not
        let st = Arc::new(Mutex::new(JobState::default()));
        let (s2, t) = (st.clone(), dug());
        let h = std::thread::spawn(move || prepare(&s2, Path::new("m.vmf"), t, Some((vec![[-512.0, -512.0, -512.0, 512.0, 512.0, 512.0]], [0.0, 0.0, 64.0])), &dir.join("m")));
        st.lock().unwrap().cancelled = true;
        let r = h.join().unwrap();
        assert!(r == Ok(None) || r == Ok(Some(false)), "{r:?}");
        if r == Ok(None) {
            assert!(!base.with_extension("vmf").exists());
        }
        // not cancelled: the copy is written, the floor line is on the window, the area counts are under their names
        let st = Arc::new(Mutex::new(JobState::default()));
        assert_eq!(prepare(&st, Path::new("m.vmf"), dug(), Some((vec![[-512.0, -512.0, -512.0, 512.0, 512.0, 512.0]], [0.0, 0.0, 64.0])), &base), Ok(Some(false)));
        assert!(base.with_extension("vmf").exists());
        let s = st.lock().unwrap();
        assert!(s.note.as_ref().is_some_and(|(n, warn)| n.contains("опущено") && !warn), "{:?}", s.note);
        assert!(s.area.as_ref().and_then(|a| a.get("solids")).and_then(|x| x.as_u64()).is_some_and(|n| n > 0), "{:?}", s.area);
        drop(s);
        let _ = std::fs::remove_dir_all(base.parent().unwrap());
    }

    #[test]
    fn water_below_the_floor_of_a_map_of_blocks_only() {
        let path = Path::new("m.vmf");
        let mut d = crate::doc::Doc::from_text(path.to_path_buf(), new_map()).unwrap();
        let disps: Vec<u64> = d.solids().map(|(id, _)| id).filter(|id| d.solid(*id).is_some_and(crate::brushedit::has_disp)).collect();
        for id in disps {
            d.put_solid(id, None).unwrap();
        }
        let blocks = with_box(&d.render(), [-1024.0, -1024.0, -64.0], [1024.0, 1024.0, 0.0], "DEV/DEV_MEASUREGENERIC01B");
        assert_eq!(seal_under(path, blocks.clone()).unwrap().1, Under::Fine);
        // a pool from the ground down through the floor
        let pool = with_box(&blocks, [0.0, 0.0, -196.0], [256.0, 256.0, -16.0], "nature/water_coast01");
        let (out, moved) = seal_under(path, pool).unwrap();
        assert!(matches!(moved, Under::Lowered(-64.0, to) if to <= -196.0 - UNDER), "{moved:?}");
        assert!(shell(&out).iter().any(|(_, hi)| hi[2] <= -196.0 - UNDER));
        // the same with one sky wall gone: nothing to lower, the build says so
        let mut d = crate::doc::Doc::from_text(path.to_path_buf(), with_box(&blocks, [0.0, 0.0, -196.0], [256.0, 256.0, -16.0], "nature/water_coast01")).unwrap();
        let wall = d.solids().map(|(id, _)| id).find(|id| d.solid(*id).is_some_and(|t| shell_piece(t) && solid_box(t).is_some_and(|(lo, hi)| hi[0] - lo[0] < 32.0))).unwrap();
        d.put_solid(wall, None).unwrap();
        let open = d.render();
        assert_eq!(seal_under(path, open.clone()).unwrap(), (open, Under::NoShell));
    }

    #[test]
    fn a_packages_model_names_stay_in_the_work_folder() {
        let root = std::env::temp_dir().join(format!("pb_unpack_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dir = root.join("work");
        std::fs::create_dir_all(&dir).unwrap();
        write_unpacked(&dir, "models/props/Box.mdl", b"one").unwrap();
        assert_eq!(std::fs::read(dir.join("models/props/box.mdl")).unwrap(), b"one");
        // written once: a second name for the same file does not overwrite it
        write_unpacked(&dir, "MODELS\\props\\box.mdl", b"two").unwrap();
        assert_eq!(std::fs::read(dir.join("models/props/box.mdl")).unwrap(), b"one");
        for bad in [
            "models/../../escape.mdl",
            "models/props/../../../escape.mdl",
            "../models/x.mdl",
            "materials/x.vmt",
            "models/./x.mdl",
            "models/c:/x.mdl",
            "c:/models/x.mdl",
            "models/x.mdl:stream",
            "models/nul.mdl",
            "models/CON",
            "models/com1.vvd",
            "models/lpt9/x.mdl",
            "models/conout$.mdl",
            "models/x.mdl.",
            "models/x /y.mdl",
            "models/a|b.mdl",
            "models/a\u{1}.mdl",
            "models/",
        ] {
            assert!(write_unpacked(&dir, bad, b"x").is_err(), "{bad}");
        }
        assert!(!root.join("escape.mdl").exists() && !std::env::temp_dir().join("escape.mdl").exists());
        assert!(crate::vfs::safe_rel("models/console/con_box.mdl") && crate::vfs::safe_rel("models/comet/com10.mdl"));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_work_folder_is_new_and_leaves_only_logs() {
        let out = std::env::temp_dir().join(format!("pb_work_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&out);
        std::fs::create_dir_all(&out).unwrap();
        std::fs::write(out.join("m.bsp"), b"good").unwrap();
        let game = out.join("GarrysMod/garrysmod");
        let a = new_work(&out, &game).unwrap();
        let b = new_work(&out, &game).unwrap();
        let (pa, pb) = (a.to_path_buf(), b.to_path_buf());
        assert_ne!(pa, pb);
        assert!(pa.file_name().unwrap().to_str().is_some_and(work_name));
        for n in ["1-2", "1-2-3-4", "01-2-3", "1-02-3", "1-2-03", "1-2-100", "+1-2-3", "1-4294967296-3", "1-2-3 ", "a-2-3"] {
            assert!(!work_name(n), "{n}");
        }
        // a build that runs is never swept, however old its mark
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(3 * 86_400);
        a.mark().unwrap().set_modified(old).unwrap();
        // a folder not made by a build, and one left by a build cut short, both with an old mark nobody holds
        let (foreign, dead) = (out.join(WORK).join("mine"), out.join(WORK).join("1-2-3"));
        for d in [&foreign, &dead] {
            std::fs::create_dir_all(d.join("sub")).unwrap();
            std::fs::write(d.join(MARK), "").unwrap();
            std::fs::File::options().write(true).open(d.join(MARK)).unwrap().set_modified(old).unwrap();
        }
        let c = new_work(&out, &game).unwrap();
        assert!(pa.exists());
        assert!(foreign.join("sub").exists(), "a folder not made by a build is never removed");
        assert!(!dead.exists());
        std::fs::write(a.join("m.vmf"), b"cut").unwrap();
        std::fs::write(a.join("vbsp.log"), b"log").unwrap();
        close_work(a, &out, "m");
        close_work(b, &out, "m");
        drop(c);
        assert!(!pa.exists() && !pb.exists());
        assert_eq!(std::fs::read(out.join("m.bsp")).unwrap(), b"good");
        assert_eq!(std::fs::read(out.join("vbsp.log")).unwrap(), b"log");
        assert!(!out.join("m.vmf").exists());
        // a panic in the build still takes its folder away
        let w = new_work(&out, &game).unwrap();
        let pw = w.to_path_buf();
        assert!(std::panic::catch_unwind(std::panic::AssertUnwindSafe(move || {
            let _w = w;
            panic!("build fell over");
        }))
        .is_err());
        assert!(!pw.exists());
        // an output folder in the game's own folder, or one reached through a link: refused
        std::fs::create_dir_all(&game).unwrap();
        assert!(new_work(&game.join("maps"), &game).err().unwrap().contains("папке игры"));
        assert!(new_work(&out.join("GarrysMod"), &game).is_err());
        let alias = out.join("alias");
        crate::gameview::junction(&alias, &out.join("GarrysMod")).unwrap();
        assert!(new_work(&alias, &game).is_err(), "a link into the game");
        std::fs::remove_dir(&alias).unwrap();
        std::fs::write(out.join("n.bsp"), b"new map").unwrap();
        replace_with_copy(&out.join("n.bsp"), &out.join("m.bsp")).unwrap();
        assert_eq!(std::fs::read(out.join("m.bsp")).unwrap(), b"new map");
        assert!(!out.join("m.bsp.rh_part").exists());
        let _ = std::fs::remove_dir_all(&out);
    }

    #[test]
    fn a_repeated_build_has_a_time_for_every_stage_it_measured() {
        let out = std::env::temp_dir().join(format!("pb_times_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&out);
        std::fs::create_dir_all(&out).unwrap();
        let stages: Vec<String> = ["vbsp", "vvis", "vrad", "pack", "install"].map(String::from).to_vec();
        assert!(saved_times(&out, "draft", &stages).is_empty());
        let done: std::collections::HashMap<String, f64> = [("vbsp", 1.2), ("vvis", 0.4), ("vrad", 3.0), ("pack", 0.6), ("install", 0.0)].map(|(k, v)| (k.to_string(), v)).into();
        save_times(&out, "draft", &done);
        let t = saved_times(&out, "draft", &stages);
        assert_eq!(t.len(), 5);
        assert_eq!(t["pack"], 0.6);
        assert_eq!(t["install"], 0.0);
        // only the stages of this job
        assert_eq!(saved_times(&out, "draft", &stages[..3]).len(), 3);
        assert!(saved_times(&out, "full", &stages).is_empty());
        let _ = std::fs::remove_dir_all(&out);
    }

    #[test]
    fn the_shell_of_areas_is_exactly_around_their_union() {
        let t = 16.0;
        for parts in [
            vec![[0.0, 0.0, 0.0, 512.0, 256.0, 128.0]],
            // apart: two rooms
            vec![[0.0, 0.0, 0.0, 512.0, 512.0, 256.0], [1024.0, 0.0, 0.0, 1536.0, 512.0, 256.0]],
            // overlapping into an L, one of them taller, and one closer than two walls to the other
            vec![[0.0, 0.0, 0.0, 512.0, 512.0, 256.0], [256.0, 256.0, -64.0, 1024.0, 768.0, 512.0], [1040.0, 0.0, 0.0, 1200.0, 200.0, 100.0]],
        ] {
            let sh = union_shell(&parts, t);
            let within = |q: [f64; 3], g: f64| parts.iter().any(|p| (0..3).all(|k| q[k] > p[k] - g && q[k] < p[k + 3] + g));
            let covered = |q: [f64; 3]| sh.iter().any(|(a, z)| (0..3).all(|k| q[k] > a[k] && q[k] < z[k]));
            let mut bad = 0;
            // every point of the union grown by the wall is either inside an area or in a wall, never both
            let mut q = [-40.0f64, -40.0, -100.0];
            while q[2] < 560.0 {
                q[1] = -40.0;
                while q[1] < 820.0 {
                    q[0] = -40.0;
                    while q[0] < 1600.0 {
                        if within(q, t) && !within(q, 0.0) != covered(q) || within(q, 0.0) && covered(q) {
                            bad += 1;
                        }
                        q[0] += 7.3;
                    }
                    q[1] += 7.1;
                }
                q[2] += 6.9;
            }
            assert_eq!(bad, 0, "{parts:?}");
            assert!(sh.len() <= 40 * parts.len(), "{} boxes", sh.len());
        }
    }

    fn with_ent(t: &str, class: &str, name: &str, origin: &str, outputs: &[&str]) -> String {
        let mut d = crate::doc::Doc::from_text(PathBuf::from("m.vmf"), t.to_string()).unwrap();
        let id = d.alloc_id();
        let mut e = crate::doc::Ent { kv: Vec::new(), subs: String::new() };
        e.set("classname", class);
        e.set("targetname", name);
        e.set("origin", origin);
        if !outputs.is_empty() {
            e.subs = format!("\tconnections\n\t{{\n{}\t}}\n", outputs.iter().map(|o| format!("\t\t{o}\n")).collect::<String>());
        }
        d.put(id, Some(e)).unwrap();
        d.render()
    }

    fn sky_walls(d: &crate::doc::Doc) -> Vec<([f64; 3], [f64; 3])> {
        d.solids().filter_map(|(id, _)| d.solid(id)).filter(|t| materials(t).all(|m| m == "TOOLS/TOOLSSKYBOX")).filter_map(solid_box).collect()
    }

    #[test]
    fn what_crosses_an_area_edge_stays_inside_the_sky() {
        // a long wall through the area, a house half in it, the ground under all of it
        let mut t = with_box(&new_map(), [-1800.0, -16.0, 0.0], [1800.0, 16.0, 256.0], "DEV/DEV_MEASUREWALL01A");
        t = with_box(&t, [500.0, 200.0, 0.0], [900.0, 600.0, 300.0], "DEV/DEV_MEASUREGENERIC01B");
        // and a ground patch raised where it leaves the area
        let raised = t.replacen("\"row8\" \"0 0 0 0 0 0 0 0 0\"", "\"row8\" \"0 0 0 0 0 0 0 0 300\"", 1);
        assert_ne!(raised, t);
        let area = [-700.0f32, -700.0, -128.0, 700.0, 700.0, 640.0];
        let cut = cut_area(Path::new("m.vmf"), raised, &[area], [0.0, 0.0, 64.0]).unwrap();
        let d = crate::doc::Doc::from_text(PathBuf::from("m.vmf"), cut.text.clone()).unwrap();
        let walls = sky_walls(&d);
        let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
        for (a, z) in &walls {
            for k in 0..3 {
                lo[k] = lo[k].min(a[k]);
                hi[k] = hi[k].max(z[k]);
            }
        }
        let pieces: Vec<([f64; 3], [f64; 3])> = d.solids().filter_map(|(id, _)| d.solid(id)).filter(|t| !materials(t).all(|m| m == "TOOLS/TOOLSSKYBOX")).filter_map(piece_box).collect();
        assert!(pieces.len() >= 3, "{}", pieces.len());
        let wide = pieces.iter().filter(|(a, z)| a[0] < -700.0 || z[0] > 700.0).count();
        assert!(wide >= 2, "the wall and the house are kept whole");
        assert!(pieces.iter().any(|(_, z)| z[2] >= 299.0), "the raised ground is kept");
        for (a, z) in &pieces {
            // within the shell's outside and through none of its walls
            assert!((0..3).all(|k| a[k] >= lo[k] + SEAL - 0.01 && z[k] <= hi[k] - SEAL + 0.01), "{a:?} {z:?} out of {lo:?} {hi:?}");
            for (wa, wz) in &walls {
                assert!(!(0..3).all(|k| a[k] < wz[k] - 0.01 && z[k] > wa[k] + 0.01), "{a:?} {z:?} goes through the wall {wa:?} {wz:?}");
            }
        }
    }

    #[test]
    fn wiring_outside_the_area_comes_with_what_uses_it() {
        let mut t = new_map();
        t = with_ent(&t, "logic_auto", "start", "0 0 64", &["\"OnMapSpawn\" \"relay_out,Trigger,,0,-1\"", "\"OnMapSpawn\" \"door_model,SetAnimation,open,0,-1\""]);
        t = with_ent(&t, "logic_relay", "relay_out", "3000 0 64", &["\"OnTrigger\" \"timer_out,Enable,,0,-1\"", "\"OnTrigger\" \"far_lamp,TurnOn,,0,-1\""]);
        t = with_ent(&t, "logic_timer", "timer_out", "3000 200 64", &[]);
        t = with_ent(&t, "light", "far_lamp", "3000 300 64", &[]);
        t = with_ent(&t, "math_counter", "count_out", "-3000 0 64", &["\"OnHitMax\" \"start,Kill,,0,-1\""]);
        t = with_ent(&t, "logic_relay", "lonely", "3000 -300 64", &["\"OnTrigger\" \"far_lamp,TurnOff,,0,-1\""]);
        let mut d = crate::doc::Doc::from_text(PathBuf::from("m.vmf"), t).unwrap();
        let id = d.alloc_id();
        let mut e = crate::doc::Ent { kv: Vec::new(), subs: String::new() };
        e.set("classname", "prop_dynamic");
        e.set("targetname", "door_model");
        e.set("model", "models/props_c17/door01_left.mdl");
        e.set("origin", "-3000 300 64");
        d.put(id, Some(e)).unwrap();
        let area = [-512.0f32, -512.0, -128.0, 512.0, 512.0, 640.0];
        let cut = cut_area(Path::new("m.vmf"), d.render(), &[area], [0.0, 0.0, 64.0]).unwrap();
        let out = crate::doc::Doc::from_text(PathBuf::from("m.vmf"), cut.text.clone()).unwrap();
        let walls = sky_walls(&out);
        let lo: Vec<f64> = (0..3).map(|k| walls.iter().map(|w| w.0[k]).fold(f64::MAX, f64::min) + SEAL).collect();
        let hi: Vec<f64> = (0..3).map(|k| walls.iter().map(|w| w.1[k]).fold(f64::MIN, f64::max) - SEAL).collect();
        let at = |n: &str| out.points().find(|(_, e)| e.get("targetname") == Some(n)).and_then(|(_, e)| e.vec3("origin"));
        for n in ["start", "relay_out", "timer_out", "count_out"] {
            let o = at(n).unwrap_or_else(|| panic!("{n} is gone"));
            assert!((0..3).all(|k| o[k] as f64 >= lo[k] && o[k] as f64 <= hi[k]), "{n} at {o:?} is outside the sky");
        }
        assert!(at("lonely").is_none() && at("far_lamp").is_none() && at("door_model").is_none());
        assert_eq!(cut.linked, 3);
        let mut left = cut.left_out.clone();
        left.sort();
        assert_eq!(left, vec!["door_model".to_string(), "far_lamp".to_string()]);
    }

    #[test]
    fn areas_at_the_edge_or_thin_are_fitted_not_a_panic() {
        let (b, moved) = fit_part([-16384.0, -16384.0, -16384.0, 16384.0, 16384.0, 16384.0]);
        assert!(moved && b.iter().all(|v| v.abs() <= EDGE));
        let (b, moved) = fit_part([0.0, 0.0, 0.0, 8.0, 512.0, 512.0]);
        assert!(moved && b[3] - b[0] >= THIN && b[4] - b[1] == 512.0);
        let (b, moved) = fit_part([20000.0, 0.0, 0.0, 20010.0, 512.0, 512.0]);
        assert!(moved && b[3] <= EDGE && b[3] - b[0] >= THIN, "{b:?}");
        assert!(!fit_part([-512.0, -512.0, 0.0, 512.0, 512.0, 512.0]).1);
        // a whole-map light far off is put into a thin area without panicking; the walls stay inside the edge
        for area in [[0.0f32, 0.0, 0.0, 8.0, 512.0, 512.0], [-16384.0, -16384.0, -16384.0, 16384.0, 16384.0, 16384.0]] {
            let cut = cut_area(Path::new("m.vmf"), new_map(), &[area], [0.0, 0.0, 64.0]).unwrap();
            assert!(cut.fitted);
            let d = crate::doc::Doc::from_text(PathBuf::from("m.vmf"), cut.text).unwrap();
            for (a, z) in sky_walls(&d) {
                assert!((0..3).all(|k| a[k] >= -16384.0 && z[k] <= 16384.0), "{a:?} {z:?}");
            }
        }
    }

    #[test]
    fn thirty_two_areas_build_quickly() {
        let parts: Vec<[f32; 6]> = (0..32).map(|i| {
            let (x, y) = ((i % 8) as f32 * 600.0 - 2400.0, (i / 8) as f32 * 600.0 - 1200.0);
            [x, y, -128.0, x + 400.0, y + 400.0, 512.0 + i as f32 * 8.0]
        }).collect();
        let t0 = Instant::now();
        let cut = cut_area(Path::new("m.vmf"), new_map(), &parts, [0.0, 0.0, 64.0]).unwrap();
        let took = t0.elapsed().as_secs_f64();
        let d = crate::doc::Doc::from_text(PathBuf::from("m.vmf"), cut.text).unwrap();
        eprintln!("32 areas on a new map: {took:.2} s, {} sky walls", sky_walls(&d).len());
        assert!(took < 5.0, "{took} s");
        // apart, each of its own height: the shell's grid at its largest
        let apart: Vec<[f64; 6]> = parts.iter().map(|p| p.map(|v| v as f64)).collect();
        let t0 = Instant::now();
        let sh = union_shell(&apart, SEAL);
        let took = t0.elapsed().as_secs_f64();
        eprintln!("32 areas apart: shell {took:.2} s, {} walls", sh.len());
        assert!(took < 5.0 && sh.len() <= 32 * 6 * 4, "{took} s, {} walls", sh.len());
    }

    /// The new map without its ground: blocks only, so a test sees just its own pieces.
    fn no_ground() -> String {
        let mut d = crate::doc::Doc::from_text(PathBuf::from("m.vmf"), new_map()).unwrap();
        let disps: Vec<u64> = d.solids().map(|(id, _)| id).filter(|id| d.solid(*id).is_some_and(crate::brushedit::has_disp)).collect();
        for id in disps {
            d.put_solid(id, None).unwrap();
        }
        d.render()
    }

    /// One ground patch of the new map, the one from (0, 0), made `k` times as big; the others gone.
    fn one_tile(k: f64) -> String {
        let mut d = crate::doc::Doc::from_text(PathBuf::from("m.vmf"), new_map()).unwrap();
        let disps: Vec<u64> = d.solids().map(|(id, _)| id).filter(|id| d.solid(*id).is_some_and(crate::brushedit::has_disp)).collect();
        let keep = disps.iter().copied().find(|id| d.solid(*id).and_then(solid_box).is_some_and(|(lo, _)| lo[0] == 0.0 && lo[1] == 0.0)).unwrap();
        for id in disps.iter().filter(|id| **id != keep) {
            d.put_solid(*id, None).unwrap();
        }
        let scale = |line: &str| {
            let mut out = String::new();
            let mut num = String::new();
            let flush = |num: &mut String, out: &mut String| {
                if !num.is_empty() {
                    out.push_str(&crate::doc::fmt_num((num.parse::<f64>().unwrap() * k) as f32));
                    num.clear();
                }
            };
            for c in line.chars() {
                if c.is_ascii_digit() || c == '.' || (c == '-' && num.is_empty()) {
                    num.push(c);
                } else {
                    flush(&mut num, &mut out);
                    out.push(c);
                }
            }
            flush(&mut num, &mut out);
            out
        };
        let t: String = d.solid(keep).unwrap().split_inclusive('\n').map(|l| if l.contains("\"plane\"") || l.contains("\"startposition\"") { scale(l) } else { l.to_string() }).collect();
        d.put_solid(keep, Some(t)).unwrap();
        d.render()
    }

    fn cut_of(t: String, area: [f32; 6]) -> (Cut, Vec<([f64; 3], [f64; 3])>, ([f64; 3], [f64; 3])) {
        let cut = cut_area(Path::new("m.vmf"), t, &[area], [area[0] + 32.0, area[1] + 32.0, 64.0]).unwrap();
        let d = crate::doc::Doc::from_text(PathBuf::from("m.vmf"), cut.text.clone()).unwrap();
        let walls = sky_walls(&d);
        let lo = [0, 1, 2].map(|k| walls.iter().map(|w| w.0[k]).fold(f64::MAX, f64::min) + SEAL);
        let hi = [0, 1, 2].map(|k| walls.iter().map(|w| w.1[k]).fold(f64::MIN, f64::max) - SEAL);
        let pieces = d.solids().filter_map(|(id, _)| d.solid(id)).filter(|t| !materials(t).all(|m| m == "TOOLS/TOOLSSKYBOX")).filter_map(piece_box).collect();
        (cut, pieces, (lo, hi))
    }

    #[test]
    fn what_reaches_into_the_grown_room_comes_too() {
        let mut t = with_box(&no_ground(), [400.0, 100.0, 0.0], [800.0, 200.0, 128.0], "DEV/DEV_MEASUREGENERIC01B");
        // only the grown room reaches it
        t = with_box(&t, [700.0, 150.0, 0.0], [1100.0, 250.0, 128.0], "DEV/DEV_MEASUREWALL01A");
        t = with_box(&t, [2000.0, 0.0, 0.0], [2100.0, 100.0, 128.0], "DEV/DEV_MEASURECRATE01");
        let (cut, pieces, (lo, hi)) = cut_of(t, [0.0, 0.0, -128.0, 512.0, 512.0, 640.0]);
        assert!(cut.text.contains("DEV/DEV_MEASUREWALL01A") && !cut.text.contains("DEV/DEV_MEASURECRATE01"), "the second block in, the far one out");
        assert_eq!((lo[0], hi[0]), (0.0, 1100.0));
        assert!(pieces.iter().all(|(a, z)| (0..3).all(|k| a[k] >= lo[k] - 0.01 && z[k] <= hi[k] + 0.01)));
        assert!(cut.grown.iter().any(|g| g.0 == 0 && g.1 == "блоки" && !g.2), "{:?}", cut.grown);
    }

    #[test]
    fn a_long_wall_is_cut_where_the_growth_stops() {
        let t = with_box(&no_ground(), [-2000.0, -16.0, 0.0], [2000.0, 16.0, 256.0], "DEV/DEV_MEASUREWALL01A");
        let (cut, pieces, (lo, hi)) = cut_of(t, [-256.0, -256.0, -128.0, 256.0, 256.0, 640.0]);
        assert_eq!((lo[0], hi[0]), (-256.0 - REACH, 256.0 + REACH), "the room stops at the reach");
        let wall = pieces.iter().find(|(a, z)| z[0] - a[0] > 1000.0).expect("the wall is kept");
        assert_eq!((wall.0[0], wall.1[0]), (-256.0 - REACH, 256.0 + REACH), "cut at the reach");
        assert_eq!(cut.grown, vec![(0, "длинная стена", true, false)]);
    }

    #[test]
    fn ground_under_an_area_is_kept_whole() {
        // a 2048 patch under a 512 area: within the reach, whole, and the room around it
        // a crate on the same patch but away from the area is not the area's
        let t = with_box(&one_tile(4.0), [100.0, 100.0, 0.0], [200.0, 200.0, 96.0], "DEV/DEV_MEASURECRATE01");
        let (cut, pieces, (lo, hi)) = cut_of(t, [768.0, 768.0, -128.0, 1280.0, 1280.0, 640.0]);
        assert!(!cut.text.contains("DEV/DEV_MEASURECRATE01"));
        let tile = pieces.iter().find(|(a, z)| z[0] - a[0] > 2000.0).expect("the ground is kept");
        assert_eq!((tile.0[0], tile.1[0], tile.0[1], tile.1[1]), (0.0, 2048.0, 0.0, 2048.0));
        assert_eq!((lo[0], hi[0], lo[1], hi[1]), (0.0, 2048.0, 0.0, 2048.0));
        assert_eq!(cut.grown, vec![(0, "земля", false, false)]);
        // a 4096 one goes past the reach: still whole, and said so
        let (cut, pieces, (lo, hi)) = cut_of(one_tile(8.0), [1792.0, 1792.0, -128.0, 2304.0, 2304.0, 640.0]);
        assert!(pieces.iter().any(|(a, z)| a[0] == 0.0 && z[0] == 4096.0));
        assert_eq!((lo[0], hi[0]), (0.0, 4096.0));
        assert_eq!(cut.grown, vec![(0, "земля", false, true)]);
    }

    #[test]
    fn only_wiring_is_brought_in_from_outside() {
        let mut t = new_map();
        t = with_ent(&t, "logic_auto", "start", "0 0 64", &["\"OnMapSpawn\" \"snd,PlaySound,,0,-1\"", "\"OnMapSpawn\" \"scape,Enable,,0,-1\"", "\"OnMapSpawn\" \"dest,Use,,0,-1\"", "\"OnMapSpawn\" \"tmpl,ForceSpawn,,0,-1\"", "\"OnMapSpawn\" \"glob,TurnOn,,0,-1\"", "\"OnMapSpawn\" \"cmd,Command,,0,-1\""]);
        for (class, name) in [("ambient_generic", "snd"), ("env_soundscape", "scape"), ("info_teleport_destination", "dest"), ("point_template", "tmpl"), ("env_global", "glob"), ("game_text", "cmd")] {
            t = with_ent(&t, class, name, "3000 0 64", &[]);
        }
        let cut = cut_area(Path::new("m.vmf"), t, &[[-512.0, -512.0, -128.0, 512.0, 512.0, 640.0]], [0.0, 0.0, 64.0]).unwrap();
        let out = crate::doc::Doc::from_text(PathBuf::from("m.vmf"), cut.text.clone()).unwrap();
        let has = |n: &str| out.points().any(|(_, e)| e.get("targetname") == Some(n));
        assert!(has("glob") && has("cmd"), "wiring comes");
        let mut left = cut.left_out.clone();
        left.sort();
        assert_eq!(left, vec!["dest", "scape", "snd", "tmpl"], "what goes by its place stays out, named");
        assert!(["snd", "scape", "dest", "tmpl"].iter().all(|n| !has(n)));
    }

    // ------------------------------------------------------------------ what a cut must never do

    fn corners(lo: [f64; 3], hi: [f64; 3]) -> Vec<[f64; 3]> {
        (0..8).map(|i| [if i & 1 == 0 { lo[0] } else { hi[0] }, if i & 2 == 0 { lo[1] } else { hi[1] }, if i & 4 == 0 { lo[2] } else { hi[2] }]).collect()
    }

    /// Brushes wrapped round each set of points: world ones, or the brushes of one new brush thing with `kv`.
    fn with_thing(t: &str, bodies: &[Vec<[f64; 3]>], mat: &str, kv: &[(&str, &str)]) -> String {
        let mut d = crate::doc::Doc::from_text(PathBuf::from("m.vmf"), t.to_string()).unwrap();
        let owner = (!kv.is_empty()).then(|| d.alloc_id());
        for pts in bodies {
            let ids: Vec<u64> = (0..64).map(|_| d.alloc_id()).collect();
            let mut it = ids.iter().copied();
            let b = crate::reshape::solid_from_points(pts, mat, || it.next().unwrap()).unwrap();
            let o = match owner {
                None => crate::doc::SolidOwner::World,
                Some(id) => crate::doc::SolidOwner::New { id, kv: kv.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(), conn: String::new() },
            };
            d.add_solid(ids[0], b, o).unwrap();
        }
        d.render()
    }

    fn with_kv(t: &str, class: &str, origin: &str, kv: &[(&str, &str)], outputs: &[&str]) -> String {
        let mut d = crate::doc::Doc::from_text(PathBuf::from("m.vmf"), t.to_string()).unwrap();
        let id = d.alloc_id();
        let mut e = crate::doc::Ent { kv: Vec::new(), subs: String::new() };
        e.set("classname", class);
        e.set("origin", origin);
        for (k, v) in kv {
            e.set(k, *v);
        }
        if !outputs.is_empty() {
            e.subs = format!("\tconnections\n\t{{\n{}\t}}\n", outputs.iter().map(|o| format!("\t\t{o}\n")).collect::<String>());
        }
        d.put(id, Some(e)).unwrap();
        d.render()
    }

    /// Inside a sealed room: in no sky wall, and a wall every way out.
    fn enclosed(walls: &[([f64; 3], [f64; 3])], p: [f64; 3]) -> bool {
        let in_wall = walls.iter().any(|(a, z)| (0..3).all(|k| p[k] > a[k] && p[k] < z[k]));
        let way = |k: usize, up: bool| walls.iter().any(|(a, z)| (0..3).all(|j| j == k || (p[j] >= a[j] && p[j] <= z[j])) && if up { z[k] > p[k] } else { a[k] < p[k] });
        !in_wall && (0..3).all(|k| way(k, true) && way(k, false))
    }

    /// Every brush of the cut but the sky walls: its materials and its box.
    fn pieces_of(d: &crate::doc::Doc) -> Vec<(Vec<String>, ([f64; 3], [f64; 3]))> {
        d.solids()
            .filter_map(|(id, _)| d.solid(id))
            .filter(|t| !materials(t).all(|m| m == "TOOLS/TOOLSSKYBOX"))
            .filter_map(|t| piece_box(t).map(|b| (materials(t).map(str::to_string).collect(), b)))
            .collect()
    }

    /// Nothing of the cut pokes through a sky wall or out of the sky.
    fn sealed(d: &crate::doc::Doc) {
        let walls = sky_walls(d);
        for (m, (a, z)) in pieces_of(d) {
            for (wa, wz) in &walls {
                assert!(!(0..3).all(|k| a[k] < wz[k] - 0.01 && z[k] > wa[k] + 0.01), "{m:?} {a:?} {z:?} goes through the wall {wa:?} {wz:?}");
            }
            let c = [0, 1, 2].map(|k| (a[k] + z[k]) / 2.0);
            if !m.iter().any(|x| x.starts_with("TOOLS/")) || m.iter().all(|x| x == "TOOLS/TOOLSNODRAW") {
                assert!(enclosed(&walls, c), "{m:?} {a:?} {z:?} is out in the void");
            }
        }
    }

    fn origin_of(d: &crate::doc::Doc, class: &str) -> Option<[f64; 3]> {
        d.heads().into_iter().find(|(_, h)| h.class() == class).and_then(|(_, h)| h.get("origin").map(|o| {
            let v: Vec<f64> = o.split_whitespace().filter_map(|x| x.parse().ok()).collect();
            [v[0], v[1], v[2]]
        }))
    }

    const AREA: [f32; 6] = [-256.0, -256.0, -128.0, 256.0, 256.0, 640.0];

    #[test]
    fn kept_brush_things_and_the_start_stand_inside_the_sky() {
        let mut t = with_thing(&no_ground(), &[corners([0.0, 0.0, 0.0], [64.0, 64.0, 64.0]), corners([3000.0, 0.0, 0.0], [3064.0, 64.0, 64.0])], "TOOLS/TOOLSTRIGGER", &[("classname", "trigger_multiple"), ("origin", "1532 32 32")]);
        // a long gate hung out within the reach: cut at it, its hinge stays where it is
        t = with_thing(&t, &[corners([100.0, -8.0, 0.0], [1700.0, 8.0, 128.0])], "DEV/DEV_MEASUREGENERIC01", &[("classname", "func_door_rotating"), ("targetname", "gate"), ("origin", "1200 0 64")]);
        let cut = cut_area(Path::new("m.vmf"), t, &[AREA], [16380.0, 0.0, 64.0]).unwrap();
        let d = crate::doc::Doc::from_text(PathBuf::from("m.vmf"), cut.text.clone()).unwrap();
        let walls = sky_walls(&d);
        for class in ["trigger_multiple", "func_door_rotating", "info_player_start"] {
            let o = origin_of(&d, class).unwrap_or_else(|| panic!("{class} is gone"));
            assert!(enclosed(&walls, o), "{class} at {o:?} is out in the void");
        }
        assert_eq!(origin_of(&d, "func_door_rotating"), Some([1200.0, 0.0, 64.0]), "the hinge stays");
        sealed(&d);
    }

    #[test]
    fn a_slanted_wall_counts_by_where_it_really_is() {
        let slant = |a: f64, b: f64, x0: f64, x1: f64| {
            let mut v = Vec::new();
            for z in [0.0, 128.0] {
                v.extend([[x0, a - x0, z], [x0, b - x0, z], [x1, a - x1, z], [x1, b - x1, z]]);
            }
            v
        };
        // its box covers the area, the wall itself is far from it
        let mut t = with_thing(&no_ground(), &[slant(3100.0, 3132.0, 0.0, 3100.0)], "DEV/DEV_MEASUREWALL01C", &[]);
        // and one that does go through, long both ways
        t = with_thing(&t, &[slant(400.0, 432.0, -1500.0, 1900.0)], "DEV/DEV_MEASUREGENERIC01", &[]);
        let cut = cut_area(Path::new("m.vmf"), t, &[[0.0, 0.0, -128.0, 500.0, 500.0, 640.0]], [64.0, 64.0, 64.0]).unwrap();
        assert!(!cut.text.contains("DEV/DEV_MEASUREWALL01C"), "the far wall is not the area's");
        assert!(cut.text.contains("DEV/DEV_MEASUREGENERIC01"), "the one through it is");
        sealed(&crate::doc::Doc::from_text(PathBuf::from("m.vmf"), cut.text).unwrap());
    }

    #[test]
    fn walls_are_whole_units_and_never_on_a_seam() {
        for second in [512.0, 512.0 + 1e-9, 511.999] {
            let parts = [[0.0, 0.0, 0.0, 511.95, 512.0, 512.0], [second, 0.0, 0.0, 1024.0, 512.0, 512.0]];
            let sh = union_shell(&parts, SEAL);
            for (a, z) in &sh {
                assert!((0..3).all(|k| z[k] - a[k] >= 1.0), "a sliver of a wall {a:?} {z:?}");
                assert!((0..3).all(|k| a[k] == a[k].round() && z[k] == z[k].round()), "off the unit {a:?} {z:?}");
                for x in [511.97, 512.0, 512.001] {
                    let q = [x, 256.0, 256.0];
                    assert!(!(0..3).all(|k| q[k] > a[k] && q[k] < z[k]), "a wall across the seam {a:?} {z:?}");
                }
            }
        }
    }

    #[test]
    fn a_floor_under_two_areas_grows_each_on_its_own() {
        let floor = |x: f64, y: f64| with_box(&no_ground(), [0.0, 0.0, -16.0], [x, y, 0.0], "DEV/DEV_MEASUREGENERIC01B");
        // two areas far apart over one floor: neither reaches the other
        let cut = cut_area(Path::new("m.vmf"), floor(4200.0, 200.0), &[[0.0, 0.0, -128.0, 200.0, 200.0, 640.0], [4000.0, 0.0, -128.0, 4200.0, 200.0, 640.0]], [64.0, 64.0, 64.0]).unwrap();
        let d = crate::doc::Doc::from_text(PathBuf::from("m.vmf"), cut.text.clone()).unwrap();
        sealed(&d);
        assert!(pieces_of(&d).iter().all(|(_, (a, z))| !(a[0] < 2100.0 && z[0] > 2100.0)), "nothing between them: {:?}", pieces_of(&d));
        // an L: the floor in its crook is not in it
        let cut = cut_area(Path::new("m.vmf"), floor(3000.0, 3000.0), &[[0.0, 0.0, -128.0, 3000.0, 200.0, 640.0], [0.0, 0.0, -128.0, 200.0, 3000.0, 640.0]], [64.0, 64.0, 64.0]).unwrap();
        let d = crate::doc::Doc::from_text(PathBuf::from("m.vmf"), cut.text.clone()).unwrap();
        sealed(&d);
        let q = [2000.0, 2000.0, -8.0];
        assert!(pieces_of(&d).iter().all(|(_, (a, z))| !(0..3).all(|k| q[k] > a[k] && q[k] < z[k])), "the crook stays empty: {:?}", pieces_of(&d));
        // a wall that reaches the second area only once another block has grown it: whole across the room
        let mut t = with_box(&no_ground(), [400.0, 50.0, 0.0], [1650.0, 150.0, 64.0], "DEV/DEV_MEASUREWALL01A");
        t = with_box(&t, [1400.0, 50.0, 64.0], [1750.0, 150.0, 128.0], "DEV/DEV_MEASURECRATE01");
        let cut = cut_area(Path::new("m.vmf"), t, &[[0.0, 0.0, -128.0, 500.0, 200.0, 640.0], [1700.0, 0.0, -128.0, 2200.0, 200.0, 640.0]], [64.0, 64.0, 64.0]).unwrap();
        let d = crate::doc::Doc::from_text(PathBuf::from("m.vmf"), cut.text.clone()).unwrap();
        sealed(&d);
        let mut wall: Vec<(f64, f64)> = pieces_of(&d).into_iter().filter(|(m, _)| m.iter().any(|x| x == "DEV/DEV_MEASUREWALL01A")).map(|(_, (a, z))| (a[0], z[0])).collect();
        wall.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut reach = wall.first().map_or(f64::NAN, |w| w.0);
        for w in &wall {
            if w.0 <= reach + 0.01 {
                reach = reach.max(w.1);
            }
        }
        assert_eq!((wall.first().map(|w| w.0), reach), (Some(400.0), 1650.0), "the wall whole, no gap: {wall:?}");
    }

    #[test]
    fn nodraw_that_is_not_the_maps_shell_stays() {
        let mut t = with_thing(&no_ground(), &[corners([400.0, -16.0, 0.0], [700.0, 16.0, 128.0])], "TOOLS/TOOLSNODRAW", &[("classname", "func_brush"), ("targetname", "nb")]);
        t = with_box(&t, [-700.0, 100.0, 0.0], [-300.0, 116.0, 256.0], "TOOLS/TOOLSNODRAW");
        // inside two areas that touch, across their seam
        t = with_box(&t, [400.0, -300.0, 0.0], [600.0, -280.0, 64.0], "TOOLS/TOOLSNODRAW");
        let areas = [[-512.0, -512.0, -128.0, 512.0, 512.0, 640.0], [512.0, -512.0, -128.0, 1024.0, 0.0, 640.0]];
        let cut = cut_area(Path::new("m.vmf"), t, &areas, [0.0, 0.0, 64.0]).unwrap();
        let d = crate::doc::Doc::from_text(PathBuf::from("m.vmf"), cut.text.clone()).unwrap();
        assert!(d.heads().iter().any(|(_, h)| h.get("targetname") == Some("nb")), "the nodraw brush thing is kept");
        let nodraw: Vec<([f64; 3], [f64; 3])> = pieces_of(&d).into_iter().filter(|(m, _)| m.iter().all(|x| x == "TOOLS/TOOLSNODRAW")).map(|(_, b)| b).collect();
        assert!(nodraw.iter().any(|(a, z)| a[0] <= -512.0 && z[0] >= -300.0 && a[1] == 100.0), "the inner nodraw wall across the edge: {nodraw:?}");
        assert!(nodraw.iter().any(|(a, z)| a[0] == 400.0 && z[0] == 600.0 && a[1] == -300.0), "the one across the seam: {nodraw:?}");
        // the map's own shell still goes: nothing as big as the map is kept
        assert!(pieces_of(&d).iter().all(|(_, (a, z))| z[0] - a[0] < 4000.0), "{:?}", pieces_of(&d));
        sealed(&d);
    }

    #[test]
    fn area_portals_are_turned_off_in_an_area_build() {
        let mut t = with_thing(&no_ground(), &[corners([0.0, -64.0, 0.0], [8.0, 64.0, 128.0])], "TOOLS/TOOLSAREAPORTAL", &[("classname", "func_areaportal"), ("target", "door1"), ("StartOpen", "1")]);
        t = with_thing(&t, &[corners([100.0, -64.0, 0.0], [108.0, 64.0, 128.0])], "TOOLS/TOOLSAREAPORTAL", &[("classname", "func_areaportalwindow"), ("target", "glass"), ("FadeStartDist", "128"), ("FadeDist", "512")]);
        t = with_thing(&t, &[corners([96.0, -64.0, 0.0], [112.0, 64.0, 128.0])], "GLASS/GLASSWINDOW001A", &[("classname", "func_brush"), ("targetname", "glass")]);
        let cut = cut_area(Path::new("m.vmf"), t, &[AREA], [-128.0, 0.0, 64.0]).unwrap();
        let d = crate::doc::Doc::from_text(PathBuf::from("m.vmf"), cut.text.clone()).unwrap();
        assert!(!d.heads().iter().any(|(_, h)| h.class().starts_with("func_areaportal")), "no portal left");
        assert!(!cut.text.contains("TOOLS/TOOLSAREAPORTAL"));
        assert!(d.heads().iter().any(|(_, h)| h.get("targetname") == Some("glass")), "the window's glass stays");
        assert_eq!(cut.portals, 2);
    }

    #[test]
    fn ground_counts_by_its_surface_not_its_block() {
        let t = one_tile(8.0);
        let d = crate::doc::Doc::from_text(PathBuf::from("m.vmf"), t.clone()).unwrap();
        let (lo, hi) = d.solids().filter_map(|(id, _)| d.solid(id)).find(|t| crate::brushedit::has_disp(t)).and_then(solid_box).unwrap();
        assert!(hi[2] - lo[2] >= 100.0, "a block thick enough to stand an area in: {lo:?} {hi:?}");
        // an area in the block's lower part, under the ground's surface on its top
        let z0 = lo[2] + 8.0;
        let cut = cut_area(Path::new("m.vmf"), t, &[[1000.0, 1000.0, z0 as f32, 1400.0, 1400.0, (z0 + 64.0) as f32]], [1100.0, 1100.0, (z0 + 16.0) as f32]).unwrap();
        assert!(cut.grown.is_empty() && !crate::brushedit::has_disp(&cut.text), "{:?}", cut.grown);
    }

    #[test]
    fn ground_at_the_engine_edge_stays_inside_the_sky() {
        let t = one_tile(1.0);
        let mut d = crate::doc::Doc::from_text(PathBuf::from("m.vmf"), t).unwrap();
        let id = d.solids().map(|(id, _)| id).find(|id| d.solid(*id).is_some_and(crate::brushedit::has_disp)).unwrap();
        // moved so its far side is on the engine's edge
        let shift = |line: &str, dx: f64| {
            let mut out = String::new();
            let mut num = String::new();
            let mut n = 0;
            let mut flush = |num: &mut String, out: &mut String| {
                if !num.is_empty() {
                    let v: f64 = num.parse().unwrap();
                    out.push_str(&crate::doc::fmt_num((if n % 3 == 0 { v + dx } else { v }) as f32));
                    n += 1;
                    num.clear();
                }
            };
            for c in line.chars() {
                if c.is_ascii_digit() || c == '.' || (c == '-' && num.is_empty()) {
                    num.push(c);
                } else {
                    flush(&mut num, &mut out);
                    out.push(c);
                }
            }
            flush(&mut num, &mut out);
            out
        };
        let (_, hi) = solid_box(d.solid(id).unwrap()).unwrap();
        let dx = 16360.0 - hi[0];
        let moved: String = d.solid(id).unwrap().split_inclusive('\n').map(|l| if l.contains("\"plane\"") || l.contains("\"startposition\"") { shift(l, dx) } else { l.to_string() }).collect();
        d.put_solid(id, Some(moved)).unwrap();
        let cut = cut_area(Path::new("m.vmf"), d.render(), &[[15800.0, 0.0, -128.0, 16100.0, 400.0, 640.0]], [15900.0, 100.0, 64.0]).unwrap();
        let out = crate::doc::Doc::from_text(PathBuf::from("m.vmf"), cut.text).unwrap();
        let walls = sky_walls(&out);
        assert!(walls.iter().all(|(a, z)| (0..3).all(|k| a[k] >= -16384.0 && z[k] <= 16384.0)));
        let room_hi = walls.iter().map(|w| w.1[0]).fold(f64::MIN, f64::max) - SEAL;
        let ground = pieces_of(&out).into_iter().map(|(_, (_, z))| z[0]).fold(f64::MIN, f64::max);
        assert!(ground <= room_hi + 0.01, "the ground to {ground}, the room to {room_hi}");
    }

    #[test]
    fn what_goes_by_its_place_is_not_moved() {
        let mut t = no_ground();
        t = with_ent(&t, "logic_auto", "start", "0 0 64", &["\"OnMapSpawn\" \"auto,Enable,,0,-1\""]);
        t = with_kv(&t, "color_correction", "3000 0 64", &[("targetname", "cc_near"), ("maxfalloff", "200")], &[]);
        t = with_kv(&t, "color_correction", "3000 100 64", &[("targetname", "cc_all"), ("maxfalloff", "-1")], &[]);
        t = with_kv(&t, "logic_active_autosave", "3000 200 64", &[("targetname", "auto")], &[]);
        t = with_kv(&t, "env_sun", "3000 0 1000", &[("targetname", "sun"), ("target", "sunt"), ("use_angles", "0")], &[]);
        t = with_kv(&t, "info_target", "3000 0 0", &[("targetname", "sunt")], &[]);
        let cut = cut_area(Path::new("m.vmf"), t, &[AREA], [0.0, 0.0, 64.0]).unwrap();
        let d = crate::doc::Doc::from_text(PathBuf::from("m.vmf"), cut.text.clone()).unwrap();
        let named = |n: &str| d.points().find(|(_, e)| e.get("targetname") == Some(n)).map(|(_, e)| e.clone());
        assert!(named("cc_near").is_none(), "a colour correction with a reach stays where it works");
        assert!(named("cc_all").is_some(), "one for the whole map comes in");
        assert!(named("auto").is_none() && cut.left_out.iter().any(|n| n == "auto"), "the autosave checks distance: {:?}", cut.left_out);
        let sun = named("sun").expect("the sun comes in");
        assert_eq!((sun.get("use_angles"), sun.get("angles")), (Some("1"), Some("90 0 0")), "aimed as it was aimed at its target");
        let walls = sky_walls(&d);
        for n in ["cc_all", "sun"] {
            let o = named(n).and_then(|e| e.vec3("origin")).unwrap();
            assert!(enclosed(&walls, o.map(|v| v as f64)), "{n} at {o:?}");
        }
    }

    #[test]
    fn outputs_by_class_count_as_wiring() {
        let mut t = no_ground();
        t = with_kv(&t, "env_tonemap_controller", "3000 0 64", &[], &[]);
        t = with_kv(&t, "logic_auto", "3000 100 64", &[("targetname", "far_auto")], &["\"OnMapSpawn\" \"env_tonemap_controller,SetBloomScale,2,0,-1\""]);
        let cut = cut_area(Path::new("m.vmf"), t, &[AREA], [0.0, 0.0, 64.0]).unwrap();
        assert!(cut.text.contains("far_auto"), "the logic_auto that drives a kept controller comes");
    }

    #[test]
    fn a_sky_camera_drawn_into_an_area_stays() {
        let mut t = no_ground();
        t = with_kv(&t, "sky_camera", "100 0 64", &[("scale", "16")], &[]);
        let cut = cut_area(Path::new("m.vmf"), t.clone(), &[AREA], [0.0, 0.0, 64.0]).unwrap();
        assert!(cut.text.contains("sky_camera"));
        let cut = cut_area(Path::new("m.vmf"), t, &[[1000.0, 1000.0, -128.0, 1400.0, 1400.0, 640.0]], [1100.0, 1100.0, 64.0]).unwrap();
        assert!(!cut.text.contains("sky_camera"), "outside the areas its room is not built");
    }

    #[test]
    fn a_thing_on_the_edge_is_moved_off_the_sky_wall() {
        let t = with_kv(&no_ground(), "light", "256 0 64", &[("targetname", "edge_lamp")], &[]);
        let cut = cut_area(Path::new("m.vmf"), t, &[AREA], [0.0, 0.0, 64.0]).unwrap();
        let d = crate::doc::Doc::from_text(PathBuf::from("m.vmf"), cut.text).unwrap();
        let o = d.points().find(|(_, e)| e.get("targetname") == Some("edge_lamp")).and_then(|(_, e)| e.vec3("origin")).expect("kept");
        assert!(o[0] < 255.5, "{o:?}");
    }

    #[test]
    fn a_cut_clip_brush_stays_a_clip_brush() {
        let t = with_box(&no_ground(), [-2000.0, -16.0, 0.0], [2000.0, 16.0, 256.0], "TOOLS/TOOLSPLAYERCLIP");
        let cut = cut_area(Path::new("m.vmf"), t, &[AREA], [0.0, 0.0, 64.0]).unwrap();
        let d = crate::doc::Doc::from_text(PathBuf::from("m.vmf"), cut.text).unwrap();
        let clip: Vec<Vec<String>> = pieces_of(&d).into_iter().map(|(m, _)| m).filter(|m| m.iter().any(|x| x == "TOOLS/TOOLSPLAYERCLIP")).collect();
        assert!(!clip.is_empty() && clip.iter().all(|m| m.iter().all(|x| x == "TOOLS/TOOLSPLAYERCLIP")), "{clip:?}");
    }

    #[test]
    fn odd_boxes_do_not_panic() {
        assert!(union_shell(&[], SEAL).is_empty());
        let _ = union_shell(&[[0.0; 6]], SEAL);
        assert_eq!(union_shell(&[[10.0, 10.0, 10.0, 0.0, 0.0, 0.0]], SEAL), union_shell(&[[0.0, 0.0, 0.0, 10.0, 10.0, 10.0]], SEAL));
        assert!(union_shell(&[[f64::NAN, 0.0, 0.0, 10.0, 10.0, 10.0]], SEAL).is_empty());
        assert!(union_shell(&[[0.0, 0.0, 0.0, 10.0, 10.0, 10.0]], 0.0).is_empty());
        assert!(fit_part([f64::NAN; 6]).1, "a box that was not a number had to be fitted");
        let many: Vec<[f32; 6]> = (0..40).map(|i| [i as f32 * 100.0, 0.0, 0.0, i as f32 * 100.0 + 64.0, 64.0, 64.0]).collect();
        let r = cut_area(Path::new("m.vmf"), new_map(), &many, [0.0, 0.0, 64.0]);
        assert!(r.as_ref().is_err_and(|e| e.contains("32")), "{:?}", r.map(|c| c.solids));
    }

    #[test]
    fn a_hinge_too_far_drops_its_thing_not_the_sky() {
        // within the reach the room takes the hinge in; past it the gate is not built and the window says so
        let mut t = with_thing(&no_ground(), &[corners([100.0, -8.0, 0.0], [900.0, 8.0, 128.0])], "DEV/DEV_MEASUREGENERIC01", &[("classname", "func_door_rotating"), ("targetname", "near_gate"), ("origin", "1200 0 64")]);
        t = with_thing(&t, &[corners([100.0, 100.0, 0.0], [300.0, 116.0, 128.0])], "DEV/DEV_MEASUREWALL01A", &[("classname", "func_door_rotating"), ("targetname", "far_gate"), ("origin", "9000 108 64")]);
        let cut = cut_area(Path::new("m.vmf"), t, &[AREA], [0.0, 0.0, 64.0]).unwrap();
        let d = crate::doc::Doc::from_text(PathBuf::from("m.vmf"), cut.text.clone()).unwrap();
        let walls = sky_walls(&d);
        let near = d.heads().into_iter().find(|(_, h)| h.get("targetname") == Some("near_gate")).map(|(_, h)| h.get("origin").map(str::to_string));
        assert_eq!(near, Some(Some("1200 0 64".into())), "the near gate keeps its hinge");
        assert!(enclosed(&walls, [1200.0, 0.0, 64.0]));
        assert!(!d.heads().iter().any(|(_, h)| h.get("targetname") == Some("far_gate")), "the far gate is left out");
        assert_eq!(cut.dropped, vec!["far_gate".to_string()]);
        assert!(walls.iter().all(|(_, z)| z[0] <= 256.0 + REACH + SEAL + 0.01), "the room stays within the reach");
        sealed(&d);
    }

    #[test]
    fn rooms_that_overlap_cut_a_brush_once() {
        let mut t = with_box(&no_ground(), [-2000.0, -16.0, 0.0], [2000.0, 16.0, 256.0], "DEV/DEV_MEASUREWALL01A");
        t = with_thing(&t, &[corners([-2000.0, 100.0, 0.0], [2000.0, 116.0, 128.0])], "DEV/DEV_MEASUREGENERIC01", &[("classname", "func_brush"), ("targetname", "long_brush")]);
        let areas = [[-256.0, -256.0, -128.0, 256.0, 256.0, 640.0], [128.0, -200.0, -128.0, 640.0, 300.0, 600.0]];
        let cut = cut_area(Path::new("m.vmf"), t, &areas, [0.0, 0.0, 64.0]).unwrap();
        let d = crate::doc::Doc::from_text(PathBuf::from("m.vmf"), cut.text).unwrap();
        sealed(&d);
        for mat in ["DEV/DEV_MEASUREWALL01A", "DEV/DEV_MEASUREGENERIC01"] {
            let ps: Vec<([f64; 3], [f64; 3])> = pieces_of(&d).into_iter().filter(|(m, _)| m.iter().any(|x| x == mat)).map(|(_, b)| b).collect();
            assert!(!ps.is_empty(), "{mat} kept");
            for (i, a) in ps.iter().enumerate() {
                for b in &ps[i + 1..] {
                    let over = (0..3).all(|k| a.0[k] < b.1[k] - 0.01 && b.0[k] < a.1[k] - 0.01);
                    assert!(!over, "{mat}: pieces {a:?} and {b:?} overlap");
                }
            }
        }
    }

    #[test]
    fn a_map_without_a_shell_keeps_its_nodraw() {
        // no shell at all: the only world brush is a nodraw wall across the area's edge
        let bare = "versioninfo\n{\n\t\"editorversion\" \"400\"\n}\nworld\n{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n}\n";
        let t = with_box(bare, [-700.0, 100.0, 0.0], [-100.0, 116.0, 256.0], "TOOLS/TOOLSNODRAW");
        let cut = cut_area(Path::new("m.vmf"), t, &[AREA], [0.0, 0.0, 64.0]).unwrap();
        assert!(cut.text.contains("TOOLS/TOOLSNODRAW") && cut.solids == 1, "kept: {}", cut.solids);
    }

    #[test]
    fn an_origin_that_means_something_is_not_moved() {
        // a physics box whose origin is far: not built rather than moved; one in reach: the room takes it in
        let mut t = with_thing(&no_ground(), &[corners([0.0, 0.0, 0.0], [64.0, 64.0, 64.0]), corners([5000.0, 0.0, 0.0], [5064.0, 64.0, 64.0])], "DEV/DEV_MEASURECRATE01", &[("classname", "func_physbox"), ("targetname", "far_box"), ("origin", "2532 32 32")]);
        t = with_thing(&t, &[corners([0.0, 100.0, 0.0], [64.0, 164.0, 64.0]), corners([1100.0, 100.0, 0.0], [1164.0, 164.0, 64.0])], "DEV/DEV_MEASURECRATE02", &[("classname", "func_physbox"), ("targetname", "near_box"), ("origin", "1100 132 32")]);
        // a door's origin only frames its own brushes: set on them it moves the same way
        t = with_thing(&t, &[corners([0.0, -200.0, 0.0], [64.0, -136.0, 128.0]), corners([5000.0, -200.0, 0.0], [5064.0, -136.0, 128.0])], "DEV/DEV_MEASUREWALL01A", &[("classname", "func_door"), ("targetname", "slide"), ("origin", "2532 -168 64"), ("movedir", "0 90 0")]);
        let cut = cut_area(Path::new("m.vmf"), t, &[AREA], [0.0, 0.0, 64.0]).unwrap();
        let d = crate::doc::Doc::from_text(PathBuf::from("m.vmf"), cut.text.clone()).unwrap();
        let o = |n: &str| d.heads().into_iter().find(|(_, h)| h.get("targetname") == Some(n)).and_then(|(_, h)| h.get("origin").map(str::to_string));
        assert_eq!(o("far_box"), None, "left out");
        assert!(cut.dropped.contains(&"far_box".to_string()), "{:?}", cut.dropped);
        assert_eq!(o("near_box").as_deref(), Some("1100 132 32"), "kept where it was");
        assert!(enclosed(&sky_walls(&d), [1100.0, 132.0, 32.0]));
        assert_eq!(o("slide").as_deref(), Some("32 -168 64"), "set on its brush inside");
    }

    /// A BSP header with the light lumps pointing at real payload behind it; `cut` bytes short of whole.
    /// One plain lit face.
    fn bsp_with_light(tag: &str, ldr: u32, hdr: u32, cut: usize) -> PathBuf {
        bsp_of(tag, 20, 8 + 64 * 16 + 4, ldr, hdr, cut)
    }

    fn bsp_of(tag: &str, version: u32, head: usize, ldr: u32, hdr: u32, cut: usize) -> PathBuf {
        bsp_faces(tag, version, head, ldr, hdr, cut, &[0], &[(0, -1)])
    }

    /// Texinfos of `flags`, faces of (texinfo, dispinfo), then the light lumps.
    #[allow(clippy::too_many_arguments)]
    fn bsp_faces(tag: &str, version: u32, head: usize, ldr: u32, hdr: u32, cut: usize, flags: &[i32], faces: &[(i16, i16)]) -> PathBuf {
        let mut b = vec![0u8; head];
        b[..4].copy_from_slice(b"VBSP");
        b[4..8].copy_from_slice(&version.to_le_bytes());
        let texinfo: Vec<u8> = flags.iter().flat_map(|f| [vec![0u8; 64], f.to_le_bytes().to_vec(), vec![0u8; 4]].concat()).collect();
        let face: Vec<u8> = faces.iter().flat_map(|(t, d)| [vec![0u8; 10], t.to_le_bytes().to_vec(), d.to_le_bytes().to_vec(), vec![0u8; 42]].concat()).collect();
        let light = |len: u32| (0..len).map(|k| (k % 251) as u8).collect::<Vec<u8>>();
        for (lump, body) in [(6usize, texinfo), (7, face), (8, light(ldr)), (53, light(hdr))] {
            let (ofs, len) = (b.len() as u32, body.len() as u32);
            b[8 + lump * 16..12 + lump * 16].copy_from_slice(&ofs.to_le_bytes());
            b[12 + lump * 16..16 + lump * 16].copy_from_slice(&len.to_le_bytes());
            b.extend(body);
        }
        b.truncate(b.len() - cut);
        let p = std::env::temp_dir().join(format!("rh_light_{tag}_{}.bsp", std::process::id()));
        std::fs::write(&p, b).unwrap();
        p
    }

    #[test]
    fn a_map_with_a_sun_and_no_light_after_vrad_is_not_done() {
        let vmf = "entity\n{\n\t\"id\" \"7\"\n\t\"classname\" \"light_environment\"\n}\n";
        let vbsp: Vec<String> = ["materialPath: c:/game/materials", "material \"rh_map/ground_snow\" not found.", "material \"RH_MAP/GROUND_SNOW\" not found.", "material \"rh_map/wall\" not found.", "Failed to find material on disk: rh_map/roof"].map(String::from).to_vec();
        let (none, ldr, hdr) = (bsp_with_light("none", 0, 0, 0), bsp_with_light("ldr", 40_960, 0, 0), bsp_with_light("hdr", 0, 1024, 0));
        let bytes = |p: &Path| light_of(p).map(|l| l.bytes);
        assert_eq!(light_of(&none), Ok(Light { bytes: 0, faces: 1 }));
        assert_eq!(bytes(&ldr), Ok(40_960));
        assert_eq!(bytes(&hdr), Ok(1024));
        // a lump past the end, a file that is no map, a short one, none at all: an error, never a pass
        let short = bsp_with_light("short", 40_960, 0, 1);
        assert!(light_of(&short).unwrap_err().contains("выходит за файл"));
        // a lump laid over the map revision, and a version Garry's Mod does not write
        let (over, v29, v19) = (bsp_of("over", 20, 8 + 64 * 16, 4096, 0, 0), bsp_of("v29", 29, 8 + 64 * 16 + 4, 4096, 0, 0), bsp_of("v19", 19, 8 + 64 * 16 + 4, 4096, 0, 0));
        assert!(light_of(&over).unwrap_err().contains("выходит за файл"));
        assert!(light_of(&v29).unwrap_err().contains("версия"));
        assert_eq!(bytes(&v19), Ok(4096));
        // only the sky shell and nodraw (sky, 2D sky, nodraw, nolight, a face with no texinfo): nothing to light
        let head = 8 + 64 * 16 + 4;
        let bare = bsp_faces("bare", 20, head, 0, 0, 0, &[0x4, 0x2, 0x80, 0x400, 0x4 | 0x200], &[(0, -1), (1, -1), (2, -1), (3, -1), (4, -1), (-1, -1), (9, -1)]);
        assert_eq!(light_of(&bare), Ok(Light { bytes: 0, faces: 0 }));
        assert_eq!(unlit(vmf, &light_of(&bare).unwrap(), &vbsp), None, "a map with nothing to light is not refused");
        // one ground face among them, or a displacement on a sky texinfo: there is something to light
        let ground = bsp_faces("ground", 20, head, 0, 0, 0, &[0x4, 0x80, 0x1], &[(0, -1), (1, -1), (2, -1)]);
        let disp = bsp_faces("disp", 20, head, 0, 0, 0, &[0x80], &[(0, 0)]);
        assert_eq!(light_of(&ground).map(|l| l.faces), Ok(1));
        assert_eq!(light_of(&disp).map(|l| l.faces), Ok(1));
        assert!(unlit(vmf, &light_of(&ground).unwrap(), &vbsp).is_some());
        for p in [over, v29, v19, bare, ground, disp] {
            let _ = std::fs::remove_file(p);
        }
        let junk = std::env::temp_dir().join(format!("rh_light_junk_{}.bsp", std::process::id()));
        std::fs::write(&junk, vec![b'x'; 2000]).unwrap();
        assert!(light_of(&junk).is_err());
        std::fs::write(&junk, b"VBSP").unwrap();
        assert!(light_of(&junk).is_err());
        assert!(light_of(Path::new("no_such.bsp")).is_err());
        let ru = unlit(vmf, &light_of(&none).unwrap(), &vbsp).expect("no light is said");
        assert!(ru.starts_with("Свет не посчитан"), "{ru}");
        assert!(ru.contains("«rh_map/ground_snow» и ещё 2 материала:"), "{ru}");
        // the reason unknown: said so, pointing at the log
        let dark = Light { bytes: 0, faces: 3 };
        assert!(unlit(vmf, &dark, &[]).unwrap().contains("vrad.log"));
        // light there, or nothing to light: no word
        assert_eq!(unlit(vmf, &light_of(&ldr).unwrap(), &vbsp), None);
        assert_eq!(unlit(vmf, &light_of(&hdr).unwrap(), &vbsp), None);
        assert_eq!(unlit("entity\n{\n\t\"classname\" \"info_player_start\"\n}\n", &dark, &vbsp), None);
        assert_eq!(unlit("// \"classname\" \"light_environment\"\n", &dark, &vbsp), None);
        assert!(say_line("material \"rh_map/wall\" not found.", "").unwrap().contains("«rh_map/wall»: на поверхностях с ним не будет света"));
        assert!(say_line("Failed to find material on disk: rh_map/roof", "").unwrap().contains("«rh_map/roof»"));
        assert_eq!(missing_material("material \"x\" not found in the list"), None);
        assert_eq!(missing_material("Loading c:/maps/a.vmf"), None);
        assert_eq!(missing_material(""), None);
        assert!(has_lights("\t\"classname\" \"light\"") && has_lights("\"classname\" \"Light_Spot\""));
        assert!(!has_lights("\t\"classname\" \"light_dynamic\"") && !has_lights("\t\"targetname\" \"light\""));
        for p in [none, ldr, hdr, short, junk] {
            let _ = std::fs::remove_file(p);
        }
    }

    #[test]
    fn only_the_games_own_compilers_get_the_stand_in() {
        let setup = Setup {
            game: PathBuf::from("C:/game/garrysmod"),
            tools: ["C:/tpp/vbsp++.exe", "C:/game/bin/vvis.exe", "C:/game/bin/vrad.exe"].map(PathBuf::from),
            search: vec![PathBuf::from("C:/maps/a/content")],
            skipped: vec![],
            out: PathBuf::from("C:/out"),
            name: "a".into(),
            tie_key: String::new(),
            view: Some(PathBuf::from("C:/out/.rh_build/1/.rh_game")),
            attics: false,
            scaled_static_props: false,
            ascii: None,
        };
        let game_of = |k: usize| {
            let a = args(&setup, k, "draft", Path::new("C:/out/.rh_build/1/a"), false);
            a[a.iter().position(|x| x == "-game").unwrap() + 1].clone()
        };
        assert_eq!(game_of(0), "C:/game/garrysmod");
        assert!(args(&setup, 0, "draft", Path::new("C:/b"), false).contains(&"-insert_search_path".to_string()));
        assert_eq!(game_of(1), "C:/out/.rh_build/1/.rh_game");
        assert_eq!(game_of(2), "C:/out/.rh_build/1/.rh_game");
        assert!(!args(&setup, 2, "draft", Path::new("C:/b"), false).contains(&"-insert_search_path".to_string()));
    }

    #[test]
    fn a_quick_light_keeps_supersampling_and_skips_fast_only_under_the_editors_roofs() {
        let mut setup = Setup {
            game: PathBuf::from("C:/game/garrysmod"),
            tools: ["C:/game/bin/vbsp.exe", "C:/game/bin/vvis.exe", "C:/game/bin/vrad.exe"].map(PathBuf::from),
            search: vec![],
            skipped: vec![],
            out: PathBuf::from("C:/out"),
            name: "a".into(),
            tie_key: String::new(),
            view: None,
            attics: false,
            scaled_static_props: false,
            ascii: None,
        };
        let fast = |s: &Setup, mode: &str| args(s, 2, mode, Path::new("C:/b"), false).contains(&"-fast".to_string());
        assert!(fast(&setup, "draft") && fast(&setup, "area") && !fast(&setup, "full"));
        assert!(has_roof_part("\t\"rh_part\"\t\"roof1 3\"") && has_roof_part("\"rh_part\" \"roof1\"") && !has_roof_part("\"rh_part\" \"wall1\""));
        setup.attics = true;
        for mode in ["draft", "area", "full"] {
            for gentle in [false, true] {
                let a = args(&setup, 2, mode, Path::new("C:/b"), gentle);
                assert!(!a.contains(&"-noextra".to_string()) && !a.contains(&"-fast".to_string()), "{mode}: {a:?}");
            }
        }
        let a = args(&setup, 2, "draft", Path::new("C:/b"), false);
        assert!(a.contains(&"-ldr".to_string()) && a.windows(2).any(|w| w[0] == "-bounce" && w[1] == "2") && a.contains(&"-maxchop".to_string()), "{a:?}");
        // vvis stays quick
        assert!(args(&setup, 1, "draft", Path::new("C:/b"), false).contains(&"-fast".to_string()));
    }

    #[test]
    fn static_props_get_their_vertex_light_baked() {
        let mut setup = Setup {
            game: PathBuf::from("C:/game/garrysmod"),
            tools: ["C:/game/bin/vbsp.exe", "C:/game/bin/vvis.exe", "C:/game/bin/vrad.exe"].map(PathBuf::from),
            search: vec![],
            skipped: vec![],
            out: PathBuf::from("C:/out"),
            name: "a".into(),
            tie_key: String::new(),
            view: None,
            attics: false,
            scaled_static_props: false,
            ascii: None,
        };
        let baked = |s: &Setup, stage: usize, mode: &str| args(s, stage, mode, Path::new("C:/b"), false).contains(&"-StaticPropLighting".to_string());
        // the game's own vrad: on the processor, only when the light is meant to be final
        assert!(baked(&setup, 2, "full") && !baked(&setup, 2, "draft") && !baked(&setup, 2, "area"));
        setup.tools[2] = PathBuf::from("C:/tpp/vrad++.exe");
        assert!(baked(&setup, 2, "full") && baked(&setup, 2, "draft") && baked(&setup, 2, "area"));
        assert!(!baked(&setup, 0, "full") && !baked(&setup, 1, "full"));
    }

    /// A .gma of version 3 with `files` under the names given.
    fn gma(path: &Path, title: &str, files: &[(String, Vec<u8>)]) {
        let mut b = b"GMAD\x03".to_vec();
        b.extend([0u8; 16]);
        // no required content, then title, description, author, addon version
        b.push(0);
        for s in [title, "", "someone"] {
            b.extend(s.as_bytes());
            b.push(0);
        }
        b.extend(1u32.to_le_bytes());
        for (i, (n, d)) in files.iter().enumerate() {
            b.extend((i as u32 + 1).to_le_bytes());
            b.extend(n.as_bytes());
            b.push(0);
            b.extend((d.len() as i64).to_le_bytes());
            b.extend(0u32.to_le_bytes());
        }
        b.extend(0u32.to_le_bytes());
        for (_, d) in files {
            b.extend(d);
        }
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b).unwrap();
    }

    /// A VPK v1 with every file as preload bytes inside the _dir file.
    fn vpk(path: &Path, files: &[(String, Vec<u8>)]) {
        use std::collections::BTreeMap;
        let mut by: BTreeMap<String, BTreeMap<String, Vec<(String, Vec<u8>)>>> = BTreeMap::new();
        for (rel, data) in files {
            let (dir, file) = rel.rsplit_once('/').unwrap();
            let (stem, ext) = file.rsplit_once('.').unwrap();
            by.entry(ext.into()).or_default().entry(dir.into()).or_default().push((stem.into(), data.clone()));
        }
        let mut t = Vec::new();
        let cstr = |t: &mut Vec<u8>, s: &str| {
            t.extend(s.as_bytes());
            t.push(0);
        };
        for (ext, dirs) in by {
            cstr(&mut t, &ext);
            for (dir, stems) in dirs {
                cstr(&mut t, &dir);
                for (stem, data) in stems {
                    cstr(&mut t, &stem);
                    t.extend(0u32.to_le_bytes());
                    t.extend((data.len() as u16).to_le_bytes());
                    t.extend(0x7fffu16.to_le_bytes());
                    t.extend([0u8; 8]);
                    t.extend(0xffffu16.to_le_bytes());
                    t.extend(data);
                }
                t.push(0);
            }
            t.push(0);
        }
        t.push(0);
        let mut b = Vec::new();
        b.extend(0x55aa_1234u32.to_le_bytes());
        b.extend(1u32.to_le_bytes());
        b.extend((t.len() as u32).to_le_bytes());
        b.extend(t);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b).unwrap();
    }

    fn model(stem: &str, parts: &[&str]) -> Vec<(String, Vec<u8>)> {
        parts.iter().map(|p| (format!("{stem}.{p}"), format!("{stem}.{p} bytes").into_bytes())).collect()
    }

    /// The editor's view and the build asked about the same models, one from each place the view reads. The view
    /// finds a model when it reads its .mdl, .vvd and a .vtx (as `model::load`); the build finds a file when the
    /// game's compilers do: in a loose folder they are given (the game's, its addons'), in the game's own VPKs, or
    /// among the files unpacked for them. Every file the view reads must reach the build byte for byte.
    #[test]
    fn what_the_view_shows_the_build_finds() {
        let root = std::env::temp_dir().join(format!("rh_modelfind_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let game = root.join("GarrysMod/garrysmod");
        let loose = game.join("addons/loose_addon");
        let package = root.join("steamapps/workshop/content/4000/1/addon.gma");
        let in_gma: Vec<(String, Vec<u8>)> = [
            model("models/rh/gma/crate", &["mdl", "vvd", "dx90.vtx", "phy"]),
            // the author's mixed-case names
            model("Models/OptinvFallout/HouseRuined1", &["mdl", "vvd", "dx90.vtx", "dx80.vtx", "sw.vtx", "phy"]),
            // an old model with no .dx90.vtx
            model("models/rh/gma/old", &["mdl", "vvd", "dx80.vtx"]),
            model("models/rh/gma/onlymdl", &["mdl"]),
            // the rest of a model whose .mdl lies loose
            model("models/rh/split/door", &["vvd", "dx90.vtx"]),
        ]
        .concat();
        gma(&package, "Руины", &in_gma);
        let other_game = model("models/rh/css/barrel", &["mdl", "vvd", "dx90.vtx"]);
        vpk(&root.join("cstrike/cstrike_pak_dir.vpk"), &other_game);
        let stock = model("models/rh/stock/cube", &["mdl", "vvd", "dx90.vtx"]);
        vpk(&game.join("garrysmod_dir.vpk"), &stock);
        for (n, d) in [model("models/rh/loose/lamp", &["mdl", "vvd", "dx90.vtx"]), model("models/rh/split/door", &["mdl"])].concat() {
            let p = loose.join(&n);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, d).unwrap();
        }
        use crate::vfs::Source;
        let vfs = crate::vfs::Vfs::build(&[
            Source::Folder(game.clone()),
            Source::Folder(loose.clone()),
            Source::Gma(package),
            Source::Vpk(root.join("cstrike/cstrike_pak_dir.vpk")),
            Source::Vpk(game.join("garrysmod_dir.vpk")),
        ]);
        let models: Vec<String> = [
            "models/rh/gma/crate.mdl",
            "models/optinvfallout/houseruined1.mdl",
            "models/rh/gma/old.mdl",
            "models/rh/gma/onlymdl.mdl",
            "models/rh/css/barrel.mdl",
            "models/rh/stock/cube.mdl",
            "models/rh/loose/lamp.mdl",
            "models/rh/split/door.mdl",
        ]
        .map(String::from)
        .to_vec();
        let out = root.join("work/.rh_addon_models");
        unpack_models(&vfs, &models, &out).unwrap();

        let build_has = |rel: &str| -> Option<Vec<u8>> {
            [&game, &loose, &out].iter().find_map(|r| std::fs::read(r.join(rel)).ok()).or_else(|| stock.iter().find(|(n, _)| n == rel).map(|(_, d)| d.clone()))
        };
        let view_shows = |m: &str| {
            let base = m.trim_end_matches(".mdl");
            vfs.read(m).is_some() && vfs.read(&format!("{base}.vvd")).is_some() && ["dx90.vtx", "vtx", "dx80.vtx", "sw.vtx"].iter().any(|e| vfs.read(&format!("{base}.{e}")).is_some())
        };
        let mut shown = 0;
        for m in models.iter().filter(|m| view_shows(m)) {
            shown += 1;
            let base = m.trim_end_matches(".mdl");
            for ext in UNPACKED_PARTS {
                let rel = format!("{base}{ext}");
                if let Some(seen) = vfs.read(&rel) {
                    assert_eq!(build_has(&rel).as_deref(), Some(seen.as_slice()), "the view reads {rel}: the build must find the same bytes");
                }
            }
        }
        assert_eq!(shown, 7, "every model but the one with only its .mdl is shown");
        // what the compilers see already is not copied: the game's VPK and the loose addon stay where they are
        assert!(!out.join("models/rh/stock").exists() && !out.join("models/rh/loose").exists());
        assert!(!out.join("models/rh/split/door.mdl").exists() && out.join("models/rh/split/door.vvd").exists());

        // the one the view cannot draw is said before any build, with the file and where the model came from
        let mut r = crate::content::Refs::default();
        for (i, m) in models.iter().enumerate() {
            r.models.insert(m.clone(), vec![i as u64 + 1]);
        }
        let u = crate::content::usage(&vfs, &r, &[]);
        assert!(u.missing.is_empty(), "every .mdl is there: {:?}", u.missing);
        assert_eq!(u.broken.len(), 1, "{:?}", u.broken);
        assert_eq!((u.broken[0].name.as_str(), u.broken[0].part.as_str()), ("models/rh/gma/onlymdl.mdl", "models/rh/gma/onlymdl.vvd"));
        assert_eq!(u.broken[0].from, "из дополнения «Руины»");
        assert_eq!(u.broken[0].ids, vec![4]);
        // and in «Проблемы», thing by thing
        assert_eq!(crate::content::model_trouble(&vfs, "models/rh/gma/onlymdl.mdl").as_deref(), Some("нет файла onlymdl.vvd, модель из дополнения «Руины»"));
        assert_eq!(crate::content::model_trouble(&vfs, "models/nowhere/x.mdl").as_deref(), Some("нет файла x.mdl ни в игре, ни в дополнениях"));
        assert!(models.iter().filter(|m| view_shows(m)).all(|m| crate::content::model_trouble(&vfs, m).is_none()));

        // vbsp's line about a model the editor reads says what is wrong with it, not «no file anywhere»
        let said = |l: &str, seen| refused_model(l, &vfs, seen);
        let only = said("Error loading studio model STATIC \"models/rh/gma/onlymdl.mdl\"!", true).unwrap();
        assert!(only.contains("нет файла onlymdl.vvd") && only.contains("«Руины»"), "{only}");
        // what the game's vbsp says when the .mdl loads and its .vvd does not
        assert_eq!(said("Bad geometry on \"models/rh/gma/onlymdl.mdl\"!", true).as_deref(), Some(only.as_str()));
        let refused = said("Error loading studio model STATIC \"models/rh/gma/crate.mdl\"!", true).unwrap();
        assert!(refused.contains("не приняла"), "{refused}");
        // the compilers were not given the package (no stand-in): the plain words stay
        assert_eq!(said("Error loading studio model STATIC \"models/rh/gma/crate.mdl\"!", false), None);
        assert_eq!(said("Error loading studio model STATIC \"models/nowhere/x.mdl\"!", true), None);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn scaled_static_props_flag_placement_and_default_retention() {
        let mut setup = Setup {
            game: PathBuf::from("C:/game/garrysmod"),
            tools: ["C:/tpp/vbsp++.exe", "C:/tpp/vvis++.exe", "C:/tpp/vrad++.exe"].map(PathBuf::from),
            search: vec![PathBuf::from("C:/maps/a/content")],
            skipped: vec![],
            out: PathBuf::from("C:/out"),
            name: "a".into(),
            tie_key: String::new(),
            view: None,
            attics: false,
            scaled_static_props: false,
            ascii: None,
        };
        let base = Path::new("C:/out/.rh_build/1/a");
        // default unscaled maps omit -staticpropformat on every stage
        for stage in 0..3 {
            let a = args(&setup, stage, "draft", base, false);
            assert!(!a.contains(&"-staticpropformat".to_string()), "stage {stage}: {a:?}");
        }
        // scaled static props add -staticpropformat 11 only to vbsp++ before the map path
        setup.scaled_static_props = true;
        for mode in ["draft", "area", "full"] {
            let a = args(&setup, 0, mode, base, false);
            let pos = a.iter().position(|x| x == "-staticpropformat").expect("flag present");
            assert_eq!(a.get(pos + 1).map(String::as_str), Some("11"), "{mode}: {a:?}");
            assert!(pos + 2 < a.len(), "flag must precede map base path: {a:?}");
            assert_eq!(a.last().map(String::as_str), Some("C:/out/.rh_build/1/a"));
            assert!(a.contains(&"-insert_search_path".to_string()), "search paths preserved: {a:?}");
            assert!(!a.contains(&"-csgo".to_string()), "never pass -csgo: {a:?}");
        }
        // vvis++ and vrad++ never get -staticpropformat
        for stage in [1usize, 2] {
            let a = args(&setup, stage, "draft", base, false);
            assert!(!a.contains(&"-staticpropformat".to_string()), "stage {stage}: {a:?}");
        }
        // stock vbsp.exe never gets the vbsp++-specific flag
        setup.tools[0] = PathBuf::from("C:/game/bin/vbsp.exe");
        let stock = args(&setup, 0, "draft", base, false);
        assert!(!stock.contains(&"-staticpropformat".to_string()), "{stock:?}");
    }

    #[test]
    fn staged_vmf_detects_only_valid_non_unit_static_prop_scales() {
        let prop = |class: &str, extra: &str| {
            format!("entity\n{{\n\t\"id\" \"10\"\n\t\"classname\" \"{class}\"\n\t\"model\" \"models/props_debris/concrete_section128wall002a.mdl\"\n\t\"origin\" \"120 128 64\"\n{extra}}}\n")
        };
        assert!(has_scaled_static_prop(&prop("prop_static", "\t\"uniformscale\" \"0.5\"\n")));
        assert!(has_scaled_static_prop(&prop("PROP_STATIC", "\t\"UniformScale\" \" 1.75 \"\n")));
        assert!(has_scaled_static_prop("entity { \"classname\" \"prop_static\" \"uniformscale\" \"1.25\" }"));
        // unit, missing, or invalid values keep the default format
        for bad in ["", "\t\"uniformscale\" \"1\"\n", "\t\"uniformscale\" \"1.0\"\n", "\t\"uniformscale\" \"1.0000\"\n", "\t\"uniformscale\" \"0\"\n", "\t\"uniformscale\" \"-0.5\"\n", "\t\"uniformscale\" \"NaN\"\n", "\t\"uniformscale\" \"inf\"\n", "\t\"uniformscale\" \"abc\"\n", "\t\"modelscale\" \"2\"\n"] {
            assert!(!has_scaled_static_prop(&prop("prop_static", bad)), "unexpected true for {bad:?}");
        }
        // dynamically scaled props never change the static lump format
        assert!(!has_scaled_static_prop(&prop("prop_dynamic", "\t\"modelscale\" \"2\"\n")));
        assert!(!has_scaled_static_prop(&prop("prop_physics", "\t\"modelscale\" \"1.5\"\n")));
        assert!(!has_scaled_static_prop(&prop("prop_dynamic", "\t\"uniformscale\" \"2\"\n")));
        // last duplicate key wins
        assert!(!has_scaled_static_prop(&prop("prop_static", "\t\"uniformscale\" \"2\"\n\t\"uniformscale\" \"1\"\n")));
        assert!(has_scaled_static_prop(&prop("prop_static", "\t\"uniformscale\" \"1\"\n\t\"uniformscale\" \"2\"\n")));
        // comments and nested subblocks are ignored
        assert!(!has_scaled_static_prop("// \"classname\" \"prop_static\"\n// \"uniformscale\" \"2\"\n"));
        assert!(!has_scaled_static_prop(&prop("prop_static", "\teditor\n\t{\n\t\t\"uniformscale\" \"2\"\n\t}\n")));

        // area builds decide strictly from the staged cut VMF
        let dir = std::env::temp_dir().join(format!("pb_scale_area_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let st = Arc::new(Mutex::new(JobState::default()));
        let map_with_far = with_kv(&no_ground(), "prop_static", "3000 0 64", &[("model", "models/props_debris/concrete_section128wall002a.mdl"), ("uniformscale", "1.75")], &[]);
        assert!(has_scaled_static_prop(&map_with_far));
        assert_eq!(prepare(&st, Path::new("m.vmf"), map_with_far, Some((vec![AREA], [0.0, 0.0, 64.0])), &dir.join("far")), Ok(Some(false)));
        let map_with_near = with_kv(&no_ground(), "prop_static", "64 0 64", &[("model", "models/props_debris/concrete_section128wall002a.mdl"), ("uniformscale", "0.5")], &[]);
        assert_eq!(prepare(&st, Path::new("m.vmf"), map_with_near, Some((vec![AREA], [0.0, 0.0, 64.0])), &dir.join("near")), Ok(Some(true)));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn older_or_unsupported_compiler_fails_clearly_for_static_prop_scale() {
        let e = explain_with_format("vbsp", &["Unknown option \"-staticpropformat\"".into()], Path::new("C:/none/x"), "", true);
        assert_eq!(e["ru"].as_str(), Some(UNSUPPORTED_STATIC_PROP_FORMAT_ERR));
        assert_eq!(e["line"].as_str(), Some("Unknown option \"-staticpropformat\""));

        let e = explain_with_format("vbsp", &["usage: vbsp [options] mapfile".into()], Path::new("C:/none/x"), "", true);
        assert_eq!(e["ru"].as_str(), Some(UNSUPPORTED_STATIC_PROP_FORMAT_ERR));

        // normal leaks are still reported as leaks even when format 11 was requested
        let e = explain_with_format("vbsp", &["Using static prop format 11".into(), "*** leaked ***".into()], Path::new("C:/none/x"), "", true);
        assert!(e["ru"].as_str().unwrap().contains("дыра наружу"), "{e}");

        // silently falling back to v10 when v11 was requested is caught from the compiled BSP
        let write_sprp_bsp = |tag: &str, ver: u16, stride: usize| -> PathBuf {
            let mut sp = Vec::new();
            sp.extend_from_slice(&1i32.to_le_bytes());
            let mut name = [0u8; 128];
            name[..12].copy_from_slice(b"models/a.mdl");
            sp.extend_from_slice(&name);
            sp.extend_from_slice(&0i32.to_le_bytes());
            sp.extend_from_slice(&1i32.to_le_bytes());
            let mut rec = vec![0u8; stride];
            if stride >= 80 {
                rec[76..80].copy_from_slice(&0.5f32.to_le_bytes());
            }
            sp.extend_from_slice(&rec);

            let mut b = vec![0u8; 8 + 16 * 64 + 4];
            b[0..4].copy_from_slice(b"VBSP");
            b[4..8].copy_from_slice(&20i32.to_le_bytes());
            let dir_at = b.len();
            let mut gl = Vec::new();
            gl.extend_from_slice(&1i32.to_le_bytes());
            let mut id = *b"sprp";
            id.reverse();
            gl.extend_from_slice(&id);
            gl.extend_from_slice(&0u16.to_le_bytes());
            gl.extend_from_slice(&ver.to_le_bytes());
            let data_off = dir_at + gl.len() + 8;
            gl.extend_from_slice(&(data_off as i32).to_le_bytes());
            gl.extend_from_slice(&(sp.len() as i32).to_le_bytes());
            gl.extend_from_slice(&sp);
            let o = 8 + 16 * 35;
            b[o..o + 4].copy_from_slice(&(dir_at as i32).to_le_bytes());
            b[o + 4..o + 8].copy_from_slice(&(gl.len() as i32).to_le_bytes());
            b.extend_from_slice(&gl);
            let p = std::env::temp_dir().join(format!("pb_sprp_{tag}_{}.bsp", std::process::id()));
            std::fs::write(&p, b).unwrap();
            p
        };
        let v10 = write_sprp_bsp("v10", 10, 72);
        let v11 = write_sprp_bsp("v11", 11, 80);
        let err = check_static_prop_format(&v10).expect("v10 must fail when v11 was requested");
        assert!(err.contains("версии 10 вместо 11"), "{err}");
        assert_eq!(check_static_prop_format(&v11), None);
        let _ = std::fs::remove_file(v10);
        let _ = std::fs::remove_file(v11);
    }

    #[test]
    fn scaled_static_prop_and_pak_checks_detect_loss_and_skip_when_empty() {
        let empty_models = std::collections::BTreeMap::new();
        assert_eq!(check_scaled_static_props(Path::new("no_such_map.bsp"), &empty_models), None);
        assert_eq!(check_scaled_pak_entries(Path::new("no_such_map.bsp"), &[]), None);

        let write_bsp = |tag: &str, sprp: Option<(&[&str], &[u16])>| -> PathBuf {
            let mut b = vec![0u8; 8 + 16 * 64 + 4];
            b[0..4].copy_from_slice(b"VBSP");
            b[4..8].copy_from_slice(&20i32.to_le_bytes());
            if let Some((dict, instances)) = sprp {
                let mut sp = Vec::new();
                sp.extend_from_slice(&(dict.len() as i32).to_le_bytes());
                for m in dict {
                    let mut name = [0u8; 128];
                    name[..m.len()].copy_from_slice(m.as_bytes());
                    sp.extend_from_slice(&name);
                }
                sp.extend_from_slice(&0i32.to_le_bytes());
                sp.extend_from_slice(&(instances.len() as i32).to_le_bytes());
                for &idx in instances {
                    let mut rec = [0u8; 72];
                    rec[24..26].copy_from_slice(&idx.to_le_bytes());
                    sp.extend_from_slice(&rec);
                }
                let dir_at = b.len();
                let mut gl = Vec::new();
                gl.extend_from_slice(&1i32.to_le_bytes());
                let mut id = *b"sprp";
                id.reverse();
                gl.extend_from_slice(&id);
                gl.extend_from_slice(&0u16.to_le_bytes());
                gl.extend_from_slice(&10u16.to_le_bytes());
                let data_off = dir_at + gl.len() + 8;
                gl.extend_from_slice(&(data_off as i32).to_le_bytes());
                gl.extend_from_slice(&(sp.len() as i32).to_le_bytes());
                gl.extend_from_slice(&sp);
                let o = 8 + 16 * 35;
                b[o..o + 4].copy_from_slice(&(dir_at as i32).to_le_bytes());
                b[o + 4..o + 8].copy_from_slice(&(gl.len() as i32).to_le_bytes());
                b.extend_from_slice(&gl);
            }
            let p = std::env::temp_dir().join(format!("pb_scaled_chk_{tag}_{}.bsp", std::process::id()));
            std::fs::write(&p, b).unwrap();
            p
        };

        let rope = "models/rh_scaled/rope_abc123.mdl";
        let mut expected_models = std::collections::BTreeMap::new();
        expected_models.insert(rope.to_string(), 2);

        let ok_bsp = write_bsp("ok", Some((&[rope], &[0, 0])));
        let short_bsp = write_bsp("short", Some((&[rope], &[0])));
        let zero_bsp = write_bsp("zero", Some((&[], &[])));
        let no_sprp = write_bsp("nosprp", None);

        assert_eq!(check_scaled_static_props(&ok_bsp, &expected_models), None);
        let err_short = check_scaled_static_props(&short_bsp, &expected_models).expect("count mismatch must fail");
        assert!(err_short.contains(rope) && err_short.contains("2") && err_short.contains("1"), "{err_short}");
        let err_zero = check_scaled_static_props(&zero_bsp, &expected_models).expect("lost instances must fail");
        assert!(err_zero.contains(rope) && err_zero.contains("2") && err_zero.contains("0"), "{err_zero}");
        assert!(check_scaled_static_props(&no_sprp, &expected_models).is_some());
        assert!(check_scaled_static_props(Path::new("no_such_map.bsp"), &expected_models).is_some());

        let expected_pak = vec![
            "models/rh_scaled/rope_abc123.mdl".to_string(),
            "models/rh_scaled/rope_abc123.vvd".to_string(),
            "models/rh_scaled/rope_abc123.dx90.vtx".to_string(),
            "models/rh_scaled/rope_abc123.phy".to_string(),
        ];
        let err_missing_all = check_scaled_pak_entries(&ok_bsp, &expected_pak).expect("empty pak must fail");
        assert!(err_missing_all.contains("rope_abc123.mdl"), "{err_missing_all}");

        crate::content::pak::add(
            &ok_bsp,
            &[
                (expected_pak[0].clone(), b"mdl".to_vec()),
                (expected_pak[1].clone(), b"vvd".to_vec()),
                (expected_pak[2].clone(), b"vtx".to_vec()),
            ],
        )
        .unwrap();
        let err_missing_phy = check_scaled_pak_entries(&ok_bsp, &expected_pak).expect("missing .phy must fail");
        assert!(err_missing_phy.contains("rope_abc123.phy"), "{err_missing_phy}");

        crate::content::pak::add(&ok_bsp, &[(expected_pak[3].clone(), b"phy".to_vec())]).unwrap();
        assert_eq!(check_scaled_pak_entries(&ok_bsp, &expected_pak), None);

        for p in [ok_bsp, short_bsp, zero_bsp, no_sprp] {
            let _ = std::fs::remove_file(p);
        }
    }

    #[test]
    fn slot_staging_prefers_short_root_falls_back_to_work_and_errors_when_neither_usable() {
        let root = std::env::temp_dir().join(format!("pb_slot_stage_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let work = root.join("work");
        let short_parent = root.join("short");
        std::fs::create_dir_all(&work).unwrap();
        std::fs::create_dir_all(&short_parent).unwrap();

        let files = vec![
            ("models/rh_slots/crate_0123456789ab.mdl".to_string(), b"IDST_SLOT_MDL".to_vec()),
            ("models/rh_slots/crate_0123456789ab.vvd".to_string(), b"IDSV_SLOT_VVD".to_vec()),
            (
                "materials/models/rh_slots/crate_0123456789ab/wood.vmt".to_string(),
                b"\"VertexLitGeneric\" { \"$basetexture\" \"brick/a\" }\n".to_vec(),
            ),
        ];
        let copies = vec![crate::slots::Copy {
            model: "models/rh_slots/crate_0123456789ab.mdl".to_string(),
            src: "models/props/crate.mdl".to_string(),
            files: files.clone(),
        }];

        // 1. Ordinary map without generated slot files: no side effects, no helpers called.
        let none = stage_slot_copies_with(
            &work,
            &[],
            &[],
            |_| panic!("short root must not be created for empty slot files"),
            |_, _| panic!("fallback check must not run for empty slot files"),
        )
        .unwrap();
        assert!(none.is_none());
        assert!(!work.join(".rh_slots").exists());

        // 2. Non-empty slot files: prefers short native Owned root, leaves work/.rh_slots untouched,
        //    writes exact bytes, and removes short dir when Owned lease is dropped.
        let (chosen, lease) = stage_slot_copies_with(
            &work,
            &copies,
            &files,
            |_| crate::gameview::Owned::create(&short_parent, "sl0", ".rh_sl_mark").map_err(|e| e.to_string()),
            |_, _| panic!("fallback check must not run when short root succeeds"),
        )
        .unwrap()
        .expect("non-empty slot files must stage");
        let lease = lease.expect("short root must return active Owned lease");
        assert_eq!(chosen, lease.path());
        assert!(!work.join(".rh_slots").exists(), "old long root must not be written when short root succeeds");
        for (rel, want) in &files {
            assert_eq!(std::fs::read(chosen.join(rel)).unwrap(), *want);
        }
        drop(lease);
        assert!(!chosen.exists(), "short root must be cleaned up when Owned lease drops");

        // 3. Temporary root fails, work/.rh_slots passes check: falls back to work/.rh_slots.
        let mut checked_fallback = false;
        let (fb_root, fb_lease) = stage_slot_copies_with(
            &work,
            &copies,
            &files,
            |_| Err("слишком длинный TMP".into()),
            |r, f| {
                assert_eq!(r, work.join(".rh_slots"));
                assert_eq!(f.len(), files.len());
                checked_fallback = true;
                Ok(())
            },
        )
        .unwrap()
        .expect("fallback must stage when work/.rh_slots passes");
        assert!(checked_fallback);
        assert!(fb_lease.is_none());
        assert_eq!(fb_root, work.join(".rh_slots"));
        for (rel, want) in &files {
            assert_eq!(std::fs::read(fb_root.join(rel)).unwrap(), *want);
        }
        let _ = std::fs::remove_dir_all(&fb_root);

        // 4. Neither temporary root nor work/.rh_slots usable: clear error before building, nothing written.
        let err = stage_slot_copies_with(
            &work,
            &copies,
            &files,
            |_| Err("TMP недоступна".into()),
            |_, _| Err("слишком длинный путь файла".into()),
        )
        .err()
        .expect("staging must fail when neither root is usable");
        assert!(err.contains("TMP недоступна") && err.contains("слишком длинный путь файла"), "{err}");
        assert!(!work.join(".rh_slots").exists());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn slot_static_prop_expectations_merge_with_scaled_and_ignore_unrelated_models() {
        let root = std::env::temp_dir().join(format!("pb_slot_expect_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();

        let alias_a = "models/rh_slots/crate_aaaaaaaaaaaa.mdl";
        let alias_b = "models/rh_slots/door_bbbbbbbbbbbb.mdl";
        let scaled_v = "models/rh_scaled/crate_111111111111.mdl";
        let unrelated_slot = "models/rh_slots/preexisting_cccccccccccc.mdl";

        let slot_files = vec![
            (alias_a.to_string(), b"MDL_A".to_vec()),
            ("models/rh_slots/crate_aaaaaaaaaaaa.vvd".to_string(), b"VVD_A".to_vec()),
            ("materials/models/rh_slots/crate_aaaaaaaaaaaa/mat.vmt".to_string(), b"VMT_A".to_vec()),
            (alias_b.to_string(), b"MDL_B".to_vec()),
            ("materials/models/rh_slots/door_bbbbbbbbbbbb/mat.vmt".to_string(), b"VMT_B".to_vec()),
        ];
        let slot_expect = SlotExpectations::from_files(&slot_files);

        // Staged VMF after mutations:
        // - 2 prop_static still referencing alias_a (one mixed case + backslashes)
        // - 1 prop_static mutated to scaled_v (must NOT be counted as alias_a)
        // - 1 prop_dynamic referencing alias_b (non-prop_static must NOT be counted in sprp)
        // - 1 prop_static referencing unrelated_slot (not in generated bundle, must NOT be checked)
        // - 1 prop_static with editor subblock mentioning alias_b (nested block must be ignored)
        let staged_vmf = root.join("staged.vmf");
        let vmf = format!(
            "world\n{{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n}}\n\
             entity\n{{\n\t\"id\" \"2\"\n\t\"classname\" \"prop_static\"\n\t\"model\" \"{alias_a}\"\n}}\n\
             entity\n{{\n\t\"id\" \"3\"\n\t\"classname\" \"PROP_STATIC\"\n\t\"model\" \"MODELS\\\\rh_slots\\\\CRATE_AAAAAAAAAAAA.mdl\"\n}}\n\
             entity\n{{\n\t\"id\" \"4\"\n\t\"classname\" \"prop_static\"\n\t\"model\" \"{scaled_v}\"\n\t\"uniformscale\" \"1\"\n}}\n\
             entity\n{{\n\t\"id\" \"5\"\n\t\"classname\" \"prop_dynamic\"\n\t\"model\" \"{alias_b}\"\n}}\n\
             entity\n{{\n\t\"id\" \"6\"\n\t\"classname\" \"prop_static\"\n\t\"model\" \"{unrelated_slot}\"\n}}\n\
             entity\n{{\n\t\"id\" \"7\"\n\t\"classname\" \"prop_static\"\n\t\"model\" \"models/props/other.mdl\"\n\teditor\n\t{{\n\t\t\"model\" \"{alias_b}\"\n\t}}\n}}\n"
        );
        std::fs::write(&staged_vmf, vmf).unwrap();

        let mut packed_extra = slot_files.clone();
        packed_extra.push((scaled_v.to_string(), b"SCALED_MDL".to_vec()));

        let mut expected = scale::ScaledExpectations::default();
        expected.models.insert(scaled_v.to_string(), 1);
        expected.pak_entries.push(scaled_v.to_string());

        merge_slot_expectations(&staged_vmf, &slot_expect, &packed_extra, &mut expected).unwrap();

        assert_eq!(expected.models.len(), 2, "{:?}", expected.models);
        assert_eq!(expected.models.get(alias_a), Some(&2));
        assert_eq!(expected.models.get(scaled_v), Some(&1));
        assert!(!expected.models.contains_key(alias_b), "prop_dynamic must not enter sprp gate");
        assert!(!expected.models.contains_key(unrelated_slot), "unrelated model must not enter sprp gate");
        assert!(expected.pak_entries.contains(&scaled_v.to_string()));
        for (rel, _) in &slot_files {
            assert!(expected.pak_entries.contains(rel), "missing slot pak expectation {rel}");
        }

        // Empty slot expectations leave expected untouched and do not read any file.
        let mut plain_expected = scale::ScaledExpectations::default();
        merge_slot_expectations(Path::new("no_such_staged.vmf"), &SlotExpectations::default(), &[], &mut plain_expected).unwrap();
        assert!(plain_expected.models.is_empty() && plain_expected.pak_entries.is_empty());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn stage_still_props_applies_sandbox_physgun_lock_only_to_valid_marked_fallbacks() {
        let vmf = "world\r\n{\r\n\t\"id\" \"1\"\r\n\t\"classname\" \"worldspawn\"\r\n}\r\n\
// \"rh_still\" \"1\" comment outside entities must stay verbatim\r\n\
entity\r\n{\r\n\t\"id\" \"2\"\r\n\t\"classname\" \"prop_dynamic_override\"\r\n\
\t\"model\" \"models/props/barrel.mdl\"\r\n\t\"origin\" \"10 20 30\"\r\n\t\"angles\" \"0 90 0\"\r\n\
\t\"modelscale\" \"1.25\"\r\n\t\"skin\" \"1\"\r\n\t\"body\" \"2\"\r\n\t\"SetBodyGroup\" \"1\"\r\n\
\t\"solid\" \"6\"\r\n\t\"disableshadows\" \"0\"\r\n\t\"rh_mat0\" \"barrel>brick/wall\"\r\n\
\t\"spawnflags\" \"16\"\r\n\t\"RandomAnimation\" \"0\"\r\n\t\"rh_still\" \"1\"\r\n}\r\n\
entity\r\n{\r\n\t\"id\" \"3\"\r\n\t\"classname\" \"prop_dynamic_override\"\r\n\
\t\"model\" \"models/props/chair.mdl\"\r\n\t\"origin\" \"40 50 60\"\r\n\
\t\"gmod_allowphysgun\" \"1\"\r\n\t\"gmod_allowtools\" \"weld color\"\r\n\
\t\"RandomAnimation\" \"0\"\r\n\t\"rh_still\" \"1\"\r\n}\r\n\
entity\r\n{\r\n\t\"id\" \"4\"\r\n\t\"classname\" \"prop_dynamic_override\"\r\n\
\t\"model\" \"models/props/table.mdl\"\r\n\t\"origin\" \"70 80 90\"\r\n\
\t\"Gmod_AllowPhysgun\" \"1\"\r\n\t\"GMOD_ALLOWPHYSGUN\" \"1\"\r\n\t\"gmod_allowphysgun\" \"1\"\r\n\
\t\"RandomAnimation\" \"0\"\r\n\t\"RH_STILL\" \"1\"\r\n}\r\n\
entity\r\n{\r\n\t\"id\" \"5\"\r\n\t\"classname\" \"prop_dynamic\"\r\n\
\t\"model\" \"models/props/fan.mdl\"\r\n\t\"origin\" \"100 0 0\"\r\n\
\t\"Gmod_AllowPhysgun\" \"1\"\r\n\t\"gmod_allowtools\" \"axis\"\r\n}\r\n\
entity\r\n{\r\n\t\"id\" \"6\"\r\n\t\"classname\" \"prop_dynamic_override\"\r\n\
\t\"model\" \"models/props/crate.mdl\"\r\n\t\"origin\" \"120 0 0\"\r\n\
\t\"Gmod_AllowPhysgun\" \"1\"\r\n\t\"GMOD_ALLOWPHYSGUN\" \"1\"\r\n\
\teditor\r\n\t{\r\n\t\t\"rh_still\" \"1\"\r\n\t}\r\n}\r\n\
entity\r\n{\r\n\t\"id\" \"7\"\r\n\t\"classname\" \"prop_physics\"\r\n\
\t\"model\" \"models/props/box.mdl\"\r\n\t\"origin\" \"140 0 0\"\r\n\t\"gmod_allowphysgun\" \"1\"\r\n}\r\n\
entity\r\n{\r\n\t\"id\" \"8\"\r\n\t\"classname\" \"prop_door_rotating\"\r\n\
\t\"model\" \"models/props/door.mdl\"\r\n\t\"origin\" \"160 0 0\"\r\n}\r\n\
entity\r\n{\r\n\t\"id\" \"9\"\r\n\t\"classname\" \"prop_static\"\r\n\
\t\"model\" \"models/props/rock.mdl\"\r\n\t\"origin\" \"180 0 0\"\r\n\t\"uniformscale\" \"1.5\"\r\n\t\"disableshadows\" \"0\"\r\n}\r\n\
entity\r\n{\r\n\t\"id\" \"10\"\r\n\t\"classname\" \"prop_static\"\r\n\
\t\"model\" \"models/props/post.mdl\"\r\n\t\"origin\" \"200 0 0\"\r\n\t\"rh_still\" \"1\"\r\n}\r\n\
entity\r\n{\r\n\t\"id\" \"11\"\r\n\t\"classname\" \"prop_dynamic_override\"\r\n\
\t\"model\" \"models/props/flag.mdl\"\r\n\t\"origin\" \"220 0 0\"\r\n\
\t\"DefaultAnim\" \"idle\"\r\n\t\"gmod_allowphysgun\" \"1\"\r\n\t\"rh_still\" \"1\"\r\n}\r\n\
entity\r\n{\r\n\t\"id\" \"12\"\r\n\t\"classname\" \"prop_dynamic_override\"\r\n\
\t\"model\" \"models/props/lever.mdl\"\r\n\t\"origin\" \"240 0 0\"\r\n\t\"rh_still\" \"1\"\r\n\
\tconnections\r\n\t{\r\n\t\t\"OnBreak\" \"relay,Trigger,rh_still,0,-1\"\r\n\t}\r\n}\r\n\
entity\r\n{\r\n\t\"id\" \"13\"\r\n\t\"classname\" \"info_target\"\r\n\
\t\"targetname\" \"rh_still\"\r\n\t\"RH_STILL\" \"1\" // note\r\n}\r\n\
entity\r\n{\r\n\t\"id\" \"14\"\r\n\t\"classname\" \"prop_dynamic_override\"\r\n\
\t\"model\" \"models/props/sign.mdl\"\r\n\t\"origin\" \"260 0 0\"\r\n\t\"rh_still\" \"0\"\r\n}\r\n";

        let out = stage_still_props(Path::new("m.vmf"), vmf.to_string()).unwrap();
        assert!(out.contains("// \"rh_still\" \"1\" comment outside entities must stay verbatim"));

        let doc = crate::doc::Doc::from_text(PathBuf::from("m.vmf"), out).unwrap();
        let physgun_entries = |id: u64| -> Vec<(String, String)> {
            doc.get(id)
                .unwrap()
                .kv
                .iter()
                .filter(|(k, _)| k.eq_ignore_ascii_case(GMOD_ALLOWPHYSGUN_KEY))
                .cloned()
                .collect()
        };

        // 2: Legacy already-marked VMF gets exact lowercase lock, marker stripped, runtime keys intact, no gmod_allowtools generated.
        let e2 = doc.get(2).unwrap();
        assert_eq!(e2.class(), "prop_dynamic_override");
        assert_eq!(e2.get(crate::things::STILL_KEY), None);
        assert_eq!(physgun_entries(2), vec![(GMOD_ALLOWPHYSGUN_KEY.to_string(), "0".to_string())]);
        assert_eq!(e2.get("gmod_allowtools"), None);
        assert_eq!(e2.get("origin"), Some("10 20 30"));
        assert_eq!(e2.get("angles"), Some("0 90 0"));
        assert_eq!(e2.get("modelscale"), Some("1.25"));
        assert_eq!(e2.get("skin"), Some("1"));
        assert_eq!(e2.get("body"), Some("2"));
        assert_eq!(e2.get("SetBodyGroup"), Some("1"));
        assert_eq!(e2.get("solid"), Some("6"));
        assert_eq!(e2.get("disableshadows"), Some("0"));
        assert_eq!(e2.get("rh_mat0"), Some("barrel>brick/wall"));
        assert_eq!(e2.get("spawnflags"), Some("16"));
        assert_eq!(e2.get("RandomAnimation"), Some("0"));
        assert_eq!(e2.get("DefaultAnim"), None);

        // 3: Active marked point with authored gmod_allowphysgun=1 + gmod_allowtools whitelist.
        let e3 = doc.get(3).unwrap();
        assert_eq!(e3.class(), "prop_dynamic_override");
        assert_eq!(e3.get(crate::things::STILL_KEY), None);
        assert_eq!(physgun_entries(3), vec![(GMOD_ALLOWPHYSGUN_KEY.to_string(), "0".to_string())]);
        assert_eq!(e3.get("gmod_allowtools"), Some("weld color"));

        // 4: Case-insensitive duplicate physical keys collapsed to a single exact lowercase key=0.
        let e4 = doc.get(4).unwrap();
        assert_eq!(e4.get(crate::things::STILL_KEY), None);
        assert_eq!(physgun_entries(4), vec![(GMOD_ALLOWPHYSGUN_KEY.to_string(), "0".to_string())]);

        // 5: Untouched ordinary prop_dynamic control.
        let e5 = doc.get(5).unwrap();
        assert_eq!(e5.class(), "prop_dynamic");
        assert_eq!(physgun_entries(5), vec![("Gmod_AllowPhysgun".to_string(), "1".to_string())]);
        assert_eq!(e5.get("gmod_allowtools"), Some("axis"));

        // 6: Untouched unmarked prop_dynamic_override keeps case-insensitive duplicates and editor subblock.
        let e6 = doc.get(6).unwrap();
        assert_eq!(e6.class(), "prop_dynamic_override");
        assert_eq!(
            physgun_entries(6),
            vec![
                ("Gmod_AllowPhysgun".to_string(), "1".to_string()),
                ("GMOD_ALLOWPHYSGUN".to_string(), "1".to_string()),
            ]
        );
        assert!(e6.subs.contains("\"rh_still\" \"1\""));

        // 7 & 8: Physics and door props untouched.
        let e7 = doc.get(7).unwrap();
        assert_eq!(e7.class(), "prop_physics");
        assert_eq!(physgun_entries(7), vec![(GMOD_ALLOWPHYSGUN_KEY.to_string(), "1".to_string())]);
        let e8 = doc.get(8).unwrap();
        assert_eq!(e8.class(), "prop_door_rotating");
        assert!(physgun_entries(8).is_empty());

        // 9 & 10: Native prop_static unchanged; stale marker on prop_static stripped without lock.
        let e9 = doc.get(9).unwrap();
        assert_eq!(e9.class(), "prop_static");
        assert_eq!(e9.get("uniformscale"), Some("1.5"));
        assert_eq!(e9.get("disableshadows"), Some("0"));
        assert!(physgun_entries(9).is_empty());
        let e10 = doc.get(10).unwrap();
        assert_eq!(e10.class(), "prop_static");
        assert_eq!(e10.get(crate::things::STILL_KEY), None);
        assert!(physgun_entries(10).is_empty());

        // 11 & 12: Conflicted markers stripped without lock; authored keys and connections preserved.
        let e11 = doc.get(11).unwrap();
        assert_eq!(e11.get(crate::things::STILL_KEY), None);
        assert_eq!(e11.get("DefaultAnim"), Some("idle"));
        assert_eq!(physgun_entries(11), vec![(GMOD_ALLOWPHYSGUN_KEY.to_string(), "1".to_string())]);
        let e12 = doc.get(12).unwrap();
        assert_eq!(e12.get(crate::things::STILL_KEY), None);
        assert!(physgun_entries(12).is_empty());
        assert!(e12.conn().contains("\"OnBreak\" \"relay,Trigger,rh_still,0,-1\""));

        // 13 & 14: Stale non-prop marker and invalid value marker stripped without lock.
        let e13 = doc.get(13).unwrap();
        assert_eq!(e13.get(crate::things::STILL_KEY), None);
        assert_eq!(e13.get("targetname"), Some("rh_still"));
        assert!(physgun_entries(13).is_empty());
        let e14 = doc.get(14).unwrap();
        assert_eq!(e14.get(crate::things::STILL_KEY), None);
        assert!(physgun_entries(14).is_empty());
    }

    #[test]
    fn stage_still_props_fast_path_editor_immutability_and_prepare_entrypoints() {
        // Fast no-marker path skips Doc parsing altogether.
        let unparsed = "not even a valid vmf { unclosed".to_string();
        assert_eq!(stage_still_props(Path::new("m.vmf"), unparsed.clone()), Ok(unparsed));

        // Mentioning rh_still only in comments/values leaves text untouched byte-for-byte.
        let mention_only = "world\n{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n}\n// \"rh_still\" \"1\"\nentity\n{\n\t\"id\" \"2\"\n\t\"classname\" \"info_target\"\n\t\"targetname\" \"rh_still\"\n}\n".to_string();
        assert_eq!(stage_still_props(Path::new("m.vmf"), mention_only.clone()), Ok(mention_only));

        // Editor Doc stays unmutated; switching out of fixed mode exports the user's original preference.
        let initial = "world\n{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n}\nentity\n{\n\t\"id\" \"2\"\n\t\"classname\" \"prop_dynamic_override\"\n\t\"model\" \"models/props/chair.mdl\"\n\t\"origin\" \"0 0 64\"\n\t\"gmod_allowphysgun\" \"1\"\n\t\"gmod_allowtools\" \"weld\"\n\t\"RandomAnimation\" \"0\"\n\t\"rh_still\" \"1\"\n}\n".to_string();
        let mut editor_doc = crate::doc::Doc::from_text(PathBuf::from("m.vmf"), initial).unwrap();
        let staged_fixed = stage_still_props(Path::new("m.vmf"), editor_doc.render()).unwrap();
        let staged_doc = crate::doc::Doc::from_text(PathBuf::from("m.vmf"), staged_fixed).unwrap();
        assert_eq!(staged_doc.get(2).unwrap().get(GMOD_ALLOWPHYSGUN_KEY), Some("0"));
        assert_eq!(staged_doc.get(2).unwrap().get("gmod_allowtools"), Some("weld"));
        assert_eq!(staged_doc.get(2).unwrap().get(crate::things::STILL_KEY), None);
        // Editor doc still has original user keys + marker.
        assert_eq!(editor_doc.get(2).unwrap().get(GMOD_ALLOWPHYSGUN_KEY), Some("1"));
        assert_eq!(editor_doc.get(2).unwrap().get(crate::things::STILL_KEY), Some("1"));

        // Switch out of fixed mode: clear rh_still and switch back to prop_dynamic.
        let mut switched = editor_doc.get(2).unwrap().clone();
        switched.set("classname", "prop_dynamic");
        switched.remove(crate::things::STILL_KEY);
        editor_doc.put(2, Some(switched)).unwrap();
        let staged_after = stage_still_props(Path::new("m.vmf"), editor_doc.render()).unwrap();
        let after_doc = crate::doc::Doc::from_text(PathBuf::from("m.vmf"), staged_after).unwrap();
        assert_eq!(after_doc.get(2).unwrap().class(), "prop_dynamic");
        assert_eq!(after_doc.get(2).unwrap().get(GMOD_ALLOWPHYSGUN_KEY), Some("1"));
        assert_eq!(after_doc.get(2).unwrap().get("gmod_allowtools"), Some("weld"));

        // Verify prepare writes staged policy for both full and area builds.
        let dir = std::env::temp_dir().join(format!("pb_still_policy_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let st = Arc::new(Mutex::new(JobState::default()));
        let map = with_kv(
            &no_ground(),
            "prop_dynamic_override",
            "64 0 64",
            &[
                ("model", "models/props/chair.mdl"),
                ("RandomAnimation", "0"),
                ("rh_still", "1"),
                ("gmod_allowtools", "color"),
            ],
            &[],
        );
        for (name, area) in [("full", None), ("area", Some((vec![AREA], [0.0, 0.0, 64.0])))] {
            let base = dir.join(name);
            assert_eq!(prepare(&st, Path::new("m.vmf"), map.clone(), area, &base), Ok(Some(false)));
            let written = std::fs::read_to_string(base.with_extension("vmf")).unwrap();
            let d = crate::doc::Doc::from_text(base.with_extension("vmf"), written).unwrap();
            let prop = d
                .points()
                .map(|(_, e)| e)
                .find(|e| e.class().eq_ignore_ascii_case("prop_dynamic_override"))
                .expect("marked fallback prop present in staged VMF");
            assert_eq!(prop.get(crate::things::STILL_KEY), None);
            assert_eq!(prop.get(GMOD_ALLOWPHYSGUN_KEY), Some("0"));
            assert_eq!(prop.get("gmod_allowtools"), Some("color"));
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
