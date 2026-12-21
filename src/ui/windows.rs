//! Settings, the marker legend and the help window.

use std::collections::HashMap;
use std::ops::RangeInclusive;

use bevy_egui::egui::{self, Color32, Rect, RichText, vec2};

use super::prop::{self, Cell};
use super::theme::{self, ACCENT, TEXT_DIM};
use super::{UiState, browser};
use crate::editor::{self, Ents};
use crate::icons::{self, Icon, IconSet};
use crate::names;
use crate::settings::{FPS_CHOICES, PRESETS, Settings};

fn keys_grid(ui: &mut egui::Ui, s: &Settings) {
    super::extra::sheet_grid(ui, s, "keys");
}

/// Sections of «Настройки»: code for the marks, name, icon.
const SECS: [(&str, &str, Icon); 8] = [
    ("general", "Общее", Icon::SetInterface),
    ("picture", "Картинка", Icon::SetDisplay),
    ("camera", "Камера и мышь", Icon::SetCamera),
    ("marks", "Значки и сетка", Icon::SetMarks),
    ("work", "Работа с вещами", Icon::SetWork),
    ("hints", "Подсказки и обучение", Icon::SetHints),
    ("keys", "Клавиши", Icon::SetKeys),
    ("game", "Игра и папки", Icon::SetGame),
];

/// One setting: its section, its field in `Settings` (the reset of a section and the marks go by it), its
/// name, a quiet line under it where the name alone does not say enough, and more words search knows it by.
struct Item {
    sec: &'static str,
    field: &'static str,
    label: &'static str,
    note: &'static str,
    words: &'static str,
}

const fn it(sec: &'static str, field: &'static str, label: &'static str, note: &'static str, words: &'static str) -> Item {
    Item { sec, field, label, note, words }
}

