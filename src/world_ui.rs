//! The «Мир» tab of the right panel: weather presets, where the moon stands, its light, the fog and the sky, with a line
//! on what else of the night the map has. Every control sends an Action::World; the 3D view follows
//! through env::sync as soon as the edit lands.

use bevy_egui::egui::{self, Color32, Pos2, Rect, Sense, Stroke, vec2};
use serde_json::Value;

use crate::actions::{Action, Actions};
use crate::editor::Editor;
use crate::ui::theme::{self, ACCENT, LINE, SURFACE, SURFACE_HI, TEXT, TEXT_DIM, TEXT_FAINT};
use crate::world::{self, AFTER_LIGHT, AT_ONCE, FROM_FILE, GAME_ONLY, PRESETS, WorldReq, WorldUi};
use crate::zones;

/// One Source unit in metres, for the plain distances under the fog sliders.
const METRE: f32 = 0.019;

const MOON_COLOURS: &[(&str, [u8; 3])] = &[
    ("Холодный лунный", [170, 185, 215]),
    ("Серебро", [205, 210, 220]),
    ("Глубокий синий", [110, 130, 190]),
    ("Бледно-зелёный", [160, 190, 165]),
    ("Тёплый", [230, 205, 160]),
    ("Закатный", [230, 140, 90]),
];

const SHADE_COLOURS: &[(&str, [u8; 3])] = &[
    ("Ночная синь", [105, 120, 150]),
    ("Тёмная синь", [40, 46, 62]),
    ("Серая", [150, 155, 165]),
    ("Лиловая", [90, 80, 110]),
    ("Болотная", [70, 85, 70]),
    ("Тёплая", [150, 130, 110]),
];

const FOG_COLOURS: &[(&str, [u8; 3])] = &[
    ("Ночной сизый", [33, 38, 48]),
    ("Почти чёрный", [12, 13, 17]),
    ("Пепельный", [120, 125, 130]),
    ("Молочный", [165, 170, 175]),
    ("Болотный", [50, 60, 45]),
    ("Лиловый", [60, 48, 66]),
];

fn rgb(v: Option<&str>) -> Option<[u8; 3]> {
    let n = world::nums(v);
    (n.len() >= 3).then(|| [n[0].clamp(0.0, 255.0) as u8, n[1].clamp(0.0, 255.0) as u8, n[2].clamp(0.0, 255.0) as u8])
}

fn c32(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

fn key<'a>(p: &'a Value, k: &str) -> Option<&'a str> {
    p.get("keys")?.as_object()?.iter().find(|(a, _)| a.eq_ignore_ascii_case(k)).and_then(|(_, v)| v.as_str())
}

fn num(p: &Value, k: &str, d: f32) -> f32 {
    key(p, k).and_then(|v| v.trim().parse().ok()).unwrap_or(d)
}

fn set(part: &str, kv: &[(&str, String)], stroke: Option<u64>) -> WorldReq {
    WorldReq { op: "set".into(), part: Some(part.into()), keys: Some(kv.iter().map(|(k, v)| (k.to_string(), v.clone())).collect()), stroke, ..Default::default() }
}

/// A row of colour swatches and the free colour button; the picked colour, if any.
fn swatches(ui: &mut egui::Ui, id: &str, list: &[(&str, [u8; 3])], cur: [u8; 3]) -> (Option<[u8; 3]>, bool) {
    let mut out = None;
    let mut dragging = false;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 5.0;
        for (i, (name, c)) in list.iter().enumerate() {
            let (r, resp) = ui.allocate_exact_size(vec2(30.0, 26.0), Sense::click());
            let on = *c == cur;
            ui.painter().rect_filled(r, 5, c32(*c));
            ui.painter().rect_stroke(r, 5, Stroke::new(if on { 2.5 } else { 1.0 }, if on { ACCENT } else if resp.hovered() { TEXT } else { LINE }), egui::StrokeKind::Outside);
            theme::mark(ui.ctx(), format!("world:{id}:{i}"), r);
            if resp.on_hover_text(*name).clicked() {
                out = Some(*c);
            }
        }
        let mut free = cur;
        let r = egui::color_picker::color_edit_button_srgb(ui, &mut free).on_hover_text("Свой цвет");
        theme::mark(ui.ctx(), format!("world:{id}:own"), r.rect);
        if free != cur {
            out = Some(free);
            dragging = true;
        }
    });
    (out, dragging)
}

/// A slider without numbers: words at both ends say which way is which.
fn slider(ui: &mut egui::Ui, id: &str, title: &str, v: &mut f32, range: std::ops::RangeInclusive<f32>, left: &str, right: &str, log: bool) -> egui::Response {
    ui.label(egui::RichText::new(title).color(TEXT_DIM));
    let r = ui
        .horizontal(|ui| {
            ui.label(theme::faint(left));
            ui.spacing_mut().slider_width = 220.0;
            let r = ui.add(egui::Slider::new(v, range).show_value(false).logarithmic(log));
            ui.label(theme::faint(right));
            r
        })
        .inner;
    theme::mark(ui.ctx(), format!("world:{id}"), r.rect);
    r
}

fn note(ui: &mut egui::Ui, text: &str) {
    let c = if text == AFTER_LIGHT { theme::WARN } else { TEXT_FAINT };
    ui.label(egui::RichText::new(text).size(11.5).color(c));
}

