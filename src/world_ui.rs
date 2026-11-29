//! The «Мир» window: weather presets, where the moon stands, its light, the fog and the sky, with a line
//! on what else of the night the map has. Every control sends an Action::World; the 3D view follows
//! through env::sync as soon as the edit lands.

use bevy::prelude::*;
use bevy_egui::egui::{self, Color32, Pos2, Rect, Sense, Stroke, vec2};
use serde_json::Value;

use crate::actions::{Action, Actions};
use crate::editor::Editor;
use crate::ui::theme::{self, ACCENT, LINE, SURFACE, SURFACE_HI, TEXT, TEXT_DIM, TEXT_FAINT};
use crate::world::{self, AFTER_LIGHT, AT_ONCE, FROM_FILE, PRESETS, WorldReq, WorldUi};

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
    let size = 168.0;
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

fn preset_tile(ui: &mut egui::Ui, code: &str, title: &str, about: &str, top: Color32, light: Color32) -> bool {
    let (r, resp) = ui.allocate_exact_size(vec2(122.0, 58.0), Sense::click());
    theme::mark(ui.ctx(), format!("world:preset:{code}"), r);
    let p = ui.painter_at(r);
    p.rect_filled(r, 6, top);
    let font = if title.chars().count() > 15 { 11.0 } else { 12.5 };
    // a strip of land under the sky, lit by the preset's light
    let ground = Rect::from_min_max(egui::pos2(r.left(), r.bottom() - 18.0), r.max);
    p.rect_filled(ground, egui::CornerRadius { nw: 0, ne: 0, sw: 6, se: 6 }, light.gamma_multiply(0.22));
    p.circle_filled(egui::pos2(r.right() - 18.0, r.top() + 16.0), 7.0, light);
    p.text(egui::pos2(r.left() + 8.0, r.bottom() - 9.0), egui::Align2::LEFT_CENTER, title, egui::FontId::proportional(font), Color32::from_gray(235));
    p.rect_stroke(r, 6, Stroke::new(if resp.hovered() { 2.0 } else { 1.0 }, if resp.hovered() { ACCENT } else { LINE }), egui::StrokeKind::Inside);
    resp.on_hover_text(about).clicked()
}

fn sky_thumb(world: &mut World, ctx: &egui::Context, name: &str) {
    if world.resource::<WorldUi>().thumbs.contains_key(name) {
        return;
    }
    let tex = world.get_resource::<crate::assets::Lib>().and_then(|lib| {
        let vmt = format!("skybox/{name}ft");
        let d = crate::material::resolve(&lib.vfs, &vmt);
        let path = d.base.unwrap_or_else(|| crate::material::vtf_path(&vmt));
        let (w, h, px) = crate::texture::load_rgba(&lib.vfs.read(&path)?)?;
        let n = 128usize;
        let mut out = Vec::with_capacity(n * n * 4);
        for j in 0..n {
            for i in 0..n {
                let x = (i * w as usize / n).min(w as usize - 1);
                let y = (j * h as usize / n).min(h as usize - 1);
                let k = (y * w as usize + x) * 4;
                out.extend_from_slice(&[px[k], px[k + 1], px[k + 2], 255]);
            }
        }
        Some(ctx.load_texture(format!("sky:{name}"), egui::ColorImage::from_rgba_unmultiplied([n, n], &out), egui::TextureOptions::LINEAR))
    });
    world.resource_mut::<WorldUi>().thumbs.insert(name.to_string(), tex);
}