/// Every setting the window shows, in the order of the pages. The internal state in `Settings` (the
/// first-start pick, lesson progress, what was offered or read, pinned tools, «не проблема») is not here.
const ITEMS: &[Item] = &[
    it("general", "lang", "Язык / Language", "", "язык language english русский английский"),
    it("general", "ui_scale", "Размер интерфейса", "", "масштаб крупнее мельче шрифт буквы кнопки"),
    it("general", "simple", "Набор инструментов", "«Простой» — ходовые инструменты; остальные под «Ещё инструменты» и {key:view.palette}", "простой полный режим"),
    it("general", "autosave_min", "Автокопия каждые", "Карта сама пишется в запасную копию, даже если её не сохранять", "сохранение копия резерв autosave"),
    it("general", "fade_panels", "Прозрачные панели", "Делать панели полупрозрачными, когда курсор не на них: так они не заслоняют карту", "прозрачность панели прозрачные мешают закрывают"),
    it("general", "layers_pinned", "Слои всегда на экране", "Переключатели слоёв остаются маленьким окном над картой", "слои окно"),
    it("general", "collab_name", "Онлайн · имя в комнате", "Это имя видят участники комнаты", "онлайн править вместе общая правка имя сеть"),
    it("general", "collab_addr", "Онлайн · адрес комнаты", "Этот адрес подставляется при входе в комнату друга", "онлайн править вместе общая правка адрес сервер сеть"),
    it("general", "peer_heads", "Показывать головы участников", "В «Онлайн» другие участники видны головой там, где их камера: она смотрит туда же, моргает и открывает рот, когда человек что-то меняет. Выключено — цветным шариком", "онлайн участники головы шарик лицо камера друзья"),
    it("general", "discord", "Показывать статус в Discord", "Друзья в Discord видят, что вы в Rusty Hammer и чем заняты. Discord должен быть открыт на этом компьютере", "discord дискорд статус профиль друзья"),
    it("general", "discord_map", "Показывать имя карты", "В статусе Discord видно имя открытой карты", "discord дискорд статус карта имя название"),
    it("general", "assist", "Разрешить помощнику работать с картой", "Программа-помощник на этом компьютере сможет смотреть открытую карту и менять её, а вы сразу видите каждую правку. Всё, что она сделала, отменяется одной кнопкой «Отменить его правки». Выключено — никакая другая программа карту не трогает", "помощник программа доступ подключение управление автоматизация"),
    it("picture", "preset", "Качество картинки", "Сразу задаёт дальность и тени ламп; ниже можно поправить по отдельности", "пресет низко средне высоко графика"),
    it("picture", "draw_distance", "Дальность прорисовки", "", "далеко видно горизонт"),
    it("picture", "foliage_distance", "Деревья и кусты до", "0 — рисовать все", "растения лес трава"),
    it("picture", "fps_limit", "Кадров в секунду", "", "fps кадры предел частота"),
    it("picture", "vsync", "Без разрывов картинки", "Вертикальная синхронизация: кадров не больше частоты монитора", "vsync разрывы монитор"),
    it("picture", "background_fps", "Когда окно в фоне", "Свёрнутый редактор и редактор за другими окнами меньше грузит видеокарту", "фон свернуть кадры видеокарта"),
    it("picture", "shadow_auto_cut", "Убавлять тени, если тяжело", "В «Как в игре (быстро)» на тяжёлой карте часть ламп теряет тени, пока кадр не станет быстрее", "тени лампы скорость"),
    it("picture", "material_relief", "Показывать рельеф и блеск материалов", "Неровности и блеск поверхностей видны как в игре. Выключите, если редактор работает медленно", "рельеф блеск неровности отражения материалы скорость"),
    it("picture", "daylight", "Править при ровном свете", "Ночная карта открывается светлой; в саму карту это не пишется", "свет день ночь темно освещение"),
    it("camera", "mouse_sens", "Чувствительность мыши", "", "мышь скорость поворота"),
    it("camera", "invert_y", "Обратный взгляд мышью", "Мышь вверх — взгляд вниз, как в самолёте", "инвертировать вертикаль"),
    it("camera", "fly_speed", "Скорость полёта", "С чего начинать; {mouse:wheel} меняет её на ходу", "полёт камера быстро"),
    it("camera", "fly_accel", "Разгон", "0 — сразу на полной скорости", "плавно ускорение"),
    it("camera", "fov", "Поле зрения", "Шире — видно больше, но края растянуты", "угол обзора fov"),
    it("marks", "markers", "Значки на карте", "Свет, звук, точки появления и другие невидимые вещи — значком", "сущности иконки"),
    it("marks", "marker_size", "Размер значков", "", "иконки крупнее"),
    it("marks", "marker_range", "Значки видны до", "", "дальность иконки"),
    it("marks", "problem_marks", "Значки проблем", "Висит, утонула, двойник, за краем карты — значок над вещью", "ошибки предупреждения"),
    it("marks", "ground_grid", "Сетка на земле", "Линии через несколько метров и край карты", "размер карты метры граница"),
    it("marks", "work_grid", "Сетка у курсора", "Пока рисуете, ставите, тянете или двигаете — блок, стену дома, дорогу, воду, вещь, проём — сетка с шагом привязки там, где работаете, и точка, куда всё встанет", "сетка шаг привязка клетки ориентир блок дом дорога вода вещь"),
    it("marks", "block_sizes", "Размеры при работе", "Длина, ширина и высота у краёв того, что рисуете или тянете — блока, фундамента, пола, воды, зоны, квадрата земли; на сколько сдвинули; высота вещи над полом; у выбранного блока — бледно", "размер длина ширина высота габариты сдвиг фундамент пол зона"),
    it("work", "float_bar", "Кнопки над выбранным", "Двигать, вращать, на землю, копия, заменить, удалить — рядом с вещью", "панель действия"),
    it("work", "handle_size", "Размер стрелок", "Стрелки, квадраты и кольцо у выбранного — и как близко к ним попасть мышью", "гизмо ручки"),
    it("work", "take_along", "Постройка с вещами", "Сдвинутая или скопированная постройка берёт с собой бочки, лампы, мебель", "дом здание перенос"),
    it("work", "surface_snap", "Класть на поверхность", "Сдвинутая вещь сама опускается или поднимается на то, что под ней", "земля прилипать"),
    it("work", "stick", "Прилипать к соседним предметам", "Блок, сторона, угол или вещь встают вплотную к соседнему, на его уровень или на землю; Ctrl — без этого", "вплотную стык щель край уровень"),
    it("camera", "move_while_placing", "Двигаться, пока ставишь", "Пока тянете или ставите, {mouse:rdrag} с W A S D поворачивает и ведёт взгляд, {mouse:wheel} — ближе или дальше; {mouse:right} без движения — отмена", "камера полёт перетаскивание ближе"),
    it("work", "block_turn", "Шаг поворота блоков", "Ctrl при повороте — без шага", "угол градусы стены"),
    it("work", "big_stay_closed", "Большой каталог возвращается", "Вещь из большого каталога поставлена — каталог открывается снова", "каталог большой вернуть закрыть"),
    it("work", "cut_for_models", "Прорезать стену под дверь и окно", "Дверь, окно или другая модель, вдвинутая в стену, получает проём под себя. Shift при установке — в этот раз без проёма", "проём дверь окно модель стена прорезать вырез"),
    it("work", "place_vary", "Разброс при расстановке", "Каждая новая вещь — с небольшим случайным поворотом и размером", "случайно поставить"),
    it("work", "vary_yaw", "Поворот до", "", "разброс случайно угол"),
    it("work", "vary_scale", "Размер ±", "", "разброс случайно размер"),
    it("hints", "hints", "Подсказки внизу", "Строка внизу подсказывает, что можно сделать сейчас", "строка состояния"),
    it("hints", "key_caps", "Клавиши на кнопках", "Маленькая надпись на кнопке — клавиша, которая делает то же самое", "подписи горячие"),
    it("hints", "legend", "Легенда значков", "Окошко: что значит каждый значок на карте", "значки объяснение"),
    it("hints", "lesson_offers", "Предлагать уроки", "Когда инструмент взят впервые — предложить короткий урок о нём", "обучение урок"),
    it("hints", "keys_panel", "«Клавиши сейчас»", "Окошко слева внизу: какие клавиши работают в эту минуту. Свёрнутое — одна строка", "клавиши горячие панель сейчас"),
    it("hints", "game_view_hint_seen", "Совет про игровой свет", "Один раз предложить показать карту как в игре, когда у неё своя погода", "свет погода как в игре совет"),
    it("keys", "hotkeys", "Набор клавиш", "«Как в Hammer» — клавиши старого редактора Valve. Свои клавиши остаются при смене набора", "горячие клавиши hammer"),
    it("keys", "keys", "Свои клавиши", "", "горячие клавиши назначить сменить свои"),
    it("game", "navgen_exe", "Программа NavGen", "Строит карту ходьбы для ботов. Пусто — её обычное место", "навигация боты nav путь"),
    it("game", "library_dir", "Папка наборов", "Где лежат «Наборы»; меняется в окне «Наборы»", "наборы паки библиотека папка"),
];

