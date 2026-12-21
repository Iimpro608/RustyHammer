//! The «Наклейка» tool: a picture chosen on the card, a press on a wall, floor or ground lays it there, a drag
//! while pressed sets its size, and the knob above the chosen picture turns it.

use std::sync::Arc;

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use super::{Tool, UiState, prop, theme};
use crate::actions::{Action, Actions};
use crate::decal::{self, DecalReq, Quad};
use crate::editor::{Editor, Selection, ViewState};
use crate::scene::{to_bevy, to_source};

type V3 = [f64; 3];

/// Pictures shown on the card at once; the search narrows the rest.
const SHOWN: usize = 60;

#[derive(Default)]
pub struct DecalUi {
    pub material: String,
    pub query: String,
    pub angle: f64,
    all: Vec<String>,
    all_rev: Option<u64>,
    drag: Option<Drag>,
    turn: Option<u64>,
    pub stroke: u64,
    sel: Option<Sel>,
    sel_key: Option<(u64, u64)>,
    pub last: Option<String>,
    preview: Option<[V3; 4]>,
    /// The «Окна» shelf is shown above the pictures.
    pub shelf: bool,
}

impl DecalUi {
    /// The decal being dragged or turned and the one selected go; the material and angle stay.
    pub fn drop_held(&mut self) {
        self.drag = None;
        self.turn = None;
        self.sel = None;
        self.sel_key = None;
        self.preview = None;
    }

    /// A picture being laid or sized under the left button, or turned by its knob.
    pub fn held(&self) -> bool {
        self.drag.is_some() || self.turn.is_some()
    }
}

#[derive(Clone)]
struct Drag {
    from: V3,
    dir: V3,
    p: V3,
    n: V3,
    natural: [f64; 2],
    half: Option<[f64; 2]>,
}

