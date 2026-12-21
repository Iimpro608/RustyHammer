//! Content lookup over the map's mount roots, the Garry's Mod game dir and its VPKs.
//!
//! Search order follows the map generator's resolver (gen/content.py, build_hammer/tools/hcommon.py):
//! every root of hammer_game/cfg/mount.cfg in file order, then garrysmod/ and garrysmod/addons/*
//! loose files, then garrysmod/*_dir.vpk and sourceengine/*_dir.vpk. The first hit wins.
//! Only `materials/`, `models/`, `sound/` and `scripts/` are indexed; keys are lowercase with forward slashes.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use rayon::prelude::*;

pub enum Src {
    Loose(PathBuf),
    Vpk(u32),
    /// Pack, offset of the file's bytes, length.
    Gma(u32, u64, u64),
}

/// One place content comes from.
#[derive(Clone, Debug, PartialEq)]
pub enum Source {
    Folder(PathBuf),
    /// A `*_dir.vpk`.
    Vpk(PathBuf),
    /// A Garry's Mod addon package.
    Gma(PathBuf),
}

impl Source {
    pub fn path(&self) -> &Path {
        match self {
            Source::Folder(p) | Source::Vpk(p) | Source::Gma(p) => p,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Origin {
    Base,
    Own { from: String, bytes: u64 },
}

pub struct Vfs {
    map: HashMap<String, Src>,
    vpks: Vec<source_vpk::Vpk>,
    /// Beside `vpks`: the VPK ships with Garry's Mod itself (see [`stock_vpk`]).
    stock: Vec<bool>,
    pub roots: Vec<PathBuf>,
    pub vpk_paths: Vec<PathBuf>,
    pub gma_paths: Vec<PathBuf>,
    /// Each mounted package's own title, beside `gma_paths`.
    pub gma_titles: Vec<String>,
    pub missing_roots: Vec<PathBuf>,
    /// The project's own content folder: looked at before everything else and rescanned after an import,
    /// so a new file shows up without reading the whole game again.
    project: std::sync::RwLock<Overlay>,
    /// Folders the editor reads although the map's project does not name them (the launch mount.cfg): players
    /// are not known to have them, so their files count as a package's.
    borrowed: std::sync::RwLock<Vec<PathBuf>>,
    /// Enabled packs of the editor's library, after the project folder and before everything else.
    library: std::sync::RwLock<Vec<LibPack>>,
}

struct LibPack {
    id: String,
    title: String,
    files: HashMap<String, PathBuf>,
}

#[derive(Default)]
struct Overlay {
    root: Option<PathBuf>,
    files: HashMap<String, PathBuf>,
}

/// Top-level content folders that are indexed.
const INDEXED: [&str; 5] = ["materials", "models", "sound", "scripts", "particles"];

fn indexed(n: &str) -> bool {
    INDEXED.iter().any(|d| n.len() > d.len() && n.starts_with(d) && n.as_bytes()[d.len()] == b'/') && safe_rel(n)
}

/// A name that, joined to a folder, stays in it on Windows: plain parts split by `/`, none of them `.`/`..`, no
/// root, drive or stream (`:`), no device name such as `nul.mdl` or `COM1`, no trailing dot or space. Names in a
/// workshop package are the author's and get written to disk.
pub fn safe_rel(n: &str) -> bool {
    !n.is_empty() && n.split('/').all(safe_part)
}

fn safe_part(p: &str) -> bool {
    const DEVICES: [&str; 6] = ["con", "prn", "aux", "nul", "conin$", "conout$"];
    if p.is_empty() || p == "." || p == ".." || p.ends_with(['.', ' ']) {
        return false;
    }
    if p.chars().any(|c| c < ' ' || "<>:\"\\|?*".contains(c)) {
        return false;
    }
    let stem = p.split('.').next().unwrap_or("").trim_end().to_ascii_lowercase();
    let numbered = (stem.starts_with("com") || stem.starts_with("lpt")) && stem.chars().count() == 4 && stem.chars().nth(3).is_some_and(|c| c.is_ascii_digit() || "¹²³".contains(c));
    !DEVICES.contains(&stem.as_str()) && !numbered
}

/// A VPK every Garry's Mod player has: the game's own two in garrysmod/, or one in sourceengine/ beside it. VPKs of
/// other games the project mounts (Counter-Strike: Source and the like) are not: they are bought apart, and a game
/// mounted here may be missing at a friend's.
pub fn stock_vpk(p: &Path) -> bool {
    let low = |s: Option<&std::ffi::OsStr>| s.map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let (dir, name) = (low(p.parent().and_then(|d| d.file_name())), low(p.file_name()));
    let beside_game = p.parent().and_then(|d| d.parent()).is_some_and(|g| g.join("garrysmod").join("gameinfo.txt").is_file());
    match dir.as_str() {
        "garrysmod" => ["garrysmod_dir.vpk", "fallbacks_dir.vpk"].contains(&name.as_str()),
        "sourceengine" => beside_game,
        _ => false,
    }
}

/// What the game itself shows: garrysmod/, its addon folders, then the game's and sourceengine's VPKs.
pub fn game_sources(gmod: &Path) -> Vec<Source> {
    let game = gmod.join("garrysmod");
    let mut out = Vec::new();
    if game.is_dir() {
        out.push(Source::Folder(game.clone()));
        if let Ok(rd) = std::fs::read_dir(game.join("addons")) {
            let mut addons: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
            addons.sort();
            out.extend(addons.into_iter().map(Source::Folder));
        }
        out.extend(workshop_packages(gmod).into_iter().map(Source::Gma));
    }
    for dir in [game, gmod.join("sourceengine")] {
        if let Ok(rd) = std::fs::read_dir(&dir) {
            let mut v: Vec<PathBuf> = rd
                .flatten()
                .map(|e| e.path())
                .filter(|p| p.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase().ends_with("_dir.vpk")).unwrap_or(false))
                .collect();
            v.sort();
            out.extend(v.into_iter().map(Source::Vpk));
        }
    }
    out
}

/// Addon packages the game mounts by itself: garrysmod/addons/*.gma, the workshop cache, and Steam's
/// workshop/content/4000/<id>/*.gma beside the game's steamapps/common folder.
pub fn workshop_packages(gmod: &Path) -> Vec<PathBuf> {
    let game = gmod.join("garrysmod");
    let mut dirs = vec![game.join("addons"), game.join("cache").join("workshop")];
    if let Some(steamapps) = gmod.parent().and_then(|c| c.parent()) {
        if let Ok(rd) = std::fs::read_dir(steamapps.join("workshop").join("content").join("4000")) {
            dirs.extend(rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()));
        }
    }
    let mut out = Vec::new();
    for d in dirs {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        let mut v: Vec<PathBuf> = rd.flatten().map(|e| e.path()).filter(|p| p.is_file() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("gma"))).collect();
        v.sort();
        out.extend(v);
    }
    out
}

