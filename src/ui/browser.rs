//! One panel for things: the model catalogue and what already stands on the map, with the same search,
//! tag filters and three views.

use std::collections::{BTreeMap, HashMap, HashSet};

use bevy_egui::egui::{self, Color32, Rect, Sense, TextureId, vec2};

use super::theme::{self, ACCENT, ACCENT_BG, SURFACE, SURFACE_HI, TEXT, TEXT_DIM};
use super::{Tool, UiState, select_one};
use crate::actions::{Action, Actions};
use crate::catalog::{Catalog, LoadState, TagFilter};
use crate::editor::{self, Ents, Selection};
use crate::icons::{self, Icon};
use crate::names;
use crate::tagger;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Source {
    Catalog,
    Map,
    /// The project's own folder.
    Project,
}

impl Source {
    fn index(self) -> usize {
        match self {
            Source::Catalog => 0,
            Source::Map => 1,
            Source::Project => 2,
        }
    }

    fn from_index(k: usize) -> Source {
        [Source::Catalog, Source::Map, Source::Project][k.min(2)]
    }
}

/// The catalogue grid's room in the side panel, as of the last frame: what it showed, one row of it, and what
/// the folded lines take when they are shown.
#[derive(Clone, Copy, Default)]
struct Room {
    grid_h: f32,
    row_h: f32,
    extra_h: f32,
    folded: bool,
}

const ROOM: &str = "wf_cat_room";

const OWN_TAB: (Icon, &str, &str) = (Icon::Folder, "Ресурсы", "Свои модели, материалы и звуки проекта: перетащите файлы в окно");

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum View {
    Large,
    Small,
    Rows,
}

impl View {
    pub fn code(self) -> &'static str {
        match self {
            View::Large => "large",
            View::Small => "small",
            View::Rows => "rows",
        }
    }
}

/// Things standing on the map, one row per model (or per class for entities without a model).
#[derive(Clone)]
pub struct MapGroup {
    pub key: String,
    pub model: Option<String>,
    pub title: String,
    pub sub: String,
    pub icon: Icon,
    pub tint: Color32,
    pub ids: Vec<u64>,
    pub kind: Option<&'static str>,
}

pub struct BrowserUi {
    pub source: Source,
    pub view: View,
    pub search: String,
    /// "", "fav" or "recent".
    pub quick: String,
    pub show_hidden: bool,
    pub filter: TagFilter,
    pub show_filters: bool,
    pub expanded: HashSet<String>,
    /// Picking a model to put in place of the selected ones.
    pub replace_for: bool,
    /// Model whose tags and name are being edited.
    pub tag_edit: Option<String>,
    pub name_buf: String,
    cat_key: Option<(String, String, bool, Vec<String>, u64, String)>,
    /// Only models of this pack (its title, «Набор «Двери»»); empty — from everywhere.
    pub pack: String,
    pub(crate) cat_rows: Vec<String>,
    /// Tile labels beside `cat_rows`: like labels are numbered, «Стол из дерева 2».
    pub(crate) cat_labels: Vec<String>,
    counts: HashMap<String, usize>,
    map_key: Option<(u64, usize, u64)>,
    map_groups: Vec<MapGroup>,
    map_view_key: Option<(String, Vec<String>, u64, u64)>,
    map_rows: Vec<usize>,
    /// Groups as shown: the expression filter keeps only the matching ids of each.
    map_shown: Vec<MapGroup>,
    /// The search field takes the keyboard on the next frame.
    pub focus_search: bool,
    /// Error of an expression typed in the map search.
    expr_error: Option<String>,
    kit_new: String,
    /// The model a new kit is being named for.
    pub kit_for: Option<String>,
    kit_focus: bool,
    /// The catalogue's tiles are shown large over the 3D view; the panel keeps the search and filters.
    pub big: bool,
    /// The rows changed: the large catalogue starts again from its top.
    big_top: bool,
    /// The large catalogue was closed by a model taken from it: it comes back, at the same place, once that model
    /// is placed or placing is given up.
    pub big_back: bool,
}

impl Default for BrowserUi {
    fn default() -> Self {
        Self {
            source: Source::Catalog,
            view: View::Large,
            search: String::new(),
            quick: String::new(),
            show_hidden: false,
            filter: TagFilter::default(),
            show_filters: false,
            expanded: HashSet::new(),
            replace_for: false,
            tag_edit: None,
            name_buf: String::new(),
            cat_key: None,
            pack: String::new(),
            cat_rows: Vec::new(),
            cat_labels: Vec::new(),
            counts: HashMap::new(),
            map_key: None,
            map_groups: Vec::new(),
            map_view_key: None,
            map_rows: Vec::new(),
            map_shown: Vec::new(),
            focus_search: false,
            expr_error: None,
            kit_new: String::new(),
            kit_for: None,
            kit_focus: false,
            big: false,
            big_top: false,
            big_back: false,
        }
    }
}

/// Tint of an entity's icon: its own colour for lights and sprites, a fixed one per kind otherwise.
pub fn ent_tint(e: &crate::doc::Ent) -> Color32 {
    let c = e.class().to_ascii_lowercase();
    let rgb = |k: &str, d: [u8; 3]| -> Color32 {
        let v: Vec<f32> = e.get(k).unwrap_or("").split_whitespace().filter_map(|x| x.parse().ok()).collect();
        if v.len() >= 3 {
            let lift = |x: f32| (x.clamp(0.0, 255.0) * 0.75 + 64.0).min(255.0) as u8;
            Color32::from_rgb(lift(v[0]), lift(v[1]), lift(v[2]))
        } else {
            Color32::from_rgb(d[0], d[1], d[2])
        }
    };
    match c.as_str() {
        "light" | "light_spot" | "light_dynamic" => rgb("_light", [255, 220, 150]),
        "env_sprite" | "env_glow" => rgb("rendercolor", [255, 230, 190]),
        _ => kind_tint(names::icon_of(&c, e.get("model").is_some())),
    }
}

pub fn kind_tint(icon: Icon) -> Color32 {
    match icon {
        Icon::EntLight | Icon::EntSpot | Icon::EntSun => Color32::from_rgb(255, 214, 140),
        Icon::EntFire => Color32::from_rgb(255, 150, 80),
        Icon::EntSound => Color32::from_rgb(130, 184, 255),
        Icon::EntSoundscape => Color32::from_rgb(120, 210, 220),
        Icon::EntSprite => Color32::from_rgb(255, 232, 190),
        Icon::EntSpawn => Color32::from_rgb(140, 220, 140),
        Icon::EntParticles | Icon::EntFog | Icon::EntSmoke | Icon::EntSteam => Color32::from_rgb(190, 196, 210),
        Icon::EntSpark => Color32::from_rgb(255, 226, 120),
        Icon::EntCubemap => Color32::from_rgb(170, 214, 240),
        _ => Color32::from_gray(205),
    }
}

/// Kind tag that a model-less entity counts as, for the kind filter.
fn class_kind(class: &str) -> Option<&'static str> {
    let c = class.to_ascii_lowercase();
    (c.starts_with("light") || c == "env_fire" || c == "env_sprite" || c == "env_glow").then_some("kind_light")
}

pub fn build_map_groups(ed: &editor::Editor, cat: Option<&Catalog>) -> Vec<MapGroup> {
    let mut by: BTreeMap<String, MapGroup> = BTreeMap::new();
    for (id, e) in ed.doc.points() {
        let model = e.get("model").filter(|m| m.ends_with(".mdl")).map(crate::vfs::normalize);
        let class = e.class().to_string();
        let key = match &model {
            Some(m) => m.clone(),
            None => {
                let (_, d) = names::title(e, |_| None);
                let lc = class.to_ascii_lowercase();
                // soundscapes and sprites differ by what they play or show; the rest by class only
                if lc.starts_with("env_soundscape") || lc == "ambient_generic" || lc == "env_sprite" { format!("{class}:{d}") } else { class.clone() }
            }
        };
        let g = by.entry(key.clone()).or_insert_with(|| {
            let (kind, detail) = names::title(e, |m| cat.and_then(|c| c.own_name(m)));
            let (title, sub) = match &model {
                Some(m) => {
                    let disp = cat.map(|c| c.display(m)).unwrap_or_else(|| names::short(m));
                    (disp, m.clone())
                }
                None => {
                    let lc = class.to_ascii_lowercase();
                    if !detail.is_empty() && (lc.starts_with("env_soundscape") || lc == "ambient_generic" || lc == "env_sprite") {
                        (format!("{kind}: {detail}"), class.clone())
                    } else {
                        (kind, class.clone())
                    }
                }
            };
            let icon = names::icon_of(&class, model.is_some());
            MapGroup { key, model: model.clone(), title, sub, icon, tint: ent_tint(e), ids: Vec::new(), kind: if model.is_none() { class_kind(&class) } else { None } }
        });
        g.ids.push(id);
    }
    let mut v: Vec<MapGroup> = by.into_values().collect();
    v.sort_by(|a, b| b.ids.len().cmp(&a.ids.len()).then(a.title.cmp(&b.title)));
    v
}

