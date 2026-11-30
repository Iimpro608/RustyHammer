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

pub struct Vfs {
    map: HashMap<String, Src>,
    vpks: Vec<source_vpk::Vpk>,
    pub roots: Vec<PathBuf>,
    pub vpk_paths: Vec<PathBuf>,
    pub gma_paths: Vec<PathBuf>,
    pub missing_roots: Vec<PathBuf>,
    /// The project's own content folder: looked at before everything else and rescanned after an import,
    /// so a new file shows up without reading the whole game again.
    project: std::sync::RwLock<Overlay>,
}

#[derive(Default)]
struct Overlay {
    root: Option<PathBuf>,
    files: HashMap<String, PathBuf>,
}

/// Top-level content folders that are indexed.
const INDEXED: [&str; 4] = ["materials", "models", "sound", "scripts"];

fn indexed(n: &str) -> bool {
    INDEXED.iter().any(|d| n.len() > d.len() && n.starts_with(d) && n.as_bytes()[d.len()] == b'/')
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
    let b = std::fs::read(path).map_err(|e| e.to_string())?;
    let mut at = 0usize;
    let take = |at: &mut usize, n: usize| -> Result<&[u8], String> {
        let s = b.get(*at..*at + n).ok_or("файл обрывается")?;
        *at += n;
        Ok(s)
    };
    let cstr = |at: &mut usize| -> Result<String, String> {
        let end = b[*at..].iter().position(|&c| c == 0).ok_or("файл обрывается")? + *at;
        let s = String::from_utf8_lossy(&b[*at..end]).into_owned();
        *at = end + 1;
        Ok(s)
    };
    if take(&mut at, 4)? != b"GMAD" {
        return Err("это не пакет GMA".into());
    }
    let version = take(&mut at, 1)?[0];
    take(&mut at, 16)?;
    if version > 1 {
        while !cstr(&mut at)?.is_empty() {}
    }
    for _ in 0..3 {
        cstr(&mut at)?;
    }
    take(&mut at, 4)?;
    let mut files = Vec::new();
    loop {
        let n = u32::from_le_bytes(take(&mut at, 4)?.try_into().unwrap());
        if n == 0 {
            break;
        }
        let name = cstr(&mut at)?;
        let size = i64::from_le_bytes(take(&mut at, 8)?.try_into().unwrap()).max(0) as u64;
        take(&mut at, 4)?;
        files.push((name, size));
    }
    let mut off = at as u64;
    let mut out = Vec::with_capacity(files.len());
    for (name, size) in files {
        out.push((name, off, size));
        off += size;
    }
    if off > b.len() as u64 {
        return Err("файл обрывается".into());
    }
    Ok(out)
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
        let gmas_read: Vec<Option<Vec<(String, u64, u64)>>> = gma_paths.par_iter().map(|p| gma_index(p).ok()).collect();
        let (mut folders, mut vpks_opened, mut gmas_read) = (folders.into_iter(), vpks_opened.into_iter(), gmas_read.into_iter());

        let mut map: HashMap<String, Src> = HashMap::new();
        let mut vpks = Vec::new();
        let mut kept_vpks = Vec::new();
        let mut gmas = Vec::new();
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
                    kept_vpks.push(p.clone());
                }
                Source::Gma(p) if gma_paths.get(gi) == Some(p) => {
                    gi += 1;
                    let Some(files) = gmas_read.next().flatten() else { continue };
                    let idx = gmas.len() as u32;
                    for (name, at, len) in files {
                        let n = normalize(&name);
                        if indexed(&n) {
                            map.entry(n).or_insert(Src::Gma(idx, at, len));
                        }
                    }
                    gmas.push(p.clone());
                }
                _ => {}
            }
        }
        Self { map, vpks, roots, vpk_paths: kept_vpks, gma_paths: gmas, missing_roots, project: Default::default() }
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
        self.project.read().unwrap().files.contains_key(&key) || self.map.contains_key(&key)
    }

    pub fn read(&self, rel: &str) -> Option<Vec<u8>> {
        let key = normalize(rel);
        if let Some(p) = self.project.read().unwrap().files.get(&key) {
            if let Ok(b) = std::fs::read(p) {
                return Some(b);
            }
        }
        match self.map.get(&key)? {
            Src::Loose(p) => std::fs::read(p).ok(),
            Src::Vpk(i) => self.vpks[*i as usize].read(&key).ok(),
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

    /// Indexed files whose path starts with `prefix` (lowercase, forward slashes).
    pub fn list(&self, prefix: &str) -> Vec<String> {
        let mut v: Vec<String> = self.map.keys().filter(|k| k.starts_with(prefix)).cloned().collect();
        let own: Vec<String> = self.project.read().unwrap().files.keys().filter(|k| k.starts_with(prefix) && !self.map.contains_key(*k)).cloned().collect();
        v.extend(own);
        v.sort();
        v
    }

    pub fn origin(&self, rel: &str) -> Option<String> {
        if let Some(p) = self.project.read().unwrap().files.get(&normalize(rel)) {
            return Some(p.display().to_string());
        }
        match self.map.get(&normalize(rel))? {
            Src::Loose(p) => Some(p.display().to_string()),
            Src::Vpk(i) => Some(self.vpk_paths[*i as usize].display().to_string()),
            Src::Gma(i, ..) => Some(self.gma_paths[*i as usize].display().to_string()),
        }
    }
}
