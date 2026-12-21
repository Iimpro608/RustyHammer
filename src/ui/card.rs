//! Properties card of the selection: header, actions, position, and a block made for the entity's type.

use std::collections::HashMap;

use bevy_egui::egui::{self, Color32, Rect, Sense, TextureId, vec2};

use super::theme::{self, ACCENT, ACCENT_BG, SURFACE, SURFACE_HI, TEXT, TEXT_DIM, WARN};
use super::{NumEdit, Tab, Tool, UiState, light_reach};
use crate::actions::{Action, Actions, TfItem};
use crate::cmds::{self, Cmd};
use crate::assets::Lib;
use crate::catalog::Catalog;
use crate::doc::Ent;
use crate::editor::{self, Selection, ViewState};
use crate::icons::{self, Icon};
use crate::names;
use crate::scene;
use crate::sound::{Sounds, Wave};
use crate::tools::{self, Groups, UNITS_PER_M};

/// What the card needs from the world besides the UI state.
pub struct CardCtx<'a> {
    pub ed: Option<&'a editor::Editor>,
    pub sel: &'a Selection,
    pub view: &'a ViewState,
    pub lib: Option<&'a Lib>,
    pub groups: &'a Groups,
    pub clip: &'a tools::Clip,
    pub cat: Option<&'a mut Catalog>,
    pub tex: &'a HashMap<String, TextureId>,
    pub sounds: &'a mut Sounds,
    pub brush: Option<&'a crate::brushes::BrushView>,
    /// Material pictures, for a card that shows materials as tiles.
    pub faces: Option<&'a mut crate::faces::FaceUi>,
}

#[derive(Default)]
pub struct CardUi {
    pub more: bool,
    kv: Option<(u64, u64, Vec<(String, String)>)>,
    sound: Option<(u64, u64, Option<Vec<Wave>>, String)>,
    pub sprites: HashMap<String, Option<(egui::TextureHandle, [u32; 2])>>,
    new_key: String,
    new_val: String,
    /// Keys over a selection of several: key, the shared value or `None` when they differ, how many have it.
    /// Shared keys of the selection: revision, the ids they were read from, rows.
    multi_kv: Option<(u64, Vec<u64>, Vec<(String, Option<String>, usize)>)>,
    nudge: [f32; 3],
    turn: f32,
    size: f32,
    /// «Материалы модели»: a small picture of a material, and whether it was made for brushes.
    mat_pics: HashMap<String, Option<egui::TextureHandle>>,
    mat_brush: HashMap<String, bool>,
    /// Last copied key-value row mark and timestamp for brief copy confirmation.
    copied_kv: Option<(String, std::time::Instant)>,
}

impl CardUi {
    /// Pictures and the brush-material mark are read by material name from the open map's files.
    pub fn forget_pictures(&mut self) {
        self.sprites.clear();
        self.mat_pics.clear();
        self.mat_brush.clear();
    }
}

fn set_kv(actions: &mut Actions, pairs: &[(&str, String)]) {
    let mut kv = serde_json::Map::new();
    for (k, v) in pairs {
        kv.insert((*k).to_string(), serde_json::Value::String(v.clone()));
    }
    actions.push(Action::Set { ids: None, model: None, skin: None, class: None, kv: Some(kv) });
}

fn num(e: &Ent, k: &str) -> Option<f32> {
    e.get(k).and_then(|v| v.trim().parse::<f32>().ok())
}

/// The keys of thing `id` set, whatever is selected when it runs.
fn set_for(id: u64, pairs: &[(&str, String)]) -> Action {
    let kv = pairs.iter().map(|(k, v)| ((*k).to_string(), serde_json::Value::String(v.clone()))).collect();
    Action::Set { ids: Some(vec![id]), model: None, skin: None, class: None, kv: Some(kv) }
}

/// A number of thing `id` on the card: dragged as `dv`, or typed into the editor's own text (see `typing`)
/// and written by `write` whatever comes next. The caller writes a drag when it ends.
fn typed_num(ui: &mut egui::Ui, id: u64, key: &str, dv: egui::DragValue<'_>, shown: f64, decimals: usize, suffix: &'static str, write: impl FnOnce(f64) -> Option<Action> + Send + 'static) -> super::typing::Typed {
    super::typing::num(ui, super::typing::Owner::Ent(id), egui::Id::new(("card_num", key, id)), dv, || super::typing::comma(shown, decimals, suffix), super::typing::parse_comma(suffix), write)
}

fn committed(r: &egui::Response) -> bool {
    r.drag_stopped() || (r.changed() && !r.dragged())
}

fn rgb_of(e: &Ent, k: &str, d: [u8; 3]) -> [u8; 3] {
    let v: Vec<f32> = e.get(k).unwrap_or("").split_whitespace().filter_map(|x| x.parse().ok()).collect();
    if v.len() >= 3 { [v[0].clamp(0.0, 255.0) as u8, v[1].clamp(0.0, 255.0) as u8, v[2].clamp(0.0, 255.0) as u8] } else { d }
}

/// The sprite's base texture as an interface texture, loaded once per material.
pub fn sprite_texture(ctx: &egui::Context, cache: &mut HashMap<String, Option<(egui::TextureHandle, [u32; 2])>>, lib: &Lib, material: &str) -> Option<(TextureId, [u32; 2])> {
    let key = crate::vfs::normalize(material);
    let got = cache.entry(key.clone()).or_insert_with(|| {
        let d = crate::material::resolve(&lib.vfs, &key);
        let base = d.base?;
        let bytes = lib.vfs.read(&base)?;
        let (w, h, rgba) = crate::texture::load_rgba(&bytes)?;
        // Sprites without alpha are drawn additively by the game (black is see-through). egui blends
        // premultiplied colour, so a zero alpha with the colour kept gives the same additive look.
        let opaque = rgba.chunks_exact(4).all(|p| p[3] == 255);
        let img = if opaque {
            let px = rgba.chunks_exact(4).map(|p| egui::Color32::from_rgba_premultiplied(p[0], p[1], p[2], 0)).collect();
            egui::ColorImage { size: [w as usize, h as usize], source_size: egui::vec2(w as f32, h as f32), pixels: px }
        } else {
            egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba)
        };
        Some((ctx.load_texture(format!("sprite_{key}"), img, egui::TextureOptions::LINEAR), [w, h]))
    });
    got.as_ref().map(|(t, s)| (t.id(), *s))
}

pub fn panel(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, c: CardCtx) {
    let Some(ed) = c.ed else { return };
    let sel = c.sel;
    // the block above is about the next light; another thing's card under it reads as its settings
    if u.tool == super::Tool::Light && sel.ids.iter().any(|id| ed.doc.get(*id).is_some_and(|e| !e.class().starts_with("light"))) {
        ui.add_space(8.0);
        ui.label(theme::faint("Свойства выбранной вещи — после Esc или в «Выбор»."));
        return;
    }
    if sel.ids.is_empty() && crate::groundsel::card(ui, &u.icons, actions, &mut u.extra.cmds, c.lib.map(|l| &l.vfs)) {
        return;
    }
    if let (true, Some(b)) = (sel.ids.is_empty(), c.brush.filter(|b| b.count > 0)) {
        egui::ScrollArea::vertical().id_salt("card").auto_shrink([false, false]).show(ui, |ui| {
            theme::mark(ui.ctx(), "card:view", ui.clip_rect());
            // the mechanism card first: its zones switch what they do; the game's own keys of other brush things
            // go above the block card and leave the mechanism and set blocks under it
            let first = super::mech::brush_first(ui, u, actions, ed, b) || super::things::brush_first(ui, u, actions, ed, b);
            if !first {
                super::things::brush_other(ui, u, actions, ed, b, false);
            }
            let vfs = c.lib.map(|l| l.vfs.clone());
            let mut faces = c.faces;
            let mut pics = |ctx: &egui::Context, name: &str| match (faces.as_deref_mut(), vfs.as_ref()) {
                (Some(f), Some(v)) => match f.thumb(ctx, v, name) {
                    Some(t) => super::roadcard::Pic::Ready(t),
                    None if !super::roadcard::found(v, name) => super::roadcard::Pic::Missing,
                    None => super::roadcard::Pic::Loading,
                },
                _ => super::roadcard::Pic::Loading,
            };
            u.brush_card = Some(crate::brushes::card(ui, &u.icons, actions, b, u.simple, &mut pics));
            if !first {
                super::things::brush_other(ui, u, actions, ed, b, true);
            }
            // a road is ground to drive on: doors and invisible walls make no sense for it
            if !first && b.road.is_none() {
                super::mech::brush_block(ui, u, actions, ed, b);
            }
            crate::objhist::card_section(ui, &mut u.hist, &u.icons, actions);
        });
        return;
    }
    if sel.ids.is_empty() {
        empty(ui, u, c.clip);
        return;
    }
    egui::ScrollArea::vertical().id_salt("card").auto_shrink([false, false]).show(ui, |ui| {
        theme::mark(ui.ctx(), "card:view", ui.clip_rect());
        if let Some(r) = crate::rope::selected(&ed.doc, &sel.ids) {
            super::rope::card(ui, u, actions, &r);
            return;
        }
        if let Some(v) = crate::screen::camera_view(ed, &sel.ids) {
            crate::screen::camera_card(ui, &u.icons, actions, &v);
            // «Полный»: the camera's keys of the game too (name, fog…)
            if let (false, Some(e)) = (u.simple, ed.doc.get(v.camera.id)) {
                theme::rule(ui);
                single(ui, u, actions, ed, v.camera.id, e, c);
            }
            return;
        }
        let solo_model_door = sel.ids.len() == 1
            && c.brush.is_some_and(|b| {
                let mid = *sel.ids.iter().next().unwrap();
                crate::modeldoor::is_pair_selection(&ed.doc, mid, &b.ids)
            });
        if sel.ids.len() > 1 || (c.brush.is_some_and(|b| b.count > 0) && !solo_model_door) {
            multi(ui, u, actions, ed, &c);
            return;
        }
        let id = *sel.ids.iter().next().unwrap();
        let Some(e) = ed.doc.get(id) else { return };
        single(ui, u, actions, ed, id, e, c);
    });
}

