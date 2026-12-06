//! Bakes the build identifier into the program and puts the program icon (assets/app/rusty_hammer.ico)
//! into the Windows executables as resource 1.
//! The .res file is written by hand, so no resource compiler is needed; the MSVC linker takes it as is.
//!
//! Build identifier (`WF_BUILD_ID` for the code, `WF_BUILD_TIME` yyyymmdd-hhmmss local, `WF_BUILD_KIND`):
//! - a published build: scripts/publish_dev.ps1 sets WF_BUILD_ID=<yyyymmdd-hhmmss>-<short hash> and names the
//!   folder with the same string; here it must name HEAD of a clean tree, or the build stops;
//! - a plain cargo build: dev-<short hash>, with -dirty when tracked files differ from HEAD or assets/ or
//!   scripts/ hold files git does not know (ignored ones do not count).

use std::path::PathBuf;
use std::process::Command;

const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;
const LANG_NEUTRAL: u16 = 0;

fn git(args: &[&str]) -> Option<String> {
    let o = Command::new("git").args(args).output().ok()?;
    o.status.success().then(|| String::from_utf8_lossy(&o.stdout).trim().to_string())
}

#[cfg(windows)]
fn local_stamp() -> String {
    #[repr(C)]
    #[derive(Default)]
    struct SysTime {
        y: u16,
        mo: u16,
        dow: u16,
        d: u16,
        h: u16,
        mi: u16,
        s: u16,
        ms: u16,
    }
    unsafe extern "system" {
        fn GetLocalTime(st: *mut SysTime);
    }
    let mut t = SysTime::default();
    // SAFETY: plain Win32 call filling a struct of the documented layout
    unsafe { GetLocalTime(&mut t) };
    let _ = (t.dow, t.ms);
    format!("{:04}{:02}{:02}-{:02}{:02}{:02}", t.y, t.mo, t.d, t.h, t.mi, t.s)
}

#[cfg(not(windows))]
fn local_stamp() -> String {
    // UTC off Windows
    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0) as i64;
    let (days, rem) = (secs.div_euclid(86400), secs.rem_euclid(86400));
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + (m <= 2) as i64;
    format!("{y:04}{m:02}{d:02}-{:02}{:02}{:02}", rem / 3600, rem / 60 % 60, rem % 60)
}

/// `<8 digits>-<6 digits>-<hex hash>`: the form of the folders in builds/dev.
fn published_form(id: &str) -> Option<(&str, &str)> {
    let (stamp, hash) = (id.get(..15)?, id.get(16..)?);
    let digits = |s: &str| s.bytes().all(|b| b.is_ascii_digit());
    let ok = id.as_bytes().get(15) == Some(&b'-')
        && digits(&stamp[..8])
        && stamp.as_bytes()[8] == b'-'
        && digits(&stamp[9..])
        && hash.len() >= 7
        && hash.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase());
    ok.then_some((stamp, hash))
}

fn build_id() {
    println!("cargo:rerun-if-env-changed=WF_BUILD_ID");
    // a new commit, a checkout or an edit of the sources gives a new identifier
    if let Some(dir) = git(&["rev-parse", "--git-dir"]) {
        println!("cargo:rerun-if-changed={dir}/HEAD");
        println!("cargo:rerun-if-changed={dir}/index");
    }
    if let Some(dir) = git(&["rev-parse", "--git-common-dir"]) {
        println!("cargo:rerun-if-changed={dir}/refs/heads");
        println!("cargo:rerun-if-changed={dir}/packed-refs");
    }
    println!("cargo:rerun-if-changed=src");
    println!("cargo:rerun-if-changed=Cargo.toml");
    let hash = git(&["rev-parse", "--short=7", "HEAD"]);
    // a new file in a folder the publisher copies would ship under a clean commit's name; ignored files do not count
    let tracked = git(&["status", "--porcelain", "--untracked-files=no"]);
    let shipped = git(&["status", "--porcelain", "--untracked-files=all", "--", "assets", "scripts"]);
    let dirty = tracked.zip(shipped).map(|(t, s)| !t.is_empty() || s.lines().any(|l| l.starts_with("??")));
    let given = std::env::var("WF_BUILD_ID").ok().filter(|s| !s.trim().is_empty());
    let (id, time, kind) = match given {
        Some(id) => {
            let id = id.trim().to_string();
            let Some((stamp, h)) = published_form(&id) else {
                panic!("WF_BUILD_ID={id}: expected <yyyymmdd>-<hhmmss>-<short hash>, the name of the build folder");
            };
            let head = hash.clone().unwrap_or_else(|| panic!("WF_BUILD_ID={id}: git cannot name HEAD of this tree"));
            if !head.starts_with(h) && !h.starts_with(head.as_str()) {
                panic!("WF_BUILD_ID={id} names commit {h}, but this tree is at {head}");
            }
            if dirty != Some(false) {
                panic!("WF_BUILD_ID={id}: the tree has uncommitted changes, or new files in assets/ or scripts/; a published build is made from a commit");
            }
            let stamp = stamp.to_string();
            (id, stamp, "published")
        }
        None => {
            let h = hash.unwrap_or_else(|| "unknown".into());
            let id = if dirty == Some(true) { format!("dev-{h}-dirty") } else { format!("dev-{h}") };
            (id, local_stamp(), "dev")
        }
    };
    println!("cargo:rustc-env=WF_BUILD_ID={id}");
    println!("cargo:rustc-env=WF_BUILD_TIME={time}");
    println!("cargo:rustc-env=WF_BUILD_KIND={kind}");
}