fn compass(bearing: f32) -> &'static str {
    const N: [&str; 8] = ["с востока", "с северо-востока", "с севера", "с северо-запада", "с запада", "с юго-запада", "с юга", "с юго-востока"];
    N[((bearing.rem_euclid(360.0) + 22.5) / 45.0) as usize % 8]
}

fn height_words(h: f32) -> &'static str {
    match h {
        h if h < 12.0 => "у самого края земли, длинные тени",
        h if h < 30.0 => "низко, тени длинные",
        h if h < 55.0 => "на средней высоте",
        h if h < 75.0 => "высоко, тени короткие",
        _ => "почти над головой, теней почти нет",
    }
}

/// The sky as seen from above: the middle is straight up, the rim is the horizon, north on top.
/// Dragging the moon there sets its height and side. Returns (height, bearing, drag started).
fn dome(ui: &mut egui::Ui, height: f32, bearing: f32, moon: Color32, fog: Color32) -> Option<(f32, f32, bool)> {
    let size = 150.0;
    let (rect, resp) = ui.allocate_exact_size(vec2(size, size), Sense::click_and_drag());
    theme::mark(ui.ctx(), "world:dome", rect);
    let p = ui.painter_at(rect.expand(2.0));
    let c = rect.center();
    let rad = size * 0.5 - 12.0;
    p.circle_filled(c, rad, Color32::from_rgb(16, 20, 30));
    p.circle_stroke(c, rad, Stroke::new(2.0, fog.gamma_multiply(1.6)));
    for k in [1.0 / 3.0, 2.0 / 3.0] {
        p.circle_stroke(c, rad * k, Stroke::new(1.0, Color32::from_white_alpha(18)));
    }
    let f = egui::FontId::proportional(11.0);
    for (t, d) in [("С", vec2(0.0, -1.0)), ("В", vec2(1.0, 0.0)), ("Ю", vec2(0.0, 1.0)), ("З", vec2(-1.0, 0.0))] {
        p.text(c + d * (rad + 7.0), egui::Align2::CENTER_CENTER, t, f.clone(), TEXT_FAINT);
    }
    // bearing 0 = +X (east), 90 = +Y (north)
    let at = |h: f32, b: f32| -> Pos2 {
        let r = rad * (1.0 - h / 90.0);
        c + vec2(b.to_radians().cos() * r, -b.to_radians().sin() * r)
    };
    let m = at(height, bearing);
    p.line_segment([c, m], Stroke::new(1.0, moon.gamma_multiply(0.35)));
    p.circle_filled(m, 11.0, moon.gamma_multiply(0.25));
    p.circle_filled(m, 7.0, moon);
    p.circle_stroke(m, 7.0, Stroke::new(if resp.hovered() || resp.dragged() { 2.0 } else { 1.0 }, ACCENT));
    let resp = resp.on_hover_text("Тяните луну: к середине — выше, к краю — ниже; по кругу — с какой стороны она светит");
    if !(resp.dragged() || resp.clicked()) {
        return None;
    }
    let pos = resp.interact_pointer_pos()?;
    let d = pos - c;
    let r = (d.length() / rad).clamp(0.0, 1.0);
    let h = ((1.0 - r) * 90.0).clamp(2.0, 88.0);
    let b = (-d.y).atan2(d.x).to_degrees().rem_euclid(360.0);
    Some((h, b, resp.drag_started() || resp.clicked()))
}

/// A weather tile: the preset's sky as its picture, under it a strip of land in the preset's light.
fn preset_tile(ui: &mut egui::Ui, width: f32, code: &str, title: &str, about: &str, top: Color32, light: Color32, sky: Option<&egui::TextureHandle>) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(width, 58.0), Sense::click());
    theme::mark(ui.ctx(), format!("world:preset:{code}"), r);
    let p = ui.painter_at(r);
    p.rect_filled(r, 6, top);
    if let Some(t) = sky {
        // the upper half of the side face: sky above the horizon
        egui::Image::new(t).uv(Rect::from_min_max(egui::pos2(0.0, 0.05), egui::pos2(1.0, 0.5))).corner_radius(6).paint_at(ui, r);
        // the weather's haze over it
        p.rect_filled(r, 6, top.gamma_multiply(0.35));
    }
    let font = if title.chars().count() as f32 * 7.0 > width - 14.0 { 11.0 } else { 12.5 };
    // a strip of land under the sky, lit by the preset's light
    let ground = Rect::from_min_max(egui::pos2(r.left(), r.bottom() - 18.0), r.max);
    p.rect_filled(ground, egui::CornerRadius { nw: 0, ne: 0, sw: 6, se: 6 }, light.gamma_multiply(0.22));
    p.circle_filled(egui::pos2(r.right() - 18.0, r.top() + 16.0), 7.0, light);
    let at = egui::pos2(r.left() + 8.0, r.bottom() - 9.0);
    p.text(at + vec2(1.0, 1.0), egui::Align2::LEFT_CENTER, title, egui::FontId::proportional(font), Color32::from_black_alpha(200));
    p.text(at, egui::Align2::LEFT_CENTER, title, egui::FontId::proportional(font), Color32::from_gray(240));
    p.rect_stroke(r, 6, Stroke::new(if resp.hovered() { 2.0 } else { 1.0 }, if resp.hovered() { ACCENT } else { LINE }), egui::StrokeKind::Inside);
    resp.on_hover_text(about).clicked()
}

