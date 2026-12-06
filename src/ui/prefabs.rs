//! «Мои заготовки» in the catalogue: the list with pictures, the one in hand following the pointer, and the
//! «Запомнить как заготовку» window.

use bevy::prelude::*;
use bevy_egui::egui::{self, vec2};

use super::theme::{self, ACCENT, TEXT, TEXT_DIM};
use super::{Tool, UiState};
use crate::actions::{Action, Actions};
use crate::prefab::{Item, PrefabReq};
use crate::tools::UNITS_PER_M;

#[derive(Default)]
pub struct PrefabUi {
    /// The name being typed in «Запомнить как заготовку», while the window is open.
    pub ask: Option<String>,
    /// Where the next click puts the prefab in hand (Bevy).
    pub ghost: Option<Vec3>,
    /// The prefab being renamed and the name typed.
    renaming: Option<(String, String)>,
    /// The prefab a second «Удалить» click deletes.
    deleting: Option<String>,
    /// The prefab the name window writes over, when it was opened again after «Добавить в выделение».
    replace: Option<String>,
    /// Wires the piece would lose, asked about before it is saved.
    outside: Option<crate::prefab::Outside>,
}

fn size_text(i: &Item) -> String {
    let m = |v: f32| crate::names::num((v / UNITS_PER_M) as f64, 1);
    format!("{} × {} × {} м", m(i.size[0]), m(i.size[1]), m(i.size[2]))
}

fn parts_text(i: &Item) -> String {
    match (i.things, i.blocks) {
        (0, b) => format!("блоков {b}"),
        (t, 0) => format!("вещей {t}"),
        (t, b) => format!("вещей {t}, блоков {b}"),
    }
}

fn picture(ctx: &egui::Context, i: &Item) -> Option<egui::TextureHandle> {
    let key = egui::Id::new(("prefab_pic", i.slug.clone(), i.stamp));
    if let Some(t) = ctx.data(|d| d.get_temp::<Option<egui::TextureHandle>>(key)) {
        return t;
    }
    let t = std::fs::read(i.picture()).ok().and_then(|b| crate::icons::load_png(&b).ok()).map(|img| ctx.load_texture(format!("prefab_{}_{}", i.slug, i.stamp), img, egui::TextureOptions::LINEAR));
    ctx.data_mut(|d| d.insert_temp(key, t.clone()));
    t
}

