//! Settings, the marker legend and the help window.

use std::collections::HashMap;

use bevy_egui::egui::{self, Color32, Rect, vec2};

use super::theme::{self, ACCENT, TEXT_DIM};
use super::{UiState, browser};
use crate::editor::{self, Ents};
use crate::icons::{self, Icon, IconSet};
use crate::names;
use crate::settings::{FPS_CHOICES, PRESETS, Settings};

fn keys_grid(ui: &mut egui::Ui, s: &Settings) {
    super::extra::sheet_grid(ui, s, "keys");
}

fn head(ui: &mut egui::Ui, set: &IconSet, icon: Icon, title: &str) {
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(18.0, 18.0), egui::Sense::hover());
        if !icons::paint(ui.painter(), r, icon, ACCENT, set) {
            ui.painter().circle_filled(r.center(), 3.0, ACCENT);
        }
        ui.label(egui::RichText::new(title).strong().size(14.5));
    });
}

fn row(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.allocate_ui_with_layout(vec2(190.0, 22.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
            ui.set_min_width(190.0);
            ui.label(egui::RichText::new(label).color(TEXT_DIM));
        });
        add(ui);
    });
}

/// Returns true when the user asked to close it.
pub fn settings(ctx: &egui::Context, u: &mut UiState, s: &mut Settings) -> bool {
    let mut open = true;
    let set = &u.icons;
    let mut lessons = false;
    let mut zoom = u.zoom_edit.unwrap_or(s.ui_scale);
    let win = egui::Window::new("Настройки").constrain_to(crate::ui::theme::work_rect()).id(egui::Id::new("settings")).open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0)).show(ctx, |ui| {
        let h = crate::ui::theme::work_rect().height().min(ctx.content_rect().height()) - 150.0;
        ui.set_width(540.0);
        let sa = egui::ScrollArea::vertical().max_height(h).min_scrolled_height(h.min(620.0)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            head(ui, set, Icon::SetDisplay, "Экран и кадры");
            row(ui, "Скорость", |ui| {
                let r = ui.add(egui::Label::new(theme::dim(crate::perf::line())).wrap());
                theme::mark(ui.ctx(), "settings:speed", r.rect);
            });
            row(ui, "Качество картинки", |ui| {
                let on = s.preset_on();
                for (k, p) in PRESETS.iter().enumerate() {
                    let tip = format!(
                        "Дальность {:.0} ед., деревья и кусты {}, тени в «Как в игре (быстро)»: {}",
                        p.1,
                        if p.2 > 0.0 { format!("до {:.0} ед.", p.2) } else { "все".into() },
                        crate::lit::QUALITY[p.3].0
                    );
                    // the fast light at Высоко shadows four point lights: 25–40 fps where Средне runs at 150+
                    let (name, tip) = if k == 2 { ("Высоко (тяжело)", format!("{tip}. В «Как в игре (быстро)» около 25–40 к/с, на «Средне» — 150 и больше")) } else { (p.0, tip) };
                    let r = ui.selectable_label(on == Some(k), name).on_hover_text(tip);
                    theme::mark(ui.ctx(), format!("settings:preset{k}"), r.rect);
                    if r.clicked() {
                        s.preset = k as u8 + 1;
                        s.draw_distance = p.1;
                        s.foliage_distance = p.2;
                    }
                }
            });
            row(ui, "Кадров в секунду", |ui| {
                for f in FPS_CHOICES {
                    let t = if f == 0 { "без предела".to_string() } else { f.to_string() };
                    if ui.selectable_label(s.fps_limit == f, t).clicked() {
                        s.fps_limit = f;
                    }
                }
            });
            row(ui, "Вертикальная синхронизация", |ui| {
                ui.checkbox(&mut s.vsync, "").on_hover_text("Без разрывов картинки; кадров не больше частоты монитора");
            });
            row(ui, "Когда окно в фоне", |ui| {
                for (f, t) in [(0u32, "как обычно"), (15, "15 к/с"), (30, "30 к/с")] {
                    if ui.selectable_label(s.background_fps == f, t).on_hover_text("За другими окнами и свёрнутый редактор не грузит видеокарту").clicked() {
                        s.background_fps = f;
                    }
                }
            });
            row(ui, "Не убавлять тени сам", |ui| {
                let mut keep = !s.shadow_auto_cut;
                let r = ui.checkbox(&mut keep, "").on_hover_text(
                    "В «Как в игре (быстро)» на тяжёлой карте редактор сам выключает тени части ламп, пока кадр не станет быстрее, и пишет об этом в строке состояния. Включите, чтобы тени ламп оставались все",
                );
                theme::mark(ui.ctx(), "settings:shadow_keep", r.rect);
                s.shadow_auto_cut = !keep;
            });
            row(ui, "Дальность прорисовки", |ui| {
                ui.add(egui::Slider::new(&mut s.draw_distance, 4000.0..=120000.0).logarithmic(true).suffix(" ед.").max_decimals(0));
            });
            row(ui, "Деревья и кусты до", |ui| {
                ui.add(egui::Slider::new(&mut s.foliage_distance, 0.0..=16000.0).step_by(250.0).suffix(" ед.")).on_hover_text("0 — рисовать все");
            });

            head(ui, set, Icon::SetCamera, "Камера и мышь");
            row(ui, "Чувствительность мыши", |ui| {
                ui.add(egui::Slider::new(&mut s.mouse_sens, 0.1..=5.0).logarithmic(true).max_decimals(2));
            });
            row(ui, "Инвертировать по вертикали", |ui| {
                ui.checkbox(&mut s.invert_y, "");
            });
            row(ui, "Скорость полёта", |ui| {
                ui.add(egui::Slider::new(&mut s.fly_speed, 25.0..=20000.0).logarithmic(true).suffix(" ед./с").max_decimals(0)).on_hover_text("С чего начинать; колесо меняет её на ходу");
            });
            row(ui, "Разгон", |ui| {
                ui.add(egui::Slider::new(&mut s.fly_accel, 0.0..=1.0).suffix(" с").max_decimals(2)).on_hover_text("0 — сразу на полной скорости");
            });
            row(ui, "Поле зрения", |ui| {
                ui.add(egui::Slider::new(&mut s.fov, 40.0..=100.0).suffix("°").max_decimals(0));
            });

            head(ui, set, Icon::SetInterface, "Интерфейс и значки");
            row(ui, "Размер интерфейса", |ui| {
                let r = ui.add(egui::Slider::new(&mut zoom, 0.75..=2.0).step_by(0.05).custom_formatter(|v, _| format!("{:.0} %", v * 100.0)));
                if r.drag_stopped() || (r.changed() && !r.dragged()) {
                    s.ui_scale = zoom;
                }
            });
            if (zoom - 1.0).abs() > 1e-3 {
                let r = ui.label(egui::RichText::new("Размер не 100 % ещё не до конца проверен: некоторые кнопки могут стоять или работать не так.").color(theme::WARN).size(12.0));
                theme::mark(ui.ctx(), "settings:scale_warn", r.rect);
            }
            row(ui, "Значки сущностей", |ui| {
                ui.checkbox(&mut s.markers, "показывать");
            });
            row(ui, "Размер значков", |ui| {
                ui.add(egui::Slider::new(&mut s.marker_size, 0.5..=2.5).custom_formatter(|v, _| format!("{:.0} %", v * 100.0)));
            });
            row(ui, "Значки видны до", |ui| {
                ui.add(egui::Slider::new(&mut s.marker_range, 500.0..=20000.0).logarithmic(true).suffix(" ед.").max_decimals(0));
            });
            row(ui, "Легенда значков", |ui| {
                if ui.checkbox(&mut s.legend, "на экране").changed() && s.legend {
                    // turned on from here, it would open behind this window
                    ui.ctx().move_to_top(egui::LayerId::new(egui::Order::Middle, egui::Id::new("legend")));
                }
            });

            head(ui, set, Icon::SetAutosave, "Автокопия");
            row(ui, "Писать каждые", |ui| {
                ui.add(egui::Slider::new(&mut s.autosave_min, 1..=30).suffix(" мин"));
            });

            head(ui, set, Icon::Natural, "Работа");
            row(ui, "Кнопки над выбранным", |ui| {
                ui.checkbox(&mut s.float_bar, "").on_hover_text("Двигать, вращать, на землю, копия, заменить, где ещё, удалить");
            });
            row(ui, "Подсказки внизу", |ui| {
                ui.checkbox(&mut s.hints, "").on_hover_text("Строка состояния подсказывает, что можно сделать сейчас");
            });
            row(ui, "Показывать клавиши на кнопках", |ui| {
                let r = ui.checkbox(&mut s.key_caps, "").on_hover_text("Маленькая надпись на кнопке — клавиша, которая делает то же самое. Видна, только когда клавиша работает сейчас");
                theme::mark(ui.ctx(), "settings:key_caps", r.rect);
            });
            row(ui, "Стрелки перемещения", |ui| {
                ui.add(egui::Slider::new(&mut s.handle_size, 0.75..=2.0).step_by(0.05).custom_formatter(|v, _| format!("{:.0} %", v * 100.0)))
                    .on_hover_text("Размер стрелок, квадратов и кольца у выбранного — и того, насколько близко к ним можно попасть мышью");
            });
            row(ui, "Постройка с вещами", |ui| {
                ui.checkbox(&mut s.take_along, "").on_hover_text("Сдвинутая или скопированная постройка берёт с собой вещи внутри и на ней: бочки, лампы, мебель");
            });
            row(ui, "Разброс при расстановке", |ui| {
                ui.checkbox(&mut s.place_vary, "").on_hover_text("Каждая следующая вещь «Поставить» и Alt+щелчок — с небольшим случайным поворотом и размером");
            });
            if s.place_vary {
                row(ui, "    поворот до", |ui| {
                    ui.add(egui::Slider::new(&mut s.vary_yaw, 0.0..=180.0).suffix("°").max_decimals(0));
                });
                row(ui, "    размер ±", |ui| {
                    ui.add(egui::Slider::new(&mut s.vary_scale, 0.0..=0.3).custom_formatter(|v, _| format!("{:.0} %", v * 100.0)));
                });
            }
            row(ui, "Класть на поверхность", |ui| {
                ui.checkbox(&mut s.surface_snap, "").on_hover_text("Сдвинутая стрелками вещь сама опускается или поднимается на то, что под ней");
            });
            row(ui, "Значки проблем", |ui| {
                ui.checkbox(&mut s.problem_marks, "").on_hover_text("Висит, утонула, двойник, запрещённая, за краем карты — значок над вещью");
            });
            row(ui, "Постройка везёт вещи", |ui| {
                ui.checkbox(&mut s.take_along, "").on_hover_text("Сдвинутая или скопированная постройка берёт с собой вещи внутри и на ней");
            });
            row(ui, "Предлагать уроки", |ui| {
                let mut on = s.lesson_offers.unwrap_or(true);
                let r = ui.checkbox(&mut on, "").on_hover_text("Когда инструмент взят впервые, предложить короткий урок о нём");
                crate::ui::theme::mark(ui.ctx(), "set:lesson_offers", r.rect);
                if r.changed() {
                    s.lesson_offers = Some(on);
                }
            });
            if ui.small_button("Открыть обучение").clicked() {
                lessons = true;
            }

            head(ui, set, Icon::SetKeys, "Клавиши");
            row(ui, "Набор клавиш", |ui| {
                if ui.selectable_label(s.hotkeys != "hammer", "Обычные").clicked() {
                    s.hotkeys = "default".into();
                }
                if ui.selectable_label(s.hotkeys == "hammer", "Как в Hammer").clicked() {
                    s.hotkeys = "hammer".into();
                }
            });
            keys_grid(ui, s);
            ui.add_space(6.0);
            ui.add(egui::Label::new(theme::faint(crate::settings::file().display().to_string())).wrap());
        });
        theme::mark(ui.ctx(), "settings:scroll", sa.inner_rect);
        // outside the scroll, so it is found without scrolling past the key list
        ui.separator();
        let ask = egui::Id::new("settings_reset_ask");
        let asking = ui.data(|d| d.get_temp::<bool>(ask).unwrap_or(false));
        ui.horizontal(|ui| {
            if !asking {
                let b = ui.button("Сбросить настройки").on_hover_text("Вернуть настройки как при первом запуске. Знакомство и отметки «не проблема» останутся");
                theme::mark(ui.ctx(), "settings:reset", b.rect);
                if b.clicked() {
                    ui.data_mut(|d| d.insert_temp(ask, true));
                }
            } else {
                ui.label("Сбросить все настройки?");
                let b = ui.add(egui::Button::new(egui::RichText::new("Сбросить").color(theme::ACCENT)));
                theme::mark(ui.ctx(), "settings:reset_yes", b.rect);
                if b.clicked() {
                    let keep = (s.tour_done, s.problems_ignored_kinds.clone(), s.problems_ignored.clone());
                    *s = Settings::default();
                    (s.tour_done, s.problems_ignored_kinds, s.problems_ignored) = keep;
                    zoom = 1.0;
                    crate::wlog!("настройки сброшены");
                    ui.data_mut(|d| d.insert_temp(ask, false));
                }
                if ui.button("Отмена").clicked() {
                    ui.data_mut(|d| d.insert_temp(ask, false));
                }
            }
        });
    });
    if let Some(w) = &win {
        crate::ui::theme::mark(ctx, "win:settings", w.response.rect);
    }
    if lessons {
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("wf_open_lessons"), true));
    }
    u.zoom_edit = if (zoom - s.ui_scale).abs() > 1e-4 { Some(zoom) } else { None };
    !open
}

