//! «Игровые»: the tool that places game things by name, the picker of sounds, the card blocks of those things
//! and how a model behaves in the game.

use std::collections::HashMap;
use std::sync::Arc;

use bevy::prelude::*;
use bevy_egui::egui::{self, Color32, Sense, vec2};

use super::theme::{self, ACCENT, TEXT, TEXT_DIM, WARN};
use super::{Tool, UiState};
use crate::actions::{Action, Actions, TfItem};
use crate::doc::{Ent, Head};
use crate::editor::{self, Selection, ViewState};
use crate::icons::{self, Icon, IconSet};
use crate::things::{self, Kind, Mount, SpawnTrouble};
use crate::tools::UNITS_PER_M;
use crate::vfs::Vfs;

pub struct ThingUi {
    pub kind: &'static str,
    /// The sound a new «Звук в точке» gets, as written in `message` (no `sound/`).
    pub sound: String,
    search: String,
    /// Sound files of the game and the project, without `sound/`, read once per content.
    list: Option<(usize, Arc<Vec<String>>)>,
    /// Whether a sound file repeats in the game, by `message`.
    pub loops: HashMap<String, Option<bool>>,
    /// The selected spawn's check: id, what it was made on (map revision, blocks revision, ground ready), result.
    pub spawn: Option<(u64, (u64, u64, bool), Option<SpawnTrouble>)>,
    /// Whether a model has a collision shape (a .phy beside it).
    pub phy: HashMap<String, bool>,
    /// «Набросать»: how many copies and over how wide a circle, metres.
    pub scatter_n: u32,
    pub scatter_m: f32,
    /// The picker of sounds is open on the card of this thing.
    pub picking: Option<u64>,
    /// Where the next click puts the thing, and its angles.
    pub ghost: Option<(Vec3, [f32; 3], Vec3)>,
    /// Why the thing cannot go where the mouse is, shown by the cursor.
    pub refuse: Option<&'static str>,
    /// The map the spawn check was made on: its collision tree, replaced when another map is opened. A weak
    /// handle keeps the address from being reused without keeping the tree.
    made_for: std::sync::Weak<crate::pick::Bvh>,
    /// The content the sound and model notes were read from.
    read_from: std::sync::Weak<Vfs>,
    /// The variant picked per kind (its class).
    pub variant: HashMap<&'static str, &'static str>,
    /// What is typed in the search over the game objects.
    pub find: String,
    /// The class of «Другие объекты» in hand, and whether it is a zone.
    pub other: Option<(String, bool)>,
    /// Text a new «Надпись в воздухе» or «Подсказка в зоне» starts with.
    pub text: String,
    /// The game folder the descriptions were asked for, once per content.
    fgd_asked: bool,
    /// A screen just hung waits for its camera: the next click puts it (brush id).
    pub camera_for: Option<u64>,
}

impl Default for ThingUi {
    fn default() -> Self {
        ThingUi {
            kind: "spawn",
            sound: things::DEFAULT_SOUND.into(),
            search: String::new(),
            list: None,
            loops: HashMap::new(),
            spawn: None,
            phy: HashMap::new(),
            scatter_n: 10,
            scatter_m: 2.0,
            picking: None,
            ghost: None,
            refuse: None,
            made_for: std::sync::Weak::new(),
            read_from: std::sync::Weak::new(),
            variant: HashMap::new(),
            find: String::new(),
            other: None,
            text: String::new(),
            fgd_asked: false,
            camera_for: None,
        }
    }
}

/// A point of «Другие объекты» stands this high over the floor clicked; a zone of them is this big.
const OTHER_POINT: Mount = Mount::Above(8.0);
const OTHER_ZONE: Mount = Mount::Zone([128.0, 128.0, 128.0]);
/// The camera of a screen goes on any surface; how far out of it is the screen's own rule.
const CAMERA_STEP: Mount = Mount::Surface(0.0);

impl ThingUi {
    pub fn kind(&self) -> &'static Kind {
        things::kind(self.kind).unwrap_or(&things::KINDS[0])
    }

    /// The screen whose camera the next click puts.
    pub fn camera_step(&self) -> Option<u64> {
        self.camera_for.filter(|_| self.kind == "camera_screen")
    }

    /// The class the next click puts down.
    pub fn class(&self) -> String {
        if self.kind == things::OTHER {
            return self.other.as_ref().map(|o| o.0.clone()).unwrap_or_default();
        }
        let k = self.kind();
        self.variant.get(k.key).copied().unwrap_or(k.class).to_string()
    }

    /// Where the next click puts it.
    pub fn mount(&self) -> Mount {
        if self.camera_step().is_some() {
            return CAMERA_STEP;
        }
        match (&self.other, self.kind == things::OTHER) {
            (Some((_, true)), true) => OTHER_ZONE,
            (_, true) => OTHER_POINT,
            _ => self.kind().mount,
        }
    }

    fn sounds(&mut self, vfs: &Arc<Vfs>) -> Arc<Vec<String>> {
        let key = Arc::as_ptr(vfs) as usize ^ vfs.file_count();
        if self.list.as_ref().is_none_or(|(k, _)| *k != key) {
            let v: Vec<String> = vfs
                .list("sound/")
                .into_iter()
                .filter(|f| f.ends_with(".wav") || f.ends_with(".mp3") || f.ends_with(".ogg"))
                .map(|f| f.trim_start_matches("sound/").to_string())
                .collect();
            self.list = Some((key, Arc::new(v)));
        }
        self.list.as_ref().unwrap().1.clone()
    }
}

/// Takes the tool with `kind` chosen; with `sound`, «Звук в точке» with that file.
pub fn take(u: &mut UiState, kind: &str, sound: Option<String>) {
    if let Some(k) = things::kind(kind) {
        u.thing.kind = k.key;
        u.thing.camera_for = None;
    }
    if let Some(s) = sound {
        u.thing.sound = crate::sound::wave_path(&s).trim_start_matches("sound/").to_string();
    }
    u.tool = Tool::Thing;
}

fn loop_line(l: Option<Option<bool>>) -> Option<(&'static str, Color32)> {
    match l {
        Some(Some(true)) => Some(("файл повторяется по кругу", TEXT_DIM)),
        Some(Some(false)) => Some(("файл без метки повтора: в игре прозвучит один раз", WARN)),
        Some(None) => Some(("в игре прозвучит один раз: повторяется только WAV с меткой повтора", WARN)),
        None => None,
    }
}

/// Whether a kind answers the words typed: its name, what it does, its section or one of its variants.
fn kind_matches(k: &Kind, words: &[String]) -> bool {
    let section = things::GROUPS.iter().find(|(g, _)| *g == k.group).map_or("", |(_, t)| *t);
    let hay = format!("{} {} {} {} {}", k.label, k.what, k.class, section, k.variants.iter().map(|(c, w)| format!("{c} {w}")).collect::<Vec<_>>().join(" "));
    hay_matches(&hay, words)
}

fn hay_matches(hay: &str, words: &[String]) -> bool {
    let hay = hay.to_lowercase();
    words.iter().all(|w| crate::gameobj::word_in(&hay, w) || crate::findwords::text_means(&hay, w))
}

/// A tile of the catalogue that is not a thing of this tool: it takes the tool that places it.
struct Link {
    key: &'static str,
    group: &'static str,
    icon: Icon,
    label: &'static str,
    what: &'static str,
    words: &'static str,
}

static LINKS: &[Link] = &[
    Link { key: "light", group: "light", icon: Icon::Light, label: "Источник света", what: "Лампа, фонарь, факел, свет из окна: берётся инструмент «Свет», дальше {mouse:left} по месту", words: "лампа фонарь факел прожектор освещение light" },
    Link { key: "models", group: "props", icon: Icon::Place, label: "Модель из каталога", what: "Ящики, бочки, мебель, деревья, машины — всё из каталога моделей: выберите модель, потом {mouse:left} по земле", words: "вещь предмет модель ящик бочка мебель дерево prop model" },
    Link { key: "other", group: "other", icon: Icon::EntMore, label: "Любой объект игры", what: "Любой класс из описаний игры: npc_zombie, trigger_once, env_shake… Точкой или зоной, настройки — в карточке", words: "класс сущность энтити entity fgd класс игры другие" },
];

fn link_matches(l: &Link, words: &[String]) -> bool {
    hay_matches(&format!("{} {} {}", l.label, l.what, l.words), words)
}

/// A row of a class of the game: its Russian name when there is one, its name in the engine, the first words
/// of its description. True when pressed.
fn class_row(ui: &mut egui::Ui, c: &crate::fgd::Class, on: bool, mark: &str) -> bool {
    // 2 pt slack so rounding cannot push the row past the panel edge
    let (r, resp) = ui.allocate_exact_size(vec2((ui.available_width() - 2.0).max(0.0), 32.0), Sense::click());
    let p = ui.painter();
    p.rect_filled(r, theme::RADIUS, if on { theme::ACCENT_BG } else if resp.hovered() { theme::SURFACE_HI } else { theme::SURFACE });
    let ru = crate::names::class_ru(&c.name);
    let head = match (ru != c.name, c.solid) {
        (true, true) => format!("{ru} · {} · зона", c.name),
        (true, false) => format!("{ru} · {}", c.name),
        (false, true) => format!("{} · зона", c.name),
        (false, false) => c.name.clone(),
    };
    p.with_clip_rect(r.shrink(2.0)).text(r.left_top() + vec2(6.0, 2.0), egui::Align2::LEFT_TOP, head, egui::FontId::proportional(13.0), if on { ACCENT } else { TEXT });
    let g = p.layout_no_wrap(c.line(), egui::FontId::proportional(11.0), TEXT_DIM);
    p.with_clip_rect(r.shrink(2.0)).galley(r.left_top() + vec2(6.0, 17.0), g, TEXT_DIM);
    theme::mark(ui.ctx(), format!("{mark}:{}", c.name), r);
    let tip = if c.desc.trim().is_empty() { c.name.clone() } else { c.desc.replace("\\n", "\n") };
    resp.on_hover_text(tip).clicked()
}

fn tile(ui: &mut egui::Ui, set: &IconSet, w: f32, icon: Icon, label: &str, on: bool, mark: String, tip: &str) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(w, 40.0), Sense::click());
    let p = ui.painter();
    p.rect_filled(r, theme::RADIUS, if on { theme::ACCENT_BG } else if resp.hovered() { theme::SURFACE_HI } else { theme::SURFACE });
    p.rect_stroke(r, theme::RADIUS, egui::Stroke::new(1.0, if on { ACCENT } else { theme::LINE }), egui::StrokeKind::Inside);
    let ir = egui::Rect::from_center_size(egui::pos2(r.left() + 20.0, r.center().y), vec2(24.0, 24.0));
    theme::ent_badge(p, set, ir.center(), 26.0, icon, super::browser::kind_tint(icon));
    let text = egui::Rect::from_min_max(egui::pos2(r.left() + 38.0, r.top()), egui::pos2(r.right() - 4.0, r.bottom()));
    let g = p.layout(label.to_string(), egui::FontId::proportional(12.5), if on { TEXT } else { TEXT_DIM }, text.width());
    p.galley(egui::pos2(text.left(), r.center().y - g.size().y / 2.0), g, TEXT);
    let resp = resp.on_hover_text(crate::cmds::fill(tip));
    theme::mark(ui.ctx(), mark, resp.rect);
    resp.clicked()
}