const LIST_W: f32 = 200.0;
const PAGE_W: f32 = 520.0;
/// The name column of the settings rows: their names are longer than the tool panels'.
const NAME_W: f32 = 180.0;

/// A setting row as the command search lists it.
pub struct Row {
    pub sec: &'static str,
    pub sec_name: &'static str,
    pub field: &'static str,
    pub label: &'static str,
    pub note: &'static str,
    pub words: &'static str,
}

/// The sections: code and name.
pub fn sections() -> impl Iterator<Item = (&'static str, &'static str)> {
    SECS.iter().map(|s| (s.0, s.1))
}

/// Every row of the window, in its order.
pub fn rows() -> impl Iterator<Item = Row> {
    ITEMS.iter().map(|i| Row { sec: i.sec, sec_name: SECS.iter().find(|s| s.0 == i.sec).map_or("", |s| s.1), field: i.field, label: i.label, note: i.note, words: i.words })
}

/// The window opens next on this section, without the search left from before.
pub fn open_at(ctx: &egui::Context, sec: &str) {
    let i = SECS.iter().position(|s| s.0 == sec).unwrap_or(0);
    ctx.data_mut(|d| {
        d.insert_temp(egui::Id::new("settings_sec"), i);
        d.insert_temp(egui::Id::new("settings_find"), String::new());
    });
}

fn find_words(find: &str) -> Vec<String> {
    find.split_whitespace().map(str::to_lowercase).collect()
}

fn found(item: &Item, words: &[String]) -> bool {
    let mut text = format!("{} {} {}", item.label, crate::mouse::words(item.note), item.words);
    if crate::lang::en() {
        text = format!("{text} {} {} {}", crate::lang::tr(item.label), crate::mouse::words(&crate::lang::tr(item.note)), crate::lang::tr(item.words));
    }
    !words.is_empty() && super::extra::words_match(&text, words)
}

/// Every field of a section back to its first-start value.
fn reset_section(s: &mut Settings, sec: &str) {
    let base = Settings::default().json();
    let patch: serde_json::Map<String, serde_json::Value> = ITEMS.iter().filter(|i| i.sec == sec).filter_map(|i| Some((i.field.to_string(), base.get(i.field)?.clone()))).collect();
    match s.merged(&patch) {
        Ok(n) => *s = n,
        Err(e) => crate::wlog!("раздел настроек не сброшен: {e}"),
    }
}

fn metres(units: f64) -> String {
    format!("{} м", crate::names::num(units / crate::build::UNITS_PER_M, 0))
}

