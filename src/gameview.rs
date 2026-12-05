//! A stand-in game folder for the game's own vbsp, vvis and vrad. They read only their -game folder, the VPKs lying
//! in it and its addons/* folders: paths in gameinfo.txt outside it are ignored, and vbsp takes no
//! -insert_search_path. A map's own material is then "not found" by vbsp, and vrad writes no light at all.
//! The stand-in has the real folder's directories as junctions, its VPKs as hard links and every extra content folder
//! (the map's own first) as one more addon folder; only a few small text files are copied.
//! The compilers are 32-bit and stop at 260 characters of path: a file of an addon that the real game folder reaches
//! is "not found" through a stand-in whose path is longer. So it goes into a folder of ours in the system's temporary
//! folder, which is shorter than Steam's path to the game; with the game on another disk, next to its Steam library
//! or at that disk's root (see `make`).
//!
//! The junctions point into the player's game. Every removal goes through `Owned` / `remove_owned`, which checks the
//! folder itself and then leaves the walk to std's `remove_dir_all`: it works from open handles and unlinks a
//! junction or symlink where it lies, never following it.

use std::fs::File;
use std::path::{Path, PathBuf};

/// The stand-in inside a build's work folder, when the temporary folder cannot hold one.
pub const DIR: &str = ".rh_game";
/// Our own folder in the system's temporary folder; only stand-ins live there.
const TEMP_PARENT: &str = "rh_gameview";
/// Marks a folder as a stand-in; held open without sharing while its build runs.
const MARK: &str = ".rh_standin";
/// A folder older than this whose mark nobody holds was left by a build cut short.
const STALE_SECS: u64 = 86_400;
/// Names a process tries for its stand-in: `g<pid>-0` … `g<pid>-49`.
const NAMES: u32 = 50;

/// Small files the compilers read from the game folder itself.
const FILES: [&str; 4] = ["gameinfo.txt", "lights.rad", "detail.vbsp", "steam.inf"];

/// A folder this process made, its mark held open while it lives: removed when dropped (also on a panic), the mark
/// last, so a removal cut short still leaves a folder a later sweep recognises.
pub struct Owned {
    dir: PathBuf,
    parent: PathBuf,
    mark_name: &'static str,
    mark: Option<File>,
    /// The parent is ours too and goes when left empty (the game's disk is not a place to leave folders on).
    tidy_parent: bool,
}

impl Owned {
    /// Makes `parent/name` and its mark. AlreadyExists when the name is taken: that folder is not ours and is left
    /// alone.
    pub fn create(parent: &Path, name: &str, mark_name: &'static str) -> std::io::Result<Owned> {
        let dir = parent.join(name);
        std::fs::create_dir(&dir)?;
        // ours from here: whatever fails next, the drop removes it
        let mut o = Owned { dir, parent: parent.to_path_buf(), mark_name, mark: None, tidy_parent: false };
        o.mark = Some(hold(&o.dir.join(mark_name))?);
        Ok(o)
    }

    pub fn path(&self) -> &Path {
        &self.dir
    }

    /// The mark's handle, to age it in tests.
    #[cfg(test)]
    pub fn mark(&self) -> Option<&File> {
        self.mark.as_ref()
    }
}

impl std::ops::Deref for Owned {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.dir
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        match remove_owned(&self.dir, &self.parent, self.mark_name, self.mark.take()) {
            Err(e) => crate::wlog!("папка не убрана: {e}"),
            // only an empty one: another build's stand-in may be in it
            Ok(()) if self.tidy_parent && plain_dir(&self.parent) => {
                let _ = std::fs::remove_dir(&self.parent);
            }
            Ok(()) => {}
        }
    }
}

/// A stand-in that is ours: removed when dropped, also when its build panics.
pub type StandIn = Owned;

