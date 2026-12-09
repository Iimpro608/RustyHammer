//! Human names for entity classes and keys, and the one-line title of an entity.

use crate::doc::Ent;

/// The Russian form of a noun after a number: 1 модель, 2 модели, 5 моделей, 21 модель, 11 моделей.
pub fn plural<'a>(n: usize, one: &'a str, few: &'a str, many: &'a str) -> &'a str {
    crate::lang::plural(n, one, few, many)
}

/// A number for reading: at most `places` decimals, no trailing zeros, a decimal comma (12,5 · 3 · 0,25).
pub fn num(v: f64, places: usize) -> String {
    let s = format!("{v:.places$}");
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s };
    let s = if s == "-0" { "0".to_string() } else { s };
    if crate::lang::en() { s } else { s.replace('.', ",") }
}

/// A whole number with a no-break space between thousands: «16 384».
pub fn thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push('\u{A0}');
        }
        out.push(c);
    }
    out
}

/// A number with its noun: `count(3, "модель", "модели", "моделей")` is «3 модели».
pub fn count(n: usize, one: &str, few: &str, many: &str) -> String {
    format!("{n} {}", plural(n, one, few, many))
}
use crate::icons::Icon;

/// Russian name of a class, or the class itself when it has none.
pub fn class_ru(class: &str) -> String {
    let c = class.to_ascii_lowercase();
    let s = match c.as_str() {
        "prop_static" => "Вещь",
        "prop_dynamic" | "prop_dynamic_override" => "Вещь, подвижная",
        "prop_physics" | "prop_physics_multiplayer" | "prop_physics_override" => "Вещь, физическая",
        "prop_detail" => "Мелкая растительность",
        "ambient_generic" => "Звук",
        "env_soundscape" => "Звук окружения",
        "env_soundscape_triggerable" => "Звук окружения по триггеру",
        "env_soundscape_proxy" => "Отсылка к звуку окружения",
        "light" => "Свет",
        "light_spot" => "Прожектор",
        "light_dynamic" => "Свет, динамический",
        "light_environment" => "Солнце и небо",
        "env_sprite" | "env_glow" => "Спрайт",
        "env_fire" => "Огонь",
        "env_fog_controller" => "Туман",
        "env_smokestack" => "Дым",
        "env_wind" => "Ветер",
        "env_tonemap_controller" => "Экспозиция",
        "env_cubemap" => "Точка отражений",
        "env_sun" => "Солнечный диск",
        "env_lightglow" => "Ореол",
        "env_steam" => "Пар",
        "env_spark" => "Искры",
        "env_shake" => "Тряска",
        "info_particle_system" => "Частицы",
        "info_player_start" | "info_player_deathmatch" => "Точка появления",
        "info_target" => "Метка",
        "info_node" => "Узел пути NPC",
        "info_lighting" => "Точка освещения",
        "infodecal" => "Наклейка",
        "info_overlay" => "Наклейка",
        "sky_camera" => "Камера 3D-неба",
        "shadow_control" => "Тени",
        "water_lod_control" => "Дальность воды",
        "move_rope" => "Верёвка, начало",
        "keyframe_rope" => "Верёвка, узел",
        "point_spotlight" => "Луч света",
        "path_track" | "path_corner" => "Точка пути",
        "worldspawn" => "Мир",
        "func_detail" => "Деталь из блоков",
        "func_brush" => "Часть из блоков",
        "func_door" | "func_door_rotating" | "prop_door_rotating" => "Дверь",
        "func_ladder" => "Лестница (блок)",
        "func_areaportal" => "Портал видимости",
        "func_illusionary" => "Призрачный блок",
        "func_water_analog" => "Вода (блок)",
        "func_button" => "Кнопка",
        "func_rot_button" => "Рычаг",
        "func_breakable" => "Разбиваемый блок",
        "func_wall_toggle" => "Часть из блоков",
        "func_rotating" => "Крутящаяся часть",
        "func_reflective_glass" => "Зеркало",
        "func_monitor" => "Экран с камеры",
        "point_camera" => "Камера экрана",
        "func_movelinear" => "Подвижная часть",
        "trigger_multiple" | "trigger_once" => "Зона",
        "trigger_hurt" => "Зона: урон",
        "trigger_push" => "Зона: выталкивает",
        "trigger_teleport" => "Зона: переносит",
        "info_teleport_destination" => "Точка прибытия",
        "logic_branch" => "Состояние: видно или спрятано",
        "logic_relay" => "Цепочка действий",
        "logic_auto" => "Запуск при загрузке карты",
        "point_template" => "Образец для починки",
        "math_counter" => "Счёт нажатий",
        "item_healthkit" => "Аптечка",
        "item_healthvial" => "Аптечка, малая",
        "item_battery" => "Броня",
        "item_healthcharger" => "Зарядник здоровья",
        "item_suitcharger" => "Зарядник брони",
        "point_message" => "Надпись в воздухе",
        "game_text" => "Текст на экране",
        _ => {
            if let Some((k, v)) = crate::things::variant_of(&c) {
                return format!("{}: {v}", k.label);
            }
            if let Some(r) = c.strip_prefix("trigger_") {
                return format!("Триггер {r}");
            }
            if let Some(r) = c.strip_prefix("logic_") {
                return format!("Логика {r}");
            }
            if c.starts_with("npc_") {
                return format!("NPC {}", &c[4..]);
            }
            return class.to_string();
        }
    };
    s.to_string()
}