fn metres(v: f32) -> String {
    crate::names::num((v / UNITS_PER_M) as f64, 1)
}

/// The tool's panel: «Игровые объекты» by what they do, what the chosen one does, its settings; then the
/// game's other classes for those who know them.
pub fn tool_panel(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, vfs: &Arc<Vfs>, playing: Option<&str>) {
    super::prop::title(ui, "Объекты игры");
    // 2 pt slack: rounding a full-width row makes the resizable panel grow by a point and shrink back every frame
    let tile_w = ((ui.available_width() - 6.0 - 2.0) / 2.0).floor();
    let set = &u.icons;
    let t = &mut u.thing;
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(18.0, 22.0), Sense::hover());
        icons::paint(ui.painter(), egui::Rect::from_center_size(r.center(), vec2(14.0, 14.0)), Icon::Search, TEXT_DIM, set);
        let s = ui.add(egui::TextEdit::singleline(&mut t.find).hint_text("Найти: дверь, аптечка, зомби, npc_zombie…").desired_width(ui.available_width() - 4.0));
        theme::mark(ui.ctx(), "thing:find", s.rect);
    });
    let words: Vec<String> = t.find.trim().to_lowercase().split_whitespace().map(str::to_string).collect();
    let mut shown = 0;
    let mut go: Option<Tool> = None;
    for (g, title) in things::GROUPS {
        let kinds: Vec<&Kind> = things::KINDS.iter().filter(|k| k.group == *g && kind_matches(k, &words)).collect();
        let links: Vec<&Link> = LINKS.iter().filter(|l| l.group == *g && link_matches(l, &words)).collect();
        if kinds.is_empty() && links.is_empty() {
            continue;
        }
        shown += kinds.len() + links.len();
        let r = ui.label(egui::RichText::new(*title).size(12.0).color(TEXT_DIM));
        theme::mark(ui.ctx(), format!("thing:group:{g}"), r.rect);
        egui::Grid::new(("thing_kinds", *g)).spacing(vec2(6.0, 6.0)).show(ui, |ui| {
            let mut i = 0;
            for l in &links {
                if i > 0 && i % 2 == 0 {
                    ui.end_row();
                }
                i += 1;
                let on = l.key == things::OTHER && t.kind == things::OTHER;
                if tile(ui, set, tile_w, l.icon, l.label, on, format!("thing:link:{}", l.key), l.what) {
                    match l.key {
                        "light" => go = Some(Tool::Light),
                        "models" => go = Some(Tool::Place(String::new())),
                        _ => t.kind = things::OTHER,
                    }
                }
            }
            for k in &kinds {
                if i > 0 && i % 2 == 0 {
                    ui.end_row();
                }
                i += 1;
                if tile(ui, set, tile_w, k.icon, k.label, t.kind == k.key, format!("thing:kind:{}", k.key), k.what) {
                    t.kind = k.key;
                    t.camera_for = None;
                }
            }
        });
        ui.add_space(4.0);
    }
    // the game's own classes answer the same words: by name in the engine or by their Russian name
    if !words.is_empty() && t.kind != things::OTHER {
        if let Some(f) = crate::fgd::current() {
            let found = crate::gameobj::search(&f, &words.join(" "));
            if !found.is_empty() {
                let r = ui.label(egui::RichText::new(format!("Любой объект игры: найдено {}", found.len())).size(12.0).color(TEXT_DIM));
                theme::mark(ui.ctx(), "thing:group:found", r.rect);
                for c in found.iter().take(6) {
                    if class_row(ui, c, t.other.as_ref().is_some_and(|o| o.0 == c.name) && t.kind == things::OTHER, "thing:found") {
                        t.kind = things::OTHER;
                        t.other = Some((c.name.clone(), c.solid));
                    }
                }
                if found.len() > 6 {
                    let b = ui.small_button(format!("Все {} в «Любом объекте игры»", found.len()));
                    theme::mark(ui.ctx(), "thing:found:all", b.rect);
                    if b.clicked() {
                        t.kind = things::OTHER;
                    }
                }
                shown += found.len();
            }
        }
    }
    if !words.is_empty() && shown == 0 {
        ui.label(theme::faint("Ничего не нашлось. Попробуйте другое слово или имя класса игры по-английски."));
    }
    if let Some(tool) = go {
        if matches!(tool, Tool::Place(_)) {
            u.tab = super::Tab::Browser;
            u.browser.source = super::browser::Source::Catalog;
        }
        u.tool = tool;
        return;
    }
    if t.kind == things::OTHER {
        other_list(ui, t, &words);
        return;
    }
    let k = t.kind();
    super::prop::section(ui, k.label);
    ui.add(egui::Label::new(egui::RichText::new(k.what).size(13.0).color(TEXT)).wrap());
    if !k.variants.is_empty() {
        let cur = t.variant.get(k.key).copied().unwrap_or(k.class);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            for (c, w) in k.variants {
                let r = theme::chip(ui, set, None, w, None, cur == *c);
                theme::mark(ui.ctx(), format!("thing:variant:{c}"), r.rect);
                if r.clicked() {
                    t.variant.insert(k.key, c);
                }
            }
        });
    }
    let mech = things::mech_of(k).is_some();
    if let (Mount::Zone(s), false) = (k.mount, mech) {
        ui.label(theme::faint(format!("Зона {} × {} м, высота {} м; размер потом меняют, потянув за края.", metres(s[0]), metres(s[1]), metres(s[2]))));
    }
    if matches!(k.key, "message" | "hint") {
        ui.horizontal(|ui| {
            ui.label(theme::dim("Текст"));
            let r = ui.add(egui::TextEdit::singleline(&mut t.text).hint_text(if k.key == "hint" { "Найдите ключ" } else { "Надпись" }).desired_width(ui.available_width() - 4.0));
            theme::mark(ui.ctx(), "thing:text", r.rect);
        });
    }
    match k.key {
        "spawn" => {
            super::prop::note(ui, "Нажмите {mouse:left} по земле или полу. {mouse:wheel} или Z / X — повернуть, куда игрок будет смотреть.");
        }
        "sound" => {
            ui.horizontal(|ui| {
                let on = playing.is_some_and(|p| p.trim_start_matches("sound/") == t.sound);
                let b = theme::icon_button_sized(ui, set, if on { Icon::Stop } else { Icon::Play }, if on { "Остановить" } else { "Послушать" }, on, true, 24.0);
                theme::mark(ui.ctx(), "thing:sound:play", b.rect);
                if b.clicked() {
                    actions.push(if on { Action::Sound { entity: None, play: None, looped: false, volume: None, stop: true } } else { Action::Sound { entity: None, play: Some(t.sound.clone()), looped: false, volume: Some(0.8), stop: false } });
                }
                let r = ui.add(egui::Label::new(egui::RichText::new(crate::names::short(&t.sound)).strong()).truncate()).on_hover_text(&t.sound);
                theme::mark(ui.ctx(), "thing:sound:name", r.rect);
            });
            if let Some((s, c)) = loop_line(t.loops.get(&t.sound).copied()) {
                ui.label(egui::RichText::new(s).size(12.0).color(c));
            }
            if let Some(s) = sound_picker(ui, t, set, actions, vfs, playing, "tool") {
                t.sound = s;
            }
            super::prop::note(ui, "Нажмите {mouse:left} по месту — там встанет звук. Свои звуки — во вкладке «Ресурсы»: нажмите там на звук, и он возьмётся сюда.");
        }
        "rope" => super::rope::options(ui, u),
        "teleport" => {
            super::prop::note(ui, &format!("{{mouse:left}} по полу — встанет зона, а её выход — в {} м впереди. Z / X поворачивают, куда смотрит выход; сам выход потом переносят куда нужно.", metres(things::TELEPORT_REACH)));
        }
        "push" => {
            super::prop::note(ui, "{mouse:left} по полу — встанет зона. Стрелка показывает, куда она толкает; Z / X её поворачивают.");
        }
        "mirror" => {
            super::prop::note(ui, "{mouse:left} по стене — повесить зеркало, его середина встанет на это место. Размер — потом в его карточке.");
            let r = ui.add(egui::Label::new(theme::faint("Игра рисует одно отражение за раз: из двух зеркал в разных стенах, когда их видно вместе, верно отражает одно, а рядом с водой зеркало может ничего не отразить. Несколько зеркал в одной стене работают вместе.")).wrap());
            theme::mark(ui.ctx(), "thing:mirror:limit", r.rect);
        }
        "camera_screen" if t.camera_step().is_some() => {
            let r = ui.add(egui::Label::new(egui::RichText::new(crate::cmds::fill("Теперь {mouse:left} там, где будет камера: по стене, полу или потолку. Со стены она смотрит в комнату чуть вниз; на полу стоит на подставке и смотрит прямо, с потолка — вниз; в обоих случаях в ту сторону, куда смотрите вы. Esc — хватит: камера останется прежней, а у нового экрана её не будет.")).color(ACCENT)).wrap());
            theme::mark(ui.ctx(), "thing:screen:camera_step", r.rect);
        }
        "camera_screen" => {
            super::prop::note(ui, "{mouse:left} по стене — повесить экран, затем {mouse:left} там, где будет камера. Куда она смотрит и размер — потом в карточке экрана.");
            let r = ui.add(egui::Label::new(theme::faint("У экранов игры одна общая картинка: если на карте экраны с разными камерами и игра рисует их сразу, все экраны покажут кадр одной из них. Экраны с одной камеры работают вместе.")).wrap());
            theme::mark(ui.ctx(), "thing:screen:limit", r.rect);
        }
        _ if mech => {
            super::prop::note(ui, "{mouse:left} по земле или полу — встанет блок, который это делает. Z / X — повернуть. Размер меняют, потянув за края; любой свой блок делают таким же в его карточке, раздел «Механизм».");
        }
        _ if matches!(k.mount, Mount::Zone(_)) => {
            super::prop::note(ui, "{mouse:left} по полу — встанет зона. В игре её не видно.");
        }
        _ => {
            let on_wall = matches!(k.mount, Mount::Surface(_));
            super::prop::note(ui, if on_wall { "Нажмите {mouse:left} по земле, стене или потолку: вещь смотрит от поверхности." } else { "Нажмите {mouse:left} по земле или полу — там она встанет." });
        }
    }
}