/// Removes `dir`, a plain folder directly in the plain folder `parent`: everything but the mark through std's
/// `remove_dir_all` (links unlinked, never followed), then the held mark let go and removed, then the folder.
pub fn remove_owned(dir: &Path, parent: &Path, mark_name: &str, held: Option<File>) -> Result<(), String> {
    if dir.parent() != Some(parent) || !plain_dir(parent) {
        return Err(format!("{} не в своей папке {}, не трогаю", dir.display(), parent.display()));
    }
    match std::fs::symlink_metadata(dir) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(format!("{}: {e}", dir.display())),
        Ok(m) if !m.is_dir() || reparse(&m) => return Err(format!("{}: не своя папка, не трогаю", dir.display())),
        Ok(_) => {}
    }
    let rd = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    for e in rd {
        let e = e.map_err(|e| format!("{}: {e}", dir.display()))?;
        if e.file_name() == mark_name {
            continue;
        }
        let p = e.path();
        let r = match e.file_type() {
            Ok(t) if t.is_dir() || t.is_symlink() => std::fs::remove_dir_all(&p).or_else(|_| std::fs::remove_file(&p)),
            _ => std::fs::remove_file(&p),
        };
        r.map_err(|e| format!("{}: {e}", p.display()))?;
    }
    drop(held);
    match std::fs::remove_file(dir.join(mark_name)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(format!("{}: {e}", dir.display())),
        _ => {}
    }
    std::fs::remove_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))
}

/// How the stand-in gets the game's VPKs.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Vpks {
    /// Hard links (or file links); `near` tells a place on the game's own disk, for `other_disk`.
    Link { near: bool, other_disk: bool },
    /// Copies: about 0.9 GB for Garry's Mod, a few seconds on an SSD.
    Copy,
}

/// Builds the stand-in for `real` (…/garrysmod) with `extra` folders as addons. A VPK can only be hard-linked on its
/// own disk, and the temporary folder and the build's folder are often on another one (Steam library on D:), so the
/// places tried are: our temporary folder, a folder of ours in the Steam library that holds the game and at the root
/// of the game's disk (both outside the game's own tree), the build's work folder; and when no place takes links,
/// the temporary folder with the VPKs copied. The error of the last place tried when none takes it.
///
/// `WF_GAME_OTHER_DISK=1` makes links fail everywhere but on the game's disk, as they do when the game is on another
/// disk; `WF_GAME_DISK_DIR` stands for the folders on the game's disk. Both are for the checks of a one-disk machine.
pub fn make(real: &Path, extra: &[PathBuf], work: &Path) -> Result<StandIn, String> {
    sweep();
    let other_disk = std::env::var_os("WF_GAME_OTHER_DISK").is_some_and(|v| v == "1");
    let near = match std::env::var_os("WF_GAME_DISK_DIR") {
        Some(d) if !d.is_empty() => vec![PathBuf::from(d)],
        _ => game_disk_parents(real),
    };
    make_at(real, extra, work, temp_parent(), &near, other_disk)
}

fn make_at(real: &Path, extra: &[PathBuf], work: &Path, temp: Option<PathBuf>, near: &[PathBuf], other_disk: bool) -> Result<StandIn, String> {
    let pid = std::process::id();
    let names: Vec<String> = (0..NAMES).map(|n| format!("g{pid}-{n}")).collect();
    let link = |near| Vpks::Link { near, other_disk };
    let mut places: Vec<(PathBuf, Vec<String>, Vpks)> = Vec::new();
    places.extend(temp.iter().map(|t| (t.clone(), names.clone(), link(false))));
    places.extend(near.iter().map(|p| (p.clone(), names.clone(), link(true))));
    places.push((work.to_path_buf(), vec![DIR.to_string()], link(false)));
    let copy_at = temp.map(|t| (t, names.clone())).unwrap_or_else(|| (work.to_path_buf(), vec![DIR.to_string()]));
    places.push((copy_at.0, copy_at.1, Vpks::Copy));
    let mut why = String::from("нет места для папки");
    for (parent, names, vpks) in places {
        if matches!(vpks, Vpks::Link { near: true, .. }) {
            // made only when the places before it did not take the stand-in; left empty after
            let _ = std::fs::create_dir(&parent);
            if plain_dir(&parent) {
                sweep_named(&parent, MARK, our_name);
            }
        }
        let t0 = std::time::Instant::now();
        match make_with(real, extra, &parent, &names, vpks) {
            Ok(mut s) => {
                s.tidy_parent = matches!(vpks, Vpks::Link { near: true, .. });
                crate::wlog!("папка игры для сборки: {} ({vpks:?}, {} мс)", s.path().display(), t0.elapsed().as_millis());
                return Ok(s);
            }
            Err(e) => {
                crate::wlog!("папка игры для сборки в {}: {e}", parent.display());
                if matches!(vpks, Vpks::Link { near: true, .. }) && plain_dir(&parent) {
                    let _ = std::fs::remove_dir(&parent);
                }
                why = e;
            }
        }
    }
    Err(why)
}

