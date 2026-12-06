//! The «Растения» brush card: ready-made sets and the owner's own as tiles, density in three steps, the
//! brush's models as pictures with their catalogue names, and a live count of what the stroke did and how
//! full the map is of static models. In «Простой» the fine numbers sit behind «Тонко…».

use std::collections::HashMap;

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use super::{prop, theme};
use super::{Tool, UiState};
use crate::actions::{Action, Actions};
use crate::catalog::Catalog;
use crate::foliage::{Density, StrokeTally, reason_words, static_limit};
use crate::populate::{AreaKind, Layout, Row, recipe, recipes};

fn kb(t: &str) -> egui::RichText {
    egui::RichText::new(t).size(12.0).color(theme::TEXT_DIM)
}

fn set_tile(label: &str, on: bool, w: f32) -> egui::Button<'static> {
    let text = egui::RichText::new(label.to_string()).size(13.0).color(if on { theme::ACCENT } else { theme::TEXT });
    egui::Button::new(text)
        .min_size(egui::vec2(w, 44.0))
        .fill(if on { theme::ACCENT_BG } else { theme::SURFACE })
        .stroke(egui::Stroke::new(1.0, if on { theme::ACCENT } else { theme::LINE }))
}

/// A set tile of exactly w across, its name wrapping inside.
fn add_tile(ui: &mut egui::Ui, enabled: bool, b: egui::Button<'static>, w: f32) -> egui::Response {
    ui.add_enabled_ui(enabled, |ui| ui.add_sized([w, 44.0], b.wrap())).inner
}

