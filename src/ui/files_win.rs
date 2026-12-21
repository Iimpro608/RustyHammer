//! «Проект» and «Копии карты»: the windows behind the File menu that need a map open.

use std::time::{Duration, Instant};

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use super::theme::{self, ACCENT, TEXT_DIM};
use crate::actions::{Action, Actions};
use crate::app::history::{self, BackupsReq, Copy, Diffs};
use crate::app::project::{self, Kind, MountKind, ProjectReq, ProjectState};
use crate::app::time;
use crate::icons::{Icon, IconSet};

#[derive(Default)]
pub struct Win {
    /// Text being typed into a field, by field, until Enter or leaving it.
    edits: std::collections::HashMap<String, String>,
    copies: Vec<Copy>,
    confirm: Option<Copy>,
}

fn size(b: u64) -> String {
    if b >= 1 << 20 { format!("{:.1} МБ", b as f64 / 1048576.0) } else { format!("{} КБ", b.div_ceil(1024)) }
}

/// A one-line path field: shows the project's own spelling, the absolute path under it, and sends a change
/// when Enter is pressed or the field is left.
fn path_field(ui: &mut egui::Ui, w: &mut Win, id: &str, value: &str, abs: Option<String>, found: Option<bool>, pick: Option<&str>, actions: &mut Actions, send: impl FnOnce(String) -> ProjectReq) {
    ui.horizontal(|ui| {
        let buf = w.edits.entry(id.to_string()).or_insert_with(|| value.to_string());
        let r = ui.add(egui::TextEdit::singleline(buf).desired_width(330.0).hint_text("не задано"));
        theme::mark(ui.ctx(), format!("project:{id}"), r.rect);
        if r.lost_focus() {
            let v = buf.clone();
            w.edits.remove(id);
            if v != value {
                actions.push(Action::Project(send(v)));
            }
        } else if !r.has_focus() && buf != value {
            *buf = value.to_string();
        }
        if let Some(p) = pick {
            let b = ui.button("Выбрать…");
            theme::mark(ui.ctx(), format!("project:{id}:pick"), b.rect);
            if b.clicked() {
                actions.push(Action::Project(ProjectReq::Pick { what: p.to_string() }));
            }
        }
    });
    if let Some(a) = abs.filter(|a| !a.is_empty()) {
        let mark = match found {
            Some(true) => "",
            Some(false) => " — нет на диске",
            None => "",
        };
        let t = theme::faint(format!("{a}{mark}"));
        ui.label(if found == Some(false) { t.color(theme::WARN) } else { t });
    }
}

