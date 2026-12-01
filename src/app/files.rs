//! Reading a map file before it is opened, and writing one that is not the generator's working copy:
//! the file itself, losslessly, with the previous version kept in the data folder.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use bevy::prelude::*;
use serde_json::{Value, json};

use crate::doc;
use crate::editor::Editor;

pub const DEFAULT_BACKUPS: usize = 30;

/// Why a file cannot be opened, in words for the owner; Ok carries its size.
pub fn check_vmf(path: &Path) -> Result<u64, String> {
    let shown = path.display();
    let meta = match std::fs::metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(format!("Файл не найден: {shown}")),
        Err(e) if e.kind() == std::io::ErrorKind::PermissionDenied => return Err(format!("Нет доступа к файлу: {shown}")),
        Err(e) => return Err(format!("Файл не читается: {shown} ({e})")),
    };
    if meta.is_dir() {
        return Err(format!("Это папка, а не файл карты: {shown}"));
    }
    let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    match ext.as_str() {
        "vmf" => {}
        "bsp" => return Err("Это собранная карта (.bsp) — игра её играет, а редактор открывает исходник карты, файл .vmf. Откройте .vmf этой карты; если его нет, можно разобрать .bsp обратно в .vmf сторонней программой BSPSource (получится близко к исходнику автора, но не он сам).".into()),
        "gma" => return Err("Это аддон Garry's Mod (.gma), а не карта. Карты внутри аддонов лежат собранными (.bsp), исходника .vmf там обычно нет: откройте .vmf карты, если он у вас есть.".into()),
        "vmx" => return Err("Это запасная копия Hammer (.vmx): сделайте копию с расширением .vmf и откройте её".into()),
        "" => return Err(format!("У файла нет расширения: открываются только карты .vmf ({shown})")),
        e => return Err(format!("Это не карта: открываются только файлы .vmf, а у этого файла .{e}")),
    }
    if meta.len() == 0 {
        return Err(format!("Файл пустой: {shown}"));
    }
    let bytes = std::fs::read(path).map_err(|e| match e.kind() {
        std::io::ErrorKind::PermissionDenied => format!("Нет доступа к файлу или он занят другой программой: {shown}"),
        _ => format!("Файл не читается: {shown} ({e})"),
    })?;
    if bytes.starts_with(b"VBSP") || bytes.iter().take(65536).any(|&b| b == 0) {
        return Err("Внутри не текст карты VMF, а двоичные данные: файл повреждён или это не карта".into());
    }
    let text = match String::from_utf8(bytes) {
        Ok(t) => t,
        Err(e) => {
            let at = e.utf8_error().valid_up_to();
            let line = e.as_bytes()[..at].iter().filter(|&&b| b == b'\n').count() + 1;
            return Err(format!(
                "В файле есть текст не в кодировке UTF-8 (строка {line}): такую карту пока нельзя открыть без потерь. Пересохраните её в Hammer с английскими именами"
            ));
        }
    };
    let world = text.lines().any(|l| l.trim() == "world" || l.trim() == "world{" || l.trim_start().starts_with("world "));
    doc::Doc::from_text(path.to_path_buf(), text).map_err(|e| format!("Файл повреждён: {}", parse_error_ru(&e)))?;
    if !world {
        return Err("В файле нет блока world: это не карта Hammer".into());
    }
    Ok(meta.len())
}

/// The VMF reader's messages in words.
pub fn parse_error_ru(e: &str) -> String {
    let (line, rest) = match e.strip_prefix("line ").and_then(|r| r.split_once(": ")) {
        Some((n, rest)) => (Some(n), rest),
        None => (None, e),
    };
    let at = line.map(|n| format!("строка {n}: ")).unwrap_or_default();
    if let Some(name) = rest.strip_prefix("'{' expected after ") {
        return format!("{at}после «{name}» нет «{{»");
    }
    if let Some(name) = rest.strip_prefix("block ").and_then(|r| r.strip_suffix(" is not closed")) {
        return format!("{at}блок «{name}» не закрыт — файл, похоже, обрезан");
    }
    format!("{at}{rest}")
}

pub fn backups_dir(map: &Path) -> PathBuf {
    let stem = map.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "map".into());
    std::env::var_os("WF_BACKUP_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| super::data::dir().join("backups"))
        .join(crate::catalog::copy_key(&stem, map))
}