fn tile(ui: &mut egui::Ui, size: egui::Vec2, thumb: Option<TextureId>, fallback: Option<(Icon, Color32)>, label: Option<&str>, badge: Option<&str>, selected: bool, fav: bool, set: &icons::IconSet) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let bg = if selected {
        ACCENT_BG
    } else if resp.hovered() {
        SURFACE_HI
    } else {
        SURFACE
    };
    ui.painter().rect_filled(rect, theme::RADIUS, bg);
    if selected {
        ui.painter().rect_stroke(rect, theme::RADIUS, egui::Stroke::new(1.5, ACCENT), egui::StrokeKind::Inside);
    }
    let side = if label.is_some() { size.x - 8.0 } else { size.x - 6.0 };
    let img = Rect::from_min_size(rect.min + vec2((size.x - side) / 2.0, (size.x - side) / 2.0), vec2(side, side));
    match (thumb, fallback) {
        (Some(id), _) => {
            ui.painter().image(id, img, Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
        }
        (None, Some((icon, tint))) => {
            ui.painter().rect_filled(img, 3, Color32::from_rgb(30, 32, 35));
            let s = side * 0.42;
            icons::paint(ui.painter(), Rect::from_center_size(img.center(), vec2(s, s)), icon, tint, set);
        }
        (None, None) => {
            ui.painter().rect_filled(img, 3, Color32::from_rgb(30, 32, 35));
        }
    }
    if let Some(l) = label {
        // «Бочка · из дерева»: the kind on the first line, what tells like things apart under it
        let (top, under) = match l.split_once(" · ") {
            Some((a, b)) => (a, Some(b)),
            None => (l, None),
        };
        let w = size.x - 8.0;
        let col = if selected { TEXT } else { Color32::from_gray(205) };
        let y = if under.is_some() { rect.bottom() - 24.0 } else { rect.bottom() - 15.0 };
        let g = elided(ui, top, 11.5, w, col);
        ui.painter().galley(egui::pos2(rect.center().x - g.size().x / 2.0, y - g.size().y / 2.0), g, col);
        if let Some(b) = under {
            let g = elided(ui, b, 10.5, w, TEXT_DIM);
            ui.painter().galley(egui::pos2(rect.center().x - g.size().x / 2.0, rect.bottom() - 10.0 - g.size().y / 2.0), g, TEXT_DIM);
        }
    }
    if fav {
        icons::paint(ui.painter(), Rect::from_center_size(img.right_top() + vec2(-9.0, 9.0), vec2(12.0, 12.0)), Icon::Favorite, ACCENT, set);
    }
    if let Some(b) = badge {
        let g = ui.painter().layout_no_wrap(b.to_string(), egui::FontId::proportional(11.5), TEXT);
        let br = Rect::from_min_size(img.left_top() + vec2(4.0, 4.0), g.size() + vec2(8.0, 3.0));
        ui.painter().rect_filled(br, 8, Color32::from_black_alpha(190));
        ui.painter().galley(br.min + vec2(4.0, 1.5), g, TEXT);
    }
    resp
}

/// One line of text cut with «…» to fit `w` points, by measured width.
fn elided(ui: &egui::Ui, s: &str, size: f32, w: f32, col: Color32) -> std::sync::Arc<egui::Galley> {
    // cut the words that will be shown: a cut Russian name no longer matches its English entry
    let s = &*crate::lang::tr(s);
    let font = egui::FontId::proportional(size);
    let g = ui.painter().layout_no_wrap(s.to_string(), font.clone(), col);
    if g.size().x <= w {
        return g;
    }
    let chars: Vec<char> = s.chars().collect();
    let (mut lo, mut hi) = (0, chars.len());
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let t: String = chars[..mid].iter().collect::<String>() + "…";
        if ui.painter().layout_no_wrap(t, font.clone(), col).size().x <= w {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    ui.painter().layout_no_wrap(chars[..lo].iter().collect::<String>() + "…", font, col)
}

/// Tooltip body of a catalogue model: name, file, tags.
fn model_tip(ui: &mut egui::Ui, cat: &Catalog, path: &str, set: &icons::IconSet, action: &str, query: &str) {
    ui.label(egui::RichText::new(cat.display(path)).strong());
    // a model shown for what it is rather than for its name says what matched
    if let Some(w) = cat.why(path, query) {
        let r = ui.label(theme::faint(w));
        theme::mark(ui.ctx(), "tip:why", r.rect);
    }
    ui.label(theme::dim(path));
    if let Some(i) = cat.item(path) {
        ui.label(theme::dim(format!("{} · {}", i.cat_label, if i.static_prop { "prop_static" } else { "prop_dynamic, нет $staticprop" })));
        ui.label(theme::dim(format!("откуда: {}", i.pack_title)));
    }
    let tags = cat.tags_of(path);
    if !tags.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            for t in &tags {
                let icon = Icon::from_id(t);
                let _ = theme::chip(ui, set, icon, &tagger::label(t), None, false);
            }
        });
    }
    if let Some(a) = cat.tags.get(path) {
        if !a.surfaceprop.is_empty() {
            ui.label(theme::faint(format!("материал (звук шагов и ударов): {}", surface_ru(&a.surfaceprop))));
        }
    }
    ui.label(theme::faint(crate::cmds::fill(action)));
}

