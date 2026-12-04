//! «Упаковать карту для отправки»: what goes into the map, how big, from where and why; what is nowhere; one
//! button that puts it in.

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use super::theme;
use crate::actions::{Action, Actions};
use crate::content::mb;
use crate::content::sendpack::{self, SendReq};

const GROUPS: [(&str, &str); 7] = [
    ("model", "Модели"),
    ("material", "Материалы"),
    ("texture", "Текстуры"),
    ("sky", "Небо"),
    ("sound", "Звуки"),
    ("particles", "Частицы"),
    ("other", "Прочее"),
];

pub fn system(mut contexts: EguiContexts, mut actions: ResMut<Actions>, s: Res<crate::app::Session>) -> Result {
    if !sendpack::is_open() || s.start {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?.clone();
    let (plan, done) = sendpack::snapshot();
    let mut op: Option<&str> = None;
    let mut open = true;
    let work = theme::work_rect();
    egui::Window::new("Упаковать карту для отправки")
        .id(egui::Id::new("wf_sendpack"))
        .constrain_to(work)
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_TOP, egui::vec2(0.0, 24.0))
        .show(&ctx, |ui| {
            ui.set_width(560.0);
            match &plan {
                None => {
                    ui.spinner();
                }
                Some(Err(e)) => {
                    let r = ui.add(egui::Label::new(egui::RichText::new(e).color(theme::WARN)).wrap());
                    theme::mark(ui.ctx(), "send:error", r.rect);
                    ui.add_space(6.0);
                    let r = ui.button("Собрать карту…");
                    theme::mark(ui.ctx(), "send:build", r.rect);
                    if r.clicked() {
                        op = Some("close");
                        crate::buildjob::open_dialog();
                    }
                }
                Some(Ok(p)) => {
                    let name = p.bsp.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                    ui.add(egui::Label::new(theme::dim(&format!("Карта {name}: {}. У игроков есть только сама игра; всё остальное, что карта использует, должно лежать в ней.", mb(p.bsp_bytes)))).wrap());
                    if sendpack::draft() {
                        let r = ui.add(egui::Label::new(egui::RichText::new("Эта карта собрана черновиком: свет упрощён и без HDR. Перед отправкой соберите «Полную».").color(theme::WARN)).wrap());
                        theme::mark(ui.ctx(), "send:draft", r.rect);
                    }
                    ui.add_space(4.0);
                    let head = if p.items.is_empty() {
                        "Класть больше нечего: всё своё уже в карте.".to_string()
                    } else {
                        format!("Положить в карту: {}, {}", crate::names::count(p.items.len(), "файл", "файла", "файлов"), mb(p.bytes()))
                    };
                    let r = ui.label(egui::RichText::new(head).size(14.0).color(if p.items.is_empty() { theme::AXIS[1] } else { theme::TEXT }));
                    theme::mark(ui.ctx(), "send:head", r.rect);
                    ui.label(theme::dim(&format!("Уже в карте: {} · есть в самой игре: {}", p.packed, p.base)));
                    ui.add_space(4.0);
                    let list = egui::ScrollArea::vertical().max_height((work.height() - 320.0).max(140.0)).auto_shrink([false, true]).show(ui, |ui| {
                        if !p.missing.is_empty() {
                            ui.label(egui::RichText::new(format!("Не найдено нигде — у игроков этого тоже не будет ({})", p.missing.len())).color(theme::ERROR));
                            for g in &p.missing {
                                ui.add(egui::Label::new(egui::RichText::new(format!("{} — {}", g.rel, g.why)).size(12.0).color(theme::TEXT)).wrap());
                            }
                            ui.add_space(6.0);
                        }
                        for (kind, title) in GROUPS {
                            let items: Vec<&sendpack::Item> = p.items.iter().filter(|i| i.kind == kind).collect();
                            if items.is_empty() {
                                continue;
                            }
                            let bytes: u64 = items.iter().map(|i| i.bytes).sum();
                            ui.label(egui::RichText::new(format!("{title}: {}, {}", items.len(), mb(bytes))).size(13.0).color(theme::ACCENT));
                            for i in items {
                                ui.horizontal_wrapped(|ui| {
                                    ui.label(egui::RichText::new(&i.rel).size(12.0).color(theme::TEXT));
                                    ui.label(theme::dim(&format!("{} · из «{}» · {}", mb(i.bytes), i.from, i.why)));
                                });
                            }
                            ui.add_space(4.0);
                        }
                        if !p.effects_unknown.is_empty() {
                            ui.add(egui::Label::new(theme::dim(&format!("Частицы {} не нашлись в своих файлах карты: если это эффекты игры, всё в порядке.", p.effects_unknown.iter().map(|e| format!("«{e}»")).collect::<Vec<_>>().join(", ")))).wrap());
                        }
                    });
                    theme::mark(ui.ctx(), "send:list", list.inner_rect);
                    theme::rule(ui);
                    match &done {
                        Some(Ok(b)) => {
                            let r = ui.add(egui::Label::new(egui::RichText::new(format!("Готово: в карту положено {}. Теперь её можно отправлять: {}", mb(*b), p.bsp.display())).color(theme::AXIS[1])).wrap());
                            theme::mark(ui.ctx(), "send:done", r.rect);
                        }
                        Some(Err(e)) => {
                            let r = ui.add(egui::Label::new(egui::RichText::new(format!("Не упаковалось: {e}")).color(theme::WARN)).wrap());
                            theme::mark(ui.ctx(), "send:done", r.rect);
                        }
                        None => {}
                    }
                    ui.horizontal(|ui| {
                        let can = !p.items.is_empty() || p.manifest.is_some();
                        let r = ui.add_enabled(can, egui::Button::new(egui::RichText::new("Упаковать").color(egui::Color32::from_rgb(30, 24, 16))).fill(theme::ACCENT));
                        theme::mark(ui.ctx(), "send:go", r.rect);
                        if r.clicked() {
                            op = Some("pack");
                        }
                        let r = ui.button("Проверить снова");
                        theme::mark(ui.ctx(), "send:again", r.rect);
                        if r.clicked() {
                            op = Some("refresh");
                        }
                    });
                }
            }
        });
    if !open {
        op = Some("close");
    }
    if let Some(o) = op {
        actions.push(Action::SendPack(SendReq { op: Some(o.into()) }));
    }
    Ok(())
}