/// Copies the file as it is now into `dir` as <stem>.<stamp>.vmf and keeps the newest `keep` copies.
pub fn backup(path: &Path, dir: &Path, keep: usize) -> Result<Option<PathBuf>, String> {
    if !path.exists() {
        return Ok(None);
    }
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let mut b = dir.join(format!("{stem}.{}.vmf", doc::chrono_stamp()));
    let mut k = 1;
    while b.exists() {
        k += 1;
        b = dir.join(format!("{stem}.{}-{k}.vmf", doc::chrono_stamp()));
    }
    std::fs::copy(path, &b).map_err(|e| format!("backup {}: {e}", b.display()))?;
    prune(dir, &stem, keep.max(1));
    Ok(Some(b))
}

fn prune(dir: &Path, stem: &str, keep: usize) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let prefix = format!("{stem}.");
    let mut v: Vec<(SystemTime, PathBuf)> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.file_name().map(|n| n.to_string_lossy().starts_with(&prefix)).unwrap_or(false) && p.extension().is_some_and(|e| e == "vmf"))
        .map(|p| (std::fs::metadata(&p).and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH), p))
        .collect();
    v.sort();
    while v.len() > keep {
        let _ = std::fs::remove_file(v.remove(0).1);
    }
}

/// Writes the open map to `target` (its own file or a new one), with a backup of what was there, and
/// makes the written text the new original. The editor then works on `target`.
pub fn write_doc(world: &mut World, target: &Path, keep: usize) -> Result<Value, String> {
    let (text, changed, changed_brushes) = {
        let ed = world.get_resource::<Editor>().ok_or("no map is open")?;
        let _s = bevy::log::info_span!("save_render").entered();
        if ed.doc.path == target {
            ed.doc.check_disk()?;
        }
        (ed.doc.render(), ed.doc.changed_ent_count(), ed.doc.changed_solid_count())
    };
    let backup = {
        let _s = bevy::log::info_span!("save_backup").entered();
        backup(target, &backups_dir(target), keep)?
    };
    {
        let _s = bevy::log::info_span!("save_write").entered();
        doc::write_atomic(target, &text, None)?;
    }
    let bytes = text.len();
    {
        let mut ed = world.resource_mut::<Editor>();
        ed.doc.disk = doc::stamp(target);
        ed.doc.path = target.to_path_buf();
        let _s = bevy::log::info_span!("save_rebase").entered();
        let before = ed.doc.epoch;
        ed.doc.rebase(text)?;
        ed.saved_revision = ed.revision;
        crate::ready::saved(before, ed.doc.epoch, ed.revision);
    }
    Ok(json!({
        "file": target.display().to_string(), "bytes": bytes, "changed_entities": changed, "changed_brushes": changed_brushes,
        "backup": backup.map(|b| b.display().to_string()),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rh_files_{name}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn reasons_in_words() {
        let d = tmp("check");
        assert!(check_vmf(&d.join("nope.vmf")).unwrap_err().starts_with("Файл не найден"));
        std::fs::write(d.join("a.bsp"), "VBSP").unwrap();
        assert!(check_vmf(&d.join("a.bsp")).unwrap_err().contains(".bsp"));
        std::fs::write(d.join("e.vmf"), "").unwrap();
        assert!(check_vmf(&d.join("e.vmf")).unwrap_err().starts_with("Файл пустой"));
        std::fs::write(d.join("bin.vmf"), [b'V', 0, 1, 2]).unwrap();
        assert!(check_vmf(&d.join("bin.vmf")).unwrap_err().contains("двоичные"));
        std::fs::write(d.join("cut.vmf"), "versioninfo\n{\n\"editorversion\" \"400\"\n}\nworld\n{\n\"id\" \"1\"\n").unwrap();
        let e = check_vmf(&d.join("cut.vmf")).unwrap_err();
        assert!(e.contains("не закрыт"), "{e}");
        std::fs::write(d.join("cp.vmf"), b"world\n{\n\"comment\" \"\xcf\xf0\xe8\"\n}\n").unwrap();
        assert!(check_vmf(&d.join("cp.vmf")).unwrap_err().contains("UTF-8"));
        std::fs::write(d.join("ok.vmf"), "world\n{\n\"id\" \"1\"\n\"classname\" \"worldspawn\"\n}\n").unwrap();
        assert!(check_vmf(&d.join("ok.vmf")).is_ok());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn backups_are_pruned() {
        let d = tmp("prune");
        let f = d.join("m.vmf");
        std::fs::write(&f, "world\n{\n}\n").unwrap();
        let bd = d.join("b");
        for _ in 0..5 {
            backup(&f, &bd, 3).unwrap();
        }
        assert_eq!(std::fs::read_dir(&bd).unwrap().count(), 3);
        let _ = std::fs::remove_dir_all(&d);
    }
}