/// An addons folder as GMod mounts it: each unpacked addon folder, then each .gma, by name.
pub fn addons_sources(dir: &Path) -> Vec<Source> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut v: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    v.sort();
    let mut out: Vec<Source> = v.iter().filter(|p| p.is_dir()).cloned().map(Source::Folder).collect();
    out.extend(v.into_iter().filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("gma"))).map(Source::Gma));
    out
}

/// Files of a .gma: name, offset of its bytes in the package, length.
/// Layout: "GMAD", version, steam id, time, [required content…], name, description, author, addon version,
/// then entries (number, name, size, crc) until number 0, then the files back to back.
pub fn gma_index(path: &Path) -> Result<Vec<(String, u64, u64)>, String> {
    gma_header(path).map(|(_, files)| files)
}

/// The addon's title and its files. Only the header is read: workshop packages run to gigabytes.
pub fn gma_header(path: &Path) -> Result<(String, Vec<(String, u64, u64)>), String> {
    use std::io::{BufRead, BufReader, Read};
    let f = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let total = f.metadata().map_err(|e| e.to_string())?.len();
    let mut r = BufReader::with_capacity(1 << 16, f);
    let mut at = 0u64;
    let take = |r: &mut BufReader<std::fs::File>, at: &mut u64, n: usize| -> Result<Vec<u8>, String> {
        let mut b = vec![0; n];
        r.read_exact(&mut b).map_err(|_| "файл обрывается".to_string())?;
        *at += n as u64;
        Ok(b)
    };
    let cstr = |r: &mut BufReader<std::fs::File>, at: &mut u64| -> Result<String, String> {
        let mut b = Vec::new();
        r.read_until(0, &mut b).map_err(|e| e.to_string())?;
        if b.pop() != Some(0) {
            return Err("файл обрывается".into());
        }
        *at += b.len() as u64 + 1;
        Ok(String::from_utf8_lossy(&b).into_owned())
    };
    if take(&mut r, &mut at, 4)? != b"GMAD" {
        return Err("это не пакет GMA".into());
    }
    let version = take(&mut r, &mut at, 1)?[0];
    take(&mut r, &mut at, 16)?;
    if version > 1 {
        while !cstr(&mut r, &mut at)?.is_empty() {}
    }
    let title = cstr(&mut r, &mut at)?;
    for _ in 0..2 {
        cstr(&mut r, &mut at)?;
    }
    take(&mut r, &mut at, 4)?;
    let mut files = Vec::new();
    loop {
        let n = u32::from_le_bytes(take(&mut r, &mut at, 4)?.try_into().unwrap());
        if n == 0 {
            break;
        }
        let name = cstr(&mut r, &mut at)?;
        let size = i64::from_le_bytes(take(&mut r, &mut at, 8)?.try_into().unwrap()).max(0) as u64;
        take(&mut r, &mut at, 4)?;
        files.push((name, size));
    }
    let mut off = at;
    let mut out = Vec::with_capacity(files.len());
    for (name, size) in files {
        out.push((name, off, size));
        off += size;
    }
    if off > total {
        return Err("файл обрывается".into());
    }
    Ok((title, out))
}

