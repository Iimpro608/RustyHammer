//! A stand-in game folder for the game's own vbsp, vvis and vrad. They read only their -game folder, the VPKs lying
//! in it and its addons/* folders: paths in gameinfo.txt outside it are ignored, and vbsp takes no
//! -insert_search_path. A map's own material is then "not found" by vbsp, and vrad writes no light at all.
//! The stand-in has the real folder's directories as junctions, its VPKs as hard links and every extra content folder
//! (the map's own first) as one more addon folder; only a few small text files are copied.
//! The compilers are 32-bit and stop at 260 characters of path: a file of an addon that the real game folder reaches
//! is "not found" through a stand-in whose path is longer. So it goes into a folder of ours in the system's temporary
//! folder, which is shorter than Steam's path to the game, and into the build's work folder only when that fails.
//!
//! The junctions point into the player's game: everything that removes a stand-in goes through `remove_tree`, which
//! unlinks a reparse point and never looks inside one.

use std::fs::File;
use std::path::{Path, PathBuf};

/// The stand-in inside a build's work folder, when the temporary folder cannot hold one.
pub const DIR: &str = ".rh_game";
/// Our own folder in the system's temporary folder; only stand-ins live there.
const TEMP_PARENT: &str = "rh_gameview";
/// Marks a folder as a stand-in; held open without sharing while its build runs.
const MARK: &str = ".rh_standin";
/// A stand-in older than this whose mark nobody holds was left by a build cut short.
const STALE_SECS: u64 = 86_400;

/// Small files the compilers read from the game folder itself.
const FILES: [&str; 4] = ["gameinfo.txt", "lights.rad", "detail.vbsp", "steam.inf"];

const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;

/// A stand-in that is ours: removed when dropped, also when its build panics.
pub struct StandIn {
    at: PathBuf,
    parent: PathBuf,
    mark: Option<File>,
}

impl StandIn {
    pub fn path(&self) -> &Path {
        &self.at
    }
}

impl Drop for StandIn {
    fn drop(&mut self) {
        self.mark.take();
        if let Err(e) = remove_tree(&self.at, &self.parent) {
            crate::wlog!("папка игры для сборки не убрана: {e}");
        }
    }
}

/// Builds the stand-in for `real` (…/garrysmod) with `extra` folders as addons: in our temporary folder, else in
/// `work`. The error of the last place tried when none takes it.
pub fn make(real: &Path, extra: &[PathBuf], work: &Path) -> Result<StandIn, String> {
    sweep();
    let pid = std::process::id();
    let temp = temp_parent().map(|p| (p, (0..50).map(move |n| format!("g{pid}-{n}")).collect::<Vec<_>>()));
    let places = temp.into_iter().chain([(work.to_path_buf(), vec![DIR.to_string()])]);
    let mut why = String::from("нет места для папки");
    for (parent, names) in places {
        match make_in(real, extra, &parent, &names) {
            Ok(s) => return Ok(s),
            Err(e) => {
                crate::wlog!("папка игры для сборки в {}: {e}", parent.display());
                why = e;
            }
        }
    }
    Err(why)
}

/// %TEMP%/rh_gameview, made when missing; refused when it is a link.
fn temp_parent() -> Option<PathBuf> {
    let p = std::env::temp_dir().join(TEMP_PARENT);
    let _ = std::fs::create_dir(&p);
    real_dir(&p).then_some(p)
}

/// A directory that is not a reparse point (junction, symlink, mount).
fn real_dir(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir() && !reparse(&m))
}

fn reparse(m: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    {
        m.file_type().is_symlink()
    }
}