pub fn options(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, mut cat: Option<&mut Catalog>, tex: &HashMap<String, egui::TextureId>) {
    let top = ui.cursor().top();
    let kits_all: Vec<(String, Vec<String>)> = cat.as_ref().map(|c| c.kits.iter().map(|(k, v)| (k.clone(), v.clone())).collect()).unwrap_or_default();
    if populate(ui, u, actions, &kits_all) {
        return;
    }
    prop::title(ui, "Кисть «Растения»");
    prop::buttons(ui, |ui| {
        let r = ui.button("Заселить область…").on_hover_text("Расставить растения по правилам на целой области: лес с опушкой, луг, берег…");
        theme::mark(ui.ctx(), "foliage:populate", r.rect);
        if r.clicked() {
            u.populate = Some(PopUi::new());
        }
    });
    let presets = u.foliage_presets.clone();
    // the owner's name, else the catalogue's Russian noun; the file name only while the catalogue has neither
    let name_of = |cat: &Option<&mut Catalog>, m: &str| {
        cat.as_ref()
            .and_then(|c| c.own_name(m).or_else(|| c.tags.get(m).map(|a| a.noun.clone()).filter(|n| !n.is_empty())))
            .unwrap_or_else(|| crate::names::short(m))
    };
    let kits: Vec<(String, Vec<String>)> = cat.as_ref().map(|c| c.kits.iter().map(|(k, v)| (k.clone(), v.clone())).collect()).unwrap_or_default();
    prop::section(ui, "Что сажать");
    // a grey tile says why and offers the catalogue, where any model can go into the brush with a click
    let empty: Vec<&crate::foliage::Preset> = presets.iter().filter(|p| p.models.is_empty()).collect();
    if let Some(first) = empty.first() {
        let names = empty.iter().map(|p| format!("«{}»", p.label)).collect::<Vec<_>>().join(", ");
        let why = match cat.as_ref() {
            Some(c) if !c.ready() => "каталог моделей ещё собирается, наборы заполнятся сами".to_string(),
            Some(c) if c.items.is_empty() => "редактор не нашёл ни одной модели игры: проверьте папку Garry's Mod в настройках".to_string(),
            _ => "подходящих моделей нет ни на карте, ни в каталоге, ни среди стандартных моделей игры; модель из каталога можно взять в кисть, нажав на её плитку".to_string(),
        };
        let verb = if empty.len() == 1 { "пуст" } else { "пусты" };
        prop::warn_plain(ui, format!("{names} {verb}: {why}."));
        let r = ui.small_button("Выбрать в каталоге");
        theme::mark(ui.ctx(), "foliage:find", r.rect);
        if r.clicked() {
            u.browser.source = super::browser::Source::Catalog;
            u.browser.search.clear();
            u.browser.quick.clear();
            u.browser.filter.on.clear();
            u.browser.filter.on.insert(first.kind.to_string());
            u.browser.focus_search = true;
        }
    }
    // the sets, the owner's kits and «+ свой набор» as one even grid of equal tiles
    enum Set {
        Preset(usize),
        Own(usize),
        New,
    }
    let mut tiles: Vec<Set> = (0..presets.len()).map(Set::Preset).collect();
    tiles.extend((0..kits.len()).map(Set::Own));
    if u.foliage_kit_name.is_none() {
        tiles.push(Set::New);
    }
    let room = ui.available_width();
    let cols = prop::kind_cols(room, 96.0, tiles.len());
    let w = ((room - (cols - 1) as f32 * prop::GAP) / cols as f32).floor();
    let mut first = 0;
    for len in prop::rows(tiles.len(), cols) {
        let line = &tiles[first..first + len];
        first += len;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = prop::GAP;
            for t in line {
                match *t {
                    Set::Preset(i) => {
                        let p = &presets[i];
                        let on = u.foliage.preset == Some(p.key);
                        let empty = p.models.is_empty();
                        let tip = if empty {
                            format!("{}\nПодходящих моделей не нашлось — причина над плитками", p.hint)
                        } else {
                            format!("{}\nМодели {}: {}", p.hint, p.from, p.models.iter().map(|m| name_of(&cat, m)).collect::<Vec<_>>().join(", "))
                        };
                        let r = add_tile(ui, !empty, set_tile(p.label, on, w), w).on_hover_text(&tip).on_disabled_hover_text(&tip);
                        theme::mark(ui.ctx(), format!("foliage:preset:{}", p.key), r.rect);
                        if r.clicked() {
                            u.foliage.apply(p);
                        }
                    }
                    // the owner's own sets are the catalogue's kits, so they are the same lists as in «Мои наборы»
                    Set::Own(k) => {
                        let (name, list) = &kits[k];
                        let on = u.foliage.own.as_deref() == Some(name.as_str());
                        let r = ui
                            .scope(|ui| add_tile(ui, !list.is_empty(), set_tile(&crate::names::capital(name), on, w), w)).inner
                            .on_hover_text(format!("Мой набор\n{}\n{}", list.iter().map(|m| name_of(&cat, m)).collect::<Vec<_>>().join(", "), crate::cmds::fill("{mouse:right} — удалить")));
                        theme::mark(ui.ctx(), format!("foliage:own:{k}"), r.rect);
                        if r.clicked() {
                            u.foliage.models = list.clone();
                            u.foliage.preset = None;
                            u.foliage.own = Some(name.clone());
                        }
                        r.context_menu(|ui| {
                            if ui.button("Удалить набор").clicked() {
                                actions.push(Action::Kit { name: Some(name.clone()), add: None, remove: None, delete: true });
                                if on {
                                    u.foliage.own = None;
                                }
                                ui.close();
                            }
                        });
                    }
                    Set::New => {
                        let r = ui
                            .scope(|ui| add_tile(ui, !u.foliage.models.is_empty(), set_tile("+ свой набор", false, w), w)).inner
                            .on_hover_text("Запомнить модели кисти плиткой")
                            .on_disabled_hover_text(crate::cmds::fill("Сначала выберите модели: набор, плитку в каталоге или Alt + {mouse:left} по дереву на карте"));
                        theme::mark(ui.ctx(), "foliage:own_new", r.rect);
                        if r.clicked() {
                            u.foliage_kit_name = Some(String::new());
                        }
                    }
                }
            }
        });
    }
    if let Some(p) = presets.iter().find(|p| u.foliage.preset == Some(p.key) && !p.models.is_empty()) {
        prop::note_plain(ui, format!("«{}»: модели {}", p.label, p.from));
    }
    let shop = crate::foliage::workshop_count(cat.as_deref(), &u.foliage.models);
    if shop > 0 {
        let r = ui.label(egui::RichText::new(format!("в наборе есть модели из мастерской ({shop})")).color(theme::WARN)).on_hover_text("У игроков без той же подписки на их месте будут ошибки");
        theme::mark(ui.ctx(), "foliage:workshop", r.rect);
    }
    if u.foliage.models.is_empty() {
        let r = prop::warn(ui, "Выберите набор выше, нажмите на модель в каталоге ниже или Alt + {mouse:left} по дереву на карте");
        theme::mark(ui.ctx(), "foliage:pick_hint", r.rect);
    }
    // the card scrolls in a short box: it grows to show at least the tiles and the lines under them
    let need = ui.cursor().top() - top + 16.0;
    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("foliage_card_need"), need));
    if let Some(mut name) = u.foliage_kit_name.take() {
        let mut keep = true;
        ui.horizontal(|ui| {
            let r = ui.add(egui::TextEdit::singleline(&mut name).hint_text("название набора").desired_width(170.0));
            theme::mark(ui.ctx(), "foliage:own_name", r.rect);
            if !r.has_focus() && name.is_empty() {
                r.request_focus();
            }
            let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            let ok = ui.add_enabled(!name.trim().is_empty(), egui::Button::new("Сохранить"));
            theme::mark(ui.ctx(), "foliage:own_save", ok.rect);
            if (ok.clicked() || enter) && !name.trim().is_empty() {
                let n = name.trim().to_string();
                actions.push(Action::Kit { name: Some(n.clone()), add: Some(u.foliage.models.clone()), remove: None, delete: false });
                u.foliage.own = Some(n);
                u.foliage.preset = None;
                keep = false;
            }
            if ui.button("Отмена").clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                keep = false;
            }
        });
        if keep {
            u.foliage_kit_name = Some(name);
        }
    }
    if !u.foliage.models.is_empty() {
        prop::section(ui, "В кисти");
        let mut drop = None;
        let mut want = Vec::new();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(prop::GAP, prop::GAP);
            for (k, m) in u.foliage.models.iter().enumerate() {
                let name = name_of(&cat, m);
                let text = egui::RichText::new(&name).size(12.0);
                let b = match tex.get(m) {
                    Some(t) => egui::Button::image_and_text(egui::Image::new((*t, egui::vec2(36.0, 36.0))), text),
                    None => {
                        want.push(m.clone());
                        egui::Button::new(text).min_size(egui::vec2(0.0, 40.0))
                    }
                };
                let r = ui.add(b.fill(theme::PANEL)).on_hover_text(format!("{name}\n{m}\nнажмите — убрать из кисти"));
                theme::mark(ui.ctx(), format!("foliage:model:{k}"), r.rect);
                if r.clicked() {
                    drop = Some(k);
                }
            }
        });
        if let Some(c) = cat.as_deref_mut() {
            for m in want {
                c.thumb(&m);
            }
        }
        if let Some(k) = drop {
            u.foliage.models.remove(k);
            u.foliage.preset = None;
            u.foliage.own = None;
        }
    }
    prop::section(ui, "Кисть");
    prop::row(ui, "Густота", "", |ui| {
        let cells: Vec<prop::Cell> = Density::ALL.iter().enumerate().map(|(k, d)| prop::Cell::new(d.label(), format!("foliage:density:{k}"))).collect();
        if let Some(k) = prop::choice(ui, "foliage_density", &cells, Density::ALL.iter().position(|d| u.foliage.level == Some(*d))) {
            u.foliage.set_level(Density::ALL[k], &presets);
        }
    });
    prop::row(ui, "Размер", "{mouse:wheel} над картой", |ui| {
        prop::field(ui, "foliage:radius", &mut u.foliage.radius, 16.0..=4096.0, 4.0, prop::Unit::Units, true);
    });
    let fine = |ui: &mut egui::Ui, u: &mut UiState| {
        prop::row(ui, "Плотность", "Штук на квадрат 100×100 единиц (около 1,9 × 1,9 м)", |ui| {
            let r = prop::field(ui, "foliage:density_value", &mut u.foliage.density, 0.005..=20.0, 0.005, prop::Unit::Plain("", 3), false);
            if r.changed() {
                u.foliage.level = None;
            }
        });
        prop::row(ui, "Не ближе", "Ни к своим, ни к тому, что уже стоит", |ui| {
            prop::field(ui, "foliage:spacing", &mut u.foliage.spacing, 0.0..=1024.0, 1.0, prop::Unit::Units, true);
        });
        prop::row(ui, "Величина", "Во сколько раз меньше или больше модели: от — до", |ui| {
            let [a, b] = &mut u.foliage.scale;
            prop::pair(ui, ["foliage:scale_min", "foliage:scale_max"], [a, b], 0.1..=10.0, 0.01, 2, ["меньше всего", "больше всего"]);
        });
    };
    if u.simple {
        let r = egui::CollapsingHeader::new(theme::dim("Тонко…")).id_salt("foliage_fine").default_open(false).show(ui, |ui| fine(ui, u));
        theme::mark(ui.ctx(), "foliage:fine", r.header_response.rect);
    } else {
        fine(ui, u);
    }
    prop::check(ui, "Наклон", "Растение встаёт поперёк склона, а не прямо вверх", "foliage:lean", &mut u.foliage.lean, "по склону");
    prop::check(ui, "Shift стирает", "Иначе Shift убирает только модели этой кисти", "foliage:erase_any", &mut u.foliage.erase_any, "любые вещи");
    let (t, have) = (&u.foliage_live.0, u.foliage_live.1);
    let limit = static_limit();
    let share = have as f32 / limit as f32;
    if t.placed > 0 || t.removed > 0 {
        prop::note(ui, stroke_words(t));
    }
    if let Some(w) = &t.refused {
        prop::warn(ui, w.as_str());
    }
    let line = format!("Моделей на карте: {} из {} ({:.0}%)", crate::names::num(have as f64, 0), crate::names::num(limit as f64, 0), share * 100.0);
    prop::footnote(ui, "foliage:budget", &line, share > 0.9, "Сколько неподвижных моделей уже стоит на карте и сколько игра выдержит. Ближе к пределу карта может не собраться или тормозить.");
}

