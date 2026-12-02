//! «Игровые»: the tool that places game things by name, the picker of sounds, the card blocks of those things
//! and how a model behaves in the game.

use std::collections::HashMap;
use std::sync::Arc;

use bevy::prelude::*;
use bevy_egui::egui::{self, Color32, Sense, vec2};

use super::theme::{self, ACCENT, TEXT, TEXT_DIM, WARN};
use super::{Tool, UiState};
use crate::actions::{Action, Actions, TfItem};
use crate::doc::Ent;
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
            picking: None,
            ghost: None,
            refuse: None,
            made_for: std::sync::Weak::new(),
            read_from: std::sync::Weak::new(),
        }
    }
}

impl ThingUi {
    pub fn kind(&self) -> &'static Kind {
        things::kind(self.kind).unwrap_or(&things::KINDS[0])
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

/// The tool's panel: tiles of the kinds, what the chosen one does, its settings.
pub fn tool_panel(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, vfs: &Arc<Vfs>, playing: Option<&str>) {
    super::prop::title(ui, "Игровая вещь");
    let tile_w = ((ui.available_width() - 6.0) / 2.0).floor();
    let set = &u.icons;
    let t = &mut u.thing;
    egui::Grid::new("thing_kinds").spacing(vec2(6.0, 6.0)).show(ui, |ui| {
        for (i, k) in things::KINDS.iter().enumerate() {
            if i > 0 && i % 2 == 0 {
                ui.end_row();
            }
            let on = t.kind == k.key;
            let (r, resp) = ui.allocate_exact_size(vec2(tile_w, 40.0), Sense::click());
            let p = ui.painter();
            p.rect_filled(r, theme::RADIUS, if on { theme::ACCENT_BG } else if resp.hovered() { theme::SURFACE_HI } else { theme::SURFACE });
            p.rect_stroke(r, theme::RADIUS, egui::Stroke::new(1.0, if on { ACCENT } else { theme::LINE }), egui::StrokeKind::Inside);
            let ir = egui::Rect::from_center_size(egui::pos2(r.left() + 20.0, r.center().y), vec2(24.0, 24.0));
            theme::ent_badge(p, set, ir.center(), 26.0, k.icon, super::browser::kind_tint(k.icon));
            let text = egui::Rect::from_min_max(egui::pos2(r.left() + 38.0, r.top()), egui::pos2(r.right() - 4.0, r.bottom()));
            let g = p.layout(k.label.to_string(), egui::FontId::proportional(12.5), if on { TEXT } else { TEXT_DIM }, text.width());
            p.galley(egui::pos2(text.left(), r.center().y - g.size().y / 2.0), g, TEXT);
            let resp = resp.on_hover_text(k.what);
            theme::mark(ui.ctx(), format!("thing:kind:{}", k.key), resp.rect);
            if resp.clicked() {
                t.kind = k.key;
            }
        }
    });
    let k = t.kind();
    super::prop::section(ui, k.label);
    ui.add(egui::Label::new(egui::RichText::new(k.what).size(13.0).color(TEXT)).wrap());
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
        _ => {
            let on_wall = matches!(k.mount, Mount::Surface(_));
            super::prop::note(ui, if on_wall { "Нажмите {mouse:left} по земле, стене или потолку: вещь смотрит от поверхности." } else { "Нажмите {mouse:left} по земле или полу — там она встанет." });
        }
    }
}