pub fn normalize(p: &str) -> String {
    let mut s = p.replace('\\', "/").to_ascii_lowercase();
    while s.contains("//") {
        s = s.replace("//", "/");
    }
    s.trim_start_matches('/').to_string()
}

pub fn read_mount_cfg(path: &Path) -> Vec<PathBuf> {
    let Ok(txt) = std::fs::read_to_string(path) else { return Vec::new() };
    let nodes = crate::kv::parse(&txt);
    let mut out = Vec::new();
    for n in &nodes {
        for c in n.children() {
            if let Some(v) = c.str() {
                out.push(PathBuf::from(v));
            }
        }
    }
    out
}

fn walk(dir: &Path, prefix: &str, out: &mut Vec<(String, PathBuf)>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_ascii_lowercase();
        let rel = format!("{prefix}/{name}");
        match e.file_type() {
            Ok(t) if t.is_dir() => walk(&e.path(), &rel, out),
            Ok(_) => out.push((rel, e.path())),
            Err(_) => {}
        }
    }
}

fn index_root(root: &Path) -> Vec<(String, PathBuf)> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(root) else { return out };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_ascii_lowercase();
        if INDEXED.contains(&name.as_str()) && e.path().is_dir() {
            walk(&e.path(), &name, &mut out);
        }
    }
    out
}

impl Vfs {
    pub fn new(mount_roots: &[PathBuf], gmod: &Path) -> Self {
        let mut sources: Vec<Source> = mount_roots.iter().cloned().map(Source::Folder).collect();
        sources.extend(game_sources(gmod));
        Self::build(&sources)
    }