fn sky_thumb(w: &mut WorldUi, lib: Option<&crate::assets::Lib>, ctx: &egui::Context, name: &str) {
    if w.thumbs.contains_key(name) {
        return;
    }
    let tex = lib.and_then(|lib| {
        let vmt = format!("skybox/{name}ft");
        let d = crate::material::resolve(&lib.vfs, &vmt);
        let path = d.base.unwrap_or_else(|| crate::material::vtf_path(&vmt));
        let (wd, h, px) = crate::texture::load_rgba(&lib.vfs.read(&path)?)?;
        let n = 128usize;
        let mut out = Vec::with_capacity(n * n * 4);
        for j in 0..n {
            for i in 0..n {
                let x = (i * wd as usize / n).min(wd as usize - 1);
                let y = (j * h as usize / n).min(h as usize - 1);
                let k = (y * wd as usize + x) * 4;
                out.extend_from_slice(&[px[k], px[k + 1], px[k + 2], 255]);
            }
        }
        Some(ctx.load_texture(format!("sky:{name}"), egui::ColorImage::from_rgba_unmultiplied([n, n], &out), egui::TextureOptions::LINEAR))
    });
    w.thumbs.insert(name.to_string(), tex);
}

fn heading(ui: &mut egui::Ui, title: &str, when: &str) {
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new(title).strong().size(15.0));
        note(ui, when);
    });
}

fn add_button(ui: &mut egui::Ui, mark: &str, text: &str, tip: &str) -> bool {
    let r = ui.add_sized([ui.available_width().min(260.0), 32.0], egui::Button::new(text));
    theme::mark(ui.ctx(), mark, r.rect);
    r.on_hover_text(tip).clicked()
}


fn play_button(ui: &mut egui::Ui, mark: &str, playing: bool) -> bool {
    let r = ui.add_sized([30.0, 24.0], egui::Button::new(if playing { "■" } else { "▶" }).selected(playing));
    theme::mark(ui.ctx(), mark, r.rect);
    r.on_hover_text(if playing { "Остановить" } else { "Послушать, как это звучит в игре" }).clicked()
}