/// «Другие объекты»: every class of the game's descriptions, found by its name or words of its description.
fn other_list(ui: &mut egui::Ui, t: &mut ThingUi, words: &[String]) {
    let Some(f) = crate::fgd::current() else {
        ui.label(theme::faint("Описания объектов игры не найдены: нужна папка Garry's Mod (bin/*.fgd)."));
        return;
    };
    let r = ui.label(theme::faint(format!("Все объекты, что знает игра, — {} штук. Ищите в поле выше по-русски или по имени в игре (npc_zombie, trigger_once).", f.list().len())));
    theme::mark(ui.ctx(), "thing:other:about", r.rect);
    let q = words.join(" ");
    let found = crate::gameobj::search(&f, &q);
    egui::ScrollArea::vertical().id_salt("thing_other").max_height(220.0).auto_shrink([false, true]).show_rows(ui, 34.0, found.len().min(400), |ui, range| {
        for i in range {
            let c = found[i];
            let on = t.other.as_ref().is_some_and(|o| o.0 == c.name);
            if class_row(ui, c, on, "thing:other") {
                t.other = Some((c.name.clone(), c.solid));
            }
        }
    });
    match &t.other {
        Some((c, solid)) => {
            let r = ui.label(egui::RichText::new(c.as_str()).strong());
            theme::mark(ui.ctx(), "thing:other:chosen", r.rect);
            super::prop::note(ui, if *solid { "{mouse:left} по полу — встанет зона 2,4 × 2,4 м; края потом тянут. Её настройки — в карточке." } else { "{mouse:left} по месту — встанет объект. Его настройки — в карточке." });
        }
        None => {
            ui.label(theme::faint("Нажмите на строку, чтобы взять объект."));
        }
    }
}

/// A word by the cursor when the thing cannot go where it points.
pub fn cursor_hint(ctx: &egui::Context, u: &UiState) {
    // the screen is hung and the next click is the camera's: said where the eye is, not in the panel
    if let (Tool::Thing, Some(_), None, Some(p)) = (&u.tool, u.thing.camera_step(), u.thing.refuse, ctx.pointer_hover_pos()) {
        if theme::view_rect().contains(p) {
            let r = egui::Area::new(egui::Id::new("thing_camera_step")).fixed_pos(p + vec2(16.0, 14.0)).constrain_to(theme::view_rect()).order(egui::Order::Tooltip).interactable(false).show(ctx, |ui| {
                ui.set_max_width(theme::hint_wrap());
                egui::Frame::popup(ui.style()).show(ui, |ui| ui.label(egui::RichText::new(crate::cmds::fill("Теперь камера: {mouse:left} там, откуда она будет смотреть")).color(ACCENT)))
            });
            theme::mark(ctx, "thing:camera_hint", r.response.rect);
        }
        return;
    }
    let (Tool::Thing, Some(text), Some(p)) = (&u.tool, u.thing.refuse, ctx.pointer_hover_pos()) else { return };
    let r = egui::Area::new(egui::Id::new("thing_refuse")).fixed_pos(p + vec2(16.0, 14.0)).constrain_to(theme::view_rect()).order(egui::Order::Tooltip).interactable(false).show(ctx, |ui| {
        ui.set_max_width(theme::hint_wrap());
        egui::Frame::popup(ui.style()).show(ui, |ui| ui.label(egui::RichText::new(text).color(WARN)));
    });
    theme::mark(ctx, "thing:refuse", r.response.rect);
}

/// Search and a list of sounds; a click on a row returns that sound (as written in `message`).
fn sound_picker(ui: &mut egui::Ui, t: &mut ThingUi, set: &IconSet, actions: &mut Actions, vfs: &Arc<Vfs>, playing: Option<&str>, salt: &str) -> Option<String> {
    let all = t.sounds(vfs);
    let mut pick = None;
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(18.0, 22.0), Sense::hover());
        icons::paint(ui.painter(), egui::Rect::from_center_size(r.center(), vec2(14.0, 14.0)), Icon::Search, TEXT_DIM, set);
        let s = ui.add(egui::TextEdit::singleline(&mut t.search).hint_text("Найти звук: вода, огонь, ветер, water…").desired_width(ui.available_width() - 4.0));
        theme::mark(ui.ctx(), format!("thing:{salt}:search"), s.rect);
    });
    let words: Vec<String> = t.search.trim().to_lowercase().split_whitespace().map(|w| ru_word(w).to_string()).collect();
    let rows: Vec<&String> = all.iter().filter(|s| words.iter().all(|w| s.contains(w.as_str()))).take(300).collect();
    ui.label(theme::faint(if t.search.trim().is_empty() { format!("звуков в игре и проекте: {}", all.len()) } else { format!("найдено: {}{}", rows.len(), if rows.len() == 300 { " и больше" } else { "" }) }));
    egui::ScrollArea::vertical().id_salt(("thing_sounds", salt)).max_height(170.0).auto_shrink([false, true]).show_rows(ui, 22.0, rows.len(), |ui, range| {
        for i in range {
            let s = rows[i];
            ui.horizontal(|ui| {
                let on = playing.is_some_and(|p| p.trim_start_matches("sound/") == s.as_str());
                if theme::icon_button_sized(ui, set, if on { Icon::Stop } else { Icon::Play }, if on { "Остановить" } else { "Послушать" }, on, true, 20.0).clicked() {
                    actions.push(if on { Action::Sound { entity: None, play: None, looped: false, volume: None, stop: true } } else { Action::Sound { entity: None, play: Some(s.clone()), looped: false, volume: Some(0.8), stop: false } });
                }
                let own = vfs.is_project(&format!("sound/{s}"));
                let text = if own { format!("{s} · свой") } else { s.clone() };
                let r = ui.add(egui::Label::new(egui::RichText::new(text).size(12.5).color(if t.sound == *s { ACCENT } else { TEXT })).truncate().sense(Sense::click()));
                theme::mark(ui.ctx(), format!("thing:{salt}:item:{i}"), r.rect);
                if r.on_hover_text("Нажмите — взять этот звук").clicked() {
                    pick = Some(s.clone());
                }
            });
        }
    });
    pick
}

/// A few Russian words for the sound folders of the game, so a beginner finds them in his language.
fn ru_word(w: &str) -> &str {
    match w {
        "вода" | "воды" | "ручей" | "река" => "water",
        "огонь" | "огня" | "костёр" | "костер" => "fire",
        "ветер" | "ветра" => "wind",
        "птицы" | "птица" => "bird",
        "дождь" => "rain",
        "гром" => "thunder",
        "машина" | "мотор" => "machine",
        "колокол" => "bell",
        "шаги" => "footsteps",
        "дверь" => "door",
        "собака" => "dog",
        "сверчки" | "сверчок" => "cricket",
        _ => w,
    }
}

// ------------------------------------------------------------------------------------------ placing

/// Where a click on `hit` puts a thing of `k`, and its angles; `None` where it cannot go.
pub fn spot(world: &World, mount: Mount, hit: (Vec3, Vec3), yaw: f32) -> Option<(Vec3, [f32; 3], Vec3)> {
    let (p, n) = hit;
    let view = world.resource::<ViewState>();
    let flat = n.y > 0.7;
    let snap = |mut q: Vec3| {
        if view.snap && flat {
            q.x = editor::snap_value(q.x, view.grid);
            q.z = editor::snap_value(q.z, view.grid);
        }
        q
    };
    match mount {
        Mount::Floor | Mount::Zone(_) => flat.then(|| (snap(p), [0.0, yaw, 0.0], Vec3::Y)),
        Mount::Feet => {
            if !flat {
                return None;
            }
            let o = things::spawn_feet(world, snap(p))?;
            Some((o, [0.0, yaw, 0.0], Vec3::Y))
        }
        Mount::Above(h) => {
            let o = if flat { snap(p) + Vec3::Y * h } else { p + n * h.max(8.0) };
            Some((o, [0.0, yaw, 0.0], Vec3::Y))
        }
        Mount::Surface(off) => {
            let o = if flat { snap(p) } else { p };
            Some((o + n * off, things::angles_along(n), n))
        }
        Mount::Wall(_) => {
            let src = crate::scene::to_source(n);
            let level = crate::mirror::level([src[0] as f64, src[1] as f64, src[2] as f64])?;
            let n = Vec3::new(level[0] as f32, level[2] as f32, -level[1] as f32);
            let mut q = p;
            if view.snap {
                q.y = editor::snap_value(q.y, view.grid);
            }
            Some((q, things::angles_along(n), n))
        }
    }
}

/// The box of a zone `size` big standing on `bottom` (Source units), its corners.
pub fn zone_box(bottom: [f32; 3], size: [f32; 3]) -> ([f64; 3], [f64; 3]) {
    let b = bottom.map(|v| v.round() as f64);
    let s = size.map(|v| v as f64);
    ([b[0] - s[0] / 2.0, b[1] - s[1] / 2.0, b[2]], [b[0] + s[0] / 2.0, b[1] + s[1] / 2.0, b[2] + s[2]])
}