    /// Content in this order; for one path the first source that has it wins.
    pub fn build(sources: &[Source]) -> Self {
        let mut roots: Vec<PathBuf> = Vec::new();
        let mut missing_roots = Vec::new();
        let mut vpk_paths = Vec::new();
        let mut gma_paths = Vec::new();
        for s in sources {
            let p = s.path();
            let ok = match s {
                Source::Folder(_) => p.is_dir(),
                Source::Vpk(_) | Source::Gma(_) => p.is_file(),
            };
            if !ok {
                missing_roots.push(p.to_path_buf());
                continue;
            }
            match s {
                Source::Folder(p) => roots.push(p.clone()),
                Source::Vpk(p) => vpk_paths.push(p.clone()),
                Source::Gma(p) => gma_paths.push(p.clone()),
            }
        }
        let folders: Vec<Vec<(String, PathBuf)>> = roots.par_iter().map(|r| index_root(r)).collect();
        let vpks_opened: Vec<Option<source_vpk::Vpk>> = vpk_paths.par_iter().map(|p| source_vpk::Vpk::open(p).ok()).collect();
        let t = std::time::Instant::now();
        let gmas_read: Vec<Option<(String, Vec<(String, u64, u64)>)>> = gma_paths.par_iter().map(|p| gma_header(p).ok()).collect();
        if !gma_paths.is_empty() {
            crate::wlog!("пакеты GMA: {} заголовков за {:.2} с", gma_paths.len(), t.elapsed().as_secs_f32());
        }
        let (mut folders, mut vpks_opened, mut gmas_read) = (folders.into_iter(), vpks_opened.into_iter(), gmas_read.into_iter());

        let mut map: HashMap<String, Src> = HashMap::new();
        let mut vpks = Vec::new();
        let mut stock = Vec::new();
        let mut kept_vpks = Vec::new();
        let mut gmas = Vec::new();
        let mut gma_titles = Vec::new();
        let (mut vi, mut gi) = (0, 0);
        for s in sources {
            match s {
                Source::Folder(p) if roots.contains(p) => {
                    for (rel, f) in folders.next().unwrap_or_default() {
                        map.entry(rel).or_insert(Src::Loose(f));
                    }
                }
                Source::Vpk(p) if vpk_paths.get(vi) == Some(p) => {
                    vi += 1;
                    let Some(v) = vpks_opened.next().flatten() else { continue };
                    let idx = vpks.len() as u32;
                    for (name, _) in v.entries() {
                        let n = normalize(name);
                        if indexed(&n) {
                            map.entry(n).or_insert(Src::Vpk(idx));
                        }
                    }
                    vpks.push(v);
                    stock.push(stock_vpk(p));
                    kept_vpks.push(p.clone());
                }
                Source::Gma(p) if gma_paths.get(gi) == Some(p) => {
                    gi += 1;
                    let Some((title, files)) = gmas_read.next().flatten() else { continue };
                    let idx = gmas.len() as u32;
                    for (name, at, len) in files {
                        let n = normalize(&name);
                        if indexed(&n) {
                            map.entry(n).or_insert(Src::Gma(idx, at, len));
                        }
                    }
                    gmas.push(p.clone());
                    gma_titles.push(title);
                }
                _ => {}
            }
        }
        Self { map, vpks, stock, roots, vpk_paths: kept_vpks, gma_paths: gmas, gma_titles, missing_roots, project: Default::default(), borrowed: Default::default(), library: Default::default() }
    }

    pub fn set_borrowed(&self, roots: Vec<PathBuf>) {
        *self.borrowed.write().unwrap() = roots;
    }

    /// Puts the project's content folder in front (or takes it away) and reads what is in it now.
    pub fn set_project(&self, root: Option<PathBuf>) {
        let files = root.as_deref().map(index_root).unwrap_or_default().into_iter().collect();
        *self.project.write().unwrap() = Overlay { root, files };
    }

    /// Reads the project's content folder again after files were added or removed.
    pub fn rescan_project(&self) {
        let root = self.project.read().unwrap().root.clone();
        self.set_project(root);
    }

    /// Every path under a folder (`particles/`), from the project, the library and everything mounted.
    pub fn files_under(&self, prefix: &str) -> Vec<String> {
        let p = normalize(prefix);
        let mut v: Vec<String> = self.project.read().unwrap().files.keys().filter(|k| k.starts_with(&p)).cloned().collect();
        for l in self.library.read().unwrap().iter() {
            v.extend(l.files.keys().filter(|k| k.starts_with(&p)).cloned());
        }
        v.extend(self.map.keys().filter(|k| k.starts_with(&p)).cloned());
        v.sort();
        v.dedup();
        v
    }