/// What each marker means, with how many of each stand on the map.
pub fn legend_body(ui: &mut egui::Ui, set: &IconSet, ed: Option<&editor::Editor>, ents: &Ents) {
    let mut count: HashMap<Icon, usize> = HashMap::new();
    if let Some(ed) = ed {
        for id in &ents.markers {
            if let Some(e) = ed.doc.get(*id) {
                *count.entry(names::icon_of(e.class(), false)).or_default() += 1;
            }
        }
    }
    let rows: [(Icon, &str); 16] = [
        (Icon::EntLight, "Свет (цвет значка — цвет света)"),
        (Icon::EntSpot, "Прожектор"),
        (Icon::EntSun, "Солнце и небо"),
        (Icon::EntFire, "Огонь"),
        (Icon::EntSound, "Звук"),
        (Icon::EntSoundscape, "Звук окружения"),
        (Icon::EntSprite, "Спрайт, ореол — рисуется и сам спрайт"),
        (Icon::EntSpawn, "Точка появления"),
        (Icon::EntRope, "Верёвка"),
        (Icon::EntFog, "Туман"),
        (Icon::EntSmoke, "Дым"),
        (Icon::EntSteam, "Пар"),
        (Icon::EntSpark, "Искры"),
        (Icon::EntCubemap, "Точка отражений"),
        (Icon::EntParticles, "Частицы"),
        (Icon::EntGeneric, "Прочие сущности"),
    ];
    for (icon, text) in rows {
        let n = count.get(&icon).copied().unwrap_or(0);
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(vec2(22.0, 22.0), egui::Sense::hover());
            theme::ent_badge(ui.painter(), set, r.center(), 22.0, icon, browser::kind_tint(icon));
            ui.label(egui::RichText::new(text).size(13.0).color(if n > 0 { theme::TEXT } else { TEXT_DIM }));
            if n > 0 {
                ui.label(theme::faint(n.to_string()));
            }
        });
    }
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(22.0, 22.0), egui::Sense::hover());
        ui.painter().circle_filled(r.center(), 10.0, Color32::from_black_alpha(190));
        ui.painter().circle_stroke(r.center(), 10.0, egui::Stroke::new(1.0, Color32::from_gray(120)));
        let br = Rect::from_center_size(r.right_top() + vec2(-3.0, 4.0), vec2(14.0, 11.0));
        ui.painter().rect_filled(br, 6, ACCENT);
        ui.painter().text(br.center(), egui::Align2::CENTER_CENTER, "9", egui::FontId::proportional(9.0), Color32::BLACK);
        ui.label(egui::RichText::new("Много значков в одном месте: щелчок — список").size(13.0));
    });
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(vec2(22.0, 22.0), egui::Sense::hover());
        ui.painter().circle_stroke(r.center(), 9.0, egui::Stroke::new(2.5, Color32::from_rgb(255, 200, 80)));
        ui.label(egui::RichText::new("Выбрано; у моделей — обводка").size(13.0));
    });
    ui.label(theme::faint("Бледный значок — за стеной."));
}

