//! «Наборы»: packs of models, materials and sounds the editor keeps itself, outside the game and the maps. One
//! folder per pack holds its files at their game paths and `pack.json`. Maps use them by game path; the build
//! gives enabled packs to the compilers and packs the files a map uses into its BSP. A map remembers which packs
//! it used in a file beside it (`<map>.packs.json`), never in the VMF.

use std::collections::BTreeMap;
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, RwLock};

use serde::{Deserialize, Serialize};

use crate::vfs::normalize;

pub const MANIFEST: &str = "pack.json";
/// Folder of «Мои текстуры»: pictures made into materials land here.
pub const MINE: &str = "my_textures";
pub const MINE_NAME: &str = "Мои текстуры";
const TOPS: [&str; 3] = ["materials", "models", "sound"];

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct TexNote {
    #[serde(default)]
    pub title: String,
    /// The picture is stretched once over a whole face when it is put on one.
    #[serde(default)]
    pub fit: bool,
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
    /// Material (under materials/, no extension) → its title and how it lies on a face.
    #[serde(default)]
    pub textures: BTreeMap<String, TexNote>,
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
    packs.sort_by(|a, b| (a.id != MINE).cmp(&(b.id != MINE)).then_with(|| a.m.name.to_lowercase().cmp(&b.m.name.to_lowercase())));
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
    packs().into_iter().filter(|p| p.m.on).map(|p| (p.id, p.m.name, p.dir)).collect()
}

/// How a material made from a picture lies on a face, when a pack says so.
pub fn note_of(material: &str) -> Option<TexNote> {
    // asked for every tile of the material browser: no copy of the packs
    ensure_loaded();
    let m = normalize(material);
    CACHE.read().unwrap().packs.iter().filter(|p| p.m.on).find_map(|p| p.m.textures.get(&m).cloned())
}

fn save_manifest(dir: &Path, m: &Manifest) -> Result<(), String> {
    let t = serde_json::to_string_pretty(m).map_err(|e| e.to_string())? + "\n";
    std::fs::write(dir.join(MANIFEST), t).map_err(|e| format!("{}: {e}", dir.display()))
}

fn edit(id: &str, f: impl FnOnce(&mut Manifest)) -> Result<Pack, String> {
    let mut p = get(id).ok_or("такого набора нет")?;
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
    std::fs::remove_dir_all(&p.dir).map_err(|e| format!("{}: {e}", p.dir.display()))?;
    reload();
    Ok(())
}

pub fn set_texture(id: &str, material: &str, note: TexNote) -> Result<(), String> {
    edit(id, |m| {
        m.textures.insert(normalize(material), note);
    })?;
    Ok(())
}

fn new_uid() -> String {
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
            std::fs::create_dir_all(dir.join("materials")).map_err(|e| format!("{}: {e}", dir.display()))?;
            let m = Manifest { name: MINE_NAME.into(), uid: new_uid(), source: "картинки, сделанные текстурами".into(), added: now(), on: true, ..Default::default() };
            save_manifest(&dir, &m)?;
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
    m.models = files.iter().filter(|(r, _)| r.starts_with("models/") && r.ends_with(".mdl")).count();
    m.materials = files.iter().filter(|(r, _)| r.starts_with("materials/") && r.ends_with(".vmt")).count();
    m.sounds = files.iter().filter(|(r, _)| r.starts_with("sound/")).count();
    m.bytes = files.iter().map(|(_, p)| std::fs::metadata(p).map(|x| x.len()).unwrap_or(0)).sum();
}

