//! The stable entry point of an installed Rusty Hammer (`RustyHammer.exe` in the install folder).
//! Each install goes into its own `versions/<name>` folder and `current.txt` names the one to start,
//! so an update never has to overwrite the exe of a running copy: the new version starts next time.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::PathBuf;
use std::process::Command;

fn main() {
    let Some(root) = std::env::current_exe().ok().and_then(|p| p.parent().map(PathBuf::from)) else { return };
    let current = std::fs::read_to_string(root.join("current.txt")).unwrap_or_default();
    let dir = root.join(current.trim());
    let exe = dir.join("rusty-hammer.exe");
    if current.trim().is_empty() || !exe.is_file() {
        fail(&format!("Rusty Hammer не установлен полностью: нет файла\n{}\n\nЗапустите установку ещё раз.", exe.display()));
        return;
    }
    if let Err(e) = Command::new(&exe).args(std::env::args_os().skip(1)).current_dir(&dir).spawn() {
        fail(&format!("Не удалось запустить Rusty Hammer:\n{}\n\n{e}", exe.display()));
    }
}

#[cfg(windows)]
fn fail(text: &str) {
    #[link(name = "user32")]
    unsafe extern "system" {
        fn MessageBoxW(hwnd: *mut core::ffi::c_void, text: *const u16, caption: *const u16, kind: u32) -> i32;
    }
    let w = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
    let (t, c) = (w(text), w("Rusty Hammer"));
    const MB_ICONERROR: u32 = 0x10;
    // SAFETY: both strings are NUL-terminated and live through the call
    unsafe {
        MessageBoxW(core::ptr::null_mut(), t.as_ptr(), c.as_ptr(), MB_ICONERROR);
    }
}

#[cfg(not(windows))]
fn fail(text: &str) {
    eprintln!("{text}");
}
