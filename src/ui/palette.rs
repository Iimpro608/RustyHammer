//! «Найти команду» (Ctrl+K): everything the editor can do, in one list. The list is built from the tables the
//! rest of the interface is made of — commands, tool rows, settings rows, the guide, lessons, weather tiles,
//! layers — plus the few buttons that have no command ([`EXTRA`]), so a new command or setting is found here
//! without touching this file.
//!
//! Words are matched by meaning: the catalogue's dictionary with the editor's own words after it
//! (`palette_words.txt`) gives word forms, ё/е, the other keyboard layout, one typo and RU ↔ EN synonyms.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::OnceLock;

use bevy_egui::egui::{self, Sense, vec2};

use super::extra::Cx;
use super::theme::{self, ACCENT, ACCENT_BG, SURFACE, TEXT, TEXT_DIM, TEXT_FAINT};
use super::{Tab, Tool, UiState, browser, guide, toolgroups, windows};
use crate::actions::Action;
use crate::cmds::{self, Cmd, Need};
use crate::findwords::{self, Dict, QWord};
use crate::layers::Layer;
use crate::modes::{self, Mode};
use crate::settings::Settings;

// ------------------------------------------------------------------------------------------ what can be done

/// What choosing a line does.
pub enum Act {
    Cmd(Cmd),
    /// A row of the tool strip that takes its command in one of its modes («Крыша» of «Строить»).
    Tool(&'static toolgroups::ToolDef),
    Mode(Mode),
    Online(crate::collab::room::Pick, &'static str),
    Place(String),
    Bookmark(String),
    Structure(String),
    Model(String),
    Thing(u64),
    /// The settings window on this section.
    Setting(&'static str),
    /// The guide opened on this tool.
    Guide(&'static str),
    Lesson(String),
    Recent(PathBuf),
    Layer(Layer, bool),
    Visgroup(u64, bool),
    Weather(&'static str),
    Ui(Ui),
}

/// Buttons of menus and windows that are not commands.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ui {
    NewMap,
    ClearRecent,
    CheckMap,
    SendPack,
    ShareMap,
    BuildSettings,
    Bounds,
    WorkingCopy,
    RebuildCopy,
    BuildLog,
    BuildResult,
    BuildError,
    Things,
    Card,
    World,
    Catalog,
    OnMap,
    Resources,
    Arrange2d,
    PinLayers,
    AllLayers,
    OnlyMine(bool),
    Simple(bool),
    HintsAgain,
    Grid(u8),
    Angle(u8),
}

const GRIDS: [f32; 6] = [1.0, 4.0, 8.0, 16.0, 32.0, 64.0];
const ANGLES: [f32; 5] = [1.0, 5.0, 15.0, 45.0, 90.0];

/// When a button of [`EXTRA`] can be pressed.
#[derive(Clone, Copy, PartialEq)]
enum When {
    Always,
    /// Only on the user's own map, not on the working copy.
    Plain,
    WorkingCopy,
    NoDialog,
    BuildLog,
    BuildJob,
    BuildError,
}

struct Extra {
    id: &'static str,
    label: &'static str,
    place: &'static str,
    words: &'static str,
    ui: Ui,
    when: When,
}

const fn x(id: &'static str, label: &'static str, place: &'static str, words: &'static str, ui: Ui, when: When) -> Extra {
    Extra { id, label, place, words, ui, when }
}

/// Buttons that have no command of their own, with the place they are pressed in.
const EXTRA: &[Extra] = &[
    x("new_map", "Новая карта…", "Файл", "создать пустая чистая с нуля", Ui::NewMap, When::NoDialog),
    x("clear_recent", "Очистить список недавних карт", "Файл → Недавние", "забыть убрать", Ui::ClearRecent, When::Always),
    x("check_map", "Проверить карту…", "Файл", "проверка ошибки что помешает собрать утечка", Ui::CheckMap, When::Plain),
    x("send_pack", "Упаковать карту для отправки…", "Файл", "упаковать модели материалы звуки шахматка игроки bsp", Ui::SendPack, When::Plain),
    x("share_map", "Отдать карту товарищу…", "Файл", "поделиться друг один файл наборы", Ui::ShareMap, When::Plain),
    x("build_settings", "Настройки сборки…", "Файл", "сборка компиляция vbsp vvis vrad параметры", Ui::BuildSettings, When::Plain),
    x("bounds", "Границы мира…", "Файл", "границы край карты размер мира стены неба", Ui::Bounds, When::Always),
    x("working_copy", "Рабочая копия Вдовьего поля", "Файл", "вдовье поле рабочая копия открыть", Ui::WorkingCopy, When::WorkingCopy),
    x("rebuild_copy", "Пересобрать рабочую копию", "Файл", "вдовье поле рабочая копия испорчена заново генератор", Ui::RebuildCopy, When::WorkingCopy),
    x("build_log", "Открыть журнал последней сборки", "Сборка", "журнал лог ошибка сборки блокнот vbsp vvis vrad", Ui::BuildLog, When::BuildLog),
    x("build_result", "Окно сборки: чем кончилась последняя", "Сборка", "результат сборки ошибка готово", Ui::BuildResult, When::BuildJob),
    x("build_error", "Скопировать ошибку сборки", "Сборка", "ошибка журнал буфер сообщение", Ui::BuildError, When::BuildError),
    x("tab_things", "Вещи: каталог и то, что на карте", "Панель справа", "вкладка вещи каталог модели", Ui::Things, When::Always),
    x("tab_card", "Свойства: карточка выбранного", "Панель справа", "вкладка свойства карточка параметры выбранного", Ui::Card, When::Always),
    x("tab_world", "Мир: погода, луна, туман и небо", "Панель справа", "вкладка мир погода луна туман небо", Ui::World, When::Always),
    x("src_catalog", "Каталог моделей", "Панель справа → Вещи", "каталог модели поставить", Ui::Catalog, When::Always),
    x("src_map", "Вещи на карте: список", "Панель справа → Вещи", "на карте список стоит поставлено", Ui::OnMap, When::Always),
    x("src_own", "Ресурсы проекта: свои модели, материалы и звуки", "Панель справа → Вещи", "ресурсы свои файлы проект перетащить", Ui::Resources, When::Always),
    x("arrange_2d", "Разложить 2D-виды в ряд", "2D", "окна видов сверху спереди сбоку ряд", Ui::Arrange2d, When::Always),
    x("pin_layers", "Закрепить слои окном", "Слои", "окно слоёв на экране", Ui::PinLayers, When::Always),
    x("all_layers", "Показать все слои", "Слои", "включить все слои группы", Ui::AllLayers, When::Always),
    x("only_mine_on", "Только мои правки", "Слои", "мои правки изменения показать только", Ui::OnlyMine(true), When::Always),
    x("only_mine_off", "Показать не только мои правки", "Слои", "мои правки все вещи вернуть", Ui::OnlyMine(false), When::Always),
    x("simple_on", "Простой набор инструментов", "Верхняя панель", "простой самое нужное мало кнопок новичок", Ui::Simple(true), When::Always),
    x("simple_off", "Полный набор инструментов", "Верхняя панель", "полный все инструменты панели", Ui::Simple(false), When::Always),
    x("hints_again", "Показать все подсказки снова", "Настройки → Подсказки и обучение", "подсказки уроки предложения снова сбросить", Ui::HintsAgain, When::Always),
];

/// One line of the list.
pub struct Entry {
    /// Stays the same between frames and runs: «recently used» goes by it.
    pub id: String,
    pub act: Act,
    pub label: String,
    /// Where the same thing is found by hand: «Файл», «Настройки → Камера и мышь».
    pub place: String,
    pub words: String,
    pub keys: String,
    /// Why it cannot be done now; `None` when it can.
    pub why: Option<&'static str>,
    /// Added to the match: a line that only explains something comes after the one that does it.
    pub bias: i32,
    /// Found by its own search (catalogue models, a thing by number): shown with this score, not matched.
    pub forced: Option<i32>,
}

impl Entry {
    fn new(id: String, act: Act, label: impl Into<String>, place: impl Into<String>, words: impl Into<String>) -> Entry {
        Entry { id, act, label: label.into(), place: place.into(), words: words.into(), keys: String::new(), why: None, bias: 0, forced: None }
    }

    fn why(mut self, why: Option<&'static str>) -> Entry {
        self.why = why;
        self
    }

    pub fn ok(&self) -> bool {
        self.why.is_none()
    }
}

/// What the registry needs to know of the editor now.
pub struct Facts<'a> {
    pub settings: &'a Settings,
    pub mode: Mode,
    pub ready: bool,
    pub sel: usize,
    pub brushes: usize,
    pub props: usize,
    /// The open map is the user's own, not the working copy.
    pub plain: bool,
    pub wf: bool,
    pub dialog: bool,
    /// Path, name, whether the file is still there.
    pub recent: Vec<(PathBuf, String, bool)>,
    /// Id, title, what it is about.
    pub lessons: Vec<(String, String, String)>,
    pub layers_off: Vec<Layer>,
    pub visgroups: Vec<(u64, String, bool)>,
    pub only_mine: bool,
    pub grid: f32,
    pub angle: f32,
    pub build: crate::buildjob::Last,
}

impl<'a> Facts<'a> {
    pub fn new(settings: &'a Settings) -> Facts<'a> {
        Facts {
            settings,
            mode: Mode::All,
            ready: true,
            sel: 0,
            brushes: 0,
            props: 0,
            plain: true,
            wf: false,
            dialog: false,
            recent: Vec::new(),
            lessons: Vec::new(),
            layers_off: Vec::new(),
            visgroups: Vec::new(),
            only_mine: false,
            grid: 1.0,
            angle: 5.0,
            build: Default::default(),
        }
    }
}

const NEED_SEL: &str = "сначала выберите вещь или блок";
const NEED_PROP: &str = "сначала выберите модель";
const NEED_MAP: &str = "сначала откройте карту";

fn need_why(n: Need, ready: bool, sel: usize, props: usize) -> Option<&'static str> {
    match n {
        Need::Always => None,
        Need::Map => (!ready).then_some(NEED_MAP),
        Need::Sel => (!ready || sel == 0).then_some(if ready { NEED_SEL } else { NEED_MAP }),
        Need::SelProp => (!ready || props == 0).then_some(if ready { NEED_PROP } else { NEED_MAP }),
    }
}

const FILE_CMDS: [Cmd; 11] = [Cmd::FileOpen, Cmd::Save, Cmd::FileSaveAs, Cmd::FileVersion, Cmd::FileBackups, Cmd::FileExport, Cmd::FileImport, Cmd::Project, Cmd::FileClose, Cmd::About, Cmd::Build];
const VIEW_CMDS: [Cmd; 10] = [Cmd::Night, Cmd::Sky, Cmd::SkyPick, Cmd::GroundGrid, Cmd::Snap, Cmd::Daylight, Cmd::TerrainView, Cmd::Markers, Cmd::ShowAll, Cmd::LitGame];
const TOP_CMDS: [Cmd; 9] = [Cmd::Problems, Cmd::History, Cmd::Stats, Cmd::Minimap, Cmd::Legend, Cmd::Help, Cmd::Settings, Cmd::Keys, Cmd::Tour];

/// Where a command is found by hand.
fn cmd_place(c: Cmd) -> String {
    if let Some(t) = toolgroups::TOOLS.iter().find(|t| t.cmd == c && t.mode.is_none()) {
        return if t.group == toolgroups::Group::Opt { "Режим «Оптимизация»".to_string() } else { format!("Инструменты «{}»", t.group.label()) };
    }
    if FILE_CMDS.contains(&c) {
        return "Файл".into();
    }
    if VIEW_CMDS.contains(&c) {
        return "Вид".into();
    }
    if matches!(c, Cmd::ViewTop | Cmd::ViewFront | Cmd::ViewSide) {
        return "2D".into();
    }
    if c == Cmd::Bookmark {
        return "Места".into();
    }
    if TOP_CMDS.contains(&c) {
        return "Верхняя панель".into();
    }
    let d = cmds::def(c);
    if d.id.starts_with("sel.") || d.id.starts_with("brush.") {
        return "Меню выбранного".into();
    }
    super::keybind::GROUPS.iter().find(|g| super::keybind::in_group(d, g)).map_or(String::new(), |g| g.0.to_string())
}

/// Everything that does not depend on the map's own names: commands, tools, modes, settings, the guide,
/// lessons, recent maps, layers, weather and the buttons of [`EXTRA`].
pub fn collect(f: &Facts) -> Vec<Entry> {
    let mut out = Vec::new();
    for d in cmds::DEFS {
        if d.cmd == Cmd::Palette {
            continue;
        }
        let n = if cmds::brush_verb(d.cmd) { f.sel + f.brushes } else { f.sel };
        // a tool of another mode is found too, and taking it switches there
        let label = match modes::home_of_cmd(f.mode, d.cmd) {
            Some(m) => format!("{} — переключиться в режим «{}»", d.label, m.def().label),
            None => d.label.to_string(),
        };
        let about = guide::entry(d.id).map_or("", |e| e.about);
        let mut e = Entry::new(format!("cmd.{}", d.id), Act::Cmd(d.cmd), label, cmd_place(d.cmd), format!("{} {about}", d.words)).why(need_why(d.need, f.ready, n, f.props));
        e.keys = cmds::keys_text(d.cmd, f.settings);
        out.push(e);
    }
    // rows that take a command in one of its modes; a row with the command's own id is that command's line
    for t in toolgroups::TOOLS.iter().filter(|t| t.mode.is_some() && t.id != cmds::def(t.cmd).id) {
        let about = guide::entry(t.id).map_or("", |e| e.about);
        let words = format!("{} {} {about}", crate::mouse::words(t.hint), t.group.label());
        out.push(Entry::new(format!("tool.{}", t.id), Act::Tool(t), t.label, format!("Инструменты «{}»", t.group.label()), words).why((!f.ready).then_some(NEED_MAP)));
    }
    for m in modes::MODES.iter().filter(|m| m.mode != f.mode) {
        let mut e = Entry::new(format!("mode.{}", m.code), Act::Mode(m.mode), format!("Переключиться в режим «{}»", m.label), "Режимы работы", crate::mouse::words(&format!("режим работа {} {}", m.words, m.about)));
        e.keys = m.mode.key_text();
        out.push(e);
    }
    for x in EXTRA {
        let why = match x.when {
            When::Always => None,
            When::Plain => (!f.plain).then_some("есть только у своей карты, не у рабочей копии"),
            When::WorkingCopy => {
                if !f.wf {
                    continue;
                }
                None
            }
            When::NoDialog => f.dialog.then_some("сначала закройте открытое окно выбора файла"),
            When::BuildLog => (!f.build.log).then_some("карта ещё не собиралась"),
            When::BuildJob => (!f.build.job).then_some("последней сборки нет: соберите карту"),
            When::BuildError => (!f.build.error).then_some("последняя сборка прошла без ошибки"),
        };
        let why = why.or(match x.ui {
            Ui::Simple(on) if on == f.settings.simple => Some("уже включён"),
            Ui::OnlyMine(on) if on == f.only_mine => Some("уже так"),
            _ => None,
        });
        out.push(Entry::new(format!("ui.{}", x.id), Act::Ui(x.ui), x.label, x.place, x.words).why(why));
    }
    for (i, g) in GRIDS.iter().enumerate() {
        let on = (f.grid - g).abs() < 1e-3;
        out.push(Entry::new(format!("ui.grid.{g}"), Act::Ui(Ui::Grid(i as u8)), format!("Шаг сетки: {g}"), "Вид → Привязка", "сетка шаг привязка размер").why(on.then_some("уже такой")));
    }
    for (i, a) in ANGLES.iter().enumerate() {
        let on = (f.angle - a).abs() < 1e-3;
        out.push(Entry::new(format!("ui.angle.{a}"), Act::Ui(Ui::Angle(i as u8)), format!("Шаг поворота: {a}°"), "Вид → Привязка", "поворот угол шаг привязка градусы").why(on.then_some("уже такой")));
    }
    for (code, name) in windows::sections() {
        out.push(Entry::new(format!("sec.{code}"), Act::Setting(code), name, "Настройки", "раздел настроек"));
    }
    for r in windows::rows() {
        let words = format!("{} {}", r.words, crate::mouse::words(r.note));
        out.push(Entry::new(format!("set.{}", r.field), Act::Setting(r.sec), r.label, format!("Настройки → {}", r.sec_name), words));
    }
    for it in guide::items() {
        let about = guide::entry(it.id).map_or("", |e| e.about);
        let mut e = Entry::new(format!("guide.{}", it.id), Act::Guide(it.label), format!("Как пользоваться: {}", it.label), "Справочник", format!("{about} {}", it.group.map_or("", |g| g.label())));
        e.bias = -2;
        out.push(e);
    }
    for (id, title, about) in &f.lessons {
        out.push(Entry::new(format!("lesson.{id}"), Act::Lesson(id.clone()), format!("Урок «{title}»"), "Обучение", format!("{about} урок учиться")));
    }
    for (path, name, exists) in &f.recent {
        let e = Entry::new(format!("recent.{}", path.display()), Act::Recent(path.clone()), format!("Открыть «{name}»"), "Файл → Недавние", format!("недавняя карта открыть {}", path.display()));
        out.push(e.why((!exists).then_some("этого файла больше нет")));
    }
    for l in Layer::ALL {
        let off = f.layers_off.contains(&l);
        let label = if off { format!("Показать слой «{}»", l.label()) } else { format!("Скрыть слой «{}»", l.label()) };
        out.push(Entry::new(format!("layer.{}", l.code()), Act::Layer(l, off), label, "Слои", "слой показать скрыть"));
    }
    for (id, name, on) in &f.visgroups {
        crate::lang::keep(name);
        let label = if *on { format!("Скрыть группу Hammer «{name}»") } else { format!("Показать группу Hammer «{name}»") };
        out.push(Entry::new(format!("vis.{id}"), Act::Visgroup(*id, !on), label, "Слои → Группы из Hammer", "группа hammer visgroup показать скрыть"));
    }
    for p in crate::world::TILES.iter().filter_map(|c| crate::world::PRESETS.iter().find(|p| p.code == *c)) {
        out.push(Entry::new(format!("weather.{}", p.code), Act::Weather(p.code), format!("Погода: {}", p.title), "Мир → Погода", format!("{} погода время суток", p.about)).why((!f.ready).then_some(NEED_MAP)));
    }
    out.push(Entry::new("weather.from_file".into(), Act::Weather(crate::world::FROM_FILE), "Погода: как в файле", "Мир → Погода", "как записано в файле карты вернуть погода").why((!f.ready).then_some(NEED_MAP)));
    out
}

// ------------------------------------------------------------------------------------------ matching

const OWN_WORDS: &str = include_str!("palette_words.txt");

/// The catalogue's dictionary with the editor's words after it; the user's own catalogue words stay out.
pub fn dict() -> &'static Dict {
    static D: OnceLock<Dict> = OnceLock::new();
    D.get_or_init(|| Dict::parse(&format!("{}\n{OWN_WORDS}", findwords::BUILTIN)))
}

struct Tok {
    raw: String,
    key: String,
}

fn toks(s: &str) -> Vec<Tok> {
    findwords::tokens(s).into_iter().map(|raw| Tok { key: findwords::key(&raw), raw }).collect()
}

/// The words of one line, read once.
pub struct Doc {
    label: Vec<Tok>,
    rest: Vec<Tok>,
}

impl Doc {
    pub fn new(e: &Entry) -> Doc {
        let mut label = toks(&e.label);
        let mut rest = toks(&e.place);
        rest.extend(toks(&e.words));
        if crate::lang::en() {
            label.extend(toks(&crate::lang::tr(&e.label)));
            rest.extend(toks(&crate::lang::tr(&e.place)));
            rest.extend(toks(&crate::lang::tr(&e.words)));
        }
        Doc { label, rest }
    }
}

/// One word of the query with everything it may mean.
struct QW {
    /// As typed and as read (the other layout, transliteration), normalised.
    forms: Vec<String>,
    keys: Vec<String>,
    chars: Vec<Vec<char>>,
    /// Keys of the words that mean the same.
    alts: HashSet<String>,
    /// One letter: only a whole word of a name takes it.
    short: bool,
}

pub struct Query {
    words: Vec<QW>,
    /// Something was typed, even if every word of it was dropped.
    typed: bool,
}

/// Little words that say nothing on their own: «блоки в мир» is found by «блоки мир».
const STOP: &[&str] = &["в", "и", "с", "к", "у", "о", "а", "на", "по", "до", "из", "за", "от", "the", "a", "to", "of", "in", "on"];

fn qw(forms: Vec<String>, d: &Dict) -> QW {
    let mut all = forms.clone();
    let mut alts = HashSet::new();
    for f in &forms {
        let w = QWord::new(f, d);
        for x in &w.forms {
            if !all.contains(x) {
                all.push(x.clone());
            }
        }
        alts.extend(w.alternatives(d));
    }
    let short = all.iter().all(|f| f.chars().count() < 2);
    QW { keys: all.iter().map(|f| findwords::key(f)).collect(), chars: all.iter().map(|f| f.chars().collect()).collect(), forms: all, alts, short }
}

pub fn query(q: &str) -> Query {
    let d = dict();
    let mut words = Vec::new();
    let all: Vec<&str> = q.split_whitespace().collect();
    // a little word goes unless it is all there is; a single letter of them never stands alone either
    let drop = |f: &str| STOP.contains(&f) && (all.len() > 1 || f.chars().count() == 1);
    for w in &all {
        let n = findwords::norm(w);
        let parts = findwords::tokens(&n);
        // «;ehyfk» is «журнал» typed in the other layout: the sign is a letter there, so the whole word is read
        let other = findwords::other_layout(&n).map(|a| a.trim_matches(|c: char| !c.is_alphabetic()).to_string()).filter(|a| !a.is_empty() && a.chars().all(char::is_alphabetic));
        let lone = parts.len() == 1;
        if lone && drop(&parts[0]) {
            continue;
        }
        let known = lone && QWord::new(&parts[0], d).has_meaning();
        if let Some(o) = other.filter(|o| !known && !(lone && *o == parts[0])) {
            let forms: Vec<String> = std::iter::once(o).chain(parts.iter().filter(|_| lone).cloned()).filter(|f| !drop(f)).collect();
            if !forms.is_empty() {
                words.push(qw(forms, d));
            }
            continue;
        }
        for p in parts.into_iter().filter(|p| !drop(p)) {
            words.push(qw(vec![p], d));
        }
    }
    Query { words, typed: !q.trim().is_empty() }
}

impl Query {
    pub fn is_empty(&self) -> bool {
        !self.typed
    }
}

/// How well one word names a list of words: `top` for the word itself, less for its start, a word meaning
/// the same, a typo.
fn tier(w: &QW, toks: &[Tok], top: [i32; 4]) -> i32 {
    let mut best = 0;
    for t in toks {
        let s = if w.keys.contains(&t.key) || w.forms.contains(&t.raw) {
            top[0]
        } else if w.short || STOP.contains(&t.raw.as_str()) {
            0
        } else if w.forms.iter().any(|f| f.chars().count() >= 2 && t.raw.starts_with(f.as_str())) {
            top[1]
        } else if w.alts.contains(&t.key) {
            top[2]
        } else if t.raw.chars().count() >= 5 && w.chars.iter().any(|c| c.len() >= 5 && findwords::one_edit(c, &t.raw.chars().collect::<Vec<_>>())) {
            top[3]
        } else {
            0
        };
        best = best.max(s);
        if best == top[0] {
            break;
        }
    }
    best
}

/// Points of a line for the query, `None` when some word finds nothing in it. A word of the name counts most,
/// then a word of its place and other words, then a word meaning the same, then a typo.
pub fn rank(q: &Query, doc: &Doc) -> Option<i32> {
    if q.words.is_empty() {
        return None;
    }
    let mut total = 0;
    for w in &q.words {
        let s = if w.short { tier(w, &doc.label, [10, 0, 0, 0]) } else { tier(w, &doc.label, [10, 9, 6, 3]).max(tier(w, &doc.rest, [7, 6, 4, 1])) };
        if s == 0 {
            return None;
        }
        total += s;
    }
    if let (Some(w), Some(t)) = (q.words.first(), doc.label.first()) {
        if w.keys.contains(&t.key) || (!w.short && w.forms.iter().any(|f| f.chars().count() >= 2 && t.raw.starts_with(f.as_str()))) {
            total += 3;
        }
    }
    Some(total)
}

/// The lines the query finds, best first: by points, then what can be done now, then what was used lately.
/// An empty query lists everything, grouped by place, what was used lately on top.
pub fn find(entries: &[Entry], q: &Query, docs: &mut HashMap<String, Doc>, recent: &[String]) -> Vec<usize> {
    let used = |e: &Entry| recent.iter().position(|r| *r == e.id).map_or(0, |p| (recent.len() - p) as i32);
    if q.is_empty() {
        let mut order: Vec<usize> = (0..entries.len()).filter(|&i| entries[i].forced.is_none()).collect();
        let first_at: HashMap<&str, usize> = order.iter().rev().map(|&i| (entries[i].place.as_str(), i)).collect();
        order.sort_by_key(|&i| (-used(&entries[i]).signum(), -used(&entries[i]), first_at.get(entries[i].place.as_str()).copied().unwrap_or(i), i));
        return order;
    }
    let mut hits: Vec<(i32, bool, i32, usize)> = Vec::new();
    for (i, e) in entries.iter().enumerate() {
        let s = match e.forced {
            Some(s) => Some(s),
            None => {
                let key = format!("{}\u{1}{}\u{1}{}", e.label, e.place, e.words);
                let doc = docs.entry(key).or_insert_with(|| Doc::new(e));
                rank(q, doc).map(|s| s + e.bias)
            }
        };
        if let Some(s) = s {
            hits.push((s, e.ok(), used(e), i));
        }
    }
    hits.sort_by(|a, b| b.0.cmp(&a.0).then(b.1.cmp(&a.1)).then(b.2.cmp(&a.2)).then(a.3.cmp(&b.3)));
    hits.into_iter().map(|h| h.3).collect()
}

// ------------------------------------------------------------------------------------------ the window

/// The editor's state the palette reads besides [`Cx`].
pub struct More<'a> {
    pub session: &'a mut crate::app::Session,
    pub wf: bool,
}

const ROW_H: f32 = 36.0;
const HEAD_H: f32 = 22.0;
const RECENT_MAX: usize = 8;

fn facts<'a>(ctx: &egui::Context, cx: &'a Cx, ready: bool, more: &More) -> Facts<'a> {
    let sel = cx.sel.ids.len();
    let props = cx.sel.ids.iter().filter(|id| cx.ed.doc.get(**id).and_then(crate::scene::prop_model).is_some()).count();
    let lessons = ctx.data(|d| d.get_temp::<std::sync::Arc<Vec<(String, String, String)>>>(egui::Id::new(crate::lessons::TITLES))).map(|l| (*l).clone()).unwrap_or_default();
    Facts {
        settings: cx.settings,
        mode: cx.view.mode,
        ready,
        sel,
        brushes: cx.brush.map_or(0, |b| b.count),
        props,
        plain: more.session.mode == Some(crate::app::MapMode::Plain),
        wf: more.wf,
        dialog: more.session.dialog_open(),
        recent: more.session.recent.iter().take(12).map(|e| (e.path.clone(), e.name(), e.path.exists())).collect(),
        lessons,
        layers_off: cx.view.layers_off.iter().copied().collect(),
        visgroups: crate::visgroups::rows().into_iter().map(|g| (g.id, g.name, g.on)).collect(),
        only_mine: cx.view.only_mine,
        grid: cx.view.grid,
        angle: cx.view.angle_snap,
        build: crate::buildjob::last(),
    }
}