/// A pack's content files: game path, file.
pub fn files_of(dir: &Path) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    fn walk(d: &Path, prefix: &str, out: &mut Vec<(String, PathBuf)>) {
        let Ok(rd) = std::fs::read_dir(d) else { return };
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_ascii_lowercase();
            let rel = if prefix.is_empty() { name.clone() } else { format!("{prefix}/{name}") };
            match e.file_type() {
                Ok(t) if t.is_dir() => walk(&e.path(), &rel, out),
                Ok(_) if !prefix.is_empty() => out.push((rel, e.path())),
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
fn content_rel(path: &str) -> Option<String> {
    let n = normalize(path);
    let parts: Vec<&str> = n.split('/').filter(|s| !s.is_empty()).collect();
    if parts.iter().any(|p| *p == ".." || p.contains(':')) {
        return None;
    }
    let k = parts.iter().position(|p| TOPS.contains(p))?;
    (k + 1 < parts.len()).then(|| parts[k..].join("/"))
}

fn write_file(dir: &Path, rel: &str, bytes: &[u8]) -> Result<(), String> {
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
    for (name, at, len) in files {
        let Some(rel) = content_rel(&name) else { continue };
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
    let existing = packs();
    let mut m = got.carried.clone().unwrap_or_default();
    if m.uid.is_empty() {
        m.uid = new_uid();
    }
    if m.name.trim().is_empty() {
        m.name = got.name.clone();
    }
    m.source = got.source.clone();
    m.added = now();
    count_into(&mut m, &files);
    let same = existing.iter().find(|p| p.m.uid == m.uid).cloned();
    // someone else's «Мои текстуры» is a pack like any other, named after its file
    if same.is_none() && m.name == MINE_NAME {
        m.name = format!("{MINE_NAME} — {}", stem(src));
    }
    let (id, replaced) = match &same {
        Some(p) => {
            m.on = p.m.on;
            if p.id == MINE {
                // one's own textures come back from a teammate: keep notes of both
                for (k, v) in &p.m.textures {
                    m.textures.entry(k.clone()).or_insert_with(|| v.clone());
                }
                m.name = p.m.name.clone();
            }
            (p.id.clone(), true)
        }
        None => {
            m.on = true;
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
        if replaced {
            let old = root.join(format!(".old_{}", new_uid()));
            std::fs::rename(&dst, &old).map_err(|e| format!("{}: {e}", dst.display()))?;
            if let Err(e) = std::fs::rename(&stage, &dst) {
                let _ = std::fs::rename(&old, &dst);
                return Err(format!("{}: {e}", dst.display()));
            }
            let _ = std::fs::remove_dir_all(&old);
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

/// One file with the whole pack and its pack.json, for «Добавить набор…» on another computer.
pub fn export(id: &str, dest: &Path) -> Result<u64, String> {
    let p = get(id).ok_or("такого набора нет")?;
    let mut files = files_of(&p.dir);
    let mut m = p.m.clone();
    m.on = true;
    let manifest = serde_json::to_vec_pretty(&m).map_err(|e| e.to_string())?;
    files.retain(|(r, _)| r != MANIFEST);
    write_zip(dest, &manifest, &files)
}

// ------------------------------------------------------------------------------------------ zip

const ZIP_ENTRY_MAX: u64 = 512 << 20;

#[derive(Clone, Debug)]
struct ZipEntry {
    name: String,
    method: u16,
    csize: u64,
    size: u64,
    local: u64,
    crc: u32,
}

struct Zip {
    f: std::fs::File,
    len: u64,
    entries: Vec<ZipEntry>,
}

fn u16_at(b: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([b[at], b[at + 1]])
}

fn u32_at(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([b[at], b[at + 1], b[at + 2], b[at + 3]])
}

impl Zip {
    fn open(p: &Path) -> Result<Zip, String> {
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
        Ok(Zip { f, len, entries })
    }

    fn read(&mut self, e: &ZipEntry) -> Result<Vec<u8>, String> {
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
        if self.off + body.len() as u64 > u32::MAX as u64 - 1 || data.len() as u64 > u32::MAX as u64 - 1 {
            return Err("набор больше 4 ГБ — одним файлом его не выгрузить".into());
        }
        let nb = name.as_bytes();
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

fn write_zip(dest: &Path, manifest: &[u8], files: &[(String, PathBuf)]) -> Result<u64, String> {
    let tmp = dest.with_extension("zip.part");
    let file = std::fs::File::create(&tmp).map_err(|e| format!("{}: {e}", tmp.display()))?;
    let mut z = ZipOut { out: BufWriter::new(file), central: Vec::new(), off: 0, n: 0 };
    let res = (|| -> Result<(), String> {
        z.put(MANIFEST, manifest)?;
        for (rel, p) in files {
            let data = std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))?;
            z.put(rel, &data)?;
        }
        if z.n > 0xfffe {
            return Err("в наборе больше 65 534 файлов — одним файлом его не выгрузить".into());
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
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rh_lib_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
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
        write_zip(&z, b"{\"name\": \"x\"}", &[("materials/x/a.vmt".into(), a.clone()), ("sound/x/b.wav".into(), b.clone())]).unwrap();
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
    fn library_not_in_game_folders() {
        let d = tmp("root");
        let game = d.join("steamapps").join("common").join("GarrysMod").join("garrysmod");
        std::fs::create_dir_all(&game).unwrap();
        assert!(root_refused(&game.join("packs")).is_some());
        let docs = d.join("Documents").join("RustyHammer").join("packs");
        assert!(root_refused(&docs).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }
}
