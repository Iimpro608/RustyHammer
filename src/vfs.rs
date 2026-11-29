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
}

pub struct Vfs {
    map: HashMap<String, Src>,
    vpks: Vec<source_vpk::Vpk>,
    pub roots: Vec<PathBuf>,
    pub vpk_paths: Vec<PathBuf>,
    pub missing_roots: Vec<PathBuf>,
}

/// Top-level content folders that are indexed.
const INDEXED: [&str; 4] = ["materials", "models", "sound", "scripts"];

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
        let game = gmod.join("garrysmod");
        let mut roots: Vec<PathBuf> = Vec::new();
        let mut missing_roots = Vec::new();
        for r in mount_roots {
            if r.is_dir() {
                roots.push(r.clone());
            } else {
                missing_roots.push(r.clone());
            }
        }
        if game.is_dir() {
            roots.push(game.clone());
            if let Ok(rd) = std::fs::read_dir(game.join("addons")) {
                let mut addons: Vec<PathBuf> =
                    rd.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
                addons.sort();
                roots.extend(addons);
            }
        }

        let indexed: Vec<Vec<(String, PathBuf)>> = roots.par_iter().map(|r| index_root(r)).collect();
        let mut map: HashMap<String, Src> = HashMap::new();
        for files in indexed {
            for (rel, p) in files {
                map.entry(rel).or_insert(Src::Loose(p));
            }
        }

        let mut vpk_paths = Vec::new();
        for dir in [game.clone(), gmod.join("sourceengine")] {
            if let Ok(rd) = std::fs::read_dir(&dir) {
                let mut v: Vec<PathBuf> = rd
                    .flatten()
                    .map(|e| e.path())
                    .filter(|p| {
                        p.file_name()
                            .map(|n| n.to_string_lossy().to_ascii_lowercase().ends_with("_dir.vpk"))
                            .unwrap_or(false)
                    })
                    .collect();
                v.sort();
                vpk_paths.extend(v);
            }
        }
        let opened: Vec<(PathBuf, Option<source_vpk::Vpk>)> = vpk_paths
            .par_iter()
            .map(|p| (p.clone(), source_vpk::Vpk::open(p).ok()))
            .collect();
        let mut vpks = Vec::new();
        let mut kept_paths = Vec::new();
        for (p, v) in opened {
            let Some(v) = v else { continue };
            let idx = vpks.len() as u32;
            for (name, _) in v.entries() {
                let n = normalize(name);
                if INDEXED.iter().any(|d| n.len() > d.len() && n.starts_with(d) && n.as_bytes()[d.len()] == b'/') {
                    map.entry(n).or_insert(Src::Vpk(idx));
                }
            }
            vpks.push(v);
            kept_paths.push(p);
        }

        Self { map, vpks, roots, vpk_paths: kept_paths, missing_roots }
    }

    pub fn file_count(&self) -> usize {
        self.map.len()
    }

    pub fn exists(&self, rel: &str) -> bool {
        self.map.contains_key(&normalize(rel))
    }

    pub fn read(&self, rel: &str) -> Option<Vec<u8>> {
        let key = normalize(rel);
        match self.map.get(&key)? {
            Src::Loose(p) => std::fs::read(p).ok(),
            Src::Vpk(i) => self.vpks[*i as usize].read(&key).ok(),
        }
    }

    /// Indexed files whose path starts with `prefix` (lowercase, forward slashes).
    pub fn list(&self, prefix: &str) -> Vec<String> {
        let mut v: Vec<String> = self.map.keys().filter(|k| k.starts_with(prefix)).cloned().collect();
        v.sort();
        v
    }

    pub fn origin(&self, rel: &str) -> Option<String> {
        match self.map.get(&normalize(rel))? {
            Src::Loose(p) => Some(p.display().to_string()),
            Src::Vpk(i) => Some(self.vpk_paths[*i as usize].display().to_string()),
        }
    }
}