/// A word by the cursor when the thing cannot go where it points.
pub fn cursor_hint(ctx: &egui::Context, u: &UiState) {
    let (Tool::Thing, Some(text), Some(p)) = (&u.tool, u.thing.refuse, ctx.pointer_hover_pos()) else { return };
    let r = egui::Area::new(egui::Id::new("thing_refuse")).fixed_pos(p + vec2(16.0, 14.0)).order(egui::Order::Tooltip).interactable(false).show(ctx, |ui| {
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
pub fn spot(world: &World, k: &Kind, hit: (Vec3, Vec3), yaw: f32) -> Option<(Vec3, [f32; 3], Vec3)> {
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
    match k.mount {
        Mount::Floor => flat.then(|| (snap(p), [0.0, yaw, 0.0], Vec3::Y)),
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
    }
}

/// The tool in the 3D view: keeps where the next click goes and places on a click.
pub fn viewport(world: &mut World, hit: Option<(Vec3, Vec3)>, clicked: bool, yaw: f32) {
    let k = world.resource::<UiState>().thing.kind();
    let g = hit.and_then(|h| spot(world, k, h, yaw));
    let refuse = match (hit, g) {
        (Some(_), None) if k.mount == Mount::Feet => Some("Точку появления — на землю или пол"),
        (Some(_), None) => Some("Огонь горит только на земле или полу"),
        _ => None,
    };
    {
        let mut u = world.resource_mut::<UiState>();
        u.thing.ghost = g;
        u.thing.refuse = refuse;
        u.ghost_origin = g.map(|g| g.0);
    }
    let Some((o, angles, _)) = g.filter(|_| clicked) else {
        return;
    };
    let sound = world.resource::<UiState>().thing.sound.clone();
    let kv = things::place_kv(k, angles, Some(&sound));
    world.resource_mut::<Actions>().push(Action::Place {
        model: None,
        class: Some(k.class.into()),
        pos: Some(crate::scene::to_source(o)),
        angles: Some(angles),
        skin: None,
        ground: false,
        color: None,
        brightness: None,
        kv: Some(kv),
    });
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

// ------------------------------------------------------------------------------------------ model kind

/// How a model behaves in the game: three choices, each refused when the model cannot do it.
pub fn model_kind(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, e: &Ent, m: &str, info: &crate::scene::ModelInfo) {
    let class = e.class().to_ascii_lowercase();
    let now = if class == "prop_static" {
        0
    } else if class.starts_with("prop_physics") {
        1
    } else {
        2
    };
    let phy = u.thing.phy.get(m).copied();
    theme::section(ui, "Как ведёт себя в игре");
    let no_static = if !info.static_prop {
        Some("Модель не умеет стоять неподвижной: в игре она встанет не в той позе")
    } else if info.physics_only {
        Some("Модель сделана, чтобы её толкали: неподвижной игра её просто уберёт")
    } else {
        None
    };
    let no_phys = (phy == Some(false)).then_some("У модели нет формы для столкновений: в игре её не сдвинуть");
    let rows: [(&str, &str, &str, Option<&str>); 3] = [
        ("Неподвижная", "Стоит намертво, тень запечена в карту. Дешевле всего для игры.", "prop_static", no_static),
        ("Можно толкать", "Падает, катится, её двигают игроки и физган.", "prop_physics", no_phys),
        ("Подвижная", "Стоит на месте, но может играть движение (дверь, мельница).", "prop_dynamic", None),
    ];
    for (i, (label, what, cls, why_not)) in rows.iter().enumerate() {
        let on = now == i;
        let enabled = why_not.is_none() || on;
        let w = ui.available_width();
        let line = match why_not {
            Some(n) if !on => format!("Нельзя: {}", n.to_lowercase()),
            _ => what.to_string(),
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
            let f = things::flags(e);
            let nf = things::prop_flags_after(f, &class, cls);
            let kv = (nf != f).then(|| {
                let mut kv = serde_json::Map::new();
                kv.insert("spawnflags".into(), serde_json::Value::String(nf.to_string()));
                kv
            });
            actions.push(Action::Set { ids: None, model: None, skin: None, class: Some(cls.to_string()), kv });
        }
    }
    if let Some(w) = [no_static.filter(|_| now == 0), no_phys.filter(|_| now == 1)].into_iter().flatten().next() {
        ui.colored_label(theme::ERROR, w);
    } else if phy == Some(false) {
        ui.label(egui::RichText::new("У модели нет формы для столкновений: сквозь неё можно пройти.").size(12.0).color(WARN));
    }
}

// ------------------------------------------------------------------------------------------ world side

/// Keeps what the card and the tool show about the selection fresh: the spawn check, whether a sound
/// repeats, whether a model has a collision shape.
pub fn refresh(world: &mut World) {
    let Some(lib) = world.get_resource::<crate::assets::Lib>() else { return };
    let vfs = lib.vfs.clone();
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