/// `rh_gameview` in the Steam library that holds `real` (beside its `steamapps`) and at the root of its disk.
fn game_disk_parents(real: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(lib) = real.ancestors().find(|a| a.file_name().is_some_and(|n| n.eq_ignore_ascii_case("steamapps"))).and_then(Path::parent) {
        out.push(lib.join(TEMP_PARENT));
    }
    if let Some(root) = real.ancestors().last() {
        let p = root.join(TEMP_PARENT);
        if !out.contains(&p) {
            out.push(p);
        }
    }
    // never inside the game's folder itself
    out.retain(|p| !p.starts_with(real));
    out
}

/// %TEMP%/rh_gameview, made when missing; refused when it is a link.
fn temp_parent() -> Option<PathBuf> {
    let p = std::env::temp_dir().join(TEMP_PARENT);
    let _ = std::fs::create_dir(&p);
    plain_dir(&p).then_some(p)
}

/// A directory that is not a reparse point (junction, symlink, mount).
pub fn plain_dir(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok_and(|m| m.is_dir() && !reparse(&m))
}

fn reparse(m: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    {
        m.file_type().is_symlink()
    }
}

#[cfg(test)]
fn make_in(real: &Path, extra: &[PathBuf], parent: &Path, names: &[String]) -> Result<StandIn, String> {
    make_with(real, extra, parent, names, Vpks::Link { near: true, other_disk: false })
}

fn make_with(real: &Path, extra: &[PathBuf], parent: &Path, names: &[String], vpks: Vpks) -> Result<StandIn, String> {
    if !plain_dir(parent) {
        return Err(format!("{}: не папка", parent.display()));
    }
    for n in names {
        match Owned::create(parent, n, MARK) {
            Ok(s) => {
                fill(real, extra, s.path(), vpks)?;
                return Ok(s);
            }
            // someone else's: never touched, the next name is tried
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("{}: {e}", parent.join(n).display())),
        }
    }
    Err(format!("{}: все имена заняты", parent.display()))
}

/// Creates `p` and keeps it open with no sharing: while held, a sweep sees the job alive.
fn hold(p: &Path) -> std::io::Result<File> {
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        o.share_mode(0);
    }
    o.open(p)
}