fn empty(ui: &mut egui::Ui, u: &UiState, clip: &tools::Clip) {
    // with a brush or a ruler in hand a click does not pick, so «щелчок по вещи» would mislead
    if !matches!(u.tool, Tool::Select | Tool::Rotate) {
        return;
    }
    ui.add_space(40.0);
    ui.vertical_centered(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(44.0, 44.0), Sense::hover());
        icons::paint(ui.painter(), r, Icon::Select, theme::TEXT_FAINT, &u.icons);
        ui.add_space(6.0);
        ui.label(egui::RichText::new("Ничего не выбрано").color(TEXT_DIM).size(15.0));
        ui.label(theme::faint(crate::cmds::fill("{mouse:left} по вещи или значку на карте — выбрать")));
        if !clip.is_empty() {
            ui.label(theme::faint(format!("в буфере {} — {} у курсора", clip.count(), cmds::kt(Cmd::Paste))));
        }
    });
}

/// The light tool's settings over the side panel: kind, brightness, warmth, reach.
pub(super) fn new_light(ui: &mut egui::Ui, u: &mut UiState) {
    use crate::lamp::{info, warmth_color, KINDS};
    super::prop::title(ui, "Новый источник света");
    // two by two, so the longest name fits on one line at any panel width
    let tile_w = ((ui.available_width() - 6.0) / 2.0).floor();
    egui::Grid::new("lamp_kinds").spacing(vec2(6.0, 6.0)).show(ui, |ui| {
        for (i, k) in KINDS.iter().enumerate() {
            if i == 2 {
                ui.end_row();
            }
            let on = u.lamp.kind == k.kind;
            let (r, resp) = ui.allocate_exact_size(vec2(tile_w, 70.0), Sense::click());
            let col = warmth_color(k.warmth);
            let glow = Color32::from_rgba_unmultiplied(col[0], col[1], col[2], if on { 70 } else { 34 });
            let p = ui.painter();
            p.rect_filled(r, theme::RADIUS, if on { theme::ACCENT_BG } else { theme::SURFACE });
            p.circle_filled(r.center_top() + vec2(0.0, 24.0), 22.0, glow);
            p.rect_stroke(r, theme::RADIUS, egui::Stroke::new(1.0, if on { theme::ACCENT } else { theme::LINE }), egui::StrokeKind::Inside);
            let ir = egui::Rect::from_center_size(r.center_top() + vec2(0.0, 24.0), vec2(28.0, 28.0));
            icons::paint(p, ir, k.icon, Color32::from_rgb(col[0], col[1], col[2]), &u.icons);
            p.text(r.center_bottom() - vec2(0.0, 6.0), egui::Align2::CENTER_BOTTOM, k.label, egui::FontId::proportional(12.0), if on { theme::TEXT } else { TEXT_DIM });
            let resp = resp.on_hover_text(crate::cmds::fill(k.hint));
            theme::mark(ui.ctx(), format!("lamp:kind:{}", k.key), resp.rect);
            if resp.clicked() {
                u.lamp.pick(k.kind);
            }
        }
    });
    super::prop::note(ui, info(u.lamp.kind).hint);
    super::prop::section(ui, "Свет");
    super::prop::row(ui, "Яркость", "", |ui| {
        let mut pct = (u.lamp.power * 100.0).round();
        super::prop::slider(ui, "lamp:power", &mut pct, 10.0..=300.0, 5.0, " %");
        u.lamp.power = pct / 100.0;
    });
    super::prop::row(ui, "Теплота", "От холодного лунного до тёплого, как огонь", |ui| {
        ui.spacing_mut().slider_width = ui.available_width();
        let r = ui.add(egui::Slider::new(&mut u.lamp.warmth, 0.0..=1.0).show_value(false));
        theme::mark(ui.ctx(), "lamp:warmth", r.rect);
        ui.horizontal(|ui| {
            let c = u.lamp.color();
            let (sw, _) = ui.allocate_exact_size(vec2(18.0, 14.0), Sense::hover());
            ui.painter().rect_filled(sw, 3.0, Color32::from_rgb(c[0], c[1], c[2]));
            ui.label(theme::faint(if u.lamp.warmth < 0.35 { "холодный, как луна" } else if u.lamp.warmth < 0.65 { "белый" } else { "тёплый, как огонь" }));
        });
    });
    super::prop::row(ui, "Дальность", "Докуда достаёт свет", |ui| {
        super::prop::slider(ui, "lamp:reach", &mut u.lamp.reach_m, 2.0..=30.0, 0.5, " м");
    });
    super::prop::note(ui, if u.lamp.kind == crate::lamp::Kind::Window {
        "Нажмите {mouse:left} по стене изнутри у окна — свет пойдёт в комнату. Шар у курсора — докуда достанет свет"
    } else {
        "Нажмите {mouse:left} по земле или полу — там встанет источник. Шар у курсора — докуда достанет свет"
    });
}

/// Action buttons for any selection; rare ones sit under «Ещё».
/// The few actions of the simple layout, with words.
fn simple_toolbar(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, c: &CardCtx) {
    let set = &u.icons;
    let props = c.sel.ids.iter().all(|id| c.ed.and_then(|ed| ed.doc.get(*id)).is_some_and(|e| scene::prop_model(e).is_some()));
    let mut replace = false;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        let b = |ui: &mut egui::Ui, icon: Icon, text: &str, tip: &str, c: Option<Cmd>| {
            let cap = c.and_then(super::keycap::cap);
            let r = theme::chip_key(ui, set, Some(icon), text, None, false, cap.as_ref()).on_hover_text(tip);
            theme::mark(ui.ctx(), format!("card:{text}"), r.rect);
            if let Some(k) = cap.as_ref().and_then(|c| c.text.as_deref()) {
                super::keycap::note(ui.ctx(), format!("card:{text}"), k);
            }
            r.clicked()
        };
        if b(ui, Icon::Focus, "Показать", &cmds::fill("Подлететь камерой ({key:sel.focus})"), Some(Cmd::Focus)) {
            actions.push(Action::Focus { ids: None });
        }
        if b(ui, Icon::Ground, "На землю", &cmds::fill("Опустить на землю ({key:sel.ground})"), Some(Cmd::Ground)) {
            actions.push(Action::Ground { ids: None });
        }
        if props && b(ui, Icon::PhysDrop, "Уронить", DROP_TIP, None) {
            actions.push(Action::Drop(crate::drop::DropReq::Start { ids: None }));
        }
        if b(ui, Icon::Copy, "Копия", &cmds::fill("Копия рядом ({key:sel.duplicate})"), Some(Cmd::Duplicate)) {
            actions.push(Action::Duplicate { ids: None, offset: None });
        }
        if b(ui, Icon::PrefabSave, "Сохранить как заготовку", "Такую же вещь потом ставят из каталога («Мои заготовки») в любом месте и на другой карте", None) {
            u.prefab.ask = Some(String::new());
        }
        if props && b(ui, Icon::Replace, "Заменить", "Выбрать в каталоге другую модель на это место", None) {
            replace = true;
        }
        if b(ui, Icon::Delete, "Удалить", "Удалить (Delete)", Some(Cmd::Delete)) {
            actions.push(Action::Delete { ids: None });
        }
    });
    back_row(ui, u, actions, c);
    if replace {
        u.extra.cmds.push(crate::cmds::Cmd::Replace);
    }
}

/// The command a chip of the card does, for its key cap.
fn chip_cmd(text: &str) -> Option<Cmd> {
    Some(match text {
        "Показать" => Cmd::Focus,
        "На землю" => Cmd::Ground,
        "По склону" => Cmd::Align,
        "Копия" => Cmd::Duplicate,
        "Скрыть" => Cmd::Hide,
        "Разгруппировать" => Cmd::Ungroup,
        "Сгруппировать" => Cmd::Group,
        "Удалить" => Cmd::Delete,
        _ => return None,
    })
}

const DROP_TIP: &str = "Упасть по физике: вещи ложатся на пол, блоки и друг на друга. Esc во время падения — вернуть как было";

fn toolbar(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, c: &CardCtx) {
    if u.simple {
        simple_toolbar(ui, u, actions, c);
        return;
    }
    let set = &u.icons;
    let brushes = c.brush.map_or(0, |b| b.count);
    let props = brushes == 0 && c.sel.ids.iter().all(|id| c.ed.and_then(|ed| ed.doc.get(*id)).is_some_and(|e| scene::prop_model(e).is_some()));
    let n = c.sel.ids.len() + brushes;
    let grouped = c.sel.ids.iter().any(|id| c.groups.of.contains_key(id)) || (brushes > 0 && c.groups.list.values().any(|g| g.iter().any(|id| c.ed.is_some_and(|ed| ed.doc.solid(*id).is_some()) && c.sel.ids.iter().any(|p| g.contains(p)))));
    let mut more = u.card.more;
    // every button says what it does: an icon row read only by those who already know it
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        let b = |ui: &mut egui::Ui, icon: Icon, text: &str, tip: &str, on: bool, active: bool| {
            // a scope here would start its own row and stop the wrapping
            // a chip that does nothing when clicked keeps the room of its cap but shows no key
            let cap = chip_cmd(text).and_then(super::keycap::cap).map(|c| if on { c } else { super::keycap::Cap { text: None, ..c } });
            let r = theme::chip_key(ui, set, Some(icon), text, None, active, cap.as_ref()).on_hover_text(tip);
            theme::mark(ui.ctx(), format!("card:{text}"), r.rect);
            if let Some(k) = cap.as_ref().and_then(|c| c.text.as_deref()) {
                super::keycap::note(ui.ctx(), format!("card:{text}"), k);
            }
            on && r.clicked()
        };
        if b(ui, Icon::Focus, "Показать", &cmds::fill("Подлететь камерой ({key:sel.focus})"), true, false) {
            actions.push(Action::Focus { ids: None });
        }
        if b(ui, Icon::Ground, "На землю", &cmds::fill("Опустить на землю ({key:sel.ground})"), true, false) {
            actions.push(Action::Ground { ids: None });
        }
        if props && b(ui, Icon::PhysDrop, "Уронить", DROP_TIP, true, false) {
            actions.push(Action::Drop(crate::drop::DropReq::Start { ids: None }));
        }
        if b(ui, Icon::Align, "По склону", "Встать по наклону земли, поворот вокруг вертикали сохраняется", true, false) {
            actions.push(Action::Align { ids: None });
        }
        if b(ui, Icon::Copy, "Копия", &cmds::fill("Копия рядом ({key:sel.duplicate}); Shift при перетаскивании — тоже копия"), true, false) {
            actions.push(Action::Duplicate { ids: None, offset: None });
        }
        if b(ui, Icon::PrefabSave, "Сохранить как заготовку", "Такую же вещь потом ставят из каталога («Мои заготовки») в любом месте и на другой карте", true, false) {
            u.prefab.ask = Some(String::new());
        }
        if b(ui, Icon::Hide, "Скрыть", &super::hidden_ui::hide_tip(), true, false) {
            actions.push(Action::Hide { ids: None });
        }
        if grouped {
            if b(ui, Icon::Ungroup, "Разгруппировать", &cmds::kt(Cmd::Ungroup), true, false) {
                actions.push(Action::Group { ids: None, ungroup: true });
            }
        } else if n > 1 && b(ui, Icon::Group, "Сгруппировать", &cmds::fill("Двигаются вместе ({key:sel.group})"), true, false) {
            actions.push(Action::Group { ids: None, ungroup: false });
        }
        if b(ui, Icon::RandomYaw, "Поворот наугад", "Случайный поворот вокруг вертикали", true, false) {
            actions.push(Action::Randomize { ids: None, yaw: Some(180.0), tilt: None, scale: None, seed: None });
        }
        let rs = u.rand_scale;
        if b(ui, Icon::RandomScale, "Размер наугад", &format!("Случайный размер {:.2}–{:.2} (пределы — в «Ещё»)", rs[0], rs[1]), true, false) {
            actions.push(Action::Randomize { ids: None, yaw: Some(0.0), tilt: None, scale: Some(rs), seed: None });
        }
        if b(ui, Icon::SameModel, "Такие же", "Выбрать по всей карте такие же модели", true, false) {
            actions.push(Action::SelectLike { same_model: true, radius: None, center: None, layers: None, add: false });
        }
        let r = u.sel_radius;
        if b(ui, Icon::InRadius, "Всё вокруг", &format!("Выбрать всё видимое в {:.0} ед. ({:.1} м) вокруг", r, r / UNITS_PER_M), true, false) {
            actions.push(Action::SelectLike { same_model: false, radius: Some(r), center: None, layers: None, add: false });
        }
        if b(ui, Icon::More, "Ещё", "Буфер, пределы, класс, все ключи", true, more) {
            more = !more;
        }
        if b(ui, Icon::Delete, "Удалить", "Удалить (Delete)", true, false) {
            actions.push(Action::Delete { ids: None });
        }
    });
    u.card.more = more;
    back_row(ui, u, actions, c);
}