/// The tool in the 3D view: keeps where the next click goes and places on a click.
pub fn viewport(world: &mut World, hit: Option<(Vec3, Vec3)>, clicked: bool, yaw: f32) {
    // the screen waited for may be gone (undone, deleted) or no longer a screen: the wait ends, and this click
    // does not hang a new screen the person did not ask for
    let waiting = world.resource::<UiState>().thing.camera_for;
    if waiting.is_some_and(|b| !crate::screen::is_screen_brush(&world.resource::<editor::Editor>().doc, b)) {
        let mut u = world.resource_mut::<UiState>();
        u.thing.camera_for = None;
        u.thing.ghost = None;
        return;
    }
    let (k, other, class, mount, text, camera) = {
        let t = &world.resource::<UiState>().thing;
        (t.kind(), t.kind == things::OTHER, t.class(), t.mount(), t.text.clone(), t.camera_step())
    };
    let none = other && class.is_empty();
    let g = hit.filter(|_| !none).and_then(|h| spot(world, mount, h, yaw));
    let refuse = match (hit, g) {
        _ if none => Some("Сначала выберите объект в списке"),
        (Some(_), None) if mount == Mount::Feet => Some("Точку появления — на землю или пол"),
        (Some(_), None) if matches!(mount, Mount::Zone(_)) && !other && things::mech_of(k).is_some() => Some("Ставится на землю или пол"),
        (Some(_), None) if matches!(mount, Mount::Zone(_)) => Some("Зону ставят на землю или пол"),
        (Some(_), None) if k.key == "fire" && !other => Some("Огонь горит только на земле или полу"),
        (Some(_), None) if matches!(mount, Mount::Wall(_)) && k.key == "camera_screen" => Some("Экран вешают на стену"),
        (Some(_), None) if matches!(mount, Mount::Wall(_)) => Some("Зеркало вешают на стену"),
        (Some(_), None) => Some("Сюда не встанет: только на землю или пол"),
        _ => None,
    };
    {
        let mut u = world.resource_mut::<UiState>();
        u.thing.ghost = g;
        u.thing.refuse = refuse;
        u.ghost_origin = g.map(|g| g.0);
    }
    let Some((o, angles, n)) = g.filter(|_| clicked) else {
        return;
    };
    if let Some(brush) = camera {
        let (at, normal) = (crate::scene::to_source(o), crate::scene::to_source(n));
        world.resource_mut::<Actions>().push(Action::Game(crate::gameobj::GameReq::ScreenCamera { brush, at: at.map(|v| v as f64), normal: normal.map(|v| v as f64) }));
        return;
    }
    if let (Mount::Wall(s), "camera_screen") = (mount, k.key) {
        let (at, normal) = (crate::scene::to_source(o), crate::scene::to_source(n));
        world.resource_mut::<Actions>().push(Action::Game(crate::gameobj::GameReq::Screen { at: at.map(|v| v as f64), normal: normal.map(|v| v as f64), w: Some(s[0] as f64) }));
        return;
    }
    if let Mount::Wall(s) = mount {
        let (at, normal) = (crate::scene::to_source(o), crate::scene::to_source(n));
        world.resource_mut::<Actions>().push(Action::Game(crate::gameobj::GameReq::Mirror {
            at: at.map(|v| v as f64),
            normal: normal.map(|v| v as f64),
            w: Some(s[0] as f64),
            h: Some(s[1] as f64),
        }));
        return;
    }
    if let (Mount::Zone(s), Some(m)) = (mount, things::mech_of(k).filter(|_| !other)) {
        let (lo, hi) = zone_box(crate::scene::to_source(o), things::turned(s, angles[1]));
        world.resource_mut::<Actions>().push(Action::Mech(crate::mech::MechReq::Make { kind: m.to_string(), ids: None, lo: Some(lo), hi: Some(hi) }));
        return;
    }
    if let Mount::Zone(s) = mount {
        let b = crate::scene::to_source(o);
        let (lo, hi) = zone_box(b, s);
        let t = (!text.trim().is_empty()).then_some(text);
        world.resource_mut::<Actions>().push(Action::Game(crate::gameobj::GameReq::Zone {
            kind: (!other).then(|| k.key.to_string()),
            class: other.then_some(class),
            lo,
            hi,
            yaw: Some(angles[1]),
            text: t,
        }));
        return;
    }
    let mut kv = if other {
        let mut m = serde_json::Map::new();
        for (a, b) in crate::gameobj::fgd_defaults(&class) {
            m.insert(a, serde_json::Value::String(b));
        }
        m.insert("angles".into(), serde_json::Value::String(crate::doc::fmt_vec3(angles)));
        m
    } else {
        let sound = world.resource::<UiState>().thing.sound.clone();
        things::place_kv(k, angles, Some(&sound))
    };
    for (a, b) in things::variant_keys(&class) {
        kv.insert(a.to_string(), serde_json::Value::String(b.to_string()));
    }
    if k.key == "message" && !other && !text.trim().is_empty() {
        kv.insert("message".into(), serde_json::Value::String(text));
    }
    world.resource_mut::<Actions>().push(Action::Place {
        model: None,
        class: Some(class),
        pos: Some(crate::scene::to_source(o)),
        angles: Some(angles),
        skin: None,
        ground: false,
        color: None,
        brightness: None,
        kv: Some(kv),
        cut: None,
    });
}

/// The box a zone will take, with the push arrow or the teleport's exit.
pub fn draw_zone_ghost(g: &mut Gizmos, bottom: Vec3, size: [f32; 3], yaw: f32, key: &str, c: Color) {
    // Source x, y, z sizes are Bevy x, z, y
    let s = Vec3::new(size[0], size[2], size[1]);
    g.cube(Transform::from_translation(bottom + Vec3::Y * s.y * 0.5).with_scale(s), c);
    let fwd = crate::scene::view_dir(0.0, yaw);
    let mid = bottom + Vec3::Y * s.y * 0.5;
    match key {
        "push" => {
            g.arrow(mid - fwd * s.x * 0.4, mid + fwd * s.x * 0.6, c);
        }
        "teleport" => {
            let src = crate::scene::to_source(bottom);
            let exit = Vec3::from_array(crate::scene::to_bevy32(things::teleport_exit(src, yaw)));
            g.line(mid, exit + Vec3::Y * 36.0, c.with_alpha(0.6));
            draw_spawn(g, exit, fwd, Color::srgb(0.55, 0.85, 1.0));
        }
        _ => {}
    }
}

/// The player's box with an arrow where he looks.
pub fn draw_spawn(g: &mut Gizmos, feet: Vec3, fwd: Vec3, c: Color) {
    let fwd = Vec3::new(fwd.x, 0.0, fwd.z).normalize_or(Vec3::X);
    let rot = Quat::from_rotation_arc(Vec3::X, fwd);
    let h = things::HULL_HEIGHT;
    let w = things::HULL_HALF * 2.0;
    g.cube(Transform::from_translation(feet + Vec3::Y * h * 0.5).with_rotation(rot).with_scale(Vec3::new(w, h, w)), c);
    let eye = feet + Vec3::Y * 64.0;
    g.arrow(eye, eye + fwd * 40.0, c);
    g.circle(Isometry3d::new(feet + Vec3::Y * 0.5, Quat::from_rotation_arc(Vec3::Z, Vec3::Y)), things::HULL_HALF, c.with_alpha(0.6));
}

fn num(e: &Ent, k: &str, d: f32) -> f32 {
    e.get(k).and_then(|v| v.trim().parse::<f32>().ok()).unwrap_or(d)
}

/// The shape of a selected game thing: smoke column, steam jet, fire size, sparks, reflections.
pub fn draw_shape(g: &mut Gizmos, e: &Ent, o: Vec3, fwd: Vec3) {
    let up = Quat::from_rotation_arc(Vec3::Z, Vec3::Y);
    match e.class().to_ascii_lowercase().as_str() {
        "env_fire" => {
            let s = num(e, "firesize", 64.0);
            let c = Color::srgb(1.0, 0.55, 0.25);
            g.circle(Isometry3d::new(o + Vec3::Y, up), s * 0.5, c);
            g.line(o, o + Vec3::Y * s, c);
        }
        "env_smokestack" => {
            let len = num(e, "JetLength", 180.0);
            let c = Color::srgb(0.75, 0.78, 0.85);
            g.line(o, o + Vec3::Y * len, c);
            g.circle(Isometry3d::new(o + Vec3::Y * len, up), num(e, "BaseSpread", 20.0).max(4.0) + num(e, "EndSize", 30.0), c.with_alpha(0.6));
        }
        "env_steam" => {
            let len = num(e, "JetLength", 80.0);
            g.arrow(o, o + fwd * len, Color::srgb(0.85, 0.9, 1.0));
        }
        "env_spark" => {
            g.arrow(o, o + fwd * 24.0, Color::srgb(1.0, 0.88, 0.4));
        }
        "env_cubemap" => {
            g.sphere(Isometry3d::from_translation(o), 16.0, Color::srgb(0.66, 0.84, 0.94));
        }
        _ => {}
    }
}

// ------------------------------------------------------------------------------------------ the card

fn set_kv(actions: &mut Actions, pairs: &[(&str, String)]) {
    let mut kv = serde_json::Map::new();
    for (k, v) in pairs {
        kv.insert((*k).to_string(), serde_json::Value::String(v.clone()));
    }
    actions.push(Action::Set { ids: None, model: None, skin: None, class: None, kv: Some(kv) });
}

fn committed(r: &egui::Response) -> bool {
    r.drag_stopped() || (r.changed() && !r.dragged())
}

fn slider_m(ui: &mut egui::Ui, actions: &mut Actions, e: &Ent, key: &str, d: f32, range: std::ops::RangeInclusive<f32>, text: &str, mark: &str) {
    let mut m = num(e, key, d) / UNITS_PER_M;
    let r = ui.add(egui::Slider::new(&mut m, range).step_by(0.1).suffix(" м").text(text));
    theme::mark(ui.ctx(), mark.to_string(), r.rect);
    if committed(&r) {
        set_kv(actions, &[(key, crate::doc::fmt_num((m * UNITS_PER_M).round()))]);
    }
}

/// Blocks of the game things the card has none for yet; true when it drew one.
pub fn card_block(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, id: u64, e: &Ent) -> bool {
    let lc = e.class().to_ascii_lowercase();
    if things::is_spawn(&lc) {
        theme::section(ui, "Точка появления");
        ui.label(theme::dim("Здесь игрок появляется на карте. Стрелка над ней — куда он смотрит."));
        match u.thing.spawn.filter(|s| s.0 == id) {
            Some((_, _, Some(t))) => {
                let r = ui.colored_label(theme::ERROR, format!("Стоит {}. Поднимите её на землю («На землю») или перенесите.", t.text()));
                theme::mark(ui.ctx(), "thing:spawn:warn", r.rect);
            }
            Some((_, _, None)) => {
                let r = ui.label(egui::RichText::new("Стоит свободно: игрок поместится.").size(12.5).color(theme::AXIS[1]));
                theme::mark(ui.ctx(), "thing:spawn:ok", r.rect);
            }
            None => {}
        }
        let a = e.vec3("angles").unwrap_or([0.0; 3]);
        let mut yaw = a[1].rem_euclid(360.0).round();
        let r = ui.add(egui::Slider::new(&mut yaw, 0.0..=355.0).step_by(5.0).suffix("°").text("Смотрит"));
        theme::mark(ui.ctx(), "thing:spawn:yaw", r.rect);
        if committed(&r) {
            actions.push(Action::Transform { items: vec![TfItem { id, origin: None, angles: Some([a[0], yaw, a[2]]), scale: None }], notice: None });
        }
        return true;
    }
    match lc.as_str() {
        "env_smokestack" => {
            theme::section(ui, "Дым");
            slider_m(ui, actions, e, "JetLength", 180.0, 0.5..=20.0, "высота столба", "thing:smoke:height");
            let mut rate = num(e, "Rate", 20.0);
            let r = ui.add(egui::Slider::new(&mut rate, 1.0..=100.0).text("густота"));
            if committed(&r) {
                set_kv(actions, &[("Rate", crate::doc::fmt_num(rate.round()))]);
            }
            on_off(ui, actions, e, "InitialState");
        }
        "env_steam" => {
            theme::section(ui, "Пар");
            slider_m(ui, actions, e, "JetLength", 80.0, 0.2..=10.0, "длина струи", "thing:steam:length");
            ui.label(theme::faint("Струя бьёт по стрелке; повернуть — «Вращать»."));
            on_off(ui, actions, e, "InitialState");
        }
        "env_spark" => {
            theme::section(ui, "Искры");
            let mut d = num(e, "MaxDelay", 2.0);
            let r = ui.add(egui::Slider::new(&mut d, 0.2..=15.0).step_by(0.1).suffix(" с").text("пауза до"));
            theme::mark(ui.ctx(), "thing:spark:delay", r.rect);
            if committed(&r) {
                set_kv(actions, &[("MaxDelay", crate::doc::fmt_num(d))]);
            }
            let mag = num(e, "Magnitude", 1.0) as i32;
            ui.horizontal(|ui| {
                ui.label(theme::dim("Сколько искр"));
                for (v, t) in [(1, "мало"), (2, "средне"), (5, "много"), (8, "сноп")] {
                    if ui.selectable_label(mag == v, t).clicked() && mag != v {
                        set_kv(actions, &[("Magnitude", v.to_string())]);
                    }
                }
            });
        }
        "env_cubemap" => {
            theme::section(ui, "Точка отражений");
            ui.add(egui::Label::new(theme::dim(things::kind("cubemap").map(|k| k.what).unwrap_or_default())).wrap());
            ui.label(theme::faint("Сама ничего не показывает; в игре её не видно."));
        }
        _ => return false,
    }
    true
}