#[allow(clippy::too_many_arguments)]
pub fn panel(
    ui: &mut egui::Ui,
    u: &mut UiState,
    actions: &mut Actions,
    cat: Option<&mut Catalog>,
    tex: &HashMap<String, TextureId>,
    ed: Option<&editor::Editor>,
    ents: &Ents,
    sel: &Selection,
) {
    if u.simple {
        // search, the kind of thing, favourites and recent ones; kits stay in the full layout
        if u.browser.quick.starts_with("kit:") {
            u.browser.quick.clear();
        }
        u.browser.show_hidden = false;
        // material and size picked in the full layout stay: they show as removable chips
    }
    header(ui, u);
    let set = &u.icons;
    ui.add_space(2.0);
    if u.browser.source == Source::Project {
        super::resources::panel(ui, u, actions, cat, tex, sel);
        return;
    }
    // search and filter switch
    let active_filters = u.browser.filter.on.len();
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(18.0, 24.0), Sense::hover());
        icons::paint(ui.painter(), Rect::from_center_size(r.center(), vec2(14.0, 14.0)), Icon::Search, TEXT_DIM, set);
        let hint = if u.browser.source == Source::Catalog { crate::cmds::fill("Поиск: бочка, дерево, barrel… ({key:view.search})") } else { "Модель, класс, имя или z<0 & class=prop_static".to_string() };
        let w = ui.available_width() - if u.simple { 34.0 } else { 66.0 };
        let r = ui.add(egui::TextEdit::singleline(&mut u.browser.search).hint_text(hint).desired_width(w).min_size(vec2(0.0, if u.simple { 28.0 } else { 0.0 })));
        theme::mark(ui.ctx(), "cat:search", r.rect);
        if std::mem::take(&mut u.browser.focus_search) {
            r.request_focus();
        }
        if u.browser.source == Source::Map {
            r.on_hover_text("Условия: class, model, name, x, y, z, scale, skin, layer, mine или любой ключ;\nсравнения = != ~ (содержит) !~ > < >= <=; несколько — через & или «и».\nНапример: model~oak & scale>1.2");
        }
        if theme::icon_button_sized(ui, set, Icon::Clear, "Очистить поиск и фильтры", false, !u.browser.search.is_empty() || active_filters > 0, 24.0).clicked() {
            u.browser.search.clear();
            u.browser.filter.on.clear();
        }
        if u.simple {
            return;
        }
        let tip = if active_filters > 0 { format!("Фильтры по меткам: включено {active_filters}") } else { "Фильтры по меткам: вид, материал, размер".into() };
        let r = theme::icon_button_sized(ui, set, Icon::Filter, &tip, u.browser.show_filters || active_filters > 0, true, 24.0);
        theme::mark(ui.ctx(), "filter:toggle", r.rect);
        if active_filters > 0 {
            ui.painter().circle_filled(r.rect.right_top() + vec2(-3.0, 3.0), 6.0, ACCENT);
            ui.painter().text(r.rect.right_top() + vec2(-3.0, 3.0), egui::Align2::CENTER_CENTER, active_filters.to_string(), egui::FontId::proportional(9.5), Color32::BLACK);
        }
        if r.clicked() {
            u.browser.show_filters = !u.browser.show_filters;
        }
    });

    // a short panel (a large interface) gives the first row of models its room before the lines around it
    // (objects and own sets, favourites, where models come from, which set): those fold while the grid would
    // show less than one row, and come back when the room they take is there again. A lesson step pointing
    // into the catalogue keeps them all.
    let room = ui.ctx().data(|d| d.get_temp::<Room>(egui::Id::new(ROOM))).unwrap_or_default();
    let fold = room.row_h > 0.0
        && !crate::lessons::points_into(ui.ctx(), "cat:")
        && !crate::lessons::points_into(ui.ctx(), "quick:")
        && if room.folded { room.grid_h - room.extra_h < room.row_h } else { room.grid_h < room.row_h };
    let mut extra_h = 0.0;

    // what is not a model is there before the models are read
    if u.browser.source == Source::Catalog && !fold {
        let top = ui.cursor().top();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            let r = theme::chip(ui, set, Some(Icon::GroupObjects), "Объекты игры", None, u.tool == Tool::Thing).on_hover_text("То, что нужно игре и не модель: где появляется игрок, оружие, аптечки, существа, двери и кнопки, зоны, надписи — и любой объект игры");
            theme::mark(ui.ctx(), "cat:game", r.rect);
            if r.clicked() {
                u.tool = Tool::Thing;
            }
            let n = crate::prefab::items().len();
            let r = theme::chip(ui, set, Some(Icon::Prefabs), "Мои заготовки", (n > 0).then_some(n), matches!(u.tool, Tool::Prefab(_))).on_hover_text("То, что вы запомнили сами: выберите на карте вещи или блоки и нажмите в карточке «Сохранить как заготовку»");
            theme::mark(ui.ctx(), "cat:prefabs", r.rect);
            if r.clicked() {
                u.tool = Tool::Prefab(String::new());
            }
        });
        extra_h += ui.cursor().top() - top;
    }
    let Some(cat) = cat else {
        ui.label(theme::dim("Каталог появится после загрузки карты."));
        return;
    };
    let mut retry = false;
    match &cat.state {
        LoadState::Exporting(_, t) => {
            let r = ui.horizontal(|ui| {
                ui.spinner();
                ui.label(theme::dim(format!("Собираю каталог моделей… {:.0} с", t.elapsed().as_secs_f32())));
            });
            theme::mark(ui.ctx(), "browser:collecting", r.response.rect);
            if cat.first_build {
                ui.label(theme::faint("Первый запуск: программа просматривает модели игры и пакетов. Обычно это меньше минуты, потом каталог открывается сразу."));
            }
            return;
        }
        LoadState::Failed(e) => {
            ui.colored_label(theme::ERROR, crate::catalog::failure_text(e));
            let r = ui.button("Повторить");
            theme::mark(ui.ctx(), "browser:retry", r.rect);
            retry = r.clicked();
            egui::CollapsingHeader::new("Подробности").id_salt("cat_err").show(ui, |ui| {
                egui::ScrollArea::vertical().max_height(160.0).show(ui, |ui| ui.label(egui::RichText::new(e.as_str()).monospace().size(11.0)));
            });
        }
        LoadState::Ready => {
            // where the models come from, in one line; a failed packs export is said here with its «Повторить»
            if (u.browser.source == Source::Catalog && !fold) || cat.export_error.is_some() {
                let line = cat.sources().iter().map(|(k, n)| format!("{k} {n}")).collect::<Vec<_>>().join(" · ");
                let top = ui.cursor().top();
                ui.horizontal_wrapped(|ui| {
                    if !fold {
                        let r = ui
                            .label(theme::faint(format!("Откуда модели: {line}")))
                            .on_hover_text("Всё это уже можно ставить на карту, ничего не загружая.\nПакеты проекта — подключённые к проекту папки и mount.cfg.\nАддоны и мастерская — garrysmod/addons и подписки мастерской Steam.\nСтандартные игры — модели Garry's Mod и Half-Life 2, есть у всех.\nСвои — файлы, добавленные во вкладке «Ресурсы».");
                        theme::mark(ui.ctx(), "browser:sources", r.rect);
                    }
                    if let Some(e) = cat.export_error.clone() {
                        ui.label(theme::dim(if fold { "Пакеты проекта не собраны" } else { "· пакеты проекта не собраны" })).on_hover_text(crate::catalog::failure_text(&e));
                        let r = ui.small_button("Повторить").on_hover_text("Собрать каталог пакетов ещё раз");
                        theme::mark(ui.ctx(), "browser:retry", r.rect);
                        retry = r.clicked();
                    }
                });
                if !fold {
                    extra_h += ui.cursor().top() - top;
                }
            }
        }
    }

    if retry {
        cat.start_export();
    }
    if !cat.ready() {
        return;
    }

    if u.simple && u.browser.source == Source::Catalog {
        // «Избранное» or «Недавние» picked keeps its row, as a picked set does
        if !fold || !u.browser.quick.is_empty() {
            let top = ui.cursor().top();
            if let Some(q) = quick_simple(ui, set, &u.browser.quick, cat.kits.keys().next().map(|s| s.as_str())) {
                u.browser.quick = q;
            }
            if !fold {
                extra_h += ui.cursor().top() - top;
            }
        }
        if let Some(p) = kinds(ui, set, &u.browser) {
            // a kind replaces the kind only; material and size picked in the full layout stay
            u.browser.filter.on.retain(|t| !t.starts_with("kind_"));
            if let Some(t) = p {
                u.browser.filter.on.insert(t);
            }
        }
    } else if u.browser.source == Source::Catalog {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            for (code, icon, text) in [("", None, "Все"), ("fav", Some(Icon::Favorite), "Избранное"), ("recent", Some(Icon::Recent), "Недавние")] {
                let r = theme::chip(ui, set, icon, text, None, u.browser.quick == code);
                theme::mark(ui.ctx(), format!("quick:{}", if code.is_empty() { "all" } else { code }), r.rect);
                if r.clicked() {
                    u.browser.quick = code.to_string();
                }
            }
            for (name, list) in &cat.kits {
                let code = format!("kit:{name}");
                let on = u.browser.quick == code;
                let r = theme::chip(ui, set, Some(Icon::Kit), name, Some(list.len()), on).on_hover_text(crate::cmds::fill("Мой набор; {mouse:right} — строить из него, рассыпать кистью или удалить"));
                theme::mark(ui.ctx(), format!("kit:set:{name}"), r.rect);
                if r.clicked() {
                    u.browser.quick = if on { String::new() } else { code.clone() };
                }
                r.context_menu(|ui| {
                    let b = ui.button("Строить из набора (клавиши 1–9)");
                    theme::mark(ui.ctx(), "kit:menu:bar", b.rect);
                    if b.clicked() {
                        super::kitbar::open(Some(name.clone()));
                        ui.close();
                    }
                    if ui.button("Рассыпать весь набор кистью").clicked() {
                        u.scatter.models = list.clone();
                        u.tool = Tool::Scatter;
                        ui.close();
                    }
                    if ui.button("Удалить набор").clicked() {
                        actions.push(Action::Kit { name: Some(name.clone()), add: None, remove: None, delete: true });
                        if on {
                            u.browser.quick.clear();
                        }
                        ui.close();
                    }
                });
            }
            if theme::chip(ui, set, Some(Icon::Hide), "Скрытые", None, u.browser.show_hidden)
                .on_hover_text("То, что на карту не ставим: оружие, техника, ящики, сломанные модели, модели 3D-неба")
                .clicked()
            {
                u.browser.show_hidden = !u.browser.show_hidden;
            }
        });
    }

    if u.browser.source == Source::Catalog {
        if let Some(p) = super::packs::SHOW_IN_CATALOG.lock().unwrap().take() {
            u.browser.pack = p;
            u.browser.search.clear();
            u.browser.quick.clear();
        }
    }
    // a set picked keeps its row: what limits the grid stays in sight
    if u.browser.source == Source::Catalog && (!fold || !u.browser.pack.is_empty()) {
        let top = ui.cursor().top();
        ui.horizontal(|ui| {
            let cur = if u.browser.pack.is_empty() { "Из всех наборов".to_string() } else { u.browser.pack.clone() };
            let c = egui::ComboBox::from_id_salt("cat_pack").selected_text(cur).width(ui.available_width() - 90.0).show_ui(ui, |ui| {
                let r = ui.selectable_label(u.browser.pack.is_empty(), "Из всех наборов");
                theme::mark(ui.ctx(), "cat:pack:all", r.rect);
                if r.clicked() {
                    u.browser.pack.clear();
                }
                // what every player has first, then the library's packs, the project's, the addons
                let mut by: Vec<(u8, String, usize)> = Vec::new();
                for i in &cat.items {
                    if i.banned || crate::catalog::is_lod(&i.path) {
                        continue;
                    }
                    let rank = match i.pack.as_str() {
                        p if p == crate::stock::PACK => 0,
                        p if p.starts_with(crate::catalog::LIB_PACK) => 1,
                        crate::catalog::OWN_PACK => 2,
                        crate::catalog::ADDON_PACK => 4,
                        _ => 3,
                    };
                    match by.iter_mut().find(|(_, t, _)| *t == i.pack_title) {
                        Some(x) => x.2 += 1,
                        None => by.push((rank, i.pack_title.clone(), 1)),
                    }
                }
                by.sort_by(|a, b| (a.0, a.1.to_lowercase()).cmp(&(b.0, b.1.to_lowercase())));
                for (_, t, n) in by {
                    let r = ui.selectable_label(u.browser.pack == t, format!("{t} · {n}"));
                    theme::mark(ui.ctx(), format!("cat:pack:{t}"), r.rect);
                    if r.clicked() {
                        u.browser.pack = t;
                    }
                }
            });
            theme::mark(ui.ctx(), "cat:pack", c.response.rect);
            let b = ui.button("Наборы…").on_hover_text("Добавить набор моделей (аддон, .gma, .zip), включить, выключить, отдать товарищу");
            theme::mark(ui.ctx(), "cat:packs", b.rect);
            if b.clicked() {
                crate::content::shared().packs_open = true;
            }
        });
        if !fold {
            extra_h += ui.cursor().top() - top;
        }
    }
    if u.browser.source == Source::Catalog {
        ui.ctx().data_mut(|d| {
            let r = d.get_temp_mut_or_default::<Room>(egui::Id::new(ROOM));
            if !fold {
                r.extra_h = extra_h;
            }
            r.folded = fold;
        });
    }
    if u.browser.replace_for {
        egui::Frame::new().fill(ACCENT_BG).corner_radius(theme::RADIUS).inner_margin(8).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                icons::paint(ui.painter(), Rect::from_min_size(ui.cursor().min + vec2(0.0, 3.0), vec2(16.0, 16.0)), Icon::Replace, ACCENT, set);
                ui.add_space(20.0);
                ui.add(egui::Label::new(format!("Нажмите на модель в каталоге — она встанет вместо выбранного ({})", sel.ids.len())).wrap());
            });
            ui.horizontal(|ui| {
                ui.add_space(20.0);
                let r = ui.button("Отмена").on_hover_text("Не менять (Esc)");
                theme::mark(ui.ctx(), "replace:cancel", r.rect);
                if r.clicked() {
                    u.browser.replace_for = false;
                }
                ui.label(theme::faint("или Esc"));
            });
        });
    }

    let tags_ready = !cat.tags.is_empty();
    if ui.ctx().data_mut(|d| d.remove_temp::<bool>(egui::Id::new("wf_open_filters"))).unwrap_or(false) {
        u.browser.show_filters = true;
    }
    if !u.simple && u.browser.show_filters {
        if !tags_ready {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(theme::dim("Размечаю модели…"));
            });
        } else {
            filters(ui, u, cat);
        }
    } else if u.browser.filter.on.iter().any(|t| !u.simple || !t.starts_with("kind_")) {
        // the simple layout shows kinds in their own row above
        filter_summary(ui, u);
    }

    match u.browser.source {
        Source::Catalog => catalog_list(ui, u, actions, cat, tex, sel),
        Source::Map => map_list(ui, u, actions, cat, tex, ed, ents, sel),
        Source::Project => {}
    }
}