/// «Вернуть блоки» under the buttons, for one model made of blocks whose blocks are kept.
fn back_row(ui: &mut egui::Ui, u: &UiState, actions: &mut Actions, c: &CardCtx) {
    if c.sel.ids.len() != 1 || c.brush.is_some_and(|b| b.count > 0) {
        return;
    }
    let model = c.sel.ids.iter().next().and_then(|id| c.ed.and_then(|ed| ed.doc.get(*id))).and_then(scene::prop_model);
    let root = c.lib.and_then(|l| l.vfs.project_root());
    super::tomodel::back_button(ui, &u.icons, actions, root.as_deref(), model.as_deref());
}

fn more_block(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, c: &CardCtx, e: Option<&Ent>) {
    if !u.card.more || u.simple {
        return;
    }
    egui::Frame::new().fill(Color32::from_rgb(33, 35, 39)).corner_radius(theme::RADIUS).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
        ui.horizontal(|ui| {
            if ui.button(cmds::fill("Копировать ({key:sel.copy})")).clicked() {
                actions.push(Action::Copy { ids: None, brushes: None });
            }
            if ui.add_enabled(!c.clip.is_empty(), egui::Button::new(format!("Вставить у взгляда ({})", c.clip.count()))).on_hover_text(cmds::fill("{key:edit.paste} вставляет у курсора")).clicked() {
                actions.push(Action::Paste { pos: None, in_place: false });
            }
        });
        ui.horizontal(|ui| {
            ui.label(theme::dim("Случайный размер"));
            ui.add(egui::DragValue::new(&mut u.rand_scale[0]).range(0.1..=10.0).speed(0.01));
            ui.label("—");
            ui.add(egui::DragValue::new(&mut u.rand_scale[1]).range(0.1..=10.0).speed(0.01));
        });
        ui.horizontal(|ui| {
            ui.label(theme::dim("Радиус выбора"));
            ui.add(egui::DragValue::new(&mut u.sel_radius).range(16.0..=16384.0).speed(4.0).suffix(" ед."));
        });
        if !c.view.hidden.is_empty() && ui.button(format!("Показать всё скрытое ({})", c.view.hidden.len())).clicked() {
            actions.push(Action::Show { ids: None });
        }
        if let Some(e) = e {
            // the engine's name, for those who know Hammer; the card itself speaks plainly
            let r = ui.label(theme::dim(format!("Класс в игре: {}", e.class())));
            theme::mark(ui.ctx(), "card:class", r.rect);
        }
        if let Some(e) = e {
            let hdr = egui::CollapsingHeader::new("Все ключи").default_open(false).show(ui, |ui| kv_table(ui, u, actions, e, true));
            theme::mark(ui.ctx(), "card:more:all_keys", hdr.header_response.rect);
        }
    });
}

fn header(ui: &mut egui::Ui, u: &UiState, e: &Ent, id: u64, groups: &Groups, cat: Option<&Catalog>, thumb: Option<TextureId>) {
    let model = scene::prop_model(e);
    let (kind, detail) = names::title(e, |m| cat.and_then(|c| c.own_name(m)));
    let detail = match (&model, cat) {
        (Some(m), Some(c)) => c.display(m),
        _ => detail,
    };
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(56.0, 56.0), Sense::hover());
        match thumb {
            Some(t) => {
                // a light backdrop: dark models vanish on the panel colour
                ui.painter().rect_filled(r, theme::RADIUS, Color32::from_gray(96));
                ui.painter().image(t, r, Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
            }
            None => {
                let icon = names::icon_of(e.class(), model.is_some());
                ui.painter().rect_filled(r, theme::RADIUS, SURFACE);
                theme::ent_badge(ui.painter(), &u.icons, r.center(), 44.0, icon, super::browser::ent_tint(e));
            }
        }
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(egui::RichText::new(if detail.is_empty() { kind.clone() } else { detail.clone() }).size(16.0).strong());
            let mut tech = if detail.is_empty() { String::new() } else { format!("{kind} · ") };
            tech.push_str(&format!("№{id}"));
            if let Some(g) = groups.of.get(&id) {
                tech.push_str(&format!(" · группа {g}"));
            }
            ui.label(theme::dim(tech));
            if let Some(m) = &model {
                ui.label(theme::faint(m));
                if let Some(p) = crate::content::library::holder(m) {
                    let r = ui.label(theme::dim(format!("из набора «{p}»")));
                    theme::mark(ui.ctx(), "card:pack", r.rect);
                }
            }
        });
    });
}

fn transform(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, id: u64, e: &Ent, rev: u64, has_model: bool) {
    if u.num.id != id || u.num.rev != rev {
        let l = e.get("_light").map(|v| v.split_whitespace().filter_map(|x| x.parse::<f32>().ok()).collect::<Vec<_>>()).unwrap_or_default();
        u.num = NumEdit {
            id,
            rev,
            origin: e.vec3("origin").unwrap_or([0.0; 3]),
            angles: e.vec3("angles").unwrap_or([0.0; 3]),
            scale: editor::ent_scale(e),
            color: [l.first().copied().unwrap_or(255.0) as u8, l.get(1).copied().unwrap_or(255.0) as u8, l.get(2).copied().unwrap_or(255.0) as u8],
            brightness: l.get(3).copied().unwrap_or(200.0),
        };
    }
    theme::section(ui, "Положение");
    // a typed number is written for this thing with the rest of its place as it is now
    let (o0, a0, s0) = (u.num.origin, u.num.angles, has_model.then_some(u.num.scale));
    let tf = move |origin: [f32; 3], angles: [f32; 3], scale: Option<f32>| Some(Action::Transform { items: vec![TfItem { id, origin: Some(origin), angles: Some(angles), scale }], notice: None });
    let mut commit = theme::axis_row(ui, "Место", ["X", "Y", "Z"], &mut u.num.origin, 1.0, "", id, move |k, x| {
        let mut o = o0;
        o[k] = x as f32;
        tf(o, a0, s0)
    });
    if !u.simple {
        commit |= theme::axis_row(ui, "Поворот", ["Н", "П", "К"], &mut u.num.angles, 1.0, "°", id, move |k, x| {
            let mut a = a0;
            a[k] = x as f32;
            tf(o0, a, s0)
        });
    }
    if has_model && !u.simple {
        ui.horizontal(|ui| {
            ui.add_sized([62.0, 22.0], egui::Label::new(egui::RichText::new("Размер").color(TEXT_DIM).size(12.5)));
            ui.add_space(14.0);
            let dv = egui::DragValue::new(&mut u.num.scale).update_while_editing(false).speed(0.01).range(0.05..=20.0).max_decimals(2).prefix("× ");
            let t = ui.allocate_ui(vec2(80.0, 22.0), |ui| {
                super::typing::num(ui, super::typing::Owner::Ent(id), egui::Id::new(("scale", id)), dv, || super::typing::comma(s0.unwrap_or(1.0) as f64, 2, ""), |t: &str| super::typing::parse_comma("")(t.trim().trim_start_matches('×')), move |x| tf(o0, a0, Some(x.clamp(0.05, 20.0) as f32)))
            }).inner;
            if !t.typing && t.resp.drag_stopped() {
                commit = true;
            }
        });
    }
    if commit {
        actions.push(Action::Transform { items: vec![TfItem { id, origin: Some(u.num.origin), angles: Some(u.num.angles), scale: has_model.then_some(u.num.scale) }], notice: None });
    }
}

fn rope_name_cached(doc: &crate::doc::Doc, id: u64) -> bool {
    thread_local! {
        static LAST: std::cell::Cell<Option<(u64, u64, bool)>> = const { std::cell::Cell::new(None) };
    }
    let key = (doc.heads_rev(), id);
    LAST.with(|c| match c.get() {
        Some((r, i, v)) if (r, i) == key => v,
        _ => {
            let v = crate::rope::rope_only_name(doc, id).is_some();
            c.set(Some((key.0, key.1, v)));
            v
        }
    })
}