fn on_off(ui: &mut egui::Ui, actions: &mut Actions, e: &Ent, key: &str) {
    let mut on = num(e, key, 1.0) != 0.0;
    if ui.checkbox(&mut on, "Идёт с начала игры").on_hover_text("Выключено — будет ждать сигнала: связи между вещами появятся в следующем шаге").changed() {
        set_kv(actions, &[(key, if on { "1" } else { "0" }.to_string())]);
    }
}

/// «Звук в точке» extras on the sound card: another sound, repeat, start at once.
pub fn sound_extra(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, id: u64, e: &Ent, vfs: Option<&Arc<Vfs>>, playing: Option<&str>) {
    let f = things::flags(e);
    let mut looped = f & things::SF_SOUND_NOT_LOOPED == 0;
    let mut start = f & things::SF_SOUND_START_SILENT == 0;
    let mut everywhere = f & things::SF_SOUND_EVERYWHERE != 0;
    let mut nf = f;
    ui.horizontal_wrapped(|ui| {
        let r = ui.checkbox(&mut looped, "Повторять").on_hover_text("Звук играет по кругу");
        theme::mark(ui.ctx(), "thing:sound:loop", r.rect);
        if r.changed() {
            nf = things::with_flag(nf, things::SF_SOUND_NOT_LOOPED, !looped);
        }
        let r = ui.checkbox(&mut start, "Играть с начала").on_hover_text("Выключено — звук будет ждать сигнала: связи между вещами появятся в следующем шаге");
        theme::mark(ui.ctx(), "thing:sound:start", r.rect);
        if r.changed() {
            nf = things::with_flag(nf, things::SF_SOUND_START_SILENT, !start);
        }
        let r = ui.checkbox(&mut everywhere, "Слышно везде").on_hover_text("Одинаково громко на всей карте, без шара");
        if r.changed() {
            nf = things::with_flag(nf, things::SF_SOUND_EVERYWHERE, everywhere);
        }
    });
    if nf != f {
        set_kv(actions, &[("spawnflags", nf.to_string())]);
    }
    let msg = e.get("message").unwrap_or("").to_string();
    if looped {
        if let Some((s, c)) = loop_line(u.thing.loops.get(&msg).copied()) {
            ui.label(egui::RichText::new(s).size(12.0).color(c));
        }
    }
    let Some(vfs) = vfs else { return };
    let open = u.thing.picking == Some(id);
    let b = ui.button(if open { "Готово" } else { "Сменить звук…" });
    theme::mark(ui.ctx(), "thing:sound:change", b.rect);
    if b.clicked() {
        u.thing.picking = if open { None } else { Some(id) };
    }
    if open {
        let set = &u.icons;
        if let Some(s) = sound_picker(ui, &mut u.thing, set, actions, vfs, playing, "card") {
            set_kv(actions, &[("message", s)]);
        }
    }
}

// ------------------------------------------------------------------------------------------ game objects

fn io_set(actions: &mut Actions, id: u64, pairs: &[(&str, Option<String>)]) {
    actions.push(io_req(id, pairs));
}

fn io_req(id: u64, pairs: &[(&str, Option<String>)]) -> Action {
    let kv = pairs.iter().map(|(k, v)| ((*k).to_string(), v.clone().map_or(serde_json::Value::Null, serde_json::Value::String))).collect();
    Action::Io(crate::outputs::IoReq::Set { id, kv })
}

/// A key's text typed into the editor's own buffer (see `typing`) and written for this thing whatever comes next.
fn typed_key(ui: &mut egui::Ui, id: u64, key: &str, cur: &str, look: impl FnOnce(egui::TextEdit<'_>) -> egui::TextEdit<'_>) -> egui::Response {
    let (k, was) = (key.to_string(), cur.to_string());
    super::typing::text(ui, super::typing::Owner::Ent(id), egui::Id::new(("thing_key", id, key.to_string())), cur, look, move |t| (t != was).then(|| io_req(id, &[(k.as_str(), Some(t.to_string()))]))).resp
}

fn hnum(h: &Head, k: &str, d: f32) -> f32 {
    h.get(k).and_then(|v| v.trim().parse::<f32>().ok()).unwrap_or(d)
}

fn hflags(h: &Head) -> u32 {
    h.get("spawnflags").and_then(|v| v.trim().parse::<i64>().ok()).unwrap_or(0).max(0) as u32
}

/// A text field written on Enter or when it loses the keyboard, if it changed.
fn text_key(ui: &mut egui::Ui, id: u64, h: &Head, key: &str, hint: &str, mark: &str) {
    let cur = h.get(key).unwrap_or("").to_string();
    let w = ui.available_width() - 4.0;
    let r = typed_key(ui, id, key, &cur, |t| t.hint_text(hint).desired_width(w));
    theme::mark(ui.ctx(), mark.to_string(), r.rect);
}

/// A number shown in metres, kept in engine units; written when the drag ends or the typed value is taken.
#[allow(clippy::too_many_arguments)]
fn metres_key(ui: &mut egui::Ui, actions: &mut Actions, id: u64, h: &Head, key: &str, d: f32, scale: f32, range: std::ops::RangeInclusive<f32>, text: &str, mark: &str) {
    let cur = hnum(h, key, d) * scale / UNITS_PER_M;
    let mut m = cur;
    let r = ui.add(egui::Slider::new(&mut m, range).step_by(0.1).suffix(" м").text(text));
    theme::mark(ui.ctx(), mark.to_string(), r.rect);
    if committed(&r) && (m - cur).abs() > 1e-3 {
        io_set(actions, id, &[(key, Some(crate::doc::fmt_num((m * UNITS_PER_M / scale).round())))]);
    }
}

/// Which way a thing faces, 0..355° about the vertical, written into an angles key.
fn yaw_key(ui: &mut egui::Ui, actions: &mut Actions, id: u64, h: &Head, key: &str, text: &str, mark: &str) {
    let a: Vec<f32> = h.get(key).unwrap_or("0 0 0").split_whitespace().filter_map(|v| v.parse().ok()).collect();
    let (p, y0) = (a.first().copied().unwrap_or(0.0), a.get(1).copied().unwrap_or(0.0));
    let mut y = y0.rem_euclid(360.0).round();
    let r = ui.add(egui::Slider::new(&mut y, 0.0..=355.0).step_by(5.0).suffix("°").text(text));
    theme::mark(ui.ctx(), mark.to_string(), r.rect);
    if committed(&r) && (y - y0.rem_euclid(360.0)).abs() > 0.5 {
        io_set(actions, id, &[(key, Some(crate::doc::fmt_vec3([p, y, 0.0])))]);
    }
}

fn find_named(ed: &editor::Editor, name: &str) -> Option<(u64, Head)> {
    if name.is_empty() {
        return None;
    }
    ed.doc.heads().into_iter().find(|(_, h)| h.get("targetname").is_some_and(|n| n.eq_ignore_ascii_case(name)))
}

fn select_point(actions: &mut Actions, id: u64) {
    actions.push(Action::Select { ids: Some(vec![id]), add: false, remove: false, toggle: false, clear: false, min: None, max: None, exact: true });
}

/// The game_text a hint zone shows, if the zone is one: its first «вошли → Display» row.
fn hint_text_of(ed: &editor::Editor, h: &Head) -> Option<(u64, Head)> {
    if !h.class().eq_ignore_ascii_case("trigger_multiple") && !h.class().eq_ignore_ascii_case("trigger_once") {
        return None;
    }
    crate::outputs::rows(&h.conn).into_iter().filter(|o| o.input.eq_ignore_ascii_case("Display")).find_map(|o| find_named(ed, &o.target).filter(|(_, t)| t.class().eq_ignore_ascii_case("game_text")))
}

/// Hand-made settings of a point game object (weapons, ammo, health, people, a text, a teleport's exit);
/// true when it drew them.
pub fn game_block(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, ed: &editor::Editor, id: u64) -> bool {
    let Some(h) = ed.doc.head(id) else { return false };
    let lc = h.class().to_ascii_lowercase();
    if let Some((k, _)) = things::variant_of(&lc) {
        theme::section(ui, k.label);
        ui.add(egui::Label::new(theme::dim(k.what)).wrap());
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            for (c, w) in k.variants {
                let r = theme::chip(ui, &u.icons, None, w, None, lc == *c);
                theme::mark(ui.ctx(), format!("game:variant:{c}"), r.rect);
                if r.clicked() && lc != *c {
                    let mut pairs: Vec<(&str, Option<String>)> = vec![("classname", Some(c.to_string()))];
                    let keep = things::variant_keys(c);
                    if k.key == "npc" {
                        for key in things::variant_only_keys() {
                            if h.get(key).is_some() && !keep.iter().any(|(a, _)| a.eq_ignore_ascii_case(key)) {
                                pairs.push((key, None));
                            }
                        }
                    }
                    for (a, b) in keep {
                        pairs.push((a, Some(b.to_string())));
                    }
                    io_set(actions, id, &pairs);
                }
            }
        });
        return true;
    }
    match lc.as_str() {
        "item_battery" => {
            theme::section(ui, "Броня");
            ui.add(egui::Label::new(theme::dim(things::kind("armor").map(|k| k.what).unwrap_or_default())).wrap());
        }
        "point_message" => {
            theme::section(ui, "Надпись в воздухе");
            text_key(ui, id, &h, "message", "Надпись", "game:message:text");
            metres_key(ui, actions, id, &h, "radius", 128.0, 1.0, 1.0..=40.0, "видно с", "game:message:radius");
            ui.label(theme::faint("Русские буквы в игре не проверены: если вместо них квадраты — пишите латиницей."));
        }
        "game_text" => {
            theme::section(ui, "Текст на экране");
            text_key(ui, id, &h, "message", "Подсказка", "game:hint:text");
            let mut s = hnum(&h, "holdtime", 4.0);
            let r = ui.add(egui::Slider::new(&mut s, 1.0..=20.0).step_by(0.5).suffix(" с").text("на экране"));
            if committed(&r) {
                io_set(actions, id, &[("holdtime", Some(crate::doc::fmt_num(s)))]);
            }
        }
        "info_teleport_destination" => {
            theme::section(ui, "Выход телепорта");
            let name = h.get("targetname").unwrap_or("").to_string();
            let from: Vec<(u64, Head)> = ed.doc.heads().into_iter().filter(|(_, t)| t.class().eq_ignore_ascii_case("trigger_teleport") && t.get("target").is_some_and(|x| !name.is_empty() && x.eq_ignore_ascii_case(&name))).collect();
            match from.first() {
                Some((_, t)) => {
                    let r = ui.label(theme::dim(format!("Сюда переносит «{}»{}.", crate::mech::shown_name(t), if from.len() > 1 { format!(" и ещё {}", from.len() - 1) } else { String::new() })));
                    theme::mark(ui.ctx(), "game:exit:from", r.rect);
                }
                None => {
                    ui.colored_label(WARN, "Сюда не ведёт ни один телепорт.");
                }
            }
            yaw_key(ui, actions, id, &h, "angles", "смотрит", "game:exit:yaw");
        }
        _ => return false,
    }
    true
}