/// «Заселить» while it is open in the card.
#[derive(Clone, Debug)]
pub struct PopUi {
    pub area: AreaKind,
    /// Source x0, y0, x1, y1 of the dragged rectangle.
    pub rect: Option<[f32; 4]>,
    /// Source x, y corners of an outline clicked by points.
    pub poly: Option<Vec<[f32; 2]>>,
    /// Ground points of a drag in progress.
    pub drag: Option<(Vec3, Vec3)>,
    pub recipe: String,
    /// The rows of «свой рецепт».
    pub rows: Vec<Row>,
    pub density: f32,
    pub seed: u64,
    /// What was last asked to be planned, so a change plans again.
    pub asked: Option<String>,
    /// «Применить» was pressed; then the map revision it left, so the card plans again once the map changes.
    pub applying: bool,
    pub applied_rev: Option<u64>,
}

impl PopUi {
    fn new() -> Self {
        PopUi { area: AreaKind::Rect, rect: None, poly: None, drag: None, recipe: "forest_edge".into(), rows: Vec::new(), density: 1.0, seed: 1, asked: None, applying: false, applied_rev: None }
    }
    fn rows(&self) -> Vec<Row> {
        if self.recipe == "own" { self.rows.clone() } else { recipe(&self.recipe).map(|r| r.rows).unwrap_or_default() }
    }
    fn ready(&self) -> bool {
        match self.area {
            AreaKind::Rect => self.rect.is_some(),
            AreaKind::Outline => self.poly.as_ref().is_some_and(|p| p.len() >= 3),
            _ => true,
        }
    }
}