fn single(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, ed: &editor::Editor, id: u64, e: &Ent, mut c: CardCtx) {
    let model = scene::prop_model(e);
    let skin = e.get("skin").and_then(|s| s.trim().parse::<usize>().ok()).unwrap_or(0);
    let thumb_key = model.as_ref().map(|m| if skin > 0 { format!("{m}#{skin}") } else { m.clone() });
    let thumb = thumb_key.as_ref().and_then(|k| c.tex.get(k).copied());
    if let (Some(k), None, Some(cat)) = (&thumb_key, thumb, c.cat.as_deref_mut()) {
        cat.thumb(k);
    }
    header(ui, u, e, id, c.groups, c.cat.as_deref(), thumb);
    ui.add_space(4.0);
    toolbar(ui, u, actions, &c);
    crate::repeat::card_ui(ui, &u.icons, actions);
    let info = model.as_ref().and_then(|m| c.lib.and_then(|l| l.models.get(m)).map(|r| r.info.clone()));
    more_block(ui, u, actions, &c, Some(e));
    theme::rule(ui);
    transform(ui, u, actions, id, e, ed.revision, model.is_some());
    let lc = e.class().to_ascii_lowercase();
    let door = lc == "prop_door_rotating";
    // specialized props (doors, ragdolls, vehicles, detail props...) keep their own class and behavior
    let regular_prop = crate::things::is_regular_prop_class(&lc);
    let is_model_door = crate::modeldoor::controller_of(&ed.doc, id).is_some();
    if let (Some(m), Some(info), true, false) = (&model, &info, regular_prop, is_model_door) {
        theme::rule(ui);
        // the scan reads the whole map: only for a named model, once per change of the map's entities
        let rope_name = crate::things::still_conflict(e) == Some(crate::things::StillConflict::Named) && rope_name_cached(&ed.doc, id);
        super::things::model_kind(ui, u, actions, e, m, info, rope_name);
    }
    if let (Some(m), Some(info), false) = (&model, &info, u.simple) {
        theme::rule(ui);
        prop_block(ui, u, actions, m, info, &mut c, skin);
    }
    if let (Some(info), Some(lib)) = (&info, c.lib) {
        slots_block(ui, u, actions, id, e, info, lib, skin);
    }
    // a house's door keeps its paint when its wall is built again: the one look of it a beginner can change
    if let (Some(m), Some(info), true, true) = (&model, &info, u.simple, door && e.get(crate::build::leaf::KEY).is_some()) {
        theme::rule(ui);
        skin_block(ui, actions, m, info, &mut c, skin);
    }
    match lc.as_str() {
        "light" | "light_spot" | "light_dynamic" => {
            theme::rule(ui);
            light_block(ui, u, actions, id, e, &lc);
        }
        "env_fire" => {
            theme::rule(ui);
            fire_block(ui, actions, e);
        }
        "env_fog_controller" | "light_environment" | "env_sun" | "shadow_control" | "env_tonemap_controller" => {
            // the atmosphere has its plain controls in «Мир», where every change shows in the view at once
            theme::rule(ui);
            let (what, about) = match lc.as_str() {
                "env_fog_controller" => ("Настроить туман", "Цвет, где туман начинается, где он сплошной и насколько густой — ползунками, вид меняется сразу"),
                "light_environment" => ("Настроить луну и свет", "Где луна, её цвет и яркость, свет в тени; готовые «День», «Ночь» и другие"),
                _ => ("Открыть «Мир»", "Луна, туман, небо и остальная погода карты простыми словами"),
            };
            ui.label(theme::dim(about));
            let r = ui.button(what);
            theme::mark(ui.ctx(), "card:to_world", r.rect);
            if r.clicked() {
                u.tab = Tab::World;
            }
            if !u.simple {
                theme::section(ui, "Ключи");
                kv_table(ui, u, actions, e, false);
            }
        }
        "env_sprite" | "env_glow" => {
            theme::rule(ui);
            sprite_block(ui, u, actions, id, e, c.lib);
        }
        "ambient_generic" | "env_soundscape" | "env_soundscape_triggerable" => {
            theme::rule(ui);
            sound_block(ui, u, actions, id, e, ed.revision, &mut c);
            if lc == "ambient_generic" {
                let playing = c.sounds.playing.as_ref().map(|p| p.0.clone());
                super::things::sound_extra(ui, u, actions, id, e, c.lib.map(|l| &l.vfs), playing.as_deref());
            }
        }
        c if crate::things::is_spawn(c) || matches!(c, "env_smokestack" | "env_steam" | "env_spark" | "env_cubemap") => {
            theme::rule(ui);
            super::things::card_block(ui, u, actions, id, e);
        }
        _ if model.is_none() => {
            theme::rule(ui);
            let hand = super::things::game_block(ui, u, actions, ed, id);
            let made = ed.doc.head(id).is_some_and(|h| super::things::fgd_more(ui, u, actions, id, &h, hand));
            if !u.simple {
                if made || hand {
                    egui::CollapsingHeader::new("Все параметры").id_salt(("all_kv", id)).default_open(false).show(ui, |ui| kv_table(ui, u, actions, e, false));
                } else {
                    theme::section(ui, "Ключи");
                    kv_table(ui, u, actions, e, false);
                }
            }
        }
        _ => {}
    }
    super::mech::point_block(ui, u, actions, ed, id, info.as_ref());
    crate::objhist::card_section(ui, &mut u.hist, &u.icons, actions);
}

fn prop_block(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, m: &str, info: &crate::scene::ModelInfo, c: &mut CardCtx, skin: usize) {
    theme::section(ui, "Модель");
    if !info.ok {
        ui.colored_label(theme::ERROR, format!("Модель не загрузилась: {}", crate::log::ru_ui(info.error.as_deref().unwrap_or_default())));
    }
    if let Some(cat) = c.cat.as_deref() {
        let tags = cat.tags_of(m);
        if !tags.is_empty() {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
                for t in tags.iter().filter(|t| !t.starts_with("flag_")) {
                    let _ = theme::chip(ui, &u.icons, Icon::from_id(t), &crate::tagger::label(t), None, false);
                }
            });
        }
    }
    ui.horizontal(|ui| {
        if ui.add(egui::Button::new("Заменить модель…")).on_hover_text("Выбрать другую в каталоге: встанет на то же место").clicked() {
            u.browser.replace_for = true;
            u.browser.source = super::browser::Source::Catalog;
            u.tab = Tab::Browser;
        }
        if c.cat.is_some() && ui.add(egui::Button::new("Метки и название…")).clicked() {
            u.browser.name_buf = c.cat.as_deref().and_then(|cat| cat.own_name(m)).unwrap_or_default();
            u.browser.tag_edit = Some(m.to_string());
        }
    });
    skin_block(ui, actions, m, info, c, skin);
}

/// The model's paints, when it has more than one.
fn skin_block(ui: &mut egui::Ui, actions: &mut Actions, m: &str, info: &crate::scene::ModelInfo, c: &mut CardCtx, skin: usize) {
    if info.skins > 1 {
        theme::section(ui, &format!("Окраска · {}", info.skins));
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            for s in 0..info.skins.min(24) {
                let key = if s == 0 { m.to_string() } else { format!("{m}#{s}") };
                let t = c.tex.get(&key).copied();
                if t.is_none() {
                    if let Some(cat) = c.cat.as_deref_mut() {
                        cat.thumb(&key);
                    }
                }
                let (r, resp) = ui.allocate_exact_size(vec2(52.0, 52.0), Sense::click());
                ui.painter().rect_filled(r, theme::RADIUS, if resp.hovered() { SURFACE_HI } else { SURFACE });
                match t {
                    Some(t) => {
                        ui.painter().image(t, r.shrink(2.0), Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
                    }
                    None => {
                        ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, s.to_string(), egui::FontId::proportional(14.0), TEXT_DIM);
                    }
                }
                if s == skin {
                    ui.painter().rect_stroke(r, theme::RADIUS, egui::Stroke::new(2.0, ACCENT), egui::StrokeKind::Inside);
                }
                if resp.on_hover_text(format!("Окраска {s}")).clicked() && s != skin {
                    actions.push(Action::Set { ids: None, model: None, skin: Some(s), class: None, kv: None });
                }
            }
        });
    }
}

/// A material's picture for the card, read once (small) and kept.
fn mat_pic(ctx: &egui::Context, cache: &mut HashMap<String, Option<egui::TextureHandle>>, lib: &Lib, name: &str) -> Option<TextureId> {
    let got = cache.entry(name.to_string()).or_insert_with(|| {
        let d = crate::material::resolve(&lib.vfs, name);
        let (w, h, px, _) = d.base.as_ref().and_then(|p| lib.vfs.read(p)).and_then(|b| crate::texture::load_small_rgba(&b, 64))?;
        Some(ctx.load_texture(format!("slot:{name}"), egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &px), egui::TextureOptions::LINEAR))
    });
    got.as_ref().map(|t| t.id())
}