const HEAD_BTN: f32 = 26.0;

/// The view buttons from the right: list, small tiles, large tiles, and the large catalogue over the view.
fn view_buttons(ui: &mut egui::Ui, set: &icons::IconSet, cur: View, views: bool, catalog: bool, big: bool) -> (Option<View>, bool) {
    ui.spacing_mut().item_spacing.x = 2.0;
    let mut pick = None;
    let mut toggle = false;
    if catalog {
        let tip = if big { "Закрыть крупный каталог (Esc)" } else { "Каталог крупно: плитки на месте 3D-вида, поиск и фильтры остаются здесь" };
        let r = theme::icon_button_sized(ui, set, Icon::CatalogBig, tip, big, true, HEAD_BTN);
        theme::mark(ui.ctx(), "browser:big", r.rect);
        toggle = r.clicked();
        if views {
            ui.add_space(6.0);
        }
    }
    if views {
        for (v, icon, tip) in [(View::Rows, Icon::Rows, "Список с миниатюрой"), (View::Small, Icon::TilesSmall, "Плитка мелкая"), (View::Large, Icon::TilesLarge, "Плитка крупная")] {
            let r = theme::icon_button_sized(ui, set, icon, tip, cur == v, true, HEAD_BTN);
            theme::mark(ui.ctx(), format!("browser:view:{}", v.code()), r.rect);
            if r.clicked() {
                pick = Some(v);
            }
        }
    }
    (pick, toggle)
}

/// Where the things come from, and how they are shown. One row when the panel is wide enough; otherwise
/// the buttons take a row of their own under the switch, and on a very narrow panel the switch keeps only
/// its icons, the names going into the tooltips.
fn header(ui: &mut egui::Ui, u: &mut UiState) {
    let tip_map = if u.simple { "То, что уже стоит на карте" } else { "То, что уже стоит на карте, по моделям" };
    let items = [(Icon::SrcCatalog, "Каталог", "Модели, которые можно поставить"), (Icon::SrcMap, "На карте", tip_map), OWN_TAB];
    let set = &u.icons;
    let catalog = u.browser.source == Source::Catalog;
    let views = !u.simple;
    let n_btn = 3 * views as usize + catalog as usize;
    let btn_w = n_btn as f32 * (HEAD_BTN + 2.0) + if views && catalog { 6.0 } else { 0.0 };
    let avail = ui.available_width();
    let seg_w = theme::segmented_width(ui, &items);
    let cur = u.browser.source.index();
    let (mut src, mut view, mut big) = (None, None, false);
    let row = |ui: &mut egui::Ui, w: f32, add: &mut dyn FnMut(&mut egui::Ui)| {
        ui.allocate_ui_with_layout(vec2(w, 28.0), egui::Layout::right_to_left(egui::Align::Center), |ui| add(ui));
    };
    if seg_w + 10.0 + btn_w <= avail {
        ui.horizontal(|ui| {
            src = theme::segmented(ui, set, &items, cur);
            let w = ui.available_width();
            row(ui, w, &mut |ui| (view, big) = view_buttons(ui, set, u.browser.view, views, catalog, u.browser.big));
        });
    } else {
        src = if seg_w <= avail { theme::segmented(ui, set, &items, cur) } else { theme::segmented_icons(ui, set, &items, cur) };
        if n_btn > 0 {
            row(ui, avail, &mut |ui| (view, big) = view_buttons(ui, set, u.browser.view, views, catalog, u.browser.big));
        }
    }
    if let Some(k) = src {
        u.browser.source = Source::from_index(k);
    }
    if let Some(v) = view {
        u.browser.view = v;
    }
    if big {
        u.browser.big = !u.browser.big;
    }
    if u.browser.source != Source::Catalog {
        u.browser.big = false;
    }
}

/// Favourites and recent models in the simple layout; a second click returns to the whole catalog. With a set made,
/// a chip opens the build strip on it.
fn quick_simple(ui: &mut egui::Ui, set: &icons::IconSet, cur: &str, first_kit: Option<&str>) -> Option<String> {
    let mut pick = None;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        for (code, icon, text) in [("fav", Icon::Favorite, "Избранное"), ("recent", Icon::Recent, "Недавние")] {
            let on = cur == code;
            let r = theme::chip(ui, set, Some(icon), text, None, on);
            theme::mark(ui.ctx(), format!("quick:{code}"), r.rect);
            if r.clicked() {
                pick = Some(if on { String::new() } else { code.to_string() });
            }
        }
        if let Some(k) = first_kit {
            let r = theme::chip(ui, set, Some(Icon::Kit), "Строить из набора", None, false).on_hover_text("Полоса внизу вида: клавиши 1–9 берут модели набора");
            theme::mark(ui.ctx(), "quick:bar", r.rect);
            if r.clicked() {
                super::kitbar::open(Some(k.to_string()));
            }
        }
    });
    pick
}

/// One row of kinds: trees, stones, buildings… «Все» clears it.
fn kinds(ui: &mut egui::Ui, set: &icons::IconSet, b: &BrowserUi) -> Option<Option<String>> {
    let mut pick: Option<Option<String>> = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        if theme::chip(ui, set, None, "Все", None, !b.filter.on.iter().any(|t| t.starts_with("kind_"))).clicked() {
            pick = Some(None);
        }
        for t in tagger::all_tags().into_iter().filter(|t| t.starts_with("kind_")) {
            let n = b.counts.get(t).copied().unwrap_or(0);
            let on = b.filter.on.contains(t);
            if n == 0 && !on {
                continue;
            }
            let r = theme::chip(ui, set, Icon::from_id(t), &tagger::label(t), None, on);
            theme::mark(ui.ctx(), format!("kind:{t}"), r.rect);
            if r.clicked() {
                pick = Some((!on).then(|| t.to_string()));
            }
        }
    });
    pick
}

/// The filters in force when their block is folded (or in the simple layout, which has no block): one
/// line of chips, each removed by a click.
fn filter_summary(ui: &mut egui::Ui, u: &mut UiState) {
    let set = &u.icons;
    let mut drop = None;
    let mut open = false;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        ui.label(theme::faint("Фильтры:"));
        let simple = u.simple;
        for t in u.browser.filter.on.iter().filter(|t| !simple || !t.starts_with("kind_")) {
            let r = theme::chip(ui, set, Some(Icon::Close), &tagger::label(t), None, true).on_hover_text("Нажмите — убрать этот фильтр");
            theme::mark(ui.ctx(), format!("filter:off:{t}"), r.rect);
            if r.clicked() {
                drop = Some(t.clone());
            }
        }
        if !u.simple {
            let r = ui.small_button("изменить");
            theme::mark(ui.ctx(), "filter:edit", r.rect);
            open = r.clicked();
        }
    });
    if let Some(t) = drop {
        u.browser.filter.on.remove(&t);
    }
    if open {
        u.browser.show_filters = true;
    }
}

fn filters(ui: &mut egui::Ui, u: &mut UiState, cat: &Catalog) {
    let set = &u.icons;
    egui::Frame::new().fill(Color32::from_rgb(33, 35, 39)).corner_radius(theme::RADIUS).inner_margin(egui::Margin::symmetric(8, 6)).show(ui, |ui| {
        for (g, label) in tagger::GROUPS {
            ui.label(egui::RichText::new(label.to_uppercase()).size(10.5).color(theme::TEXT_FAINT).extra_letter_spacing(0.8));
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                for t in tagger::all_tags().into_iter().filter(|t| t.starts_with(g)) {
                    let n = u.browser.counts.get(t).copied().unwrap_or(0);
                    let on = u.browser.filter.on.contains(t);
                    if n == 0 && !on {
                        continue;
                    }
                    let r = theme::chip(ui, set, Icon::from_id(t), &tagger::label(t), Some(n), on);
                    let r = r.on_hover_text(Icon::from_id(t).map(|i| crate::cmds::fill(i.meaning())).unwrap_or_else(|| t.to_string()));
                    if t.starts_with("kind_") {
                        theme::mark(ui.ctx(), format!("kind:{t}"), r.rect);
                    }
                    if r.clicked() {
                        if on {
                            u.browser.filter.on.remove(t);
                        } else {
                            u.browser.filter.on.insert(t.to_string());
                        }
                    }
                }
            });
        }
        let _ = cat;
    });
}