/// The claim on a folder's mark when the mark is a plain file, older than a day and held by nobody: its job is gone.
/// The claim is held, without sharing, until the folder is removed.
pub fn claim(mark: &Path) -> Option<File> {
    let m = std::fs::symlink_metadata(mark).ok()?;
    if !m.is_file() || reparse(&m) {
        return None;
    }
    let mut o = std::fs::OpenOptions::new();
    o.write(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        o.share_mode(0).custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let f = o.open(mark).ok()?;
    let m = f.metadata().ok()?;
    let old = m.modified().ok().and_then(|t| t.elapsed().ok()).is_some_and(|a| a.as_secs() > STALE_SECS);
    (m.is_file() && !reparse(&m) && old).then_some(f)
}

/// Removes the folders in `parent` whose names `ours` accepts and whose mark can be claimed.
pub fn sweep_named(parent: &Path, mark_name: &'static str, ours: fn(&str) -> bool) {
    let Ok(rd) = std::fs::read_dir(parent) else { return };
    for e in rd.flatten() {
        let d = e.path();
        if !e.file_name().to_str().is_some_and(ours) || !plain_dir(&d) {
            continue;
        }
        if let Some(c) = claim(&d.join(mark_name)) {
            if let Err(e) = remove_owned(&d, parent, mark_name, Some(c)) {
                crate::wlog!("старая папка не убрана: {e}");
            }
        }
    }
}

/// A number as the generator writes it (no sign, no leading zero) and at most `max`.
pub fn field(s: &str, max: u128) -> bool {
    s.parse::<u128>().is_ok_and(|v| v <= max && v.to_string() == s)
}

/// `g<pid>-<n>`, the only names a stand-in in our temporary folder has.
fn our_name(n: &str) -> bool {
    let Some((pid, k)) = n.strip_prefix('g').and_then(|r| r.split_once('-')) else { return false };
    field(pid, u32::MAX.into()) && field(k, (NAMES - 1).into())
}

/// Stand-ins left in our temporary folder by builds cut short.
pub fn sweep() {
    let Some(parent) = temp_parent() else { return };
    sweep_named(&parent, MARK, our_name);
}

fn fill(real: &Path, extra: &[PathBuf], at: &Path, vpks: Vpks) -> Result<(), String> {
    let rd = std::fs::read_dir(real).map_err(|e| format!("{}: {e}", real.display()))?;
    for e in rd.flatten() {
        let (p, name) = (e.path(), e.file_name());
        let lower = name.to_string_lossy().to_ascii_lowercase();
        if p.is_dir() {
            if lower != "addons" {
                junction(&at.join(&name), &p)?;
            }
        } else if lower.ends_with(".vpk") {
            link_file(&p, &at.join(&name), vpks)?;
        } else if FILES.contains(&lower.as_str()) {
            std::fs::copy(&p, at.join(&name)).map_err(|e| format!("{}: {e}", p.display()))?;
        }
    }
    let addons = at.join("addons");
    std::fs::create_dir(&addons).map_err(|e| format!("{}: {e}", addons.display()))?;
    let mut taken = Vec::new();
    if let Ok(rd) = std::fs::read_dir(real.join("addons")) {
        for e in rd.flatten() {
            taken.push(e.file_name().to_string_lossy().to_ascii_lowercase());
            if e.path().is_dir() {
                junction(&addons.join(e.file_name()), &e.path())?;
            }
        }
    }
    // short names (every character counts against the compilers' 260), past any the game's addons already use
    let mut n = 0;
    for d in extra.iter().filter(|d| d.is_dir()) {
        let name = loop {
            n += 1;
            let name = format!("rh_{n:02}");
            if !taken.contains(&name) {
                break name;
            }
        };
        junction(&addons.join(name), d)?;
    }
    Ok(())
}

/// The compilers only read VPKs, so a hard link (same disk) shares the game's file; a file link needs Windows
/// developer mode.
fn link_file(from: &Path, to: &Path, vpks: Vpks) -> Result<(), String> {
    let near = match vpks {
        Vpks::Copy => return std::fs::copy(from, to).map(|_| ()).map_err(|e| format!("{}: {e}", from.display())),
        Vpks::Link { near, other_disk } => near || !other_disk,
    };
    if !near {
        return Err(format!("{} не связать с папкой сборки: она на другом диске", from.display()));
    }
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

/// The mount-point reparse data of a junction to `target` (an absolute path), from its UTF-16 as it is.
#[cfg(windows)]
fn junction_data(target: &Path) -> Result<Vec<u8>, String> {
    use std::os::windows::ffi::OsStrExt;
    const IO_REPARSE_TAG_MOUNT_POINT: u32 = 0xA000_0003;
    const MAX_REPARSE: usize = 16 * 1024;
    let mut path: Vec<u16> = target.as_os_str().encode_wide().map(|c| if c == u16::from(b'/') { u16::from(b'\\') } else { c }).collect();
    let verbatim: Vec<u16> = r"\\?\".encode_utf16().collect();
    if path.starts_with(&verbatim) {
        path.drain(..verbatim.len());
    }
    let mut sub: Vec<u16> = r"\??\".encode_utf16().collect();
    sub.extend(&path);
    let bytes = |w: &[u16]| w.iter().flat_map(|c| c.to_le_bytes()).collect::<Vec<u8>>();
    let (sub, print) = (bytes(&sub), bytes(&path));
    let data_len = 8 + sub.len() + 2 + print.len() + 2;
    if 8 + data_len > MAX_REPARSE {
        return Err(format!("путь длиннее {MAX_REPARSE} байт"));
    }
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
    Ok(b)
}

/// A directory junction made by the file system call itself (no shell between, so nothing in a path is expanded): no
/// rights needed, any local disk, and unlinking it never touches what it points to. The folder is made, opened
/// without following a reparse point, and checked through that handle to be a plain folder before it becomes the
/// link; the call itself refuses a folder that is not empty.
pub(crate) fn junction(link: &Path, target: &Path) -> Result<(), String> {
    let fail = |e: String| format!("{}: ссылка на {} не создалась: {e}", link.display(), target.display());
    let target = std::path::absolute(target).map_err(|e| fail(e.to_string()))?;
    std::fs::create_dir(link).map_err(|e| fail(e.to_string()))?;
    #[cfg(windows)]
    let r = (|| {
        use std::os::windows::fs::OpenOptionsExt;
        use std::os::windows::io::AsRawHandle;
        const FSCTL_SET_REPARSE_POINT: u32 = 0x0009_00A4;
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        const FILE_FLAG_BACKUP_SEMANTICS: u32 = 0x0200_0000;
        const GENERIC_WRITE: u32 = 0x4000_0000;
        const GENERIC_READ: u32 = 0x8000_0000;
        let data = junction_data(&target)?;
        let h = std::fs::OpenOptions::new()
            .access_mode(GENERIC_READ | GENERIC_WRITE)
            .share_mode(0)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS)
            .open(link)
            .map_err(|e| e.to_string())?;
        let m = h.metadata().map_err(|e| e.to_string())?;
        if !m.is_dir() || reparse(&m) {
            return Err("на месте папки уже не папка".to_string());
        }
        let mut got = 0u32;
        // SAFETY: a valid handle of the folder just made and checked, and a buffer of the stated length.
        let ok = unsafe { DeviceIoControl(h.as_raw_handle(), FSCTL_SET_REPARSE_POINT, data.as_ptr(), data.len() as u32, std::ptr::null_mut(), 0, &mut got, std::ptr::null_mut()) };
        if ok != 0 { Ok(()) } else { Err(std::io::Error::last_os_error().to_string()) }
    })();
    #[cfg(not(windows))]
    let r = std::fs::remove_dir(link).and_then(|_| std::os::unix::fs::symlink(&target, link)).map_err(|e| e.to_string());
    match r {
        Ok(()) if std::fs::symlink_metadata(link).is_ok_and(|m| reparse(&m)) => Ok(()),
        Ok(()) => {
            let _ = std::fs::remove_dir(link);
            Err(fail("не ссылка".into()))
        }
        Err(e) => {
            // only a plain empty folder is removed here, never a link someone put in its place
            if plain_dir(link) {
                let _ = std::fs::remove_dir(link);
            }
            Err(fail(e))
        }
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
            ("addons/rh_01/materials/theirs.vmt", "an addon named like ours"),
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
        // the game's own rh_01 keeps its name; the map's content takes the next one
        assert_eq!(std::fs::read_to_string(at.join("addons/rh_01/materials/theirs.vmt")).unwrap(), "an addon named like ours");
        assert_eq!(std::fs::read_to_string(at.join("addons/rh_02/materials/rh_map/ground.vmt")).unwrap(), "own");
        assert_eq!(std::fs::read_to_string(at.join("garrysmod_dir.vpk")).unwrap(), "vpk");
        assert!(at.join("gameinfo.txt").is_file() && !at.join("console.log").exists());
        // a sweep while the build runs cannot claim it, however old it looks
        assert!(claim(&at.join(MARK)).is_none());
        drop(s);
        assert!(!at.exists());
        assert_eq!((files_of(&real), files_of(&own)), before, "every file of the game and the map is still there");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The game on another disk: links to the temporary folder fail, the stand-in goes to the game's disk and that
    /// folder goes with it; with no place there, the VPKs are copied.
    #[test]
    fn a_game_on_another_disk_still_gets_its_stand_in() {
        let root = tmp("disk");
        let real = game(&root);
        let before = files_of(&real);
        let (temp, near, work) = (root.join("temp"), root.join("lib/rh_gameview"), root.join("work"));
        for d in [&temp, &work, &root.join("lib")] {
            std::fs::create_dir_all(d).unwrap();
        }
        let s = make_at(&real, &[], &work, Some(temp.clone()), std::slice::from_ref(&near), true).unwrap();
        assert_eq!(s.path().parent(), Some(near.as_path()));
        assert_eq!(std::fs::read_to_string(s.path().join("garrysmod_dir.vpk")).unwrap(), "vpk");
        assert_eq!(std::fs::read_to_string(s.path().join("materials/stock/a.vmt")).unwrap(), "stock");
        assert!(std::fs::read_dir(&temp).unwrap().next().is_none(), "the failed try left nothing in the temporary folder");
        drop(s);
        assert!(!near.exists(), "our folder on the game's disk goes with the stand-in");

        let s = make_at(&real, &[], &work, Some(temp.clone()), &[], true).unwrap();
        assert_eq!(s.path().parent(), Some(temp.as_path()));
        assert_eq!(std::fs::read_to_string(s.path().join("garrysmod_dir.vpk")).unwrap(), "vpk");
        let at = s.path().to_path_buf();
        drop(s);
        assert!(!at.exists());
        assert_eq!(files_of(&real), before, "the game is as it was");
        // the places on the game's disk are outside the game
        let p = game_disk_parents(Path::new(r"D:\SteamLibrary\steamapps\common\GarrysMod\garrysmod"));
        assert_eq!(p, vec![PathBuf::from(r"D:\SteamLibrary\rh_gameview"), PathBuf::from(r"D:\rh_gameview")]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn removal_never_goes_through_a_link() {
        let root = tmp("links");
        let real = game(&root);
        let before = files_of(&real);
        // a stand-in of junctions, one of them nested in a plain folder, and a hard link
        let parent = root.join("parent");
        let at = parent.join("g1-0");
        std::fs::create_dir_all(at.join("addons")).unwrap();
        std::fs::write(at.join(MARK), "").unwrap();
        junction(&at.join("materials"), &real.join("materials")).unwrap();
        junction(&at.join("addons/some_addon"), &real.join("addons/some_addon")).unwrap();
        junction(&at.join("whole_game"), &real).unwrap();
        std::fs::hard_link(real.join("garrysmod_dir.vpk"), at.join("garrysmod_dir.vpk")).unwrap();
        // the folder itself a link: refused, and the game behind it whole
        let alias = parent.join("g1-1");
        junction(&alias, &real).unwrap();
        assert!(remove_owned(&alias, &parent, MARK, None).is_err());
        // not in the parent it claims: refused
        assert!(remove_owned(&at, &root, MARK, None).is_err());
        assert!(at.exists());
        remove_owned(&at, &parent, MARK, None).unwrap();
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
        std::fs::create_dir_all(&parent).unwrap();
        let live = make_in(&real, &[], &parent, &["g1-0".into()]).unwrap();
        let mut dead = make_in(&real, &[], &parent, &["g1-1".into()]).unwrap();
        let dead_at = dead.path().to_path_buf();
        // both two days old by their marks
        let old = std::time::SystemTime::now() - std::time::Duration::from_secs(2 * STALE_SECS);
        for s in [&live, &dead] {
            s.mark().unwrap().set_modified(old).unwrap();
        }
        // a dead job: its mark released and its folder left behind
        dead.mark.take();
        std::mem::forget(dead);
        // not our exact name, or a mark that is a folder: never taken
        let mut strangers = Vec::new();
        for n in ["mine-1", "g1-0-1", "g1", "gx-1"] {
            let d = parent.join(n);
            std::fs::create_dir_all(&d).unwrap();
            std::fs::write(d.join(MARK), "").unwrap();
            File::options().write(true).open(d.join(MARK)).unwrap().set_modified(old).unwrap();
            strangers.push(d);
        }
        let odd = parent.join("g2-0");
        std::fs::create_dir_all(odd.join(MARK)).unwrap();
        sweep_named(&parent, MARK, our_name);
        assert!(live.path().exists(), "a job that runs is never swept");
        assert!(!dead_at.exists(), "an old stand-in nobody holds is swept");
        assert!(strangers.iter().all(|d| d.exists()) && odd.exists());
        drop(live);
        assert_eq!(files_of(&real), before);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn names_are_exact() {
        assert!(our_name("g123-0") && our_name("g1-49") && our_name("g4294967295-0"));
        assert!(!our_name("g123") && !our_name("g-1") && !our_name("g1-") && !our_name("g1-2-3") && !our_name("G1-2") && !our_name("g1-2 "));
        // only what the generator writes: no leading zero or sign, the slot below 50, the pid a u32
        for n in ["g01-0", "g1-00", "g1-07", "g+1-0", "g1-+0", "g1-50", "g4294967296-0", "g1-99999999999999999999999999999999999999999"] {
            assert!(!our_name(n), "{n}");
        }
    }

    #[test]
    fn junction_data_is_the_mount_point_layout() {
        let d = junction_data(Path::new(r"C:\Games\GarrysMod\garrysmod")).unwrap();
        assert_eq!(&d[..4], &0xA000_0003u32.to_le_bytes());
        let sub = r"\??\C:\Games\GarrysMod\garrysmod".encode_utf16().count() * 2;
        assert_eq!(u16::from_le_bytes([d[10], d[11]]) as usize, sub);
        assert_eq!(u16::from_le_bytes([d[4], d[5]]) as usize, d.len() - 8);
        // the verbatim prefix is dropped, %VAR% and non-ASCII kept as written
        let v = junction_data(Path::new(r"\\?\C:\a")).unwrap();
        assert_eq!(v.len(), junction_data(Path::new(r"C:\a")).unwrap().len());
        let p = junction_data(Path::new(r"C:\a%PATH%b\игра")).unwrap();
        let text = String::from_utf16_lossy(&p[16..].chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>());
        assert!(text.contains(r"C:\a%PATH%b\игра"));
        // longer than a reparse buffer holds: refused
        assert!(junction_data(&PathBuf::from(format!(r"C:\{}", "a".repeat(9000)))).is_err());
    }
}