#[derive(Clone)]
struct Sel {
    id: u64,
    q: Quad,
    lost: bool,
    point: bool,
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn mul(a: V3, s: f64) -> V3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn src(v: Vec3) -> V3 {
    let s = to_source(v);
    [s[0] as f64, s[1] as f64, s[2] as f64]
}

fn bevy(p: V3) -> Vec3 {
    Vec3::from_array(to_bevy(p))
}

fn on_plane(at: V3, n: V3, o: V3, d: V3) -> Option<V3> {
    let dn = dot(n, d);
    if dn.abs() < 1e-6 {
        return None;
    }
    let t = dot(n, sub(at, o)) / dn;
    (t > 0.0).then(|| add(o, mul(d, t)))
}

/// The turning knob: above the picture's top edge.
fn knob(q: &Quad) -> V3 {
    let [w, h] = q.half();
    add(q.o, mul(q.v, h + (0.3 * w.max(h)).max(6.0)))
}

fn wrap(a: f64) -> f64 {
    let a = (a + 180.0).rem_euclid(360.0) - 180.0;
    if a <= -180.0 { a + 360.0 } else { a }
}

fn metres(u: f64) -> String {
    format!("{:.2}", u / crate::tools::UNITS_PER_M as f64).replace('.', ",")
}

/// The one picture selected, read again when the map changes.
fn refresh_sel(world: &mut World) {
    let one = {
        let s = &world.resource::<Selection>().ids;
        (s.len() == 1).then(|| *s.iter().next().unwrap())
    };
    let rev = world.resource::<Editor>().revision;
    let key = one.map(|id| (id, rev));
    if world.resource::<UiState>().decal.sel_key == key && key.is_some() {
        return;
    }
    let sel = one.and_then(|id| {
        let ed = world.resource::<Editor>();
        let e = ed.doc.get(id)?;
        let point = e.class().eq_ignore_ascii_case(decal::POINT);
        let q = decal::preview(world, id).cloned().or_else(|| decal::quad(e))?;
        let lost = !point && decal::lost(&q, &decal::side_ids(ed));
        Some(Sel { id, q, lost, point })
    });
    let mut u = world.resource_mut::<UiState>();
    u.decal.sel = sel;
    u.decal.sel_key = key.filter(|_| u.decal.sel.is_some());
}

fn press(world: &mut World, o: V3, d: V3) {
    if let Some(s) = world.resource::<UiState>().decal.sel.clone().filter(|s| !s.point) {
        let k = sub(knob(&s.q), o);
        let along = dot(k, d);
        let off = cross(k, d);
        if along > 0.0 && dot(off, off).sqrt() < (0.025 * along).max(3.0) {
            let mut u = world.resource_mut::<UiState>();
            u.decal.stroke += 1;
            u.decal.turn = Some(s.id);
            return;
        }
    }
    let pic = decal::hit_overlay(world, o, d, &world.resource::<ViewState>().hidden);
    let surf = decal::spot(world, o, d);
    if let Some((id, t)) = pic {
        if surf.as_ref().is_none_or(|s| t <= s.t + 2.0) {
            world.resource_mut::<Selection>().ids = [id].into_iter().collect();
            world.resource_mut::<UiState>().decal.last = None;
            return;
        }
    }
    let Some(s) = surf else {
        world.resource_mut::<UiState>().decal.last = Some("Наведите на стену, пол или землю".into());
        return;
    };
    let m = world.resource::<UiState>().decal.material.clone();
    if m.is_empty() {
        world.resource_mut::<UiState>().decal.last = Some("Сначала выберите картинку справа".into());
        return;
    }
    if !crate::brushes::ensure_material(world, &m) {
        world.resource_mut::<UiState>().decal.last = Some(format!("Картинки «{m}» нет"));
        return;
    }
    let natural = decal::natural_half(world, &m);
    let mut u = world.resource_mut::<UiState>();
    u.decal.drag = Some(Drag { from: o, dir: d, p: s.p, n: s.n, natural, half: None });
    u.decal.last = None;
}

pub fn viewport(world: &mut World, ray: Option<(Vec2, Ray3d)>, over_ui: bool, buttons: &ButtonInput<MouseButton>, ctrl: bool) {
    refresh_sel(world);
    if super::flyhold::cancels(world) {
        let mut u = world.resource_mut::<UiState>();
        if u.decal.drag.is_some() || u.decal.turn.is_some() {
            u.decal.drag = None;
            u.decal.turn = None;
            u.decal.preview = None;
            return;
        }
    }
    let Some((_, r)) = ray else {
        // released off the viewport: a turn ends where it is, a picture being laid goes down at the size it had
        if buttons.just_released(MouseButton::Left) {
            let (drag, m, angle) = {
                let mut u = world.resource_mut::<UiState>();
                u.decal.turn = None;
                u.decal.preview = None;
                (u.decal.drag.take(), u.decal.material.clone(), u.decal.angle)
            };
            if let Some(dr) = drag {
                world.resource_mut::<Actions>().push(Action::Decal(DecalReq { op: "place".into(), material: Some(m), from: Some(dr.from), dir: Some(dr.dir), size: dr.half, angle: Some(angle), ..Default::default() }));
            }
        }
        return;
    };
    let (o, d) = (src(r.origin), src(*r.direction));
    if buttons.just_pressed(MouseButton::Left) && !over_ui {
        press(world, o, d);
    }
    if let Some(id) = world.resource::<UiState>().decal.turn {
        let sel = world.resource::<UiState>().decal.sel.clone().filter(|s| s.id == id);
        if let Some(p) = sel.as_ref().and_then(|s| on_plane(s.q.o, s.q.n, o, d)) {
            let s = sel.unwrap();
            let (u0, v0) = decal::axes(s.q.n, 0.0);
            let rel = sub(p, s.q.o);
            // the knob stands on the picture's up: the pointer's direction is the new up, a quarter turn from U
            let mut a = dot(rel, v0).atan2(dot(rel, u0)).to_degrees() - 90.0;
            if !ctrl {
                a = (a / 15.0).round() * 15.0;
            }
            let a = wrap(a);
            if (wrap(a - s.q.angle())).abs() > 0.01 {
                let stroke = world.resource::<UiState>().decal.stroke;
                world.resource_mut::<Actions>().push(Action::Decal(DecalReq { op: "shape".into(), overlay: Some(id), angle: Some(a), stroke: Some(stroke), ..Default::default() }));
            }
        }
        if buttons.just_released(MouseButton::Left) {
            world.resource_mut::<UiState>().decal.turn = None;
        }
        return;
    }
    let Some(mut dr) = world.resource::<UiState>().decal.drag.clone() else { return };
    let angle = world.resource::<UiState>().decal.angle;
    if let Some(p) = on_plane(dr.p, dr.n, o, d) {
        let (u, v) = decal::axes(dr.n, angle);
        let rel = sub(p, dr.p);
        let long = dot(rel, u).abs().max(dot(rel, v).abs()).round();
        let [w, h] = dr.natural;
        dr.half = (long >= 4.0).then(|| if w >= h { [long, (long * h / w).round().max(decal::MIN_HALF)] } else { [(long * w / h).round().max(decal::MIN_HALF), long] });
    }
    let q = decal::shaped(dr.p, dr.n, dr.half.unwrap_or(dr.natural), angle, "", Vec::new());
    if buttons.just_released(MouseButton::Left) {
        let m = world.resource::<UiState>().decal.material.clone();
        {
            let mut u = world.resource_mut::<UiState>();
            u.decal.drag = None;
            u.decal.preview = None;
        }
        world.resource_mut::<Actions>().push(Action::Decal(DecalReq { op: "place".into(), material: Some(m), from: Some(dr.from), dir: Some(dr.dir), size: dr.half, angle: Some(angle), ..Default::default() }));
        return;
    }
    let mut u = world.resource_mut::<UiState>();
    u.decal.preview = Some(q.corners());
    u.decal.drag = Some(dr);
}

/// The picture being laid, and the chosen one with its turning knob.
pub fn draw(mut g: Gizmos, mut u: ResMut<UiState>) {
    if u.tool != Tool::Decal {
        if u.decal.drag.is_some() || u.decal.turn.is_some() || u.decal.preview.is_some() {
            u.decal.drag = None;
            u.decal.turn = None;
            u.decal.preview = None;
        }
        return;
    }
    let lift = |p: V3, n: V3| bevy(add(p, mul(n, 1.0)));
    if let (Some(c), Some(d)) = (&u.decal.preview, &u.decal.drag) {
        let mut strip: Vec<Vec3> = c.iter().map(|p| lift(*p, d.n)).collect();
        strip.push(strip[0]);
        g.linestrip(strip, Color::srgb(0.45, 0.95, 0.55));
    }
    if let Some(s) = &u.decal.sel {
        let col = if s.lost { Color::srgb(1.0, 0.45, 0.35) } else { Color::srgb(0.35, 0.75, 1.0) };
        let c = s.q.corners();
        let mut strip: Vec<Vec3> = c.iter().map(|p| lift(*p, s.q.n)).collect();
        strip.push(strip[0]);
        g.linestrip(strip, col);
        if s.point {
            return;
        }
        let k = knob(&s.q);
        let top = add(s.q.o, mul(s.q.v, s.q.half()[1]));
        g.line(lift(top, s.q.n), lift(k, s.q.n), col);
        let r = (0.06 * s.q.half()[0].max(s.q.half()[1])).max(2.0);
        let ring: Vec<Vec3> = (0..=16).map(|i| {
            let a = i as f64 / 16.0 * std::f64::consts::TAU;
            lift(add(k, add(mul(s.q.u, r * a.cos()), mul(s.q.v, r * a.sin()))), s.q.n)
        }).collect();
        g.linestrip(ring, col);
    }
}

/// The size by the pointer while laying, and the tool's state for the `ui` command.
pub fn overlay(mut contexts: EguiContexts, u: Res<UiState>, mut actions: ResMut<Actions>) {
    if u.tool != Tool::Decal {
        return;
    }
    if actions.ui_report.is_object() {
        let s = u.decal.sel.as_ref();
        actions.ui_report["decal"] = serde_json::json!({
            "material": u.decal.material, "angle": u.decal.angle, "last": u.decal.last,
            "dragging": u.decal.drag.is_some(), "half": u.decal.drag.as_ref().and_then(|d| d.half), "turning": u.decal.turn.is_some(),
            "selected": s.map(|s| s.id), "lost": s.map(|s| s.lost), "shown": u.decal.all.len(),
        });
    }
    if u.over_ui {
        return;
    }
    let Ok(ctx) = contexts.ctx_mut() else { return };
    let Some(c) = u.cursor else { return };
    let text = match (&u.decal.drag, &u.decal.last) {
        (Some(d), _) => {
            let [w, h] = d.half.unwrap_or(d.natural);
            format!("{} × {} м{}", metres(2.0 * w), metres(2.0 * h), if d.half.is_none() { " — обычный размер" } else { "" })
        }
        (None, Some(l)) => l.clone(),
        (None, None) if u.decal.turn.is_some() => "Поворот; Ctrl — без шага".into(),
        _ => return,
    };
    let zoom = u.zoom.max(0.1);
    theme::cursor_hint(ctx, "decal_hint", egui::pos2(c.x / zoom, c.y / zoom), text, theme::TEXT, "decal:hint");
}

fn short(m: &str) -> &str {
    m.rsplit('/').next().unwrap_or(m)
}

fn push_json(actions: &mut Actions, v: serde_json::Value) {
    if let Ok(a) = serde_json::from_value::<Action>(v) {
        actions.push(a);
    }
}

/// «Окна»: window pictures drawn by the editor and one's own pictures made «для наклейки или окна».
fn shelf(ui: &mut egui::Ui, u: &mut UiState, f: &mut crate::faces::FaceUi, vfs: &Arc<crate::vfs::Vfs>, actions: &mut Actions) {
    ui.horizontal(|ui| {
        let r = ui.selectable_label(u.decal.shelf, "Окна и свои картинки");
        theme::mark(ui.ctx(), "decal:shelf", r.rect);
        if r.on_hover_text("Окно на стене без проёма: дом не рисует комнату за ним — это быстрее в игре").clicked() {
            u.decal.shelf = !u.decal.shelf;
            if u.decal.shelf {
                push_json(actions, serde_json::json!({"cmd": "assets", "op": "windows"}));
            }
        }
        let b = ui.button("Своя картинка…").on_hover_text("PNG или JPG с диска станет наклейкой: окно, вывеска, пятно. Картинку можно и перетащить в окно редактора.");
        theme::mark(ui.ctx(), "decal:own_picture", b.rect);
        if b.clicked() {
            crate::content::shared().sticker_next = true;
            push_json(actions, serde_json::json!({"cmd": "assets", "op": "pick_picture"}));
        }
        let b = ui.button("Вставить из буфера").on_hover_text(crate::cmds::fill("Картинка, скопированная в браузере, снимок экрана или файл картинки из папки станет наклейкой. То же — {key:edit.paste}"));
        theme::mark(ui.ctx(), "decal:paste_picture", b.rect);
        if b.clicked() {
            push_json(actions, serde_json::json!({"cmd": "assets", "op": "paste_picture", "sticker": true}));
        }
    });
    if !u.decal.shelf {
        return;
    }
    let mine: Vec<String> = u.decal.all.iter().filter(|m| m.starts_with("overlays/mytex_") || vfs.library_pack(&format!("materials/{m}.vmt")).is_some()).cloned().collect();
    if mine.is_empty() {
        ui.label(theme::dim("Рисую окна…"));
        return;
    }
    let cur = u.decal.material.clone();
    let mut chosen = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
        for m in &mine {
            ui.vertical(|ui| {
                ui.set_width(64.0);
                let tex = f.thumb(ui.ctx(), vfs, m);
                let title = crate::content::material_title(m).unwrap_or_else(|| short(m).to_string());
                let r = crate::faces::swatch(ui, tex, 64.0).on_hover_text(format!("{title}\n{m}"));
                if *m == cur {
                    ui.painter().rect_stroke(r.rect.expand(1.0), 3.0, egui::Stroke::new(2.0, theme::ACCENT), egui::StrokeKind::Outside);
                }
                theme::mark(ui.ctx(), format!("decal:shelf:{m}"), r.rect);
                ui.add(egui::Label::new(theme::faint(title)).truncate());
                if super::cutout::taken(&r) {
                    chosen = Some(m.clone());
                }
            });
        }
    });
    if let Some(m) = chosen {
        if let Some(id) = u.decal.sel.as_ref().map(|s| s.id) {
            actions.push(Action::Decal(DecalReq { op: "shape".into(), overlay: Some(id), material: Some(m.clone()), ..Default::default() }));
        }
        u.decal.material = m;
    }
}