fn project_window(ctx: &egui::Context, icons: &IconSet, w: &mut Win, st: &mut ProjectState, actions: &mut Actions, map: Option<&std::path::Path>, kits: &[String], dirty: bool) {
    if !st.show {
        return;
    }
    let mut open = true;
    let Some(l) = st.cur.clone() else {
        st.show = false;
        return;
    };
    let info = project::json_of(&l, map, &st.loaded_key);
    egui::Window::new("Проект").constrain_to(crate::ui::theme::work_rect()).id(egui::Id::new("app_project")).open(&mut open).collapsible(false).default_size(crate::ui::theme::fit_size([470.0, 640.0])).default_pos(egui::pos2(260.0, 70.0)).show(ctx, |ui| {
        let h = (ctx.content_rect().height() - 150.0).max(200.0);
        egui::ScrollArea::vertical().max_height(h).min_scrolled_height(h.min(620.0)).show(ui, |ui| {
            ui.set_width(460.0);
            let what = match l.kind {
                Kind::Found => "файл проекта рядом с картой",
                Kind::Private => "своя настройка карты (в папке программы)",
            };
            ui.label(theme::dim(what));
            ui.label(theme::faint(if l.exists { l.file.display().to_string() } else { format!("{} — запишется при первой правке", l.file.display()) }));

            theme::section(ui, "Название");
            path_field(ui, w, "name", &l.proj.name, None, None, None, actions, |v| ProjectReq::Set { name: Some(v), game: None, game_content: None, output: None, tools: None, map: None });

            theme::section(ui, "Игра");
            let game_abs = info["game_abs"].as_str().map(str::to_string);
            let found = info["game_found"].as_bool();
            path_field(ui, w, "game", &l.proj.game, game_abs.or(Some("Garry's Mod не найден".into())), found, Some("game"), actions, |v| ProjectReq::Set { name: None, game: Some(v), game_content: None, output: None, tools: None, map: None });
            if l.proj.game.is_empty() {
                ui.label(theme::faint("Пусто — папка игры ищется в библиотеках Steam"));
            }
            ui.horizontal(|ui| {
                let b = ui.button("Найти через Steam");
                theme::mark(ui.ctx(), "project:detect", b.rect);
                if b.clicked() {
                    actions.push(Action::Project(ProjectReq::Detect { apply: true }));
                }
                let mut gc = l.proj.game_content;
                let c = ui.checkbox(&mut gc, "Брать контент игры").on_hover_text("После подключений: garrysmod, его аддоны, затем архивы VPK игры");
                theme::mark(ui.ctx(), "project:game_content", c.rect);
                if c.changed() {
                    actions.push(Action::Project(ProjectReq::Set { name: None, game: None, game_content: Some(gc), output: None, tools: None, map: None }));
                }
            });

            theme::section(ui, "Подключения — по порядку поиска");
            if l.proj.mounts.is_empty() {
                ui.label(theme::faint("Нет: только контент игры"));
            }
            let n = l.proj.mounts.len();
            for (i, m) in info["mounts"].as_array().cloned().unwrap_or_default().iter().enumerate() {
                ui.horizontal(|ui| {
                    let mut on = m["on"].as_bool().unwrap_or(true);
                    let c = ui.checkbox(&mut on, "").on_hover_text(if on { "Выключить, не убирая" } else { "Включить" });
                    theme::mark(ui.ctx(), format!("project:mount:{i}:on"), c.rect);
                    if c.changed() {
                        actions.push(Action::Project(ProjectReq::MountToggle { index: i, on: Some(on) }));
                    }
                    let kind = l.proj.mounts[i].kind.label();
                    ui.label(egui::RichText::new(kind).color(if on { ACCENT } else { TEXT_DIM }).size(12.5));
                    let p = egui::RichText::new(m["path"].as_str().unwrap_or("")).color(if on { theme::TEXT } else { TEXT_DIM });
                    ui.scope(|ui| {
                        ui.set_max_width((ui.available_width() - 96.0).max(60.0));
                        ui.add(egui::Label::new(p).truncate()).on_hover_text(m["abs"].as_str().unwrap_or(""));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let x = theme::icon_button_sized(ui, icons, Icon::Close, "Убрать из проекта", false, true, 22.0);
                        theme::mark(ui.ctx(), format!("project:mount:{i}:remove"), x.rect);
                        if x.clicked() {
                            actions.push(Action::Project(ProjectReq::MountRemove { index: i }));
                        }
                        let d = theme::icon_button_sized(ui, icons, Icon::Down, "Искать позже", false, i + 1 < n, 22.0);
                        theme::mark(ui.ctx(), format!("project:mount:{i}:down"), d.rect);
                        if d.clicked() {
                            actions.push(Action::Project(ProjectReq::MountMove { index: i, to: i + 1 }));
                        }
                        let u = theme::icon_button_sized(ui, icons, Icon::Up, "Искать раньше", false, i > 0, 22.0);
                        theme::mark(ui.ctx(), format!("project:mount:{i}:up"), u.rect);
                        if u.clicked() {
                            actions.push(Action::Project(ProjectReq::MountMove { index: i, to: i - 1 }));
                        }
                    });
                });
                if m["found"].as_bool() == Some(false) {
                    ui.label(theme::faint(format!("{} — нет на диске", m["abs"].as_str().unwrap_or(""))).color(theme::WARN));
                }
            }
            ui.horizontal_wrapped(|ui| {
                ui.label(theme::faint("Добавить:"));
                for k in [MountKind::Folder, MountKind::Vpk, MountKind::Gma, MountKind::Addons, MountKind::MountCfg] {
                    let code = serde_json::to_value(k).ok().and_then(|v| v.as_str().map(str::to_string)).unwrap_or_default();
                    let b = ui.small_button(k.label());
                    theme::mark(ui.ctx(), format!("project:add:{code}"), b.rect);
                    if b.clicked() {
                        actions.push(Action::Project(ProjectReq::Pick { what: code }));
                    }
                }
            });
            if info["content_changed"].as_bool() == Some(true) {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Контент изменён — карта видит старый").color(theme::WARN).size(12.5));
                    let b = ui.add_enabled(!dirty, egui::Button::new("Перечитать карту"));
                    let b = if dirty { b.on_disabled_hover_text("Сначала сохраните карту") } else { b };
                    theme::mark(ui.ctx(), "project:apply", b.rect);
                    if b.clicked() {
                        actions.push(Action::Project(ProjectReq::Apply));
                    }
                });
            }

            theme::section(ui, "Инструменты сборки");
            for (k, label) in project::TOOL_NAMES {
                ui.label(theme::dim(label));
                let t = &info["tools"][k];
                let v = t["path"].as_str().unwrap_or("").to_string();
                let abs = t["abs"].as_str().map(str::to_string);
                let found = abs.as_ref().map(|a| std::path::Path::new(a).is_file());
                let key = k.to_string();
                path_field(ui, w, &format!("tool:{k}"), &v, abs, found, Some(&format!("tool:{k}")), actions, move |v| ProjectReq::Set {
                    name: None,
                    game: None,
                    game_content: None,
                    output: None,
                    tools: Some([(key, v)].into_iter().collect()),
                    map: None,
                });
            }
            ui.label(theme::dim("Папка готовых карт"));
            let out_abs = info["output_abs"].as_str().map(str::to_string);
            let found = out_abs.as_ref().map(|a| std::path::Path::new(a).is_dir());
            path_field(ui, w, "output", &l.proj.output, out_abs, found, Some("output"), actions, |v| ProjectReq::Set { name: None, game: None, game_content: None, output: Some(v), tools: None, map: None });

            if let Some(m) = map {
                let ms = l.map_state(m);
                theme::section(ui, "Эта карта");
                ui.horizontal(|ui| {
                    let mut own = ms.autosave_min.is_some();
                    let c = ui.checkbox(&mut own, "Автокопия каждые");
                    theme::mark(ui.ctx(), "project:autosave_own", c.rect);
                    let mut min = ms.autosave_min.unwrap_or(5);
                    let d = ui.add_enabled(own, egui::DragValue::new(&mut min).range(1..=120).suffix(" мин"));
                    theme::mark(ui.ctx(), "project:autosave_min", d.rect);
                    if !own {
                        ui.label(theme::faint("как в настройках"));
                    }
                    if c.changed() || (d.changed() && own) {
                        let v = if own { Some(min) } else { None };
                        actions.push(Action::Project(ProjectReq::Set { name: None, game: None, game_content: None, output: None, tools: None, map: Some(serde_json::json!({"autosave_min": v})) }));
                    }
                });
                ui.horizontal(|ui| {
                    ui.label("Хранить копий при сохранении");
                    let mut keep = ms.backups.unwrap_or(project::DEFAULT_BACKUPS);
                    let d = ui.add(egui::DragValue::new(&mut keep).range(1..=500));
                    theme::mark(ui.ctx(), "project:backups", d.rect);
                    if d.changed() {
                        actions.push(Action::Project(ProjectReq::Set { name: None, game: None, game_content: None, output: None, tools: None, map: Some(serde_json::json!({"backups": keep})) }));
                    }
                });
                ui.label(theme::faint(format!("Закладок: {} · сетка {} · скрытых слоёв: {}", ms.bookmarks.len(), ms.grid.map(|g| g.to_string()).unwrap_or_else(|| "—".into()), ms.layers_off.len())));
                if !kits.is_empty() {
                    ui.label(theme::dim("Наборы под рукой"));
                    ui.horizontal_wrapped(|ui| {
                        for k in kits {
                            let mut on = ms.kits.contains(k);
                            let c = ui.checkbox(&mut on, k.as_str());
                            theme::mark(ui.ctx(), format!("project:kit:{k}"), c.rect);
                            if c.changed() {
                                let mut v = ms.kits.clone();
                                if on {
                                    v.push(k.clone());
                                } else {
                                    v.retain(|x| x != k);
                                }
                                actions.push(Action::Project(ProjectReq::Set { name: None, game: None, game_content: None, output: None, tools: None, map: Some(serde_json::json!({"kits": v})) }));
                            }
                        }
                    });
                }
            }
            theme::rule(ui);
            ui.horizontal(|ui| {
                let b = ui.button("Сохранить проект в файл…").on_hover_text("Файл .rhproj рядом с картами; карты из этой папки и ниже будут открываться с ним");
                theme::mark(ui.ctx(), "project:save_to", b.rect);
                if b.clicked() {
                    actions.push(Action::Project(ProjectReq::Pick { what: "save_to".into() }));
                }
            });
            if let Some(e) = &st.error {
                ui.label(egui::RichText::new(e).color(theme::WARN).size(12.5));
            }
        });
    });
    if !open || (ctx.input(|i| i.key_pressed(egui::Key::Escape)) && !ctx.egui_wants_keyboard_input()) {
        st.show = false;
        st.error = None;
    }
}

