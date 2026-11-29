//! The editor's own log in %LOCALAPPDATA%/wfedit/wfedit.log (also on stderr) and the crash path:
//! a panic is written to the log, and `main` writes the autosave before the process ends.

use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

static FILE: Mutex<Option<std::fs::File>> = Mutex::new(None);

pub fn path() -> PathBuf {
    crate::catalog::cache_dir().join("wfedit.log")
}

/// Opens the log; the previous run's log is kept as wfedit.old.log.
pub fn init() {
    let p = path();
    let _ = std::fs::create_dir_all(p.parent().unwrap());
    // a second copy of the editor may be writing the same log, so it is only rotated when large
    if std::fs::metadata(&p).map(|m| m.len() > 4 << 20).unwrap_or(false) {
        let _ = std::fs::rename(&p, p.with_file_name("wfedit.old.log"));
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
    eprintln!("[wfedit] {s}");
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
    // messages the port answers in English for scripts; the interface says them in Russian
    const PLAIN: &[(&str, &str)] = &[
        ("select a brush first", "сначала выберите браш"),
        ("no brushes selected", "браши не выбраны"),
        ("no brush there", "в этой точке нет браша"),
        ("no faces selected", "грани не выбраны — щёлкните по грани"),
        ("no face there", "в этой точке нет грани"),
        ("nothing to copy", "нечего копировать — сначала выберите вещь"),
        ("nothing to focus on", "не на что смотреть — сначала выберите вещь"),
        ("nothing to look for", "нечего искать — выберите вещь"),
        ("select a prop first", "сначала выберите модель"),
        ("nothing to replace", "заменять нечего: среди выбранного нет моделей"),
        ("a group needs at least two", "для группы нужны хотя бы две вещи"),
        ("the selection has no bounds", "у выбранного нет размеров"),
        ("give a centre or select something", "сначала выберите вещь — от неё считается радиус"),
        ("nothing left after the split", "после разделения ничего не остаётся"),
        ("is not in the selection", "этот браш не входит в выбранное"),
        ("catalogue is still loading", "каталог ещё собирается — подождите несколько секунд"),
        ("catalogue is not loaded", "каталог ещё не готов"),
        ("tags are still being computed", "модели ещё размечаются — подождите"),
        ("the map is not loaded", "карта ещё не загружена"),
        ("map did not load", "карта не загрузилась"),
        ("no models to scatter", "в кисти нет моделей — выберите их в каталоге"),
        ("no world geometry", "у карты нет геометрии"),
        ("not drawn in time", "карта сверху не успела нарисоваться — попробуйте ещё раз"),
        ("only the working copy can be built", "собирается только рабочая копия карты"),
        ("no fixable problems", "для этих вещей нет исправлений — обновите список проблем"),
        ("nothing like the missing brushes", "рядом с прежним местом похожих брашей нет"),
        ("does not match this working copy", "этот вариант сделан для другой версии карты"),
        ("its brushes cannot be put back", "после сохранения браши этого варианта не вернуть, вернутся только вещи"),
        ("is a brush entity", "браши этого объекта не меняются"),
        ("not an editable brush", "этот браш не меняется (земля только для чтения)"),
        ("new entities cannot carry brushes", "новая вещь не может нести браши"),
        ("no material", "такого материала нет"),
        ("is not in the catalogue", "модели нет в каталоге"),
        ("skin(s)", "у модели нет такой окраски"),
        ("no window in this mode", "в этом режиме нет окна"),
        ("window shot was not saved", "снимок окна не сохранился"),
        ("density must be", "плотность — от 0 до 50 на квадрат 100×100"),
        ("radius must be", "радиус — от 1 до 8192"),
        ("scale must be", "размер — от 0,01 до 100"),
    ];
    if let Some((_, ru)) = PLAIN.iter().find(|(en, _)| l.contains(en)) {
        return (*ru).to_string();
    }
    if !e.chars().any(|c| ('а'..='я').contains(&c.to_lowercase().next().unwrap_or(c))) {
        // the English text stays in the log for whoever looks into it
        return "внутренняя ошибка — подробности в журнале wfedit.log".into();
    }
    e.to_string()
}

#[cfg(test)]
mod tests {
    use super::ru;

    #[test]
    fn interface_errors_read_in_russian() {
        for e in ["select a brush first", "the top-down map was not drawn in time", "nothing to copy", "variant «a» does not match this working copy: 3 of 9", "some new failure nobody mapped"] {
            let r = ru(e);
            assert!(r.chars().any(|c| ('а'..='я').contains(&c)), "{e} -> {r}");
        }
        assert_eq!(ru("уже по-русски"), "уже по-русски");
    }
}
