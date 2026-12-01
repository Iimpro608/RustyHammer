//! «Собрать отражения»: what will happen before it happens (the game starts, takes the pictures, closes), then how
//! it went.

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use super::theme;
use crate::actions::{Action, Actions};
use crate::cubemaps::{self, CubeReq, Run};

const STEPS: [&str; 4] = [
    "положит собранную карту в папку карт игры;",
    "запустит Garry's Mod в окне сразу на этой карте;",
    "игра сама снимет отражения в каждой точке и закроется; если в карте есть яркий свет (HDR), игра запустится два раза — для яркого и для обычного света;",
    "редактор заберёт карту с отражениями обратно в папку сборки.",
];

pub fn system(mut contexts: EguiContexts, mut actions: ResMut<Actions>, s: Res<crate::app::Session>, ed: Option<Res<crate::editor::Editor>>) -> Result {
    let Some(map) = ed.map(|e| e.doc.path.clone()) else { return Ok(()) };
    let ask = cubemaps::asking(&map);
    let run = cubemaps::run_for(&map);
    if s.start || (!ask && run.is_none()) {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?.clone();
    let mut op: Option<&str> = None;
    let mut open = true;
    egui::Window::new("Собрать отражения")
        .id(egui::Id::new("wf_cubemaps"))
        .constrain_to(theme::work_rect())
        .open(&mut open)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .show(&ctx, |ui| {
            ui.set_width(420.0);
            let r = if ask || run.is_none() {
                let r = ui.vertical(|ui| {
                    ui.label(egui::RichText::new("Отражения на металле, плитке, стекле и воде снимает сама игра. Редактор:").size(13.5).color(theme::TEXT));
                    ui.add_space(4.0);
                    for (k, s) in STEPS.iter().enumerate() {
                        ui.add(egui::Label::new(egui::RichText::new(format!("{}. {s}", k + 1)).size(13.0).color(theme::TEXT)).wrap());
                    }
                    ui.add_space(6.0);
                    ui.add(egui::Label::new(theme::dim("Обычно это несколько минут, на большой карте дольше. Пока игра открыта, не трогайте её окно: она закроется сама. Если игра уже запущена, сначала закройте её. Если игра не закрылась за 10 минут, закройте её сами и запустите снова.")).wrap());
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let r = ui.add(egui::Button::new(egui::RichText::new("Запустить игру и снять").color(egui::Color32::from_rgb(30, 24, 16))).fill(theme::ACCENT));
                        theme::mark(ui.ctx(), "cube:go", r.rect);
                        if r.clicked() {
                            op = Some("run");
                        }
                        let r = ui.button("Отмена");
                        theme::mark(ui.ctx(), "cube:cancel", r.rect);
                        if r.clicked() {
                            op = Some("cancel");
                        }
                    });
                });
                r.response
            } else {
                let r = ui.vertical(|ui| {
                    match run.as_ref() {
                        Some(Run::Running { since, pass }) => {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label(format!("Игра снимает отражения ({pass})… {} с", since.elapsed().as_secs()));
                            });
                            ui.add(egui::Label::new(theme::dim("Не трогайте окно игры: оно закроется само.")).wrap());
                        }
                        Some(Run::Done(n)) => {
                            ui.add(egui::Label::new(egui::RichText::new(format!("Отражения сняты: {n} точек. Карта с ними лежит в папке сборки и в папке карт игры.")).color(theme::AXIS[1])).wrap());
                        }
                        Some(Run::Dry(line)) => {
                            ui.add(egui::Label::new(egui::RichText::new("Игра не запускалась (проверка). Запуск был бы таким:").color(theme::WARN)).wrap());
                            ui.add(egui::Label::new(theme::dim(line)).wrap());
                        }
                        Some(Run::Failed(e)) => {
                            ui.add(egui::Label::new(egui::RichText::new(e).color(theme::WARN)).wrap());
                        }
                        None => {}
                    }
                    if !matches!(run, Some(Run::Running { .. })) {
                        ui.add_space(6.0);
                        let r = ui.button("Закрыть");
                        theme::mark(ui.ctx(), "cube:close", r.rect);
                        if r.clicked() {
                            op = Some("close");
                        }
                    }
                });
                r.response
            };
            theme::mark(ui.ctx(), "cube:status", r.rect);
        });
    if !open {
        op = Some(if ask { "cancel" } else { "close" });
    }
    if let Some(o) = op {
        actions.push(Action::Cubemaps(CubeReq { op: Some(o.into()) }));
    }
    Ok(())
}