    /// The library's enabled packs (id, name, folder), read now.
    pub fn set_library(&self, packs: Vec<(String, String, PathBuf)>) {
        let v: Vec<LibPack> = packs.into_iter().map(|(id, title, root)| LibPack { id, title, files: index_root(&root).into_iter().collect() }).collect();
        *self.library.write().unwrap() = v;
    }

    fn lib_file(&self, key: &str) -> Option<PathBuf> {
        self.library.read().unwrap().iter().find_map(|p| p.files.get(key).cloned())
    }

    /// The file is read from a pack of the library (and not from the project folder).
    pub fn is_library(&self, rel: &str) -> bool {
        let key = normalize(rel);
        !self.project.read().unwrap().files.contains_key(&key) && self.lib_file(&key).is_some()
    }

    /// The library pack a file is read from: its folder name and its name.
    pub fn library_pack(&self, rel: &str) -> Option<(String, String)> {
        let key = normalize(rel);
        if self.project.read().unwrap().files.contains_key(&key) {
            return None;
        }
        self.library.read().unwrap().iter().find(|p| p.files.contains_key(&key)).map(|p| (p.id.clone(), p.title.clone()))
    }

    /// Model files of the library's packs, with the pack's folder name and name.
    /// Game paths of the enabled library packs' files that end with `ext` (".vmt").
    pub fn library_files(&self, ext: &str) -> Vec<String> {
        let mut v: Vec<String> = self.library.read().unwrap().iter().flat_map(|p| p.files.keys().filter(|k| k.ends_with(ext)).cloned().collect::<Vec<_>>()).collect();
        v.sort();
        v.dedup();
        v
    }

    pub fn library_models(&self) -> Vec<(String, String, String)> {
        let mut seen = std::collections::HashSet::new();
        let mut out = Vec::new();
        for p in self.library.read().unwrap().iter() {
            for k in p.files.keys().filter(|k| k.starts_with("models/") && k.ends_with(".mdl")) {
                if seen.insert(k.clone()) {
                    out.push((k.clone(), p.id.clone(), p.title.clone()));
                }
            }
        }
        out.sort();
        out
    }

    /// The loose file on disk a path is read from, when it is one of the project's or the library's.
    pub fn own_file(&self, rel: &str) -> Option<PathBuf> {
        let key = normalize(rel);
        self.project.read().unwrap().files.get(&key).cloned().or_else(|| self.lib_file(&key))
    }

    pub fn project_root(&self) -> Option<PathBuf> {
        self.project.read().unwrap().root.clone()
    }

    /// The file comes from the project's own folder.
    pub fn is_project(&self, rel: &str) -> bool {
        self.project.read().unwrap().files.contains_key(&normalize(rel))
    }

    /// Files of the project's own folder: path inside the game, file on disk.
    pub fn project_files(&self) -> Vec<(String, PathBuf)> {
        let mut v: Vec<(String, PathBuf)> = self.project.read().unwrap().files.iter().map(|(k, p)| (k.clone(), p.clone())).collect();
        v.sort();
        v
    }

    /// The same path in the game's own content, ignoring the project folder.
    pub fn game_has(&self, rel: &str) -> bool {
        self.map.contains_key(&normalize(rel))
    }

    pub fn file_count(&self) -> usize {
        self.map.len()
    }

    pub fn exists(&self, rel: &str) -> bool {
        let key = normalize(rel);
        self.project.read().unwrap().files.contains_key(&key) || self.lib_file(&key).is_some() || self.map.contains_key(&key) || crate::tone::virtual_exists(self, &key)
    }

    /// Like [`Vfs::exists`], skipping the project's own folder (reads library packs and game content only).
    pub fn exists_without_project(&self, rel: &str) -> bool {
        let key = normalize(rel);
        self.lib_file(&key).is_some() || self.map.contains_key(&key) || crate::tone::virtual_exists(self, &key)
    }