pub fn palette(ctx: &egui::Context, u: &mut UiState, cx: &mut Cx, ready: bool, mut more: More) {
    let Some(pal) = u.extra.palette.as_mut() else { return };
    let text = pal.query.clone();
    let mut entries = collect(&facts(ctx, cx, ready, &more));
    if !text.trim().is_empty() {
        crate::collab::room::menu_items(ctx, |mark, label, enabled, tip, pick| {
            let mut e = Entry::new(format!("online.{mark}"), Act::Online(pick, mark), label, "Онлайн", format!("править вместе общая правка сеть {tip}"));
            e.why = (!enabled).then_some("сейчас недоступно");
            entries.push(e);
        });
    }
    for (key, _, _) in &cx.places.0 {
        let l = crate::place_label(key);
        entries.push(Entry::new(format!("place.{key}"), Act::Place(key.clone()), l, "Места", "место перелететь телепорт"));
    }
    for b in &u.extra.bookmarks {
        crate::lang::keep(&b.name);
        entries.push(Entry::new(format!("bm.{}", b.name), Act::Bookmark(b.name.clone()), format!("Закладка: {}", b.name), "Места → Мои закладки", "закладка вид камера"));
    }
    if let Some(cat) = cx.cat {
        for n in cat.structures.keys() {
            crate::lang::keep(n);
            entries.push(Entry::new(format!("struct.{n}"), Act::Structure(n.clone()), format!("Постройка: {n}"), "Постройки карты", "постройка блоки здание имя").why((!ready).then_some(NEED_MAP)));
        }
        let qs = text.trim().to_lowercase();
        if qs.chars().count() >= 2 {
            if pal.models.0 != qs {
                let found: Vec<String> = cat.search(&qs, "", "", false).into_iter().take(8).map(|i| i.path.clone()).collect();
                pal.models = (qs.clone(), found);
            }
            for m in &pal.models.1 {
                let mut e = Entry::new(format!("model.{m}"), Act::Model(m.clone()), format!("Поставить: {}", cat.display(m)), "Каталог моделей", "");
                e.forced = Some(1);
                entries.push(e.why((!ready).then_some(NEED_MAP)));
            }
        }
    }
    if let Ok(id) = text.trim().trim_start_matches('№').parse::<u64>() {
        if cx.ed.doc.get(id).is_some() && cx.ed.doc.is_point(id) {
            let mut e = Entry::new(format!("thing.{id}"), Act::Thing(id), format!("№{id}: {}", super::overlay::title(cx.ed, cx.cat, id)), "На карте", "");
            e.forced = Some(50);
            entries.push(e);
        }
    }
    if pal.q.as_ref().is_none_or(|(t, _)| *t != text) {
        pal.q = Some((text.clone(), query(&text)));
    }
    let q = &pal.q.as_ref().expect("just set").1;
    let order = find(&entries, q, &mut pal.docs, &u.extra.pal_recent);
    let grouped = q.is_empty();
    let n_recent = if grouped { order.iter().take_while(|&&i| u.extra.pal_recent.contains(&entries[i].id)).count() } else { 0 };
    if pal.cur >= order.len() {
        pal.cur = order.len().saturating_sub(1);
    }
    let (down, up, pgdn, pgup, enter, esc) = ctx.input(|i| (i.key_pressed(egui::Key::ArrowDown), i.key_pressed(egui::Key::ArrowUp), i.key_pressed(egui::Key::PageDown), i.key_pressed(egui::Key::PageUp), i.key_pressed(egui::Key::Enter), i.key_pressed(egui::Key::Escape)));
    let last = order.len().saturating_sub(1);
    if down {
        pal.cur = (pal.cur + 1).min(last);
    }
    if up {
        pal.cur = pal.cur.saturating_sub(1);
    }
    if pgdn {
        pal.cur = (pal.cur + 10).min(last);
    }
    if pgup {
        pal.cur = pal.cur.saturating_sub(10);
    }
    let moved = down || up || pgdn || pgup;
    let mut chosen: Option<usize> = enter.then_some(pal.cur);
    let mut close = esc;
    let fresh = std::mem::take(&mut pal.fresh);
    let cur = pal.cur;
    egui::Window::new("Найти команду").constrain_to(theme::work_rect()).id(egui::Id::new("palette")).order(egui::Order::Foreground).title_bar(false).collapsible(false).resizable(false).fixed_size([560.0, 10.0]).anchor(egui::Align2::CENTER_TOP, vec2(0.0, 70.0)).show(ctx, |ui| {
        let pal = u.extra.palette.as_mut().expect("open");
        let r = ui.add(egui::TextEdit::singleline(&mut pal.query).hint_text("что сделать или найти: «журнал», «крыша», «ночь», «настройки мыши», «бочка», «№1234»").desired_width(f32::INFINITY));
        if fresh {
            r.request_focus();
        }
        if r.changed() {
            pal.cur = 0;
        }
        ui.add_space(4.0);
        if order.is_empty() {
            ui.label(theme::dim("Ничего не нашлось."));
        }
        let width = ui.available_width();
        egui::ScrollArea::vertical().id_salt("palette_list").max_height(theme::fit_h(460.0, 190.0)).auto_shrink([false, true]).show(ui, |ui| {
            ui.set_width(width);
            let mut head: Option<&str> = None;
            for (k, &i) in order.iter().enumerate() {
                let e = &entries[i];
                if grouped {
                    let h = if k < n_recent { "Недавние" } else { e.place.as_str() };
                    if head != Some(h) {
                        head = Some(h);
                        let (hr, _) = ui.allocate_exact_size(vec2(width, HEAD_H), Sense::hover());
                        let h = if h.is_empty() { "Прочее" } else { h };
                        ui.painter().text(hr.left_bottom() + vec2(6.0, -4.0), egui::Align2::LEFT_BOTTOM, h, egui::FontId::proportional(12.0), ACCENT);
                    }
                }
                let h = if grouped { 26.0 } else { ROW_H };
                let (rect, resp) = ui.allocate_exact_size(vec2(width, h), Sense::click());
                if let Act::Online(_, mark) = &e.act {
                    theme::mark(ctx, format!("palette:together:{mark}"), rect);
                }
                if k == cur {
                    ui.painter().rect_filled(rect, 3, ACCENT_BG);
                    if moved {
                        ui.scroll_to_rect(rect, None);
                    }
                } else if resp.hovered() {
                    ui.painter().rect_filled(rect, 3, SURFACE);
                }
                let keys_w = if e.keys.is_empty() { 0.0 } else { ui.painter().layout_no_wrap(e.keys.clone(), egui::FontId::proportional(11.5), TEXT_DIM).size().x + 16.0 };
                let text_rect = egui::Rect::from_min_max(rect.min, egui::pos2(rect.right() - keys_w, rect.bottom()));
                let p = ui.painter().with_clip_rect(text_rect.intersect(ui.clip_rect()));
                let col = if e.ok() { TEXT } else { TEXT_FAINT };
                if grouped {
                    p.text(rect.left_center() + vec2(8.0, 0.0), egui::Align2::LEFT_CENTER, &e.label, egui::FontId::proportional(13.5), col);
                } else {
                    p.text(rect.left_top() + vec2(8.0, 3.0), egui::Align2::LEFT_TOP, &e.label, egui::FontId::proportional(13.5), col);
                    let under = match e.why {
                        Some(w) if e.place.is_empty() => w.to_string(),
                        Some(w) => format!("{} · {w}", e.place),
                        None => e.place.clone(),
                    };
                    p.text(rect.left_bottom() + vec2(8.0, -3.0), egui::Align2::LEFT_BOTTOM, under, egui::FontId::proportional(11.5), TEXT_FAINT);
                }
                if !e.keys.is_empty() {
                    ui.painter().text(rect.right_center() - vec2(8.0, 0.0), egui::Align2::RIGHT_CENTER, &e.keys, egui::FontId::proportional(11.5), TEXT_DIM);
                }
                let resp = if grouped { if let Some(w) = e.why { resp.on_hover_text(w) } else { resp } } else { resp };
                if resp.clicked() {
                    chosen = Some(k);
                }
            }
        });
        ui.label(theme::faint("↑ ↓ — выбрать, Enter — сделать, Esc — закрыть"));
    });
    if let Some(k) = chosen {
        if let Some(e) = order.get(k).and_then(|&i| entries.into_iter().nth(i)) {
            if e.ok() {
                u.extra.pal_recent.retain(|r| *r != e.id);
                u.extra.pal_recent.insert(0, e.id.clone());
                u.extra.pal_recent.truncate(RECENT_MAX);
                run(ctx, u, cx, &mut more, e.act);
                close = true;
            }
        }
    }
    if close {
        u.extra.palette = None;
    }
}

