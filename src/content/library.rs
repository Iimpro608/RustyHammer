//! «Наборы»: packs of models, materials and sounds the editor keeps itself, outside the game and the maps. One
//! folder per pack holds its files at their game paths and `pack.json`. Maps use them by game path; the build
//! gives enabled packs to the compilers and packs the files a map uses into its BSP. A map remembers which packs
//! it used in a file beside it (`<map>.packs.json`), never in the VMF.

use std::collections::{BTreeMap, BTreeSet};
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, RwLock};

use serde::{Deserialize, Serialize};

use crate::vfs::normalize;

pub const MANIFEST: &str = "pack.json";
/// Folder of «Мои текстуры»: pictures made into materials land here.
pub const MINE: &str = "my_textures";
pub const MINE_NAME: &str = "Мои текстуры";
const TEAMMATE_MINE: &str = "Текстуры товарища";
const TOPS: [&str; 3] = ["materials", "models", "sound"];

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct TexNote {
    #[serde(default)]
    pub title: String,
    /// The picture is stretched once over a whole face when it is put on one.
    #[serde(default)]
    pub fit: bool,
    /// How its card was set, to open the card again the same.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub look: Option<super::import::Look>,
}

fn yes() -> bool {
    true
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Manifest {
    pub name: String,
    /// Stays the same on every computer the pack is shared to: a map finds its packs by it.
    #[serde(default)]
    pub uid: String,
    /// Where it was added from, in plain words.
    #[serde(default)]
    pub source: String,
    /// Unix seconds.
    #[serde(default)]
    pub added: u64,
    #[serde(default)]
    pub models: usize,
    #[serde(default)]
    pub materials: usize,
    #[serde(default)]
    pub sounds: usize,
    #[serde(default)]
    pub bytes: u64,
    #[serde(default = "yes")]
    pub on: bool,
    /// Unix seconds of the last change of its files where it was made; travels with the pack, so of two copies of
    /// one pack the newer files win when a shared map brings them.
    #[serde(default)]
    pub changed: u64,
    /// Material (under materials/, no extension) → its title and how it lies on a face.
    #[serde(default)]
    pub textures: BTreeMap<String, TexNote>,
    /// Personal materials hidden from the material picker (files remain on disk so maps still read and pack them).
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub archived: BTreeSet<String>,
}

#[derive(Clone, Debug)]
pub struct Pack {
    pub id: String,
    pub dir: PathBuf,
    pub m: Manifest,
}

struct Cache {
    root: Option<PathBuf>,
    packs: Vec<Pack>,
    rev: u64,
}

static CACHE: RwLock<Cache> = RwLock::new(Cache { root: None, packs: Vec::new(), rev: 0 });
static CHOSEN: RwLock<Option<PathBuf>> = RwLock::new(None);

/// The library folder: WF_LIBRARY, the folder chosen in «Наборы», beside the settings of a test run, else
/// Documents/RustyHammer/packs (plain letters: the compilers take it on their command line).
pub fn root() -> PathBuf {
    static ENV: OnceLock<Option<PathBuf>> = OnceLock::new();
    let env = ENV.get_or_init(|| {
        let p = PathBuf::from(std::env::var_os("WF_LIBRARY")?);
        match root_refused(&p) {
            Some(why) => {
                crate::wlog!("наборы: WF_LIBRARY не взят: {why}");
                None
            }
            None => Some(p),
        }
    });
    if let Some(p) = env {
        return p.clone();
    }
    if let Some(p) = CHOSEN.read().unwrap().clone() {
        return p;
    }
    if let Some(s) = std::env::var_os("WF_SETTINGS") {
        if let Some(d) = Path::new(&s).parent() {
            return d.join("packs");
        }
    }
    match std::env::var_os("USERPROFILE") {
        Some(h) => PathBuf::from(h).join("Documents").join("RustyHammer").join("packs"),
        None => crate::app::data::dir().join("packs"),
    }
}

/// The folder the owner picked (empty — the default); read once from the settings at start.
pub fn choose_root(p: Option<PathBuf>) {
    *CHOSEN.write().unwrap() = p.filter(|p| !p.as_os_str().is_empty() && root_refused(p).is_none());
    reload();
}

/// The name of the enabled pack a game path is read from, for the card of the selected thing.
pub fn holder(rel: &str) -> Option<String> {
    // asked every frame the card is shown: the disk is looked at once per path and library state
    static LAST: Mutex<Option<(String, u64, Option<String>)>> = Mutex::new(None);
    let rel = normalize(rel);
    let rev = rev();
    if let Some((r, v, got)) = LAST.lock().unwrap().as_ref() {
        if *r == rel && *v == rev {
            return got.clone();
        }
    }
    let got = CACHE.read().unwrap().packs.iter().filter(|p| p.m.on).find(|p| p.dir.join(&rel).is_file()).map(|p| p.m.name.clone());
    *LAST.lock().unwrap() = Some((rel, rev, got.clone()));
    got
}

/// Why a folder cannot hold the library: inside the game or Steam the game would load the packs on its own and an
/// update could wipe them.
pub fn root_refused(p: &Path) -> Option<String> {
    let inside = p.ancestors().any(|a| a.join("gameinfo.txt").is_file() || a.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("steamapps")));
    inside.then(|| format!("{} — это папка игры или Steam; наборы держите вне её, например в Документах", p.display()))
}

/// Reads the packs from disk again.
pub fn reload() {
    let root = root();
    let mut packs = Vec::new();
    if let Ok(rd) = std::fs::read_dir(&root) {
        for e in rd.flatten() {
            let dir = e.path();
            let id = e.file_name().to_string_lossy().to_string();
            if !dir.is_dir() || id.starts_with('.') {
                continue;
            }
            let Some(m) = std::fs::read_to_string(dir.join(MANIFEST)).ok().and_then(|t| serde_json::from_str::<Manifest>(&t).ok()) else { continue };
            packs.push(Pack { id, dir, m });
        }
    }
    // «Мои текстуры» first, then by name
    packs.sort_by(|a, b| (a.id != MINE).cmp(&(b.id != MINE)).then_with(|| a.m.name.to_lowercase().cmp(&b.m.name.to_lowercase())).then_with(|| a.id.cmp(&b.id)));
    let mut c = CACHE.write().unwrap();
    c.root = Some(root);
    c.packs = packs;
    c.rev += 1;
}

fn ensure_loaded() {
    if CACHE.read().unwrap().root.as_ref() != Some(&root()) {
        reload();
    }
}

pub fn packs() -> Vec<Pack> {
    ensure_loaded();
    CACHE.read().unwrap().packs.clone()
}

pub fn get(id: &str) -> Option<Pack> {
    packs().into_iter().find(|p| p.id == id)
}

/// Goes up whenever a pack is added, changed or removed.
pub fn rev() -> u64 {
    ensure_loaded();
    CACHE.read().unwrap().rev
}

/// Enabled packs for the content index and the compilers: id, name, folder.
pub fn mounted() -> Vec<(String, String, PathBuf)> {
    let mut on: Vec<Pack> = packs().into_iter().filter(|p| p.m.on).collect();
    // a server's files that differ from this computer's own are looked up first while connected to it
    on.sort_by_key(|p| !(p.id.starts_with("server-") && p.id.ends_with("-alt")));
    on.into_iter().map(|p| (p.id, p.m.name, p.dir)).collect()
}

/// How a material made from a picture lies on a face, when a pack says so.
pub fn note_of(material: &str) -> Option<TexNote> {
    // asked for every tile of the material browser: no copy of the packs
    ensure_loaded();
    let m = normalize(material);
    CACHE.read().unwrap().packs.iter().filter(|p| p.m.on).find_map(|p| p.m.textures.get(&m).cloned())
}

/// Snapshot of authored «Мои текстуры» materials and which exact ids are hidden from the picker.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct MineCatalog {
    pub rev: u64,
    pub on: bool,
    pub authored: BTreeSet<String>,
    pub archived: BTreeSet<String>,
}

/// Normalizes a material id inside «Мои текстуры» and refuses empty or traversal paths.
pub(crate) fn mine_material_key(material: &str) -> Option<String> {
    let m = normalize(material);
    let m = m.trim_start_matches("materials/").trim_end_matches(".vmt");
    if m.is_empty() || m.contains(':') || m.starts_with('/') || m.split('/').any(|c| c.is_empty() || c == "." || c == "..") {
        return None;
    }
    let rel = format!("materials/{m}.vmt");
    crate::vfs::safe_rel(&rel).then(|| m.to_string())
}

/// Cheap per-frame snapshot of authored and archived personal «Мои текстуры» materials.
pub fn mine_catalog() -> Arc<MineCatalog> {
    static LAST: Mutex<Option<Arc<MineCatalog>>> = Mutex::new(None);
    ensure_loaded();
    let rev = CACHE.read().unwrap().rev;
    if let Some(c) = LAST.lock().unwrap().as_ref() {
        if c.rev == rev {
            return c.clone();
        }
    }
    let mut out = MineCatalog { rev, ..Default::default() };
    let mine = CACHE.read().unwrap().packs.iter().find(|p| p.id == MINE).cloned();
    if let Some(p) = mine {
        out.on = p.m.on;
        if p.m.on {
            for k in p.m.textures.keys() {
                if let Some(m) = mine_material_key(k) {
                    let vmt = p.dir.join(format!("materials/{m}.vmt"));
                    if vmt.is_file() && !is_link_or_junction(&vmt) {
                        out.authored.insert(m);
                    }
                }
            }
            for k in &p.m.archived {
                if let Some(m) = mine_material_key(k) {
                    if out.authored.contains(&m) {
                        out.archived.insert(m);
                    }
                }
            }
        }
    }
    let out = Arc::new(out);
    *LAST.lock().unwrap() = Some(out.clone());
    out
}

/// Hides or restores one genuine authored material of «Мои текстуры» in `pack.json`, leaving files on disk untouched.
pub fn set_mine_archived(material: &str, archived: bool) -> Result<bool, String> {
    let key = mine_material_key(material).ok_or("некорректное имя материала")?;
    let p = get(MINE).ok_or("набор «Мои текстуры» не найден")?;
    if !p.m.on {
        return Err("набор «Мои текстуры» выключен".into());
    }
    let _lock = lock_now(&p.dir)?;
    let mut m = current(&p)?;
    if !m.on {
        return Err("набор «Мои текстуры» выключен".into());
    }
    let vmt = p.dir.join(format!("materials/{key}.vmt"));
    let authored = m.textures.keys().any(|k| mine_material_key(k).as_deref() == Some(key.as_str()));
    if !vmt.is_file() || is_link_or_junction(&vmt) || !authored {
        return Err("это не материал из «Моих текстур»".into());
    }
    let changed = if archived {
        m.archived.insert(key)
    } else {
        let before = m.archived.len();
        m.archived.retain(|k| mine_material_key(k).as_deref() != Some(key.as_str()));
        m.archived.len() != before
    };
    if changed {
        save_manifest(&p.dir, &m)?;
        reload();
    }
    Ok(changed)
}

/// Every folder from `home` down to `rel` is a plain folder, not a link or junction.
fn plain_dir(home: &Path, rel: &str) -> bool {
    let mut cur = home.to_path_buf();
    for comp in Path::new(rel).components() {
        let std::path::Component::Normal(part) = comp else { return false };
        cur.push(part);
        match std::fs::symlink_metadata(&cur) {
            Ok(meta) if meta.file_type().is_dir() && !is_link_or_junction(&cur) => {}
            _ => return false,
        }
    }
    true
}

