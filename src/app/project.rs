//! Projects: which game and content a map is seen with, the tools that compile it, and what the editor
//! remembers about each map of it. A project is a `.rhproj` file (JSON) beside the maps; its paths are
//! relative to `base` when set, otherwise to the file's own folder.
//!
//! Which project a map gets: the Widows Field working copy has its own (a preset until something in it is
//! changed); any other map takes the nearest `.rhproj` in its folder or up to four folders above; a map with
//! none gets a private one in the program's data folder.

use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use std::sync::{Mutex, OnceLock};

use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::scene::Paths;
use crate::vfs::{self, Source};

pub const EXT: &str = "rhproj";
const WF_PRESET: &str = include_str!("../../assets/projects/widows_field.rhproj");
pub const DEFAULT_BACKUPS: usize = 30;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Project {
    pub format: u32,
    pub name: String,
    /// Folder the relative paths start from; empty = the folder of the project file.
    pub base: String,
    /// Garry's Mod folder; empty = found through Steam.
    pub game: String,
    /// After the mounts: garrysmod/, its addon folders, then the game's VPKs.
    pub game_content: bool,
    pub mounts: Vec<Mount>,
    pub tools: Tools,
    /// Where compiled maps go.
    pub output: String,
    /// The project's own resources (models, materials, sounds dropped into the editor); empty = `content` beside
    /// the project file.
    pub content: String,
    pub maps: BTreeMap<String, MapState>,
}

impl Default for Project {
    fn default() -> Self {
        Self { format: 1, name: String::new(), base: String::new(), game: String::new(), game_content: true, mounts: Vec::new(), tools: Tools::default(), output: String::new(), content: String::new(), maps: BTreeMap::new() }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Mount {
    pub kind: MountKind,
    pub path: String,
    #[serde(default = "yes")]
    pub on: bool,
}

fn yes() -> bool {
    true
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum MountKind {
    Folder,
    Vpk,
    Gma,
    /// A folder like garrysmod/addons: every addon folder and .gma in it.
    Addons,
    /// The folders listed in a Hammer mount.cfg.
    MountCfg,
}

impl MountKind {
    pub fn label(self) -> &'static str {
        match self {
            MountKind::Folder => "Папка",
            MountKind::Vpk => "VPK",
            MountKind::Gma => "GMA",
            MountKind::Addons => "Папка аддонов",
            MountKind::MountCfg => "mount.cfg",
        }
    }

    pub fn parse(s: &str) -> Option<MountKind> {
        serde_json::from_value(json!(s)).ok()
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct Tools {
    pub python: String,
    pub edits_py: String,
    pub vbsp: String,
    pub vvis: String,
    pub vrad: String,
}

pub const TOOL_NAMES: [(&str, &str); 5] = [("python", "Python"), ("edits_py", "edits.py (правки и сборка)"), ("vbsp", "vbsp"), ("vvis", "vvis"), ("vrad", "vrad")];

impl Tools {
    pub fn get(&self, k: &str) -> Option<&String> {
        Some(match k {
            "python" => &self.python,
            "edits_py" => &self.edits_py,
            "vbsp" => &self.vbsp,
            "vvis" => &self.vvis,
            "vrad" => &self.vrad,
            _ => return None,
        })
    }

    pub fn get_mut(&mut self, k: &str) -> Option<&mut String> {
        Some(match k {
            "python" => &mut self.python,
            "edits_py" => &mut self.edits_py,
            "vbsp" => &mut self.vbsp,
            "vvis" => &mut self.vvis,
            "vrad" => &mut self.vrad,
            _ => return None,
        })
    }
}

/// What the editor keeps for one map of the project. The last view is kept with the recent list in the
/// user's folder instead: it changes all the time and is nobody else's business.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct MapState {
    pub bookmarks: Vec<crate::work::Bookmark>,
    pub layers_off: Vec<String>,
    pub grid: Option<f32>,
    pub snap: Option<bool>,
    pub angle_snap: Option<f32>,
    /// Names of the catalogue's kits kept at hand for this map.
    pub kits: Vec<String>,
    /// Minutes between autosaves; none = as in the settings.
    pub autosave_min: Option<u32>,
    /// Backups kept of the map file; none = 30.
    pub backups: Option<usize>,
    /// The work mode the map was left in; none = «Всё».
    pub mode: Option<String>,
}

impl PartialEq for crate::work::Bookmark {
    fn eq(&self, o: &Self) -> bool {
        self.name == o.name && self.pos == o.pos && self.ang == o.ang
    }
}

impl std::fmt::Debug for crate::work::Bookmark {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.name)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// The Widows Field working copy's project.
    WidowsField,
    /// A `.rhproj` found beside the map.
    Found,
    /// No project beside the map: a private one in the data folder.
    Private,
}

/// A project as the editor holds it.
#[derive(Clone, Debug)]
pub struct Located {
    pub file: PathBuf,
    pub kind: Kind,
    /// The file is there; a preset or a fresh private project is written on its first change.
    pub exists: bool,
    pub proj: Project,
}

impl Located {
    pub fn base(&self) -> PathBuf {
        if self.proj.base.is_empty() { self.file.parent().map(Path::to_path_buf).unwrap_or_default() } else { PathBuf::from(&self.proj.base) }
    }

    /// A path from the project as an absolute one.
    pub fn abs(&self, p: &str) -> PathBuf {
        let p = PathBuf::from(p.trim());
        if p.as_os_str().is_empty() || p.is_absolute() { p } else { clean(&self.base().join(p)) }
    }

    /// An absolute path as the project writes it: relative to the base when under it.
    pub fn rel(&self, p: &Path) -> String {
        relative(p, &self.base()).unwrap_or_else(|| p.display().to_string()).replace('\\', "/")
    }

    /// The project's own resources folder (it may not exist yet: the first import makes it). A test copy of the
    /// working copy keeps it beside its settings, never in build_hammer.
    pub fn content_dir(&self) -> PathBuf {
        if !self.proj.content.trim().is_empty() {
            return self.abs(&self.proj.content);
        }
        if self.kind == Kind::WidowsField && std::env::var_os("WF_EDIT_DIR").is_some() {
            if let Some(d) = crate::settings::file().parent() {
                return d.join("content");
            }
        }
        clean(&self.base().join("content"))
    }

    pub fn map_key(&self, map: &Path) -> String {
        self.rel(map)
    }

    pub fn map_state(&self, map: &Path) -> MapState {
        self.proj.maps.get(&self.map_key(map)).cloned().unwrap_or_default()
    }

    pub fn game_dir(&self) -> Option<PathBuf> {
        if let Some(g) = cli().1.clone() {
            return Some(g);
        }
        if self.proj.game.trim().is_empty() { detect_gmod() } else { Some(self.abs(&self.proj.game)) }
    }

    pub fn save(&mut self) -> Result<(), String> {
        if let Some(d) = self.file.parent() {
            std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
        }
        let text = serde_json::to_string_pretty(&self.proj).map_err(|e| e.to_string())? + "\n";
        crate::doc::write_atomic(&self.file, &text, None)?;
        self.exists = true;
        Ok(())
    }
}

fn clean(p: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            Component::CurDir => {}
            c => out.push(c.as_os_str()),
        }
    }
    out
}