fn run(ctx: &egui::Context, u: &mut UiState, cx: &mut Cx, more: &mut More, act: Act) {
    match act {
        Act::Cmd(c) => match modes::home_of_cmd(cx.view.mode, c) {
            // the switch puts down whatever is in hand, so the tool is taken after it
            Some(m) => {
                u.mode_req = Some(m);
                u.mode_then = Some(c);
            }
            None => u.extra.cmds.push(c),
        },
        // as «Показать» of the guide: the mode bar follows a tool taken this way into its own mode
        Act::Tool(t) => {
            u.extra.cmds.push(t.cmd);
            u.tg.mode_req = t.mode;
        }
        Act::Online(pick, _) => crate::collab::room::choose(ctx, pick),
        Act::Mode(m) => u.mode_req = Some(m),
        Act::Place(key) => cx.actions.push(Action::Teleport { name: Some(key) }),
        Act::Bookmark(n) => cx.actions.push(Action::Bookmark { save: None, go: Some(n), delete: None }),
        Act::Structure(n) => cx.actions.push(Action::Brush(crate::brushes::BrushReq { op: "select_named".into(), name: Some(n), ..Default::default() })),
        Act::Model(m) => {
            u.tool = Tool::Place(m);
            u.tab = Tab::Browser;
            u.browser.source = browser::Source::Catalog;
        }
        Act::Thing(id) => {
            cx.actions.push(Action::Select { ids: Some(vec![id]), add: false, remove: false, toggle: false, clear: false, min: None, max: None, exact: false });
            cx.actions.push(Action::Focus { ids: Some(vec![id]) });
        }
        Act::Setting(sec) => {
            windows::open_at(ctx, sec);
            u.settings_open = true;
        }
        Act::Guide(label) => ctx.data_mut(|d| {
            d.insert_temp(egui::Id::new("wf_open_guide"), true);
            d.insert_temp(egui::Id::new("wf_guide_query"), label.to_string());
        }),
        Act::Lesson(id) => ctx.data_mut(|d| {
            d.insert_temp(egui::Id::new(crate::lessons::ASK), id);
        }),
        Act::Recent(path) => cx.actions.push(Action::App(crate::app::AppReq::Open { path, force: false })),
        Act::Layer(l, show) => {
            let code = vec![l.code().to_string()];
            cx.actions.push(Action::Layers { show: show.then(|| code.clone()), hide: (!show).then_some(code), only: None, only_mine: None });
        }
        Act::Visgroup(id, show) => cx.actions.push(Action::Visgroups(crate::visgroups::VisReq { op: if show { "show" } else { "hide" }.into(), ids: Some(vec![id]) })),
        Act::Weather(code) => cx.actions.push(Action::World(crate::world::WorldReq { op: "preset".into(), preset: Some(code.into()), ..Default::default() })),
        Act::Ui(x) => run_ui(u, cx, more, x),
    }
}