/// The card: the chosen picture's size and turn, and the pictures to choose from.
pub fn card(ui: &mut egui::Ui, u: &mut UiState, f: &mut crate::faces::FaceUi, vfs: &Arc<crate::vfs::Vfs>, actions: &mut Actions) {
    let rev = crate::content::rev() ^ (crate::content::library::rev() << 32);
    if u.decal.all_rev != Some(rev) {
        u.decal.all = decal::materials(vfs);
        u.decal.all_rev = Some(rev);
        if u.decal.material.is_empty() {
            u.decal.material = u.decal.all.first().cloned().unwrap_or_default();
        }
    }
    let frame = prop::frame();
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        prop::title(ui, "Наклейка");
        if let Some(s) = u.decal.sel.as_ref().filter(|s| s.point) {
            prop::section(ui, &format!("Выбрана: {}", short(&s.q.material)));
            prop::note(ui, "Выберите другую картинку ниже или переместите наклейку инструментом «Двигать». Размер задаёт сама картинка, поворот зависит от стены или пола.");
        } else {
            prop::note(ui, "Выберите картинку и нажмите {mouse:left} по стене, полу или земле. Не отпуская, потяните — так задаётся размер. Кружок над выбранной наклейкой поворачивает её.");
        }
        if let Some(s) = u.decal.sel.clone().filter(|s| !s.point) {
            prop::section(ui, &format!("Выбрана: {}", short(&s.q.material)));
            if s.lost {
                prop::warn(ui, "Стены или пола под ней больше нет — в игре её не будет.");
                prop::buttons(ui, |ui| {
                    let r = ui.button("Прикрепить заново");
                    theme::mark(ui.ctx(), "decal:reattach", r.rect);
                    if r.clicked() {
                        actions.push(Action::Decal(DecalReq { op: "reattach".into(), overlay: Some(s.id), ..Default::default() }));
                    }
                });
            }
            let [w, h] = s.q.half();
            let k = crate::tools::UNITS_PER_M as f64;
            let (mut wm, mut hm, mut a) = (2.0 * w / k, 2.0 * h / k, s.q.angle().round());
            let mut size: Option<[f64; 2]> = None;
            let mut turn: Option<f64> = None;
            let (id, owner) = (s.id, super::typing::Owner::Ent(s.id));
            let resize = move |half: [f64; 2]| Some(Action::Decal(DecalReq { op: "shape".into(), overlay: Some(id), size: Some(half), ..Default::default() }));
            prop::row(ui, "Ширина", "", |ui| {
                let t = prop::typed_field(ui, "decal:width", owner, &mut wm, 0.08..=39.0, 0.01, 2, " м", move |x| resize([x * k / 2.0, h * (x * k / 2.0) / w.max(0.01)]));
                if t.resp.drag_started() {
                    u.decal.stroke += 1;
                }
                if !t.typing && t.resp.changed() {
                    size = Some([wm * k / 2.0, h * (wm * k / 2.0) / w.max(0.01)]);
                }
            });
            prop::row(ui, "Высота", "", |ui| {
                let t = prop::typed_field(ui, "decal:height", owner, &mut hm, 0.08..=39.0, 0.01, 2, " м", move |x| resize([w, x * k / 2.0]));
                if t.resp.drag_started() {
                    u.decal.stroke += 1;
                }
                if !t.typing && t.resp.changed() {
                    size = Some([w, hm * k / 2.0]);
                }
            });
            prop::row(ui, "Поворот", "", |ui| {
                let r = prop::slider(ui, "decal:angle", &mut a, -180.0..=180.0, 1.0, "°");
                if r.drag_started() {
                    u.decal.stroke += 1;
                }
                if r.changed() {
                    turn = Some(a);
                }
            });
            if size.is_some() || turn.is_some() {
                actions.push(Action::Decal(DecalReq { op: "shape".into(), overlay: Some(s.id), size, angle: turn, stroke: Some(u.decal.stroke), ..Default::default() }));
            }
        }
        prop::section(ui, "Картинка");
        shelf(ui, u, f, vfs, actions);
        ui.add_space(6.0);
        let r = ui.add(egui::TextEdit::singleline(&mut u.decal.query).hint_text("Поиск картинки").desired_width(f32::INFINITY));
        theme::mark(ui.ctx(), "decal:search", r.rect);
        let q = u.decal.query.trim().to_lowercase();
        let list: Vec<String> = u.decal.all.iter().filter(|m| q.is_empty() || m.contains(&q)).cloned().collect();
        if list.is_empty() {
            ui.label(theme::dim(if u.decal.all.is_empty() { "В игре и подключённых папках нет картинок для наклеек" } else { "Ничего не нашлось" }));
            return;
        }
        let sel = u.decal.sel.as_ref().map(|s| s.id);
        let cur = u.decal.material.clone();
        let mut chosen: Option<String> = None;
        egui::ScrollArea::vertical().id_salt("decal_list").max_height(ui.available_height().max(160.0)).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                for m in list.iter().take(SHOWN) {
                    let tex = f.thumb(ui.ctx(), vfs, m);
                    let r = crate::faces::swatch(ui, tex, 56.0).on_hover_text(m.as_str());
                    if *m == cur {
                        ui.painter().rect_stroke(r.rect.expand(1.0), 3.0, egui::Stroke::new(2.0, theme::ACCENT), egui::StrokeKind::Outside);
                    }
                    theme::mark(ui.ctx(), format!("decal:mat:{m}"), r.rect);
                    if super::cutout::taken(&r) {
                        chosen = Some(m.clone());
                    }
                }
            });
            if list.len() > SHOWN {
                ui.label(theme::dim(format!("Показаны {SHOWN} из {} — уточните поиск", list.len())));
            }
        });
        if let Some(m) = chosen {
            if let Some(id) = sel {
                actions.push(Action::Decal(DecalReq { op: "shape".into(), overlay: Some(id), material: Some(m.clone()), ..Default::default() }));
            }
            u.decal.material = m;
        }
    });
}