fn make_in(real: &Path, extra: &[PathBuf], parent: &Path, names: &[String]) -> Result<StandIn, String> {
    if !real_dir(parent) {
        return Err(format!("{}: не папка", parent.display()));
    }
    let mut made = None;
    for n in names {
        let at = parent.join(n);
        match std::fs::create_dir(&at) {
            Ok(()) => {
                made = Some(at);
                break;
            }
            // someone else's: never touched, the next name is tried
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("{}: {e}", at.display())),
        }
    }
    let at = made.ok_or_else(|| format!("{}: все имена заняты", parent.display()))?;
    // from here the folder is ours: an error or a panic removes it
    let mut s = StandIn { at, parent: parent.to_path_buf(), mark: None };
    s.mark = Some(hold(&s.at.join(MARK)).map_err(|e| format!("{}: {e}", s.at.display()))?);
    fill(real, extra, &s.at)?;
    Ok(s)
}

/// Creates `p` and keeps it open with no sharing: while held, a sweep sees the job alive.
pub fn hold(p: &Path) -> std::io::Result<File> {
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        o.share_mode(0);
    }
    o.open(p)
}

/// A mark that is a plain file, older than a day and held by nobody: its job is gone.
pub fn abandoned(mark: &Path) -> bool {
    let Ok(m) = std::fs::symlink_metadata(mark) else { return false };
    if !m.is_file() || reparse(&m) {
        return false;
    }
    let old = m.modified().ok().and_then(|t| t.elapsed().ok()).is_some_and(|a| a.as_secs() > STALE_SECS);
    if !old {
        return false;
    }
    let mut o = std::fs::OpenOptions::new();
    o.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        o.share_mode(0);
    }
    o.open(mark).is_ok()
}

/// `g<pid>-<n>`, the only names a stand-in in our temporary folder has.
fn our_name(n: &str) -> bool {
    let Some((a, b)) = n.strip_prefix('g').and_then(|r| r.split_once('-')) else { return false };
    !a.is_empty() && !b.is_empty() && a.bytes().all(|c| c.is_ascii_digit()) && b.bytes().all(|c| c.is_ascii_digit())
}

/// Stand-ins left in our temporary folder by builds cut short.
pub fn sweep() {
    let Some(parent) = temp_parent() else { return };
    sweep_in(&parent);
}

fn sweep_in(parent: &Path) {
    let Ok(rd) = std::fs::read_dir(parent) else { return };
    for e in rd.flatten() {
        let d = e.path();
        if e.file_name().to_str().is_some_and(our_name) && real_dir(&d) && abandoned(&d.join(MARK)) {
            if let Err(e) = remove_tree(&d, parent) {
                crate::wlog!("старая папка игры для сборки не убрана: {e}");
            }
        }
    }
}

fn fill(real: &Path, extra: &[PathBuf], at: &Path) -> Result<(), String> {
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
    // short names: every character counts against the compilers' 260
    for (k, d) in extra.iter().filter(|d| d.is_dir()).enumerate() {
        junction(&addons.join(format!("rh_{:02}", k + 1)), d)?;
    }
    Ok(())
}

/// The compilers only read VPKs, so a hard link (same disk) shares the game's file safely; a file link needs Windows
/// developer mode.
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

#[cfg(windows)]
#[link(name = "kernel32")]
unsafe extern "system" {
    fn DeviceIoControl(device: *mut std::ffi::c_void, code: u32, inbuf: *const u8, insize: u32, outbuf: *mut u8, outsize: u32, returned: *mut u32, overlapped: *mut std::ffi::c_void) -> i32;
}