fn relative(p: &Path, base: &Path) -> Option<String> {
    let low = |x: &Path| clean(x).to_string_lossy().replace('\\', "/").to_lowercase();
    let (pl, bl) = (low(p), low(base));
    let bl = bl.trim_end_matches('/').to_string();
    if pl == bl {
        return Some(".".into());
    }
    let full = clean(p).to_string_lossy().replace('\\', "/");
    pl.strip_prefix(&format!("{bl}/")).map(|_| full[bl.len() + 1..].to_string())
}

// ------------------------------------------------------------------------------------------ where it lives

/// `--mount` and `--gmod` on the command line win over any project, as they always did.
static CLI: OnceLock<(Option<PathBuf>, Option<PathBuf>)> = OnceLock::new();

pub fn set_cli(mount_cfg: Option<PathBuf>, gmod: Option<PathBuf>) {
    let _ = CLI.set((mount_cfg, gmod));
}

pub(crate) fn cli() -> &'static (Option<PathBuf>, Option<PathBuf>) {
    CLI.get_or_init(|| (None, None))
}

/// The working copy's project file: WF_PROJECT; beside the settings when the working copy is a test copy
/// (WF_EDIT_DIR), so test runs never write into build_hammer; otherwise build_hammer/widows_field.rhproj.
pub fn wf_file(paths: &Paths) -> PathBuf {
    if let Some(p) = std::env::var_os("WF_PROJECT") {
        return PathBuf::from(p);
    }
    if std::env::var_os("WF_EDIT_DIR").is_some() {
        if let Some(d) = crate::settings::file().parent() {
            return d.join("widows_field.rhproj");
        }
    }
    paths.wf.join("build_hammer").join("widows_field.rhproj")
}

/// The preset: exactly what the editor used before projects (mount.cfg, then the game), with the paths
/// of `paths` so overrides keep working.
pub fn wf_preset(paths: &Paths) -> Project {
    let mut p: Project = serde_json::from_str(WF_PRESET).expect("widows_field.rhproj preset");
    let hb = paths.wf.join("build_hammer");
    p.base = hb.display().to_string().replace('\\', "/");
    let rel = |x: &Path| relative(x, &hb).unwrap_or_else(|| x.display().to_string()).replace('\\', "/");
    p.game = paths.gmod.display().to_string().replace('\\', "/");
    if let Some(m) = p.mounts.iter_mut().find(|m| m.kind == MountKind::MountCfg) {
        m.path = rel(&paths.mount_cfg);
    }
    p.tools.python = paths.python.display().to_string().replace('\\', "/");
    p.tools.edits_py = rel(&paths.edits_py);
    if let Some(o) = std::env::var_os("WF_OUT_DIR") {
        p.output = PathBuf::from(o).display().to_string().replace('\\', "/");
    }
    p
}

pub fn read(file: &Path) -> Result<Project, String> {
    let t = std::fs::read_to_string(file).map_err(|e| format!("{}: {e}", file.display()))?;
    serde_json::from_str(&t).map_err(|e| format!("{}: в файле проекта ошибка: {e}", file.display()))
}

/// The nearest `.rhproj` in the map's folder or up to four folders above it.
pub fn find_near(map: &Path) -> Option<PathBuf> {
    let mut dir = map.parent();
    for _ in 0..5 {
        let d = dir?;
        if let Ok(rd) = std::fs::read_dir(d) {
            let mut v: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_file() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case(EXT))).collect();
            v.sort();
            if let Some(p) = v.into_iter().next() {
                return Some(p);
            }
        }
        dir = d.parent();
    }
    None
}

pub fn private_file(map: &Path) -> PathBuf {
    let stem = map.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "map".into());
    super::data::dir().join("projects").join(format!("{}.{EXT}", crate::catalog::copy_key(&stem, map)))
}

/// The project a map is edited with.
pub fn locate(paths: &Paths, map: &Path) -> Located {
    if super::recent::same_path(map, &paths.edit_vmf()) {
        let file = wf_file(paths);
        return match read(&file) {
            Ok(proj) => Located { file, kind: Kind::WidowsField, exists: true, proj },
            Err(e) => {
                if file.exists() {
                    crate::wlog!("{e}; беру проект по умолчанию");
                }
                Located { file, kind: Kind::WidowsField, exists: false, proj: wf_preset(paths) }
            }
        };
    }
    if let Some(file) = find_near(map) {
        match read(&file) {
            Ok(proj) => return Located { file, kind: Kind::Found, exists: true, proj },
            Err(e) => crate::wlog!("{e}"),
        }
    }
    let file = private_file(map);
    match read(&file) {
        Ok(proj) => Located { file, kind: Kind::Private, exists: true, proj },
        Err(_) => {
            let base = map.parent().map(|d| d.display().to_string().replace('\\', "/")).unwrap_or_default();
            let name = map.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            Located { file, kind: Kind::Private, exists: false, proj: Project { name, base, ..Default::default() } }
        }
    }
}