fn set_name(key: &str, presets: &[crate::foliage::Preset]) -> String {
    match key.strip_prefix("kit:") {
        Some(k) => crate::names::capital(k),
        None => presets.iter().find(|p| p.key == key).map(|p| p.label.to_string()).unwrap_or_else(|| key.to_string()),
    }
}

fn row_color(i: usize) -> egui::Color32 {
    let c = crate::populate::ROW_COLORS[i % crate::populate::ROW_COLORS.len()];
    egui::Color32::from_rgb((c[0] * 255.0) as u8, (c[1] * 255.0) as u8, (c[2] * 255.0) as u8)
}

/// The row's colour as on the map dots (the UI font has no round bullet).
fn dot(ui: &mut egui::Ui, i: usize) {
    let (r, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
    ui.painter().circle_filled(r.center(), 4.5, row_color(i));
}

fn chip(ui: &mut egui::Ui, on: &mut bool, label: &str, mark: String) {
    let r = ui.selectable_label(*on, label);
    theme::mark(ui.ctx(), mark, r.rect);
    if r.clicked() {
        *on = !*on;
    }
}

fn opt_chip(ui: &mut egui::Ui, v: &mut Option<f32>, label: &str, unit: &str, def: f32, range: std::ops::RangeInclusive<f32>, mark: String) {
    let mut on = v.is_some();
    chip(ui, &mut on, label, mark.clone());
    if on {
        let x = v.get_or_insert(def);
        let r = ui.add(egui::DragValue::new(x).range(range).speed(0.5).suffix(unit));
        theme::mark(ui.ctx(), format!("{mark}:value"), r.rect);
    } else {
        *v = None;
    }
}

/// The «Заселить» part of the card; returns false when it is closed (the brush shows instead).
fn populate(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, kits: &[(String, Vec<String>)]) -> bool {
    let Some(mut p) = u.populate.take() else { return false };
    let presets = u.foliage_presets.clone();
    let v = u.populate_view.clone();
    let mut keep = true;
    theme::section(ui, "Заселить");
    ui.label(theme::dim("Расставит вещи по правилам рецепта. Сначала показывает точки, кладёт только по «Применить»"));
    ui.horizontal(|ui| {
        for (k, a, label) in [("rect", AreaKind::Rect, "Рамкой"), ("outline", AreaKind::Outline, "По точкам"), ("selected", AreaKind::Selected, "Выделенная земля"), ("map", AreaKind::Map, "Вся карта")] {
            let r = ui.selectable_label(p.area == a, label);
            theme::mark(ui.ctx(), format!("populate:area:{k}"), r.rect);
            if r.clicked() {
                p.area = a;
                if a == AreaKind::Outline {
                    actions.push(Action::Shape(crate::shape::ShapeReq { op: "arm".into(), what: Some(crate::shape::What::Plants), ..Default::default() }));
                }
            }
        }
    });
    if p.area == AreaKind::Outline {
        let n = p.poly.as_ref().map_or(0, |v| v.len());
        let r = ui.horizontal_wrapped(|ui| {
            ui.label(if n == 0 { egui::RichText::new(crate::cmds::fill("{mouse:left} по углам на земле, {mouse:left} по первому — замкнуть")).color(theme::ACCENT) } else { theme::dim(format!("контур из {} — ", crate::names::count(n, "точки", "точек", "точек"))) });
            let b = ui.small_button("обвести заново");
            theme::mark(ui.ctx(), "populate:outline:again", b.rect);
            b.clicked()
        });
        if r.inner {
            p.poly = None;
            actions.push(Action::Shape(crate::shape::ShapeReq { op: "arm".into(), what: Some(crate::shape::What::Plants), ..Default::default() }));
        }
    }
    if p.area == AreaKind::Rect {
        let t = match p.rect {
            Some(r) => format!("рамка {} × {} ед. — зажмите {{mouse:left}} и протяните по земле, чтобы задать другую", crate::names::num((r[2] - r[0]).abs() as f64, 0), crate::names::num((r[3] - r[1]).abs() as f64, 0)),
            None => "Зажмите {mouse:left} и протяните рамку по земле".into(),
        };
        let t = crate::cmds::fill(&t);
        ui.label(if p.rect.is_none() { egui::RichText::new(t).color(theme::ACCENT) } else { theme::dim(t) });
    }
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
        for r in recipes() {
            let b = ui.add(set_tile(r.label, p.recipe == r.key, 104.0)).on_hover_text(r.hint);
            theme::mark(ui.ctx(), format!("populate:recipe:{}", r.key), b.rect);
            if b.clicked() {
                p.recipe = r.key.to_string();
            }
        }
        let b = ui.add(set_tile("свой рецепт", p.recipe == "own", 104.0)).on_hover_text("Строки «что · где»: набор и правила");
        theme::mark(ui.ctx(), "populate:recipe:own", b.rect);
        if b.clicked() && p.recipe != "own" {
            // starts from the recipe that was on
            p.rows = p.rows();
            p.recipe = "own".into();
        }
    });
    if p.recipe == "own" {
        let sets: Vec<String> = presets.iter().map(|x| x.key.to_string()).chain(kits.iter().map(|(k, _)| format!("kit:{k}"))).collect();
        let mut drop = None;
        for (i, row) in p.rows.iter_mut().enumerate() {
            egui::Frame::new().fill(theme::SURFACE).corner_radius(theme::RADIUS).inner_margin(egui::Margin::same(4)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    dot(ui, i);
                    let r = egui::ComboBox::from_id_salt(("pop_set", i)).selected_text(set_name(&row.set, &presets)).show_ui(ui, |ui| {
                        for s in &sets {
                            if ui.selectable_label(row.set == *s, set_name(s, &presets)).clicked() {
                                row.set = s.clone();
                                row.models.clear();
                                if let Some(ps) = presets.iter().find(|x| x.key == s.as_str()) {
                                    row.spacing = ps.spacing;
                                    row.scale = ps.scale;
                                    row.lean = ps.lean;
                                }
                            }
                        }
                    });
                    theme::mark(ui.ctx(), format!("populate:row:{i}:set"), r.response.rect);
                    let r = egui::ComboBox::from_id_salt(("pop_layout", i)).selected_text(row.layout.label()).show_ui(ui, |ui| {
                        for l in Layout::ALL {
                            ui.selectable_value(&mut row.layout, l, l.label());
                        }
                    });
                    theme::mark(ui.ctx(), format!("populate:row:{i}:layout"), r.response.rect);
                    let r = ui.add(egui::DragValue::new(&mut row.density).range(0.0005..=2.0).speed(0.001).max_decimals(4)).on_hover_text("штук на квадрат 100×100 единиц");
                    theme::mark(ui.ctx(), format!("populate:row:{i}:density"), r.rect);
                    let r = ui.small_button("×").on_hover_text("Убрать строку");
                    theme::mark(ui.ctx(), format!("populate:row:{i}:remove"), r.rect);
                    if r.clicked() {
                        drop = Some(i);
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                    chip(ui, &mut row.rules.flat, "на ровном", format!("populate:row:{i}:flat"));
                    chip(ui, &mut row.rules.slope, "на склоне", format!("populate:row:{i}:slope"));
                    opt_chip(ui, &mut row.rules.near_water, "у воды до", " м", 5.0, 1.0..=60.0, format!("populate:row:{i}:water"));
                    opt_chip(ui, &mut row.rules.above, "выше", " ед.", 0.0, -8000.0..=8000.0, format!("populate:row:{i}:above"));
                    opt_chip(ui, &mut row.rules.below, "ниже", " ед.", 0.0, -8000.0..=8000.0, format!("populate:row:{i}:below"));
                    opt_chip(ui, &mut row.rules.away, "подальше от построек и троп", " м", 3.0, 0.5..=60.0, format!("populate:row:{i}:away"));
                    chip(ui, &mut row.rules.no_roof, "не под крышей", format!("populate:row:{i}:roof"));
                });
            });
        }
        if let Some(i) = drop {
            p.rows.remove(i);
        }
        let r = ui.button("+ строка");
        theme::mark(ui.ctx(), "populate:row_add", r.rect);
        if r.clicked() {
            let ps = presets.iter().find(|x| x.key == "bushes").or(presets.first());
            p.rows.push(Row {
                set: ps.map(|x| x.key.to_string()).unwrap_or_else(|| "bushes".into()),
                models: Vec::new(),
                density: 0.01,
                spacing: ps.map(|x| x.spacing).unwrap_or(80.0),
                scale: ps.map(|x| x.scale).unwrap_or([0.85, 1.2]),
                lean: ps.is_some_and(|x| x.lean),
                layout: Layout::Loose,
                reach: 6.0 * crate::populate::METRE,
                edge_of: 0,
                rules: Default::default(),
            });
        }
    }
    ui.horizontal(|ui| {
        ui.label(kb("Густота"));
        let r = ui.add(egui::Slider::new(&mut p.density, 0.25..=3.0).show_value(false));
        theme::mark(ui.ctx(), "populate:density", r.rect);
        ui.label(format!("{:.2}×", p.density));
    });
    let rev = v.get("rev").and_then(|x| x.as_u64());
    if p.applying && v.get("applied").is_some_and(|x| !x.is_null()) {
        p.applying = false;
        p.applied_rev = rev;
    }
    if p.applied_rev.is_some() && rev != p.applied_rev {
        // undone or edited since: plan again for what is there now
        p.applied_rev = None;
        p.asked = None;
    }
    // a change of what is asked plans again; the old plan is dropped
    let rows = p.rows();
    if p.ready() && !rows.is_empty() {
        let sig = format!("{:?}{:?}{:?}{}{:?}{}{}", p.area, p.rect, p.poly, p.recipe, rows, p.density, p.seed);
        if p.asked.as_deref() != Some(sig.as_str()) {
            p.asked = Some(sig);
            actions.push(Action::Populate { op: "plan".into(), area: Some(p.area), rect: p.rect, poly: p.poly.clone(), recipe: Some(p.recipe.clone()), rows: Some(rows.clone()), density: Some(p.density), seed: Some(p.seed) });
        }
    }
    let state = v.get("state").and_then(|s| s.as_str()).unwrap_or("idle");
    let fits = v.get("fits").and_then(|f| f.as_bool()).unwrap_or(true);
    match state {
        "laying" => {
            let (d, t) = v.get("laid").and_then(|x| x.as_array()).map(|a| (a[0].as_u64().unwrap_or(0), a[1].as_u64().unwrap_or(1).max(1))).unwrap_or((0, 1));
            let r = ui.add(egui::ProgressBar::new(d as f32 / t as f32).text(format!("кладу… {} из {}", crate::names::thousands(d as usize), crate::names::thousands(t as usize))).desired_width(260.0));
            theme::mark(ui.ctx(), "populate:progress", r.rect);
        }
        "planning" => {
            let f = v.get("progress").and_then(|x| x.as_f64()).unwrap_or(0.0) as f32;
            let r = ui.add(egui::ProgressBar::new(f).text("считаю…").desired_width(260.0));
            theme::mark(ui.ctx(), "populate:progress", r.rect);
        }
        "ready" => {
            let n = v.get("count").and_then(|x| x.as_u64()).unwrap_or(0) as usize;
            let after = v.get("static_after").and_then(|x| x.as_u64()).unwrap_or(0) as usize;
            let limit = v.get("static_limit").and_then(|x| x.as_u64()).unwrap_or(1).max(1) as usize;
            let th = crate::names::thousands;
            let line = format!(
                "+{} {}, статичных моделей станет {} из {} ({:.0} %)",
                th(n),
                crate::names::plural(n, "вещь", "вещи", "вещей"),
                th(after),
                th(limit),
                after as f64 / limit as f64 * 100.0
            );
            let r = ui.label(if fits { egui::RichText::new(line).color(theme::TEXT) } else { egui::RichText::new(line).color(theme::WARN) });
            theme::mark(ui.ctx(), "populate:summary", r.rect);
            if let Some(by) = v.get("by_row").and_then(|x| x.as_array()) {
                ui.horizontal_wrapped(|ui| {
                    for (i, c) in by.iter().enumerate() {
                        let name = rows.get(i).map(|r| set_name(&r.set, &presets)).unwrap_or_default();
                        dot(ui, i);
                        ui.label(egui::RichText::new(format!("{name} {}", crate::names::thousands(c.as_u64().unwrap_or(0) as usize))).size(12.0).color(row_color(i)));
                    }
                });
            }
            if n == 0 {
                ui.colored_label(theme::WARN, "Здесь ничего не подходит под правила рецепта: другая область или рецепт");
            } else if !fits {
                ui.colored_label(theme::WARN, "Не влезает до предела статичных моделей: уменьшите густоту или область");
            }
        }
        _ => {}
    }
    if let Some(w) = v.get("refused").and_then(|x| x.as_str()) {
        ui.colored_label(theme::WARN, w);
    }
    if let Some(n) = v.get("applied").and_then(|x| x.as_u64()) {
        let r = ui.label(theme::dim(format!("Положено: {} {}. Отменить — {}, одним шагом", crate::names::thousands(n as usize), crate::names::plural(n as usize, "вещь", "вещи", "вещей"), crate::cmds::kt(crate::cmds::Cmd::Undo))));
        theme::mark(ui.ctx(), "populate:applied", r.rect);
    }
    ui.horizontal(|ui| {
        let r = ui.add_enabled(state == "ready", egui::Button::new("Другой вариант")).on_hover_text("Те же правила, другая расстановка");
        theme::mark(ui.ctx(), "populate:reseed", r.rect);
        if r.clicked() {
            p.seed = p.seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407) >> 1;
        }
        let ok = state == "ready" && fits && v.get("count").and_then(|x| x.as_u64()).unwrap_or(0) > 0;
        let r = ui.add_enabled(ok, egui::Button::new(egui::RichText::new("Применить").strong()));
        theme::mark(ui.ctx(), "populate:apply", r.rect);
        if r.clicked() {
            actions.push(Action::Populate { op: "apply".into(), area: None, rect: None, poly: None, recipe: None, rows: None, density: None, seed: None });
            // the plan is used up; a new one once the map or the inputs change
            p.applying = true;
        }
        let r = ui.button("Закрыть");
        theme::mark(ui.ctx(), "populate:close", r.rect);
        if r.clicked() {
            keep = false;
        }
    });
    if keep {
        u.populate = Some(p);
    } else {
        actions.push(Action::Populate { op: "cancel".into(), area: None, rect: None, poly: None, recipe: None, rows: None, density: None, seed: None });
    }
    true
}