/// Icon for an entity in lists, the card header and the 3D view.
pub fn icon_of(class: &str, has_model: bool) -> Icon {
    let c = class.to_ascii_lowercase();
    match c.as_str() {
        "light" | "light_dynamic" => Icon::EntLight,
        "light_spot" | "point_spotlight" => Icon::EntSpot,
        "light_environment" => Icon::EntSun,
        "env_fire" => Icon::EntFire,
        "ambient_generic" => Icon::EntSound,
        "env_soundscape" | "env_soundscape_triggerable" | "env_soundscape_proxy" => Icon::EntSoundscape,
        "env_sprite" | "env_glow" | "env_lightglow" => Icon::EntSprite,
        "info_player_start" | "info_player_deathmatch" => Icon::EntSpawn,
        "move_rope" | "keyframe_rope" => Icon::EntRope,
        "env_fog_controller" => Icon::EntFog,
        "sky_camera" => Icon::EntSkyCamera,
        "env_smokestack" => Icon::EntSmoke,
        "env_steam" => Icon::EntSteam,
        "env_spark" => Icon::EntSpark,
        "env_cubemap" => Icon::EntCubemap,
        "info_particle_system" => Icon::EntParticles,
        "item_healthkit" | "item_healthvial" => Icon::EntHealth,
        "item_battery" => Icon::EntArmor,
        "item_healthcharger" | "item_suitcharger" => Icon::EntCharger,
        "trigger_teleport" | "info_teleport_destination" | "info_target_teleport" => Icon::EntTeleport,
        "trigger_hurt" => Icon::EntHurt,
        "trigger_push" => Icon::EntPush,
        "point_message" => Icon::EntText,
        "game_text" | "env_hudhint" | "env_message" => Icon::EntHint,
        _ if c.starts_with("weapon_") => Icon::EntWeapon,
        _ if c.starts_with("item_ammo") || c.starts_with("item_box_") || c == "item_rpg_round" => Icon::EntAmmo,
        _ if c.starts_with("npc_") => Icon::EntNpc,
        _ if has_model => Icon::EntProp,
        _ => Icon::EntGeneric,
    }
}

/// The first letter up, for names the owner typed in lower case shown next to ready-made ones.
pub fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or_else(String::new, |f| f.to_uppercase().chain(c).collect())
}

/// Last path element without folders and extension.
pub fn short(path: &str) -> String {
    let n = path.rsplit(['/', '\\']).next().unwrap_or(path);
    n.rsplit_once('.').map(|(a, _)| a).unwrap_or(n).to_string()
}

/// "Вещь: корыто", "Звук окружения: widowsfield.yard", "Свет". `display` gives the owner's Russian name of a model.
pub fn title(e: &Ent, display: impl Fn(&str) -> Option<String>) -> (String, String) {
    let class = e.class();
    let kind = if crate::things::is_still_prop(e) { "Вещь".to_string() } else { class_ru(class) };
    let c = class.to_ascii_lowercase();
    let detail = if let Some(m) = e.get("model").filter(|m| m.ends_with(".mdl")) {
        display(&crate::vfs::normalize(m)).unwrap_or_else(|| short(m))
    } else if c == "ambient_generic" {
        e.get("message").map(short).unwrap_or_default()
    } else if c.starts_with("env_soundscape") {
        crate::zones::title(e.get("soundscape").unwrap_or(""))
    } else if c == "env_sprite" || c == "env_glow" {
        e.get("model").map(short).unwrap_or_default()
    } else {
        e.get("targetname").unwrap_or("").to_string()
    };
    (kind, detail)
}

pub fn title_line(e: &Ent, display: impl Fn(&str) -> Option<String>) -> String {
    let (k, d) = title(e, display);
    if d.is_empty() { k } else { format!("{k}: {d}") }
}