pub fn window(world: &mut World) {
    if !world.resource::<WorldUi>().open || !world.contains_resource::<Editor>() {
        if world.resource::<WorldUi>().shown {
            world.resource_mut::<WorldUi>().shown = false;
        }
        return;
    }
    let ctx = {
        let mut q = world.query_filtered::<&mut bevy_egui::EguiContext, With<bevy_egui::PrimaryEguiContext>>();
        let Ok(c) = q.single_mut(world) else { return };
        c.into_inner().get_mut().clone()
    };
    let Ok(info) = world::info(world) else { return };
    let sky = info["sky"].as_str().map(str::to_string);
    if let Some(s) = &sky {
        sky_thumb(world, &ctx, s);
    }
    let skies = if world.resource::<WorldUi>().sky_pick { world::skies(world) } else { Vec::new() };
    // pictures of the choice come a couple per frame, so opening it does not stall the view
    let missing: Vec<String> = skies.iter().filter(|s| !world.resource::<WorldUi>().thumbs.contains_key(*s)).take(2).cloned().collect();
    for s in &missing {
        sky_thumb(world, &ctx, s);
    }
    if !missing.is_empty() {
        ctx.request_repaint();
    }
    // along the right edge of the 3D view, full height: the tool row and the light bar stay free on the left
    let view = world.get_resource::<crate::ui::UiState>().and_then(|u| u.view_area()).unwrap_or_else(|| theme::work_rect().intersect(ctx.content_rect()));
    let pos = egui::pos2((view.right() - 436.0).max(view.left()), view.top() + 8.0);
    let max_h = (view.bottom() - pos.y - 44.0).max(200.0);
    let mut reqs: Vec<WorldReq> = Vec::new();
    let mut build = false;
    let mut open = true;
    let part = |code: &str| info["parts"].as_array().and_then(|a| a.iter().find(|p| p["code"] == code)).cloned().unwrap_or(Value::Null);
    let moon = part("moon");
    let fog = part("fog");
    world.resource_scope(|_, mut w: Mut<WorldUi>| {
        let r = egui::Window::new("Мир")
            .id(egui::Id::new("world_win"))
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .default_width(410.0)
            .max_width(410.0)
            .default_pos(pos)
            .constrain_to(theme::work_rect())
            .show(&ctx, |ui| {
                egui::ScrollArea::vertical().id_salt("world_scroll").max_height(max_h).show(ui, |ui| {
                    ui.set_width(392.0);
                    ui.label(theme::dim("Ночь, луна, туман и небо всей карты. Всё сразу видно в окне; отменяется Ctrl+Z"));

                    theme::section(ui, "Погода одним нажатием");
                    let fog_now = rgb(key(&fog, "fogcolor")).unwrap_or([33, 38, 48]);
                    let moon_now = rgb(key(&moon, "_light")).unwrap_or([170, 185, 215]);
                    egui::Grid::new("world_presets").spacing(vec2(6.0, 6.0)).show(ui, |ui| {
                        for (i, p) in PRESETS.iter().enumerate() {
                            let top = c32(p.fog);
                            let light = c32(rgb(Some(p.moon)).unwrap_or([200, 200, 200]));
                            if preset_tile(ui, p.code, p.title, p.about, top, light) {
                                reqs.push(WorldReq { op: "preset".into(), preset: Some(p.code.into()), ..Default::default() });
                            }
                            if i % 3 == 2 {
                                ui.end_row();
                            }
                        }
                        if preset_tile(ui, FROM_FILE, "Как сейчас на карте", "Луна, туман и тени — как записано в файле карты, без правок этого сеанса", c32(fog_now), c32(moon_now)) {
                            reqs.push(WorldReq { op: "preset".into(), preset: Some(FROM_FILE.into()), ..Default::default() });
                        }
                    });

                    theme::rule(ui);
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("Луна").strong().size(15.0));
                        note(ui, AFTER_LIGHT);
                    });
                    if moon.is_null() || moon["present"] != true {
                        ui.label(theme::dim("На карте нет света с неба: всё освещают только лампы и факелы"));
                        let r = ui.add_sized([200.0, 34.0], egui::Button::new("Добавить луну"));
                        theme::mark(ui.ctx(), "world:add:moon", r.rect);
                        if r.clicked() {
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
                                ui.add_space(14.0);
                                ui.label(egui::RichText::new(format!("Светит {}", compass(b))).color(TEXT));
                                ui.label(theme::dim(height_words(h)));
                                ui.add_space(8.0);
                                ui.label(theme::faint("Диск луны на небе и тени героев\nповорачиваются вместе со светом"));
                                ui.add_space(8.0);
                                let r = ui.add_sized([150.0, 30.0], egui::Button::new("Собрать свет…"));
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
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("Туман").strong().size(15.0));
                        note(ui, AT_ONCE);
                    });
                    ui.label(theme::dim("Скрывает даль, делает ночь гуще"));
                    if fog["present"] != true {
                        ui.label(theme::dim("На карте тумана нет: даль видна до самого края"));
                        let r = ui.add_sized([200.0, 34.0], egui::Button::new("Добавить туман"));
                        theme::mark(ui.ctx(), "world:add:fog", r.rect);
                        if r.clicked() {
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
                        let r = slider(ui, "fog_start", "Где туман начинается", &mut v, 0.0..=8000.0, "у самых глаз", "вдали", false);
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
                    }

                    theme::rule(ui);
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("Небо").strong().size(15.0));
                        note(ui, "видно в игре после сборки карты");
                    });
                    ui.horizontal(|ui| {
                        let tex = sky.as_ref().and_then(|s| w.thumbs.get(s).cloned().flatten());
                        match &tex {
                            Some(t) => {
                                let r = ui.add(egui::Image::new(t).fit_to_exact_size(vec2(96.0, 96.0)).corner_radius(6));
                                theme::mark(ui.ctx(), "world:sky_thumb", r.rect);
                            }
                            None => {
                                let (r, _) = ui.allocate_exact_size(vec2(96.0, 96.0), Sense::hover());
                                ui.painter().rect_filled(r, 6, SURFACE);
                                ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, "нет картинки", egui::FontId::proportional(11.0), TEXT_FAINT);
                            }
                        }
                        ui.vertical(|ui| {
                            ui.label(egui::RichText::new(sky.clone().unwrap_or_else(|| "неба нет".into())).color(TEXT));
                            ui.label(theme::dim("Картинка неба вокруг карты: облака, звёзды, край земли"));
                            ui.add_space(6.0);
                            let r = ui.add_sized([170.0, 30.0], egui::Button::new(if w.sky_pick { "Скрыть выбор" } else { "Сменить небо…" }));
                            theme::mark(ui.ctx(), "world:sky_pick", r.rect);
                            if r.clicked() {
                                w.sky_pick = !w.sky_pick;
                            }
                        });
                    });
                    if w.sky_pick {
                        if skies.is_empty() {
                            ui.label(theme::dim("В подключённых играх и аддонах не нашлось ни одного неба"));
                        }
                        egui::Grid::new("world_skies").spacing(vec2(6.0, 6.0)).show(ui, |ui| {
                            for (i, s) in skies.iter().enumerate() {
                                let on = sky.as_deref() == Some(s.as_str());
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
                                let name: String = if s.chars().count() > 13 { s.chars().take(12).chain(std::iter::once('…')).collect() } else { s.clone() };
                                ui.painter().text(egui::pos2(r.center().x, r.bottom() - 9.0), egui::Align2::CENTER_CENTER, name, egui::FontId::proportional(11.0), if on { ACCENT } else { TEXT_DIM });
                                theme::mark(ui.ctx(), format!("world:sky:{s}"), r);
                                if resp.on_hover_text(s.as_str()).clicked() && !on {
                                    reqs.push(WorldReq { op: "sky".into(), sky: Some(s.clone()), ..Default::default() });
                                }
                                if i % 4 == 3 {
                                    ui.end_row();
                                }
                            }
                        });
                    }

                    theme::rule(ui);
                    theme::section(ui, "Что ещё есть на карте");
                    for code in ["disc", "shadow", "eye", "tint", "sky3d", "sound"] {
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
                            let extra = match code {
                                "sound" if present => format!(" — {} мест, {} видов", p["count"], p["kinds"].as_object().map(|o| o.len()).unwrap_or(0)),
                                "sky3d" if present => format!(" — в {} раз больше, {}", key(&p, "scale").unwrap_or("16"), if key(&p, "fogenable").is_some_and(|v| v.trim() != "0") { "с туманом" } else { "без тумана" }),
                                _ if !present => " — нет".to_string(),
                                _ => String::new(),
                            };
                            ui.label(egui::RichText::new(format!("{title}{extra}")).color(if present { TEXT } else { TEXT_DIM }));
                        });
                        ui.indent(code, |ui| {
                            ui.label(theme::faint(p["about"].as_str().unwrap_or("")));
                        });
                    }

                    theme::rule(ui);
                    let ov = info["overview"] == true;
                    let r = ui.add_sized([392.0, 40.0], egui::Button::new(egui::RichText::new(if ov { "Вернуться к прежнему виду" } else { "Весь мир — посмотреть карту целиком" }).size(14.5)).fill(if ov { theme::ACCENT_BG } else { SURFACE_HI }));
                    theme::mark(ui.ctx(), "world:overview", r.rect);
                    if r.on_hover_text("Камера улетает высоко над картой, туман на время убирается; второе нажатие возвращает как было").clicked() {
                        reqs.push(WorldReq { op: "overview".into(), on: Some(!ov), ..Default::default() });
                    }
                });
            });
        if let Some(r) = r {
            theme::mark(&ctx, "world:window", r.response.rect);
            // opened from the tool row: in front of whatever window was already up
            if !w.shown {
                ctx.move_to_top(r.response.layer_id);
            }
        }
        w.shown = open;
        if !open {
            w.open = false;
            if w.overview.is_some() {
                reqs.push(WorldReq { op: "overview".into(), on: Some(false), ..Default::default() });
            }
        }
    });
    if build {
        crate::buildjob::open_dialog();
    }
    let mut a = world.resource_mut::<Actions>();
    for r in reqs {
        a.push(Action::World(r));
    }
}