    pub fn read(&self, rel: &str) -> Option<Vec<u8>> {
        let key = normalize(rel);
        if let Some(p) = self.project.read().unwrap().files.get(&key) {
            if let Ok(b) = std::fs::read(p) {
                return Some(b);
            }
        }
        self.read_non_project(&key)
    }

    /// Like [`Vfs::read`], skipping the project's own folder (reads library packs and game content only).
    pub fn read_without_project(&self, rel: &str) -> Option<Vec<u8>> {
        self.read_non_project(&normalize(rel))
    }

    fn read_non_project(&self, key: &str) -> Option<Vec<u8>> {
        if let Some(p) = self.lib_file(key) {
            if let Ok(b) = std::fs::read(p) {
                return Some(b);
            }
        }
        // a recoloured variant no folder has yet is made from its original
        let Some(src) = self.map.get(key) else { return crate::tone::virtual_read(self, key) };
        match src {
            Src::Loose(p) => std::fs::read(p).ok(),
            Src::Vpk(i) => self.vpks[*i as usize].read(key).ok(),
            Src::Gma(i, at, len) => {
                use std::io::{Read, Seek, SeekFrom};
                let mut f = std::fs::File::open(&self.gma_paths[*i as usize]).ok()?;
                f.seek(SeekFrom::Start(*at)).ok()?;
                let mut buf = vec![0; *len as usize];
                f.read_exact(&mut buf).ok()?;
                Some(buf)
            }
        }
    }

    /// The game's own copy of a file, past any addon that shadows it.
    pub fn read_stock(&self, rel: &str) -> Option<Vec<u8>> {
        let key = normalize(rel);
        self.vpks.iter().zip(&self.stock).filter(|(_, s)| **s).find_map(|(v, _)| v.contains(&key).then(|| v.read(&key).ok()).flatten())
    }

    /// Indexed files whose path starts with `prefix` (lowercase, forward slashes).
    pub fn list(&self, prefix: &str) -> Vec<String> {
        let mut v: Vec<String> = self.map.keys().filter(|k| k.starts_with(prefix)).cloned().collect();
        let own: Vec<String> = self.project.read().unwrap().files.keys().filter(|k| k.starts_with(prefix) && !self.map.contains_key(*k)).cloned().collect();
        v.extend(own);
        for p in self.library.read().unwrap().iter() {
            v.extend(p.files.keys().filter(|k| k.starts_with(prefix) && !self.map.contains_key(*k)).cloned());
        }
        v.sort();
        v.dedup();
        v
    }

    /// Models that come from installed addons (unpacked folders in garrysmod/addons and .gma packages), with the
    /// addon's name. The base game's VPKs and the project's mount roots are not counted.
    pub fn addon_models(&self) -> Vec<(String, String)> {
        let mut v: Vec<(String, String)> = self
            .map
            .iter()
            .filter(|(k, _)| k.starts_with("models/") && k.ends_with(".mdl"))
            .filter_map(|(k, s)| {
                let from = match s {
                    Src::Gma(i, ..) => self.gma_titles.get(*i as usize).cloned().filter(|t| !t.trim().is_empty()).unwrap_or_else(|| self.gma_paths[*i as usize].file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()),
                    Src::Loose(p) => {
                        let s = p.to_string_lossy().replace('\\', "/");
                        let at = s.to_ascii_lowercase().find("/garrysmod/addons/")?;
                        s[at + 18..].split('/').next().unwrap_or_default().to_string()
                    }
                    Src::Vpk(_) => return None,
                };
                Some((k.clone(), from))
            })
            .collect();
        v.sort();
        v
    }

    /// The file is read from a package the compilers cannot open: an addon .gma, or a VPK of another game that only
    /// the editor mounts. They are given loose folders and the game's own VPKs, nothing else.
    pub fn in_package(&self, rel: &str) -> bool {
        let key = normalize(rel);
        if self.project.read().unwrap().files.contains_key(&key) || self.lib_file(&key).is_some() {
            return false;
        }
        match self.map.get(&key) {
            Some(Src::Gma(..)) => true,
            Some(Src::Vpk(i)) => !self.stock[*i as usize],
            _ => false,
        }
    }