/// Files of the authored «Мои текстуры» material `key` that go when it is deleted for good: its material, the part
/// textures named after it, our own DX12 companion, the pictures it was made from. Part names that are materials
/// of their own, a hand-written companion and anything another material of the pack names stay. Err when another
/// material of the pack is built on this one.
fn mine_delete_plan(home: &Path, key: &str) -> Result<Vec<String>, String> {
    use super::import;
    let vmt_rel = format!("materials/{key}.vmt");
    let mut mat_files = vec![vmt_rel.clone()];
    let pbr_rel = format!("materials/{key}_pbr.vmt");
    if std::fs::read_to_string(home.join(&pbr_rel)).is_ok_and(|t| import::is_own_pbr_vmt_for(key, &t)) {
        mat_files.push(pbr_rel);
    }
    for suf in std::iter::once("").chain(import::PART_SUFFIXES.iter().copied().filter(|s| *s != "_pbr")) {
        let part = format!("{key}{suf}");
        let rel = format!("materials/{part}.vtf");
        let own_material = !suf.is_empty() && home.join(format!("materials/{part}.vmt")).exists();
        if !own_material && home.join(&rel).is_file() {
            mat_files.push(rel);
        }
    }
    let entry = super::Entry { rel: vmt_rel.clone(), kind: super::Kind::Material, files: mat_files.clone(), bytes: 0, name: key.to_string(), title: None };
    let keep = super::keep_on_remove(home, &[], &[], &entry);
    if keep.contains(&vmt_rel) {
        return Err("На эту текстуру опирается другая ваша текстура — сначала удалите ту".into());
    }
    let mut out: Vec<String> = mat_files.into_iter().filter(|f| !keep.contains(f) && !is_link_or_junction(&home.join(f))).collect();

    let push_files_in = |dir_rel: &str, stem: Option<&str>, out: &mut Vec<String>| {
        if !plain_dir(home, dir_rel) {
            return;
        }
        let mut found: Vec<String> = std::fs::read_dir(home.join(dir_rel))
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.is_file() && !is_link_or_junction(p))
            .filter(|p| stem.is_none_or(|s| p.file_stem().is_some_and(|x| x.to_string_lossy() == s)))
            .filter_map(|p| p.file_name().map(|n| format!("{dir_rel}/{}", n.to_string_lossy())))
            .collect();
        found.sort();
        out.extend(found);
    };
    let second = format!("{key}_b");
    let pictures = std::iter::once(key).chain((!home.join(format!("materials/{second}.vmt")).exists()).then_some(second.as_str()));
    for m in pictures {
        let rel = format!("{}/{m}", import::SOURCES);
        let (dir, stem) = rel.rsplit_once('/').unwrap_or((import::SOURCES, m));
        push_files_in(dir, Some(stem), &mut out);
    }
    push_files_in(&import::frames_rel(key), None, &mut out);
    push_files_in(&import::set_rel(key), None, &mut out);
    Ok(out)
}

/// Deletes one authored material of «Мои текстуры» for good (see [`mine_delete_plan`]) and its note in pack.json.
/// The files step aside first and come back if any of them will not go. Returns the paths deleted.
pub fn delete_mine(material: &str) -> Result<Vec<String>, String> {
    let key = mine_material_key(material).ok_or("некорректное имя материала")?;
    if key.starts_with("skybox/") {
        return Err("Небо так не удаляется: оно сделано из шести картинок и стоит у всей карты".into());
    }
    let p = get(MINE).ok_or("набор «Мои текстуры» не найден")?;
    if !p.m.on {
        return Err("набор «Мои текстуры» выключен".into());
    }
    let _lock = lock_now(&p.dir)?;
    let mut m = current(&p)?;
    if !m.on {
        return Err("набор «Мои текстуры» выключен".into());
    }
    let vmt = p.dir.join(format!("materials/{key}.vmt"));
    let authored = m.textures.keys().any(|k| mine_material_key(k).as_deref() == Some(key.as_str()));
    if !vmt.is_file() || is_link_or_junction(&vmt) || !authored {
        return Err("это не материал из «Моих текстур»".into());
    }
    let plan = mine_delete_plan(&p.dir, &key)?;
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let aside_root = p.dir.join(".delete");
    let aside = aside_root.join(format!("{}-{nanos}", std::process::id()));
    let mut moved: Vec<&String> = Vec::new();
    let mut step = || -> Result<(), String> {
        for rel in &plan {
            let from = p.dir.join(rel);
            let to = aside.join(rel);
            if let Some(d) = to.parent() {
                std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
            }
            std::fs::rename(&from, &to).map_err(|e| format!("{}: {e}", from.display()))?;
            moved.push(rel);
        }
        Ok(())
    };
    if let Err(e) = step() {
        let stuck: Vec<&&String> = moved.iter().filter(|rel| std::fs::rename(aside.join(rel), p.dir.join(rel)).is_err()).collect();
        if !stuck.is_empty() {
            return Err(format!("{}; часть файлов текстуры не вернулась на место и лежит в {}", e, aside.display()));
        }
        let _ = std::fs::remove_dir_all(&aside);
        let _ = std::fs::remove_dir(&aside_root);
        return Err(format!("текстура не удалилась: {}", e));
    }
    m.textures.retain(|k, _| mine_material_key(k).as_deref() != Some(key.as_str()));
    m.archived.retain(|k| mine_material_key(k).as_deref() != Some(key.as_str()));
    m.changed = now();
    count_into(&mut m, &files_of(&p.dir));
    let saved = save_manifest(&p.dir, &m);
    let _ = std::fs::remove_dir_all(&aside);
    let _ = std::fs::remove_dir(&aside_root);
    for d in [super::import::frames_rel(&key), super::import::set_rel(&key)] {
        if plain_dir(&p.dir, &d) {
            let _ = std::fs::remove_dir(p.dir.join(d));
        }
    }
    reload();
    // the files are gone either way: a note left in pack.json names nothing and is skipped by the catalogue
    if let Err(e) = saved {
        crate::wlog!("наборы: {e}");
    }
    Ok(plan)
}

fn save_manifest(dir: &Path, m: &Manifest) -> Result<(), String> {
    let t = serde_json::to_string_pretty(m).map_err(|e| e.to_string())? + "\n";
    // whole or not at all: a reader never meets half a file
    let part = dir.join(format!("{MANIFEST}.{}.part", std::process::id()));
    std::fs::write(&part, t).and_then(|_| std::fs::rename(&part, dir.join(MANIFEST))).map_err(|e| {
        let _ = std::fs::remove_file(&part);
        format!("{}: {e}", dir.display())
    })
}

/// Holds a pack folder for one change across editors: own textures being made, pack.json being written, the folder
/// replaced or removed. The system lock goes with the process, so an editor that died lets go at once.
pub struct PackLock(#[allow(dead_code)] std::fs::File);

/// The lock file of a pack: beside the folder, not in it, so the folder can be renamed or removed while held.
fn lock_path(dir: &Path) -> PathBuf {
    let name = dir.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    dir.parent().unwrap_or(dir).join(".locks").join(format!("{name}.lock"))
}

/// Waits up to `wait` for the pack folder to be free.
pub fn lock_for(dir: &Path, wait: std::time::Duration) -> Result<PackLock, String> {
    let p = lock_path(dir);
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    let f = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(&p).map_err(|e| format!("{}: {e}", p.display()))?;
    let t0 = std::time::Instant::now();
    loop {
        match f.try_lock() {
            Ok(()) => return Ok(PackLock(f)),
            Err(std::fs::TryLockError::WouldBlock) if t0.elapsed() < wait => std::thread::sleep(std::time::Duration::from_millis(50)),
            Err(std::fs::TryLockError::WouldBlock) => return Err("набор занят другим окном редактора — попробуйте ещё раз".into()),
            Err(std::fs::TryLockError::Error(e)) => return Err(format!("{}: {e}", p.display())),
        }
    }
}

/// For work on a worker thread: waits as long as another editor may take to make a texture.
pub fn lock(dir: &Path) -> Result<PackLock, String> {
    lock_for(dir, std::time::Duration::from_secs(30))
}

/// For a change made while the window waits (a note in pack.json): a short wait, then a word to try again.
fn lock_now(dir: &Path) -> Result<PackLock, String> {
    lock_for(dir, std::time::Duration::from_secs(2))
}

/// Compiled texture suffixes belonging to one material's texture set.
const SET_COMPILED_SUFFIXES: [&str; 4] = ["", "_normal", "_normalh", "_mrao"];

/// True when `p` is a symlink or (on Windows) an NTFS reparse point such as a directory junction.
fn is_link_or_junction(p: &Path) -> bool {
    let Ok(meta) = std::fs::symlink_metadata(p) else {
        return false;
    };
    if meta.file_type().is_symlink() {
        return true;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x0400;
        if meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
            return true;
        }
    }
    false
}

/// Removes `pack_dir/sources/<m>.set/slots.txt` for each material `<m>` whose compiled `.vtf` file changed
/// during [`merge_in`]. Source pictures are never deleted, and no symlink or junction is ever followed.
fn lock_changed_sets(pack_dir: &Path, changed: &BTreeSet<String>) {
    use super::import::SOURCES;
    if changed.is_empty() {
        return;
    }
    let sources_dir = pack_dir.join(SOURCES);
    let Ok(src_meta) = std::fs::symlink_metadata(&sources_dir) else {
        return;
    };
    if !src_meta.file_type().is_dir() || is_link_or_junction(&sources_dir) {
        return;
    }
    let mut mats: BTreeSet<String> = BTreeSet::new();
    for rel in changed {
        let Some(stem) = rel.strip_prefix("materials/").and_then(|r| r.strip_suffix(".vtf")) else {
            continue;
        };
        if !stem.is_empty() && crate::vfs::safe_rel(&format!("materials/{stem}.vmt")) {
            mats.insert(stem.to_string());
        }
        for suf in ["_normal", "_normalh", "_mrao"] {
            if let Some(base) = stem.strip_suffix(suf) {
                if !base.is_empty() && crate::vfs::safe_rel(&format!("materials/{base}.vmt")) {
                    mats.insert(base.to_string());
                }
            }
        }
    }
    for m in mats {
        let set_rel = super::import::set_rel(&m);
        if !crate::vfs::safe_rel(&set_rel) {
            continue;
        }
        let mut cur = pack_dir.to_path_buf();
        let mut safe = true;
        for comp in Path::new(&set_rel).components() {
            let std::path::Component::Normal(part) = comp else {
                safe = false;
                break;
            };
            cur.push(part);
            match std::fs::symlink_metadata(&cur) {
                Ok(meta) if meta.file_type().is_dir() && !is_link_or_junction(&cur) => {}
                _ => {
                    safe = false;
                    break;
                }
            }
        }
        if !safe {
            continue;
        }
        let slots = cur.join("slots.txt");
        if let Ok(meta) = std::fs::symlink_metadata(&slots) {
            if meta.file_type().is_file() && !is_link_or_junction(&slots) {
                let _ = std::fs::remove_file(&slots);
            }
        }
    }
}