fn run_ui(u: &mut UiState, cx: &mut Cx, more: &mut More, x: Ui) {
    use crate::app::AppReq;
    match x {
        Ui::NewMap => {
            more.session.new_map = true;
            more.session.new_map_error = None;
        }
        Ui::ClearRecent => cx.actions.push(Action::Recent(crate::app::RecentReq { remove: None, clear: true })),
        Ui::CheckMap => cx.actions.push(Action::Ready(crate::ready::ReadyReq { op: Some("open".into()) })),
        Ui::SendPack => cx.actions.push(Action::SendPack(crate::content::sendpack::SendReq { op: Some("open".into()) })),
        Ui::ShareMap => cx.actions.push(Action::Assets(crate::content::AssetsReq::ShareMap { path: None, whole_mine: false })),
        Ui::BuildSettings => super::buildset::open(),
        Ui::Bounds => crate::bounds::set_open(true),
        Ui::WorkingCopy => cx.actions.push(Action::App(AppReq::WorkingCopy { force: false, rebuild: false })),
        Ui::RebuildCopy => cx.actions.push(Action::App(AppReq::WorkingCopy { force: false, rebuild: true })),
        Ui::BuildLog => crate::buildjob::ask(crate::buildjob::Ask::Log),
        Ui::BuildResult => crate::buildjob::ask(crate::buildjob::Ask::Result),
        Ui::BuildError => crate::buildjob::ask(crate::buildjob::Ask::CopyError),
        Ui::Things => u.tab = Tab::Browser,
        Ui::Card => u.tab = Tab::Props,
        Ui::World => u.tab = Tab::World,
        Ui::Catalog | Ui::OnMap | Ui::Resources => {
            u.tab = Tab::Browser;
            u.browser.source = match x {
                Ui::Catalog => browser::Source::Catalog,
                Ui::OnMap => browser::Source::Map,
                _ => browser::Source::Project,
            };
        }
        Ui::Arrange2d => u.extra.ortho.arrange(),
        Ui::PinLayers => cx.settings.layers_pinned = true,
        Ui::AllLayers => {
            cx.actions.push(Action::Layers { show: Some(Layer::ALL.iter().map(|l| l.code().to_string()).collect()), hide: None, only: None, only_mine: Some(false) });
            cx.actions.push(Action::Visgroups(crate::visgroups::VisReq { op: "all".into(), ids: None }));
        }
        Ui::OnlyMine(on) => cx.actions.push(Action::Layers { show: None, hide: None, only: None, only_mine: Some(on) }),
        Ui::Simple(on) => cx.settings.simple = on,
        Ui::HintsAgain => {
            let s = &mut *cx.settings;
            s.lessons_offered.clear();
            s.daylight_hint_seen = false;
            s.hints = true;
            if s.lesson_offers == Some(false) {
                s.lesson_offers = Some(true);
            }
        }
        Ui::Grid(i) => cx.actions.push(Action::View { foliage: None, foliage_distance: None, snap: None, grid: Some(GRIDS[i as usize]), angle_snap: None }),
        Ui::Angle(i) => cx.actions.push(Action::View { foliage: None, foliage_distance: None, snap: None, grid: None, angle_snap: Some(ANGLES[i as usize]) }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn found(entries: &[Entry], q: &str) -> Vec<String> {
        let mut docs = HashMap::new();
        find(entries, &query(q), &mut docs, &[]).into_iter().map(|i| entries[i].id.clone()).collect()
    }

    fn registry(s: &Settings) -> Vec<Entry> {
        let mut f = Facts::new(s);
        f.lessons = vec![("look".into(), "Осмотреться".into(), "Камера и полёт".into())];
        f.build = crate::buildjob::Last { log: true, job: true, error: true };
        collect(&f)
    }

    fn near_top(entries: &[Entry], q: &str, id: &str, n: usize) {
        let got = found(entries, q);
        let at = got.iter().position(|g| g == id);
        assert!(at.is_some_and(|a| a < n), "«{q}» puts {id} at {at:?}; first: {:?}", &got[..got.len().min(8)]);
    }

    #[test]
    fn the_build_log_is_found_by_any_of_its_words() {
        let s = Settings::default();
        let e = registry(&s);
        for q in ["журнал", "журнала", "лог", "log", ";ehyfk", "журнал сборки", "открыть лог", "жрнал"] {
            near_top(&e, q, "ui.build_log", 3);
        }
    }

    #[test]
    fn tools_and_settings_are_found_by_word_forms_and_synonyms() {
        let s = Settings::default();
        let e = registry(&s);
        near_top(&e, "крышу", "tool.build.roof", 3);
        near_top(&e, "roof", "tool.build.roof", 3);
        near_top(&e, "настройки мыши", "set.mouse_sens", 3);
        near_top(&e, "save", "cmd.file.save", 3);
        near_top(&e, "сохранить", "cmd.file.save", 3);
        near_top(&e, "скомпилировать", "cmd.file.build", 3);
        near_top(&e, "горячие клавиши", "cmd.view.keys", 4);
        near_top(&e, "блоки друг в друге", "cmd.opt.overlap", 2);
        near_top(&e, "урок осмотреться", "lesson.look", 2);
        near_top(&e, "туман погода", "weather.misty_morning", 3);
        near_top(&e, "ytcnhjqrb", "cmd.view.settings", 3);
    }

    #[test]
    fn every_command_is_found_by_its_own_name() {
        let s = Settings::default();
        let e = registry(&s);
        for d in cmds::DEFS.iter().filter(|d| d.cmd != Cmd::Palette) {
            let got = found(&e, d.label);
            let id = format!("cmd.{}", d.id);
            assert!(got.iter().take(5).any(|g| *g == id), "«{}» does not find {id} near the top: {:?}", d.label, &got[..got.len().min(5)]);
        }
    }

    #[test]
    fn one_letter_does_not_flood_the_list() {
        let s = Settings::default();
        let e = registry(&s);
        for c in "абвгдеёжзийклмнопрстуфхцчшщэюяabcdefghijklmnopqrstuvwxyz".chars() {
            let got = found(&e, &c.to_string());
            assert!(got.len() <= 12, "«{c}» finds {}: {:?}", got.len(), &got[..got.len().min(12)]);
        }
    }

    #[test]
    fn an_empty_query_lists_everything_recent_first() {
        let s = Settings::default();
        let e = registry(&s);
        let mut docs = HashMap::new();
        let recent = vec!["cmd.view.night".to_string(), "ui.build_log".to_string()];
        let all = find(&e, &query(""), &mut docs, &recent);
        assert_eq!(all.len(), e.len());
        assert_eq!(e[all[0]].id, "cmd.view.night");
        assert_eq!(e[all[1]].id, "ui.build_log");
        // the rest keep together by place
        let places: Vec<&str> = all[2..].iter().map(|&i| e[i].place.as_str()).collect();
        let mut seen: Vec<&str> = Vec::new();
        for p in places {
            if seen.last() != Some(&p) {
                assert!(!seen.contains(&p), "place «{p}» is split");
                seen.push(p);
            }
        }
        assert!(e.len() > 3 * cmds::DEFS.len() / 2, "only {} lines", e.len());
    }

    #[test]
    fn what_cannot_be_done_stays_listed_after_what_can() {
        let s = Settings::default();
        let e = registry(&s);
        let got = found(&e, "удалить");
        let del = e.iter().find(|x| x.id == "cmd.sel.delete").unwrap();
        assert_eq!(del.why, Some(NEED_SEL));
        assert!(got.contains(&"cmd.sel.delete".to_string()));
    }
}