fn catalog_list(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, cat: &mut Catalog, tex: &HashMap<String, TextureId>, sel: &Selection) {
    let filt: Vec<String> = u.browser.filter.on.iter().cloned().collect();
    let key = (u.browser.search.trim().to_lowercase(), u.browser.quick.clone(), u.browser.show_hidden, filt, cat.rev, u.browser.pack.clone());
    if u.browser.cat_key.as_ref() != Some(&key) {
        let base: Vec<String> = cat.search(&key.0, &key.1, "", key.2).into_iter().filter(|i| key.5.is_empty() || i.pack_title == key.5).map(|i| i.path.clone()).collect();
        let mut counts: HashMap<String, usize> = HashMap::new();
        let mut rows = Vec::new();
        for p in &base {
            let tags = cat.tags_of(p);
            // a chip counts what it would add in its own group while the other groups stay as set
            for t in &tags {
                let g = tagger::group_of(t);
                let mut other = u.browser.filter.clone();
                other.on.retain(|x| !x.starts_with(g));
                if other.passes(&tags) {
                    *counts.entry(t.clone()).or_default() += 1;
                }
            }
            if u.browser.filter.passes(&tags) {
                rows.push(p.clone());
            }
        }
        let mut seen: HashMap<String, usize> = HashMap::new();
        u.browser.cat_labels = rows
            .iter()
            .map(|p| {
                let l = cat.display(p);
                let n = seen.entry(l.clone()).or_default();
                *n += 1;
                if *n > 1 { format!("{l} {n}") } else { l }
            })
            .collect();
        // a placed model bumps the catalogue (its «Недавние»): the same rows keep their place
        u.browser.big_top |= rows != u.browser.cat_rows;
        u.browser.cat_rows = rows;
        u.browser.counts = counts;
        u.browser.cat_key = Some(key);
    }
    if u.browser.big {
        ui.add_space(4.0);
        egui::Frame::new().fill(SURFACE).corner_radius(theme::RADIUS).inner_margin(10).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(theme::dim(crate::names::count(u.browser.cat_rows.len(), "модель", "модели", "моделей")));
            ui.add(egui::Label::new("Плитки открыты крупно на месте вида. Поиск, вид и фильтры здесь меняют их сразу; нажмите на плитку — поставить.").wrap());
            let r = ui.button("Закрыть крупный каталог").on_hover_text("Esc");
            theme::mark(ui.ctx(), "browser:big_close", r.rect);
            if r.clicked() {
                u.browser.big = false;
            }
        });
        return;
    }
    catalog_grid(ui, u, actions, cat, tex, sel, false);
}

/// The catalogue's large view over the 3D view: the same tiles and clicks as the panel's grid, bigger.
/// A click that takes a model closes it.
#[allow(clippy::too_many_arguments)]
#[allow(clippy::too_many_arguments)]
pub fn big_catalog(ctx: &egui::Context, u: &mut UiState, actions: &mut Actions, cat: Option<&mut Catalog>, tex: &HashMap<String, TextureId>, sel: &Selection, view: Rect, s: &mut crate::settings::Settings) {
    let Some(cat) = cat.filter(|c| c.ready()) else { return };
    // nothing has filled the rows yet: the panel works them out from its search and filters
    if u.browser.cat_key.is_none() {
        return;
    }
    let mut close = false;
    let mut took = false;
    egui::Area::new(egui::Id::new("big_catalog")).order(egui::Order::Foreground).fixed_pos(view.min).show(ctx, |ui| {
        egui::Frame::new().fill(theme::PANEL).stroke(egui::Stroke::new(1.0, theme::LINE)).inner_margin(egui::Margin::same(12)).show(ui, |ui| {
            let inner = view.shrink(12.0);
            ui.set_min_size(inner.size());
            ui.set_max_size(inner.size());
            theme::mark(ui.ctx(), "big:area", view);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Каталог").size(16.0).strong());
                ui.label(theme::dim(crate::names::count(u.browser.cat_rows.len(), "модель", "модели", "моделей")));
                if !u.browser.search.trim().is_empty() {
                    ui.label(theme::faint(format!("· «{}»", u.browser.search.trim())));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let r = ui.button("Закрыть").on_hover_text("Вернуться к 3D-виду (Esc)");
                    theme::mark(ui.ctx(), "big:close", r.rect);
                    close |= r.clicked();
                    let c = ui.checkbox(&mut s.big_stay_closed, "не возвращать");
                    theme::mark(ui.ctx(), "big:stay", c.rect);
                    // right to left, the hint would run over the title on the left when the row is short
                    let hint = ui.painter().layout_no_wrap("поиск и фильтры — в панели справа".into(), egui::TextStyle::Body.resolve(ui.style()), theme::TEXT_FAINT).size().x;
                    if ui.available_width() > hint + 8.0 {
                        ui.label(theme::faint("поиск и фильтры — в панели справа"));
                    }
                });
            });
            let note = if s.big_stay_closed {
                "Нажатие на плитку закроет каталог: ставьте вещь на карте. Открыть снова — кнопкой в панели справа."
            } else {
                "Нажмите на плитку и ставьте вещь на карте; поставили или отменили (Esc) — каталог вернётся сюда же, пока не нажмёте «Закрыть»."
            };
            let n = ui.label(theme::faint(note));
            theme::mark(ui.ctx(), "big:note", n.rect);
            ui.add_space(6.0);
            if catalog_grid(ui, u, actions, cat, tex, sel, true) {
                close = true;
                took = true;
            }
        });
    });
    if close {
        u.browser.big = false;
        u.browser.big_back = took && !s.big_stay_closed && matches!(u.tool, Tool::Place(_));
    }
}