fn copies_window(ctx: &egui::Context, w: &mut Win, d: &mut Diffs, actions: &mut Actions, ed: &crate::editor::Editor) {
    if !d.show {
        return;
    }
    let mut open = true;
    egui::Window::new("Копии карты").constrain_to(crate::ui::theme::work_rect()).id(egui::Id::new("app_copies")).open(&mut open).collapsible(false).default_width(670.0).default_pos(egui::pos2(240.0, 90.0)).show(ctx, |ui| {
        ui.set_width(660.0);
        ui.label(theme::dim("Копии при сохранении, автокопия, версии и варианты. Восстановление — один шаг отмены, файл карты не трогается до сохранения."));
        ui.label(theme::faint(crate::cmds::fill("Нужна только часть копии — «Открыть рядом», выделите и скопируйте, в своей карте {key:edit.paste_place} вернёт это на прежнее место.")));
        if w.copies.is_empty() {
            ui.add_space(6.0);
            ui.label(theme::faint("Копий пока нет: они появляются при сохранении"));
        }
        egui::ScrollArea::vertical().max_height(ctx.content_rect().height() - 220.0).show(ui, |ui| {
            {
                for (i, c) in w.copies.clone().iter().enumerate() {
                    if i > 0 {
                        theme::rule(ui);
                    }
                    ui.horizontal(|ui| {
                    let col = |ui: &mut egui::Ui, width: f32, f: &mut dyn FnMut(&mut egui::Ui)| {
                        ui.allocate_ui_with_layout(egui::vec2(width, 36.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                            ui.set_width(width);
                            f(ui)
                        });
                    };
                    col(ui, 130.0, &mut |ui| {
                        ui.label(egui::RichText::new(time::when(c.time)).color(theme::TEXT));
                        ui.label(theme::faint(c.kind.label()));
                    });
                    col(ui, 190.0, &mut |ui| {
                        ui.add(egui::Label::new(egui::RichText::new(&c.name).size(12.5)).truncate()).on_hover_text(c.file.display().to_string());
                        ui.label(theme::faint(size(c.bytes)));
                    });
                    let diff = d.get(|| history::snap(ed), ed.revision, c);
                    let text = match &diff {
                        None => theme::faint("сравниваю…"),
                        Some(Err(e)) => theme::faint(e.clone()).color(theme::WARN),
                        Some(Ok(x)) if x.is_empty() => theme::faint("как сейчас"),
                        Some(Ok(x)) => {
                            let mut parts = Vec::new();
                            let (a, r, ch) = (x.add + x.brushes_add, x.remove + x.brushes_remove, x.change + x.brushes_change);
                            if a > 0 {
                                parts.push(format!("+{a}"));
                            }
                            if r > 0 {
                                parts.push(format!("−{r}"));
                            }
                            if ch > 0 {
                                parts.push(format!("изменено {ch}"));
                            }
                            theme::dim(parts.join("  "))
                        }
                    };
                    let hover = match &diff {
                        Some(Ok(x)) => format!("Если восстановить: вещей +{} −{} изменится {}; блоков +{} −{} изменится {}", x.add, x.remove, x.change, x.brushes_add, x.brushes_remove, x.brushes_change),
                        _ => String::new(),
                    };
                    col(ui, 110.0, &mut |ui| {
                        ui.add_space(8.0);
                        let l = ui.label(text.clone());
                        if !hover.is_empty() {
                            l.on_hover_text(hover.clone());
                        }
                    });
                    let can = matches!(&diff, Some(Ok(x)) if !x.is_empty());
                    let b = ui.add_enabled(can, egui::Button::new("Восстановить"));
                    theme::mark(ui.ctx(), format!("copies:{i}:restore"), b.rect);
                    if b.clicked() {
                        w.confirm = Some(c.clone());
                    }
                    let o = ui.button("Открыть рядом").on_hover_text(crate::cmds::fill(
                        "Открыть эту копию в новой вкладке, только для просмотра: выделите там нужное, {key:sel.copy}, вернитесь в свою карту и нажмите {key:edit.paste_place} — оно встанет на прежнее место",
                    ));
                    theme::mark(ui.ctx(), format!("copies:{i}:open"), o.rect);
                    if o.clicked() {
                        actions.push(Action::Backups(BackupsReq::Open { file: if c.kind == history::CopyKind::Variant { c.name.clone() } else { c.file.display().to_string() } }));
                    }
                    });
                }
            }
        });
    });
    if let Some(c) = w.confirm.clone() {
        let mut keep = true;
        egui::Window::new("Восстановить копию?").constrain_to(crate::ui::theme::work_rect()).id(egui::Id::new("app_copies_confirm")).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0)).show(ctx, |ui| {
            ui.label(format!("Карта станет такой, как в копии от {} ({}).", time::when(c.time), c.kind.label()));
            ui.label(theme::dim(crate::cmds::fill("Это один шаг: {key:edit.undo} вернёт как было. На диск ничего не пишется до сохранения.")));
            ui.horizontal(|ui| {
                let y = ui.button("Восстановить");
                theme::mark(ui.ctx(), "copies:confirm:yes", y.rect);
                if y.clicked() {
                    actions.push(Action::Backups(BackupsReq::Restore { file: if c.kind == history::CopyKind::Variant { c.name.clone() } else { c.file.display().to_string() } }));
                    keep = false;
                }
                let n = ui.button("Отмена");
                theme::mark(ui.ctx(), "copies:confirm:no", n.rect);
                if n.clicked() {
                    keep = false;
                }
            });
        });
        if !keep || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            w.confirm = None;
        }
    } else if !open || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
        d.show = false;
    }
}

