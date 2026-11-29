//! Puts the program icon (assets/app/rusty_hammer.ico) into the Windows executables as resource 1.
//! The .res file is written by hand, so no resource compiler is needed; the MSVC linker takes it as is.

use std::path::PathBuf;

const RT_ICON: u16 = 3;
const RT_GROUP_ICON: u16 = 14;
const LANG_NEUTRAL: u16 = 0;

fn main() {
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