/// Hand-made settings of a zone (hurt, push, teleport, hint) over the card of its blocks; true when drawn.
pub fn brush_first(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, ed: &editor::Editor, v: &crate::brushes::BrushView) -> bool {
    let Some((id, h)) = super::mech::brush_owner(ed, v) else { return false };
    let lc = h.class().to_ascii_lowercase();
    let hint = hint_text_of(ed, &h);
    match lc.as_str() {
        "trigger_hurt" => {
            theme::section(ui, "Опасная зона");
            ui.add(egui::Label::new(theme::dim(things::kind("hurt").map(|k| k.what).unwrap_or_default())).wrap());
            // the game hurts every half second
            let per_s = hnum(&h, "damage", 10.0) * 2.0;
            let mut d = per_s;
            let r = ui.add(egui::Slider::new(&mut d, 1.0..=500.0).logarithmic(true).max_decimals(0).text("урона в секунду"));
            theme::mark(ui.ctx(), "game:hurt:damage", r.rect);
            if committed(&r) && (d - per_s).abs() > 0.5 {
                io_set(actions, id, &[("damage", Some(crate::doc::fmt_num((d / 2.0).round().max(1.0))))]);
            }
            ui.label(theme::faint("у игрока 100 здоровья"));
            hurt_type(ui, u, actions, id, &h);
            who(ui, actions, id, &h);
        }
        "trigger_push" => {
            theme::section(ui, "Толкающая зона");
            ui.add(egui::Label::new(theme::dim(things::kind("push").map(|k| k.what).unwrap_or_default())).wrap());
            metres_key(ui, actions, id, &h, "speed", 40.0, 1.0, 0.5..=60.0, "в секунду", "game:push:speed");
            let a: Vec<f32> = h.get("pushdir").unwrap_or("0 0 0").split_whitespace().filter_map(|x| x.parse().ok()).collect();
            let mut up = a.first().copied().unwrap_or(0.0) <= -45.0;
            let r = ui.checkbox(&mut up, "Вверх, как батут");
            theme::mark(ui.ctx(), "game:push:up", r.rect);
            if r.changed() {
                let y = a.get(1).copied().unwrap_or(0.0);
                io_set(actions, id, &[("pushdir", Some(crate::doc::fmt_vec3([if up { -90.0 } else { 0.0 }, y, 0.0])))]);
            }
            if !up {
                yaw_key(ui, actions, id, &h, "pushdir", "куда", "game:push:yaw");
            }
            who(ui, actions, id, &h);
        }
        "trigger_teleport" => {
            theme::section(ui, "Телепорт");
            ui.add(egui::Label::new(theme::dim(things::kind("teleport").map(|k| k.what).unwrap_or_default())).wrap());
            match find_named(ed, h.get("target").unwrap_or("")) {
                Some((pid, t)) => {
                    let r = ui.button(format!("Показать выход «{}»", crate::mech::shown_name(&t)));
                    theme::mark(ui.ctx(), "game:teleport:exit", r.rect);
                    if r.on_hover_text("Выберет выход: его можно перенести или повернуть").clicked() {
                        select_point(actions, pid);
                    }
                }
                None => {
                    let r = ui.colored_label(theme::ERROR, "У телепорта нет выхода: он никуда не переносит.");
                    theme::mark(ui.ctx(), "game:teleport:noexit", r.rect);
                }
            }
            who(ui, actions, id, &h);
        }
        _ if hint.is_some() => {
            let (tid, t) = hint.unwrap();
            theme::section(ui, "Подсказка в зоне");
            ui.add(egui::Label::new(theme::dim(things::kind("hint").map(|k| k.what).unwrap_or_default())).wrap());
            hint_block(ui, actions, tid, &t);
        }
        _ => return false,
    }
    fgd_more(ui, u, actions, id, &h, true);
    theme::rule(ui);
    true
}

fn hurt_type(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, id: u64, h: &Head) {
    let ty = hnum(h, "damagetype", 0.0) as i64;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        ui.label(theme::dim("Чем"));
        for (v, w) in [(0, "просто ранит"), (8, "огнём"), (256, "током"), (131072, "ядом"), (262144, "радиацией"), (32, "как падение")] {
            let r = theme::chip(ui, &u.icons, None, w, None, ty == v);
            theme::mark(ui.ctx(), format!("game:hurt:type:{v}"), r.rect);
            if r.clicked() && ty != v {
                io_set(actions, id, &[("damagetype", Some(v.to_string()))]);
            }
        }
    });
}

fn hint_block(ui: &mut egui::Ui, actions: &mut Actions, tid: u64, t: &Head) {
    text_key(ui, tid, t, "message", "Подсказка", "game:hint:text");
    let mut s = hnum(t, "holdtime", 4.0);
    let r = ui.add(egui::Slider::new(&mut s, 1.0..=20.0).step_by(0.5).suffix(" с").text("на экране"));
    if committed(&r) {
        io_set(actions, tid, &[("holdtime", Some(crate::doc::fmt_num(s)))]);
    }
    ui.label(theme::faint("Текст видит тот, кто вошёл; снова — не раньше чем через 5 с."));
}

/// Under the mechanism's zone card: what only the game's own zone cards had — the kind of damage, the hint's text,
/// the rest of the game's settings.
pub fn zone_more(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, ed: &editor::Editor, id: u64, h: &Head) {
    if h.class().eq_ignore_ascii_case("trigger_hurt") {
        hurt_type(ui, u, actions, id, h);
    }
    if let Some((tid, t)) = hint_text_of(ed, h) {
        ui.label(theme::dim("Подсказка на экране"));
        hint_block(ui, actions, tid, &t);
    }
    fgd_more(ui, u, actions, id, h, true);
}

/// Any other brush class of the game's descriptions that no card speaks for: the card made from them.
/// `under`: the call after the block card. The mirror's and the screen's own cards speak for them, so their game
/// keys come only there and only in «Полный»; the keys of other brush things go above the card.
pub fn brush_other(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, ed: &editor::Editor, v: &crate::brushes::BrushView, under: bool) -> bool {
    let Some((id, h)) = super::mech::brush_owner(ed, v) else { return false };
    let lc = h.class().to_ascii_lowercase();
    let own_card = lc == crate::mirror::CLASS || lc == crate::screen::CLASS;
    if lc == "func_detail" || under != own_card || (own_card && u.simple) || crate::fgd::current().and_then(|f| f.class(&lc).map(|_| ())).is_none() {
        return false;
    }
    if under {
        theme::rule(ui);
    }
    theme::section(ui, &crate::names::class_ru(&lc));
    fgd_more(ui, u, actions, id, &h, false);
    theme::rule(ui);
    true
}

/// «Сделать объектом игры…» under the card of any blocks: they become one entity of any block class of the
/// game (trigger_once, func_physbox, func_wall_toggle…), with the game's defaults; its settings come up in the card.
pub fn any_class_block(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions) {
    let open_id = egui::Id::new("tie_any_open");
    let q_id = egui::Id::new("tie_any_q");
    let mut open: bool = ui.data(|d| d.get_temp(open_id)).unwrap_or(false);
    let r = theme::chip(ui, &u.icons, Some(Icon::EntMore), "Сделать объектом игры…", None, open).on_hover_text("Блоки станут любым объектом игры из блоков: зоной, которая срабатывает, стеной, которая пропадает, ящиком с физикой…");
    theme::mark(ui.ctx(), "brush:any_class", r.rect);
    if r.clicked() {
        open = !open;
    }
    ui.data_mut(|d| d.insert_temp(open_id, open));
    if !open {
        return;
    }
    let Some(f) = crate::fgd::current() else {
        ui.label(theme::faint("Описания объектов игры не найдены: нужна папка Garry's Mod (bin/*.fgd)."));
        return;
    };
    let mut q: String = ui.data(|d| d.get_temp(q_id)).unwrap_or_default();
    let s = ui.add(egui::TextEdit::singleline(&mut q).hint_text("Найти: зона, стена, trigger_once…").desired_width(ui.available_width() - 4.0));
    theme::mark(ui.ctx(), "brush:any_class:find", s.rect);
    ui.data_mut(|d| d.insert_temp(q_id, q.clone()));
    let found: Vec<&crate::fgd::Class> = crate::gameobj::search(&f, &q).into_iter().filter(|c| c.solid && c.name != "worldspawn").collect();
    let mut pick = None;
    egui::ScrollArea::vertical().id_salt("tie_any").max_height(200.0).auto_shrink([false, true]).show_rows(ui, 34.0, found.len(), |ui, range| {
        for i in range {
            if class_row(ui, found[i], false, "brush:any_class") {
                pick = Some(found[i].name.clone());
            }
        }
    });
    if let Some(c) = pick {
        ui.data_mut(|d| {
            d.insert_temp(open_id, false);
            d.remove::<String>(q_id);
        });
        actions.push(Action::Brush(crate::brushes::BrushReq { op: "tie".into(), class: Some(c), ..Default::default() }));
    }
}

/// «Кого задевает»: the three ticks of a trigger's spawnflags a beginner needs.
fn who(ui: &mut egui::Ui, actions: &mut Actions, id: u64, h: &Head) {
    let f = hflags(h);
    let mut nf = f;
    ui.horizontal_wrapped(|ui| {
        ui.label(theme::dim("Кого"));
        for (bit, w) in [(1, "игроков"), (2, "NPC"), (8, "вещи")] {
            let mut on = f & bit != 0;
            let r = ui.checkbox(&mut on, w);
            theme::mark(ui.ctx(), format!("game:who:{bit}"), r.rect);
            if r.changed() {
                nf = things::with_flag(nf, bit, on);
            }
        }
    });
    if nf != f {
        io_set(actions, id, &[("spawnflags", Some(nf.to_string()))]);
    }
}

/// The card made from the game's descriptions under a hand-made block (folded), or as the card itself.
pub fn fgd_more(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, id: u64, h: &Head, folded: bool) -> bool {
    let Some(f) = crate::fgd::current() else { return false };
    let Some(c) = f.class(h.class()) else { return false };
    if folded {
        egui::CollapsingHeader::new("Ещё настройки (для опытных)").id_salt(("fgd_more", id)).default_open(false).show(ui, |ui| fgd_card(ui, u, actions, id, h, c));
    } else {
        fgd_card(ui, u, actions, id, h, c);
    }
    true
}

/// The Russian caption of a key of the game's descriptions when it means the same in every class; the
/// description's own words otherwise. «health» is loudness of a sound but strength of a breakable, so such keys
/// keep the game's words.
fn fgd_label(key: &str) -> Option<&'static str> {
    let k = key.to_ascii_lowercase();
    if matches!(k.as_str(), "health" | "message" | "pitch" | "radius" | "style" | "scale" | "width" | "speed" | "wait" | "distance" | "lip" | "material") {
        return None;
    }
    crate::names::key_ru(&k).or(Some(match k.as_str() {
        "startdisabled" => "Выключено в начале",
        "damage" => "Урон",
        "damagetype" => "Вид урона",
        "movedir" => "Куда движется",
        "pushdir" => "Куда толкает",
        "squadname" => "Отряд",
        "additionalequipment" => "Оружие в руках",
        "citizentype" => "Кто это",
        "filtername" => "Фильтр",
        "disablereceiveshadows" => "Без теней на нём",
        "gmod_allowphysgun" => "Можно брать физганом",
        "gmod_allowtools" => "Можно менять инструментами",
        _ => return None,
    }))
}