/// «Материалы модели»: one row per material the model shows in its skin, with its picture, «Заменить…» and, on a
/// swapped one, «Вернуть».
#[allow(clippy::too_many_arguments)]
fn slots_block(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, id: u64, e: &Ent, info: &scene::ModelInfo, lib: &Lib, skin: usize) {
    if info.textures.is_empty() {
        return;
    }
    let swaps = crate::slots::swaps(e);
    // the textures the model shows in this skin, in the order of its parts
    let mut shown: Vec<usize> = Vec::new();
    for t in &info.part_tex {
        if let Some(k) = t.get(skin).or_else(|| t.first()) {
            if !shown.contains(k) && *k < info.textures.len() {
                shown.push(*k);
            }
        }
    }
    if shown.is_empty() {
        return;
    }
    theme::rule(ui);
    theme::section(ui, &format!("Материалы модели · {}", shown.len()));
    let mut brush_on = false;
    for k in &shown {
        let (orig, own) = &info.textures[*k];
        let sw = swaps.iter().find(|s| s.index == *k && crate::slots::fits(s, &info.textures));
        let now = sw.map(|s| s.mat.clone()).unwrap_or_else(|| own.clone());
        let brush = sw.is_some_and(|s| *u.card.mat_brush.entry(s.mat.clone()).or_insert_with(|| crate::material::shader_params(&lib.vfs, &s.mat).is_some_and(|(sh, _)| crate::slots::brush_shader(&sh))));
        brush_on |= brush;
        let pic = if now.is_empty() { None } else { mat_pic(ui.ctx(), &mut u.card.mat_pics, lib, &now) };
        let row = ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(40.0, 40.0), Sense::hover());
            ui.painter().rect_filled(r, theme::RADIUS, SURFACE);
            if let Some(t) = pic {
                ui.painter().image(t, r.shrink(2.0), Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
            }
            if sw.is_some() {
                ui.painter().rect_stroke(r, theme::RADIUS, egui::Stroke::new(2.0, if brush { WARN } else { ACCENT }), egui::StrokeKind::Inside);
            }
            ui.vertical(|ui| {
                let title = if now.is_empty() { orig.rsplit('/').next().unwrap_or(orig).to_string() } else { super::matrow::short(&now) };
                ui.add(egui::Label::new(egui::RichText::new(title).color(TEXT)).truncate()).on_hover_text(if now.is_empty() { orig.clone() } else { now.clone() });
                let sub = match sw {
                    Some(_) => format!("вместо «{}»", super::matrow::short(if own.is_empty() { orig } else { own })),
                    None if own.is_empty() => "материал не найден".to_string(),
                    None => "свой материал модели".to_string(),
                };
                ui.add(egui::Label::new(theme::faint(sub)).truncate());
                ui.horizontal(|ui| {
                    let b = ui.button("Заменить…").on_hover_text("Выбрать другой материал для этой части модели: в виде он появится сразу, в игре — после сборки");
                    theme::mark(ui.ctx(), format!("card:slot:{k}:swap"), b.rect);
                    if b.clicked() {
                        let index = *k;
                        super::matrow::ask_model(&format!("card:slot:{k}"), move |n| Action::Slot { ids: Some(vec![id]), index, material: Some(n) });
                    }
                    if sw.is_some() {
                        let b = ui.button("Вернуть свой").on_hover_text("Вернуть этой части модели её собственный материал");
                        theme::mark(ui.ctx(), format!("card:slot:{k}:back"), b.rect);
                        if b.clicked() {
                            actions.push(Action::Slot { ids: Some(vec![id]), index: *k, material: None });
                        }
                    }
                });
            });
        });
        theme::mark(ui.ctx(), format!("card:slot:{k}"), row.response.rect);
    }
    // swaps of textures this skin does not show, and of a model that has changed since
    let mut hidden: Vec<&crate::slots::Swap> = swaps.iter().filter(|s| !shown.contains(&s.index) || !crate::slots::fits(s, &info.textures)).collect();
    // with swaps that no longer fit, those are what the line is about and what the button takes away
    let stale = hidden.iter().filter(|s| !crate::slots::fits(s, &info.textures)).count();
    if stale > 0 {
        hidden.retain(|s| !crate::slots::fits(s, &info.textures));
    }
    if !hidden.is_empty() {
        let text = if stale > 0 {
            format!("Замен, которые не подходят к этой модели: {stale}. Модель изменилась — эти замены не видны и в карту не попадут.")
        } else {
            format!("Ещё замен в других окрасках: {}", hidden.len())
        };
        ui.label(egui::RichText::new(text).size(12.0).color(if stale > 0 { WARN } else { TEXT_DIM }));
        let b = ui.small_button("Убрать их");
        theme::mark(ui.ctx(), "card:slot:hidden_back", b.rect);
        if b.clicked() {
            for s in &hidden {
                actions.push(Action::Slot { ids: Some(vec![id]), index: s.index, material: None });
            }
        }
    }
    if brush_on {
        let r = ui.label(egui::RichText::new("Материал в жёлтой рамке сделан для стен и пола. Для модели при сборке будет сделан его вариант: рисунок и рельеф останутся, блеск может пропасть.").size(12.0).color(WARN));
        theme::mark(ui.ctx(), "card:slot:brush_warn", r.rect);
    }
    if info.skins > 1 && !swaps.is_empty() {
        ui.label(theme::faint("Замена привязана к материалу, а не к месту на модели. В другой окраске на этом месте может оказаться другой материал — тогда замена там не видна."));
    }
}

fn light_block(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, id: u64, e: &Ent, lc: &str) {
    theme::section(ui, "Свет");
    let mut apply = false;
    ui.horizontal(|ui| {
        let r = ui.color_edit_button_srgb(&mut u.num.color).on_hover_text("Цвет света");
        if r.changed() {
            apply = true;
        }
        let r = ui.add(egui::Slider::new(&mut u.num.brightness, 1.0..=3000.0).logarithmic(true).max_decimals(0).text("Яркость"));
        if committed(&r) {
            apply = true;
        }
    });
    if apply {
        let c = u.num.color;
        set_kv(actions, &[("_light", format!("{} {} {} {}", c[0], c[1], c[2], crate::doc::fmt_num(u.num.brightness)))]);
    }
    let (fifty, zero, est) = light_reach(e);
    ui.horizontal(|ui| {
        theme::swatch(ui, Color32::from_rgb(u.num.color[0], u.num.color[1], u.num.color[2]), 12.0);
        let mut t = format!("светит до {:.1} м", zero / UNITS_PER_M);
        if let Some(f) = fifty {
            t.push_str(&format!(", вполсилы до {:.1} м", f / UNITS_PER_M));
        }
        let r = ui.label(theme::dim(t));
        if est {
            r.on_hover_text("Дальность у этого света не задана: это оценка по его яркости");
        }
    });
    // in metres on the card, in units in the file
    let mut z = num(e, "_zero_percent_distance").unwrap_or(0.0) / UNITS_PER_M;
    let mut f = num(e, "_fifty_percent_distance").unwrap_or(0.0) / UNITS_PER_M;
    let units = |m: f32| crate::doc::fmt_num((m * UNITS_PER_M).round());
    let (f0, z0) = (f, z);
    ui.horizontal(|ui| {
        ui.label(theme::dim("Вполсилы до"));
        let dv = egui::DragValue::new(&mut f).update_while_editing(false).range(0.0..=400.0).speed(0.1).max_decimals(1).suffix(" м");
        let t1 = typed_num(ui, id, "fifty", dv, f0 as f64, 1, " м", move |x| Some(set_for(id, &[("_fifty_percent_distance", units(x.clamp(0.0, 400.0) as f32))])));
        theme::mark(ui.ctx(), "card:light:fifty", t1.resp.rect);
        ui.label(theme::dim("гаснет на"));
        let dv = egui::DragValue::new(&mut z).update_while_editing(false).range(0.0..=400.0).speed(0.1).max_decimals(1).suffix(" м");
        let t2 = typed_num(ui, id, "zero", dv, z0 as f64, 1, " м", move |x| Some(set_for(id, &[("_zero_percent_distance", units(x.clamp(0.0, 400.0) as f32))])));
        theme::mark(ui.ctx(), "card:light:zero", t2.resp.rect);
        if (!t1.typing && t1.resp.drag_stopped()) || (!t2.typing && t2.resp.drag_stopped()) {
            actions.push(set_for(id, &[("_fifty_percent_distance", units(f)), ("_zero_percent_distance", units(z))]));
        }
    })
    .response
    .on_hover_text("Свет слабеет к краю и гаснет на этой дальности; шар на карте показывает её. 0 — дальность по яркости");
    if lc == "light_spot" {
        let mut inner = num(e, "_inner_cone").unwrap_or(30.0);
        let mut cone = num(e, "_cone").unwrap_or(45.0);
        ui.horizontal(|ui| {
            ui.label(theme::dim("Ширина луча"));
            let (i0, c0) = (inner, cone);
            let dv = egui::DragValue::new(&mut inner).update_while_editing(false).range(0.0..=89.0).suffix("°");
            let t1 = typed_num(ui, id, "inner_cone", dv, i0 as f64, 1, "°", move |x| Some(set_for(id, &[("_inner_cone", crate::doc::fmt_num(x.clamp(0.0, 89.0) as f32))])));
            theme::mark(ui.ctx(), "card:light:inner", t1.resp.rect);
            ui.label("—");
            let dv = egui::DragValue::new(&mut cone).update_while_editing(false).range(1.0..=89.0).suffix("°");
            let t2 = typed_num(ui, id, "cone", dv, c0 as f64, 1, "°", move |x| Some(set_for(id, &[("_cone", crate::doc::fmt_num(x.clamp(1.0, 89.0) as f32))])));
            theme::mark(ui.ctx(), "card:light:cone", t2.resp.rect);
            if (!t1.typing && t1.resp.drag_stopped()) || (!t2.typing && t2.resp.drag_stopped()) {
                actions.push(set_for(id, &[("_inner_cone", crate::doc::fmt_num(inner)), ("_cone", crate::doc::fmt_num(cone))]));
            }
        });
    }
}

fn fire_block(ui: &mut egui::Ui, actions: &mut Actions, e: &Ent) {
    theme::section(ui, "Огонь");
    let mut size = num(e, "firesize").unwrap_or(64.0);
    let mut attack = num(e, "fireattack").unwrap_or(4.0);
    let r = ui.add(egui::Slider::new(&mut size, 1.0..=512.0).text("размер, ед."));
    if committed(&r) {
        set_kv(actions, &[("firesize", crate::doc::fmt_num(size))]);
    }
    let r = ui.add(egui::Slider::new(&mut attack, 0.0..=30.0).text("разгорается, с"));
    if committed(&r) {
        set_kv(actions, &[("fireattack", crate::doc::fmt_num(attack))]);
    }
    ui.label(theme::faint(format!("пламя около {:.2} м", size / UNITS_PER_M)));
}

fn sprite_block(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, id: u64, e: &Ent, lib: Option<&Lib>) {
    theme::section(ui, "Свечение");
    let mat = e.get("model").unwrap_or("").to_string();
    let rc = rgb_of(e, "rendercolor", [255, 255, 255]);
    let amt = num(e, "renderamt").unwrap_or(255.0);
    let tint = Color32::from_rgba_unmultiplied(rc[0], rc[1], rc[2], amt.clamp(0.0, 255.0) as u8);
    let tex = lib.and_then(|l| sprite_texture(ui.ctx(), &mut u.card.sprites, l, &mat));
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(88.0, 88.0), Sense::hover());
        ui.painter().rect_filled(r, theme::RADIUS, Color32::from_rgb(14, 15, 17));
        match tex {
            Some((t, _)) => {
                ui.painter().image(t, r.shrink(4.0), Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), tint);
            }
            None => {
                ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, "нет текстуры", egui::FontId::proportional(11.0), TEXT_DIM);
            }
        }
        ui.vertical(|ui| {
            ui.label(egui::RichText::new(names::short(&mat)).strong());
            ui.label(theme::faint(&mat));
            if let Some((_, s)) = tex {
                let scale = num(e, "scale").unwrap_or(1.0);
                ui.label(theme::dim(format!("{}×{} пкс · на карте {:.0} ед.", s[0], s[1], s[0] as f32 * scale)));
            }
        });
    });
    let mut scale = num(e, "scale").unwrap_or(1.0);
    let mut col = rc;
    let mut a = amt;
    ui.horizontal(|ui| {
        let r = ui.color_edit_button_srgb(&mut col).on_hover_text("Цвет");
        if r.changed() {
            set_kv(actions, &[("rendercolor", format!("{} {} {}", col[0], col[1], col[2]))]);
        }
        ui.label(theme::dim("Масштаб"));
        let s0 = scale;
        let dv = egui::DragValue::new(&mut scale).update_while_editing(false).range(0.001..=64.0).speed(0.005).max_decimals(3);
        let t = typed_num(ui, id, "sprite_scale", dv, s0 as f64, 3, "", move |x| Some(set_for(id, &[("scale", crate::doc::fmt_num(x.clamp(0.001, 64.0) as f32))])));
        theme::mark(ui.ctx(), "card:sprite:scale", t.resp.rect);
        if !t.typing && t.resp.drag_stopped() {
            actions.push(set_for(id, &[("scale", crate::doc::fmt_num(scale))]));
        }
    });
    let r = ui.add(egui::Slider::new(&mut a, 0.0..=255.0).text("непрозрачность"));
    if committed(&r) {
        set_kv(actions, &[("renderamt", crate::doc::fmt_num(a))]);
    }
}