/// «Звуки места»: the zones of the soundscapes, what each plays, adding and taking away.
fn sounds(ui: &mut egui::Ui, w: &mut WorldUi, cx: &mut SoundCx, reqs: &mut Vec<WorldReq>) {
    heading(ui, "Звуки места", AT_ONCE);
    let zs = zones::list(cx.ed);
    let mut kinds: Vec<(String, usize)> = Vec::new();
    for z in &zs {
        match kinds.iter_mut().find(|(k, _)| k.eq_ignore_ascii_case(&z.name)) {
            Some(k) => k.1 += 1,
            None => kinds.push((z.name.clone(), 1)),
        }
    }
    kinds.sort_by(|a, b| b.1.cmp(&a.1));
    let pl = crate::names::plural;
    let count = if zs.is_empty() {
        "Зон на карте пока нет".to_string()
    } else {
        format!("На карте {} {}, разных звуков: {}", zs.len(), pl(zs.len(), "зона", "зоны", "зон"), kinds.len())
    };
    ui.label(theme::dim(format!("Фон по местам: ветер, река, склеп. {count}")));
    let listening = cx.listen.and_then(|l| l.previewing()).map(str::to_string);

    let mut on = w.zones_on;
    let r = ui.checkbox(&mut on, "Показать зоны на карте");
    theme::mark(ui.ctx(), "world:zones", r.rect);
    if r.on_hover_text("Каждая зона — шар своего цвета вокруг места, откуда звучит; на виде сверху — круг").changed() {
        reqs.push(WorldReq { op: "zones".into(), on: Some(on), ..Default::default() });
    }
    let holes = cx.listen.is_some_and(|l| l.holes_on());
    let mut h = holes;
    let r = ui.checkbox(&mut h, "Дыры: где тихо и где спорят");
    theme::mark(ui.ctx(), "world:holes", r.rect);
    if r.on_hover_text("По местам, куда может дойти игрок: зелёное и синее — слышна одна зона, красное — ни одна не берёт, жёлтое — спорят несколько").changed() {
        reqs.push(WorldReq { op: "holes".into(), on: Some(h), ..Default::default() });
    }
    if holes {
        let line = match cx.listen.and_then(|l| l.holes()) {
            _ if cx.listen.is_some_and(|l| l.holes_busy()) => "считаю, где тихо…".to_string(),
            Some((g, c)) if g.is_empty() && c.is_empty() => "Везде слышна ровно одна зона: ни тихих мест, ни спорных".to_string(),
            Some((g, c)) => format!("Тихих мест (красное): {}, спорных (жёлтое): {} — клетки по 10×10 м", g.len(), c.len()),
            None => "считаю, где тихо…".to_string(),
        };
        let r = ui.label(theme::faint(line));
        theme::mark(ui.ctx(), "world:holes_line", r.rect);
    }

    // the kinds on the map, each to listen to
    for (name, n) in &kinds {
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
            ui.painter().circle_filled(r.center(), 5.0, zones::c32(name));
            let playing = listening.as_deref() == Some(name.as_str());
            if play_button(ui, &format!("world:play:{name}"), playing) {
                reqs.push(WorldReq { op: "listen".into(), scape: (!playing).then(|| name.clone()), ..Default::default() });
            }
            ui.label(egui::RichText::new(zones::title(name)).color(TEXT)).on_hover_text(name.as_str());
            ui.label(theme::faint(format!("{n}")));
        });
    }

    if w.zones_on {
        ui.add_space(4.0);
        let picked = zones::selected(cx.ed, cx.sel).and_then(|id| zs.iter().find(|z| z.id == id));
        match picked {
            None => {
                ui.label(theme::dim(crate::cmds::fill("Нажмите {mouse:left} по зоне на карте или на виде сверху, чтобы её выбрать")));
            }
            Some(z) => {
                egui::Frame::new().fill(SURFACE).corner_radius(6).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
                        ui.painter().circle_filled(r.center(), 6.0, zones::c32(&z.name));
                        ui.label(egui::RichText::new("Выбранная зона").strong().color(TEXT));
                    });
                    ui.horizontal(|ui| {
                        let playing = listening.as_deref() == Some(z.name.as_str());
                        if play_button(ui, "world:zone_play", playing) {
                            reqs.push(WorldReq { op: "listen".into(), scape: (!playing).then(|| z.name.clone()), ..Default::default() });
                        }
                        ui.label(egui::RichText::new(zones::title(&z.name)).size(14.0).color(TEXT)).on_hover_text(z.name.as_str());
                    });
                    ui.label(egui::RichText::new("Что здесь слышно").color(TEXT_DIM));
                    let mut pick = |ui: &mut egui::Ui, n: &str| {
                        ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
                            ui.painter().circle_filled(r.center(), 4.0, zones::c32(n));
                            let r = ui.selectable_label(n.eq_ignore_ascii_case(&z.name), zones::title(n));
                            theme::mark(ui.ctx(), format!("world:kind:{n}"), r.rect);
                            if r.on_hover_text(n).clicked() && !n.eq_ignore_ascii_case(&z.name) {
                                reqs.push(WorldReq { op: "zone_kind".into(), id: Some(z.id), scape: Some(n.to_string()), ..Default::default() });
                            }
                        });
                    };
                    let plain_named = zones::kinds(w.plain);
                    let (_, rest): (Vec<&String>, Vec<&String>) = cx.names.iter().partition(|n| plain_named.iter().any(|(k, _)| k.eq_ignore_ascii_case(n)));
                    // in the list's own order: open air first, then indoors and caves
                    for (k, _) in plain_named {
                        if let Some(n) = cx.names.iter().find(|n| n.eq_ignore_ascii_case(k)) {
                            pick(ui, n);
                        }
                    }
                    if !rest.is_empty() {
                        let r = egui::CollapsingHeader::new(format!("Другие звуки игры ({})", rest.len())).id_salt("world_zone_more").show(ui, |ui| {
                            egui::ScrollArea::vertical().id_salt("world_zone_more_list").max_height(220.0).show(ui, |ui| {
                                for n in &rest {
                                    pick(ui, n);
                                }
                            });
                        });
                        theme::mark(ui.ctx(), "world:zone_more", r.header_response.rect);
                    }
                    let mut all = z.radius < 0.0;
                    let r = ui.checkbox(&mut all, "Слышно везде, откуда видно");
                    theme::mark(ui.ctx(), "world:zone_all", r.rect);
                    if r.on_hover_text("Без края: берёт верх, где ни одна ближняя зона не достаёт").changed() {
                        reqs.push(WorldReq { op: "zone_radius".into(), id: Some(z.id), radius: Some(if all { -1.0 } else { zones::NEW_RADIUS }), ..Default::default() });
                    }
                    if !all {
                        let mut v = z.radius;
                        let r = slider(ui, "zone_radius", "Насколько далеко слышно", &mut v, 128.0..=6000.0, "рядом", "далеко", true);
                        if r.changed() {
                            let s = w.stroke_for("zone_radius", r.drag_started());
                            reqs.push(WorldReq { op: "zone_radius".into(), id: Some(z.id), radius: Some(v), stroke: Some(s), ..Default::default() });
                        }
                        ui.label(theme::faint(format!("до {} м от места", (z.radius * METRE).round())));
                    }
                    let r = ui.add_sized([ui.available_width().min(200.0), 28.0], egui::Button::new("Убрать эту зону"));
                    theme::mark(ui.ctx(), "world:zone_remove", r.rect);
                    if r.clicked() {
                        reqs.push(WorldReq { op: "zone_remove".into(), id: Some(z.id), ..Default::default() });
                    }
                });
            }
        }
        ui.add_space(4.0);
        let new_kind = w.zone_kind.clone().or_else(|| picked.map(|z| z.name.clone())).unwrap_or_else(|| zones::default_kind(w.plain, &cx.names));
        let r = ui.add_sized([ui.available_width().min(260.0), 30.0], egui::Button::new(if w.zone_add { "Отменить: не ставить зону" } else { "Добавить зону…" }).selected(w.zone_add));
        theme::mark(ui.ctx(), "world:zone_add", r.rect);
        if r.on_hover_text(crate::cmds::fill("Следующее нажатие {mouse:left} по земле ставит туда новую зону")).clicked() {
            reqs.push(WorldReq { op: "zone_arm".into(), on: Some(!w.zone_add), scape: Some(new_kind.clone()), ..Default::default() });
        }
        if w.zone_add {
            ui.label(egui::RichText::new(crate::cmds::fill(&format!("Нажмите {{mouse:left}} по земле — там встанет «{}»", zones::title(&new_kind)))).color(ACCENT));
        }
    }
}

/// What «Звуки места» reads besides the panel state.
pub struct SoundCx<'a> {
    pub ed: &'a Editor,
    pub sel: &'a crate::editor::Selection,
    pub listen: Option<&'a crate::listen::Listen>,
    /// Every soundscape the content knows, the map's own first.
    pub names: Vec<String>,
}

