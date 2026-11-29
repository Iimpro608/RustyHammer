//! The per-user data folder: %LOCALAPPDATA%/RustyHammer (WF_DATA_DIR points elsewhere for test runs).
//! Builds before the rename kept it in %LOCALAPPDATA%/wfedit; that folder is copied over once and left
//! where it is, so an older build still finds its own files.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub const DIR_NAME: &str = "RustyHammer";
const OLD_DIR_NAME: &str = "wfedit";
/// Left in the new folder after the copy; its presence means the copy is done.
const MARK: &str = "copied_from_wfedit.txt";

fn local_appdata() -> PathBuf {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(std::env::temp_dir)
}

pub fn dir() -> PathBuf {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| std::env::var_os("WF_DATA_DIR").map(PathBuf::from).unwrap_or_else(|| local_appdata().join(DIR_NAME))).clone()
}

/// What the start-up copy did, for the log once it is open.
#[derive(Debug, Default, Clone)]
pub struct Migration {
    pub from: Option<PathBuf>,
    pub files: usize,
    pub bytes: u64,
    pub skipped: Vec<String>,
}

/// Copies the old folder into the new one when the new one has never been filled from it. Files already
/// in the new folder win; nothing in the old folder is changed or removed. With WF_DATA_DIR set nothing
/// is copied unless WF_OLD_DATA_DIR names the folder to copy from (tests).
pub fn migrate() -> Migration {
    let new = dir();
    let old = match std::env::var_os("WF_OLD_DATA_DIR") {
        Some(p) => PathBuf::from(p),
        None if std::env::var_os("WF_DATA_DIR").is_some() => return Migration::default(),
        None => local_appdata().join(OLD_DIR_NAME),
    };
    migrate_between(&old, &new)
}

pub fn migrate_between(old: &Path, new: &Path) -> Migration {
    let mut m = Migration::default();
    if !old.is_dir() || new.join(MARK).exists() || same_dir(old, new) {
        return m;
    }
    m.from = Some(old.to_path_buf());
    copy_tree(old, new, &mut m);
    let note = format!(
        "Скопировано из {} при первом запуске Rusty Hammer: файлов {}, {} байт.\nСтарая папка не тронута.\n",
        old.display(),
        m.files,
        m.bytes
    );
    let _ = std::fs::create_dir_all(new);
    let _ = std::fs::write(new.join(MARK), note);
    m
}

fn same_dir(a: &Path, b: &Path) -> bool {
    match (a.canonicalize(), b.canonicalize()) {
        (Ok(x), Ok(y)) => x == y,
        _ => false,
    }
}

fn copy_tree(from: &Path, to: &Path, m: &mut Migration) {
    if std::fs::create_dir_all(to).is_err() {
        m.skipped.push(to.display().to_string());
        return;
    }
    let Ok(rd) = std::fs::read_dir(from) else { return };
    for e in rd.flatten() {
        let src = e.path();
        let dst = to.join(e.file_name());
        match e.file_type() {
            Ok(t) if t.is_dir() => copy_tree(&src, &dst, m),
            Ok(t) if t.is_file() => {
                if dst.exists() {
                    continue;
                }
                // the old log is written by a running older build; it belongs to that build
                let name = e.file_name().to_string_lossy().to_ascii_lowercase();
                if name == "wfedit.log" || name == "wfedit.old.log" {
                    continue;
                }
                match std::fs::copy(&src, &dst) {
                    Ok(n) => {
                        m.files += 1;
                        m.bytes += n;
                    }
                    Err(_) => m.skipped.push(src.display().to_string()),
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rh_data_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    #[test]
    fn copies_once_and_keeps_old() {
        let root = tmp("mig");
        let old = root.join("wfedit");
        let new = root.join("RustyHammer");
        std::fs::create_dir_all(old.join("thumbs")).unwrap();
        std::fs::write(old.join("settings.json"), "{\"fov\": 70}").unwrap();
        std::fs::write(old.join("thumbs/a.png"), [1u8, 2, 3]).unwrap();
        std::fs::write(old.join("wfedit.log"), "old log").unwrap();
        std::fs::create_dir_all(&new).unwrap();
        std::fs::write(new.join("prefs.json"), "mine").unwrap();
        std::fs::write(old.join("prefs.json"), "theirs").unwrap();

        let m = migrate_between(&old, &new);
        assert_eq!(m.files, 2, "{m:?}");
        assert_eq!(std::fs::read_to_string(new.join("settings.json")).unwrap(), "{\"fov\": 70}");
        assert!(new.join("thumbs/a.png").exists());
        assert_eq!(std::fs::read_to_string(new.join("prefs.json")).unwrap(), "mine", "a file already in the new folder wins");
        assert!(!new.join("wfedit.log").exists());
        assert!(old.join("settings.json").exists() && old.join("wfedit.log").exists(), "the old folder stays");

        std::fs::write(old.join("later.json"), "x").unwrap();
        let again = migrate_between(&old, &new);
        assert_eq!(again.files, 0);
        assert!(!new.join("later.json").exists(), "copied only once");
        let _ = std::fs::remove_dir_all(&root);
    }
}