/// Caption for a keyvalue in the key table.
pub fn key_ru(key: &str) -> Option<&'static str> {
    Some(match key.to_ascii_lowercase().as_str() {
        "classname" => "Класс",
        "origin" => "Место",
        "angles" => "Поворот",
        "targetname" => "Имя",
        "parentname" => "Родитель",
        "target" => "Цель",
        "model" => "Модель",
        "skin" => "Окраска",
        "modelscale" | "uniformscale" => "Размер",
        "solid" => "Столкновения",
        "disableshadows" => "Без теней",
        "fademindist" => "Начало исчезания",
        "fademaxdist" => "Конец исчезания",
        "fadescale" => "Множитель исчезания",
        "spawnflags" => "Флаги",
        "_light" => "Цвет и яркость",
        "_lighthdr" => "Цвет и яркость (HDR)",
        "_lightscalehdr" => "Множитель HDR",
        "_ambient" => "Рассеянный свет",
        "_fifty_percent_distance" => "Половина яркости на",
        "_zero_percent_distance" => "Гаснет на",
        "_constant_attn" => "Затухание: постоянное",
        "_linear_attn" => "Затухание: линейное",
        "_quadratic_attn" => "Затухание: квадратичное",
        "_cone" => "Конус",
        "_inner_cone" => "Внутренний конус",
        "_exponent" => "Резкость края",
        "_distance" => "Дальность",
        "pitch" => "Наклон",
        "style" => "Стиль мерцания",
        "message" => "Звук",
        "health" => "Громкость",
        "radius" => "Радиус",
        "soundscape" => "Звуковая сцена",
        "rendercolor" => "Цвет",
        "renderamt" => "Непрозрачность",
        "rendermode" => "Режим смешивания",
        "renderfx" => "Эффект",
        "scale" => "Масштаб",
        "framerate" => "Кадров в секунду",
        "glowproxysize" => "Размер ореола",
        "hdrcolorscale" => "Яркость HDR",
        "firesize" => "Размер огня",
        "fireattack" => "Разгорается за",
        "firetype" => "Тип огня",
        "ignitionpoint" => "Точка воспламенения",
        "damagescale" => "Урон",
        "fogcolor" => "Цвет тумана",
        "fogcolor2" => "Второй цвет тумана",
        "fogstart" => "Туман от",
        "fogend" => "Туман до",
        "fogmaxdensity" => "Плотность тумана",
        "fogenable" => "Туман включён",
        "farz" => "Дальность видимости",
        "skyname" => "Небо",
        "width" => "Толщина",
        "slack" => "Провисание",
        "nextkey" => "Следующий узел",
        "ropematerial" => "Материал верёвки",
        "subdiv" => "Сегменты",
        "effect_name" => "Эффект",
        "start_active" => "Сразу включено",
        "wf_edit" => "Правка владельца",
        "rh_still" => "Неподвижная (режим)",
        "rh_name" => "Подпись в редакторе",
        "rh_mech" => "Тип механизма",
        "rh_hinge_side" => "Сторона петель",
        "rh_leaf" => "Створка проёма",
        "rh_set" => "Набор сменных частей",
        "distance" => "Угол / ход",
        "speed" => "Скорость",
        "wait" => "Задержка закрытия",
        "forceclosed" => "Закрывать силой",
        "solidbsp" => "Столкновения блока",
        _ => return None,
    })
}

/// Russian caption (if known) and hover tooltip with the raw VMF key name for key-value tables.
pub fn key_caption_and_tip(key: &str) -> (Option<String>, String) {
    let low = key.to_ascii_lowercase();
    if let Some(slot) = crate::slots::index_of(&low) {
        return (
            Some(format!("Материал модели {}", slot + 1)),
            format!("{key} — замена материала модели (слот {slot}: исходный>новый)"),
        );
    }
    match low.as_str() {
        "classname" => (
            Some("Класс".into()),
            format!("{key} — игровой класс объекта. Меняется через настройки карточки"),
        ),
        "model" => (
            Some("Модель".into()),
            format!("{key} — путь к файлу модели (.mdl)"),
        ),
        "ropematerial" => (
            Some("Материал верёвки".into()),
            format!("{key} — путь к материалу верёвки"),
        ),
        _ => match key_ru(key) {
            Some(ru) => (Some(ru.to_string()), format!("{key} — {ru}")),
            None => (None, format!("Ключ VMF: {key}")),
        },
    }
}

#[cfg(test)]
mod plural_tests {
    use super::count;

    #[test]
    fn forms() {
        let f = |n| count(n, "модель", "модели", "моделей");
        assert_eq!(f(1), "1 модель");
        assert_eq!(f(3), "3 модели");
        assert_eq!(f(5), "5 моделей");
        assert_eq!(f(11), "11 моделей");
        assert_eq!(f(12), "12 моделей");
        assert_eq!(f(21), "21 модель");
        assert_eq!(f(104), "104 модели");
        assert_eq!(f(0), "0 моделей");
        assert_eq!(super::num(123.40000152, 0), "123");
        assert_eq!(super::num(1.5049999, 2), "1,5");
        assert_eq!(super::num(-0.001, 2), "0");
    }

    #[test]
    fn key_captions_cover_model_and_material_swaps() {
        let (cap, tip) = super::key_caption_and_tip("model");
        assert_eq!(cap.as_deref(), Some("Модель"));
        assert!(tip.contains("model"));

        let (cap, tip) = super::key_caption_and_tip("rh_mat1");
        assert_eq!(cap.as_deref(), Some("Материал модели 2"));
        assert!(tip.contains("rh_mat1"));

        let (cap, tip) = super::key_caption_and_tip("rh_mat2");
        assert_eq!(cap.as_deref(), Some("Материал модели 3"));
        assert!(tip.contains("rh_mat2"));

        let (cap, tip) = super::key_caption_and_tip("classname");
        assert_eq!(cap.as_deref(), Some("Класс"));
        assert!(tip.contains("classname"));
    }
}