pub fn scape_names(sounds: &mut crate::sound::Sounds, lib: Option<&crate::assets::Lib>) -> Vec<String> {
    let mut v = lib.map(|l| sounds.scape_names(&l.vfs)).unwrap_or_default();
    let own = |n: &String| zones::KINDS.iter().position(|(k, _)| k.eq_ignore_ascii_case(n)).unwrap_or(usize::MAX);
    v.sort_by(|a, b| own(a).cmp(&own(b)).then(a.to_ascii_lowercase().cmp(&b.to_ascii_lowercase())));
    v
}

/// The «Мир» tab of the right panel.
#[allow(clippy::too_many_arguments)]
pub fn panel(ui: &mut egui::Ui, w: &mut WorldUi, ed: Option<&Editor>, lib: Option<&crate::assets::Lib>, actions: &mut Actions, sel: &crate::editor::Selection, snd: &mut crate::sound::Sounds, listen: Option<&crate::listen::Listen>) {
    let Some(ed) = ed else {
        ui.label(theme::dim("Откройте карту — здесь будут её ночь, луна, туман и небо"));
        return;
    };
    if w.scape_names.is_none() && lib.is_some() {
        w.scape_names = Some(scape_names(snd, lib));
    }
    let mut scx = SoundCx { ed, sel, listen, names: w.scape_names.clone().unwrap_or_default() };
    let ctx = ui.ctx().clone();
    let info = world::info_of(ed, w.overview.is_some(), true);
    let sky = info["sky"].as_str().map(str::to_string);
    if let Some(s) = &sky {
        sky_thumb(w, lib, &ctx, s);
    }
    let skies = if w.sky_pick { world::skies_of(w, lib) } else { Vec::new() };
    let file_sky = ed.doc.world_key_file("skyname");
    // pictures of the weather tiles and of the choice come a couple per frame, so opening does not stall the view
    let tiles = world::TILES.iter().filter_map(|c| PRESETS.iter().find(|p| p.code == *c)).map(|p| p.sky.to_string()).chain(file_sky.clone());
    let missing: Vec<String> = tiles.chain(skies.iter().cloned()).filter(|s| !w.thumbs.contains_key(s)).take(2).collect();
    for s in &missing {
        sky_thumb(w, lib, &ctx, s);
    }
    if !missing.is_empty() {
        ctx.request_repaint();
    }
    let luts = if w.lut_pick { world::luts_of(w, lib) } else { Vec::new() };
    let mut reqs: Vec<WorldReq> = Vec::new();
    let mut build = false;
    let part = |code: &str| info["parts"].as_array().and_then(|a| a.iter().find(|p| p["code"] == code)).cloned().unwrap_or(Value::Null);
    let moon = part("moon");
    let fog = part("fog");
    let fog_now = rgb(key(&fog, "fogcolor")).unwrap_or([33, 38, 48]);
    let moon_now = rgb(key(&moon, "_light")).unwrap_or([170, 185, 215]);

    let r = egui::ScrollArea::vertical().id_salt("world_scroll").auto_shrink([false, false]).show(ui, |ui| {
        let full = ui.available_width();
        ui.label(theme::dim(crate::cmds::fill("Погода всей карты: нажмите на плитку. Всё сразу видно в окне; отменяется {key:edit.undo}")));
        ui.add_space(4.0);
        let tw = ((full - 12.0) / 3.0).floor();
        let own_sky = sky.as_deref().is_some_and(|s| !world::stock_sky(s));
        egui::Grid::new("world_presets").spacing(vec2(6.0, 6.0)).show(ui, |ui| {
            for (i, p) in world::TILES.iter().filter_map(|c| PRESETS.iter().find(|p| p.code == *c)).enumerate() {
                let light = c32(rgb(Some(p.moon)).unwrap_or([200, 200, 200]));
                let pic = w.thumbs.get(p.sky).cloned().flatten();
                let about = if own_sky { format!("{}. Своё небо карты остаётся", p.about) } else { p.about.to_string() };
                if preset_tile(ui, tw, p.code, p.title, &about, c32(p.fog), light, pic.as_ref()) {
                    reqs.push(WorldReq { op: "preset".into(), preset: Some(p.code.into()), ..Default::default() });
                }
                if i % 3 == 2 {
                    ui.end_row();
                }
            }
            let pic = file_sky.as_ref().and_then(|s| w.thumbs.get(s).cloned().flatten());
            if preset_tile(ui, tw, FROM_FILE, "Как в файле", "Луна, туман, тени и небо — как записано в файле карты, без правок этого сеанса", c32(fog_now), c32(moon_now), pic.as_ref()) {
                reqs.push(WorldReq { op: "preset".into(), preset: Some(FROM_FILE.into()), ..Default::default() });
            }
        });

        theme::rule(ui);
        heading(ui, "Луна", AFTER_LIGHT);
        if moon["present"] != true {
            ui.label(theme::dim("На карте нет света с неба: всё освещают только лампы и факелы"));
            if add_button(ui, "world:add:moon", "Добавить луну", "Свет с неба на всю карту") {
                reqs.push(WorldReq { op: "add".into(), part: Some("moon".into()), ..Default::default() });
            }
        } else {
            let h = info["moon"]["height"].as_f64().unwrap_or(38.0) as f32;
            let b = info["moon"]["bearing"].as_f64().unwrap_or(215.0) as f32;
            ui.horizontal(|ui| {
                if let Some((h2, b2, fresh)) = dome(ui, h, b, c32(moon_now), c32(fog_now)) {
                    let s = w.stroke_for("dome", fresh);
                    reqs.push(WorldReq { op: "moon".into(), height: Some(h2), bearing: Some(b2), stroke: Some(s), ..Default::default() });
                }
                ui.vertical(|ui| {
                    ui.add_space(10.0);
                    ui.label(egui::RichText::new(format!("Светит {}", compass(b))).color(TEXT));
                    ui.label(theme::dim(height_words(h)));
                    ui.add_space(6.0);
                    let r = ui.add_sized([ui.available_width().min(150.0), 30.0], egui::Button::new("Собрать свет…"));
                    theme::mark(ui.ctx(), "world:build", r.rect);
                    if r.on_hover_text("Окно сборки: свет луны в игре меняется только после сборки").clicked() {
                        build = true;
                    }
                });
            });
            let l = world::nums(key(&moon, "_light"));
            ui.label(egui::RichText::new("Цвет лунного света").color(TEXT_DIM));
            let (pick, own) = swatches(ui, "moon_color", MOON_COLOURS, moon_now);
            let bright = l.get(3).copied().unwrap_or(200.0);
            if let Some(c) = pick {
                let s = own.then(|| w.stroke_for("moon_color", false));
                reqs.push(set("moon", &[("_light", format!("{} {} {} {}", c[0], c[1], c[2], crate::doc::fmt_num(bright)))], s));
            }
            let mut v = bright;
            let r = slider(ui, "moon_bright", "Яркость луны", &mut v, 10.0..=800.0, "тускло", "ярко", true);
            if r.changed() {
                let s = w.stroke_for("moon_bright", r.drag_started());
                reqs.push(set("moon", &[("_light", format!("{} {} {} {}", moon_now[0], moon_now[1], moon_now[2], v.round()))], Some(s)));
            }
            let a = world::nums(key(&moon, "_ambient"));
            let amb = rgb(key(&moon, "_ambient")).unwrap_or([105, 120, 150]);
            let ab = a.get(3).copied().unwrap_or(50.0);
            ui.label(egui::RichText::new("Свет в тени (рассеянный от неба)").color(TEXT_DIM));
            let (pick, own) = swatches(ui, "shade_color", SHADE_COLOURS, amb);
            if let Some(c) = pick {
                let s = own.then(|| w.stroke_for("shade_color", false));
                reqs.push(set("moon", &[("_ambient", format!("{} {} {} {}", c[0], c[1], c[2], crate::doc::fmt_num(ab)))], s));
            }
            let mut v = ab;
            let r = slider(ui, "shade_bright", "Насколько светло в тени", &mut v, 2.0..=400.0, "темно", "светло", true);
            if r.changed() {
                let s = w.stroke_for("shade_bright", r.drag_started());
                reqs.push(set("moon", &[("_ambient", format!("{} {} {} {}", amb[0], amb[1], amb[2], v.round()))], Some(s)));
            }
        }

        theme::rule(ui);
        heading(ui, "Туман", AT_ONCE);
        if fog["present"] != true {
            ui.label(theme::dim("На карте тумана нет: даль видна до самого края"));
            if add_button(ui, "world:add:fog", "Добавить туман", "Скрывает даль, делает ночь гуще") {
                reqs.push(WorldReq { op: "add".into(), part: Some("fog".into()), ..Default::default() });
            }
        } else {
            let mut on = key(&fog, "fogenable").map(|v| v.trim() != "0").unwrap_or(true);
            let r = ui.checkbox(&mut on, "Туман включён");
            theme::mark(ui.ctx(), "world:fog_on", r.rect);
            if r.changed() {
                reqs.push(set("fog", &[("fogenable", if on { "1" } else { "0" }.into())], None));
            }
            ui.label(egui::RichText::new("Цвет тумана").color(TEXT_DIM));
            let (pick, own) = swatches(ui, "fog_color", FOG_COLOURS, fog_now);
            if let Some(c) = pick {
                let s = own.then(|| w.stroke_for("fog_color", false));
                let v = format!("{} {} {}", c[0], c[1], c[2]);
                reqs.push(set("fog", &[("fogcolor", v.clone()), ("fogcolor2", v)], s));
            }
            let start = num(&fog, "fogstart", 650.0);
            let end = num(&fog, "fogend", 5200.0);
            let farz = num(&fog, "farz", -1.0);
            let mut v = start;
            let r = slider(ui, "fog_start", "Где туман начинается", &mut v, 0.0..=8000.0, "у глаз", "вдали", false);
            if r.changed() {
                let s = w.stroke_for("fog_start", r.drag_started());
                let v = v.min(end - 64.0).max(0.0).round();
                reqs.push(set("fog", &[("fogstart", crate::doc::fmt_num(v))], Some(s)));
            }
            let mut v = end;
            let r = slider(ui, "fog_end", "Где туман сплошной", &mut v, 400.0..=20000.0, "близко", "далеко", true);
            if r.changed() {
                let s = w.stroke_for("fog_end", r.drag_started());
                let v = v.max(start + 64.0).round();
                let mut kv = vec![("fogend", crate::doc::fmt_num(v))];
                // past the far edge the world is not drawn at all; keep the edge behind the solid fog
                if farz > 0.0 && farz < v * 1.1 {
                    kv.push(("farz", crate::doc::fmt_num(((v * 1.23) / 100.0).round() * 100.0)));
                }
                reqs.push(set("fog", &kv, Some(s)));
            }
            let mut v = num(&fog, "fogmaxdensity", 1.0);
            let r = slider(ui, "fog_density", "Густота", &mut v, 0.05..=1.0, "дымка", "стена", false);
            if r.changed() {
                let s = w.stroke_for("fog_density", r.drag_started());
                reqs.push(set("fog", &[("fogmaxdensity", format!("{:.2}", v))], Some(s)));
            }
            let m = |u: f32| (u * METRE).round();
            ui.label(theme::faint(format!("Туман с {} м, сплошной с {} м{}", m(start), m(end), if farz > 0.0 { format!("; дальше {} м мир не рисуется — так бережётся частота кадров", m(farz)) } else { String::new() })));
            // the far view is fogged on its own; without it the horizon stays clear behind a thick fog
            let sky3d = part("sky3d");
            if sky3d["present"] == true {
                let same = key(&sky3d, "fogenable").is_some_and(|v| v.trim() != "0") && key(&sky3d, "fogcolor") == key(&fog, "fogcolor");
                ui.add_space(4.0);
                ui.horizontal_wrapped(|ui| {
                    let mut on = same;
                    let r = ui.checkbox(&mut on, "Туман и за горизонтом");
                    theme::mark(ui.ctx(), "world:sky_fog", r.rect);
                    if r.on_hover_text("Дальний вид за краем карты укрывается тем же туманом, что и сама карта").changed() {
                        reqs.push(WorldReq { op: "sky_fog".into(), on: Some(on), ..Default::default() });
                    }
                    note(ui, AT_ONCE);
                });
            }
        }

        theme::rule(ui);
        heading(ui, "Диск луны", AT_ONCE);
        let disc = part("disc");
        if disc["present"] != true {
            ui.label(theme::dim("Луны на небе не видно — светит, но самой её нет"));
            if add_button(ui, "world:add:disc", "Добавить диск луны", "Круг луны и ореол на небе, там же, откуда светит свет") {
                reqs.push(WorldReq { op: "add".into(), part: Some("disc".into()), ..Default::default() });
            }
        } else {
            let mut v = num(&disc, "size", 15.0);
            let r = slider(ui, "disc_size", "Величина луны", &mut v, 2.0..=60.0, "мала", "огромна", false);
            if r.changed() {
                let s = w.stroke_for("disc_size", r.drag_started());
                reqs.push(set("disc", &[("size", crate::doc::fmt_num(v.round()))], Some(s)));
            }
            let mut v = num(&disc, "overlaysize", 6.0);
            let r = slider(ui, "disc_glow", "Ореол вокруг", &mut v, 0.0..=80.0, "нет", "широкий", false);
            if r.changed() {
                let s = w.stroke_for("disc_glow", r.drag_started());
                reqs.push(set("disc", &[("overlaysize", crate::doc::fmt_num(v.round()))], Some(s)));
            }
            ui.label(egui::RichText::new("Цвет ореола").color(TEXT_DIM));
            let glow = rgb(key(&disc, "overlaycolor")).unwrap_or([150, 165, 200]);
            let (pick, own) = swatches(ui, "disc_glow_color", MOON_COLOURS, glow);
            if let Some(c) = pick {
                let s = own.then(|| w.stroke_for("disc_glow_color", false));
                reqs.push(set("disc", &[("overlaycolor", format!("{} {} {}", c[0], c[1], c[2]))], s));
            }
        }

        theme::rule(ui);
        heading(ui, "Небо", "видно в игре после сборки карты");
        let sky_row = ui.horizontal(|ui| {
            match sky.as_ref().and_then(|s| w.thumbs.get(s).cloned().flatten()) {
                Some(t) => {
                    let r = ui.add(egui::Image::new(&t).fit_to_exact_size(vec2(84.0, 84.0)).corner_radius(6));
                    theme::mark(ui.ctx(), "world:sky_thumb", r.rect);
                }
                None => {
                    let (r, _) = ui.allocate_exact_size(vec2(84.0, 84.0), Sense::hover());
                    ui.painter().rect_filled(r, 6, SURFACE);
                    ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, "нет картинки", egui::FontId::proportional(11.0), TEXT_FAINT);
                }
            }
            ui.vertical(|ui| {
                let title = match sky.as_deref() {
                    Some(s) => crate::world::sky_title(s).map_or_else(|| s.to_string(), str::to_string),
                    None => "неба нет".into(),
                };
                let r = ui.label(egui::RichText::new(title).color(TEXT));
                theme::mark(ui.ctx(), "world:sky_name", r.rect);
                if let Some(s) = sky.as_deref() {
                    r.on_hover_text(format!("В файле: {s}"));
                }
                ui.label(theme::dim("Облака, звёзды, край земли"));
                ui.add_space(4.0);
                let r = ui.add_sized([ui.available_width().min(170.0), 30.0], egui::Button::new(if w.sky_pick { "Скрыть выбор" } else { "Сменить небо…" }));
                theme::mark(ui.ctx(), "world:sky_pick", r.rect);
                if r.clicked() {
                    w.sky_pick = !w.sky_pick;
                }
            });
        });
        if w.sky_scroll {
            w.sky_scroll = false;
            ui.scroll_to_rect(sky_row.response.rect, Some(egui::Align::TOP));
        }
        if w.sky_pick {
            if skies.is_empty() {
                ui.label(theme::dim("В подключённых играх и аддонах не нашлось ни одного неба"));
            }
            let cols = ((full + 6.0) / 98.0).floor().max(1.0) as usize;
            egui::Grid::new("world_skies").spacing(vec2(6.0, 6.0)).show(ui, |ui| {
                for (i, s) in skies.iter().enumerate() {
                    // a map set to the hidden HDR twin still shows its sky as the picked one
                    let on = sky.as_deref().is_some_and(|c| c.eq_ignore_ascii_case(s) || c.strip_suffix("_hdr").is_some_and(|b| b.eq_ignore_ascii_case(s)));
                    let (r, resp) = ui.allocate_exact_size(vec2(92.0, 108.0), Sense::click());
                    let img = Rect::from_min_size(r.min, vec2(92.0, 88.0));
                    match w.thumbs.get(s).cloned().flatten() {
                        Some(t) => {
                            egui::Image::new(&t).corner_radius(5).paint_at(ui, img);
                        }
                        None => {
                            ui.painter().rect_filled(img, 5, SURFACE);
                        }
                    }
                    let edge = if on { ACCENT } else if resp.hovered() { TEXT } else { LINE };
                    ui.painter().rect_stroke(img, 5, Stroke::new(if on { 2.5 } else { 1.0 }, edge), egui::StrokeKind::Inside);
                    let title = crate::world::sky_title(s);
                    let full = title.unwrap_or(s.as_str());
                    let name: String = if full.chars().count() > 15 { full.chars().take(14).chain(std::iter::once('…')).collect() } else { full.to_string() };
                    ui.painter().text(egui::pos2(r.center().x, r.bottom() - 9.0), egui::Align2::CENTER_CENTER, name, egui::FontId::proportional(11.0), if on { ACCENT } else { TEXT_DIM });
                    theme::mark(ui.ctx(), format!("world:sky:{s}"), r);
                    let tip = match title {
                        Some(t) => format!("{t}\nВ файле: {s}"),
                        None => s.clone(),
                    };
                    if resp.on_hover_text(tip).clicked() && !on {
                        reqs.push(WorldReq { op: "sky".into(), sky: Some(s.clone()), ..Default::default() });
                    }
                    if i % cols == cols - 1 {
                        ui.end_row();
                    }
                }
            });
        }

        theme::rule(ui);
        heading(ui, "Цветокоррекция", GAME_ONLY);
        let tint = part("tint");
        let cur = key(&tint, "filename").map(str::to_string);
        ui.label(theme::dim(match &cur {
            Some(f) => format!("Картинка подкрашена таблицей {}", f.rsplit('/').next().unwrap_or(f)),
            None => "Подкрашивает всю картинку игры, например в холод или в желтизну".to_string(),
        }));
        let r = ui.add_sized([ui.available_width().min(260.0), 30.0], egui::Button::new(if w.lut_pick { "Скрыть выбор" } else if cur.is_some() { "Сменить подкраску…" } else { "Добавить цветокоррекцию…" }));
        theme::mark(ui.ctx(), "world:lut_pick", r.rect);
        if r.clicked() {
            w.lut_pick = !w.lut_pick;
        }
        if w.lut_pick {
            if luts.is_empty() {
                let r = ui.label(theme::dim("В подключённых играх и аддонах нет ни одной таблицы цвета (materials/correction/*.raw): подкрашивать нечем"));
                theme::mark(ui.ctx(), "world:lut_none", r.rect);
            }
            for f in &luts {
                let name = f.rsplit('/').next().unwrap_or(f).trim_end_matches(".raw");
                let on = cur.as_deref() == Some(f.as_str());
                let r = ui.selectable_label(on, name);
                theme::mark(ui.ctx(), format!("world:lut:{name}"), r.rect);
                if r.on_hover_text(f.as_str()).clicked() && !on {
                    reqs.push(if tint["present"] == true { set("tint", &[("filename", f.clone())], None) } else { WorldReq { op: "add".into(), part: Some("tint".into()), file: Some(f.clone()), ..Default::default() } });
                }
            }
        }

        theme::rule(ui);
        sounds(ui, w, &mut scx, &mut reqs);

        theme::rule(ui);
        theme::section(ui, "Что ещё есть на карте");
        for code in ["shadow", "eye"] {
            let p = part(code);
            let present = p["present"] == true;
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::hover());
                if present {
                    ui.painter().circle_filled(r.center(), 4.5, ACCENT);
                } else {
                    ui.painter().circle_stroke(r.center(), 4.0, Stroke::new(1.0, TEXT_FAINT));
                }
                let title = p["title"].as_str().unwrap_or(code);
                let extra = if present { String::new() } else { " — нет".to_string() };
                ui.label(egui::RichText::new(format!("{title}{extra}")).color(if present { TEXT } else { TEXT_DIM }));
            });
            ui.indent(code, |ui| {
                ui.label(theme::faint(p["about"].as_str().unwrap_or("")));
            });
        }

        theme::rule(ui);
        let ov = info["overview"] == true;
        let r = ui.add_sized([full, 40.0], egui::Button::new(egui::RichText::new(if ov { "Вернуться к прежнему виду" } else { "Весь мир — карта целиком" }).size(14.5)).fill(if ov { theme::ACCENT_BG } else { SURFACE_HI }));
        theme::mark(ui.ctx(), "world:overview", r.rect);
        if r.on_hover_text("Камера улетает высоко над картой, туман на время убирается; второе нажатие возвращает как было").clicked() {
            reqs.push(WorldReq { op: "overview".into(), on: Some(!ov), ..Default::default() });
        }
    });
    theme::mark(&ctx, "world:window", r.inner_rect);
    if build {
        crate::buildjob::open_dialog();
    }
    for r in reqs {
        actions.push(Action::World(r));
    }
}
