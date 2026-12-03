//! A stand-in game folder for the game's own vbsp, vvis and vrad. They read only their -game folder, the VPKs lying
//! in it and its addons/* folders: paths in gameinfo.txt outside the game are ignored, and vbsp takes no
//! -insert_search_path. A map's own material is then "not found" by vbsp, and vrad writes no light at all.
//! The stand-in has the real folder's directories as junctions, its VPKs as hard links and every extra content folder
//! (the map's own first) as one more addon folder; only a few small text files are copied.
//! The compilers are 32-bit and stop at 260 characters of path: a file of an addon that the real game folder reaches
//! is "not found" through a stand-in whose path is longer. So it goes into the system's temporary folder, which is
//! shorter than Steam's path to the game, and into the work folder only when that fails.

use std::path::{Path, PathBuf};

/// The stand-in inside a build's work folder.
pub const DIR: &str = ".rh_game";
/// Prefix of stand-ins in the temporary folder.
const TEMP_PREFIX: &str = "rhg";
/// Marks a folder as a stand-in: only such folders are swept.
const MARK: &str = ".rh_standin";

/// Where the stand-in goes, in order of preference.
pub fn places(work: &Path) -> Vec<PathBuf> {
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() % 1_000_000_000);
    vec![std::env::temp_dir().join(format!("{TEMP_PREFIX}{}-{stamp}", std::process::id())), work.join(DIR)]
}

/// Stand-ins a day old in the temporary folder: left by a build that was cut short.
pub fn sweep() {
    let Ok(rd) = std::fs::read_dir(std::env::temp_dir()) else { return };
    for d in rd.flatten().map(|e| e.path()).filter(|d| d.file_name().is_some_and(|n| n.to_string_lossy().starts_with(TEMP_PREFIX))) {
        let old = std::fs::metadata(d.join(MARK)).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok()).is_some_and(|a| a.as_secs() > 86_400);
        if old {
            remove(&d);
        }
    }
}

/// Small files the compilers read from the game folder itself.
const FILES: [&str; 4] = ["gameinfo.txt", "lights.rad", "detail.vbsp", "steam.inf"];

/// Builds the stand-in for `real` (…/garrysmod) at `at`, with `extra` folders as addons. On an error nothing is left.
pub fn make(real: &Path, extra: &[PathBuf], at: &Path) -> Result<(), String> {
    let r = fill(real, extra, at);
    if r.is_err() {
        remove(at);
    }
    r
}

fn fill(real: &Path, extra: &[PathBuf], at: &Path) -> Result<(), String> {
    std::fs::create_dir(at).map_err(|e| format!("{}: {e}", at.display()))?;
    std::fs::write(at.join(MARK), b"").map_err(|e| format!("{}: {e}", at.display()))?;
    let rd = std::fs::read_dir(real).map_err(|e| format!("{}: {e}", real.display()))?;
    for e in rd.flatten() {
        let (p, name) = (e.path(), e.file_name());
        let lower = name.to_string_lossy().to_ascii_lowercase();
        if p.is_dir() {
            if lower != "addons" {
                junction(&at.join(&name), &p)?;
            }
        } else if lower.ends_with(".vpk") {
            link_file(&p, &at.join(&name))?;
        } else if FILES.contains(&lower.as_str()) {
            std::fs::copy(&p, at.join(&name)).map_err(|e| format!("{}: {e}", p.display()))?;
        }
    }
    let addons = at.join("addons");
    std::fs::create_dir(&addons).map_err(|e| format!("{}: {e}", addons.display()))?;
    if let Ok(rd) = std::fs::read_dir(real.join("addons")) {
        for e in rd.flatten().filter(|e| e.path().is_dir()) {
            junction(&addons.join(e.file_name()), &e.path())?;
        }
    }
    for (k, d) in extra.iter().enumerate().filter(|(_, d)| d.is_dir()) {
        let tail: String = d.file_name().map(|n| n.to_string_lossy().chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').collect()).unwrap_or_default();
        junction(&addons.join(format!("rh_{k:02}_{tail}")), d)?;
    }
    Ok(())
}

/// A hard link costs nothing; it needs the same disk, a file link needs Windows developer mode.
fn link_file(from: &Path, to: &Path) -> Result<(), String> {
    if std::fs::hard_link(from, to).is_ok() {
        return Ok(());
    }
    #[cfg(windows)]
    {
        if std::os::windows::fs::symlink_file(from, to).is_ok() {
            return Ok(());
        }
    }
    Err(format!("{} не связать с папкой сборки: она на другом диске", from.display()))
}

fn plain(p: &Path) -> String {
    p.display().to_string().trim_start_matches(r"\\?\").replace('/', "\\")
}

/// A directory junction: no rights needed, any local disk, and removing it never touches what it points to.
fn junction(link: &Path, target: &Path) -> Result<(), String> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        let ok = std::process::Command::new("cmd")
            .raw_arg(format!("/c mklink /J \"{}\" \"{}\"", plain(link), plain(target)))
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .creation_flags(0x0800_0000)
            .status()
            .is_ok_and(|s| s.success());
        if ok && is_link(link) {
            return Ok(());
        }
    }
    #[cfg(not(windows))]
    {
        if std::os::unix::fs::symlink(target, link).is_ok() {
            return Ok(());
        }
    }
    Err(format!("{}: ссылка на {} не создалась", link.display(), target.display()))
}