fn sound_block(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, id: u64, e: &Ent, rev: u64, c: &mut CardCtx) {
    let lc = e.class().to_ascii_lowercase();
    let scape = lc.starts_with("env_soundscape");
    let name = if scape { e.get("soundscape").unwrap_or("") } else { e.get("message").unwrap_or("") }.to_string();
    let stale = !matches!(&u.card.sound, Some((i, r, _, n)) if *i == id && *r == rev && *n == name);
    if stale {
        let waves = c.lib.map(|l| l.vfs.clone()).map(|vfs| if scape { c.sounds.soundscape(&vfs, &name) } else { Some(c.sounds.message(&vfs, &name)) }).unwrap_or(None);
        u.card.sound = Some((id, rev, waves, name.clone()));
    }
    let waves = u.card.sound.as_ref().and_then(|s| s.2.clone());
    theme::section(ui, if scape { "Звук окружения" } else { "Звук" });
    ui.label(egui::RichText::new(if name.is_empty() { "—".to_string() } else { name.clone() }).strong());
    let mut radius = num(e, "radius").unwrap_or(if scape { -1.0 } else { 1250.0 });
    ui.horizontal(|ui| {
        ui.label(theme::dim("Радиус"));
        let r0 = radius;
        let dv = egui::DragValue::new(&mut radius).update_while_editing(false).range(-1.0..=20000.0).speed(4.0).suffix(" ед.");
        let t = typed_num(ui, id, "sound_radius", dv, r0 as f64, 0, " ед.", move |x| Some(set_for(id, &[("radius", crate::doc::fmt_num(x.clamp(-1.0, 20000.0) as f32))])));
        theme::mark(ui.ctx(), "card:sound:radius", t.resp.rect);
        if !t.typing && t.resp.drag_stopped() {
            actions.push(set_for(id, &[("radius", crate::doc::fmt_num(radius))]));
        }
        ui.label(theme::faint(if radius < 0.0 { "везде".to_string() } else { format!("{:.1} м · сфера на карте", radius / UNITS_PER_M) }));
    });
    if !scape {
        let mut vol = num(e, "health").unwrap_or(10.0);
        let r = ui.add(egui::Slider::new(&mut vol, 0.0..=10.0).text("громкость"));
        if committed(&r) {
            set_kv(actions, &[("health", crate::doc::fmt_num(vol))]);
        }
    }
    let playing = c.sounds.playing.as_ref().map(|p| p.0.clone());
    match waves {
        None => {
            ui.colored_label(WARN, "Сцена не найдена в scripts/soundscapes*.txt");
        }
        Some(w) if w.is_empty() => {
            ui.label(theme::dim(if scape { "В сцене нет файлов." } else { "Файл не задан или не найден." }));
        }
        Some(w) => {
            ui.add_space(2.0);
            for wave in w.iter().take(60) {
                let on = playing.as_deref() == Some(wave.path.as_str());
                ui.horizontal(|ui| {
                    let (icon, tip) = if on { (Icon::Stop, "Остановить") } else { (Icon::Play, "Прослушать") };
                    if theme::icon_button_sized(ui, &u.icons, icon, tip, on, true, 24.0).clicked() {
                        if on {
                            actions.push(Action::Sound { entity: None, play: None, looped: false, volume: None, stop: true });
                        } else {
                            actions.push(Action::Sound { entity: None, play: Some(wave.path.clone()), looped: wave.how == "петля", volume: Some(0.8), stop: false });
                        }
                    }
                    // long paths are cut, not wrapped: the panel keeps its width
                    let short = wave.path.trim_start_matches("sound/");
                    let tip = if wave.how.is_empty() { short.to_string() } else { format!("{short}
{}", wave.how) };
                    let txt = if wave.how == "петля" { format!("{short} · петля") } else { short.to_string() };
                    ui.add(egui::Label::new(egui::RichText::new(txt).size(12.5).color(if on { ACCENT } else { TEXT })).truncate()).on_hover_text(tip);
                });
            }
            if w.len() > 60 {
                ui.label(theme::faint(format!("и ещё {}", w.len() - 60)));
            }
        }
    }
    if let Some(err) = &c.sounds.last_error {
        ui.colored_label(theme::ERROR, crate::log::ru_ui(err));
    }
}

#[derive(Clone, Copy, Debug)]
struct KvCols {
    key_w: f32,
    val_w: f32,
    actions_w: f32,
    btn: f32,
    gap: f32,
    btn_gap: f32,
}

/// Bounded available width for key-value rows, clamped to the visible clip area
/// so rows cannot widen the parent layout or scroll viewport.
fn kv_avail_width(ui: &egui::Ui) -> f32 {
    let clip_w = (ui.clip_rect().right() - ui.cursor().left()).max(0.0);
    ui.available_width().min(clip_w).max(0.0)
}

/// Isolated child `Ui` at `rect` whose clip rect is bounded horizontally to `rect` and vertically
/// to `parent_clip`, without allocating or growing the parent `Ui`.
fn kv_clipped_child(
    ui: &mut egui::Ui,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    rect: Rect,
    layout: egui::Layout,
    parent_clip: Rect,
) -> egui::Ui {
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .id_salt(id_salt)
            .max_rect(rect)
            .layout(layout),
    );
    let horiz = Rect::from_min_max(
        egui::pos2(rect.min.x, parent_clip.min.y),
        egui::pos2(rect.max.x, parent_clip.max.y),
    );
    child.set_clip_rect(parent_clip.intersect(horiz));
    child
}

/// Column widths measured from outer available width before laying out rows, so value inputs keep
/// majority width and copy/remove buttons stay reachable on narrow side panels and scaled UI.
fn kv_cols(total_w: f32) -> KvCols {
    let btn = 18.0;
    let btn_gap = 2.0;
    let gap = 6.0;
    let actions_w = btn * 2.0 + btn_gap;
    let avail = total_w.max(150.0);
    let inner = (avail - actions_w - gap * 2.0).max(96.0);
    let key_w = (inner * 0.34).clamp(58.0, 112.0).min((inner * 0.42).max(52.0));
    let val_w = (inner - key_w).max(56.0);
    KvCols { key_w, val_w, actions_w, btn, gap, btn_gap }
}

/// Column widths for the "new key" row, aligned to outer available width.
fn new_key_cols(total_w: f32) -> (f32, f32, f32, f32) {
    let btn = 18.0;
    let gap = 6.0;
    let avail = total_w.max(150.0);
    let inner = (avail - btn - gap * 2.0).max(108.0);
    let key_w = (inner * 0.36).clamp(58.0, 112.0).min((inner * 0.44).max(52.0));
    let val_w = (inner - key_w).max(56.0);
    (key_w, val_w, btn, gap)
}

fn kv_row_bg(row_idx: usize) -> Color32 {
    if row_idx % 2 == 1 { Color32::from_white_alpha(7) } else { Color32::TRANSPARENT }
}

fn kv_readonly_value(ui: &mut egui::Ui, width: f32, text: &str, muted: bool, tip: &str) -> egui::Response {
    let inner_w = (width - 8.0).max(40.0);
    let frame = egui::Frame::new()
        .fill(SURFACE)
        .stroke(egui::Stroke::new(1.0, theme::LINE))
        .corner_radius(3)
        .inner_margin(egui::Margin::symmetric(4, 2))
        .show(ui, |ui| {
            ui.set_min_width(inner_w);
            ui.set_max_width(inner_w);
            let col = if muted { TEXT_DIM } else { TEXT };
            ui.add(egui::Label::new(egui::RichText::new(text).size(12.0).color(col)).truncate())
        });
    frame.response.union(frame.inner).on_hover_text(tip)
}

#[allow(clippy::too_many_arguments)]
fn kv_row_shell(
    ui: &mut egui::Ui,
    icons: &icons::IconSet,
    row_w: f32,
    cols: KvCols,
    row_idx: usize,
    prefix: &str,
    raw_key: &str,
    readonly: bool,
    copy_text: Option<&str>,
    del_tip: &str,
    recent_copy: Option<&str>,
    did_copy: &mut Option<(String, String)>,
    value_ui: impl FnOnce(&mut egui::Ui, f32, &mut Option<(String, String)>) -> egui::Response,
) -> bool {
    let kl = raw_key.to_ascii_lowercase();
    let (cap, key_tip) = names::key_caption_and_tip(raw_key);
    let copy_mark = format!("{prefix}:copy:{kl}");
    let copied = recent_copy == Some(copy_mark.as_str());
    let can_copy = copy_text.is_some_and(|s| !s.is_empty());
    let mut removed = false;

    let start = ui.cursor().min;
    let pad_y = 2.0_f32;
    let content_y = start.y + pad_y;
    let max_h = ui.available_height().clamp(200.0, 4096.0);
    let parent_clip = ui.clip_rect();
    let bg = kv_row_bg(row_idx);
    let bg_idx = (bg != Color32::TRANSPARENT).then(|| ui.painter().add(egui::Shape::Noop));

    let row_max_rect = Rect::from_min_size(start, vec2(row_w, max_h));
    let mut row_ui = kv_clipped_child(
        ui,
        ("kv_row", prefix, raw_key, row_idx),
        row_max_rect,
        egui::Layout::top_down(egui::Align::LEFT),
        parent_clip,
    );
    let row_clip = row_ui.clip_rect();

    let key_rect = Rect::from_min_size(egui::pos2(start.x, content_y), vec2(cols.key_w, max_h));
    let mut key_ui = kv_clipped_child(
        &mut row_ui,
        "key",
        key_rect,
        egui::Layout::top_down(egui::Align::LEFT),
        row_clip,
    );
    key_ui.set_min_width(cols.key_w);
    key_ui.set_max_width(cols.key_w);
    let rt = match &cap {
        Some(ru) => egui::RichText::new(ru).size(12.0).color(TEXT),
        None => theme::dim(raw_key).size(12.0),
    };
    let key_r = key_ui.add(egui::Label::new(rt).wrap()).on_hover_text(key_tip);
    theme::mark(key_ui.ctx(), format!("{prefix}:key:{kl}"), key_r.rect);
    let key_h = key_ui.min_rect().height();

    let val_x = start.x + cols.key_w + cols.gap;
    let val_rect = Rect::from_min_size(egui::pos2(val_x, content_y), vec2(cols.val_w, 20.0));
    let mut val_ui = kv_clipped_child(
        &mut row_ui,
        "val",
        val_rect,
        egui::Layout::left_to_right(egui::Align::Center),
        row_clip,
    );
    val_ui.set_min_width(cols.val_w);
    val_ui.set_max_width(cols.val_w);
    let val_r = value_ui(&mut val_ui, cols.val_w, did_copy);
    theme::mark(val_ui.ctx(), format!("{prefix}:val:{kl}"), val_r.rect);
    if can_copy {
        if let Some(txt) = copy_text {
            let txt_owned = txt.to_string();
            let cm = copy_mark.clone();
            val_r.context_menu(|ui| {
                if ui.button("Копировать").clicked() {
                    *did_copy = Some((cm, txt_owned.clone()));
                    ui.close();
                }
            });
        }
    }
    let val_h = val_ui.min_rect().height();

    let act_x = val_x + cols.val_w + cols.gap;
    let act_rect = Rect::from_min_size(egui::pos2(act_x, content_y), vec2(cols.actions_w, 20.0));
    let mut act_ui = kv_clipped_child(
        &mut row_ui,
        "act",
        act_rect,
        egui::Layout::left_to_right(egui::Align::Center),
        row_clip,
    );
    act_ui.set_min_width(cols.actions_w);
    act_ui.set_max_width(cols.actions_w);
    act_ui.spacing_mut().item_spacing.x = cols.btn_gap;
    let copy_tip = if !can_copy {
        "Нечего копировать"
    } else if copied {
        "Скопировано"
    } else {
        "Копировать"
    };
    let copy_r = theme::icon_button_sized(&mut act_ui, icons, Icon::ClipCopy, copy_tip, copied, can_copy, cols.btn);
    theme::mark(act_ui.ctx(), copy_mark.as_str(), copy_r.rect);
    if copy_r.clicked() && can_copy {
        if let Some(txt) = copy_text {
            *did_copy = Some((copy_mark, txt.to_string()));
        }
    }
    if readonly {
        act_ui.allocate_space(vec2(cols.btn, cols.btn));
    } else {
        let del_r = theme::icon_button_sized(&mut act_ui, icons, Icon::Close, del_tip, false, true, cols.btn);
        theme::mark(act_ui.ctx(), format!("{prefix}:del:{kl}"), del_r.rect);
        if del_r.clicked() {
            removed = true;
        }
    }
    let act_h = act_ui.min_rect().height();

    let content_h = key_h.max(val_h).max(act_h).max(20.0);
    let row_rect = Rect::from_min_size(start, vec2(row_w, content_h + pad_y * 2.0));
    if let Some(idx) = bg_idx {
        ui.painter().set(idx, egui::Shape::rect_filled(row_rect, 2.0, bg));
    }
    theme::mark(ui.ctx(), format!("{prefix}:row:{kl}"), row_rect);
    ui.advance_cursor_after_rect(row_rect);
    removed
}

/// Keyvalues with Russian captions; a value edits in place and is written on Enter or whatever comes next.
fn kv_table(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, e: &Ent, all: bool) {
    let id = u.num.id;
    let rev = u.num.rev;
    if !matches!(&u.card.kv, Some((i, r, _)) if *i == id && *r == rev) {
        u.card.kv = Some((id, rev, e.kv.clone()));
    }
    let row_w = kv_avail_width(ui);
    let cols = kv_cols(row_w);
    let skip = ["classname", "origin", "angles", "id", "hammerid"];
    let recent_copy = u
        .card
        .copied_kv
        .as_ref()
        .filter(|(_, t)| t.elapsed() < std::time::Duration::from_secs(2))
        .map(|(m, _)| m.clone());
    let mut did_copy: Option<(String, String)> = None;
    let mut remove: Option<String> = None;
    let mut row_idx = 0usize;

    ui.spacing_mut().item_spacing.y = 2.0;
    if all {
        let cls = e.class().to_string();
        let tip = format!("classname = {cls}\nИгровой класс объекта. Меняется через настройки карточки");
        kv_row_shell(
            ui,
            &u.icons,
            row_w,
            cols,
            row_idx,
            "card:kv",
            "classname",
            true,
            Some(cls.as_str()),
            "",
            recent_copy.as_deref(),
            &mut did_copy,
            |ui, val_w, _| kv_readonly_value(ui, val_w, &cls, false, &tip),
        );
        row_idx += 1;
    }

    let has_other = u.card.kv.as_ref().is_some_and(|(_, _, rows)| rows.iter().any(|(k, _)| !skip.contains(&k.to_ascii_lowercase().as_str())));
    if !has_other {
        ui.label(theme::faint("других ключей нет"));
    } else if let Some((_, _, rows)) = u.card.kv.as_ref() {
        for (k, v) in rows {
            let kl = k.to_ascii_lowercase();
            if skip.contains(&kl.as_str()) {
                continue;
            }
            let key = k.clone();
            let was = v.clone();
            let val_tip = if v.is_empty() {
                format!("{k}: пусто")
            } else {
                format!("{k} = {v}")
            };
            let del_tip = format!("Убрать ключ {k}");
            let removed = kv_row_shell(
                ui,
                &u.icons,
                row_w,
                cols,
                row_idx,
                "card:kv",
                k,
                false,
                Some(v.as_str()),
                &del_tip,
                recent_copy.as_deref(),
                &mut did_copy,
                |ui, val_w, _| {
                    let te_w = (val_w - 8.0).max(40.0);
                    let typed = super::typing::text(
                        ui,
                        super::typing::Owner::Ent(id),
                        egui::Id::new(("kv", id, k.as_str())),
                        v,
                        |t| t.desired_width(te_w).font(egui::TextStyle::Small),
                        move |t| (t != was).then(|| set_for(id, &[(key.as_str(), t.to_string())])),
                    );
                    typed.resp.on_hover_text(val_tip)
                },
            );
            if removed {
                remove = Some(k.clone());
            }
            row_idx += 1;
        }
    }
    if let Some((mark, text)) = did_copy {
        if crate::mapclip::put_system(&text).is_ok() {
            u.card.copied_kv = Some((mark, std::time::Instant::now()));
        }
    }
    if all {
        ui.add_space(2.0);
        new_key_row(ui, u, actions);
    }
    if let Some(k) = remove {
        let mut kv = serde_json::Map::new();
        kv.insert(k, serde_json::Value::Null);
        actions.push(Action::Set { ids: None, model: None, skin: None, class: None, kv: Some(kv) });
    }
}

/// A new key for everything selected: name, value, Enter.
fn new_key_row(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions) {
    let row_w = kv_avail_width(ui);
    let (key_w, val_w, btn, gap) = new_key_cols(row_w);
    let start = ui.cursor().min;
    let row_h = 22.0_f32;
    let parent_clip = ui.clip_rect();

    let row_max_rect = Rect::from_min_size(start, vec2(row_w, row_h));
    let mut row_ui = kv_clipped_child(
        ui,
        "kv_new_key_row",
        row_max_rect,
        egui::Layout::top_down(egui::Align::LEFT),
        parent_clip,
    );
    let row_clip = row_ui.clip_rect();

    let key_rect = Rect::from_min_size(start, vec2(key_w, row_h));
    let mut key_ui = kv_clipped_child(
        &mut row_ui,
        "key",
        key_rect,
        egui::Layout::left_to_right(egui::Align::Center),
        row_clip,
    );
    key_ui.set_min_width(key_w);
    key_ui.set_max_width(key_w);
    let rk = key_ui.add(
        egui::TextEdit::singleline(&mut u.card.new_key)
            .hint_text("новый ключ")
            .desired_width((key_w - 8.0).max(40.0))
            .font(egui::TextStyle::Small),
    );
    theme::mark(key_ui.ctx(), "card:kv:new_key", rk.rect);
    let key_h = key_ui.min_rect().height();

    let val_x = start.x + key_w + gap;
    let val_rect = Rect::from_min_size(egui::pos2(val_x, start.y), vec2(val_w, row_h));
    let mut val_ui = kv_clipped_child(
        &mut row_ui,
        "val",
        val_rect,
        egui::Layout::left_to_right(egui::Align::Center),
        row_clip,
    );
    val_ui.set_min_width(val_w);
    val_ui.set_max_width(val_w);
    let r = val_ui.add(
        egui::TextEdit::singleline(&mut u.card.new_val)
            .hint_text("значение")
            .desired_width((val_w - 8.0).max(40.0))
            .font(egui::TextStyle::Small),
    );
    theme::mark(val_ui.ctx(), "card:kv:new_val", r.rect);
    let val_h = val_ui.min_rect().height();

    let add_x = val_x + val_w + gap;
    let add_rect = Rect::from_min_size(egui::pos2(add_x, start.y), vec2(btn, row_h));
    let mut add_ui = kv_clipped_child(
        &mut row_ui,
        "add",
        add_rect,
        egui::Layout::left_to_right(egui::Align::Center),
        row_clip,
    );
    add_ui.set_min_width(btn);
    add_ui.set_max_width(btn);
    let k = u.card.new_key.trim().to_string();
    let is_class = k.eq_ignore_ascii_case("classname");
    let allowed = !k.is_empty() && !k.eq_ignore_ascii_case("id") && !is_class;
    let tip = if is_class { "Класс меняется через настройки карточки" } else { "Добавить ключ (Enter)" };
    let add_r = theme::icon_button_sized(&mut add_ui, &u.icons, Icon::Place, tip, false, allowed, btn);
    theme::mark(add_ui.ctx(), "card:kv:new_add", add_r.rect);
    let add_h = add_ui.min_rect().height();

    let go = add_r.clicked()
        || (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
    if go && allowed {
        set_kv(actions, &[(k.as_str(), u.card.new_val.clone())]);
        u.card.new_key.clear();
        u.card.new_val.clear();
    }

    let actual_h = key_h.max(val_h).max(add_h).max(row_h);
    ui.advance_cursor_after_rect(Rect::from_min_size(start, vec2(row_w, actual_h)));
}

/// One key set on all of `ids`: the things the rows were read from, even if the selection moved on meanwhile.
fn set_many(ids: Vec<u64>, k: &str, v: &str) -> Action {
    let mut kv = serde_json::Map::new();
    kv.insert(k.to_string(), serde_json::Value::String(v.to_string()));
    Action::Set { ids: Some(ids), model: None, skin: None, class: None, kv: Some(kv) }
}

/// Keys of several selected things side by side; a value typed here goes to all of them.
fn multi_keys(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, ed: &editor::Editor, sel: &Selection) {
    let rev = ed.revision;
    let ids: Vec<u64> = sel.ids.iter().copied().collect();
    if !matches!(&u.card.multi_kv, Some((r, i, _)) if *r == rev && *i == ids) {
        let mut seen: std::collections::BTreeMap<String, (Option<String>, usize, bool)> = Default::default();
        let ents: Vec<&Ent> = sel.ids.iter().filter_map(|id| ed.doc.get(*id)).collect();
        for e in &ents {
            for (k, v) in &e.kv {
                let kl = k.to_ascii_lowercase();
                if ["id", "origin", "angles", "hammerid"].contains(&kl.as_str()) {
                    continue;
                }
                let ent = seen.entry(kl).or_insert((Some(v.clone()), 0, true));
                ent.1 += 1;
                if ent.0.as_deref() != Some(v.as_str()) {
                    ent.2 = false;
                }
            }
        }
        let mut rows: Vec<(String, Option<String>, usize)> = seen.into_iter().map(|(k, (v, n, same))| (k, if same && n == ents.len() { v } else { None }, n)).collect();
        if let Some(pos) = rows.iter().position(|(k, _, _)| k == "classname") {
            let cls_row = rows.remove(pos);
            rows.insert(0, cls_row);
        }
        u.card.multi_kv = Some((rev, ids.clone(), rows));
    }
    let total = sel.ids.len();
    let row_w = kv_avail_width(ui);
    let cols = kv_cols(row_w);
    let recent_copy = u
        .card
        .copied_kv
        .as_ref()
        .filter(|(_, t)| t.elapsed() < std::time::Duration::from_secs(2))
        .map(|(m, _)| m.clone());
    let mut did_copy: Option<(String, String)> = None;
    let mut remove: Option<String> = None;

    ui.spacing_mut().item_spacing.y = 2.0;
    if let Some((_, _, rows)) = u.card.multi_kv.as_ref() {
        for (row_idx, (k, v, n)) in rows.iter().enumerate() {
            let is_class = k == "classname";
            let hint = match v {
                Some(_) => String::new(),
                None if *n < total => format!("есть у {n} из {total}"),
                None => "разные".to_string(),
            };
            let val_tip = match v {
                Some(s) if !s.is_empty() => {
                    if is_class {
                        format!("classname = {s}\nИгровой класс объекта. Меняется через настройки карточки")
                    } else {
                        format!("{k} = {s}")
                    }
                }
                Some(_) => format!("{k}: пусто"),
                None => {
                    if is_class {
                        "classname: у выбранных объектов разные классы".to_string()
                    } else {
                        format!("{k}: {hint}")
                    }
                }
            };
            let del_tip = format!("Убрать {k} у всех выбранных");
            let removed = if is_class {
                let shown = v.as_deref().unwrap_or(&hint);
                kv_row_shell(
                    ui,
                    &u.icons,
                    row_w,
                    cols,
                    row_idx,
                    "card:multi_kv",
                    k,
                    true,
                    v.as_deref(),
                    &del_tip,
                    recent_copy.as_deref(),
                    &mut did_copy,
                    |ui, val_w, _| kv_readonly_value(ui, val_w, shown, v.is_none(), &val_tip),
                )
            } else {
                let (key, was, all) = (k.clone(), v.clone().unwrap_or_default(), ids.clone());
                let owner = super::typing::Owner::Ent(ids.first().copied().unwrap_or_default());
                kv_row_shell(
                    ui,
                    &u.icons,
                    row_w,
                    cols,
                    row_idx,
                    "card:multi_kv",
                    k,
                    false,
                    v.as_deref(),
                    &del_tip,
                    recent_copy.as_deref(),
                    &mut did_copy,
                    |ui, val_w, _| {
                        let te_w = (val_w - 8.0).max(40.0);
                        let typed = super::typing::text(
                            ui,
                            owner,
                            egui::Id::new(("multi_kv", k.as_str())),
                            &was.clone(),
                            |t| t.hint_text(hint).desired_width(te_w).font(egui::TextStyle::Small),
                            move |t| (t != was).then(|| set_many(all, &key, t)),
                        );
                        typed.resp.on_hover_text(val_tip)
                    },
                )
            };
            if removed {
                remove = Some(k.clone());
            }
        }
    }
    if let Some((mark, text)) = did_copy {
        if crate::mapclip::put_system(&text).is_ok() {
            u.card.copied_kv = Some((mark, std::time::Instant::now()));
        }
    }
    ui.add_space(2.0);
    new_key_row(ui, u, actions);
    if let Some(k) = remove {
        let mut kv = serde_json::Map::new();
        kv.insert(k, serde_json::Value::Null);
        actions.push(Action::Set { ids: Some(ids), model: None, skin: None, class: None, kv: Some(kv) });
    }
}

/// Exact numbers for a selection of several: shift, turn and size by.
fn multi_numbers(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions) {
    egui::Grid::new("multi_num").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
        ui.label(theme::dim("Сдвинуть на"));
        ui.horizontal(|ui| {
            for k in 0..3 {
                ui.add(egui::DragValue::new(&mut u.card.nudge[k]).speed(1.0).prefix(["x ", "y ", "z "][k]));
            }
            if ui.button("Сдвинуть").clicked() && u.card.nudge != [0.0; 3] {
                actions.push(Action::Move { ids: None, delta: Some(u.card.nudge), to: None });
            }
        });
        ui.end_row();
        ui.label(theme::dim("Повернуть на"));
        ui.horizontal(|ui| {
            ui.add(egui::DragValue::new(&mut u.card.turn).speed(1.0).suffix("°"));
            if ui.button("Повернуть каждую").on_hover_text("Вокруг своей оси, по вертикали").clicked() && u.card.turn != 0.0 {
                actions.push(Action::Rotate { ids: None, delta: Some([0.0, u.card.turn, 0.0]), to: None });
            }
        });
        ui.end_row();
        ui.label(theme::dim("Размер"));
        ui.horizontal(|ui| {
            if u.card.size <= 0.0 {
                u.card.size = 1.0;
            }
            ui.add(egui::DragValue::new(&mut u.card.size).speed(0.01).range(0.05..=20.0));
            if ui.button("Задать всем").clicked() {
                actions.push(Action::Scale { ids: None, scale: u.card.size });
            }
        });
        ui.end_row();
    });
}