// ------------------------------------------------------------------------------------------ content

/// What a map is loaded with, in search order, and what must be there for it.
#[derive(Clone, Debug)]
pub struct Content {
    pub sources: Vec<Source>,
    /// mount.cfg files of the project: without them the map loads with no models or textures.
    pub required: Vec<PathBuf>,
    /// Compared to tell whether a map can keep the content already in memory.
    pub key: String,
    /// The project's own resources, in front of everything else.
    pub own: PathBuf,
    /// Folders the project does not name (the launch mount.cfg, garrysmod/ and its addon folders); see
    /// `Vfs::set_borrowed`.
    pub borrowed: Vec<PathBuf>,
}

pub fn content(l: &Located) -> Content {
    let mut sources = Vec::new();
    let mut required = Vec::new();
    let (cli_mount, _) = cli();
    for m in l.proj.mounts.iter().filter(|m| m.on) {
        let p = l.abs(&m.path);
        match m.kind {
            MountKind::Folder => sources.push(Source::Folder(p)),
            MountKind::Vpk => sources.push(Source::Vpk(p)),
            MountKind::Gma => sources.push(Source::Gma(p)),
            MountKind::Addons => sources.extend(vfs::addons_sources(&p)),
            MountKind::MountCfg => {
                let p = cli_mount.clone().unwrap_or(p);
                sources.extend(vfs::read_mount_cfg(&p).into_iter().map(Source::Folder));
                required.push(p);
            }
        }
    }
    let mut borrowed = Vec::new();
    if let (Some(m), true) = (cli_mount, required.is_empty()) {
        borrowed = vfs::read_mount_cfg(m);
        let mut first: Vec<Source> = borrowed.iter().cloned().map(Source::Folder).collect();
        first.append(&mut sources);
        sources = first;
        required.push(m.clone());
    }
    let game = l.game_dir();
    if l.proj.game_content {
        if let Some(g) = &game {
            let game_sources = vfs::game_sources(g);
            // loose files in garrysmod/ and its addon folders are someone's extracted content, not the game's: the
            // game itself ships in VPKs
            borrowed.extend(game_sources.iter().filter_map(|s| match s {
                Source::Folder(p) => Some(p.clone()),
                _ => None,
            }));
            sources.extend(game_sources);
        }
    }
    let own = l.content_dir();
    let key = format!("{sources:?} {own:?}");
    Content { sources, required, key, own, borrowed }
}

/// The content in memory, or a reason in Russian why it cannot be read.
pub fn build_vfs(c: &Content) -> Result<vfs::Vfs, String> {
    for r in &c.required {
        if !r.is_file() {
            return Err(format!("не найден mount.cfg: {} — без него не найти модели и текстуры", r.display()));
        }
    }
    let t = std::time::Instant::now();
    let v = vfs::Vfs::build(&c.sources);
    v.set_project(Some(c.own.clone()));
    v.set_library(crate::content::library::mounted());
    v.set_borrowed(c.borrowed.clone());
    crate::wlog!("содержимое: {} файлов, пакетов GMA {}, {:.2} с", v.file_count(), v.gma_paths.len(), t.elapsed().as_secs_f32());
    Ok(v)
}

// ------------------------------------------------------------------------------------------ Steam

fn no_window(c: &mut std::process::Command) -> &mut std::process::Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    c
}

/// Steam's own folder from the registry, else the usual place.
fn steam_dir() -> Option<PathBuf> {
    let out = no_window(std::process::Command::new("reg").args(["query", r"HKCU\Software\Valve\Steam", "/v", "SteamPath"])).output().ok();
    let from_reg = out.and_then(|o| {
        let t = String::from_utf8_lossy(&o.stdout).to_string();
        t.lines().find(|l| l.contains("SteamPath")).and_then(|l| l.split("REG_SZ").nth(1)).map(|s| PathBuf::from(s.trim()))
    });
    from_reg.filter(|p| p.is_dir()).or_else(|| Some(PathBuf::from("C:/Program Files (x86)/Steam")).filter(|p| p.is_dir()))
}

/// Every Steam library: the Steam folder and the ones in libraryfolders.vdf.
pub fn steam_libraries() -> Vec<PathBuf> {
    let Some(steam) = steam_dir() else { return Vec::new() };
    let mut out = vec![steam.clone()];
    if let Ok(t) = std::fs::read_to_string(steam.join("steamapps/libraryfolders.vdf")) {
        for n in crate::kv::parse(&t) {
            for lib in n.children() {
                for c in lib.children() {
                    if c.key.eq_ignore_ascii_case("path") {
                        if let Some(v) = c.str() {
                            let p = PathBuf::from(v.replace("\\\\", "\\"));
                            if !out.iter().any(|o| super::recent::same_path(o, &p)) {
                                out.push(p);
                            }
                        }
                    }
                }
            }
        }
    }
    out
}

pub fn is_gmod(p: &Path) -> bool {
    p.join("garrysmod").is_dir()
}

/// The inner garrysmod folder chosen instead of GarrysMod: the game is the one above it.
pub fn game_root(p: &Path) -> &Path {
    if p.join("gameinfo.txt").is_file() && !is_gmod(p) { p.parent().unwrap_or(p) } else { p }
}

/// Garry's Mod chosen by hand where Steam did not show it; holds for every map without its own game folder.
fn chosen_gmod_file() -> PathBuf {
    crate::work::state_dir().join("gmod.txt")
}

static GMOD: Mutex<Option<Option<PathBuf>>> = Mutex::new(None);
static GMOD_ERROR: Mutex<Option<String>> = Mutex::new(None);

/// The folder chosen by hand, else Garry's Mod in any Steam library; looked up once.
pub fn detect_gmod() -> Option<PathBuf> {
    GMOD.lock()
        .unwrap()
        .get_or_insert_with(|| {
            if let Some(p) = std::fs::read_to_string(chosen_gmod_file()).ok().map(|t| PathBuf::from(t.trim())).filter(|p| is_gmod(p)) {
                return Some(p);
            }
            // empty: as on a machine without Steam
            if let Some(p) = std::env::var_os("WF_GMOD") {
                return (!p.is_empty()).then(|| PathBuf::from(p));
            }
            steam_libraries().into_iter().map(|l| l.join("steamapps/common/GarrysMod")).find(|g| is_gmod(g))
        })
        .clone()
}