/// The scrolled tiles of the catalogue; true when a click took a model.
#[allow(clippy::too_many_arguments)]
fn catalog_grid(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, cat: &mut Catalog, tex: &HashMap<String, TextureId>, sel: &Selection, big: bool) -> bool {
    let scatter = u.tool == Tool::Scatter;
    // with «Растения» in hand a click fills that brush; switching to «Поставить» would drop the brush unasked
    let foliage = u.tool == Tool::Foliage;
    if !big || scatter || foliage {
        ui.horizontal(|ui| {
            if !big {
                ui.label(theme::dim(crate::names::count(u.browser.cat_rows.len(), "модель", "модели", "моделей")));
            }
            if scatter {
                ui.label(theme::faint("нажатие — в кисть или из неё"));
            } else if foliage {
                ui.label(theme::faint("нажатие — в кисть «Растения» или из неё"));
            }
        });
    }
    let set = &u.icons;
    // the large view always shows large tiles, as many across as the view holds
    let shown = if big { View::Large } else { u.browser.view };
    let (cell, cols) = if big { big_dims(ui) } else { grid_dims(ui, shown) };
    let n = u.browser.cat_rows.len();
    let rows = if shown == View::Rows { n } else { n.div_ceil(cols) };
    let row_h = if shown == View::Rows { 44.0 } else { cell.y + 4.0 };
    let gap = if big { 8.0 } else { 4.0 };
    let row_h = if big { cell.y + gap } else { row_h };
    let mut want = Vec::new();
    let mut pick = None;
    let mut fav_toggle = None;
    let mut replace = None;
    let mut to_brush = None;
    let mut to_foliage = None;
    let mut edit = None;
    let mut where_model: Option<String> = None;
    let mut kit_edit: Option<(String, String, bool)> = None;
    let mut kit_new_for: Option<String> = None;
    let replace_for = u.browser.replace_for;
    let query = u.browser.search.clone();
    let mut area = egui::ScrollArea::vertical().id_salt(if big { "cat_scroll_big" } else { "cat_scroll" }).auto_shrink([false, false]);
    if big && std::mem::take(&mut u.browser.big_top) {
        area = area.vertical_scroll_offset(0.0);
    }
    let grid = area.show_rows(ui, row_h, rows, |ui, range| {
        ui.spacing_mut().item_spacing = vec2(gap, gap);
        for r in range {
            let idx: Vec<usize> = if shown == View::Rows { vec![r] } else { (r * cols..((r + 1) * cols).min(n)).collect() };
            ui.horizontal(|ui| {
                for k in idx {
                    let path = &u.browser.cat_rows[k];
                    let thumb = tex.get(path).copied();
                    if thumb.is_none() {
                        want.push(path.clone());
                    }
                    let selected = matches!(&u.tool, Tool::Place(m) if m == path) || (scatter && u.scatter.models.contains(path)) || (foliage && u.foliage.models.contains(path));
                    let fav = cat.favorites.contains(path);
                    let name = u.browser.cat_labels.get(k).cloned().unwrap_or_else(|| cat.display(path));
                    let resp = if shown == View::Rows {
                        row(ui, thumb, None, &name, path, None, selected, fav, set, &cat.tags_of(path))
                    } else {
                        let label = (shown == View::Large).then_some(name.as_str());
                        tile(ui, cell, thumb, None, label, None, selected, fav, set)
                    };
                    if cat.is_own(path) {
                        super::resources::own_badge(ui.painter(), resp.rect);
                    }
                    theme::mark(ui.ctx(), if big { format!("big:{k}") } else { format!("model:{k}") }, resp.rect);
                    let what = if replace_for { "Нажмите — заменить выбранное" } else if scatter || foliage { "Нажмите — в кисть, {mouse:right} — ещё" } else { "Нажмите — поставить, {mouse:right} — ещё" };
                    let resp = resp.on_hover_ui(|ui| {
                        model_tip(ui, cat, path, set, what, &query);
                        theme::mark(ui.ctx(), "tip:model", ui.min_rect());
                    });
                    if !big {
                        theme::mark(ui.ctx(), format!("cat:{k}"), resp.rect);
                    }
                    if resp.clicked() {
                        if replace_for {
                            replace = Some(path.clone());
                        } else if scatter {
                            to_brush = Some(path.clone());
                        } else if foliage {
                            to_foliage = Some(path.clone());
                        } else {
                            pick = Some(path.clone());
                        }
                    }
                    resp.context_menu(|ui| {
                        if ui.button(if fav { "Убрать из избранного" } else { "В избранное" }).clicked() {
                            fav_toggle = Some((path.clone(), !fav));
                            ui.close();
                        }
                        if ui.button("Метки и название…").clicked() {
                            edit = Some(path.clone());
                            ui.close();
                        }
                        if ui.add_enabled(!sel.ids.is_empty(), egui::Button::new("Заменить выбранное на эту модель")).clicked() {
                            replace = Some(path.clone());
                            ui.close();
                        }
                        if ui.button("Рассыпать кистью").clicked() {
                            to_brush = Some(path.clone());
                            ui.close();
                        }
                        let on_map = cat.item(path).map(|i| i.on_map).unwrap_or(false);
                        if ui.add_enabled(on_map, egui::Button::new(crate::cmds::fill("Где на карте ({key:sel.where})"))).on_disabled_hover_text("На карте её нет").clicked() {
                            where_model = Some(path.clone());
                            ui.close();
                        }
                        ui.menu_button("В набор", |ui| {
                            for name in cat.kits.keys() {
                                let has = cat.kits[name].contains(path);
                                if ui.button(if has { format!("Убрать из «{name}»") } else { format!("В «{name}»") }).clicked() {
                                    kit_edit = Some((name.clone(), path.clone(), !has));
                                    ui.close();
                                }
                            }
                            if !cat.kits.is_empty() {
                                ui.separator();
                            }
                            // the name is typed in a window of its own: a text field inside a submenu
                            // loses the submenu as soon as it takes the keyboard
                            let b = ui.button("Новый набор…");
                            theme::mark(ui.ctx(), "kit:new", b.rect);
                            if b.clicked() {
                                kit_new_for = Some(path.clone());
                                ui.close();
                            }
                        });
                    });
                }
            });
        }
    });
    if !big {
        theme::mark(ui.ctx(), "cat:view", grid.inner_rect);
        let h = grid.inner_rect.height();
        ui.ctx().data_mut(|d| {
            let r = d.get_temp_mut_or_default::<Room>(egui::Id::new(ROOM));
            r.grid_h = h;
            r.row_h = row_h;
        });
    }
    for p in want.into_iter().take(64) {
        cat.thumb(&p);
    }
    let took = pick.is_some() || replace.is_some() || to_brush.is_some() || to_foliage.is_some();
    if let Some(p) = pick {
        u.tool = Tool::Place(p);
    }
    if let Some(p) = to_foliage {
        match u.foliage.models.iter().position(|m| *m == p) {
            Some(k) => {
                u.foliage.models.remove(k);
            }
            None => u.foliage.models.push(p),
        }
        u.foliage.preset = None;
        u.foliage.own = None;
    }
    if let Some(p) = to_brush {
        if let Some(k) = u.scatter.models.iter().position(|m| *m == p) {
            u.scatter.models.remove(k);
        } else {
            u.scatter.models.push(p);
        }
        u.tool = Tool::Scatter;
    }
    if let Some((p, on)) = fav_toggle {
        actions.push(Action::Favorite { model: p, on });
    }
    if let Some(p) = replace {
        // the selection as it is now; the mode stays on until the replacement goes through
        let ids: Vec<u64> = sel.ids.iter().copied().collect();
        actions.push(Action::Set { ids: (!ids.is_empty()).then_some(ids), model: Some(p), skin: None, class: None, kv: None });
    }
    if let Some(p) = edit {
        u.browser.name_buf = cat.own_name(&p).unwrap_or_default();
        u.browser.tag_edit = Some(p);
    }
    if let Some(m) = where_model {
        actions.push(Action::Where { ids: None, model: Some(m), class: None, step: Some(1), select_all: false, clear: false, exact: false, tag: None, site: None, layer: None, expr: None });
    }
    if let Some(m) = kit_new_for {
        u.browser.kit_new.clear();
        u.browser.kit_for = Some(m);
        u.browser.kit_focus = true;
    }
    if let Some((k, m, add)) = kit_edit {
        let (a, r) = if add { (Some(vec![m]), None) } else { (None, Some(vec![m])) };
        actions.push(Action::Kit { name: Some(k), add: a, remove: r, delete: false });
    }
    took
}

/// Tiles of the large catalogue: about 170 points across, sharing the width of the view.
fn big_dims(ui: &egui::Ui) -> (egui::Vec2, usize) {
    let w = ui.available_width() - ui.spacing().scroll.allocated_width();
    let cols = ((w + 8.0) / (170.0 + 8.0)).floor().max(1.0) as usize;
    let side = ((w + 8.0) / cols as f32 - 8.0).floor();
    (vec2(side, side + 34.0), cols)
}

/// Measured before the scroll area: its rows get the width less the scrollbar's gutter. A row wider than
/// that would push the side panel out by the gutter on every frame, up to its largest size.
fn grid_dims(ui: &egui::Ui, view: View) -> (egui::Vec2, usize) {
    let w = ui.available_width() - ui.spacing().scroll.allocated_width();
    let cell = match view {
        View::Large => vec2(104.0, 134.0),
        View::Small => vec2(60.0, 60.0),
        View::Rows => vec2(w, 40.0),
    };
    let cols = ((w + 4.0) / (cell.x + 4.0)).floor().max(1.0) as usize;
    // large tiles share the leftover width so their captions get it
    let cell = if view == View::Large { vec2(((w + 4.0) / cols as f32 - 4.0).floor(), cell.y + (((w + 4.0) / cols as f32 - 4.0).floor() - cell.x)) } else { cell };
    (cell, cols)
}