/// The list in the side panel while «Мои заготовки» is the tool.
pub fn tool_panel(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, can_save: bool) {
    let list = crate::prefab::items();
    let held = match &u.tool {
        Tool::Prefab(s) => s.clone(),
        _ => String::new(),
    };
    theme::section(ui, "Мои заготовки");
    if list.is_empty() {
        ui.add(egui::Label::new(theme::dim("Здесь будут ваши заготовки. Выберите на карте вещи или блоки и нажмите в карточке «Сохранить как заготовку» — они запомнятся и встанут на любой карте.")).wrap());
    } else {
        ui.add(egui::Label::new(theme::faint(crate::cmds::fill("{mouse:left} по заготовке, потом по месту на земле или стене — встанет копия. R поворачивает её."))).wrap());
    }
    for i in list.iter() {
        let on = held == i.slug;
        let w = ui.available_width();
        let (r, resp) = ui.allocate_exact_size(vec2(w, 72.0), egui::Sense::click());
        let p = ui.painter();
        p.rect_filled(r, theme::RADIUS, if on { theme::ACCENT_BG } else if resp.hovered() { theme::SURFACE_HI } else { theme::SURFACE });
        p.rect_stroke(r, theme::RADIUS, egui::Stroke::new(1.0, if on { ACCENT } else { theme::LINE }), egui::StrokeKind::Inside);
        let pic = egui::Rect::from_min_size(r.min + vec2(4.0, 4.0), vec2(85.0, 64.0));
        match picture(ui.ctx(), i) {
            Some(t) => {
                p.image(t.id(), pic, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
            }
            None => {
                p.rect_filled(pic, 3.0, theme::SURFACE_HI);
            }
        }
        let x = pic.right() + 8.0;
        p.text(egui::pos2(x, r.top() + 8.0), egui::Align2::LEFT_TOP, &i.name, egui::FontId::proportional(13.5), TEXT);
        p.text(egui::pos2(x, r.top() + 28.0), egui::Align2::LEFT_TOP, parts_text(i), egui::FontId::proportional(11.5), TEXT_DIM);
        p.text(egui::pos2(x, r.top() + 44.0), egui::Align2::LEFT_TOP, size_text(i), egui::FontId::proportional(11.5), TEXT_DIM);
        theme::mark(ui.ctx(), format!("prefab:item:{}", i.slug), r);
        if resp.clicked() {
            u.tool = Tool::Prefab(if on { String::new() } else { i.slug.clone() });
            u.prefab.deleting = None;
        }
        if on {
            item_actions(ui, u, actions, i, can_save);
        }
        ui.add_space(4.0);
    }
    ui.add_space(4.0);
    ui.horizontal_wrapped(|ui| {
        let r = ui.button("Из файла…").on_hover_text("Добавить заготовку из файла .vmf: присланную кем-то или любую карту целиком");
        theme::mark(ui.ctx(), "prefab:import", r.rect);
        if r.clicked() {
            if let Some(path) = rfd::FileDialog::new().add_filter("Карта или заготовка", &["vmf"]).pick_file() {
                actions.push(Action::Prefab(PrefabReq::Import { path, name: None }));
            }
        }
        let r = ui.button("Папка с файлами").on_hover_text("Открыть папку, где лежат заготовки: файл .vmf можно отправить другому");
        theme::mark(ui.ctx(), "prefab:folder", r.rect);
        if r.clicked() {
            let d = crate::prefab::dir();
            let _ = std::fs::create_dir_all(&d);
            let _ = std::process::Command::new("explorer").arg(&d).spawn();
        }
    });
}

fn item_actions(ui: &mut egui::Ui, u: &mut UiState, actions: &mut Actions, i: &Item, can_save: bool) {
    if let Some((slug, buf)) = u.prefab.renaming.as_mut().filter(|(s, _)| *s == i.slug) {
        let mut done = false;
        ui.horizontal(|ui| {
            let r = ui.add(egui::TextEdit::singleline(buf).desired_width(ui.available_width() - 70.0));
            theme::mark(ui.ctx(), "prefab:rename:text", r.rect);
            let ok = ui.button("Готово");
            theme::mark(ui.ctx(), "prefab:rename:ok", ok.rect);
            if ok.clicked() || (r.lost_focus() && ui.input(|x| x.key_pressed(egui::Key::Enter))) {
                actions.push(Action::Prefab(PrefabReq::Rename { slug: slug.clone(), name: buf.clone() }));
                done = true;
            }
        });
        if done {
            u.prefab.renaming = None;
        }
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        let r = ui.small_button("Переименовать");
        theme::mark(ui.ctx(), "prefab:rename", r.rect);
        if r.clicked() {
            u.prefab.renaming = Some((i.slug.clone(), i.name.clone()));
        }
        let r = ui.add_enabled(can_save, egui::Button::new("Заменить выбранным").small()).on_hover_text("Запомнить под этим именем то, что выбрано на карте сейчас").on_disabled_hover_text("Сначала выберите на карте вещи или блоки");
        theme::mark(ui.ctx(), "prefab:replace", r.rect);
        if r.clicked() {
            actions.push(Action::Prefab(PrefabReq::Save { name: i.name.clone(), replace: Some(i.slug.clone()), keep_outside: false }));
        }
        let sure = u.prefab.deleting.as_deref() == Some(i.slug.as_str());
        let r = ui.small_button(if sure { "Точно удалить?" } else { "Удалить" });
        theme::mark(ui.ctx(), "prefab:delete", r.rect);
        if r.clicked() {
            if sure {
                actions.push(Action::Prefab(PrefabReq::Delete { slug: i.slug.clone() }));
                u.prefab.deleting = None;
                u.tool = Tool::Prefab(String::new());
            } else {
                u.prefab.deleting = Some(i.slug.clone());
            }
        }
        let r = ui.small_button("В файл…").on_hover_text("Сохранить заготовку в файл .vmf, чтобы отправить другому");
        theme::mark(ui.ctx(), "prefab:export", r.rect);
        if r.clicked() {
            if let Some(path) = rfd::FileDialog::new().set_file_name(format!("{}.vmf", i.slug)).add_filter("Заготовка", &["vmf"]).save_file() {
                actions.push(Action::Prefab(PrefabReq::Export { slug: i.slug.clone(), path }));
            }
        }
    });
}