/// Every key of the class as the game describes it: a list for choices, a tick for yes/no, ticks for the
/// flags, a field for the rest. Each control writes only its own key.
pub fn fgd_card(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, id: u64, h: &Head, c: &crate::fgd::Class) {
    let line = c.line();
    if !line.is_empty() {
        ui.add(egui::Label::new(theme::faint(line)).wrap()).on_hover_text(&c.desc);
    }
    let skip = ["origin", "angles", "classname", "targetname", "parentname", "hammerid", "id"];
    egui::Grid::new(("fgd", id)).num_columns(2).spacing([8.0, 4.0]).striped(true).show(ui, |ui| {
        for k in c.keys.iter().filter(|k| !skip.contains(&k.name.to_ascii_lowercase().as_str())) {
            let cur = h.get(&k.name).map(str::to_string);
            let val = cur.clone().unwrap_or_else(|| k.default.clone());
            let tip = if k.desc.is_empty() { k.name.clone() } else { format!("{}\n{}", k.desc.replace("\\n", "\n"), k.name) };
            let label = fgd_label(&k.name).map_or_else(|| k.label.clone(), str::to_string);
            let r = ui.label(egui::RichText::new(label).size(12.5).color(if cur.is_some() { TEXT } else { TEXT_DIM }));
            r.on_hover_text(&tip);
            let mark = format!("fgd:{}", k.name);
            match k.kind.as_str() {
                _ if !k.choices.is_empty() => {
                    let shown = k.choices.iter().find(|(v, _)| v.trim() == val.trim()).map_or_else(|| val.clone(), |(_, l)| l.clone());
                    let cb = egui::ComboBox::from_id_salt(("fgd_c", id, &k.name)).selected_text(shown).width(ui.available_width().max(120.0) - 4.0).show_ui(ui, |ui| {
                        for (v, l) in &k.choices {
                            let r = ui.selectable_label(v.trim() == val.trim(), l);
                            theme::mark(ui.ctx(), format!("{mark}:{v}"), r.rect);
                            if r.clicked() && v.trim() != val.trim() {
                                io_set(actions, id, &[(k.name.as_str(), Some(v.clone()))]);
                            }
                        }
                    });
                    theme::mark(ui.ctx(), mark, cb.response.rect);
                }
                "boolean" => {
                    let mut on = val.trim() == "1";
                    let r = ui.checkbox(&mut on, "");
                    theme::mark(ui.ctx(), mark, r.rect);
                    if r.changed() {
                        io_set(actions, id, &[(k.name.as_str(), Some(if on { "1" } else { "0" }.to_string()))]);
                    }
                }
                "color255" => {
                    let mut rgb = {
                        let v: Vec<f32> = val.split_whitespace().filter_map(|x| x.parse().ok()).collect();
                        if v.len() >= 3 { [v[0] as u8, v[1] as u8, v[2] as u8] } else { [255, 255, 255] }
                    };
                    let r = ui.color_edit_button_srgb(&mut rgb);
                    theme::mark(ui.ctx(), mark, r.rect);
                    if r.changed() {
                        io_set(actions, id, &[(k.name.as_str(), Some(format!("{} {} {}", rgb[0], rgb[1], rgb[2])))]);
                    }
                }
                "angle" => {
                    // pitch and yaw, as the game reads a direction; the roll is kept as it is
                    let saved = {
                        let v: Vec<f32> = val.split_whitespace().filter_map(|x| x.parse().ok()).collect();
                        [v.first().copied().unwrap_or(0.0), v.get(1).copied().unwrap_or(0.0), v.get(2).copied().unwrap_or(0.0)]
                    };
                    // the value being dragged lives here until the drag ends: one undo step per drag
                    let tid = egui::Id::new(("fgd_angle", id, k.name.as_str()));
                    let mut a = ui.data(|d| d.get_temp::<[f32; 3]>(tid)).unwrap_or(saved);
                    let (mut done, mut held) = (false, false);
                    ui.horizontal(|ui| {
                        for (i, (w, tip)) in [("наклон", "Вверх-вниз: −90 — прямо вверх, 90 — прямо вниз"), ("поворот", "По кругу: 0 — на восток (+X), 90 — на север (+Y)")].into_iter().enumerate() {
                            let r = ui.add(egui::DragValue::new(&mut a[i]).speed(1.0).range(-360.0..=360.0).suffix("°").update_while_editing(false)).on_hover_text(tip);
                            theme::mark(ui.ctx(), format!("{mark}:{i}"), r.rect);
                            ui.label(theme::faint(w));
                            held |= r.dragged();
                            done |= r.drag_stopped() || (r.changed() && !r.dragged());
                        }
                    });
                    if held && !done {
                        ui.data_mut(|d| d.insert_temp(tid, a));
                    } else {
                        ui.data_mut(|d| d.remove::<[f32; 3]>(tid));
                        if done && a != saved {
                            io_set(actions, id, &[(k.name.as_str(), Some(crate::doc::fmt_vec3(a)))]);
                        }
                    }
                }
                _ => {
                    let w = (ui.available_width() - 4.0).max(80.0);
                    let r = typed_key(ui, id, &k.name, &val, |t| t.desired_width(w).font(egui::TextStyle::Small));
                    theme::mark(ui.ctx(), mark, r.rect);
                }
            }
            ui.end_row();
        }
    });
    if !c.flags.is_empty() {
        let f = h.get("spawnflags").and_then(|v| v.trim().parse::<i64>().ok()).map(|v| v.max(0) as u32).unwrap_or_else(|| c.flags.iter().filter(|x| x.on).map(|x| x.bit).sum());
        let mut nf = f;
        ui.label(theme::dim("Флажки"));
        for fl in &c.flags {
            let mut on = f & fl.bit != 0;
            let r = ui.checkbox(&mut on, &fl.label);
            theme::mark(ui.ctx(), format!("fgd:flag:{}", fl.bit), r.rect);
            if r.changed() {
                nf = things::with_flag(nf, fl.bit, on);
            }
        }
        if nf != f {
            io_set(actions, id, &[("spawnflags", Some(nf.to_string()))]);
        }
    }
    let _ = u;
}

// ------------------------------------------------------------------------------------------ model kind

fn still_kind_desc(native_static: bool) -> &'static str {
    if native_static {
        "Стоит намертво, может запекать тень в карту. Дешевле всего для игры."
    } else {
        "Стоит на месте и не падает, в обычном Sandbox не берётся физганом. Тень не запекается в карту, но может появляться в игре в зависимости от света и настроек."
    }
}

fn still_fallback_pose_note(e: &Ent, info: &crate::scene::ModelInfo) -> Option<&'static str> {
    (things::model_kind_now(e) == 0
        && things::is_still_override(e)
        && info.pose_preview == crate::model::PosePreview::Fallback)
        .then_some("В редакторе показана исходная поза модели, а в игре она может встать в позу своей анимации по умолчанию; если в файле модели включено автопроигрывание, модель может двигаться.")
}

/// How a model behaves in the game: three choices, each refused when the model or entity cannot do it.
/// `rope_name`: the thing's name is used by rope ends only ([`crate::rope::rope_only_name`]).
pub fn model_kind(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, e: &Ent, m: &str, info: &crate::scene::ModelInfo, rope_name: bool) {
    let class = e.class().to_ascii_lowercase();
    let now = things::model_kind_now(e);
    let phy = u.thing.phy.get(m).copied();
    theme::section(ui, "Как ведёт себя в игре");
    let native_static = things::can_native_static_ent(e, info);
    let legacy_bad_static = class == "prop_static" && info.ok && !things::can_native_static(info);
    let conflict = things::still_conflict_for(e, rope_name);
    let no_static = if !info.ok {
        Some("Модель не загрузилась: неподвижный режим недоступен")
    } else {
        conflict.map(things::StillConflict::reason)
    };
    let still_desc = still_kind_desc(native_static);
    let no_phys = (phy == Some(false)).then_some("У модели нет формы для столкновений: в игре её не сдвинуть");
    let rows: [(&str, &str, Option<&str>); 3] = [
        ("Неподвижная", still_desc, no_static),
        ("Можно толкать", "Падает, катится, её двигают игроки и физган.", no_phys),
        ("Подвижная", "Стоит на месте, но может играть движение (дверь, мельница).", None),
    ];
    for (i, (label, what, why_not)) in rows.iter().enumerate() {
        let on = now == i;
        let enabled = why_not.is_none() || on;
        let w = ui.available_width();
        let line = match why_not {
            Some(n) if !on => format!("Нельзя: {}", n.to_lowercase()),
            _ => (*what).to_string(),
        };
        let g = ui.painter().layout(line, egui::FontId::proportional(11.5), if enabled { TEXT_DIM } else { theme::TEXT_FAINT }, w - 34.0);
        let (r, resp) = ui.allocate_exact_size(vec2(w, 26.0 + g.size().y), if enabled { Sense::click() } else { Sense::hover() });
        let p = ui.painter();
        p.rect_filled(r, theme::RADIUS, if on { theme::ACCENT_BG } else if resp.hovered() && enabled { theme::SURFACE_HI } else { theme::SURFACE });
        p.rect_stroke(r, theme::RADIUS, egui::Stroke::new(1.0, if on { ACCENT } else { theme::LINE }), egui::StrokeKind::Inside);
        let dot = egui::pos2(r.left() + 14.0, r.top() + 13.0);
        p.circle_stroke(dot, 6.0, egui::Stroke::new(1.5, if on { ACCENT } else if enabled { TEXT_DIM } else { theme::TEXT_FAINT }));
        if on {
            p.circle_filled(dot, 3.0, ACCENT);
        }
        let col = if enabled { TEXT } else { theme::TEXT_FAINT };
        p.text(egui::pos2(r.left() + 28.0, r.top() + 4.0), egui::Align2::LEFT_TOP, *label, egui::FontId::proportional(13.5), col);
        p.galley(egui::pos2(r.left() + 28.0, r.top() + 22.0), g, TEXT_DIM);
        theme::mark(ui.ctx(), format!("card:kind:{i}"), r);
        if resp.clicked() && enabled && !on {
            if let Ok(plan) = things::model_kind_plan_for(e, rope_name, info, phy, i) {
                actions.push(Action::Set { ids: None, model: None, skin: None, class: Some(plan.class), kv: plan.kv });
            }
        }
    }
    if legacy_bad_static {
        let msg = if !info.static_prop {
            "Сейчас стоит как prop_static, но модель этого не поддерживает: в игре она встанет не в той позе."
        } else {
            "Сейчас стоит как prop_static, но модель сделана для физики: сборка её уберёт."
        };
        ui.colored_label(theme::ERROR, msg);
        if conflict.is_none() && ui.small_button("Сделать неподвижной безопасно").clicked() {
            if let Ok(plan) = things::model_kind_plan_for(e, rope_name, info, phy, 0) {
                actions.push(Action::Set { ids: None, model: None, skin: None, class: Some(plan.class), kv: plan.kv });
            }
        }
    } else if let Some(w) = no_phys.filter(|_| now == 1) {
        ui.colored_label(theme::ERROR, w);
    } else if phy == Some(false) {
        ui.label(egui::RichText::new("У модели нет формы для столкновений: сквозь неё можно пройти.").size(12.0).color(WARN));
    }
    if rope_name && now != 0 && conflict.is_none() {
        ui.label(egui::RichText::new("Подвижной её сделала привязка верёвки. Выберите «Неподвижная»: верёвка останется на месте.").size(12.0).color(TEXT_DIM));
    }
    if let Some(note) = still_fallback_pose_note(e, info) {
        ui.label(egui::RichText::new(note).size(12.0).color(WARN));
    }
    if things::has_nondefault_bodygroup(e) {
        ui.label(
            egui::RichText::new("У модели задана группа деталей (body/SetBodyGroup): она сохраняется для игры, но в редакторе показан вариант по умолчанию.")
                .size(12.0)
                .color(TEXT_DIM),
        );
    }
    if now == 1 {
        physics_options(ui, actions, e);
    }
    if phy == Some(true) {
        drop_block(ui, u, actions);
    }
}