#[allow(clippy::too_many_arguments)]
fn row(
    ui: &mut egui::Ui,
    thumb: Option<TextureId>,
    fallback: Option<(Icon, Color32)>,
    title: &str,
    sub: &str,
    count: Option<String>,
    selected: bool,
    fav: bool,
    set: &icons::IconSet,
    tags: &[String],
) -> egui::Response {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(vec2(w, 40.0), Sense::click());
    let bg = if selected {
        ACCENT_BG
    } else if resp.hovered() {
        SURFACE_HI
    } else {
        Color32::TRANSPARENT
    };
    ui.painter().rect_filled(rect, theme::RADIUS, bg);
    let img = Rect::from_min_size(rect.min + vec2(3.0, 3.0), vec2(34.0, 34.0));
    match (thumb, fallback) {
        (Some(id), _) => {
            ui.painter().image(id, img, Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
        }
        (None, Some((icon, tint))) => {
            ui.painter().rect_filled(img, 3, Color32::from_rgb(30, 32, 35));
            icons::paint(ui.painter(), img.shrink(8.0), icon, tint, set);
        }
        _ => {
            ui.painter().rect_filled(img, 3, Color32::from_rgb(30, 32, 35));
        }
    }
    let x = img.right() + 9.0;
    let right_pad = if count.is_some() { 54.0 } else { 8.0 };
    let clip = Rect::from_min_max(egui::pos2(x, rect.top()), egui::pos2(rect.right() - right_pad, rect.bottom()));
    let p = ui.painter().with_clip_rect(clip);
    p.text(egui::pos2(x, rect.top() + 13.0), egui::Align2::LEFT_CENTER, title, egui::FontId::proportional(13.5), TEXT);
    p.text(egui::pos2(x, rect.top() + 29.0), egui::Align2::LEFT_CENTER, sub, egui::FontId::proportional(11.0), TEXT_DIM);
    if fav {
        icons::paint(ui.painter(), Rect::from_center_size(img.right_top() + vec2(-4.0, 4.0), vec2(10.0, 10.0)), Icon::Favorite, ACCENT, set);
    }
    if let Some(c) = count {
        ui.painter().text(egui::pos2(rect.right() - 8.0, rect.center().y), egui::Align2::RIGHT_CENTER, c, egui::FontId::proportional(13.0), ACCENT);
    } else {
        // material and size as tiny icons on the right
        let mut ix = rect.right() - 10.0;
        for t in tags.iter().filter(|t| t.starts_with("mat_") || t.starts_with("size_")).take(3).collect::<Vec<_>>().into_iter().rev() {
            if let Some(i) = Icon::from_id(t) {
                if icons::has_art(i, set) {
                    icons::paint(ui.painter(), Rect::from_center_size(egui::pos2(ix - 6.0, rect.center().y), vec2(12.0, 12.0)), i, TEXT_DIM, set);
                    ix -= 16.0;
                }
            }
        }
    }
    resp
}

#[allow(clippy::too_many_arguments)]
fn map_list(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, cat: &mut Catalog, tex: &HashMap<String, TextureId>, ed: Option<&editor::Editor>, ents: &Ents, sel: &Selection) {
    let Some(ed) = ed else { return };
    let key = (ed.revision, ents.pick.len(), cat.rev);
    if u.browser.map_key != Some(key) {
        u.browser.map_groups = build_map_groups(ed, Some(cat));
        u.browser.map_key = Some(key);
        u.browser.map_view_key = None;
    }
    let filt: Vec<String> = u.browser.filter.on.iter().cloned().collect();
    let vkey = (u.browser.search.trim().to_lowercase(), filt, ed.revision, cat.rev);
    if u.browser.map_view_key.as_ref() != Some(&vkey) {
        let q = vkey.0.clone();
        let mut counts: HashMap<String, usize> = HashMap::new();
        let mut rows = Vec::new();
        let expr = if crate::work::looks_like_expr(&q) {
            match crate::work::parse_expr(&q) {
                Ok(x) => {
                    u.browser.expr_error = None;
                    Some(x)
                }
                Err(e) => {
                    u.browser.expr_error = Some(e);
                    None
                }
            }
        } else {
            u.browser.expr_error = None;
            None
        };
        u.browser.map_shown = match &expr {
            Some(x) => u
                .browser
                .map_groups
                .iter()
                .filter_map(|g| {
                    let ids: Vec<u64> = g.ids.iter().copied().filter(|id| ed.doc.get(*id).is_some_and(|e| crate::work::expr_match(x, *id, e, ents))).collect();
                    (!ids.is_empty()).then(|| MapGroup { ids, ..g.clone() })
                })
                .collect(),
            None => u.browser.map_groups.clone(),
        };
        let q = if expr.is_some() || u.browser.expr_error.is_some() { String::new() } else { q };
        let d = crate::findwords::dict();
        let query = crate::findwords::Query::new(&q, d);
        let alts: Vec<_> = query.words.iter().map(|w| w.alternatives(d)).collect();
        for (k, g) in u.browser.map_shown.iter().enumerate() {
            let text_ok = q.is_empty()
                || g.title.to_lowercase().contains(&q)
                || g.sub.to_lowercase().contains(&q)
                || g.model.as_ref().is_some_and(|m| cat.haystack(m).contains(&q) || cat.answers(m, &q, &query))
                || g.ids.iter().any(|id| id.to_string() == q)
                // a light or a game object by the meaning of its name: «light» finds «Лампа»
                || (g.model.is_none() && query.words.iter().zip(&alts).all(|(w, a)| w.in_text(d, a, &format!("{} {}", g.title, g.sub))));
            if !text_ok {
                continue;
            }
            let tags: Vec<String> = match &g.model {
                Some(m) => cat.tags_of(m),
                None => g.kind.map(|k| vec![k.to_string(), "flag_light_source".to_string()]).unwrap_or_default(),
            };
            for t in &tags {
                let gr = tagger::group_of(t);
                let mut other = u.browser.filter.clone();
                other.on.retain(|x| !x.starts_with(gr));
                if other.passes(&tags) {
                    *counts.entry(t.clone()).or_default() += g.ids.len();
                }
            }
            if u.browser.filter.on.is_empty() || u.browser.filter.passes(&tags) {
                rows.push(k);
            }
        }
        u.browser.map_rows = rows;
        u.browser.counts = counts;
        u.browser.map_view_key = Some(vkey);
    }
    let total: usize = u.browser.map_rows.iter().map(|k| u.browser.map_shown[*k].ids.len()).sum();
    if let Some(e) = &u.browser.expr_error {
        ui.colored_label(theme::WARN, format!("Условие не понято: {e}"));
    }
    ui.label(theme::dim(format!("{}, {}", crate::names::count(u.browser.map_rows.len(), "вид", "вида", "видов"), crate::names::count(total, "штука", "штуки", "штук"))));
    let mut where_ids: Option<Vec<u64>> = None;
    let set = &u.icons;
    let mut select: Option<(Vec<u64>, bool)> = None;
    let mut toggle = None;
    let mut want = Vec::new();
    if u.browser.view == View::Rows {
        // flattened: group rows, then instance rows of expanded groups
        let mut lines: Vec<(usize, Option<u64>)> = Vec::new();
        for k in &u.browser.map_rows {
            lines.push((*k, None));
            let g = &u.browser.map_shown[*k];
            if u.browser.expanded.contains(&g.key) {
                for id in g.ids.iter().take(2000) {
                    lines.push((*k, Some(*id)));
                }
            }
        }
        // group rows and instance rows differ in height, so the visible slice is found by offsets
        const GROUP_H: f32 = 40.0;
        const INST_H: f32 = 26.0;
        const GAP_Y: f32 = 2.0;
        let mut tops = Vec::with_capacity(lines.len() + 1);
        let mut y = 0.0;
        for (_, inst) in &lines {
            tops.push(y);
            y += if inst.is_some() { INST_H } else { GROUP_H } + GAP_Y;
        }
        tops.push(y);
        egui::ScrollArea::vertical().id_salt("map_scroll").auto_shrink([false, false]).show_viewport(ui, |ui, vp| {
            ui.set_height(y);
            ui.spacing_mut().item_spacing = vec2(4.0, GAP_Y);
            let first = tops.partition_point(|t| *t <= vp.min.y).saturating_sub(1);
            let last = tops.partition_point(|t| *t < vp.max.y).min(lines.len());
            ui.add_space(tops[first]);
            for li in first..last {
                let (k, inst) = lines[li];
                let g = &u.browser.map_shown[k];
                match inst {
                    None => {
                        let thumb = g.model.as_ref().and_then(|m| tex.get(m).copied());
                        if g.model.is_some() && thumb.is_none() {
                            want.push(g.model.clone().unwrap());
                        }
                        let all_sel = g.ids.iter().all(|id| sel.ids.contains(id));
                        let open = u.browser.expanded.contains(&g.key);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 2.0;
                            let tip = if open { "Свернуть" } else { "Показать по одной" };
                            if theme::icon_button_sized(ui, set, if open { Icon::Expand } else { Icon::Collapse }, tip, false, true, 20.0).clicked() {
                                toggle = Some(g.key.clone());
                            }
                            let resp = row(ui, thumb, Some((g.icon, g.tint)), &g.title, &g.sub, Some(format!("×{}", g.ids.len())), all_sel, false, set, &[]);
                            let resp = resp.on_hover_text(crate::cmds::fill("Нажмите — выбрать все такие, Shift — добавить к выбору; {mouse:right} — ещё"));
                            if resp.clicked() {
                                let shift = ui.input(|i| i.modifiers.shift);
                                select = Some((g.ids.clone(), shift));
                            }
                            resp.context_menu(|ui| {
                                if ui.button(format!("Где на карте ({})", g.ids.len())).clicked() {
                                    where_ids = Some(g.ids.clone());
                                    ui.close();
                                }
                                if ui.button("Выбрать все").clicked() {
                                    select = Some((g.ids.clone(), false));
                                    ui.close();
                                }
                                if ui.button(if open { "Свернуть" } else { "Показать по одной" }).clicked() {
                                    toggle = Some(g.key.clone());
                                    ui.close();
                                }
                            });
                        });
                    }
                    Some(id) => {
                        let on = sel.ids.contains(&id);
                        let pos = ed.doc.get(id).and_then(|e| e.vec3("origin")).map(|o| format!("x {:.0}  y {:.0}  z {:.0}", o[0], o[1], o[2])).unwrap_or_default();
                        let mine = ents.mine.contains(&id);
                        let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), INST_H), Sense::click());
                        let bg = if on {
                            ACCENT_BG
                        } else if resp.hovered() {
                            SURFACE_HI
                        } else {
                            Color32::TRANSPARENT
                        };
                        ui.painter().rect_filled(rect.shrink2(vec2(0.0, 1.0)), theme::RADIUS, bg);
                        ui.painter().text(rect.left_center() + vec2(32.0, 0.0), egui::Align2::LEFT_CENTER, format!("№{id}"), egui::FontId::proportional(12.5), TEXT);
                        ui.painter().text(rect.left_center() + vec2(100.0, 0.0), egui::Align2::LEFT_CENTER, pos, egui::FontId::proportional(12.0), TEXT_DIM);
                        if mine {
                            ui.painter().text(rect.right_center() - vec2(8.0, 0.0), egui::Align2::RIGHT_CENTER, "правка", egui::FontId::proportional(11.0), ACCENT);
                        }
                        let resp = resp.on_hover_text(crate::cmds::fill("Нажмите — выбрать и показать; {mouse:right} — ещё"));
                        if resp.clicked() {
                            select = Some((vec![id], false));
                        }
                        resp.context_menu(|ui| {
                            if ui.button(crate::cmds::fill("Показать ({key:sel.focus})")).clicked() {
                                select = Some((vec![id], false));
                                ui.close();
                            }
                            if ui.button(crate::cmds::fill("Где ещё такие ({key:sel.where})")).clicked() {
                                where_ids = Some(g.ids.clone());
                                ui.close();
                            }
                            if ui.button("Скрыть").clicked() {
                                actions.push(Action::Hide { ids: Some(vec![id]) });
                                ui.close();
                            }
                            if ui.button("Удалить").clicked() {
                                actions.push(Action::Delete { ids: Some(vec![id]) });
                                ui.close();
                            }
                        });
                    }
                }
            }
        });
    } else {
        let (cell, cols) = grid_dims(ui, u.browser.view);
        let n = u.browser.map_rows.len();
        egui::ScrollArea::vertical().id_salt("map_scroll").auto_shrink([false, false]).show_rows(ui, cell.y + 4.0, n.div_ceil(cols), |ui, range| {
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            for r in range {
                ui.horizontal(|ui| {
                    for k in (r * cols)..((r + 1) * cols).min(n) {
                        let g = &u.browser.map_shown[u.browser.map_rows[k]];
                        let thumb = g.model.as_ref().and_then(|m| tex.get(m).copied());
                        if g.model.is_some() && thumb.is_none() {
                            want.push(g.model.clone().unwrap());
                        }
                        let all_sel = g.ids.iter().all(|id| sel.ids.contains(id));
                        let badge = format!("×{}", g.ids.len());
                        let label = (u.browser.view == View::Large).then_some(g.title.as_str());
                        let resp = tile(ui, cell, thumb, Some((g.icon, g.tint)), label, Some(&badge), all_sel, false, set);
                        let resp = resp.on_hover_ui(|ui| {
                            ui.label(egui::RichText::new(&g.title).strong());
                            ui.label(theme::dim(&g.sub));
                            ui.label(theme::faint(crate::cmds::fill(&format!("{} на карте · нажмите — выбрать все, {{mouse:right}} — по одной", g.ids.len()))));
                        });
                        if resp.clicked() {
                            let shift = ui.input(|i| i.modifiers.shift);
                            select = Some((g.ids.clone(), shift));
                        }
                        let key = g.key.clone();
                        resp.context_menu(|ui| {
                            if ui.button(format!("Где на карте ({})", g.ids.len())).clicked() {
                                where_ids = Some(g.ids.clone());
                                ui.close();
                            }
                            if ui.button("Показать по одной").clicked() {
                                toggle = Some(key.clone());
                                ui.close();
                            }
                        });
                    }
                });
            }
        });
        if toggle.is_some() {
            u.browser.view = View::Rows;
        }
    }
    for p in want.into_iter().take(48) {
        cat.thumb(&p);
    }
    if let Some(k) = toggle {
        if !u.browser.expanded.remove(&k) {
            u.browser.expanded.insert(k);
        }
    }
    if let Some(ids) = where_ids {
        actions.push(Action::Where { ids: Some(ids), model: None, class: None, step: Some(1), select_all: false, clear: false, exact: true, tag: None, site: None, layer: None, expr: None });
    }
    if let Some((ids, add)) = select {
        if ids.len() == 1 {
            actions.push(select_one(Some(ids[0]), false));
            actions.push(Action::Focus { ids: Some(ids) });
        } else {
            actions.push(Action::Select { ids: Some(ids), add, remove: false, toggle: false, clear: false, min: None, max: None, exact: !add });
        }
    }
}