/// The mount-point reparse data of a junction to `target` (an absolute path).
#[cfg(any(windows, test))]
fn junction_data(target: &Path) -> Vec<u8> {
    const IO_REPARSE_TAG_MOUNT_POINT: u32 = 0xA000_0003;
    let plain = target.display().to_string().trim_start_matches(r"\\?\").replace('/', "\\");
    let wide = |s: &str| s.encode_utf16().flat_map(|c| c.to_le_bytes()).collect::<Vec<u8>>();
    let (sub, print) = (wide(&format!(r"\??\{plain}")), wide(&plain));
    let data_len = 8 + sub.len() + 2 + print.len() + 2;
    let mut b = Vec::with_capacity(8 + data_len);
    b.extend(IO_REPARSE_TAG_MOUNT_POINT.to_le_bytes());
    b.extend((data_len as u16).to_le_bytes());
    b.extend(0u16.to_le_bytes());
    b.extend(0u16.to_le_bytes());
    b.extend((sub.len() as u16).to_le_bytes());
    b.extend((sub.len() as u16 + 2).to_le_bytes());
    b.extend((print.len() as u16).to_le_bytes());
    b.extend(&sub);
    b.extend([0, 0]);
    b.extend(&print);
    b.extend([0, 0]);
    b
}

/// A directory junction made by the file system call itself (no shell between, so nothing in a path is expanded): no
/// rights needed, any local disk, and unlinking it never touches what it points to.
fn junction(link: &Path, target: &Path) -> Result<(), String> {
    let fail = |e: String| format!("{}: ссылка на {} не создалась: {e}", link.display(), target.display());
    let target = std::path::absolute(target).map_err(|e| fail(e.to_string()))?;
    std::fs::create_dir(link).map_err(|e| fail(e.to_string()))?;
    #[cfg(windows)]
    let r = {
        use std::os::windows::fs::OpenOptionsExt;
        use std::os::windows::io::AsRawHandle;
        const FSCTL_SET_REPARSE_POINT: u32 = 0x0009_00A4;
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        const GENERIC_WRITE: u32 = 0x4000_0000;
        let data = junction_data(&target);
        std::fs::OpenOptions::new().access_mode(GENERIC_WRITE).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS).open(link).and_then(|h| {
            let mut got = 0u32;
            // SAFETY: a valid handle of the just-made empty folder, and a buffer of the stated length.
            let ok = unsafe { DeviceIoControl(h.as_raw_handle(), FSCTL_SET_REPARSE_POINT, data.as_ptr(), data.len() as u32, std::ptr::null_mut(), 0, &mut got, std::ptr::null_mut()) };
            if ok != 0 { Ok(()) } else { Err(std::io::Error::last_os_error()) }
        })
    };
    #[cfg(not(windows))]
    let r = std::fs::remove_dir(link).and_then(|_| std::os::unix::fs::symlink(&target, link));
    match r {
        Ok(()) if std::fs::symlink_metadata(link).is_ok_and(|m| reparse(&m)) => Ok(()),
        Ok(()) => {
            let _ = std::fs::remove_dir(link);
            Err(fail("не ссылка".into()))
        }
        Err(e) => {
            let _ = std::fs::remove_dir(link);
            Err(fail(e.to_string()))
        }
    }
}

/// Removes `at`, a folder of ours directly in `parent`, without ever going through a reparse point: each is
/// unlinked where it lies, and a link that will not go stops the removal there. Refused when `at` is not a plain
/// folder in a plain `parent`.
pub fn remove_tree(at: &Path, parent: &Path) -> Result<(), String> {
    if at.parent() != Some(parent) {
        return Err(format!("{} не в {}", at.display(), parent.display()));
    }
    let m = match std::fs::symlink_metadata(at) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(format!("{}: {e}", at.display())),
    };
    if !m.is_dir() || reparse(&m) || !real_dir(parent) {
        return Err(format!("{}: не своя папка, не трогаю", at.display()));
    }
    clear(at)?;
    std::fs::remove_dir(at).map_err(|e| format!("{}: {e}", at.display()))
}