    /// The title of the package a file is read from (an addon .gma or a borrowed folder), and the file's size.
    pub fn package_of(&self, rel: &str) -> Option<(String, u64)> {
        let key = normalize(rel);
        if self.project.read().unwrap().files.contains_key(&key) || self.lib_file(&key).is_some() {
            return None;
        }
        match self.map.get(&key)? {
            Src::Gma(i, _, len) => {
                let t = self.gma_titles.get(*i as usize).cloned().filter(|t| !t.trim().is_empty());
                Some((t.unwrap_or_else(|| self.gma_paths[*i as usize].file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()), *len))
            }
            Src::Loose(p) => {
                let b = self.borrowed.read().unwrap();
                let root = b.iter().find(|r| p.starts_with(r))?;
                let title = root.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                Some((title, std::fs::metadata(p).map(|m| m.len()).unwrap_or(0)))
            }
            Src::Vpk(_) => None,
        }
    }

    /// Where a player gets the file from: `Base` for Garry's Mod's own VPKs (every player has them), else the place
    /// it is read from here — the project, an addon, a folder, another game's VPK — with its size. None when it
    /// is nowhere.
    pub fn source_of(&self, rel: &str) -> Option<Origin> {
        let key = normalize(rel);
        if let Some(p) = self.project.read().unwrap().files.get(&key) {
            return Some(Origin::Own { from: "проект".into(), bytes: std::fs::metadata(p).map(|m| m.len()).unwrap_or(0) });
        }
        // a library file is what the editor reads and the build packs, even over a game file of the same path
        if let Some((_, title)) = self.library_pack(&key) {
            let bytes = self.lib_file(&key).and_then(|p| std::fs::metadata(p).ok()).map(|m| m.len()).unwrap_or(0);
            return Some(Origin::Own { from: format!("набор «{title}»"), bytes });
        }
        // an addon here may shadow a game file; the player still has the game's own, and a map that packed the
        // addon's copy would put it over the game's for everyone on the server
        if self.vpks.iter().zip(&self.stock).any(|(v, s)| *s && v.contains(&key)) {
            return Some(Origin::Base);
        }
        Some(match self.map.get(&key)? {
            Src::Vpk(i) if self.stock[*i as usize] => Origin::Base,
            Src::Vpk(i) => {
                let p = &self.vpk_paths[*i as usize];
                let from = p.parent().and_then(|d| d.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                Origin::Own { from, bytes: self.vpks[*i as usize].entry(&key).map_or(0, |e| e.len()) }
            }
            Src::Gma(i, _, len) => Origin::Own { from: self.gma_titles.get(*i as usize).cloned().filter(|t| !t.trim().is_empty()).unwrap_or_else(|| self.gma_paths[*i as usize].file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()), bytes: *len },
            Src::Loose(p) => {
                let root = self.roots.iter().filter(|r| p.starts_with(r)).max_by_key(|r| r.as_os_str().len());
                let from = root.and_then(|r| r.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                Origin::Own { from, bytes: std::fs::metadata(p).map(|m| m.len()).unwrap_or(0) }
            }
        })
    }

    /// Folders that hold the game's own VPKs (garrysmod, sourceengine).
    pub fn stock_dirs(&self) -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = self.vpk_paths.iter().zip(&self.stock).filter(|(_, s)| **s).filter_map(|(p, _)| p.parent().map(Path::to_path_buf)).collect();
        v.dedup();
        v
    }

    pub fn origin(&self, rel: &str) -> Option<String> {
        if let Some(p) = self.own_file(rel) {
            return Some(p.display().to_string());
        }
        match self.map.get(&normalize(rel))? {
            Src::Loose(p) => Some(p.display().to_string()),
            Src::Vpk(i) => Some(self.vpk_paths[*i as usize].display().to_string()),
            Src::Gma(i, ..) => Some(self.gma_paths[*i as usize].display().to_string()),
        }
    }
}