/// The game a map of this project is read with: its content goes in only when the project takes it and the
/// folder really holds Garry's Mod.
pub fn read_game(l: &Located) -> Option<PathBuf> {
    l.proj.game_content.then(|| l.game_dir()).flatten().filter(|g| is_gmod(g))
}

/// Whether the game the editor would use without a project is there.
pub fn gmod_found() -> bool {
    cli().1.clone().or_else(detect_gmod).is_some_and(|g| is_gmod(&g))
}

/// Why the last folder chosen for Garry's Mod did not do.
pub fn gmod_error() -> Option<String> {
    GMOD_ERROR.lock().unwrap().clone()
}

fn choose_gmod(p: &Path) -> Result<PathBuf, String> {
    let g = game_root(p).to_path_buf();
    if !is_gmod(&g) {
        return Err("В выбранной папке нет Garry's Mod. Выберите папку GarrysMod — обычно Steam\\steamapps\\common\\GarrysMod.".into());
    }
    let f = chosen_gmod_file();
    if let Some(d) = f.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    std::fs::write(&f, g.display().to_string()).map_err(|e| format!("Не вышло запомнить папку игры в {}: {e}", f.display()))?;
    *GMOD.lock().unwrap() = Some(Some(g.clone()));
    Ok(g)
}

/// Garry's Mod chosen by hand: remembered for every map; the open map's project takes it when its own game
/// folder is wrong, and a saved map is read again so its materials and models show.
fn pick_gmod(world: &mut World, path: &Path) -> Result<Value, String> {
    let g = choose_gmod(path).inspect_err(|e| *GMOD_ERROR.lock().unwrap() = Some(e.clone()))?;
    *GMOD_ERROR.lock().unwrap() = None;
    crate::wlog!("Garry's Mod: {}", g.display());
    let cur = world.resource::<ProjectState>().cur.clone();
    if let Some(l) = &cur {
        if !l.proj.game.trim().is_empty() && !l.game_dir().is_some_and(|d| is_gmod(&d)) {
            edit(world, |l| {
                l.proj.game = l.rel(&g);
                Ok(())
            })?;
        }
    }
    let saved = world.get_resource::<crate::editor::Editor>().is_some_and(|e| !e.doc.is_dirty());
    let reload = cur.as_ref().is_some_and(|l| l.proj.game_content) && map_path(world).is_some() && saved;
    if reload {
        execute(world, ProjectReq::Apply)?;
    }
    Ok(json!({"gmod": g.display().to_string(), "reloading": reload}))
}

// ------------------------------------------------------------------------------------------ in the editor

/// The project of the open map, and of the one being opened.
#[derive(Resource, Default)]
pub struct ProjectState {
    pub cur: Option<Located>,
    /// The content key the open map was loaded with.
    pub loaded_key: String,
    /// The game whose content the open map was read with; none when it was read without one.
    pub loaded_game: Option<PathBuf>,
    /// Set when a load starts; becomes `cur` when it succeeds.
    pub pending: Option<(Located, String)>,
    /// Shared with code that only sees `&World` (bookmarks).
    pub shared: Mutex<Option<Located>>,
    pub show: bool,
    pub error: Option<String>,
}

impl ProjectState {
    pub fn get(&self) -> Option<Located> {
        self.shared.lock().unwrap().clone()
    }

    fn set(&mut self, l: Option<Located>) {
        *self.shared.lock().unwrap() = l.clone();
        self.cur = l;
    }
}

/// The open map's file.
fn map_path(world: &World) -> Option<PathBuf> {
    world.get_resource::<crate::editor::Editor>().map(|e| e.doc.path.clone())
}

/// Bookmarks of the open map from its project; `None` when no project is in use.
pub fn bookmarks(world: &World) -> Option<Vec<crate::work::Bookmark>> {
    let (st, map) = (world.get_resource::<ProjectState>()?, map_path(world)?);
    let l = st.shared.lock().unwrap();
    l.as_ref().map(|l| l.map_state(&map).bookmarks)
}

/// Stores the bookmarks in the project; false when there is none to store them in.
pub fn set_bookmarks(world: &World, list: &[crate::work::Bookmark]) -> Result<bool, String> {
    let (Some(st), Some(map)) = (world.get_resource::<ProjectState>(), map_path(world)) else { return Ok(false) };
    let mut g = st.shared.lock().unwrap();
    let Some(l) = g.as_mut() else { return Ok(false) };
    let key = l.map_key(&map);
    l.proj.maps.entry(key).or_default().bookmarks = list.to_vec();
    l.save()?;
    Ok(true)
}

/// Backups to keep of the open map.
pub fn backups_keep(world: &World) -> usize {
    let Some(st) = world.get_resource::<ProjectState>() else { return DEFAULT_BACKUPS };
    match (st.get(), map_path(world)) {
        (Some(l), Some(m)) => l.map_state(&m).backups.unwrap_or(DEFAULT_BACKUPS).clamp(1, 500),
        _ => DEFAULT_BACKUPS,
    }
}

/// Before a load: the project of the map and the content it needs. The content already in memory is
/// handed over when it is the same.
pub fn prepare(world: &mut World, map: &Path) -> (Content, Option<std::sync::Arc<vfs::Vfs>>) {
    let l = locate(&world.resource::<crate::AppPaths>().0, map);
    let c = content(&l);
    let same = world.get_resource::<ProjectState>().is_some_and(|s| s.loaded_key == c.key);
    let vfs = if same { world.get_resource::<crate::assets::Lib>().map(|l| l.vfs.clone()) } else { None };
    world.resource_mut::<ProjectState>().pending = Some((l, c.key.clone()));
    (c, vfs)
}