/// «Запомнить как заготовку»: the name, then the files are written.
pub fn dialog(ctx: &egui::Context, u: &mut UiState, actions: &mut Actions) {
    if let Some(o) = crate::prefab::OUTSIDE.lock().unwrap().take() {
        u.prefab.outside = Some(o);
    }
    if let Some(o) = u.prefab.outside.take() {
        let mut keep = true;
        crate::ui::theme::fit_window(ctx, egui::Window::new("Связи с тем, чего нет в заготовке").id(egui::Id::new("prefab_outside")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]), egui::Id::new("prefab_outside")).show(ctx, |ui| {
            ui.set_width(380.0);
            for l in &o.links {
                ui.add(egui::Label::new(egui::RichText::new(crate::prefab::link_text(l)).color(TEXT)).wrap());
            }
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                let r = ui.button(format!("Добавить в выделение: ещё {} {}", o.more, crate::names::plural(o.more, "вещь", "вещи", "вещей"))).on_hover_text("Всё, к чему ведут связи, и дальше по цепочке");
                theme::mark(ui.ctx(), "prefab:outside:add", r.rect);
                if r.clicked() {
                    actions.push(Action::Prefab(PrefabReq::Include { names: o.links.iter().map(|l| l.target.clone()).collect() }));
                    u.prefab.ask = Some(o.name.clone());
                    u.prefab.replace = o.replace.clone();
                    keep = false;
                }
                let r = ui.button("Сохранить без них");
                theme::mark(ui.ctx(), "prefab:outside:keep", r.rect);
                if r.clicked() {
                    actions.push(Action::Prefab(PrefabReq::Save { name: o.name.clone(), replace: o.replace.clone(), keep_outside: true }));
                    keep = false;
                }
                if ui.button("Отмена").clicked() {
                    keep = false;
                }
            });
        });
        if keep {
            u.prefab.outside = Some(o);
        }
        return;
    }    if crate::prefab::asked() && u.prefab.ask.is_none() {
        u.prefab.ask = Some(String::new());
    }
    let Some(mut name) = u.prefab.ask.take() else { return };
    let mut open = true;
    let mut close = false;
    egui::Window::new("Запомнить как заготовку").id(egui::Id::new("prefab_save")).collapsible(false).resizable(false).open(&mut open).anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
        ui.set_width(340.0);
        ui.add(egui::Label::new(theme::dim("Выбранное запомнится вместе с проводами между частями. Заготовка появится в каталоге, в «Моих заготовках», и встанет на любой карте.")).wrap());
        ui.add_space(6.0);
        let r = ui.add(egui::TextEdit::singleline(&mut name).hint_text("Например: Пост охраны").desired_width(f32::INFINITY));
        theme::mark(ui.ctx(), "prefab:name", r.rect);
        if !r.has_focus() && name.is_empty() {
            r.request_focus();
        }
        let enter = r.lost_focus() && ui.input(|x| x.key_pressed(egui::Key::Enter));
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let ok = ui.add_enabled(!name.trim().is_empty(), egui::Button::new("Запомнить"));
            theme::mark(ui.ctx(), "prefab:save", ok.rect);
            if ok.clicked() || (enter && !name.trim().is_empty()) {
                actions.push(Action::Prefab(PrefabReq::Save { name: name.trim().to_string(), replace: u.prefab.replace.take(), keep_outside: false }));
                close = true;
            }
            if ui.button("Отмена").clicked() {
                close = true;
            }
        });
    });
    if open && !close {
        u.prefab.ask = Some(name);
    }
}

/// The prefab in hand stands where the pointer meets the ground or a face; a click puts a copy there.
pub fn viewport(world: &mut World, hit: Option<(Vec3, Vec3)>, clicked: bool, yaw: f32) {
    let slug = match &world.resource::<UiState>().tool {
        Tool::Prefab(s) if !s.is_empty() => s.clone(),
        _ => {
            world.resource_mut::<UiState>().prefab.ghost = None;
            return;
        }
    };
    world.resource_mut::<UiState>().prefab.ghost = hit.map(|h| h.0);
    let Some((p, _)) = hit.filter(|_| clicked) else { return };
    let s = crate::scene::to_source(p);
    world.resource_mut::<Actions>().push(Action::Prefab(PrefabReq::Place { slug, at: [s[0] as f64, s[1] as f64, s[2] as f64], yaw: yaw as f64 }));
}

/// Its blocks as boxes and its things as dots, turned as it will stand.
pub fn draw_ghost(g: &mut Gizmos, u: &UiState, yaw: f32) {
    let (Tool::Prefab(slug), Some(o)) = (&u.tool, u.prefab.ghost) else { return };
    let list = crate::prefab::items();
    let Some(i) = list.iter().find(|i| &i.slug == slug) else { return };
    let c = Color::srgb(1.0, 0.82, 0.2);
    let (cs, sn) = (yaw.to_radians().cos(), yaw.to_radians().sin());
    let turn = |p: [f32; 3]| -> Vec3 {
        let s = [p[0] * cs - p[1] * sn, p[0] * sn + p[1] * cs, p[2]];
        o + Vec3::from_array(crate::scene::to_bevy32(s))
    };
    for (lo, hi) in &i.boxes {
        let k = [[lo[0], lo[1]], [hi[0], lo[1]], [hi[0], hi[1]], [lo[0], hi[1]]];
        for n in 0..4 {
            let (a, b) = (k[n], k[(n + 1) % 4]);
            g.line(turn([a[0], a[1], lo[2]]), turn([b[0], b[1], lo[2]]), c);
            g.line(turn([a[0], a[1], hi[2]]), turn([b[0], b[1], hi[2]]), c);
            g.line(turn([a[0], a[1], lo[2]]), turn([a[0], a[1], hi[2]]), c);
        }
    }
    for p in &i.points {
        g.sphere(Isometry3d::from_translation(turn(*p)), 6.0, c);
    }
    g.arrow(o, o + crate::scene::view_dir(0.0, yaw) * 48.0, c.with_alpha(0.7));
}

pub fn report(u: &UiState) -> serde_json::Value {
    serde_json::json!({"held": match &u.tool { Tool::Prefab(s) => Some(s.clone()), _ => None }, "ghost": u.prefab.ghost.map(crate::scene::to_source), "asking": u.prefab.ask.is_some(), "count": crate::prefab::items().len()})
}