/// The value part of a setting's row.
fn control(ui: &mut egui::Ui, field: &str, s: &mut Settings, zoom: &mut f32, bind: &mut super::keybind::BindUi) {
    ui.spacing_mut().slider_width = (ui.available_width() - prop::FIELD_W).max(80.0);
    let pct = |v: f64, _: RangeInclusive<usize>| format!("{:.0} %", v * 100.0);
    let mark = format!("set:{field}");
    match field {
        "ui_scale" => {
            let r = ui.add(egui::Slider::new(zoom, crate::settings::UI_SCALE_MIN..=crate::settings::UI_SCALE_MAX).step_by(0.05).custom_formatter(pct));
            theme::mark(ui.ctx(), mark, r.rect);
            if r.drag_stopped() || (r.changed() && !r.dragged()) {
                s.ui_scale = *zoom;
            }
        }
        "lang" => {
            // each name in its own language, so either one finds it
            let cells = [Cell::new("Русский", "settings:lang:0"), Cell::new("English", "settings:lang:1")];
            if let Some(k) = prop::choice(ui, "settings_lang", &cells, Some(if crate::lang::en() { 1 } else { 0 })) {
                s.lang = Some(if k == 0 { "ru" } else { "en" }.into());
            }
        }
        "simple" => {
            let cells = [Cell::new("Простой", "settings:simple:0"), Cell::new("Полный", "settings:simple:1")];
            if let Some(k) = prop::choice(ui, "settings_simple", &cells, Some(if s.simple { 0 } else { 1 })) {
                s.simple = k == 0;
            }
        }
        "autosave_min" => {
            prop::slider(ui, &mark, &mut s.autosave_min, 1..=30, 1.0, " мин");
        }
        "preset" => {
            let on = s.preset_on();
            let cells: Vec<Cell> = PRESETS
                .iter()
                .enumerate()
                .map(|(k, p)| {
                    let tip = format!(
                        "Дальность {}, деревья и кусты {}, тени в «Как в игре (быстро)»: {}",
                        metres(p.1 as f64),
                        if p.2 > 0.0 { format!("до {}", metres(p.2 as f64)) } else { "все".into() },
                        crate::lit::QUALITY[p.3].0
                    );
                    // the fast light at Высоко shadows four point lights: 25–40 fps where Средне runs at 150+
                    let tip = if k == 2 { format!("{tip}. Тяжело: в «Как в игре (быстро)» около 25–40 кадров в секунду, на «Средне» — 150 и больше") } else { tip };
                    Cell::new(p.0, format!("settings:preset{k}")).tip(tip)
                })
                .collect();
            if let Some(k) = prop::choice(ui, "settings_preset", &cells, on) {
                let p = PRESETS[k];
                s.preset = k as u8 + 1;
                s.draw_distance = p.1;
                s.foliage_distance = p.2;
            }
        }
        "draw_distance" => {
            let r = ui.add(egui::Slider::new(&mut s.draw_distance, 4000.0..=120000.0).logarithmic(true).custom_formatter(|v, _| metres(v)).custom_parser(prop::parse_len));
            theme::mark(ui.ctx(), mark, r.rect);
        }
        "foliage_distance" => {
            let r = ui.add(egui::Slider::new(&mut s.foliage_distance, 0.0..=16000.0).step_by(250.0).custom_formatter(|v, _| if v <= 0.0 { "все".into() } else { metres(v) }).custom_parser(prop::parse_len));
            theme::mark(ui.ctx(), mark, r.rect);
        }
        "fps_limit" => {
            let cells: Vec<Cell> = FPS_CHOICES.iter().map(|f| Cell::new(if *f == 0 { "нет".to_string() } else { f.to_string() }, format!("settings:fps:{f}")).tip(if *f == 0 { "Без предела" } else { "" })).collect();
            if let Some(k) = prop::choice(ui, "settings_fps", &cells, FPS_CHOICES.iter().position(|f| *f == s.fps_limit)) {
                s.fps_limit = FPS_CHOICES[k];
            }
        }
        "background_fps" => {
            const BG: [(u32, &str); 3] = [(0, "как обычно"), (15, "15 кадров"), (30, "30 кадров")];
            let cells: Vec<Cell> = BG.iter().map(|(f, t)| Cell::new(*t, format!("settings:bgfps:{f}"))).collect();
            if let Some(k) = prop::choice(ui, "settings_bgfps", &cells, BG.iter().position(|(f, _)| *f == s.background_fps)) {
                s.background_fps = BG[k].0;
            }
        }
        "vsync" => {
            prop::switch(ui, &mark, &mut s.vsync, "");
        }
        "shadow_auto_cut" => {
            prop::switch(ui, "settings:shadow_keep", &mut s.shadow_auto_cut, "");
        }
        "material_relief" => {
            prop::switch(ui, &mark, &mut s.material_relief, "");
        }
        "daylight" => {
            prop::switch(ui, &mark, &mut s.daylight, "");
        }
        "mouse_sens" => {
            let r = ui.add(egui::Slider::new(&mut s.mouse_sens, 0.1..=5.0).logarithmic(true).max_decimals(2));
            theme::mark(ui.ctx(), mark, r.rect);
        }
        "invert_y" => {
            prop::switch(ui, &mark, &mut s.invert_y, "");
        }
        "fly_speed" => {
            let r = ui.add(egui::Slider::new(&mut s.fly_speed, 25.0..=20000.0).logarithmic(true).custom_formatter(|v, _| format!("{} м/с", crate::names::num(v / crate::build::UNITS_PER_M, 1))).custom_parser(prop::parse_len));
            theme::mark(ui.ctx(), mark, r.rect);
        }
        "fly_accel" => {
            let r = ui.add(egui::Slider::new(&mut s.fly_accel, 0.0..=1.0).suffix(" с").max_decimals(2));
            theme::mark(ui.ctx(), mark, r.rect);
        }
        "fov" => {
            let r = ui.add(egui::Slider::new(&mut s.fov, 40.0..=100.0).suffix("°").max_decimals(0));
            theme::mark(ui.ctx(), mark, r.rect);
        }
        "markers" => {
            prop::switch(ui, &mark, &mut s.markers, "");
        }
        "marker_size" => {
            let r = ui.add(egui::Slider::new(&mut s.marker_size, 0.5..=2.5).custom_formatter(pct));
            theme::mark(ui.ctx(), mark, r.rect);
        }
        "marker_range" => {
            let r = ui.add(egui::Slider::new(&mut s.marker_range, 500.0..=20000.0).logarithmic(true).custom_formatter(|v, _| metres(v)).custom_parser(prop::parse_len));
            theme::mark(ui.ctx(), mark, r.rect);
        }
        "problem_marks" => {
            prop::switch(ui, &mark, &mut s.problem_marks, "");
        }
        "ground_grid" => {
            prop::switch(ui, &mark, &mut s.ground_grid, "");
        }
        "work_grid" => {
            prop::switch(ui, &mark, &mut s.work_grid, "");
        }
        "block_sizes" => {
            prop::switch(ui, &mark, &mut s.block_sizes, "");
        }
        "float_bar" => {
            prop::switch(ui, &mark, &mut s.float_bar, "");
        }
        "handle_size" => {
            let r = ui.add(egui::Slider::new(&mut s.handle_size, 0.75..=2.0).step_by(0.05).custom_formatter(pct));
            theme::mark(ui.ctx(), mark, r.rect);
        }
        "take_along" => {
            prop::switch(ui, &mark, &mut s.take_along, "");
        }
        "move_while_placing" => {
            prop::switch(ui, &mark, &mut s.move_while_placing, "");
        }
        "stick" => {
            prop::switch(ui, &mark, &mut s.stick, "");
        }
        "surface_snap" => {
            prop::switch(ui, &mark, &mut s.surface_snap, "");
        }
        "block_turn" => {
            let steps = crate::editor::BLOCK_TURN_STEPS;
            let cells: Vec<Cell> = steps.iter().map(|a| Cell::new(format!("{}°", crate::names::num(*a as f64, 0)), format!("settings:turn:{a}"))).collect();
            if let Some(k) = prop::choice(ui, "settings_turn", &cells, steps.iter().position(|a| *a == s.block_turn)) {
                s.block_turn = steps[k];
            }
        }
        "big_stay_closed" => {
            let mut on = !s.big_stay_closed;
            if prop::switch(ui, &mark, &mut on, "").changed() {
                s.big_stay_closed = !on;
            }
        }
        "place_vary" => {
            prop::switch(ui, &mark, &mut s.place_vary, "");
        }
        "cut_for_models" => {
            prop::switch(ui, &mark, &mut s.cut_for_models, "");
        }
        "vary_yaw" => {
            let r = ui.add(egui::Slider::new(&mut s.vary_yaw, 0.0..=180.0).suffix("°").max_decimals(0));
            theme::mark(ui.ctx(), mark, r.rect);
        }
        "vary_scale" => {
            let r = ui.add(egui::Slider::new(&mut s.vary_scale, 0.0..=0.3).custom_formatter(pct));
            theme::mark(ui.ctx(), mark, r.rect);
        }
        "hints" => {
            prop::switch(ui, &mark, &mut s.hints, "");
        }
        "key_caps" => {
            prop::switch(ui, "settings:key_caps", &mut s.key_caps, "");
        }
        "legend" => {
            if prop::switch(ui, &mark, &mut s.legend, "").changed() && s.legend {
                // turned on from here, it would open behind this window
                ui.ctx().move_to_top(egui::LayerId::new(egui::Order::Middle, egui::Id::new("legend")));
            }
        }
        "lesson_offers" => {
            let mut on = s.lesson_offers.unwrap_or(true);
            if prop::switch(ui, "set:lesson_offers", &mut on, "").changed() {
                s.lesson_offers = Some(on);
            }
        }
        "hotkeys" => {
            let cells = [Cell::new("Обычные", "settings:hotkeys:default"), Cell::new("Как в Hammer", "settings:hotkeys:hammer").tip("Клавиши Hammer: Shift+S, Shift+E, H / Ctrl+H / U, Ctrl+E, Ctrl+U, Alt+P, Alt+Enter, [ ]")];
            if let Some(k) = prop::choice(ui, "settings_hotkeys", &cells, Some(if s.hotkeys == "hammer" { 1 } else { 0 })) {
                s.hotkeys = if k == 1 { "hammer" } else { "default" }.into();
            }
        }
        "keys_panel" => {
            prop::switch(ui, &mark, &mut s.keys_panel, "");
        }
        "fade_panels" => {
            let mut on = super::fade::on(s.fade_panels);
            if prop::switch(ui, &mark, &mut on, "").changed() {
                s.fade_panels = Some(on);
            }
        }
        "keys" => {
            super::keybind::own_row(ui, s, bind);
        }
        "game_view_hint_seen" => {
            // on means the hint is still to come
            let mut on = !s.game_view_hint_seen;
            if prop::switch(ui, &mark, &mut on, "").changed() {
                s.game_view_hint_seen = !on;
            }
        }
        "library_dir" => {
            let shown = if s.library_dir.trim().is_empty() { "Документы\\RustyHammer\\packs".to_string() } else { s.library_dir.clone() };
            let r = ui.add(egui::Label::new(shown).truncate());
            theme::mark(ui.ctx(), mark, r.rect);
        }
        "discord" => {
            prop::switch(ui, &mark, &mut s.discord, "");
        }
        "discord_map" => {
            ui.add_enabled_ui(s.discord, |ui| prop::switch(ui, &mark, &mut s.discord_map, ""));
        }
        "assist" => {
            prop::switch(ui, &mark, &mut s.assist, "");
        }
        "peer_heads" => {
            prop::switch(ui, &mark, &mut s.peer_heads, "");
        }
        "collab_name" | "collab_addr" => {
            let v = if field == "collab_name" { &mut s.collab_name } else { &mut s.collab_addr };
            let r = ui.add(egui::TextEdit::singleline(v).desired_width(ui.available_width()));
            theme::mark(ui.ctx(), mark, r.rect);
        }
        "navgen_exe" => {
            let r = ui.add(egui::TextEdit::singleline(&mut s.navgen_exe).hint_text("обычное место").desired_width(ui.available_width()));
            theme::mark(ui.ctx(), mark, r.rect);
            if let Some(d) = crate::opt::nav::default_exe() {
                r.on_hover_text(format!("Обычное место: {}", d.display()));
            }
        }
        _ => {}
    }
}

