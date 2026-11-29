//! The editor's own log in %LOCALAPPDATA%/RustyHammer/rusty-hammer.log (also on stderr) and the crash path:
//! a panic is written to the log, and `main` writes the autosave before the process ends.

use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

static FILE: Mutex<Option<std::fs::File>> = Mutex::new(None);

pub fn path() -> PathBuf {
    crate::catalog::cache_dir().join("rusty-hammer.log")
}

/// Opens the log; the previous run's log is kept as rusty-hammer.old.log.
pub fn init() {
    let p = path();
    let _ = std::fs::create_dir_all(p.parent().unwrap());
    // a second copy of the editor may be writing the same log, so it is only rotated when large
    if std::fs::metadata(&p).map(|m| m.len() > 4 << 20).unwrap_or(false) {
        let _ = std::fs::rename(&p, p.with_file_name("rusty-hammer.old.log"));
    }
    if let Ok(f) = std::fs::OpenOptions::new().create(true).append(true).open(&p) {
        *FILE.lock().unwrap() = Some(f);
    }
    std::panic::set_hook(Box::new(|info| {
        let loc = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
        let msg = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| s.to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "panic".into());
        line(&format!("СБОЙ: {msg} ({loc})"));
        crate::crash_autosave();
        line(&format!("{}", std::backtrace::Backtrace::force_capture()));
        // Bevy stops the schedule after a panic but the window and the port thread stay up
        std::process::exit(101);
    }));
    line(&format!("запуск {}", crate::doc::chrono_stamp()));
}

pub fn line(s: &str) {
    eprintln!("[rusty-hammer] {s}");
    if let Ok(mut g) = FILE.lock() {
        if let Some(f) = g.as_mut() {
            let _ = writeln!(f, "{} [{}] {s}", crate::doc::chrono_stamp(), std::process::id());
            let _ = f.flush();
        }
    }
}

#[macro_export]
macro_rules! wlog {
    ($($t:tt)*) => { $crate::log::line(&format!($($t)*)) };
}

/// Plain-language Russian for the errors the owner can run into; the control port keeps the original text.
pub fn ru(e: &str) -> String {
    let l = e.to_ascii_lowercase();
    let file = e.split(':').next().unwrap_or("").trim();
    if l.contains("nothing selected") {
        return "ничего не выбрано".into();
    }
    if l.contains("no such file") || l.contains("not found") || l.contains("os error 2") || l.contains("os error 3") {
        return format!("файл не найден: {file}");
    }
    if l.contains("os error 5") || l.contains("access is denied") || l.contains("os error 32") {
        return format!("файл занят другой программой или нет прав на запись: {file}");
    }
    if l.contains("has no $staticprop") {
        return "у модели нет $staticprop — как prop_static она встанет в позу привязки; нужен prop_dynamic".into();
    }
    if l.contains("unsaved changes") {
        return "есть несохранённые изменения — сначала сохраните".into();
    }
    if l.contains("displacement") {
        return "смещения (рельеф) редактор показывает, но не меняет — правка в Hammer".into();
    }
    if l.contains("brush") && l.contains("read-only") {
        return "браши в этом редакторе не меняются".into();
    }
    if l.contains("not the working copy") {
        return "на месте сохраняется только рабочая копия карты".into();
    }
    if l.contains("edits.py save failed") {
        return "карта записана, но правки не записались — подробности в окне отчёта и в журнале".into();
    }
    if l.contains("a build is already running") {
        return "сборка уже идёт".into();
    }
    if l.contains("view centre does not point at the ground") {
        return "в центре экрана нет земли".into();
    }
    if l.contains("no ground") {
        return "под точкой нет земли".into();
    }
    if l.contains("top-down map was not drawn") {
        return "карта сверху не успела нарисоваться — попробуйте ещё раз".into();
    }
    if l.contains("only the working copy can be built") {
        return "собрать в игру можно только рабочую копию Вдовьего поля".into();
    }
    if l.contains("nothing to focus on") {
        return "не на что навести камеру".into();
    }
    if l.contains("catalogue is still loading") || l.contains("tags are still being computed") {
        return "каталог ещё собирается — подождите немного".into();
    }
    if l.contains("nothing to undo") {
        return "отменять нечего".into();
    }
    if l.contains("nothing to redo") {
        return "повторять нечего".into();
    }
    e.to_string()
}

/// For the status line: `ru`, and when no Russian wording is known the English text stays in the log only.
pub fn ru_ui(e: &str) -> String {
    let t = ru(e);
    if t.chars().any(|c| matches!(c, 'а'..='я' | 'А'..='Я' | 'ё' | 'Ё')) {
        t
    } else {
        "действие не выполнено, подробности в журнале программы".into()
    }
}