pub fn legend(ctx: &egui::Context, set: &IconSet, ed: Option<&editor::Editor>, ents: &Ents, view_rect: Rect) -> bool {
    let mut open = true;
    egui::Window::new("Значки на карте").constrain_to(crate::ui::theme::work_rect()).id(egui::Id::new("legend")).open(&mut open).collapsible(true).resizable(false).pivot(egui::Align2::RIGHT_TOP).default_pos(view_rect.right_top() + vec2(-12.0, 12.0)).default_width(280.0).show(ctx, |ui| {
        legend_body(ui, set, ed, ents);
    });
    !open
}

/// The keys and the map's icons, one under the other: the «Клавиши и значки» part of «Справочник».
/// One column on purpose: grid labels don't wrap, and half the window is too narrow for them.
pub fn keys_and_icons(ui: &mut egui::Ui, set: &IconSet, ed: Option<&editor::Editor>, ents: Option<&Ents>, s: &Settings, height: f32) {
    egui::ScrollArea::vertical().id_salt("help_keys").max_height(height).auto_shrink([false, true]).show(ui, |ui| {
        ui.label(egui::RichText::new("Клавиши").strong());
        keys_grid(ui, s);
        ui.add_space(12.0);
        if let Some(ents) = ents {
            ui.label(egui::RichText::new("Значки").strong());
            legend_body(ui, set, ed, ents);
            ui.add_space(10.0);
        }
        ui.label(egui::RichText::new("Режимы").strong());
        ui.label(theme::dim("Переключатель наверху (Alt+1…Alt+7): в режиме «Модели», «Блоки», «Земля», «Свет и мир», «Игровое» или «Оптимизация» слева только его инструменты на клавишах 1–9, щелчок и рамка выбирают только его вещи. «Всё» — все инструменты сразу. Поиск команд (Ctrl+K) находит всё и сам переключит режим."));
        ui.add_space(10.0);
        ui.label(egui::RichText::new("Сохранность").strong());
        ui.label(theme::dim("Автокопия пишется сама (срок — в настройках); при сохранении остаётся копия прежнего файла."));
    });
}