/// A quiet line under a row, in its value column.
fn under(ui: &mut egui::Ui, text: &str) {
    ui.horizontal_top(|ui| {
        ui.add_space(NAME_W);
        let w = ui.available_width();
        ui.vertical(|ui| {
            ui.set_width(w);
            ui.add(egui::Label::new(theme::faint(text)).wrap());
        });
    });
    ui.add_space(prop::GAP + 2.0);
}

fn item_row(ui: &mut egui::Ui, item: &Item, s: &mut Settings, zoom: &mut f32, bind: &mut super::keybind::BindUi) {
    let on = !matches!(item.field, "vary_yaw" | "vary_scale") || s.place_vary;
    let r = ui.add_enabled_ui(on, |ui| {
        prop::row_w(ui, item.label, NAME_W, "", |ui| control(ui, item.field, s, zoom, bind));
        if !item.note.is_empty() {
            ui.add_space(-prop::GAP);
            under(ui, &crate::cmds::fill(item.note));
        }
    });
    theme::mark(ui.ctx(), format!("settings:row:{}", item.field), r.response.rect);
}

/// A section in the list on the left: its icon, its name, and while searching how many settings in it match.
fn sec_entry(ui: &mut egui::Ui, set: &IconSet, icon: Icon, name: &str, on: bool, hits: Option<usize>) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), egui::Sense::click());
    let p = ui.painter();
    if on {
        p.rect_filled(r, 5, theme::ACCENT_BG);
    } else if resp.hovered() {
        p.rect_filled(r, 5, theme::SURFACE_HI);
    }
    let ir = Rect::from_center_size(egui::pos2(r.left() + 17.0, r.center().y), vec2(18.0, 18.0));
    let faded = hits == Some(0);
    let col = if on { ACCENT } else if faded { theme::TEXT_FAINT } else { TEXT_DIM };
    if !icons::paint(p, ir, icon, col, set) {
        p.circle_filled(ir.center(), 3.0, col);
    }
    let tc = if on { theme::TEXT } else if faded { theme::TEXT_FAINT } else { Color32::from_gray(200) };
    p.text(egui::pos2(r.left() + 34.0, r.center().y), egui::Align2::LEFT_CENTER, name, egui::FontId::proportional(13.5), tc);
    if let Some(n) = hits.filter(|n| *n > 0) {
        p.text(egui::pos2(r.right() - 8.0, r.center().y), egui::Align2::RIGHT_CENTER, n.to_string(), egui::FontId::proportional(12.0), theme::TEXT_FAINT);
    }
    resp
}