/// Window for fixing a model's tags by hand and giving it a Russian name.
pub fn tag_window(ctx: &egui::Context, u: &mut UiState, cat: &mut Catalog, tex: &HashMap<String, TextureId>) {
    let Some(path) = u.browser.tag_edit.clone() else { return };
    let mut open = true;
    let set = &u.icons;
    crate::ui::theme::fit_window(ctx, egui::Window::new("Метки модели").constrain_to(crate::ui::theme::work_rect()).id(egui::Id::new("tag_edit")).open(&mut open).collapsible(false).resizable(false).default_width(420.0), egui::Id::new("tag_edit")).show(ctx, |ui| {
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(72.0, 72.0), Sense::hover());
            match tex.get(&path) {
                Some(id) => {
                    ui.painter().image(*id, r, Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
                }
                None => {
                    ui.painter().rect_filled(r, 4, SURFACE);
                }
            }
            ui.vertical(|ui| {
                ui.label(egui::RichText::new(cat.display(&path)).strong().size(15.0));
                ui.label(theme::dim(&path));
                if let Some(a) = cat.tags.get(&path) {
                    let mut info = Vec::new();
                    if !a.noun.is_empty() {
                        info.push(format!("по имени: {}", a.noun));
                    }
                    if !a.surfaceprop.is_empty() {
                        info.push(format!("материал: {}", surface_ru(&a.surfaceprop)));
                    }
                    if a.skins > 1 {
                        info.push(format!("окрасок {}", a.skins));
                    }
                    ui.label(theme::faint(info.join(" · ")));
                }
            });
        });
        theme::rule(ui);
        ui.horizontal(|ui| {
            ui.label(theme::dim("Название"));
            let r = ui.add(egui::TextEdit::singleline(&mut u.browser.name_buf).hint_text("по-русски, например «корыто»").desired_width(220.0));
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if theme::icon_button_sized(ui, set, Icon::Rename, "Сохранить название", false, true, 24.0).clicked() || enter {
                cat.rename(&path, &u.browser.name_buf);
            }
        });
        let tags = cat.tags_of(&path);
        let auto: Vec<String> = cat.tags.get(&path).map(|a| a.tags.clone()).unwrap_or_default();
        for (g, label) in tagger::GROUPS {
            theme::section(ui, label);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                for t in tagger::all_tags().into_iter().filter(|t| t.starts_with(g) && *t != "flag_on_map") {
                    let on = tags.iter().any(|x| x == t);
                    let hand = on != auto.iter().any(|x| x == t);
                    let r = theme::chip(ui, set, Icon::from_id(t), &tagger::label(t), None, on);
                    if hand {
                        ui.painter().circle_filled(r.rect.right_top() + vec2(-4.0, 4.0), 3.0, ACCENT);
                    }
                    let r = r.on_hover_text(if hand { "Поправлено вручную" } else { "Определено автоматически" });
                    if r.clicked() {
                        cat.set_tag(&path, t, !on);
                    }
                }
            });
        }
        theme::rule(ui);
        ui.horizontal(|ui| {
            let fixed = cat.tag_fix.contains_key(&path);
            if ui.add_enabled(fixed, egui::Button::new("Вернуть автоматические")).clicked() {
                cat.reset_tags(&path);
            }
            ui.label(theme::faint("Точка у метки — поправлено вручную."));
        });
    });
    if !open {
        u.browser.tag_edit = None;
    }
}

/// The small window that names a new kit for a model.
pub fn kit_window(ctx: &egui::Context, u: &mut UiState, actions: &mut Actions, cat: Option<&Catalog>) {
    let Some(model) = u.browser.kit_for.clone() else { return };
    let mut open = true;
    let mut done = false;
    egui::Window::new("Новый набор").constrain_to(crate::ui::theme::work_rect()).collapsible(false).resizable(false).open(&mut open).anchor(egui::Align2::CENTER_CENTER, vec2(0.0, -80.0)).show(ctx, |ui| {
        let name = cat.map(|c| c.display(&model)).unwrap_or_else(|| model.clone());
        ui.label(theme::dim(format!("Первая модель: {name}")));
        let r = ui.add(egui::TextEdit::singleline(&mut u.browser.kit_new).hint_text("название набора").desired_width(220.0));
        theme::mark(ui.ctx(), "kit:name", r.rect);
        if u.browser.kit_focus {
            r.request_focus();
            u.browser.kit_focus = false;
        }
        let ok = !u.browser.kit_new.trim().is_empty();
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        ui.horizontal(|ui| {
            let b = ui.add_enabled(ok, egui::Button::new("Создать"));
            theme::mark(ui.ctx(), "kit:create", b.rect);
            if b.clicked() || (enter && ok) {
                actions.push(Action::Kit { name: Some(u.browser.kit_new.trim().to_string()), add: Some(vec![model.clone()]), remove: None, delete: false });
                done = true;
            }
            if ui.button("Отмена").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                done = true;
            }
        });
    });
    if done || !open {
        u.browser.kit_for = None;
        u.browser.kit_new.clear();
    }
}

/// Source surface properties in words; an unknown one is shown as written.
fn surface_ru(s: &str) -> String {
    let l = s.to_ascii_lowercase();
    const WORDS: &[(&str, &str)] = &[
        ("default", "обычный"), ("wood", "дерево"), ("metal", "металл"), ("chain", "металл"), ("grate", "металл"),
        ("concrete", "бетон"), ("brick", "кирпич"), ("rock", "камень"), ("stone", "камень"), ("boulder", "камень"),
        ("gravel", "гравий"), ("dirt", "земля"), ("mud", "грязь"), ("sand", "песок"), ("grass", "трава"),
        ("foliage", "листва"), ("glass", "стекло"), ("ice", "лёд"), ("snow", "снег"), ("plastic", "пластик"),
        ("rubber", "резина"), ("carpet", "ткань"), ("cloth", "ткань"), ("fabric", "ткань"), ("paper", "бумага"),
        ("cardboard", "картон"), ("flesh", "плоть"), ("bone", "кость"), ("tile", "плитка"), ("ceramic", "керамика"),
        ("pottery", "глина"), ("porcelain", "фарфор"), ("water", "вода"), ("slime", "слизь"), ("hay", "сено"),
    ];
    WORDS.iter().find(|(en, _)| l.contains(en)).map_or_else(|| s.to_string(), |(_, ru)| (*ru).to_string())
}