/// The map loaded: its project becomes the current one and its settings go into the view.
pub fn loaded(world: &mut World) {
    let Some(map) = map_path(world) else { return };
    let pending = world.resource_mut::<ProjectState>().pending.take();
    let (mut l, key) = match pending {
        Some((l, k)) => (l, k),
        None => {
            let l = locate(&world.resource::<crate::AppPaths>().0, &map);
            let k = content(&l).key;
            (l, k)
        }
    };
    adopt_old_bookmarks(world, &mut l, &map);
    let ms = l.map_state(&map);
    // the tool of the map open before would take this map out of its own saved mode
    if let Some(mut u) = world.get_resource_mut::<crate::ui::UiState>() {
        u.drop_tool();
    }
    {
        let mut v = world.resource_mut::<crate::editor::ViewState>();
        // a map without stored steps gets the defaults, not the steps of the map open before it
        reset_steps(&mut v);
        if let Some(g) = ms.grid {
            v.grid = g.clamp(0.25, 1024.0);
        }
        if let Some(s) = ms.snap {
            v.snap = s;
        }
        if let Some(a) = ms.angle_snap {
            v.angle_snap = a;
        }
        v.mode = ms.mode.as_deref().and_then(crate::modes::Mode::from_code).unwrap_or_default();
        if l.proj.maps.contains_key(&l.map_key(&map)) {
            v.layers_off = ms.layers_off.iter().filter_map(|c| crate::layers::Layer::from_code(c)).collect();
        }
    }
    if l.kind == Kind::WidowsField {
        apply_tools(world, &l);
    }
    let mut st = world.resource_mut::<ProjectState>();
    st.loaded_key = key;
    st.loaded_game = read_game(&l);
    st.error = None;
    st.set(Some(l));
}

/// Bookmarks kept before projects (beside the settings) come into the project once; the old file stays.
fn adopt_old_bookmarks(world: &World, l: &mut Located, map: &Path) {
    let key = l.map_key(map);
    if l.proj.maps.get(&key).is_some_and(|m| !m.bookmarks.is_empty()) {
        return;
    }
    let p = &world.resource::<crate::AppPaths>().0;
    let f = crate::work::state_dir().join("bookmarks").join(format!("{}.json", crate::catalog::copy_key(&p.map_name, map)));
    let Some(list) = std::fs::read_to_string(&f).ok().and_then(|t| serde_json::from_str::<Vec<crate::work::Bookmark>>(&t).ok()) else { return };
    if list.is_empty() {
        return;
    }
    l.proj.maps.entry(key).or_default().bookmarks = list;
    if let Err(e) = l.save() {
        crate::wlog!("закладки в проект: {e}");
    }
}

/// The working copy is saved and built with the project's Python and edits.py.
fn apply_tools(world: &mut World, l: &Located) {
    let python = l.abs(&l.proj.tools.python);
    let edits = l.abs(&l.proj.tools.edits_py);
    let game = l.game_dir();
    let mut p = world.resource_mut::<crate::AppPaths>();
    if !python.as_os_str().is_empty() {
        p.0.python = python;
    }
    if !edits.as_os_str().is_empty() {
        p.0.edits_py = edits;
    }
    if let Some(g) = game {
        p.0.gmod = g;
    }
}

fn reset_steps(v: &mut crate::editor::ViewState) {
    let d = crate::editor::ViewState::default();
    v.grid = d.grid;
    v.snap = d.snap;
    v.angle_snap = d.angle_snap;
}

pub fn closed(world: &mut World) {
    world.resource_mut::<ProjectState>().set(None);
    let mut v = world.resource_mut::<crate::editor::ViewState>();
    reset_steps(&mut v);
    v.mode = Default::default();
}

type Tracked = (std::path::PathBuf, f32, bool, f32, Vec<String>, crate::modes::Mode);

/// Keeps the open map's grid, layers and autosave policy in its project as they change.
pub fn track(world: &mut World, mut last: Local<Option<Tracked>>, mut since: Local<Option<std::time::Instant>>) {
    let Some(map) = map_path(world) else {
        *last = None;
        *since = None;
        return;
    };
    // another map came up: what was seen on the one before says nothing about this one
    if last.as_ref().is_some_and(|l| l.0 != map) {
        *last = None;
        *since = None;
    }
    let Some(l) = world.resource::<ProjectState>().cur.clone() else { return };
    let ms = l.map_state(&map);
    if let Some(m) = ms.autosave_min {
        let every = std::time::Duration::from_secs(m.clamp(1, 120) as u64 * 60);
        if world.resource::<crate::Autosave>().every != every {
            world.resource_mut::<crate::Autosave>().every = every;
        }
    }
    let v = world.resource::<crate::editor::ViewState>();
    let mut off: Vec<String> = v.layers_off.iter().map(|l| l.code().to_string()).collect();
    off.sort();
    let now = (map.clone(), v.grid, v.snap, v.angle_snap, off, v.mode);
    if last.as_ref() == Some(&now) {
        if since.is_some_and(|t| t.elapsed().as_secs_f32() > 1.5) {
            *since = None;
            let (_, grid, snap, angle, off, mode) = now.clone();
            // a value never stored and still at the default stays unstored: switching a layer must not pin
            // today's grid into the project, or a later default would never reach this map
            let d = crate::editor::ViewState::default();
            let keep = |stored: Option<f32>, now: f32, default: f32| if stored.is_none() && now == default { None } else { Some(now) };
            let (grid, angle) = (keep(ms.grid, grid, d.grid), keep(ms.angle_snap, angle, d.angle_snap));
            let snap = if ms.snap.is_none() && snap == d.snap { None } else { Some(snap) };
            let mode = (ms.mode.is_some() || mode != crate::modes::Mode::All).then(|| mode.def().code.to_string());
            let changed = ms.grid != grid || ms.snap != snap || ms.angle_snap != angle || ms.layers_off != off || ms.mode != mode;
            if changed {
                let _ = edit_map(world, |m| {
                    m.grid = grid;
                    m.snap = snap;
                    m.angle_snap = angle;
                    m.layers_off = off;
                    m.mode = mode;
                });
            }
        }
        return;
    }
    if last.is_some() {
        *since = Some(std::time::Instant::now());
    }
    *last = Some(now);
}