/// Moves the kept pictures of `old` into the pack now at `dst`: colour and animation sources follow `<m>.vtf`,
/// set map pictures inside `sources/<m>.set/` are always preserved, and `slots.txt` is kept only when every
/// compiled `.vtf` part of the set is unchanged (otherwise omitted so the set locks). Links and junctions are
/// never followed. False when a file could not be moved or read.
fn keep_sources(old: &Path, dst: &Path) -> bool {
    use super::import::SOURCES;
    let mut ok = true;
    let mut stack = vec![old.join(SOURCES)];
    let read_opt = |root: &Path, rel_path: &str| match std::fs::read(root.join(rel_path)) {
        Ok(b) => Ok(Some(b)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    };
    while let Some(d) = stack.pop() {
        if is_link_or_junction(&d) {
            continue;
        }
        let entries = match std::fs::read_dir(&d) {
            Ok(e) => e,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(_) => {
                ok = false;
                continue;
            }
        };
        for e in entries {
            let Ok(e) = e else {
                ok = false;
                continue;
            };
            let p = e.path();
            if is_link_or_junction(&p) {
                continue;
            }
            if p.is_dir() {
                stack.push(p);
                continue;
            }
            let Ok(rel) = p.strip_prefix(old) else { continue };
            let to = dst.join(rel);
            if to.exists() {
                continue;
            }
            let in_set = p.parent().is_some_and(|dir| dir.extension().is_some_and(|e| e == "set"));
            // the frames after an animation's first picture and extra maps of a set go with that texture
            let of = match p.parent().filter(|d| d.extension().is_some_and(|e| e == "frames" || e == "set")) {
                Some(d) => d.with_extension(""),
                None => p.with_extension(""),
            };
            let Ok(m) = of.strip_prefix(old.join(SOURCES)) else { continue };
            let m_str = m.to_string_lossy().replace('\\', "/");

            let keep = if in_set {
                let stem = p.file_stem().map(|s| s.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
                if stem == "slots" {
                    if !dst.join(format!("materials/{m_str}_pbr.vmt")).is_file() {
                        false
                    } else {
                        let mut all_match = true;
                        let mut read_err = false;
                        for suf in SET_COMPILED_SUFFIXES {
                            let out_rel = format!("materials/{m_str}{suf}.vtf");
                            match (read_opt(old, &out_rel), read_opt(dst, &out_rel)) {
                                (Ok(pa), Ok(pb)) => {
                                    if pa != pb {
                                        all_match = false;
                                        break;
                                    }
                                }
                                _ => {
                                    read_err = true;
                                    break;
                                }
                            }
                        }
                        if read_err {
                            ok = false;
                            continue;
                        }
                        all_match
                    }
                } else {
                    true
                }
            } else {
                let base_rel = format!("materials/{m_str}.vtf");
                let (Ok(a), Ok(b)) = (read_opt(old, &base_rel), read_opt(dst, &base_rel)) else {
                    ok = false;
                    continue;
                };
                a.is_some() && a == b
            };
            if !keep {
                continue;
            }
            if let Some(parent) = to.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            ok &= std::fs::rename(&p, &to).is_ok();
        }
    }
    ok
}

fn edit(id: &str, f: impl FnOnce(&mut Manifest)) -> Result<Pack, String> {
    let p = get(id).ok_or("такого набора нет")?;
    let _lock = lock_now(&p.dir)?;
    edit_held(p, f)
}

/// The pack.json of a pack read from disk now, under a lock the caller holds: another editor on the same library
/// may have written it since this one read it, or put another pack in its folder.
fn current(p: &Pack) -> Result<Manifest, String> {
    let m = std::fs::read_to_string(p.dir.join(MANIFEST)).ok().and_then(|t| serde_json::from_str::<Manifest>(&t).ok()).ok_or("набор изменился в другом окне редактора — откройте список наборов заново")?;
    if m.uid != p.m.uid {
        return Err("набор изменился в другом окне редактора — откройте список наборов заново".into());
    }
    Ok(m)
}

fn edit_held(mut p: Pack, f: impl FnOnce(&mut Manifest)) -> Result<Pack, String> {
    p.m = current(&p)?;
    f(&mut p.m);
    save_manifest(&p.dir, &p.m)?;
    reload();
    Ok(p)
}

pub fn set_on(id: &str, on: bool) -> Result<Pack, String> {
    edit(id, |m| m.on = on)
}

pub fn rename(id: &str, name: &str) -> Result<Pack, String> {
    let name = name.trim();
    if name.is_empty() {
        return Err("Дайте набору имя".into());
    }
    edit(id, |m| m.name = name.to_string())
}

pub fn remove(id: &str) -> Result<(), String> {
    let p = get(id).ok_or("такого набора нет")?;
    let _lock = lock_now(&p.dir)?;
    current(&p)?;
    std::fs::remove_dir_all(&p.dir).map_err(|e| format!("{}: {e}", p.dir.display()))?;
    reload();
    Ok(())
}

pub fn set_texture(id: &str, material: &str, note: TexNote) -> Result<(), String> {
    edit(id, |m| {
        let key = normalize(material);
        m.textures.insert(key.clone(), note);
        if id == MINE {
            m.archived.remove(&key);
        }
        m.changed = now();
    })?;
    Ok(())
}

/// A texture just made, by the worker that made it and still holds the pack at `dir`: its note and the pack's counts.
pub fn note_held(dir: &Path, material: &str, note: TexNote) -> Result<(), String> {
    let p = dir.join(MANIFEST);
    let mut m = std::fs::read_to_string(&p).ok().and_then(|t| serde_json::from_str::<Manifest>(&t).ok()).ok_or_else(|| format!("{}: не читается", p.display()))?;
    let key = normalize(material);
    m.textures.insert(key.clone(), note);
    m.archived.remove(&key);
    m.changed = now();
    count_into(&mut m, &files_of(dir));
    save_manifest(dir, &m)?;
    reload();
    Ok(())
}

pub(crate) fn new_uid() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0));
    h.write_u32(std::process::id());
    format!("{:016x}", h.finish())
}

fn now() -> u64 {
    crate::app::time::unix(std::time::SystemTime::now())
}

/// «Мои текстуры», made on first use. Its materials live under materials/mytex_<part of uid>/, so two people's
/// own textures never share a name when one adds the other's pack.
pub fn ensure_mine() -> Result<(Pack, String), String> {
    let p = match get(MINE) {
        Some(p) => p,
        None => {
            let dir = root().join(MINE);
            // another editor may have made it since this one looked: its pack.json stays
            let _lock = lock_now(&dir)?;
            std::fs::create_dir_all(dir.join("materials")).map_err(|e| format!("{}: {e}", dir.display()))?;
            match std::fs::read_to_string(dir.join(MANIFEST)) {
                Ok(_) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    let m = Manifest { name: MINE_NAME.into(), uid: new_uid(), source: "картинки, сделанные текстурами".into(), added: now(), changed: now(), on: true, ..Default::default() };
                    save_manifest(&dir, &m)?;
                }
                Err(e) => return Err(format!("{}: {e}", dir.join(MANIFEST).display())),
            }
            reload();
            get(MINE).ok_or("набор «Мои текстуры» не создался")?
        }
    };
    let folder = format!("mytex_{}", &p.m.uid.chars().filter(|c| c.is_ascii_alphanumeric()).take(6).collect::<String>().to_ascii_lowercase());
    Ok((p, folder))
}

/// Counts and size from the files on disk.
pub fn recount(id: &str) -> Result<Pack, String> {
    let p = get(id).ok_or("такого набора нет")?;
    let files = files_of(&p.dir);
    edit(id, |m| count_into(m, &files))
}

fn count_into(m: &mut Manifest, files: &[(String, PathBuf)]) {
    let by: std::collections::HashMap<&str, &PathBuf> = files.iter().map(|(r, p)| (r.as_str(), p)).collect();
    m.models = files.iter().filter(|(r, _)| r.starts_with("models/") && r.ends_with(".mdl")).count();
    m.materials = files
        .iter()
        .filter(|(r, _)| r.starts_with("materials/") && r.ends_with(".vmt"))
        .filter(|(r, _)| {
            let name = r.trim_start_matches("materials/").trim_end_matches(".vmt");
            !super::import::is_pbr_part(name, |base| by.get(format!("materials/{base}.vmt").as_str()).and_then(|p| std::fs::read_to_string(p).ok()))
        })
        .count();
    m.sounds = files.iter().filter(|(r, _)| r.starts_with("sound/")).count();
    m.bytes = files.iter().map(|(_, p)| std::fs::metadata(p).map(|x| x.len()).unwrap_or(0)).sum();
}

/// A pack's content files: game path, file.
/// Held by a worker for the whole of a job on the library (adding, handing out, taking a teammate's file), so two
/// jobs started close together run one after the other.
pub fn job() -> std::sync::MutexGuard<'static, ()> {
    static JOB: Mutex<()> = Mutex::new(());
    JOB.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn files_of(dir: &Path) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    fn walk(d: &Path, prefix: &str, out: &mut Vec<(String, PathBuf)>) {
        let Ok(rd) = std::fs::read_dir(d) else { return };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_ascii_lowercase();
            let rel = if prefix.is_empty() { name.clone() } else { format!("{prefix}/{name}") };
            match e.file_type() {
                Ok(t) if t.is_dir() => walk(&e.path(), &rel, out),
                // links are not followed: a dropped folder must not pull files from elsewhere into a pack
                Ok(t) if t.is_file() && !prefix.is_empty() => out.push((rel, e.path())),
                _ => {}
            }
        }
    }
    for t in TOPS {
        let d = dir.join(t);
        if d.is_dir() {
            walk(&d, t, &mut out);
        }
    }
    out.sort();
    out
}

// ------------------------------------------------------------------------------------------ adding

/// A game path inside the pack from a path in a package: from its materials, models or sound folder on.
/// None for files outside them and for paths that try to climb out.
pub(crate) fn content_rel(path: &str) -> Option<String> {
    let n = normalize(path);
    let parts: Vec<&str> = n.split('/').filter(|s| !s.is_empty() && *s != ".").collect();
    if parts.iter().any(|p| *p == ".." || !name_ok(p)) {
        return None;
    }
    let k = parts.iter().position(|p| TOPS.contains(p))?;
    (k + 1 < parts.len()).then(|| parts[k..].join("/"))
}

/// One part of a path that Windows can create as it is: no drive colon or other forbidden sign, no device name
/// (con, nul, com1… with any extension), no trailing dot or space that Windows would silently drop.
pub(crate) fn name_ok(p: &str) -> bool {
    const DEVICES: [&str; 22] = ["con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8", "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9"];
    let stem = p.split('.').next().unwrap_or("").trim_end().to_ascii_lowercase();
    !p.is_empty() && p.len() <= 200 && !p.ends_with(['.', ' ']) && !p.chars().any(|c| matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|') || (c as u32) < 32) && !DEVICES.contains(&stem.as_str())
}

pub(crate) fn write_file(dir: &Path, rel: &str, bytes: &[u8]) -> Result<(), String> {
    let dst = dir.join(rel);
    if let Some(d) = dst.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    std::fs::write(&dst, bytes).map_err(|e| format!("{}: {e}", dst.display()))
}

fn ext(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
}

/// The file can be added as a pack.
pub fn is_pack_file(p: &Path) -> bool {
    ["gma", "vpk", "zip"].contains(&ext(p).as_str())
}

/// A dropped folder that holds models, materials or sounds (an addon folder, an unpacked pack).
pub fn is_pack_folder(p: &Path) -> bool {
    p.is_dir() && !content_roots(p).is_empty()
}

/// Folders inside `p` (itself, or up to three levels down) that hold materials/, models/ or sound/.
fn content_roots(p: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    fn look(d: &Path, depth: u32, out: &mut Vec<PathBuf>) {
        let Ok(rd) = std::fs::read_dir(d) else { return };
        let subs: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
        if subs.iter().any(|s| s.file_name().is_some_and(|n| TOPS.iter().any(|t| n.to_string_lossy().eq_ignore_ascii_case(t)))) {
            out.push(d.to_path_buf());
            return;
        }
        if depth < 3 {
            let mut subs = subs;
            subs.sort();
            for s in subs {
                look(&s, depth + 1, out);
            }
        }
    }
    if p.file_name().is_some_and(|n| TOPS.iter().any(|t| n.to_string_lossy().eq_ignore_ascii_case(t))) {
        if let Some(parent) = p.parent() {
            out.push(parent.to_path_buf());
        }
        return out;
    }
    look(p, 0, &mut out);
    out
}

/// What was read out of the source: its name, the manifest it carried, where it came from.
struct Got {
    name: String,
    carried: Option<Manifest>,
    source: String,
}

fn from_folder(src: &Path, stage: &Path) -> Result<Got, String> {
    let only_top = src.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).filter(|n| TOPS.contains(&n.as_str()));
    let roots = content_roots(src);
    if roots.is_empty() {
        return Err("в папке нет папок models, materials или sound".into());
    }
    let mut carried = None;
    let mut title = None;
    for r in &roots {
        if carried.is_none() {
            carried = std::fs::read_to_string(r.join(MANIFEST)).ok().and_then(|t| serde_json::from_str::<Manifest>(&t).ok());
        }
        if title.is_none() {
            title = std::fs::read_to_string(r.join("addon.json"))
                .ok()
                .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
                .and_then(|v| v.get("title").and_then(|t| t.as_str()).map(str::to_string))
                .filter(|t| !t.trim().is_empty());
        }
        for (rel, p) in files_of(r) {
            if only_top.as_deref().is_some_and(|t| !rel.starts_with(&format!("{t}/"))) {
                continue;
            }
            let dst = stage.join(&rel);
            if dst.exists() {
                continue;
            }
            if let Some(d) = dst.parent() {
                std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
            }
            std::fs::copy(&p, &dst).map_err(|e| format!("{} → {}: {e}", p.display(), dst.display()))?;
        }
    }
    let folder = if only_top.is_some() { src.parent().unwrap_or(src) } else { src };
    let name = title.unwrap_or_else(|| folder.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| "Набор".into()));
    Ok(Got { name, carried, source: format!("папка {}", src.display()) })
}

fn from_gma(src: &Path, stage: &Path) -> Result<Got, String> {
    let (title, files) = crate::vfs::gma_header(src).map_err(|e| format!("пакет не читается: {e}"))?;
    let mut f = std::fs::File::open(src).map_err(|e| e.to_string())?;
    let size = f.metadata().map(|m| m.len()).unwrap_or(0);
    for (name, at, len) in files {
        let Some(rel) = content_rel(&name) else { continue };
        // the header's lengths are checked against the file before any memory is taken for them
        if at.checked_add(len).is_none_or(|end| end > size) || len > ZIP_ENTRY_MAX {
            return Err("пакет обрывается".into());
        }
        let mut buf = vec![0; len as usize];
        f.seek(SeekFrom::Start(at)).map_err(|e| e.to_string())?;
        f.read_exact(&mut buf).map_err(|_| "пакет обрывается".to_string())?;
        write_file(stage, &rel, &buf)?;
    }
    let name = if title.trim().is_empty() { stem(src) } else { title };
    Ok(Got { name, carried: None, source: format!("пакет {}", file_name(src)) })
}