/// The list of copies is read from disk when the window opens, after a save, and every few seconds.
pub fn refresh(world: &mut World, mut last: Local<Option<(Instant, u64, bool)>>) {
    if world.get_resource::<crate::editor::Editor>().is_none() {
        return;
    }
    let show = world.resource::<Diffs>().show;
    let saved = world.resource::<crate::editor::Editor>().saved_revision;
    let stale = match *last {
        None => true,
        Some((t, s, was)) => !was && show || s != saved || t.elapsed() > Duration::from_secs(5),
    };
    if !show {
        *last = last.map(|(t, s, _)| (t, s, false));
        return;
    }
    if stale {
        let list = history::list(world);
        world.resource_mut::<Diffs>().list = list;
        *last = Some((Instant::now(), saved, true));
    }
}

#[allow(clippy::too_many_arguments)]
pub fn system(
    mut contexts: EguiContexts,
    mut st: ResMut<ProjectState>,
    mut diffs: ResMut<Diffs>,
    mut actions: ResMut<Actions>,
    ed: Option<Res<crate::editor::Editor>>,
    catalog: Option<Res<crate::catalog::Catalog>>,
    ui_state: Res<super::UiState>,
    mut w: Local<Win>,
) -> Result {
    let Some(ed) = ed else {
        st.show = false;
        diffs.show = false;
        return Ok(());
    };
    let ctx = contexts.ctx_mut()?.clone();
    let kits: Vec<String> = catalog.map(|c| c.kits.keys().cloned().collect()).unwrap_or_default();
    let w = &mut *w;
    project_window(&ctx, &ui_state.icons, w, &mut st, &mut actions, Some(&ed.doc.path), &kits, ed.doc.is_dirty());
    w.copies = diffs.list.clone();
    copies_window(&ctx, w, &mut diffs, &mut actions, &ed);
    Ok(())
}