/// «Набросать» for a model with a collision shape; «Уронить» is on the card's row of actions.
fn drop_block(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions) {
    theme::section(ui, "Падение по физике");
    ui.horizontal_wrapped(|ui| {
        let r = theme::chip_key(ui, &u.icons, Some(Icon::PhysScatter), "Набросать", None, false, None).on_hover_text("Копии этой вещи падают россыпью в круге вокруг неё");
        theme::mark(ui.ctx(), "card:scatter", r.rect);
        let n = ui.add(egui::DragValue::new(&mut u.thing.scatter_n).range(1..=crate::drop::MAX_COPIES).suffix(" шт."));
        theme::mark(ui.ctx(), "card:scatter:n", n.rect);
        ui.label("в круге");
        let m = ui.add(egui::DragValue::new(&mut u.thing.scatter_m).range(0.0..=60.0).speed(0.1).max_decimals(1).suffix(" м"));
        theme::mark(ui.ctx(), "card:scatter:m", m.rect);
        if r.clicked() {
            let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64);
            actions.push(Action::Drop(crate::drop::DropReq::Scatter { ids: None, count: u.thing.scatter_n, radius: u.thing.scatter_m * UNITS_PER_M, seed }));
        }
    });
    ui.label(egui::RichText::new("Ложится почти как в игре: игра считает физику немного иначе, и в начале игры вещь может чуть сдвинуться.").size(11.5).color(TEXT_DIM));
}

/// What a pushable model does at the start and how heavy it is: the spawnflags a beginner asks about.
fn physics_options(ui: &mut egui::Ui, actions: &mut Actions, e: &Ent) {
    let f = things::flags(e);
    let mut nf = f;
    for (bit, label, tip) in [
        (1u32, "Ждёт толчка", "Лежит неподвижно, пока её не тронут: не дрожит и не съезжает в начале игры"),
        (8, "Заморожена", "Не двигается совсем, пока её не освободят физганом или событием"),
        (4, "Мелочь", "Не сталкивается с игроками и NPC: для мусора и осколков, игре дешевле"),
        (256, "Не поднять руками", "Игрок не может взять её клавишей «использовать»"),
    ] {
        let mut on = f & bit != 0;
        let r = ui.checkbox(&mut on, label).on_hover_text(tip);
        theme::mark(ui.ctx(), format!("card:phys:{bit}"), r.rect);
        if r.changed() {
            nf = things::with_flag(nf, bit, on);
        }
    }
    let mass = e.get("massScale").and_then(|v| v.trim().parse::<f32>().ok()).filter(|m| *m > 0.0).unwrap_or(1.0);
    let mut m = mass;
    let r = ui.add(egui::Slider::new(&mut m, 0.1..=10.0).logarithmic(true).max_decimals(1).suffix("×").text("тяжелее обычного"));
    theme::mark(ui.ctx(), "card:phys:mass", r.rect);
    let mut kv = serde_json::Map::new();
    if nf != f {
        kv.insert("spawnflags".into(), serde_json::Value::String(nf.to_string()));
    }
    if committed(&r) && (m - mass).abs() > 0.01 {
        kv.insert("massScale".into(), serde_json::Value::String(crate::doc::fmt_num((m * 10.0).round() / 10.0)));
    }
    if !kv.is_empty() {
        actions.push(Action::Set { ids: None, model: None, skin: None, class: None, kv: Some(kv) });
    }
}

// ------------------------------------------------------------------------------------------ world side

/// Keeps what the card and the tool show about the selection fresh: the spawn check, whether a sound
/// repeats, whether a model has a collision shape.
pub fn refresh(world: &mut World) {
    let Some(lib) = world.get_resource::<crate::assets::Lib>() else { return };
    let vfs = lib.vfs.clone();
    if !world.resource::<UiState>().thing.fgd_asked {
        world.resource_mut::<UiState>().thing.fgd_asked = true;
        let game = crate::plainbuild::current(world)
            .and_then(|(l, _)| l.game_dir())
            .map(|g| crate::app::project::game_root(&g).to_path_buf())
            .filter(|g| crate::app::project::is_gmod(g))
            .or_else(crate::app::project::detect_gmod);
        std::thread::spawn(move || {
            crate::fgd::of_game(game.as_deref());
        });
    }
    let rev = world.resource::<editor::Editor>().revision;
    // the ground's collision is built in the background after opening: a check made before it knows no ground
    let made_on = world.get_resource::<crate::brushes::Brushes>().map_or((rev, 0, false), |b| (rev, b.rev, b.terrain().is_some()));
    // a map opened afresh starts at revision 0 again, with ids that may repeat
    {
        let bvh = world.resource::<editor::Editor>().world_bvh.clone();
        let mut u = world.resource_mut::<UiState>();
        if !std::ptr::eq(u.thing.made_for.as_ptr(), Arc::as_ptr(&bvh)) {
            u.thing.made_for = Arc::downgrade(&bvh);
            u.thing.spawn = None;
            u.thing.picking = None;
            // the card's number fields are kept by id and revision too
            u.num.id = u64::MAX;
        }
        if !std::ptr::eq(u.thing.read_from.as_ptr(), Arc::as_ptr(&vfs)) {
            u.thing.read_from = Arc::downgrade(&vfs);
            u.thing.loops.clear();
            u.thing.phy.clear();
            u.thing.list = None;
        }
    }
    let one = {
        let sel = world.resource::<Selection>();
        (sel.ids.len() == 1).then(|| *sel.ids.iter().next().unwrap())
    };
    let e = one.and_then(|id| world.resource::<editor::Editor>().doc.get(id).cloned());
    let mut want_sounds: Vec<String> = Vec::new();
    let tool_sound = {
        let u = world.resource::<UiState>();
        (u.tool == Tool::Thing && u.thing.kind == "sound").then(|| u.thing.sound.clone())
    };
    want_sounds.extend(tool_sound);
    let mut spawn = None;
    let mut model = None;
    if let (Some(id), Some(e)) = (one, &e) {
        let c = e.class().to_ascii_lowercase();
        if c == "ambient_generic" {
            want_sounds.push(e.get("message").unwrap_or("").to_string());
        } else if things::is_spawn(&c) {
            let fresh = world.resource::<UiState>().thing.spawn.is_some_and(|s| s.0 == id && s.1 == made_on);
            if !fresh {
                spawn = Some((id, things::spawn_trouble(world, e.vec3("origin").unwrap_or([0.0; 3]))));
            }
        } else if let Some(m) = crate::scene::prop_model(e) {
            model = Some(m);
        }
    }
    let mut u = world.resource_mut::<UiState>();
    if let Some((id, t)) = spawn {
        u.thing.spawn = Some((id, made_on, t));
    }
    for s in want_sounds {
        if s.trim().is_empty() || u.thing.loops.contains_key(&s) {
            continue;
        }
        let path = crate::sound::wave_path(&s);
        let l = if path.ends_with(".wav") { vfs.read(&path).and_then(|b| things::wav_loops(&b)) } else { None };
        // a sound-script name is not a file: say nothing about it
        let v = if vfs.exists(&path) { Some(l) } else { None };
        if let Some(v) = v {
            u.thing.loops.insert(s, v);
        }
    }
    if let Some(m) = model {
        if !u.thing.phy.contains_key(&m) {
            let base = m.strip_suffix(".mdl").unwrap_or(&m);
            u.thing.phy.insert(m.clone(), vfs.exists(&format!("{base}.phy")));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_model_info(pose_preview: crate::model::PosePreview) -> crate::scene::ModelInfo {
        crate::scene::ModelInfo {
            ok: true,
            static_prop: false,
            physics_only: false,
            pose_preview,
            skins: 1,
            min: Vec3::ZERO,
            max: Vec3::ONE,
            rest_lift: 0.0,
            tris: 12,
            lods: 1,
            card_share: 0.0,
            error: None,
            textures: vec![],
            part_tex: vec![],
        }
    }

    #[test]
    fn still_kind_copy_explains_sandbox_physgun_shadow_and_autoplay_honestly() {
        let native = still_kind_desc(true);
        assert!(native.contains("может запекать тень в карту"), "{native}");
        assert!(!native.contains("тень запечена в карту"), "{native}");

        let fallback = still_kind_desc(false);
        assert!(fallback.contains("Sandbox"), "{fallback}");
        assert!(fallback.contains("не берётся физганом"), "{fallback}");
        assert!(fallback.contains("не запекается в карту"), "{fallback}");
        assert!(fallback.contains("света и настроек"), "{fallback}");
        assert!(!fallback.contains("не проигрывает анимацию"), "{fallback}");
        assert!(!fallback.contains("без движения"), "{fallback}");

        let marked = Ent {
            kv: vec![
                ("classname".into(), "prop_dynamic_override".into()),
                ("model".into(), "models/props/flag.mdl".into()),
                (things::STILL_KEY.into(), "1".into()),
            ],
            subs: String::new(),
        };
        let note = still_fallback_pose_note(&marked, &test_model_info(crate::model::PosePreview::Fallback))
            .expect("fallback pose preview on active still override shows note");
        assert!(note.contains("автопроигрывание"), "{note}");
        assert!(!note.contains("без движения"), "{note}");

        assert_eq!(still_fallback_pose_note(&marked, &test_model_info(crate::model::PosePreview::Matched)), None);
        let ordinary = Ent {
            kv: vec![
                ("classname".into(), "prop_dynamic_override".into()),
                ("model".into(), "models/props/flag.mdl".into()),
            ],
            subs: String::new(),
        };
        assert_eq!(still_fallback_pose_note(&ordinary, &test_model_info(crate::model::PosePreview::Fallback)), None);
    }
}