fn from_vpk(src: &Path, stage: &Path) -> Result<Got, String> {
    let v = source_vpk::Vpk::open(src).map_err(|e| format!("пакет VPK не читается: {e}"))?;
    let names: Vec<String> = v.entries().map(|(n, _)| n.to_string()).collect();
    for n in names {
        let Some(rel) = content_rel(&n) else { continue };
        let b = v.read(&n).map_err(|e| format!("{n}: {e}"))?;
        write_file(stage, &rel, &b)?;
    }
    let s = stem(src);
    let name = s.strip_suffix("_dir").unwrap_or(&s).to_string();
    Ok(Got { name, carried: None, source: format!("пакет {}", file_name(src)) })
}

fn from_zip(src: &Path, stage: &Path) -> Result<Got, String> {
    let mut z = Zip::open(src)?;
    let mut carried = None;
    let entries = z.entries.clone();
    // a shared pack has its pack.json at the top or one folder down
    if let Some(e) = entries.iter().filter(|e| e.name.rsplit('/').next() == Some(MANIFEST) && e.name.matches('/').count() <= 1).min_by_key(|e| e.name.len()) {
        carried = serde_json::from_slice::<Manifest>(&z.read(e)?).ok();
    }
    let mut any = false;
    for e in &entries {
        if e.name.ends_with('/') {
            continue;
        }
        let Some(rel) = content_rel(&e.name) else { continue };
        write_file(stage, &rel, &z.read(e)?)?;
        any = true;
    }
    if !any && carried.is_none() {
        return Err("в архиве нет папок models, materials или sound".into());
    }
    Ok(Got { name: stem(src), carried, source: format!("файл {}", file_name(src)) })
}

fn stem(p: &Path) -> String {
    p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()
}

fn file_name(p: &Path) -> String {
    p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()
}

/// What adding did.
#[derive(Clone, Debug)]
pub struct Added {
    pub pack: Pack,
    /// A pack with the same identity was there and was replaced by this one.
    pub replaced: bool,
}

/// Copies a folder, .gma, .vpk or .zip into the library as one pack. A shared pack that is already here (the same
/// uid) is replaced, keeping its on/off switch.
pub fn add(src: &Path) -> Result<Added, String> {
    let root = root();
    std::fs::create_dir_all(&root).map_err(|e| format!("{}: {e}", root.display()))?;
    let stage = root.join(format!(".adding_{}", new_uid()));
    let _ = std::fs::remove_dir_all(&stage);
    std::fs::create_dir_all(&stage).map_err(|e| format!("{}: {e}", stage.display()))?;
    let got = if src.is_dir() {
        from_folder(src, &stage)
    } else {
        match ext(src).as_str() {
            "gma" => from_gma(src, &stage),
            "vpk" => from_vpk(src, &stage),
            "zip" => from_zip(src, &stage),
            _ => Err("подходит папка с models, materials или sound внутри, пакет аддона .gma, пакет .vpk или архив .zip".into()),
        }
    };
    let got = match got {
        Ok(g) => g,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&stage);
            return Err(e);
        }
    };
    let files = files_of(&stage);
    if files.is_empty() {
        let _ = std::fs::remove_dir_all(&stage);
        return Err("в нём нет моделей, материалов и звуков (папок models, materials, sound)".into());
    }
    let mut m = got.carried.clone().unwrap_or_default();
    if !uid_ok(&m.uid) {
        m.uid = new_uid();
    }
    if m.changed == 0 && got.carried.is_none() {
        m.changed = now();
    }
    if m.name.trim().is_empty() {
        m.name = got.name.clone();
    }
    m.source = got.source.clone();
    m.added = now();
    count_into(&mut m, &files);
    install(&root, &stage, m, &stem(src), TEAMMATE_MINE)
}

