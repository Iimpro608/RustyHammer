//! Recently opened maps for the start screen and File → Недавние: path, when, what was in it and the
//! last camera view; a small picture of that view sits in the data folder.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

pub const MAX: usize = 16;

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Entry {
    pub path: PathBuf,
    /// Unix seconds of the last open.
    pub opened: u64,
    pub points: usize,
    pub brushes: usize,
    pub bytes: u64,
    /// Source eye position and [pitch, yaw] when the map was last left.
    pub view: Option<([f32; 3], [f32; 2])>,
}

impl Entry {
    pub fn name(&self) -> String {
        self.path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| self.path.display().to_string())
    }

    pub fn thumb(&self) -> PathBuf {
        thumb_file(&self.path)
    }
}

pub fn file() -> PathBuf {
    std::env::var_os("WF_RECENT").map(PathBuf::from).unwrap_or_else(|| super::data::dir().join("recent.json"))
}

pub fn thumb_file(map: &Path) -> PathBuf {
    let stem = map.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "map".into());
    super::data::dir().join("map_thumbs").join(format!("{}.png", crate::catalog::copy_key(&stem, map)))
}

pub fn same_path(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(x), Ok(y)) => x == y,
        _ => norm(a) == norm(b),
    }
}

fn norm(p: &Path) -> String {
    p.to_string_lossy().replace('\\', "/").to_lowercase()
}

pub fn load() -> Vec<Entry> {
    std::fs::read_to_string(file()).ok().and_then(|t| serde_json::from_str::<Vec<Entry>>(&t).ok()).unwrap_or_default()
}

fn store(list: &[Entry]) {
    let f = file();
    if let Some(d) = f.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let tmp = f.with_extension("json.tmp");
    if std::fs::write(&tmp, serde_json::to_string_pretty(list).unwrap_or_default()).is_ok() {
        let _ = std::fs::rename(&tmp, &f);
    }
}

/// Puts the map first, keeping its last view unless a new one is given.
pub fn touch(mut e: Entry) -> Vec<Entry> {
    let mut list = load();
    if let Some(i) = list.iter().position(|x| same_path(&x.path, &e.path)) {
        let old = list.remove(i);
        if e.view.is_none() {
            e.view = old.view;
        }
    }
    list.insert(0, e);
    list.truncate(MAX);
    store(&list);
    list
}

/// Updates the map's entry in place (view, counts) without moving it.
pub fn update(path: &Path, f: impl FnOnce(&mut Entry)) -> Vec<Entry> {
    let mut list = load();
    if let Some(e) = list.iter_mut().find(|x| same_path(&x.path, path)) {
        f(e);
        store(&list);
    }
    list
}

pub fn remove(path: &Path) -> Vec<Entry> {
    let mut list = load();
    list.retain(|x| !same_path(&x.path, path));
    store(&list);
    list
}

pub fn clear() -> Vec<Entry> {
    store(&[]);
    Vec::new()
}

pub fn get(path: &Path) -> Option<Entry> {
    load().into_iter().find(|x| same_path(&x.path, path))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_entry_written_with_a_mode_still_reads() {
        let t = r#"[{"path": "C:/maps/a.vmf", "opened": 5, "points": 3, "brushes": 2, "bytes": 10, "mode": "working_copy", "view": null}]"#;
        let list: Vec<Entry> = serde_json::from_str(t).unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].path, PathBuf::from("C:/maps/a.vmf"));
        assert!(!serde_json::to_string(&list[0]).unwrap().contains("mode"));
    }
}