fn multi(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, ed: &editor::Editor, c: &CardCtx) {
    let sel = c.sel;
    let brushes = c.brush.map_or(0, |b| b.count);
    let total = sel.ids.len() + brushes;
    let mut by: std::collections::BTreeMap<String, (usize, Icon, Color32)> = Default::default();
    for id in &sel.ids {
        if let Some(e) = ed.doc.get(*id) {
            let k = names::class_ru(e.class());
            let icon = names::icon_of(e.class(), e.get("model").is_some());
            let ent = by.entry(k).or_insert((0, icon, super::browser::ent_tint(e)));
            ent.0 += 1;
        }
    }
    if brushes > 0 {
        by.insert("Блоки".into(), (brushes, Icon::KindBlock, theme::ACCENT));
    }
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(56.0, 56.0), Sense::hover());
        ui.painter().rect_filled(r, theme::RADIUS, SURFACE);
        ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, total.to_string(), egui::FontId::proportional(20.0), ACCENT);
        ui.vertical(|ui| {
            ui.label(egui::RichText::new(format!("Выбрано: {total}")).size(16.0).strong());
        });
    });
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        for (k, (n, icon, _)) in &by {
            let _ = theme::chip(ui, &u.icons, Some(*icon), k, Some(*n), false);
        }
    });
    ui.add_space(4.0);
    toolbar(ui, u, actions, c);
    crate::repeat::card_ui(ui, &u.icons, actions);
    more_block(ui, u, actions, c, None);
    egui::CollapsingHeader::new("Числа для всех").default_open(false).show(ui, |ui| multi_numbers(ui, u, actions));
    let hdr = egui::CollapsingHeader::new("Ключи выбранных").default_open(false).show(ui, |ui| multi_keys(ui, u, actions, ed, sel));
    theme::mark(ui.ctx(), "card:multi:keys", hdr.header_response.rect);
    let _ = (TEXT, ACCENT_BG);
}