/// A uid as the editor makes them; anything else from a foreign pack.json is not trusted as an identity.
fn uid_ok(u: &str) -> bool {
    (4..=64).contains(&u.len()) && u.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

fn clean_name(n: &str) -> String {
    let n: String = n.chars().filter(|c| !c.is_control()).take(120).collect();
    n.trim().to_string()
}

/// Moves a staged pack into the library: a folder of its own, or in place of the pack with the same uid.
/// `unnamed` names a pack that came without a name, `mine_as` someone else's «Мои текстуры»: a pack like any
/// other here, which must not read as one's own.
fn install(root: &Path, stage: &Path, mut m: Manifest, unnamed: &str, mine_as: &str) -> Result<Added, String> {
    m.name = clean_name(&m.name);
    let same = packs().into_iter().find(|p| p.m.uid == m.uid);
    if same.is_none() && m.name.is_empty() {
        m.name = unnamed.to_string();
    }
    if same.is_none() && m.name == MINE_NAME {
        m.name = mine_as.to_string();
    }
    let (id, replaced) = match &same {
        Some(p) => {
            m.on = p.m.on;
            if p.id == MINE {
                // one's own textures come back from a teammate: keep notes of both
                for (k, v) in &p.m.textures {
                    m.textures.entry(k.clone()).or_insert_with(|| v.clone());
                }
                m.archived = p.m.archived.clone();
                m.name = p.m.name.clone();
            } else {
                m.archived.clear();
            }
            (p.id.clone(), true)
        }
        None => {
            m.on = true;
            m.archived.clear();
            let base = crate::content::import::slug(&m.name);
            let mut id = base.clone();
            let mut k = 2;
            while id == MINE || root.join(&id).exists() {
                id = format!("{base}_{k}");
                k += 1;
            }
            (id, false)
        }
    };
    let res = (|| -> Result<(), String> {
        save_manifest(&stage, &m)?;
        let dst = root.join(&id);
        // an editor making a texture in this pack finishes before the folder changes under it
        let _lock = lock(&dst)?;
        // what the folder holds now, not what this window saw: the same pack still, or still nothing
        let there = std::fs::read_to_string(dst.join(MANIFEST)).ok().and_then(|t| serde_json::from_str::<Manifest>(&t).ok());
        if (replaced && there.as_ref().map(|t| &t.uid) != Some(&m.uid)) || (!replaced && dst.exists()) {
            return Err("наборы изменились в другом окне редактора — добавьте набор ещё раз".into());
        }
        if replaced {
            let old = root.join(format!(".old_{}", new_uid()));
            std::fs::rename(&dst, &old).map_err(|e| format!("{}: {e}", dst.display()))?;
            if let Err(e) = std::fs::rename(&stage, &dst) {
                if std::fs::rename(&old, &dst).is_err() {
                    return Err(format!("{}: {e}; прежний набор лежит в {}", dst.display(), old.display()));
                }
                return Err(format!("{}: {e}", dst.display()));
            }
            // the pictures own textures were made from never travel with a pack: the copy here keeps them, for the
            // textures the archive brought unchanged (a picture beside another version would make the old one again)
            if keep_sources(&old, &dst) {
                let _ = std::fs::remove_dir_all(&old);
            } else {
                crate::wlog!("библиотека: исходные картинки не все перенесены, прежний набор оставлен в {}", old.display());
            }
        } else {
            std::fs::rename(&stage, &dst).map_err(|e| format!("{}: {e}", dst.display()))?;
        }
        Ok(())
    })();
    if let Err(e) = res {
        let _ = std::fs::remove_dir_all(&stage);
        return Err(e);
    }
    reload();
    let pack = get(&id).ok_or("набор не появился в папке")?;
    Ok(Added { pack, replaced })
}

/// What a shared map's copy of a pack did to the library.
#[derive(Clone, Debug, Default)]
pub struct Merged {
    pub name: String,
    /// The pack was not here before.
    pub new: bool,
    pub added: usize,
    pub updated: usize,
    /// Files that differ and are newer here: the copy here is kept.
    pub kept: usize,
    /// It was here switched off and is on now: the map needs it.
    pub switched_on: bool,
}

fn same_bytes(a: &Path, b: &Path) -> bool {
    let (Ok(ma), Ok(mb)) = (std::fs::metadata(a), std::fs::metadata(b)) else { return false };
    ma.len() == mb.len() && std::fs::read(a).ok() == std::fs::read(b).ok()
}

/// Copies through a side file and a rename, so a failure never leaves half a file under the real name.
fn put_file(src: &Path, dst: &Path) -> Result<(), String> {
    if let Some(d) = dst.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    let mut part = dst.as_os_str().to_owned();
    part.push(".rh_part");
    let part = PathBuf::from(part);
    std::fs::copy(src, &part).map_err(|e| format!("{}: {e}", dst.display()))?;
    std::fs::rename(&part, dst).map_err(|e| {
        let _ = std::fs::remove_file(&part);
        format!("{}: {e}", dst.display())
    })
}

/// Takes a pack brought with a shared map. Files are only ever added: a pack that is already here (the same uid)
/// keeps everything it has, gains what it lacks, and a file both have but that differs is taken from whichever
/// copy changed last. `label` names the map, for a teammate's «Мои текстуры».
pub fn merge_in(stage: &Path, carried: Manifest, label: &str) -> Result<Merged, String> {
    let root = root();
    let files = files_of(stage);
    if files.is_empty() {
        return Err("в архиве набор без файлов".into());
    }
    if !uid_ok(&carried.uid) {
        return Err("у набора в архиве испорчено описание (pack.json)".into());
    }
    let Some(p) = packs().into_iter().find(|p| p.m.uid == carried.uid) else {
        let mut m = carried;
        m.source = format!("карта «{label}»");
        m.added = now();
        count_into(&mut m, &files);
        let a = install(&root, stage, m, &format!("Набор с карты «{label}»"), &format!("Текстуры с карты «{label}»"))?;
        let n = a.pack.m.models + a.pack.m.materials + a.pack.m.sounds;
        return Ok(Merged { name: a.pack.m.name, new: true, added: n, ..Default::default() });
    };
    // which side is newer, the files and pack.json: all under one hold, against the pack as it is on disk
    let _held = lock(&p.dir)?;
    let mut p = p;
    p.m = current(&p)?;
    // a tie is no proof the incoming copy is newer (two packs from before the mark have 0): ours stay
    let theirs_newer = carried.changed > p.m.changed;
    let mut out = Merged { name: p.m.name.clone(), switched_on: !p.m.on, ..Default::default() };
    let mut changed_files: BTreeSet<String> = BTreeSet::new();
    for (rel, src) in &files {
        let dst = p.dir.join(rel);
        if !dst.is_file() {
            put_file(src, &dst)?;
            changed_files.insert(normalize(rel));
            out.added += 1;
        } else if !same_bytes(src, &dst) {
            if theirs_newer {
                put_file(src, &dst)?;
                changed_files.insert(normalize(rel));
                out.updated += 1;
            } else {
                out.kept += 1;
            }
        }
    }
    lock_changed_sets(&p.dir, &changed_files);
    let _ = std::fs::remove_dir_all(stage);
    let all = files_of(&p.dir);
    edit_held(p, |m| {
        for (k, v) in carried.textures {
            if theirs_newer {
                m.textures.insert(k, v);
            } else {
                m.textures.entry(k).or_insert(v);
            }
        }
        m.changed = m.changed.max(carried.changed);
        m.on = true;
        count_into(m, &all);
    })?;
    Ok(out)
}

/// One file with the whole pack and its pack.json, for «Добавить набор…» on another computer.
pub fn export(id: &str, dest: &Path) -> Result<u64, String> {
    let p = get(id).ok_or("такого набора нет")?;
    let mut m = p.m.clone();
    m.on = true;
    m.archived.clear();
    let manifest = serde_json::to_vec_pretty(&m).map_err(|e| e.to_string())?;
    let mut entries = vec![(MANIFEST.to_string(), ZipSrc::Bytes(manifest))];
    entries.extend(files_of(&p.dir).into_iter().filter(|(r, _)| r != MANIFEST).map(|(r, f)| (r, ZipSrc::File(f))));
    write_zip(dest, &entries)
}

// ------------------------------------------------------------------------------------------ zip

const ZIP_ENTRY_MAX: u64 = 512 << 20;
const ZIP_TOTAL_MAX: u64 = 16 << 30;

#[derive(Clone, Debug)]
pub(crate) struct ZipEntry {
    pub name: String,
    method: u16,
    csize: u64,
    pub size: u64,
    local: u64,
    crc: u32,
}

pub(crate) struct Zip {
    f: std::fs::File,
    len: u64,
    pub entries: Vec<ZipEntry>,
}

fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

impl Zip {
    pub fn open(p: &Path) -> Result<Zip, String> {
        let mut f = std::fs::File::open(p).map_err(|e| format!("{}: {e}", p.display()))?;
        let len = f.metadata().map_err(|e| e.to_string())?.len();
        let tail = len.min(65_557);
        let mut b = vec![0; tail as usize];
        f.seek(SeekFrom::Start(len - tail)).map_err(|e| e.to_string())?;
        f.read_exact(&mut b).map_err(|e| e.to_string())?;
        let at = (0..b.len().saturating_sub(21)).rev().find(|&k| u32_at(&b, k) == 0x0605_4b50).ok_or("это не архив zip")?;
        let n = u16_at(&b, at + 10) as usize;
        let (cd_len, cd_off) = (u32_at(&b, at + 12) as u64, u32_at(&b, at + 16) as u64);
        if cd_off == 0xffff_ffff || n == 0xffff {
            return Err("архив больше 4 ГБ — такие не читаю, распакуйте его и добавьте папку".into());
        }
        if cd_off + cd_len > len {
            return Err("архив обрывается".into());
        }
        // 65 534 entries with long names fit in a few MB; more is a damaged or crafted file
        if cd_len > 64 << 20 {
            return Err("оглавление архива слишком большое — такие не читаю".into());
        }
        let mut cd = vec![0; cd_len as usize];
        f.seek(SeekFrom::Start(cd_off)).map_err(|e| e.to_string())?;
        f.read_exact(&mut cd).map_err(|_| "архив обрывается".to_string())?;
        let mut entries = Vec::with_capacity(n);
        let mut k = 0;
        for _ in 0..n {
            if k + 46 > cd.len() || u32_at(&cd, k) != 0x0201_4b50 {
                return Err("оглавление архива испорчено".into());
            }
            let flags = u16_at(&cd, k + 8);
            let method = u16_at(&cd, k + 10);
            let crc = u32_at(&cd, k + 16);
            let csize = u32_at(&cd, k + 20) as u64;
            let size = u32_at(&cd, k + 24) as u64;
            let (nl, xl, cl) = (u16_at(&cd, k + 28) as usize, u16_at(&cd, k + 30) as usize, u16_at(&cd, k + 32) as usize);
            let local = u32_at(&cd, k + 42) as u64;
            // all-ones sizes mean the real ones are in a zip64 record, which is not read
            if csize == 0xffff_ffff || size == 0xffff_ffff || local == 0xffff_ffff {
                return Err("архив больше 4 ГБ — такие не читаю, распакуйте его и добавьте папку".into());
            }
            if local + 30 + csize > len {
                return Err("оглавление архива испорчено".into());
            }
            // no file of a Source pack comes near this; a bigger one is a damaged or hostile archive
            if size > ZIP_ENTRY_MAX {
                return Err(format!("в архиве файл больше {} МБ — такие не читаю", ZIP_ENTRY_MAX >> 20));
            }
            let raw = cd.get(k + 46..k + 46 + nl).ok_or("оглавление архива испорчено")?;
            // names are UTF-8 when the archiver says so, else the old DOS code page: Latin is the same in both
            let name = if flags & 0x0800 != 0 { String::from_utf8_lossy(raw).into_owned() } else { raw.iter().map(|&c| c as char).collect() };
            entries.push(ZipEntry { name: name.replace('\\', "/"), method, csize, size, local, crc });
            k += 46 + nl + xl + cl;
        }
        // a few small entries that inflate to more than any pack holds are a hostile archive, not a big pack
        if entries.iter().map(|e| e.size).sum::<u64>() > ZIP_TOTAL_MAX {
            return Err(format!("в архиве больше {} ГБ после распаковки — такие не читаю", ZIP_TOTAL_MAX >> 30));
        }
        Ok(Zip { f, len, entries })
    }

    pub fn read(&mut self, e: &ZipEntry) -> Result<Vec<u8>, String> {
        let mut h = [0u8; 30];
        self.f.seek(SeekFrom::Start(e.local)).map_err(|x| x.to_string())?;
        self.f.read_exact(&mut h).map_err(|_| "архив обрывается".to_string())?;
        if u32_at(&h, 0) != 0x0403_4b50 {
            return Err(format!("{}: файл в архиве испорчен", e.name));
        }
        let skip = u16_at(&h, 26) as u64 + u16_at(&h, 28) as u64;
        if e.local + 30 + skip + e.csize > self.len {
            return Err("архив обрывается".into());
        }
        self.f.seek(SeekFrom::Current(skip as i64)).map_err(|x| x.to_string())?;
        let mut c = vec![0; e.csize as usize];
        self.f.read_exact(&mut c).map_err(|_| "архив обрывается".to_string())?;
        let out = match e.method {
            0 => c,
            8 => {
                // never more than the table says: a damaged or hostile entry cannot swell without end
                let mut out = Vec::new();
                flate2::read::DeflateDecoder::new(&c[..]).take(e.size + 1).read_to_end(&mut out).map_err(|x| format!("{}: {x}", e.name))?;
                out
            }
            m => return Err(format!("{}: сжатие {m} не поддерживается — пересохраните архив обычным zip", e.name)),
        };
        if out.len() as u64 != e.size || crc32fast::hash(&out) != e.crc {
            return Err(format!("{}: файл в архиве испорчен", e.name));
        }
        Ok(out)
    }
}

struct ZipOut {
    out: BufWriter<std::fs::File>,
    central: Vec<u8>,
    off: u64,
    n: u32,
}

impl ZipOut {
    fn put(&mut self, name: &str, data: &[u8]) -> Result<(), String> {
        let crc = crc32fast::hash(data);
        let mut enc = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
        enc.write_all(data).map_err(|e| e.to_string())?;
        let comp = enc.finish().map_err(|e| e.to_string())?;
        let (method, body): (u16, &[u8]) = if comp.len() < data.len() { (8, &comp) } else { (0, data) };
        let nb = name.as_bytes();
        if data.len() as u64 > ZIP_ENTRY_MAX {
            return Err(format!("{name}: файл больше {} МБ — в набор такие не берутся", ZIP_ENTRY_MAX >> 20));
        }
        if nb.len() > u16::MAX as usize || self.off + 30 + nb.len() as u64 + body.len() as u64 > u32::MAX as u64 - 1 || self.central.len() as u64 + 46 + nb.len() as u64 > u32::MAX as u64 - 1 {
            return Err("набор больше 4 ГБ — одним файлом его не выгрузить".into());
        }
        // 1980-01-01: the date fields are required, their value is not
        let (time, date) = (0u16, 0x21u16);
        let mut h = Vec::with_capacity(30 + nb.len());
        h.extend(0x0403_4b50u32.to_le_bytes());
        h.extend(20u16.to_le_bytes());
        h.extend(0x0800u16.to_le_bytes());
        h.extend(method.to_le_bytes());
        h.extend(time.to_le_bytes());
        h.extend(date.to_le_bytes());
        h.extend(crc.to_le_bytes());
        h.extend((body.len() as u32).to_le_bytes());
        h.extend((data.len() as u32).to_le_bytes());
        h.extend((nb.len() as u16).to_le_bytes());
        h.extend(0u16.to_le_bytes());
        h.extend(nb);
        self.out.write_all(&h).map_err(|e| e.to_string())?;
        self.out.write_all(body).map_err(|e| e.to_string())?;
        let central = &mut self.central;
        central.extend(0x0201_4b50u32.to_le_bytes());
        central.extend(20u16.to_le_bytes());
        central.extend(20u16.to_le_bytes());
        central.extend(0x0800u16.to_le_bytes());
        central.extend(method.to_le_bytes());
        central.extend(time.to_le_bytes());
        central.extend(date.to_le_bytes());
        central.extend(crc.to_le_bytes());
        central.extend((body.len() as u32).to_le_bytes());
        central.extend((data.len() as u32).to_le_bytes());
        central.extend((nb.len() as u16).to_le_bytes());
        central.extend([0u8; 12]);
        central.extend((self.off as u32).to_le_bytes());
        central.extend(nb);
        self.off += h.len() as u64 + body.len() as u64;
        self.n += 1;
        Ok(())
    }
}

/// What goes into a zip entry: bytes made now or a file read when its turn comes.
pub(crate) enum ZipSrc {
    Bytes(Vec<u8>),
    File(PathBuf),
}

pub(crate) fn write_zip(dest: &Path, entries: &[(String, ZipSrc)]) -> Result<u64, String> {
    if entries.len() > 0xfffe {
        return Err("больше 65 534 файлов — одним архивом не выгрузить".into());
    }
    let tmp = dest.with_extension("zip.part");
    let file = std::fs::File::create(&tmp).map_err(|e| format!("{}: {e}", tmp.display()))?;
    let mut z = ZipOut { out: BufWriter::new(file), central: Vec::new(), off: 0, n: 0 };
    let res = (|| -> Result<(), String> {
        for (name, src) in entries {
            match src {
                ZipSrc::Bytes(b) => z.put(name, b)?,
                ZipSrc::File(p) => z.put(name, &std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))?)?,
            }
        }
        let mut end = Vec::with_capacity(22);
        end.extend(0x0605_4b50u32.to_le_bytes());
        end.extend([0u8; 4]);
        end.extend((z.n as u16).to_le_bytes());
        end.extend((z.n as u16).to_le_bytes());
        end.extend((z.central.len() as u32).to_le_bytes());
        end.extend((z.off as u32).to_le_bytes());
        end.extend(0u16.to_le_bytes());
        let central = std::mem::take(&mut z.central);
        z.out.write_all(&central).map_err(|e| e.to_string())?;
        z.out.write_all(&end).map_err(|e| e.to_string())?;
        z.out.flush().map_err(|e| e.to_string())
    })();
    drop(z);
    if let Err(e) = res {
        let _ = std::fs::remove_file(&tmp);
        return Err(e);
    }
    // rename replaces an older file in one step, so a failure leaves the old export whole
    std::fs::rename(&tmp, dest).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("{}: {e}", dest.display())
    })?;
    Ok(std::fs::metadata(dest).map(|m| m.len()).unwrap_or(0))
}

// ------------------------------------------------------------------------------------------ the map's note

/// A pack a map took files from, as the file beside the map remembers it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Used {
    pub uid: String,
    pub name: String,
    /// Things on the map that use it.
    pub things: usize,
    /// What the map names that is read from it (models/…mdl, materials/…vmt, sound/…): while the map still names
    /// any of these, the pack stays in the note, even when a newer copy of it lost those files.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub paths: Vec<String>,
}

#[derive(Serialize, Deserialize, Default)]
struct Sidecar {
    #[serde(default)]
    about: String,
    #[serde(default)]
    packs: Vec<Used>,
}

pub fn sidecar_path(map: &Path) -> PathBuf {
    let stem = map.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "map".into());
    map.with_file_name(format!("{stem}.packs.json"))
}