/// What a section's page has besides its rows.
fn page_extra(ui: &mut egui::Ui, sec: &str, s: &mut Settings, lessons: &mut bool, bind: &mut super::keybind::BindUi) {
    match sec {
        "hints" => {
            ui.add_space(6.0);
            let again = egui::Id::new("settings_hints_again");
            prop::buttons(ui, |ui| {
                let b = ui.button("Открыть обучение");
                theme::mark(ui.ctx(), "settings:lessons", b.rect);
                if b.clicked() {
                    *lessons = true;
                }
                let b = ui.button("Показать все подсказки снова").on_hover_text("Уроки снова предложатся, когда инструмент взят впервые, и заметка о тёмной карте покажется ещё раз");
                theme::mark(ui.ctx(), "settings:hints_again", b.rect);
                if b.clicked() {
                    s.lessons_offered.clear();
                    s.daylight_hint_seen = false;
                    s.hints = true;
                    if s.lesson_offers == Some(false) {
                        s.lesson_offers = Some(true);
                    }
                    ui.data_mut(|d| d.insert_temp(again, true));
                }
            });
            if ui.data(|d| d.get_temp::<bool>(again).unwrap_or(false)) {
                let r = prop::note(ui, "Готово: подсказки и предложения уроков покажутся снова.");
                theme::mark(ui.ctx(), "settings:hints_again_done", r.rect);
            }
        }
        "general" if s.assist => {
            ui.add_space(4.0);
            let r = prop::note_plain(ui, crate::assist::state_line());
            theme::mark(ui.ctx(), "settings:assist_state", r.rect);
            let (exe, cfg) = crate::assist::client_config();
            prop::buttons(ui, |ui| {
                let b = ui.button("Скопировать настройку для помощника").on_hover_text("Кладёт в буфер обмена строки, которые вставляют в настройки программы-помощника: там путь к связующей программе рядом с редактором");
                theme::mark(ui.ctx(), "settings:assist_copy", b.rect);
                if b.clicked() {
                    // a check drives the editor on someone's desktop: the clipboard there is theirs
                    if !crate::input::port_only() {
                        ui.ctx().copy_text(cfg.clone());
                    }
                    crate::wlog!("настройка для помощника скопирована: {}", exe.display());
                    ui.data_mut(|d| d.insert_temp(egui::Id::new("settings_assist_copied"), true));
                }
            });
            if ui.data(|d| d.get_temp::<bool>(egui::Id::new("settings_assist_copied")).unwrap_or(false)) {
                let r = prop::note(ui, "Скопировано. Вставьте это в настройки программы-помощника; как это сделать — в памятке docs/ASSISTANT_MCP.md.");
                theme::mark(ui.ctx(), "settings:assist_copied", r.rect);
            }
        }
        "keys" => {
            ui.add_space(4.0);
            super::keybind::page(ui, s, bind);
        }
        "game" => {
            ui.add_space(4.0);
            prop::note(ui, crate::cmds::fill("Игра, папки с моделями и сборщики карты у каждой карты свои — они в окне «Проект…» ({key:view.palette} → «Проект»)."));
            ui.add_space(6.0);
            let r = prop::note_plain(ui, format!("Настройки хранятся в {}", crate::settings::file().display()));
            theme::mark(ui.ctx(), "settings:file", r.rect);
        }
        _ => {}
    }
}