fn is_link(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_symlink())
}

/// The links first, one by one, then the stand-in itself. While any link is left, the folder stays.
pub fn remove(at: &Path) {
    if !at.is_dir() {
        return;
    }
    let mut left = false;
    for d in [at.to_path_buf(), at.join("addons")] {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for p in rd.flatten().map(|e| e.path()).filter(|p| is_link(p)) {
            let gone = std::fs::remove_dir(&p).or_else(|_| std::fs::remove_file(&p)).is_ok();
            left |= !gone;
        }
    }
    if !left {
        let _ = std::fs::remove_dir_all(at);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rh_gameview_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn the_stand_in_sees_everything_and_goes_without_touching_the_game() {
        let root = tmp("all");
        let real = root.join("garrysmod");
        std::fs::create_dir_all(real.join("materials/stock")).unwrap();
        std::fs::write(real.join("materials/stock/a.vmt"), "x").unwrap();
        std::fs::create_dir_all(real.join("addons/some_addon/materials/addon")).unwrap();
        std::fs::write(real.join("addons/some_addon/materials/addon/b.vmt"), "x").unwrap();
        std::fs::write(real.join("garrysmod_dir.vpk"), "vpk").unwrap();
        std::fs::write(real.join("gameinfo.txt"), "\"GameInfo\" {}").unwrap();
        std::fs::write(real.join("console.log"), "not wanted").unwrap();
        let own = root.join("map/content");
        std::fs::create_dir_all(own.join("materials/rh_map")).unwrap();
        std::fs::write(own.join("materials/rh_map/ground.vmt"), "x").unwrap();
        let at = root.join("work").join(DIR);
        std::fs::create_dir_all(at.parent().unwrap()).unwrap();
        make(&real, &[own.clone(), root.join("absent")], &at).unwrap();
        assert!(at.join("materials/stock/a.vmt").is_file());
        assert!(at.join("addons/some_addon/materials/addon/b.vmt").is_file());
        assert!(at.join("addons/rh_00_content/materials/rh_map/ground.vmt").is_file());
        assert_eq!(std::fs::read_to_string(at.join("garrysmod_dir.vpk")).unwrap(), "vpk");
        assert!(at.join("gameinfo.txt").is_file());
        assert!(!at.join("console.log").exists());
        remove(&at);
        assert!(!at.exists());
        // the game and the map's content are whole
        assert!(real.join("materials/stock/a.vmt").is_file());
        assert!(real.join("addons/some_addon/materials/addon/b.vmt").is_file());
        assert!(real.join("garrysmod_dir.vpk").is_file());
        assert!(own.join("materials/rh_map/ground.vmt").is_file());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_stand_in_goes_to_the_short_temporary_folder_and_old_ones_are_swept() {
        let work = std::env::temp_dir().join("some/long/output/.rh_build/123-4-0");
        let p = places(&work);
        assert!(p[0].starts_with(std::env::temp_dir()) && p[0].as_os_str().len() < p[1].as_os_str().len());
        assert_eq!(p[1], work.join(DIR));
        let real = tmp("sweep_real");
        std::fs::create_dir_all(real.join("addons")).unwrap();
        let (old, new) = (std::env::temp_dir().join(format!("{TEMP_PREFIX}test-old-{}", std::process::id())), std::env::temp_dir().join(format!("{TEMP_PREFIX}test-new-{}", std::process::id())));
        let stranger = std::env::temp_dir().join(format!("{TEMP_PREFIX}test-stranger-{}", std::process::id()));
        for d in [&old, &new] {
            make(&real, &[], d).unwrap();
        }
        std::fs::create_dir_all(&stranger).unwrap();
        let two_days = std::time::SystemTime::now() - std::time::Duration::from_secs(2 * 86_400);
        std::fs::File::options().write(true).open(old.join(MARK)).unwrap().set_modified(two_days).unwrap();
        sweep();
        assert!(!old.exists() && new.exists() && stranger.exists(), "only the old marked stand-in is swept");
        remove(&new);
        let _ = std::fs::remove_dir_all(&stranger);
        let _ = std::fs::remove_dir_all(&real);
    }

    #[test]
    fn a_failed_stand_in_leaves_nothing() {
        let root = tmp("fail");
        let at = root.join(DIR);
        assert!(make(&root.join("no_such_game"), &[], &at).is_err());
        assert!(!at.exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