/// Writes (or, when the map uses no pack, removes) the note beside the map.
pub fn write_sidecar(map: &Path, used: &[Used]) -> Result<(), String> {
    let p = sidecar_path(map);
    if used.is_empty() {
        if p.is_file() {
            std::fs::remove_file(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        }
        return Ok(());
    }
    let t = sidecar_text(used)?;
    if std::fs::read_to_string(&p).ok().as_deref() == Some(t.as_str()) {
        return Ok(());
    }
    crate::doc::write_atomic(&p, &t, None).map(|_| ())
}

pub fn sidecar_text(used: &[Used]) -> Result<String, String> {
    let s = Sidecar { about: "Наборы Rusty Hammer, из которых карта берёт модели и материалы. Без них карта откроется, но этих вещей не будет видно.".into(), packs: used.to_vec() };
    Ok(serde_json::to_string_pretty(&s).map_err(|e| e.to_string())? + "\n")
}

pub fn read_sidecar(map: &Path) -> Vec<Used> {
    std::fs::read_to_string(sidecar_path(map)).ok().and_then(|t| serde_json::from_str::<Sidecar>(&t).ok()).map(|s| s.packs).unwrap_or_default()
}

/// A pack the map needs and how it stands here.
#[derive(Clone, Debug, Serialize)]
pub struct Need {
    pub name: String,
    pub uid: String,
    /// The pack's folder here when it is here but switched off.
    pub off: Option<String>,
    pub things: usize,
}

/// Of the packs a map remembers, those not here or switched off.
pub fn needs(used: &[Used]) -> Vec<Need> {
    let have = packs();
    used.iter()
        .filter_map(|u| {
            let p = have.iter().find(|p| p.m.uid == u.uid);
            match p {
                Some(p) if p.m.on => None,
                Some(p) => Some(Need { name: p.m.name.clone(), uid: u.uid.clone(), off: Some(p.id.clone()), things: u.things }),
                None => Some(Need { name: u.name.clone(), uid: u.uid.clone(), off: None, things: u.things }),
            }
        })
        .collect()
}

/// A switched-off pack that has this file.
pub fn off_pack_with(rel: &str) -> Option<Pack> {
    let r = normalize(rel);
    packs().into_iter().filter(|p| !p.m.on).find(|p| p.dir.join(&r).is_file())
}

#[cfg(test)]
pub(crate) struct TestRootGuard(#[allow(dead_code)] std::sync::MutexGuard<'static, ()>);

#[cfg(test)]
impl Drop for TestRootGuard {
    fn drop(&mut self) {
        choose_root(None);
    }
}

#[cfg(test)]
static LIB_TEST_LOCK: Mutex<()> = Mutex::new(());

#[cfg(test)]
pub(crate) fn test_hold_root(lib: PathBuf) -> TestRootGuard {
    let g = LIB_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    choose_root(Some(lib));
    TestRootGuard(g)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hold_root(lib: PathBuf) -> TestRootGuard {
        test_hold_root(lib)
    }

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rh_lib_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn kept_pictures_follow_only_unchanged_textures() {
        let (old, new) = (tmp("keep_old"), tmp("keep_new"));
        for (root, a, b) in [(&old, "A", "B1"), (&new, "A", "B2")] {
            std::fs::create_dir_all(root.join("materials/m")).unwrap();
            std::fs::write(root.join("materials/m/a.vtf"), a).unwrap();
            std::fs::write(root.join("materials/m/b.vtf"), b).unwrap();
        }
        std::fs::create_dir_all(old.join("sources/m")).unwrap();
        std::fs::write(old.join("sources/m/a.png"), "pa").unwrap();
        std::fs::write(old.join("sources/m/b.png"), "pb").unwrap();
        // the frames of an animation go with their texture
        std::fs::create_dir_all(old.join("sources/m/a.frames")).unwrap();
        std::fs::write(old.join("sources/m/a.frames/000.png"), "fa").unwrap();
        std::fs::create_dir_all(old.join("sources/m/b.frames")).unwrap();
        std::fs::write(old.join("sources/m/b.frames/000.png"), "fb").unwrap();
        assert!(keep_sources(&old, &new));
        assert_eq!(std::fs::read_to_string(new.join("sources/m/a.png")).unwrap(), "pa");
        assert_eq!(std::fs::read_to_string(new.join("sources/m/a.frames/000.png")).unwrap(), "fa");
        // b came back from the archive as another picture: its old source would make the old one again
        assert!(!new.join("sources/m/b.png").exists());
        assert!(!new.join("sources/m/b.frames/000.png").exists());

        // when a part map (_normal/_mrao/_normalh) changed, set source pictures stay while slots.txt is omitted so the set locks
        for (root, nor, mrao, norh) in [(&old, "N1", "M1", "H1"), (&new, "N2", "M1", "H1")] {
            std::fs::write(root.join("materials/m/c.vtf"), "C").unwrap();
            std::fs::write(root.join("materials/m/c_normal.vtf"), nor).unwrap();
            std::fs::write(root.join("materials/m/c_mrao.vtf"), mrao).unwrap();
            std::fs::write(root.join("materials/m/c_normalh.vtf"), norh).unwrap();
            std::fs::write(root.join("materials/m/c_pbr.vmt"), "pbr").unwrap();
            std::fs::write(root.join("materials/m/d.vtf"), "D").unwrap();
            std::fs::write(root.join("materials/m/d_normal.vtf"), "DN").unwrap();
            std::fs::write(root.join("materials/m/d_mrao.vtf"), "DM").unwrap();
            std::fs::write(root.join("materials/m/d_pbr.vmt"), "pbr").unwrap();
        }
        std::fs::create_dir_all(old.join("sources/m/c.set")).unwrap();
        std::fs::write(old.join("sources/m/c.set/normal.png"), "cn").unwrap();
        std::fs::write(old.join("sources/m/c.set/slots.txt"), "normal\n").unwrap();
        std::fs::create_dir_all(old.join("sources/m/d.set")).unwrap();
        std::fs::write(old.join("sources/m/d.set/normal.png"), "dn").unwrap();
        std::fs::write(old.join("sources/m/d.set/slots.txt"), "normal\n").unwrap();
        assert!(keep_sources(&old, &new));
        assert_eq!(std::fs::read_to_string(new.join("sources/m/c.set/normal.png")).unwrap(), "cn");
        assert!(!new.join("sources/m/c.set/slots.txt").exists(), "changed _normal drops slots.txt so set locks");
        assert_eq!(std::fs::read_to_string(new.join("sources/m/d.set/normal.png")).unwrap(), "dn");
        assert!(new.join("sources/m/d.set/slots.txt").is_file());
        let _ = (std::fs::remove_dir_all(old), std::fs::remove_dir_all(new));
    }

    #[test]
    fn a_pack_is_held_by_one_editor_at_a_time() {
        let d = tmp("lock");
        let first = lock(&d).unwrap();
        let t0 = std::time::Instant::now();
        let waiter = {
            let d = d.clone();
            std::thread::spawn(move || lock(&d).map(|_| t0.elapsed()))
        };
        std::thread::sleep(std::time::Duration::from_millis(300));
        drop(first);
        assert!(waiter.join().unwrap().unwrap() >= std::time::Duration::from_millis(250));
        // nothing of the lock inside the pack: the folder can be replaced while it is held
        let held = lock(&d).unwrap();
        assert!(std::fs::read_dir(&d).map(|r| r.count()).unwrap_or(0) == 0);
        assert!(lock_for(&d, std::time::Duration::from_millis(100)).is_err());
        drop(held);
        let _ = std::fs::remove_dir_all(&d);
        let _ = std::fs::remove_file(lock_path(&d));
    }

    #[test]
    fn content_paths() {
        assert_eq!(content_rel("myaddon/Models/Props/A.mdl").as_deref(), Some("models/props/a.mdl"));
        assert_eq!(content_rel("materials/../../evil.txt"), None);
        assert_eq!(content_rel("lua/autorun/x.lua"), None);
        assert_eq!(content_rel("materials/"), None);
    }

    #[test]
    fn zip_round_trip() {
        let d = tmp("zip");
        let a = d.join("a.vmt");
        let b = d.join("b.bin");
        std::fs::write(&a, b"\"LightmappedGeneric\" { \"$basetexture\" \"x/y\" }".repeat(20)).unwrap();
        let noise: Vec<u8> = (0..5000u32).map(|k| (k.wrapping_mul(2654435761) >> 13) as u8).collect();
        std::fs::write(&b, &noise).unwrap();
        let z = d.join("out.zip");
        write_zip(&z, &[(MANIFEST.into(), ZipSrc::Bytes(b"{\"name\": \"x\"}".to_vec())), ("materials/x/a.vmt".into(), ZipSrc::File(a.clone())), ("sound/x/b.wav".into(), ZipSrc::File(b.clone()))]).unwrap();
        let mut r = Zip::open(&z).unwrap();
        let names: Vec<String> = r.entries.iter().map(|e| e.name.clone()).collect();
        assert_eq!(names, vec![MANIFEST, "materials/x/a.vmt", "sound/x/b.wav"]);
        let e = r.entries[1].clone();
        assert_eq!(e.method, 8);
        assert_eq!(r.read(&e).unwrap(), std::fs::read(&a).unwrap());
        let e = r.entries[2].clone();
        assert_eq!(r.read(&e).unwrap(), noise);
        drop(r);
        // one byte of the stored noise changed: it no longer decodes to the same bytes
        let mut bytes = std::fs::read(&z).unwrap();
        let at = e.local as usize + 30 + "sound/x/b.wav".len() + 40;
        bytes[at] ^= 0x55;
        let bad = d.join("bad.zip");
        std::fs::write(&bad, &bytes).unwrap();
        let mut r = Zip::open(&bad).unwrap();
        let e = r.entries[2].clone();
        assert!(r.read(&e).is_err());
        // an entry that claims to run past the end of the file
        let short = d.join("short.zip");
        let cut = bytes.len() - 22;
        let mut s = bytes.clone();
        let cd_off = u32_at(&s, cut + 16) as usize;
        s[cd_off + 20..cd_off + 24].copy_from_slice(&0x7fff_0000u32.to_le_bytes());
        std::fs::write(&short, &s).unwrap();
        assert!(Zip::open(&short).is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn hostile_names_are_refused() {
        assert_eq!(content_rel("/materials/x/a.vmt").as_deref(), Some("materials/x/a.vmt"));
        assert_eq!(content_rel("C:/materials/x/a.vmt"), None);
        assert_eq!(content_rel("materials/con.vmt"), None);
        assert_eq!(content_rel("materials/x/Aux.vtf"), None);
        assert_eq!(content_rel("materials/x./a.vmt"), None);
        assert_eq!(content_rel("materials/./x/a.vmt").as_deref(), Some("materials/x/a.vmt"));
        assert!(name_ok("Дом у реки") && name_ok("console") && !name_ok("a|b") && !name_ok("lpt1.txt"));
    }

    fn stage_with(root: &Path, files: &[(&str, &str)]) -> PathBuf {
        let s = root.join(format!(".adding_{}", new_uid()));
        for (rel, text) in files {
            write_file(&s, rel, text.as_bytes()).unwrap();
        }
        s
    }

    /// The library root is process-wide, so every case that needs it lives in this one test.
    #[test]
    fn shared_packs_merge_and_maps_round_trip() {
        let d = tmp("share");
        let lib = d.join("lib");
        let _guard = hold_root(lib.clone());
        let read = |p: &Path| std::fs::read_to_string(p).unwrap();
        let m = |changed| Manifest { name: "Кирпичи".into(), uid: "brick0001".into(), changed, ..Default::default() };

        let s = stage_with(&lib, &[("materials/b/a.vmt", "A1"), ("materials/b/b.vmt", "B1")]);
        let r = merge_in(&s, m(100), "Карта").unwrap();
        assert!(r.new && r.added == 2);
        let dir = get("kirpichi").unwrap().dir;
        // an older copy: what is missing comes in, what differs stays as it is here
        let s = stage_with(&lib, &[("materials/b/a.vmt", "A0"), ("materials/b/c.vmt", "C0")]);
        let r = merge_in(&s, m(50), "Карта").unwrap();
        assert_eq!((r.new, r.added, r.updated, r.kept), (false, 1, 0, 1));
        assert_eq!(read(&dir.join("materials/b/a.vmt")), "A1");
        // a newer copy that lost files: they stay, the changed one is taken
        let s = stage_with(&lib, &[("materials/b/a.vmt", "A2")]);
        set_on(&get("kirpichi").unwrap().id, false).unwrap();
        let r = merge_in(&s, m(200), "Карта").unwrap();
        assert_eq!((r.added, r.updated, r.kept, r.switched_on), (0, 1, 0, true));
        assert_eq!(read(&dir.join("materials/b/a.vmt")), "A2");
        assert!(dir.join("materials/b/b.vmt").is_file() && dir.join("materials/b/c.vmt").is_file());
        let p = get("kirpichi").unwrap();
        assert!(p.m.on && p.m.changed == 200 && p.m.materials == 3);
        // the same mark on both sides: what differs stays ours
        let s = stage_with(&lib, &[("materials/b/a.vmt", "A3")]);
        let r = merge_in(&s, m(200), "Карта").unwrap();
        assert_eq!((r.updated, r.kept), (0, 1));
        assert_eq!(read(&dir.join("materials/b/a.vmt")), "A2");
        assert_eq!(packs().len(), 1, "no second copy of the pack");
        assert!(merge_in(&stage_with(&lib, &[("materials/b/x.vmt", "X")]), Manifest { uid: "../x".into(), ..m(1) }, "Карта").is_err());

        // merge_in keeps all source pictures and removes only slots.txt when a compiled part changes
        write_file(&dir, "materials/b/brick.vtf", b"col_v1").unwrap();
        write_file(&dir, "materials/b/brick_normal.vtf", b"nor_v1").unwrap();
        write_file(&dir, "materials/b/brick_mrao.vtf", b"mrao_v1").unwrap();
        write_file(&dir, "materials/b/brick_pbr.vmt", b"pbr").unwrap();
        write_file(&dir, "sources/b/brick.png", b"col_src").unwrap();
        write_file(&dir, "sources/b/brick.set/normal.png", b"nor_src").unwrap();
        write_file(&dir, "sources/b/brick.set/metal.png", b"met_src").unwrap();
        write_file(&dir, "sources/b/brick.set/slots.txt", b"normal\nmetal\n").unwrap();
        let s = stage_with(&lib, &[("materials/b/brick_normal.vtf", "nor_v2")]);
        let r = merge_in(&s, m(250), "Карта").unwrap();
        assert_eq!(r.updated, 1);
        assert!(dir.join("sources/b/brick.png").is_file(), "colour source survives merge_in");
        assert!(dir.join("sources/b/brick.set/normal.png").is_file(), "normal source survives merge_in");
        assert!(dir.join("sources/b/brick.set/metal.png").is_file(), "metal source survives merge_in");
        assert!(!dir.join("sources/b/brick.set/slots.txt").exists(), "slots.txt removed so set locks");

        // a teammate's «Мои текстуры» next to one's own: other name, other material folder
        let (mine, my_folder) = ensure_mine().unwrap();
        let theirs = Manifest { name: MINE_NAME.into(), uid: "f00dfeed00000001".into(), changed: 5, ..Default::default() };
        let s = stage_with(&lib, &[("materials/mytex_f00dfe/kirpich.vmt", "T")]);
        let r = merge_in(&s, theirs, "Дача").unwrap();
        assert_eq!(r.name, "Текстуры с карты «Дача»");
        assert_ne!(my_folder, "mytex_f00dfe");
        assert_eq!(get(MINE).unwrap().m.uid, mine.m.uid);

        // a whole map: written, received into the maps folder, received again, then a changed copy beside it
        let plan = crate::content::share::Plan {
            map_name: "dom.vmf".into(),
            vmf: "world\r\n{\r\n}\r\n".into(),
            beside: vec![("dom.packs.json".into(), b"{}".to_vec()), ("../../evil.txt".into(), b"x".to_vec())],
            packs: vec![crate::content::share::PackOut { manifest: m(300), files: vec![("materials/b/a.vmt".into(), dir.join("materials/b/a.vmt"))], partial: false }],
        };
        let z = d.join("dom.zip");
        crate::content::share::write(&plan, &z).unwrap();
        assert!(crate::content::share::is_share(&z) && is_pack_file(&z));
        let got = crate::content::share::receive(&z).unwrap();
        assert_eq!(got.map, d.join("maps").join("dom").join("dom.vmf"));
        assert!(!got.same_as_before && got.map.with_file_name("dom.packs.json").is_file());
        assert!(!d.join("evil.txt").exists() && !d.join("maps").join("evil.txt").exists());
        assert_eq!(got.packs.len(), 1);
        assert!(crate::content::share::receive(&z).unwrap().same_as_before);
        std::fs::write(&got.map, "changed here").unwrap();
        let again = crate::content::share::receive(&z).unwrap();
        assert!(again.beside_older && again.map.ends_with("dom_2/dom.vmf"));
        assert_eq!(read(&got.map), "changed here");

        // an archive from a newer editor is refused before anything is taken
        let about = br#"{"format": 99, "editor": "2.0", "map": "x.vmf"}"#.to_vec();
        let z2 = d.join("new.zip");
        write_zip(&z2, &[(crate::content::share::ABOUT.into(), ZipSrc::Bytes(about)), ("map/x.vmf".into(), ZipSrc::Bytes(b"world{}".to_vec()))]).unwrap();
        let e = crate::content::share::receive(&z2).unwrap_err();
        assert!(e.contains("более новой версией"), "{e}");
        assert!(!d.join("maps").join("x").exists());
        drop(_guard);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn library_not_in_game_folders() {
        let d = tmp("root");
        let game = d.join("steamapps").join("common").join("GarrysMod").join("garrysmod");
        std::fs::create_dir_all(&game).unwrap();
        assert!(root_refused(&game.join("packs")).is_some());
        let docs = d.join("Documents").join("RustyHammer").join("packs");
        assert!(root_refused(&docs).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn keep_sources_decides_per_file_and_keeps_colour_when_only_companion_changes() {
        let d = tmp("keep_sources_per_file");
        let old = d.join("old");
        let dst = d.join("dst");

        // Case 1: only companion _pbr.vmt changed ($surfaceprop); colour and all map sources survive
        write_file(&old, "materials/m/wall.vtf", b"col").unwrap();
        write_file(&old, "materials/m/wall_normal.vtf", b"nor").unwrap();
        write_file(&old, "materials/m/wall_mrao.vtf", b"mrao").unwrap();
        write_file(&old, "materials/m/wall_pbr.vmt", b"\"PBR_Brush\" { \"$surfaceprop\" \"rock\" }").unwrap();
        write_file(&old, "sources/m/wall.png", b"col_src").unwrap();
        write_file(&old, "sources/m/wall.set/normal.png", b"nor_src").unwrap();
        write_file(&old, "sources/m/wall.set/roughness.png", b"rgh_src").unwrap();
        write_file(&old, "sources/m/wall.set/slots.txt", b"normal\nroughness\n").unwrap();

        write_file(&dst, "materials/m/wall.vtf", b"col").unwrap();
        write_file(&dst, "materials/m/wall_normal.vtf", b"nor").unwrap();
        write_file(&dst, "materials/m/wall_mrao.vtf", b"mrao").unwrap();
        write_file(&dst, "materials/m/wall_pbr.vmt", b"\"PBR_Brush\" { \"$surfaceprop\" \"brick\" }").unwrap();

        // Case 2: _normal.vtf changed while colour and _mrao.vtf stayed the same -> colour and metal survive, normal & roughness drop
        write_file(&old, "materials/m/tile.vtf", b"tcol").unwrap();
        write_file(&old, "materials/m/tile_normal.vtf", b"tnor1").unwrap();
        write_file(&old, "materials/m/tile_mrao.vtf", b"tmrao").unwrap();
        write_file(&old, "materials/m/tile_pbr.vmt", b"pbr").unwrap();
        write_file(&old, "sources/m/tile.png", b"tcol_src").unwrap();
        write_file(&old, "sources/m/tile.set/normal.png", b"tnor_src").unwrap();
        write_file(&old, "sources/m/tile.set/roughness.png", b"trgh_src").unwrap();
        write_file(&old, "sources/m/tile.set/metal.png", b"tmet_src").unwrap();
        write_file(&old, "sources/m/tile.set/slots.txt", b"normal\nroughness\nmetal\n").unwrap();

        write_file(&dst, "materials/m/tile.vtf", b"tcol").unwrap();
        write_file(&dst, "materials/m/tile_normal.vtf", b"tnor2").unwrap();
        write_file(&dst, "materials/m/tile_mrao.vtf", b"tmrao").unwrap();
        write_file(&dst, "materials/m/tile_pbr.vmt", b"pbr").unwrap();

        assert!(keep_sources(&old, &dst));
        assert!(dst.join("sources/m/wall.png").is_file(), "colour source survives companion surfaceprop change");
        assert!(dst.join("sources/m/wall.set/normal.png").is_file());
        assert!(dst.join("sources/m/wall.set/roughness.png").is_file());
        assert!(dst.join("sources/m/wall.set/slots.txt").is_file());

        assert!(dst.join("sources/m/tile.png").is_file(), "colour source survives _normal.vtf change");
        assert!(dst.join("sources/m/tile.set/normal.png").is_file(), "normal source picture kept");
        assert!(dst.join("sources/m/tile.set/roughness.png").is_file(), "roughness source picture kept");
        assert!(dst.join("sources/m/tile.set/metal.png").is_file(), "metal source picture kept");
        assert!(!dst.join("sources/m/tile.set/slots.txt").exists(), "slots.txt omitted so set locks");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn merge_in_roughness_change_keeps_all_source_pictures_and_locks_set() {
        use crate::content::import::{Clear, MaterialJob, Motion, TexMaps, Use, make_material, set_sources_missing};

        let d = tmp("merge_rough_lock");
        let lib = d.join("lib");
        let _guard = hold_root(lib.clone());
        let m = |changed| Manifest { name: "Набор".into(), uid: "roughset01".into(), changed, ..Default::default() };

        let s0 = stage_with(&lib, &[("materials/b/init.vmt", "I")]);
        merge_in(&s0, m(100), "Карта").unwrap();
        let dir = get("nabor").unwrap().dir;

        let col = d.join("col.png");
        let nor = d.join("nor.png");
        let rgh1 = d.join("rgh1.png");
        let rgh2 = d.join("rgh2.png");
        let hgt = d.join("hgt.png");
        image::RgbaImage::from_pixel(16, 16, image::Rgba([160, 120, 100, 255])).save(&col).unwrap();
        image::RgbaImage::from_pixel(16, 16, image::Rgba([128, 128, 255, 255])).save(&nor).unwrap();
        image::RgbaImage::from_pixel(16, 16, image::Rgba([210, 210, 210, 255])).save(&rgh1).unwrap();
        image::RgbaImage::from_pixel(16, 16, image::Rgba([40, 40, 40, 255])).save(&rgh2).unwrap();
        image::RgbaImage::from_pixel(16, 16, image::Rgba([100, 100, 100, 255])).save(&hgt).unwrap();

        let make_job = |rgh: PathBuf| MaterialJob {
            image: col.clone(),
            material: "b/rough".into(),
            usage: Use::Wall,
            second: None,
            surface: "rock".into(),
            clear: Clear::None,
            glow: false,
            relief: None,
            shiny: false,
            grain: false,
            motion: Motion::Still,
            sides: Vec::new(),
            anim: None,
            copy: None,
            set: Some(TexMaps { normal: Some(nor.clone()), roughness: Some(rgh), height: Some(hgt.clone()), ..Default::default() }),
            preserve_from: None,
        };
        make_material(&dir, &make_job(rgh1)).unwrap();
        assert!(!set_sources_missing(&dir, "b/rough"));

        let v2 = d.join("v2");
        std::fs::create_dir_all(&v2).unwrap();
        make_material(&v2, &make_job(rgh2)).unwrap();

        let stage = lib.join(format!(".adding_{}", new_uid()));
        write_file(&stage, "materials/b/rough_mrao.vtf", &std::fs::read(v2.join("materials/b/rough_mrao.vtf")).unwrap()).unwrap();
        write_file(&stage, "materials/b/rough_normal.vtf", &std::fs::read(v2.join("materials/b/rough_normal.vtf")).unwrap()).unwrap();
        let res = merge_in(&stage, m(200), "Карта").unwrap();
        assert_eq!(res.updated, 2);

        // Every source picture stays intact on disk; only slots.txt is removed so the set reports locked
        assert!(dir.join("sources/b/rough.png").is_file(), "colour source stays");
        assert!(dir.join("sources/b/rough.set/normal.png").is_file(), "normal source stays");
        assert!(dir.join("sources/b/rough.set/roughness.png").is_file(), "roughness source stays");
        assert!(dir.join("sources/b/rough.set/height.png").is_file(), "height source stays");
        assert!(!dir.join("sources/b/rough.set/slots.txt").exists(), "slots.txt removed");
        assert!(set_sources_missing(&dir, "b/rough"), "set reports locked after merge");

        drop(_guard);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn merge_in_and_keep_sources_ignore_set_folder_junction_outside_pack() {
        let d = tmp("merge_junc");
        let lib = d.join("lib");
        let outside = d.join("outside");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("slots.txt"), b"normal\nroughness\n").unwrap();
        std::fs::write(outside.join("normal.png"), b"outside_nor").unwrap();
        std::fs::write(outside.join("roughness.png"), b"outside_rgh").unwrap();

        let _guard = hold_root(lib.clone());
        let m = |changed| Manifest { name: "Джанк".into(), uid: "juncpack01".into(), changed, ..Default::default() };
        let s0 = stage_with(
            &lib,
            &[
                ("materials/b/junc.vtf", "col1"),
                ("materials/b/junc_normal.vtf", "nor1"),
                ("materials/b/junc_mrao.vtf", "mrao1"),
                ("materials/b/junc_pbr.vmt", "pbr"),
            ],
        );
        merge_in(&s0, m(100), "Карта").unwrap();
        let dir = get("dzhank").unwrap().dir;
        std::fs::create_dir_all(dir.join("sources/b")).unwrap();
        let link = dir.join("sources/b/junc.set");

        #[cfg(windows)]
        let linked = std::process::Command::new("cmd")
            .args(["/C", "mklink", "/J"])
            .arg(&link)
            .arg(&outside)
            .output()
            .is_ok_and(|o| o.status.success());
        #[cfg(unix)]
        let linked = std::os::unix::fs::symlink(&outside, &link).is_ok();
        #[cfg(not(any(windows, unix)))]
        let linked = false;
        if !linked {
            eprintln!("ignored-at-runtime: merge_in_and_keep_sources_ignore_set_folder_junction_outside_pack — could not create link at {}", link.display());
            drop(_guard);
            let _ = std::fs::remove_dir_all(&d);
            return;
        }

        let s1 = stage_with(&lib, &[("materials/b/junc_normal.vtf", "nor2"), ("materials/b/junc_mrao.vtf", "mrao2")]);
        let res = merge_in(&s1, m(200), "Карта").unwrap();
        assert_eq!(res.updated, 2);

        // Nothing inside the outside junction target was deleted or modified
        assert_eq!(std::fs::read(outside.join("slots.txt")).unwrap(), b"normal\nroughness\n");
        assert_eq!(std::fs::read(outside.join("normal.png")).unwrap(), b"outside_nor");
        assert_eq!(std::fs::read(outside.join("roughness.png")).unwrap(), b"outside_rgh");

        // keep_sources also ignores the junction and leaves the outside directory untouched
        let dst = d.join("dst");
        write_file(&dst, "materials/b/junc.vtf", b"col1").unwrap();
        write_file(&dst, "materials/b/junc_normal.vtf", b"nor3").unwrap();
        write_file(&dst, "materials/b/junc_mrao.vtf", b"mrao3").unwrap();
        write_file(&dst, "materials/b/junc_pbr.vmt", b"pbr").unwrap();
        assert!(keep_sources(&dir, &dst));
        assert_eq!(std::fs::read(outside.join("slots.txt")).unwrap(), b"normal\nroughness\n");
        assert_eq!(std::fs::read(outside.join("normal.png")).unwrap(), b"outside_nor");
        assert_eq!(std::fs::read(outside.join("roughness.png")).unwrap(), b"outside_rgh");

        #[cfg(windows)]
        let _ = std::fs::remove_dir(&link);
        #[cfg(unix)]
        let _ = std::fs::remove_file(&link);
        drop(_guard);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn mine_archive_persists_by_exact_id_keeps_files_and_refuses_foreign_packs() {
        let d = tmp("mine_archive");
        let lib = d.join("lib");
        let _guard = hold_root(lib.clone());

        // Old pack.json without `archived` deserializes cleanly.
        let legacy: Manifest = serde_json::from_str(r#"{"name":"Мои текстуры","uid":"u1"}"#).unwrap();
        assert!(legacy.archived.is_empty());

        let (mine, folder) = ensure_mine().unwrap();
        let id1 = format!("{folder}/kirpich");
        let id2 = format!("{folder}/kirpich_2");
        let loose = format!("{folder}/loose");
        write_file(&mine.dir, &format!("materials/{id1}.vmt"), b"\"LightmappedGeneric\" { \"$basetexture\" \"x\" }").unwrap();
        write_file(&mine.dir, &format!("materials/{id1}.vtf"), b"vtf1").unwrap();
        write_file(&mine.dir, &format!("materials/{id1}_normal.vtf"), b"nor1").unwrap();
        write_file(&mine.dir, &format!("materials/{id1}_pbr.vmt"), b"pbr1").unwrap();
        write_file(&mine.dir, &format!("materials/{id2}.vmt"), b"\"LightmappedGeneric\" { \"$basetexture\" \"y\" }").unwrap();
        write_file(&mine.dir, &format!("materials/{loose}.vmt"), b"\"LightmappedGeneric\" {}").unwrap();
        // Same display title for two separate exact material ids.
        set_texture(MINE, &id1, TexNote { title: "Кирпич".into(), ..Default::default() }).unwrap();
        set_texture(MINE, &id2, TexNote { title: "Кирпич".into(), ..Default::default() }).unwrap();

        // Connected peer pack and online server pack beside MINE.
        let s_peer = stage_with(&lib, &[("materials/peer/wall.vmt", "\"LightmappedGeneric\" {}")]);
        let mut peer_m = Manifest { name: "Чужой".into(), uid: "peerpack01".into(), changed: 10, ..Default::default() };
        peer_m.textures.insert("peer/wall".into(), TexNote { title: "Стена".into(), ..Default::default() });
        merge_in(&s_peer, peer_m, "Карта").unwrap();
        let srv_dir = lib.join("server-room1");
        write_file(&srv_dir, "materials/srv/wall.vmt", b"\"LightmappedGeneric\" {}").unwrap();
        let mut srv_m = Manifest { name: "Сервер".into(), uid: "srvpack01".into(), on: true, ..Default::default() };
        srv_m.textures.insert("srv/wall".into(), TexNote { title: "Стена".into(), ..Default::default() });
        save_manifest(&srv_dir, &srv_m).unwrap();
        reload();

        // Archive only id1: files remain untouched, MINE stays enabled, id2 stays visible, loose is not authored.
        assert!(set_mine_archived(&id1, true).unwrap());
        assert_eq!(std::fs::read(mine.dir.join(format!("materials/{id1}.vmt"))).unwrap(), b"\"LightmappedGeneric\" { \"$basetexture\" \"x\" }");
        assert_eq!(std::fs::read(mine.dir.join(format!("materials/{id1}.vtf"))).unwrap(), b"vtf1");
        assert_eq!(std::fs::read(mine.dir.join(format!("materials/{id1}_normal.vtf"))).unwrap(), b"nor1");
        assert_eq!(std::fs::read(mine.dir.join(format!("materials/{id1}_pbr.vmt"))).unwrap(), b"pbr1");
        assert!(get(MINE).unwrap().m.on);

        // Fresh reload simulates a new process reading pack.json from disk.
        reload();
        let cat = mine_catalog();
        assert!(cat.on);
        assert!(cat.authored.contains(&id1) && cat.authored.contains(&id2));
        assert!(!cat.authored.contains(&loose));
        assert!(cat.archived.contains(&id1));
        assert!(!cat.archived.contains(&id2));

        // Foreign, server, stock, loose, and traversal ids are refused.
        assert!(set_mine_archived("peer/wall", true).is_err());
        assert!(set_mine_archived("srv/wall", true).is_err());
        assert!(set_mine_archived("brick/stock", true).is_err());
        assert!(set_mine_archived(&loose, true).is_err());
        assert!(set_mine_archived("../evil", true).is_err());

        // Export strips local archive flags from exported pack.json.
        let z = d.join("mine.zip");
        export(MINE, &z).unwrap();
        let mut zr = Zip::open(&z).unwrap();
        let me = zr.entries.iter().find(|e| e.name == MANIFEST).unwrap().clone();
        let exported: Manifest = serde_json::from_slice(&zr.read(&me).unwrap()).unwrap();
        assert!(exported.archived.is_empty());

        // Explicit restore brings id1 back; re-saving via note_held also unarchives an archived id.
        assert!(set_mine_archived(&id1, false).unwrap());
        assert!(!mine_catalog().archived.contains(&id1));
        assert!(set_mine_archived(&id1, true).unwrap());
        assert!(mine_catalog().archived.contains(&id1));
        note_held(&mine.dir, &id1, TexNote { title: "Кирпич".into(), ..Default::default() }).unwrap();
        assert!(!mine_catalog().archived.contains(&id1));

        drop(_guard);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn delete_mine_takes_its_files_and_note_and_leaves_shared_handwritten_and_other_textures() {
        let d = tmp("mine_delete");
        let lib = d.join("lib");
        let _guard = hold_root(lib.clone());
        let (mine, folder) = ensure_mine().unwrap();
        let a = format!("{folder}/kamen");
        let b = format!("{folder}/derevo");
        let c = format!("{folder}/patched");
        let w = |rel: String, bytes: &[u8]| write_file(&mine.dir, &rel, bytes).unwrap();
        w(format!("materials/{a}.vmt"), format!("\"LightmappedGeneric\"\r\n{{\r\n\t\"$basetexture\" \"{a}\"\r\n\t\"$bumpmap\" \"{a}_normal\"\r\n\t\">=DX120\"\r\n\t{{\r\n\t\t\"$fallbackmaterial\" \"{a}_pbr\"\r\n\t}}\r\n}}\r\n").as_bytes());
        w(format!("materials/{a}.vtf"), b"a");
        w(format!("materials/{a}_normal.vtf"), b"a_nor");
        w(format!("materials/{a}_mrao.vtf"), b"a_mrao");
        w(format!("materials/{a}_b.vtf"), b"a_b");
        w(format!("materials/{a}_pbr.vmt"), b"\"PBR_Brush\"\r\n{\r\n\t\"$basetexture\" \"by/hand\"\r\n}\r\n");
        w(format!("sources/{a}.png"), b"pic");
        w(format!("sources/{a}.jpg"), b"old pic");
        w(format!("sources/{a}_b.png"), b"pic b");
        w(format!("sources/{a}.frames/001.png"), b"f1");
        w(format!("sources/{a}.set/normal.png"), b"n");
        w(format!("sources/{a}.set/slots.txt"), b"normal\n");
        // another texture of the pack takes kamen_mrao as its second picture
        w(format!("materials/{b}.vmt"), format!("\"LightmappedGeneric\"\r\n{{\r\n\t\"$basetexture\" \"{b}\"\r\n\t\"$basetexture2\" \"{a}_mrao\"\r\n}}\r\n").as_bytes());
        w(format!("materials/{b}.vtf"), b"b");
        w(format!("sources/{b}.png"), b"pic of b");
        set_texture(MINE, &a, TexNote { title: "Камень".into(), ..Default::default() }).unwrap();
        set_texture(MINE, &b, TexNote { title: "Дерево".into(), ..Default::default() }).unwrap();
        assert!(set_mine_archived(&a, true).unwrap());

        assert!(delete_mine("skybox/mytex_x_nebo").is_err());
        assert!(delete_mine("../evil").is_err());
        assert!(delete_mine(&format!("{folder}/nothing")).is_err());

        let removed = delete_mine(&a).unwrap();
        for gone in [format!("materials/{a}.vmt"), format!("materials/{a}.vtf"), format!("materials/{a}_normal.vtf"), format!("materials/{a}_b.vtf"), format!("sources/{a}.png"), format!("sources/{a}.jpg"), format!("sources/{a}_b.png"), format!("sources/{a}.frames/001.png"), format!("sources/{a}.set/normal.png"), format!("sources/{a}.set/slots.txt")] {
            assert!(!mine.dir.join(&gone).exists(), "{gone} stays");
            assert!(removed.contains(&gone), "{gone} not reported: {removed:?}");
        }
        assert!(!mine.dir.join(format!("sources/{a}.frames")).exists() && !mine.dir.join(format!("sources/{a}.set")).exists());
        assert_eq!(std::fs::read(mine.dir.join(format!("materials/{a}_mrao.vtf"))).unwrap(), b"a_mrao", "named by another texture");
        assert!(mine.dir.join(format!("materials/{a}_pbr.vmt")).is_file(), "a hand-written companion is not ours to delete");
        assert_eq!(std::fs::read(mine.dir.join(format!("materials/{b}.vtf"))).unwrap(), b"b");
        assert_eq!(std::fs::read(mine.dir.join(format!("sources/{b}.png"))).unwrap(), b"pic of b");
        assert!(mine.dir.join(format!("materials/{b}.vmt")).is_file());
        assert!(!mine.dir.join(".delete").exists());

        reload();
        let p = get(MINE).unwrap();
        assert!(!p.m.textures.contains_key(&a) && p.m.textures.contains_key(&b));
        assert!(p.m.archived.is_empty());
        let cat = mine_catalog();
        assert!(!cat.authored.contains(&a) && cat.authored.contains(&b));
        assert!(delete_mine(&a).is_err(), "gone already");

        // a texture another one is built on stays whole
        w(format!("materials/{c}.vmt"), format!("\"patch\"\r\n{{\r\n\t\"include\" \"materials/{b}.vmt\"\r\n\t\"insert\"\r\n\t{{\r\n\t\t\"$surfaceprop\" \"wood\"\r\n\t}}\r\n}}\r\n").as_bytes());
        assert!(delete_mine(&b).is_err());
        assert!(mine.dir.join(format!("materials/{b}.vmt")).is_file() && mine.dir.join(format!("materials/{b}.vtf")).is_file());

        drop(_guard);
        let _ = std::fs::remove_dir_all(&d);
    }
}