/// A build with access keys gets the key server's public signing key, address and certificate fingerprint
/// from the environment (printed by `rh-license pubkey`). Without the public key it would accept nothing, so
/// the build stops instead.
fn license() {
    for v in ["RH_LICENSE_PUBKEY", "RH_LICENSE_SERVER", "RH_LICENSE_FP"] {
        println!("cargo:rerun-if-env-changed={v}");
    }
    if std::env::var_os("CARGO_FEATURE_LICENSED").is_none() {
        return;
    }
    let get = |v: &str| std::env::var(v).unwrap_or_default().trim().to_string();
    let hex = |s: &str, n: usize| s.len() == n && s.bytes().all(|b| b.is_ascii_hexdigit());
    let key = get("RH_LICENSE_PUBKEY").to_ascii_lowercase();
    if !hex(&key, 64) {
        panic!("--features licensed needs RH_LICENSE_PUBKEY: 64 hex digits, as `rh-license pubkey` prints them");
    }
    let fp = get("RH_LICENSE_FP").to_ascii_lowercase().replace(' ', "");
    if !fp.is_empty() && !hex(&fp, 64) {
        panic!("RH_LICENSE_FP: 64 hex digits, as `rh-license pubkey` prints them");
    }
    println!("cargo:rustc-env=RH_LICENSE_PUBKEY={key}");
    println!("cargo:rustc-env=RH_LICENSE_SERVER={}", get("RH_LICENSE_SERVER"));
    println!("cargo:rustc-env=RH_LICENSE_FP={fp}");
}

/// `icons_embedded.rs`: a table of (id, bytes) of every `assets/icons/<id>.svg`, built into the program as the
/// fallback for a missing icon folder (see `icons::EMBEDDED`).
fn embed_icons() {
    let dir = PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").unwrap()).join("assets/icons");
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut files: Vec<PathBuf> = std::fs::read_dir(&dir)
        .map(|rd| rd.flatten().map(|e| e.path()).collect())
        .unwrap_or_default();
    files.retain(|p| p.extension().is_some_and(|x| x == "svg") && !p.file_name().unwrap().to_string_lossy().starts_with('_'));
    files.sort();
    let mut out = String::from("&[\n");
    for p in &files {
        let id = p.file_stem().unwrap().to_string_lossy();
        println!("cargo:rerun-if-changed={}", p.display());
        out.push_str(&format!("    ({id:?}, include_bytes!({:?}) as &[u8]),\n", p.display().to_string()));
    }
    out.push(']');
    std::fs::write(PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("icons_embedded.rs"), out).unwrap();
}

fn main() {
    build_id();
    license();
    embed_icons();
    let ico = PathBuf::from("assets/app/rusty_hammer.ico");
    println!("cargo:rerun-if-changed={}", ico.display());
    println!("cargo:rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") || std::env::var("CARGO_CFG_TARGET_ENV").as_deref() != Ok("msvc") {
        return;
    }
    let data = match std::fs::read(&ico) {
        Ok(d) => d,
        Err(e) => {
            println!("cargo:warning=no program icon: {}: {e}", ico.display());
            return;
        }
    };
    let res = match res_from_ico(&data) {
        Ok(r) => r,
        Err(e) => {
            println!("cargo:warning=no program icon: {e}");
            return;
        }
    };
    let out = PathBuf::from(std::env::var("OUT_DIR").unwrap()).join("rusty_hammer.res");
    std::fs::write(&out, res).unwrap();
    println!("cargo:rustc-link-arg-bins={}", out.display());
}

fn u16_at(b: &[u8], i: usize) -> u16 {
    u16::from_le_bytes([b[i], b[i + 1]])
}

fn u32_at(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}

/// One resource: header with numeric type and name, then the data padded to four bytes.
fn entry(out: &mut Vec<u8>, kind: u16, name: u16, flags: u16, data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(&32u32.to_le_bytes());
    out.extend_from_slice(&[0xff, 0xff]);
    out.extend_from_slice(&kind.to_le_bytes());
    out.extend_from_slice(&[0xff, 0xff]);
    out.extend_from_slice(&name.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&flags.to_le_bytes());
    out.extend_from_slice(&LANG_NEUTRAL.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(data);
    while out.len() % 4 != 0 {
        out.push(0);
    }
}

fn res_from_ico(ico: &[u8]) -> Result<Vec<u8>, String> {
    if ico.len() < 6 || u16_at(ico, 0) != 0 || u16_at(ico, 2) != 1 {
        return Err("not an .ico file".into());
    }
    let n = u16_at(ico, 4) as usize;
    if ico.len() < 6 + n * 16 {
        return Err("truncated .ico".into());
    }
    let mut out = Vec::new();
    // a .res file starts with an empty entry
    out.extend_from_slice(&[0, 0, 0, 0, 32, 0, 0, 0, 0xff, 0xff, 0, 0, 0xff, 0xff, 0, 0]);
    out.extend_from_slice(&[0u8; 16]);
    let mut group = Vec::new();
    group.extend_from_slice(&0u16.to_le_bytes());
    group.extend_from_slice(&1u16.to_le_bytes());
    group.extend_from_slice(&(n as u16).to_le_bytes());
    for k in 0..n {
        let e = 6 + k * 16;
        let size = u32_at(ico, e + 8) as usize;
        let off = u32_at(ico, e + 12) as usize;
        let img = ico.get(off..off + size).ok_or("icon image outside the file")?;
        let id = (k + 1) as u16;
        // moveable, pure, discardable
        entry(&mut out, RT_ICON, id, 0x1010, img);
        group.extend_from_slice(&ico[e..e + 4]);
        group.extend_from_slice(&ico[e + 4..e + 8]);
        group.extend_from_slice(&(size as u32).to_le_bytes());
        group.extend_from_slice(&id.to_le_bytes());
    }
    entry(&mut out, RT_GROUP_ICON, 1, 0x1030, &group);
    Ok(out)
}