/// Changes the open map's part of the project and writes the file.
pub fn edit_map(world: &mut World, f: impl FnOnce(&mut MapState)) -> Result<(), String> {
    let map = map_path(world).ok_or("Карта не открыта")?;
    edit(world, |l| {
        let key = l.map_key(&map);
        f(l.proj.maps.entry(key).or_default());
        Ok(())
    })
}

pub fn edit(world: &mut World, f: impl FnOnce(&mut Located) -> Result<(), String>) -> Result<(), String> {
    let mut st = world.resource_mut::<ProjectState>();
    let mut l = st.cur.clone().ok_or("Проект не открыт: сначала откройте карту")?;
    f(&mut l)?;
    let r = l.save();
    if let Err(e) = &r {
        st.error = Some(e.clone());
    }
    st.set(Some(l));
    r
}

// ------------------------------------------------------------------------------------------ control

#[derive(Deserialize, Debug, Clone)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum ProjectReq {
    /// The open map's project with every path also as an absolute one.
    Get,
    /// Changes: name, game, game_content, output, tools {name: path}, map {autosave_min, backups, kits}.
    Set {
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        game: Option<String>,
        #[serde(default)]
        game_content: Option<bool>,
        #[serde(default)]
        output: Option<String>,
        #[serde(default)]
        tools: Option<BTreeMap<String, String>>,
        #[serde(default)]
        map: Option<Value>,
    },
    /// Garry's Mod through Steam; `apply` puts it into the project.
    Detect {
        #[serde(default)]
        apply: bool,
    },
    MountAdd {
        kind: String,
        path: PathBuf,
        #[serde(default)]
        at: Option<usize>,
    },
    MountMove {
        index: usize,
        to: usize,
    },
    MountToggle {
        index: usize,
        #[serde(default)]
        on: Option<bool>,
    },
    MountRemove {
        index: usize,
    },
    /// Reload the map with the project's content as it is now.
    Apply,
    /// The project into a new file beside the maps; the map then uses it.
    SaveTo {
        path: PathBuf,
    },
    Show {
        #[serde(default)]
        show: Option<bool>,
    },
    /// The native file dialog for a path in the project (needs a person); its answer goes through `pick_result`.
    Pick {
        what: String,
    },
    PickResult {
        what: String,
        path: Option<PathBuf>,
    },
    /// The dialogs asked for while WF_PICK_DRY is set.
    Asked,
}

pub fn json_of(l: &Located, map: Option<&Path>, loaded_key: &str) -> Value {
    let c = content(l);
    let abs = |p: &str| if p.trim().is_empty() { Value::Null } else { json!(l.abs(p).display().to_string()) };
    let mounts: Vec<Value> = l
        .proj
        .mounts
        .iter()
        .enumerate()
        .map(|(i, m)| {
            let a = l.abs(&m.path);
            let ok = match m.kind {
                MountKind::Folder | MountKind::Addons => a.is_dir(),
                _ => a.is_file(),
            };
            json!({"index": i, "kind": m.kind, "path": m.path, "abs": a.display().to_string(), "on": m.on, "found": ok})
        })
        .collect();
    let tools: BTreeMap<&str, Value> = TOOL_NAMES.iter().map(|(k, _)| (*k, json!({"path": l.proj.tools.get(k), "abs": abs(l.proj.tools.get(k).map(String::as_str).unwrap_or(""))}))).collect();
    let game = l.game_dir();
    json!({
        "file": l.file.display().to_string(),
        "kind": l.kind,
        "written": l.exists,
        "name": l.proj.name,
        "base": l.base().display().to_string(),
        "game": l.proj.game,
        "game_abs": game.as_ref().map(|g| g.display().to_string()),
        "game_found": game.as_ref().is_some_and(|g| g.join("garrysmod").is_dir()),
        "game_content": l.proj.game_content,
        "mounts": mounts,
        "sources": c.sources.len(),
        "content_changed": !loaded_key.is_empty() && loaded_key != c.key,
        "tools": tools,
        "output": l.proj.output,
        "output_abs": abs(&l.proj.output),
        "map": map.map(|m| json!({"key": l.map_key(m), "state": l.map_state(m)})),
    })
}