fn clear(dir: &Path) -> Result<(), String> {
    let rd = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for e in rd {
        let p = e.map_err(|e| format!("{}: {e}", dir.display()))?.path();
        let m = std::fs::symlink_metadata(&p).map_err(|e| format!("{}: {e}", p.display()))?;
        let r = if reparse(&m) {
            if attrs(&m) & FILE_ATTRIBUTE_DIRECTORY != 0 { std::fs::remove_dir(&p) } else { std::fs::remove_file(&p) }
        } else if m.is_dir() {
            clear(&p)?;
            std::fs::remove_dir(&p)
        } else {
            // a copy, or a hard link: only this name goes
            std::fs::remove_file(&p)
        };
        r.map_err(|e| format!("{}: {e}", p.display()))?;
    }
    Ok(())
}

fn attrs(m: &std::fs::Metadata) -> u32 {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        m.file_attributes()
    }
    #[cfg(not(windows))]
    {
        if m.is_dir() { FILE_ATTRIBUTE_DIRECTORY } else { 0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rh_gameview_t_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// A dummy game: loose files, an addon, a VPK, small text files.
    fn game(root: &Path) -> PathBuf {
        let real = root.join("garrysmod");
        for (f, body) in [
            ("materials/stock/a.vmt", "stock"),
            ("addons/some_addon/materials/addon/b.vmt", "addon"),
            ("garrysmod_dir.vpk", "vpk"),
            ("gameinfo.txt", "\"GameInfo\" {}"),
            ("console.log", "not wanted"),
        ] {
            let p = real.join(f);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, body).unwrap();
        }
        real
    }

    fn files_of(d: &Path) -> Vec<(PathBuf, Vec<u8>)> {
        let mut out = Vec::new();
        for e in std::fs::read_dir(d).unwrap().flatten() {
            if e.path().is_dir() {
                out.extend(files_of(&e.path()));
            } else {
                out.push((e.path(), std::fs::read(e.path()).unwrap()));
            }
        }
        out.sort();
        out
    }

    #[test]
    fn the_stand_in_sees_everything_and_goes_without_touching_the_game() {
        let root = tmp("all");
        let real = game(&root);
        let own = root.join("map/content");
        std::fs::create_dir_all(own.join("materials/rh_map")).unwrap();
        std::fs::write(own.join("materials/rh_map/ground.vmt"), "own").unwrap();
        let before = (files_of(&real), files_of(&own));
        let work = root.join("work");
        std::fs::create_dir_all(&work).unwrap();
        let s = make_in(&real, &[root.join("absent"), own.clone()], &work, &[DIR.into()]).unwrap();
        let at = s.path().to_path_buf();
        assert_eq!(std::fs::read_to_string(at.join("materials/stock/a.vmt")).unwrap(), "stock");
        assert_eq!(std::fs::read_to_string(at.join("addons/some_addon/materials/addon/b.vmt")).unwrap(), "addon");
        assert_eq!(std::fs::read_to_string(at.join("addons/rh_01/materials/rh_map/ground.vmt")).unwrap(), "own");
        assert_eq!(std::fs::read_to_string(at.join("garrysmod_dir.vpk")).unwrap(), "vpk");
        assert!(at.join("gameinfo.txt").is_file() && !at.join("console.log").exists());
        // a sweep while the build runs leaves it alone, however old it looks
        assert!(!abandoned(&at.join(MARK)));
        drop(s);
        assert!(!at.exists());
        assert_eq!((files_of(&real), files_of(&own)), before, "every file of the game and the map is still there");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn removal_never_goes_through_a_link() {
        let root = tmp("links");
        let real = game(&root);
        let before = files_of(&real);
        // a stand-in of junctions, one of them nested in a plain folder, and a file link
        let parent = root.join("parent");
        let at = parent.join("g1-0");
        std::fs::create_dir_all(at.join("addons")).unwrap();
        junction(&at.join("materials"), &real.join("materials")).unwrap();
        junction(&at.join("addons/some_addon"), &real.join("addons/some_addon")).unwrap();
        junction(&at.join("whole_game"), &real).unwrap();
        std::fs::hard_link(real.join("garrysmod_dir.vpk"), at.join("garrysmod_dir.vpk")).unwrap();
        // the stand-in itself a link: refused, and the game behind it whole
        let alias = parent.join("g1-1");
        junction(&alias, &real).unwrap();
        assert!(remove_tree(&alias, &parent).is_err());
        // not in the parent it claims: refused
        assert!(remove_tree(&at, &root).is_err());
        assert!(at.exists());
        remove_tree(&at, &parent).unwrap();
        assert!(!at.exists());
        assert_eq!(files_of(&real), before, "every file of the game is still there");
        std::fs::remove_dir(&alias).unwrap();
        assert_eq!(files_of(&real), before);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_name_taken_is_never_cleaned_and_the_next_is_used() {
        let root = tmp("taken");
        let real = game(&root);
        let parent = root.join("parent");
        std::fs::create_dir_all(parent.join("g9-0")).unwrap();
        std::fs::write(parent.join("g9-0/keep.txt"), "someone's").unwrap();
        let s = make_in(&real, &[], &parent, &["g9-0".into(), "g9-1".into()]).unwrap();
        assert_eq!(s.path(), parent.join("g9-1"));
        drop(s);
        assert_eq!(std::fs::read_to_string(parent.join("g9-0/keep.txt")).unwrap(), "someone's");
        // every name taken: an error, nothing removed
        assert!(make_in(&real, &[], &parent, &["g9-0".into()]).is_err());
        assert!(parent.join("g9-0/keep.txt").is_file());
        // a failed fill removes only what it made
        let s = make_in(&root.join("no_such_game"), &[], &parent, &["g9-2".into()]);
        assert!(s.is_err() && !parent.join("g9-2").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn the_sweep_takes_only_old_stand_ins_nobody_holds() {
        let root = tmp("sweep");
        let real = game(&root);
        let before = files_of(&real);
        let parent = root.join("parent");
        let live = make_in(&real, &[], &parent_made(&parent), &["g1-0".into()]).unwrap();
        let mut dead = make_in(&real, &[], &parent, &["g1-1".into()]).unwrap();
        let dead_at = dead.path().to_path_buf();
        // both two days old by their marks
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(2 * STALE_SECS);
        for s in [&live, &dead] {
            s.mark.as_ref().unwrap().set_modified(old).unwrap();
        }
        // a dead job: its mark released and its folder left behind
        dead.mark.take();
        std::mem::forget(dead);
        // not our name, or a mark that is a folder: never taken
        let stranger = parent.join("mine-1");
        std::fs::create_dir_all(stranger.join(MARK)).unwrap();
        let odd = parent.join("g2-0");
        std::fs::create_dir_all(odd.join(MARK)).unwrap();
        sweep_in(&parent);
        assert!(live.path().exists(), "a job that runs is never swept");
        assert!(!dead_at.exists(), "an old stand-in nobody holds is swept");
        assert!(stranger.exists() && odd.exists());
        drop(live);
        assert_eq!(files_of(&real), before);
        let _ = std::fs::remove_dir_all(&root);
    }

    fn parent_made(p: &Path) -> PathBuf {
        std::fs::create_dir_all(p).unwrap();
        p.to_path_buf()
    }

    #[test]
    fn junction_data_is_the_mount_point_layout() {
        let d = junction_data(Path::new(r"C:\Games\GarrysMod\garrysmod"));
        assert_eq!(&d[..4], &0xA000_0003u32.to_le_bytes());
        let sub = r"\??\C:\Games\GarrysMod\garrysmod".encode_utf16().count() * 2;
        assert_eq!(u16::from_le_bytes([d[10], d[11]]) as usize, sub);
        assert_eq!(u16::from_le_bytes([d[4], d[5]]) as usize, d.len() - 8);
        // a path with %VAR% is kept as written
        let p = junction_data(Path::new(r"C:\a%PATH%b"));
        assert!(String::from_utf16_lossy(&p[16..].chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()).contains("%PATH%"));
    }
}