#[cfg(test)]
mod tests {
    use bevy::prelude::World;

    #[test]
    fn material_pictures_are_read_again_for_the_next_map() {
        let mut w = World::new();
        let mut u = crate::ui::UiState::new();
        u.card.mat_pics.insert("custom/wall".into(), None);
        u.card.mat_brush.insert("custom/wall".into(), true);
        w.insert_resource(u);
        crate::ui::map_replaced(&mut w);
        let u = w.resource::<crate::ui::UiState>();
        // the next project's «custom/wall» may be another picture made for models
        assert!(u.card.mat_pics.is_empty() && u.card.mat_brush.is_empty() && u.card.sprites.is_empty());
    }

    #[test]
    fn kv_columns_give_majority_to_value_and_keep_actions_inside_narrow_panel() {
        for total_w in [200.0_f32, 236.0, 260.0, 308.0, 420.0] {
            let c = super::kv_cols(total_w);
            let sum = c.key_w + c.gap + c.val_w + c.gap + c.actions_w;
            assert!((sum - total_w).abs() < 0.01, "total_w={total_w} sum={sum}");
            assert!(c.val_w > c.key_w, "value must outweigh key at {total_w}: key={} val={}", c.key_w, c.val_w);
            assert!(c.val_w >= 88.0, "value must stay usable at narrow {total_w}: val={}", c.val_w);
            assert!(c.actions_w >= c.btn * 2.0, "both copy and remove fit at {total_w}");

            let (nk, nv, btn, gap) = super::new_key_cols(total_w);
            let nsum = nk + gap + nv + gap + btn;
            assert!((nsum - total_w).abs() < 0.01, "new_key sum={nsum} vs {total_w}");
            assert!(nv > nk, "new_val must outweigh new_key at {total_w}");
        }
    }
}