pub fn execute(world: &mut World, req: ProjectReq) -> Result<Value, String> {
    let get = |world: &World| -> Result<Value, String> {
        let st = world.resource::<ProjectState>();
        let l = st.cur.as_ref().ok_or("Проект не открыт: сначала откройте карту")?;
        let mut v = json_of(l, map_path(world).as_deref(), &st.loaded_key);
        v["read_with_game"] = json!(st.loaded_game.as_ref().map(|g| g.display().to_string()));
        Ok(v)
    };
    match req {
        ProjectReq::Get => get(world),
        ProjectReq::Show { show } => {
            let mut st = world.resource_mut::<ProjectState>();
            st.show = show.unwrap_or(!st.show);
            Ok(json!({"show": st.show}))
        }
        ProjectReq::Set { name, game, game_content, output, tools, map } => {
            let open = map_path(world);
            edit(world, |l| {
                if let Some(n) = name {
                    l.proj.name = n;
                }
                if let Some(g) = game {
                    let p = game_root(Path::new(g.trim()));
                    l.proj.game = if g.trim().is_empty() { String::new() } else { l.rel(p) };
                }
                if let Some(g) = game_content {
                    l.proj.game_content = g;
                }
                if let Some(o) = output {
                    let rel = if o.trim().is_empty() { String::new() } else { l.rel(Path::new(o.trim())) };
                    if let Some(m) = &open {
                        let mut t = l.clone();
                        t.proj.output = rel.clone();
                        if let Some(why) = crate::plainbuild::output_refused(&t, m) {
                            return Err(why);
                        }
                    }
                    l.proj.output = rel;
                }
                for (k, v) in tools.unwrap_or_default() {
                    let rel = if v.trim().is_empty() { String::new() } else { l.rel(Path::new(v.trim())) };
                    *l.proj.tools.get_mut(&k).ok_or_else(|| format!("нет инструмента {k}; есть python, edits_py, vbsp, vvis, vrad"))? = rel;
                }
                Ok(())
            })?;
            if let Some(m) = map {
                let patch: MapPatch = serde_json::from_value(m).map_err(|e| e.to_string())?;
                edit_map(world, |s| patch.apply(s))?;
            }
            get(world)
        }
        ProjectReq::Detect { apply } => {
            let g = detect_gmod();
            if apply {
                let g = g.clone().ok_or("Garry's Mod в библиотеках Steam не найден")?;
                edit(world, |l| {
                    l.proj.game = g.display().to_string().replace('\\', "/");
                    Ok(())
                })?;
            }
            Ok(json!({"gmod": g.map(|g| g.display().to_string()), "libraries": steam_libraries().iter().map(|p| p.display().to_string()).collect::<Vec<_>>()}))
        }
        ProjectReq::MountAdd { kind, path, at } => {
            let k = MountKind::parse(&kind).ok_or_else(|| format!("вид {kind} не знаю; есть folder, vpk, gma, addons, mount_cfg"))?;
            let ok = match k {
                MountKind::Folder | MountKind::Addons => path.is_dir(),
                _ => path.is_file(),
            };
            if !ok {
                return Err(format!("{}: нет такого {}", path.display(), if matches!(k, MountKind::Folder | MountKind::Addons) { "каталога" } else { "файла" }));
            }
            if k == MountKind::Gma {
                vfs::gma_index(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            }
            edit(world, |l| {
                let m = Mount { kind: k, path: l.rel(&path), on: true };
                let i = at.unwrap_or(l.proj.mounts.len()).min(l.proj.mounts.len());
                l.proj.mounts.insert(i, m);
                Ok(())
            })?;
            get(world)
        }
        ProjectReq::MountMove { index, to } => {
            edit(world, |l| {
                if index >= l.proj.mounts.len() {
                    return Err(format!("нет подключения {index}"));
                }
                let m = l.proj.mounts.remove(index);
                let to = to.min(l.proj.mounts.len());
                l.proj.mounts.insert(to, m);
                Ok(())
            })?;
            get(world)
        }
        ProjectReq::MountToggle { index, on } => {
            edit(world, |l| {
                let m = l.proj.mounts.get_mut(index).ok_or_else(|| format!("нет подключения {index}"))?;
                m.on = on.unwrap_or(!m.on);
                Ok(())
            })?;
            get(world)
        }
        ProjectReq::MountRemove { index } => {
            edit(world, |l| {
                if index >= l.proj.mounts.len() {
                    return Err(format!("нет подключения {index}"));
                }
                l.proj.mounts.remove(index);
                Ok(())
            })?;
            get(world)
        }
        ProjectReq::SaveTo { path } => {
            let path = if path.extension().is_none() { path.with_extension(EXT) } else { path };
            if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case(EXT)) {
                return Err(format!("файл проекта — .{EXT}"));
            }
            if let Some(d) = path.parent().filter(|d| !d.as_os_str().is_empty() && !d.is_dir()) {
                return Err(format!("Папки {} нет", d.display()));
            }
            let mut st = world.resource_mut::<ProjectState>();
            let mut l = st.cur.clone().ok_or("Проект не открыт: сначала откройте карту")?;
            // paths stay where they point: absolute first, then relative to the new place
            let old = l.clone();
            let mut moved = Located { file: path.clone(), kind: Kind::Found, exists: false, proj: l.proj.clone() };
            moved.proj.base = String::new();
            let dest = Located { file: path.clone(), kind: Kind::Found, exists: false, proj: Project::default() };
            let re = |p: &str| if p.trim().is_empty() { String::new() } else { dest.rel(&old.abs(p)) };
            moved.proj.game = re(&l.proj.game);
            moved.proj.output = re(&l.proj.output);
            for m in moved.proj.mounts.iter_mut() {
                m.path = re(&m.path);
            }
            for (k, _) in TOOL_NAMES {
                let v = re(l.proj.tools.get(k).unwrap());
                *moved.proj.tools.get_mut(k).unwrap() = v;
            }
            moved.proj.maps = l.proj.maps.iter().map(|(k, v)| (dest.rel(&old.abs(k)), v.clone())).collect();
            moved.save()?;
            l = moved;
            let file = l.file.display().to_string();
            st.set(Some(l));
            Ok(json!({"file": file}))
        }
        ProjectReq::Apply => {
            let map = map_path(world).ok_or("Карта не открыта")?;
            if world.resource::<crate::editor::Editor>().doc.is_dirty() {
                return Err("Сначала сохраните карту: контент перечитывается вместе с ней".into());
            }
            world.resource_mut::<ProjectState>().loaded_key = String::new();
            crate::start_reload(world, map.clone());
            Ok(json!({"reloading": map.display().to_string()}))
        }
        ProjectReq::Pick { what } => pick(world, what),
        ProjectReq::Asked => Ok(json!({"asked": ASKED.lock().unwrap().clone()})),
        ProjectReq::PickResult { what, path } => {
            let Some(path) = path else { return Ok(json!({"cancelled": true})) };
            let r = match what.as_str() {
                "gmod" => pick_gmod(world, &path),
                "game" => execute(world, ProjectReq::Set { name: None, game: Some(path.display().to_string()), game_content: None, output: None, tools: None, map: None }),
                "output" => execute(world, ProjectReq::Set { name: None, game: None, game_content: None, output: Some(path.display().to_string()), tools: None, map: None }),
                "save_to" => execute(world, ProjectReq::SaveTo { path }),
                w if w.starts_with("tool:") => {
                    let t = BTreeMap::from([(w[5..].to_string(), path.display().to_string())]);
                    execute(world, ProjectReq::Set { name: None, game: None, game_content: None, output: None, tools: Some(t), map: None })
                }
                w => execute(world, ProjectReq::MountAdd { kind: w.to_string(), path, at: None }),
            };
            if let Err(e) = &r {
                world.resource_mut::<ProjectState>().error = Some(e.clone());
            }
            r
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
struct MapPatch {
    #[serde(deserialize_with = "present")]
    autosave_min: Option<Option<u32>>,
    #[serde(deserialize_with = "present")]
    backups: Option<Option<usize>>,
    kits: Option<Vec<String>>,
    grid: Option<f32>,
}

/// A key that is there, even as null, is a change: null clears the value.
fn present<'de, D: serde::Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(d).map(Some)
}

impl MapPatch {
    fn apply(self, s: &mut MapState) {
        if let Some(v) = self.autosave_min {
            s.autosave_min = v.map(|m| m.clamp(1, 120));
        }
        if let Some(v) = self.backups {
            s.backups = v.map(|b| b.clamp(1, 500));
        }
        if let Some(v) = self.kits {
            s.kits = v;
        }
        if let Some(g) = self.grid {
            s.grid = Some(g.clamp(0.25, 1024.0));
        }
    }
}

// ------------------------------------------------------------------------------------------ native dialogs

static PICKED: Mutex<Option<(String, Option<PathBuf>)>> = Mutex::new(None);

static ASKED: Mutex<Vec<String>> = Mutex::new(Vec::new());

fn pick(world: &mut World, what: String) -> Result<Value, String> {
    // checks run hidden: a system dialog would wait on the desktop for a person
    if std::env::var_os("WF_PICK_DRY").is_some() {
        ASKED.lock().unwrap().push(what.clone());
        return Ok(json!({"dialog": what, "dry": true}));
    }
    let start = world.resource::<ProjectState>().cur.as_ref().map(|l| l.base());
    let w = what.clone();
    crate::bg::spawn(move || {
        let mut d = rfd::FileDialog::new();
        if let Some(s) = &start {
            d = d.set_directory(s);
        }
        let r = match w.as_str() {
            "gmod" => d.set_title(crate::lang::tr("Выберите папку GarrysMod")).pick_folder(),
            "game" | "output" | "folder" | "addons" => d.set_title(crate::lang::tr("Выберите папку")).pick_folder(),
            "vpk" => d.add_filter(crate::lang::tr("Архив VPK (*_dir.vpk)"), &["vpk"]).pick_file(),
            "gma" => d.add_filter(crate::lang::tr("Аддон GMod (*.gma)"), &["gma"]).pick_file(),
            "mount_cfg" => d.add_filter("mount.cfg", &["cfg"]).pick_file(),
            "save_to" => d.add_filter(crate::lang::tr("Проект Rusty Hammer"), &[EXT]).set_file_name(format!("project.{EXT}")).save_file(),
            _ => d.add_filter(crate::lang::tr("Программа"), &["exe", "py", "bat", "cmd"]).pick_file(),
        };
        *PICKED.lock().unwrap() = Some((w, r));
    });
    Ok(json!({"dialog": what}))
}

/// The answer of a native dialog, as the control command would give it.
pub fn poll_pick(mut actions: ResMut<crate::actions::Actions>) {
    if let Some((what, path)) = PICKED.lock().unwrap().take() {
        actions.push(crate::actions::Action::Project(ProjectReq::PickResult { what, path }));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_relative_to_the_project() {
        let l = Located { file: PathBuf::from("C:/maps/x/p.rhproj"), kind: Kind::Found, exists: false, proj: Project::default() };
        assert_eq!(l.rel(Path::new("C:/maps/x/content/a")), "content/a");
        assert_eq!(l.rel(Path::new("c:/MAPS/x/content/a")), "content/a");
        assert_eq!(l.rel(Path::new("D:/other")), "D:/other");
        assert_eq!(l.abs("content/../b"), PathBuf::from("C:/maps/x/b"));
        assert_eq!(l.abs("D:/other"), PathBuf::from("D:/other"));
    }

    #[test]
    fn preset_is_the_old_content() {
        let mut paths = crate::scene::default_paths();
        paths.wf = PathBuf::from("C:/w");
        paths.mount_cfg = PathBuf::from("C:/w/build_hammer/hammer_game/cfg/mount.cfg");
        paths.gmod = PathBuf::from("C:/g");
        let l = Located { file: PathBuf::from("C:/elsewhere/p.rhproj"), kind: Kind::WidowsField, exists: false, proj: wf_preset(&paths) };
        assert_eq!(l.proj.mounts.len(), 1);
        assert_eq!(l.abs(&l.proj.mounts[0].path), PathBuf::from("C:/w/build_hammer/hammer_game/cfg/mount.cfg"));
        assert_eq!(l.game_dir(), Some(PathBuf::from("C:/g")));
        assert!(l.proj.game_content);
    }

    #[test]
    fn map_patch_null_clears() {
        let mut s = MapState { autosave_min: Some(5), backups: Some(9), ..Default::default() };
        serde_json::from_value::<MapPatch>(json!({"autosave_min": null})).unwrap().apply(&mut s);
        assert_eq!((s.autosave_min, s.backups), (None, Some(9)));
        serde_json::from_value::<MapPatch>(json!({"backups": 3})).unwrap().apply(&mut s);
        assert_eq!(s.backups, Some(3));
    }

    #[test]
    fn gma_files() {
        let dir = std::env::temp_dir().join(format!("rh_gma_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut b = b"GMAD\x03".to_vec();
        b.extend([0u8; 16]);
        b.push(0); // no required content
        b.extend(b"name\0desc\0author\0");
        b.extend(1i32.to_le_bytes());
        for (i, (n, data)) in [("materials/a.vmt", &b"one"[..]), ("models/b.mdl", &b"second"[..])].iter().enumerate() {
            b.extend((i as u32 + 1).to_le_bytes());
            b.extend(n.as_bytes());
            b.push(0);
            b.extend((data.len() as i64).to_le_bytes());
            b.extend(0u32.to_le_bytes());
        }
        b.extend(0u32.to_le_bytes());
        b.extend(b"onesecond");
        let f = dir.join("t.gma");
        std::fs::write(&f, &b).unwrap();
        let v = vfs::Vfs::build(&[Source::Gma(f)]);
        assert_eq!(v.read("models/b.mdl").as_deref(), Some(&b"second"[..]));
        assert_eq!(v.read("materials/a.vmt").as_deref(), Some(&b"one"[..]));
        let _ = std::fs::remove_dir_all(dir);
    }
}