fn stroke_words(t: &StrokeTally) -> String {
    let mut v = Vec::new();
    if t.placed > 0 {
        v.push(format!("+{}", crate::names::count(t.placed, "вещь", "вещи", "вещей")));
    }
    if t.removed > 0 {
        v.push(format!("−{}", crate::names::count(t.removed, "вещь", "вещи", "вещей")));
    }
    v.join(", ")
}

/// Beside the cursor: «+37 вещей» while a stroke is going on, or why nothing can grow where the brush is.
pub fn cursor_label(mut contexts: EguiContexts, u: Option<Res<UiState>>, buttons: Res<ButtonInput<MouseButton>>) -> Result {
    let Some(u) = u else { return Ok(()) };
    if u.tool != Tool::Foliage || u.over_ui {
        return Ok(());
    }
    let t = &u.foliage_live.0;
    let pressed = buttons.pressed(MouseButton::Left);
    let words = if pressed { stroke_words(t) } else { String::new() };
    let refused = if pressed { t.refused.clone() } else { None };
    let block = u.foliage_block.map(|w| format!("Тут не растёт: {}", reason_words(w)));
    if words.is_empty() && refused.is_none() && block.is_none() {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?.clone();
    let Some(at) = ctx.pointer_hover_pos() else { return Ok(()) };
    let r = egui::Area::new(egui::Id::new("foliage_count")).order(egui::Order::Tooltip).fixed_pos(at + egui::vec2(18.0, 14.0)).constrain_to(theme::view_rect()).interactable(false).show(&ctx, |ui| {
        egui::Frame::new().fill(theme::PANEL).stroke(egui::Stroke::new(1.0, theme::LINE)).corner_radius(theme::RADIUS).inner_margin(egui::Margin::symmetric(6, 3)).show(ui, |ui| {
            if !words.is_empty() {
                ui.add(egui::Label::new(egui::RichText::new(&words).size(13.0).color(theme::TEXT)).extend());
            }
            for w in refused.iter().chain(block.iter()) {
                ui.set_max_width(320.0);
                ui.label(egui::RichText::new(w).size(12.0).color(theme::WARN));
            }
        });
    });
    theme::mark(&ctx, "foliage:count", r.response.rect);
    Ok(())
}