/// Returns true when the user asked to close it.
pub fn settings(ctx: &egui::Context, u: &mut UiState, s: &mut Settings) -> bool {
    let mut open = true;
    // the window closes in several ways (cross, Esc, the button); a reopened one starts without the
    // unfinished scale drag and without the «Сбросить всё?» question
    let shown = egui::Id::new("settings_shown_pass");
    let pass = ctx.cumulative_pass_nr();
    if ctx.data(|d| d.get_temp::<u64>(shown)).is_none_or(|p| pass > p + 1) {
        u.zoom_edit = None;
        ctx.data_mut(|d| d.remove::<bool>(egui::Id::new("settings_reset_ask")));
    }
    ctx.data_mut(|d| d.insert_temp(shown, pass));
    let set = &u.icons;
    let mut lessons = false;
    let mut zoom = u.zoom_edit.unwrap_or(s.ui_scale);
    let sec_id = egui::Id::new("settings_sec");
    let find_id = egui::Id::new("settings_find");
    let mut sec: &str = ctx.data(|d| d.get_temp::<usize>(sec_id)).and_then(|i| SECS.get(i)).map_or(SECS[0].0, |x| x.0);
    let mut find: String = ctx.data(|d| d.get_temp(find_id)).unwrap_or_default();
    let room = crate::ui::theme::work_rect().height().min(ctx.content_rect().height());
    // title, search and the buttons below take about 150; a page never grows past what the longest needs
    let page_h = (room - 160.0).clamp(240.0, 620.0);
    let win = egui::Window::new("Настройки").constrain_to(crate::ui::theme::work_rect()).id(egui::Id::new("settings")).open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, vec2(0.0, 0.0)).show(ctx, |ui| {
        ui.set_width(LIST_W + 14.0 + PAGE_W);
        let r = ui.add(egui::TextEdit::singleline(&mut find).hint_text("Найти настройку: слово из названия").desired_width(ui.available_width()));
        theme::mark(ui.ctx(), "settings:search", r.rect);
        ui.add_space(6.0);
        let words = find_words(&find);
        let searching = !words.is_empty();
        ui.horizontal_top(|ui| {
            ui.vertical(|ui| {
                ui.set_width(LIST_W);
                ui.spacing_mut().item_spacing.y = 2.0;
                for (code, name, icon) in SECS {
                    let hits = searching.then(|| ITEMS.iter().filter(|i| i.sec == code && found(i, &words)).count());
                    let r = sec_entry(ui, set, icon, name, !searching && sec == code, hits);
                    theme::mark(ui.ctx(), format!("settings:section:{code}"), r.rect);
                    if r.clicked() {
                        sec = code;
                        find.clear();
                    }
                }
            });
            ui.add_space(14.0);
            ui.allocate_ui_with_layout(vec2(PAGE_W, page_h), egui::Layout::top_down(egui::Align::Min), |ui| {
                ui.set_min_size(vec2(PAGE_W, page_h));
                ui.set_max_width(PAGE_W);
                prop::scroll(ui, "settings_page", "settings:page", |ui| {
                    theme::mark(ui.ctx(), "settings:scroll", ui.clip_rect());
                    ui.set_width(ui.available_width() - 6.0);
                    if searching {
                        let mut any = false;
                        for (code, name, icon) in SECS {
                            let list: Vec<&Item> = ITEMS.iter().filter(|i| i.sec == code && found(i, &words)).collect();
                            if list.is_empty() {
                                continue;
                            }
                            any = true;
                            let r = sec_entry(ui, set, icon, name, false, None).on_hover_text("Открыть раздел");
                            theme::mark(ui.ctx(), format!("settings:hit_section:{code}"), r.rect);
                            if r.clicked() {
                                sec = code;
                                find.clear();
                            }
                            for item in list {
                                item_row(ui, item, s, &mut zoom, &mut u.extra.bind);
                            }
                            ui.add_space(6.0);
                        }
                        let keys = super::extra::key_matches(s, &find);
                        if !keys.is_empty() {
                            any = true;
                            let r = sec_entry(ui, set, Icon::SetKeys, "Клавиши", false, None).on_hover_text("Открыть раздел");
                            if r.clicked() {
                                sec = "keys";
                                u.extra.bind.find = find.clone();
                                find.clear();
                            }
                            super::extra::key_grid(ui, "settings_found_keys", &keys);
                        }
                        if !any {
                            let r = prop::note(ui, "Ничего не нашлось. Попробуйте другое слово: «тени», «мышь», «урок».");
                            theme::mark(ui.ctx(), "settings:nothing", r.rect);
                        }
                    } else {
                        // the page says which section it is, as a framed section of the other windows does
                        if let Some((_, name, icon)) = SECS.iter().find(|x| x.0 == sec) {
                            super::form::title(ui, Some(set), Some(*icon), name, "", "settings:title");
                            theme::rule(ui);
                        }
                        if sec == "picture" {
                            prop::row_w(ui, "Скорость сейчас", NAME_W, "", |ui| {
                                let r = ui.add(egui::Label::new(theme::dim(crate::perf::line())).wrap());
                                theme::mark(ui.ctx(), "settings:speed", r.rect);
                            });
                        }
                        for item in ITEMS.iter().filter(|i| i.sec == sec) {
                            item_row(ui, item, s, &mut zoom, &mut u.extra.bind);
                        }
                        page_extra(ui, sec, s, &mut lessons, &mut u.extra.bind);
                    }
                });
            });
        });
        ui.add_space(4.0);
        ui.separator();
        let ask = egui::Id::new("settings_reset_ask");
        let asking = ui.data(|d| d.get_temp::<bool>(ask).unwrap_or(false));
        ui.horizontal(|ui| {
            let name = SECS.iter().find(|x| x.0 == sec).map_or("", |x| x.1);
            let b = ui.add_enabled(!searching, egui::Button::new("Сбросить раздел")).on_hover_text(format!("Вернуть настройки раздела «{name}» как при первом запуске"));
            theme::mark(ui.ctx(), "settings:reset", b.rect);
            if b.clicked() {
                reset_section(s, sec);
                zoom = s.ui_scale;
                crate::wlog!("раздел настроек «{name}» сброшен");
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if !asking {
                    let b = ui.button("Сбросить всё").on_hover_text("Вернуть все настройки как при первом запуске. Знакомство и отметки «не проблема» останутся");
                    theme::mark(ui.ctx(), "settings:reset_all", b.rect);
                    if b.clicked() {
                        ui.data_mut(|d| d.insert_temp(ask, true));
                    }
                } else {
                    if ui.button("Отмена").clicked() {
                        ui.data_mut(|d| d.insert_temp(ask, false));
                    }
                    let b = ui.add(egui::Button::new(RichText::new("Сбросить").color(theme::ACCENT)));
                    theme::mark(ui.ctx(), "settings:reset_yes", b.rect);
                    if b.clicked() {
                        let keep = (s.tour_done, s.problems_ignored_kinds.clone(), s.problems_ignored.clone(), s.lang.clone());
                        *s = Settings::default();
                        (s.tour_done, s.problems_ignored_kinds, s.problems_ignored, s.lang) = keep;
                        zoom = 1.0;
                        crate::wlog!("настройки сброшены");
                        ui.data_mut(|d| d.insert_temp(ask, false));
                    }
                    ui.label("Сбросить все настройки?");
                }
            });
        });
    });
    if let Some(w) = &win {
        crate::ui::theme::mark(ctx, "win:settings", w.response.rect);
    }
    // a row waits for its key only while its page is in front
    if sec != "keys" || !find.trim().is_empty() || !open {
        u.extra.bind.stop();
    }
    let si = SECS.iter().position(|x| x.0 == sec).unwrap_or(0);
    ctx.data_mut(|d| {
        d.insert_temp(sec_id, si);
        d.insert_temp(find_id, find);
    });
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
        ui.label(egui::RichText::new(crate::cmds::fill("Много значков в одном месте: {mouse:left} — список")).size(13.0));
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
    let win = egui::Window::new("Значки на карте").constrain_to(crate::ui::theme::work_rect()).id(egui::Id::new("legend")).open(&mut open).collapsible(true).resizable(false).pivot(egui::Align2::RIGHT_TOP).default_pos(view_rect.right_top() + vec2(-12.0, 12.0)).default_width(280.0);
    crate::ui::theme::fit_window(ctx, win, egui::Id::new("legend")).show(ctx, |ui| {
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
        ui.label(theme::dim(crate::cmds::fill("Переключатель наверху (Alt+1…Alt+7): в режиме «Модели», «Блоки», «Земля», «Свет и мир», «Игровое» или «Оптимизация» слева только его инструменты на клавишах 1–9, нажатием {mouse:left} и рамкой выбираются только его вещи. «Всё» — все инструменты сразу. Поиск команд ({key:view.palette}) находит всё и сам переключит режим.")));
        ui.add_space(10.0);
        ui.label(egui::RichText::new("Сохранность").strong());
        ui.label(theme::dim("Автокопия пишется сама (срок — в настройках); при сохранении остаётся копия прежнего файла."));
    });
}
