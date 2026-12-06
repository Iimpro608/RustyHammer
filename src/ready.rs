//! «Проверить карту»: a short list of what will stop the build or spoil the game, each row leading to its
//! place. Every row stands on a fact of the map, or on what vbsp said about a copy of it: nothing is guessed.

use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use bevy::prelude::*;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::actions::ActionResult;
use crate::editor::Editor;
use crate::plainbuild::{HoleSlot, HoleTest};
use crate::work::{Problems, Trouble};

#[derive(Clone, Debug, serde::Serialize)]
pub struct Row {
    pub key: String,
    /// Stops the build, or breaks the map in the game; otherwise it spoils it.
    pub stop: bool,
    pub text: String,
    pub why: String,
    /// What the row's click does, in a word or two.
    pub button: String,
    /// Commands the click runs.
    pub go: Vec<Value>,
}

#[derive(Clone, Debug, Default)]
pub enum Holes {
    #[default]
    NotRun,
    Running,
    Done(HoleTest),
    Failed(String),
}

#[derive(Default)]
struct State {
    rows: Vec<Row>,
    map: Option<PathBuf>,
    key: Option<(u64, u64)>,
    holes: Holes,
    /// The map state the hole test ran on; a later edit makes its answer old.
    holes_key: Option<(u64, u64)>,
    job: Option<HoleSlot>,
    fresh: bool,
    /// The limits chip as the last scan saw it: it is measured after an edit, so it can change later.
    chip: Option<crate::limits::Level>,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);
/// The last finished build's water the game does not treat as water, and the map it was built from.
static DRY: Mutex<Option<(PathBuf, Vec<([f32; 3], [f32; 3])>)>> = Mutex::new(None);

/// What the build of `map` found about its water, for the next scan.
pub fn set_dry(map: &std::path::Path, boxes: Vec<([f32; 3], [f32; 3])>) {
    *DRY.lock().unwrap() = Some((map.to_path_buf(), boxes));
}

/// Water brushes of the open map whose box is one the last build of this map left without water.
fn dry_water(world: &World, path: &std::path::Path) -> Vec<u64> {
    let Some((map, boxes)) = DRY.lock().unwrap().clone() else { return vec![] };
    let Some(b) = world.get_resource::<crate::brushes::Brushes>() else { return vec![] };
    if map != path || boxes.is_empty() {
        return vec![];
    }
    let near = |a: [f64; 3], c: [f32; 3]| (0..3).all(|k| (a[k] - c[k] as f64).abs() < 1.5);
    let mut ids: Vec<u64> = b.info.iter().filter(|(_, i)| i.geo.water && boxes.iter().any(|(lo, hi)| near(i.geo.lo, *lo) && near(i.geo.hi, *hi))).map(|(id, _)| *id).collect();
    ids.sort_unstable();
    ids
}
static OPEN: AtomicBool = AtomicBool::new(false);

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    let mut g = STATE.lock().unwrap();
    f(g.get_or_insert_with(State::default))
}

pub fn is_open() -> bool {
    OPEN.load(Ordering::Relaxed)
}

pub fn set_open(on: bool) {
    OPEN.store(on, Ordering::Relaxed);
}

/// The rows of the last scan, for the window and the build dialog.
pub fn rows() -> Vec<Row> {
    with(|s| s.rows.clone())
}

pub fn holes() -> Holes {
    with(|s| s.holes.clone())
}

/// The hole test's answer is about the map as it was when it ran.
pub fn holes_current(world: &World) -> bool {
    let k = world.get_resource::<Editor>().map(|e| (e.doc.epoch, e.revision));
    with(|s| s.holes_key.is_some() && s.holes_key == k)
}

// what vrad bakes; light_dynamic and point_spotlight light nothing in the built map
const LIGHTS: [&str; 3] = ["light", "light_spot", "light_environment"];
/// Rows of one kind beyond this are counted in one row.
const MANY: usize = 3;

/// Selects and frames things; a brush thing (door, trigger, areaportal) by its blocks, which is how it is picked.
fn select_focus(doc: &crate::doc::Doc, ids: &[u64]) -> Vec<Value> {
    let (points, brushy): (Vec<u64>, Vec<u64>) = ids.iter().partition(|id| doc.is_point(**id));
    let solids: Vec<u64> = doc.solids().filter(|(_, o)| o.entity().is_some_and(|e| brushy.contains(&e))).map(|(s, _)| s).collect();
    let mut go = Vec::new();
    if !points.is_empty() {
        go.push(json!({"cmd": "select", "ids": points, "exact": true}));
    }
    if !solids.is_empty() {
        go.push(json!({"cmd": "brush", "op": "select", "ids": solids}));
    }
    let all: Vec<u64> = points.iter().chain(solids.iter()).copied().collect();
    if !all.is_empty() {
        go.push(json!({"cmd": "focus", "ids": all}));
    }
    go
}

fn names(list: &[String]) -> String {
    let mut s: Vec<String> = list.iter().take(MANY).map(|n| format!("«{}»", crate::names::short(n))).collect();
    if list.len() > MANY {
        s.push(format!("и ещё {}", list.len() - MANY));
    }
    s.join(", ")
}

/// The list for the open map. The hole row comes from the last hole test of this map state.
pub fn scan(world: &mut World) -> Vec<Row> {
    let mut rows = Vec::new();
    if world.get_resource::<Editor>().is_none() {
        return rows;
    }
    let _ = crate::work::scan(world);
    let ed = world.resource::<Editor>();
    let key = (ed.doc.epoch, ed.revision);
    let path = ed.doc.path.clone();

    // what vbsp said about a copy of the map
    if with(|s| s.holes_key == Some(key)) {
        if let Holes::Done(h) = holes() {
            if h.leak && h.portal {
                let mut go = vec![json!({"cmd": "leak", "op": "show"})];
                if let Some(b) = h.portal_brush {
                    go.push(json!({"cmd": "brush", "op": "select", "ids": [b]}));
                }
                rows.push(Row {
                    key: "portal".into(),
                    stop: true,
                    text: "Заслонка видимости не закрывает свой проём".into(),
                    why: "В обход неё есть щель между двумя частями карты: сборка остановится. Закройте щель блоком или растяните заслонку на весь проём.".into(),
                    button: "Показать, где".into(),
                    go,
                });
            } else if h.leak && h.trail.as_ref().is_some_and(|t| t.thing_outside()) {
                rows.push(Row {
                    key: "hole".into(),
                    stop: true,
                    text: match &h.thing {
                        Some((t, _)) => format!("Вещь «{t}» стоит снаружи карты, в пустоте"),
                        None => "Вещь стоит снаружи карты, в пустоте".into(),
                    },
                    why: "Сборка считает это дырой: видимость не посчитается, и в игре карта будет тормозить. Перенесите вещь внутрь карты или удалите.".into(),
                    button: "Показать".into(),
                    go: vec![json!({"cmd": "leak", "op": "show"})],
                });
            } else if h.leak {
                rows.push(Row {
                    key: "hole".into(),
                    stop: true,
                    text: match &h.thing {
                        Some((t, _)) => format!("Дыра наружу: к ней есть путь от вещи «{t}»"),
                        None => "Дыра наружу, в пустоту".into(),
                    },
                    why: "Сборка остановится: карта должна быть закрыта со всех сторон. Яркая линия покажет путь до дыры — закройте её блоком или небом.".into(),
                    button: "Показать, где".into(),
                    go: vec![json!({"cmd": "leak", "op": "show"})],
                });
            } else if let Some(e) = &h.error {
                rows.push(Row { key: "vbsp".into(), stop: true, text: "Сборка не пройдёт".into(), why: e.clone(), button: String::new(), go: Vec::new() });
            }
            for b in h.lonely_portals.iter().take(MANY) {
                rows.push(Row {
                    key: format!("portal_lonely:{b}"),
                    stop: false,
                    text: format!("Заслонка видимости (блок №{b}) не стоит в проёме"),
                    why: "Она не разделяет две части карты, поэтому ничего не скрывает. Поставьте её точно в проём между комнатами, от стены до стены.".into(),
                    button: "Выбрать".into(),
                    go: vec![json!({"cmd": "brush", "op": "select", "ids": [b]}), json!({"cmd": "focus", "ids": [b]})],
                });
            }
            if h.lonely_portals.len() > MANY {
                let rest: Vec<u64> = h.lonely_portals[MANY..].to_vec();
                rows.push(Row {
                    key: "portal_lonely:more".into(),
                    stop: false,
                    text: format!("И ещё заслонок не в проёме: {}", rest.len()),
                    why: "Они тоже ничего не скрывают. Поставьте каждую точно в проём между комнатами.".into(),
                    button: "Выбрать все".into(),
                    go: vec![json!({"cmd": "brush", "op": "select", "ids": rest.clone()}), json!({"cmd": "focus", "ids": rest})],
                });
            }
        }
    }

    let items = world.resource::<Problems>().items.clone();
    let of = |k: Trouble| items.iter().filter(|p| p.kind == k).cloned().collect::<Vec<_>>();
    if !of(Trouble::NoSpawn).is_empty() {
        rows.push(Row {
            key: "no_spawn".into(),
            stop: true,
            text: "Нет точки появления игрока".into(),
            why: Trouble::NoSpawn.why().into(),
            button: "Поставить".into(),
            go: vec![json!({"cmd": "tool", "name": "thing", "kind": "spawn"})],
        });
    }
    for p in of(Trouble::SpawnStuck).iter().take(MANY) {
        rows.push(Row {
            key: format!("spawn_stuck:{}", p.id),
            stop: true,
            text: format!("Точка появления: {}", p.detail),
            why: Trouble::SpawnStuck.why().into(),
            button: "Показать".into(),
            go: select_focus(&world.resource::<Editor>().doc, &[p.id]),
        });
    }
    let stuck = of(Trouble::SpawnStuck);
    if stuck.len() > MANY {
        let ids: Vec<u64> = stuck[MANY..].iter().map(|p| p.id).collect();
        rows.push(Row {
            key: "spawn_stuck:more".into(),
            stop: true,
            text: format!("И ещё застрявших точек появления: {}", ids.len()),
            why: Trouble::SpawnStuck.why().into(),
            button: "Показать все".into(),
            go: select_focus(&world.resource::<Editor>().doc, &ids),
        });
    }
    let links = of(Trouble::BrokenLink);
    if !links.is_empty() {
        let ids: Vec<u64> = links.iter().map(|p| p.id).collect();
        rows.push(Row {
            key: "links".into(),
            stop: false,
            text: if links.len() == 1 { format!("Связь на несуществующее имя: {}", links[0].detail) } else { format!("Связей на несуществующие имена: {}", links.len()) },
            why: Trouble::BrokenLink.why().into(),
            button: "Показать".into(),
            go: select_focus(&world.resource::<Editor>().doc, &ids),
        });
    }
    let doors = portal_doors(&world.resource::<Editor>().doc);
    if !doors.is_empty() {
        let ids: Vec<u64> = doors.iter().map(|d| d.0).collect();
        rows.push(Row {
            key: "portal_door".into(),
            stop: false,
            text: format!("Заслонка видимости ждёт дверь «{}», а такой двери нет", doors[0].1),
            why: "Заслонка открывается вместе со своей дверью. Без двери она всегда закрыта: за ней ничего не видно. Укажите ей дверь или уберите имя.".into(),
            button: "Показать".into(),
            go: select_focus(&world.resource::<Editor>().doc, &ids),
        });
    }
    let out = of(Trouble::Outside);
    if !out.is_empty() {
        let ids: Vec<u64> = out.iter().map(|p| p.id).collect();
        rows.push(Row {
            key: "outside".into(),
            stop: false,
            text: format!("Вещи за краем карты: {}", out.len()),
            why: Trouble::Outside.why().into(),
            button: "Показать".into(),
            go: select_focus(&world.resource::<Editor>().doc, &ids),
        });
    }
    let gaps = crate::gaps::current(world);
    let mut plates: Vec<u64> = gaps.iter().map(|g| g.plate).collect();
    plates.dedup();
    if let Some(g) = plates.first().and_then(|p| crate::gaps::widest(&gaps, *p)) {
        rows.push(Row {
            key: "gap".into(),
            stop: false,
            text: if plates.len() == 1 { crate::brushes::gap_text(g) } else { format!("Щель: свет пройдёт — щелей у пола и потолка: {}", plates.len()) },
            why: "В игре по шву пройдёт полоса света, даже в закрытую комнату. Нажмите — редактор покажет плиту, а «Прижать» на её карточке закроет щель.".into(),
            button: "Показать".into(),
            go: vec![json!({"cmd": "brush", "op": "select", "ids": [g.plate]}), json!({"cmd": "focus", "ids": [g.plate]})],
        });
    }
    let reach = crate::bounds::find(&world.resource::<Editor>().doc, &mut Default::default()).reach;
    if reach > crate::bounds::LIMIT {
        rows.push(Row {
            key: "edge".into(),
            stop: true,
            text: format!("Карта выходит за предел движка: {:.0} при пределе {:.0}", reach, crate::bounds::LIMIT),
            why: "Всё, что дальше предела, сборка выбросит или откажется собирать. Окно «Границы мира» покажет, что торчит.".into(),
            button: "Границы мира".into(),
            go: vec![json!({"cmd": "bounds", "show": true})],
        });
    }

    // content the map uses that is nowhere
    let game_missing = world.get_resource::<crate::app::project::ProjectState>().and_then(|s| s.cur.as_ref()).is_some_and(|l| l.proj.game_content && l.game_dir().filter(|g| crate::app::project::is_gmod(g)).is_none());
    if game_missing {
        rows.push(Row {
            key: "no_game".into(),
            stop: false,
            text: "Игра Garry's Mod не найдена".into(),
            why: "Без неё не проверить, есть ли модели и материалы карты, и сборка их не увидит.".into(),
            button: "Настройки сборки".into(),
            go: vec![json!({"cmd": "build_settings", "show": true})],
        });
    } else if let Some(lib) = world.get_resource::<crate::assets::Lib>() {
        let doc = &world.resource::<Editor>().doc;
        let entries = crate::content::shared().entries.clone();
        let u = crate::content::usage(&lib.vfs, &crate::content::refs(doc), &entries);
        for (kind, what, why, stop) in [
            (crate::content::Kind::Model, "Не найдены модели", "В игре вместо них будет красная надпись ERROR, а неподвижные сборка выбросит.", true),
            (crate::content::Kind::Material, "Не найдены материалы", "В игре на их месте будет розово-чёрная шахматка.", false),
            (crate::content::Kind::Sound, "Не найдены звуки", "Эти звуки в игре не зазвучат.", false),
        ] {
            let m: Vec<&crate::content::Missing> = u.missing.iter().filter(|m| m.kind == kind).collect();
            if m.is_empty() {
                continue;
            }
            let list: Vec<String> = m.iter().map(|m| m.name.clone()).collect();
            let ids: Vec<u64> = m.iter().flat_map(|m| m.ids.iter().copied()).collect();
            let (points, solids): (Vec<u64>, Vec<u64>) = ids.into_iter().partition(|id| doc.get(*id).is_some());
            let mut go = Vec::new();
            // the faces themselves, ground squares too, so the material can be swapped right there
            if !solids.is_empty() {
                go.push(json!({"cmd": "face", "op": "clear"}));
                for id in &solids {
                    let Some(text) = doc.solid(*id) else { continue };
                    for (side, kv) in crate::brushedit::side_kvs(text).iter().enumerate() {
                        let mat = kv.iter().find(|(k, _)| k.eq_ignore_ascii_case("material")).map(|(_, v)| crate::vfs::normalize(v));
                        if mat.is_some_and(|m| list.iter().any(|n| crate::vfs::normalize(n) == m)) {
                            go.push(json!({"cmd": "face", "op": "select", "brush": id, "side": side, "add": true}));
                        }
                    }
                }
                go.push(json!({"cmd": "focus", "ids": solids}));
            }
            if !points.is_empty() {
                go.extend(select_focus(&world.resource::<Editor>().doc, &points));
            }
            rows.push(Row { key: format!("missing_{}", match kind { crate::content::Kind::Model => "model", crate::content::Kind::Material => "material", _ => "sound" }), stop, text: format!("{what}: {}", names(&list)), why: why.into(), button: "Показать".into(), go });
        }
        if let Some(first) = u.broken.first() {
            let list: Vec<String> = u.broken.iter().map(|b| b.name.clone()).collect();
            let ids: Vec<u64> = u.broken.iter().flat_map(|b| b.ids.iter().copied()).collect();
            let file = first.part.rsplit('/').next().unwrap_or(&first.part);
            rows.push(Row {
                key: "broken_model".into(),
                stop: true,
                text: format!("Модели без своих файлов: {}", names(&list)),
                why: format!(
                    "У модели «{}» {} нет файла {}. Без него её не видно ни здесь (вместо неё стоит ящик-заглушка), ни в игре, и сборка её выбросит. Поставьте другую модель или добавьте недостающий файл.",
                    first.name, first.from, file
                ),
                button: "Показать".into(),
                go: select_focus(doc, &ids),
            });
        }
    }

    // reflections: shiny brushes with no point to reflect from, or points whose pictures the game has not taken
    if let Some(lib) = world.get_resource::<crate::assets::Lib>().filter(|_| !game_missing) {
        let doc = &world.resource::<Editor>().doc;
        let shiny = crate::cubemaps::shiny(&lib.vfs, doc);
        let points = crate::cubemaps::points(doc);
        if !shiny.is_empty() && points == 0 {
            rows.push(Row {
                key: "no_cubemap".into(),
                stop: false,
                text: format!("Блестящее без точки отражений: {}", names(&shiny)),
                why: "Металл, плитка, стекло и вода отражают картинку из ближайшей точки отражений. Без неё в игре они не отразят то, что вокруг. Поставьте точку посреди комнаты на высоте глаз.".into(),
                button: "Поставить точку".into(),
                go: vec![json!({"cmd": "tool", "name": "thing", "kind": "cubemap"})],
            });
        }
        let built = crate::plainbuild::current(world).and_then(|(_, s)| s.ok()).map(|s| s.out.join(format!("{}.bsp", s.name))).filter(|p| p.is_file()).and_then(|p| crate::cubemaps::built(&p).ok());
        if let Some(b) = built.filter(|b| points > 0 && b.points > 0 && !b.complete()) {
            let left = b.points - (if b.hdr { b.taken.min(b.taken_hdr) } else { b.taken }).min(b.points);
            rows.push(Row {
                key: "cubemaps".into(),
                stop: false,
                text: if left == b.points { format!("Отражения не собраны: точек {}", b.points) } else { format!("Отражения не сняты в {} из {} точек", left, b.points) },
                why: "Сборка ставит точки отражений, но картинку в них снимает только сама игра. Пока она не снята, блестящее в игре ничего не отражает и выглядит матовым.".into(),
                button: "Собрать отражения…".into(),
                go: vec![json!({"cmd": "cubemaps", "op": "ask"})],
            });
        }
    }

    let doc = &world.resource::<Editor>().doc;
    let lit =doc.heads().iter().any(|(_, h)| LIGHTS.iter().any(|c| h.class().eq_ignore_ascii_case(c)));
    if !lit {
        rows.push(Row {
            key: "no_light".into(),
            stop: false,
            text: "На карте нет ни одного источника света".into(),
            why: NO_LIGHT.into(),
            button: "Поставить свет".into(),
            go: vec![json!({"cmd": "tool", "name": "light"})],
        });
    }

    let chip = crate::limits::chip();
    let chip_level = chip.level;
    if let Some(level) = chip.level.filter(|l| *l != crate::limits::Level::Ok) {
        let over = level == crate::limits::Level::Over;
        rows.push(Row {
            key: "limits".into(),
            stop: over,
            text: if over { format!("Предел движка переполнен — {}", chip.text) } else { format!("Карта близко к пределу движка — {}", chip.text) },
            why: if over { "С переполненным пределом сборка не пройдёт. Окно «Лимиты движка» покажет, что его ест и как освободить.".into() } else { "Пока собирается, но запаса мало. Окно «Лимиты движка» покажет, что его ест.".into() },
            button: "Лимиты движка".into(),
            go: vec![json!({"cmd": "limits", "open": true})],
        });
    }

    let dry = dry_water(world, &path);
    if !dry.is_empty() {
        rows.push(Row {
            key: "dry_water".into(),
            stop: false,
            text: "В этой воде предметы не будут плавать".into(),
            why: "По последней сборке игра не считает её водой: она целиком ниже пола карты или за её стенами, там для движка камень. Поднимите воду выше пола карты и соберите снова.".into(),
            button: "Показать".into(),
            go: vec![json!({"cmd": "brush", "op": "select", "ids": dry}), json!({"cmd": "focus", "ids": dry})],
        });
    }
    if world.resource::<Editor>().doc.is_dirty() {
        rows.push(Row {
            key: "unsaved".into(),
            stop: false,
            text: "Карта не сохранена".into(),
            why: "Собрать можно и так, но если редактор закроется, правки пропадут.".into(),
            button: "Сохранить".into(),
            go: vec![json!({"cmd": "save"})],
        });
    }

    rows.sort_by_key(|r| !r.stop);
    with(|s| {
        if s.map.as_ref() != Some(&path) {
            s.holes = Holes::NotRun;
            s.holes_key = None;
            s.job = None;
        }
        s.map = Some(path);
        s.key = Some(key);
        s.chip = chip_level;
        s.rows = rows.clone();
    });
    rows
}

/// vrad++ with no light entity writes every lightmap sample at one flat value (204,204,204 at exponent -11,
/// about a tenth of full light): the map is neither black nor fullbright but evenly dim, with no shadows.
const NO_LIGHT: &str = "В игре всё будет ровно тусклым, почти тёмным: без солнца, без теней и без бликов. Поставьте солнце в окне «Мир» или лампы.";

/// Areaportals waiting for a door (`target`) that no entity is named.
fn portal_doors(doc: &crate::doc::Doc) -> Vec<(u64, String)> {
    let heads = doc.heads();
    let named: std::collections::HashSet<String> = heads.iter().filter_map(|(_, h)| h.get("targetname").map(|n| n.to_ascii_lowercase())).collect();
    heads
        .iter()
        .filter(|(_, h)| h.class().eq_ignore_ascii_case("func_areaportal"))
        .filter_map(|(id, h)| h.get("target").filter(|t| !t.trim().is_empty() && !named.contains(&t.to_ascii_lowercase())).map(|t| (*id, t.to_string())))
        .collect()
}

/// Saving reads the written text back as a new document (a new epoch) of the same map: a hole test of the map as
/// it was saved still holds.
pub fn saved(before: u64, after: u64, revision: u64) {
    with(|s| {
        if s.holes_key == Some((before, revision)) {
            s.holes_key = Some((after, revision));
        }
    });
}

/// Whether the hole test's answer is about the map as it is now (kept by `poll` for the window).
pub fn holes_fresh() -> bool {
    with(|s| s.fresh)
}

/// The open window's rows follow the map, at most this often while it is being edited.
const RESCAN: std::time::Duration = std::time::Duration::from_millis(700);

/// Looks after a running hole test: its answer goes into the state and, for a leak, the trail. Keeps the open
/// window's rows up with the map.
pub fn poll(world: &mut World, mut last: Local<Option<std::time::Instant>>, mut was_busy: Local<bool>) {
    let key = world.get_resource::<Editor>().map(|e| (e.doc.epoch, e.revision));
    let chip = crate::limits::chip().level;
    // a build or the game taking reflections changes the built map, which some rows read
    let busy = crate::buildjob::running(world) || crate::cubemaps::busy();
    let finished = std::mem::replace(&mut *was_busy, busy) && !busy;
    let stale = with(|s| {
        s.fresh = s.holes_key.is_some() && s.holes_key == key;
        if finished {
            s.key = None;
        }
        s.key != key || s.chip != chip
    });
    if is_open() && stale && key.is_some() && last.is_none_or(|t| t.elapsed() > RESCAN) {
        *last = Some(std::time::Instant::now());
        scan(world);
    }
    let done = with(|s| s.job.as_ref().and_then(|j| j.lock().unwrap().take()));
    let Some(r) = done else { return };
    let trail = match &r {
        Ok(h) => h.trail.clone(),
        Err(_) => None,
    };
    with(|s| {
        s.job = None;
        s.holes = match r {
            Ok(h) => Holes::Done(h),
            Err(e) => Holes::Failed(e),
        };
    });
    if trail.is_some() {
        crate::leak::set(trail);
    }
    if world.get_resource::<Editor>().is_some() {
        scan(world);
    }
}

/// A start that fails stays in the window as the hole test's result, with its reason.
fn start_holes(world: &mut World) -> Result<(), String> {
    let r = try_start_holes(world);
    if let Err(e) = &r {
        let key = world.get_resource::<Editor>().map(|e| (e.doc.epoch, e.revision));
        with(|s| {
            s.holes = Holes::Failed(e.clone());
            s.holes_key = key;
        });
    }
    r
}

fn try_start_holes(world: &mut World) -> Result<(), String> {
    if with(|s| s.job.is_some()) {
        return Ok(());
    }
    if crate::buildjob::busy() || world.get_resource::<crate::buildjob::BuildUi>().is_some_and(|b| b.job.as_ref().is_some_and(|j| j.running())) {
        return Err("Идёт сборка — дыры проверю, когда она закончится.".into());
    }
    let slot = crate::plainbuild::hole_test(world)?;
    let key = world.get_resource::<Editor>().map(|e| (e.doc.epoch, e.revision));
    with(|s| {
        s.job = Some(slot);
        s.holes = Holes::Running;
        s.holes_key = key;
    });
    Ok(())
}

#[derive(Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(deny_unknown_fields)]
pub struct ReadyReq {
    /// state (default), scan, open (scan, window, hole test), close, holes (run the hole test again), stop (the hole test).
    #[serde(default)]
    pub op: Option<String>,
}

pub fn state_json(world: &World) -> Value {
    let rows = rows();
    let holes = match holes() {
        Holes::NotRun => json!({"state": "not_run"}),
        Holes::Running => json!({"state": "running"}),
        Holes::Failed(e) => json!({"state": "failed", "error": e}),
        Holes::Done(h) => json!({"state": if h.leak { "leak" } else if h.error.is_some() { "error" } else { "sealed" }, "portal": h.portal, "lonely": h.lonely_portals, "secs": (h.secs * 10.0).round() / 10.0, "current": holes_current(world)}),
    };
    json!({"open": is_open(), "rows": rows, "stops": rows.iter().filter(|r| r.stop).count(), "holes": holes})
}

pub fn op(world: &mut World, r: ReadyReq) -> ActionResult {
    let mut note = None;
    match r.op.as_deref().unwrap_or("state") {
        "state" => {}
        "scan" => {
            scan(world);
        }
        // the scan first: it forgets a hole test of another map
        "open" => {
            set_open(true);
            scan(world);
            if !holes_current(world) {
                if let Err(e) = start_holes(world) {
                    note = Some(e);
                }
            }
        }
        "holes" => {
            scan(world);
            if let Err(e) = start_holes(world) {
                note = Some(e);
            }
        }
        "stop" => {
            if with(|s| s.job.is_some()) {
                crate::plainbuild::stop_hole_test();
            }
        }
        "close" => set_open(false),
        o => return Err(format!("ready: unknown op {o}")),
    }
    let mut v = state_json(world);
    if let Some(n) = note {
        v["note"] = json!(n);
    }
    Ok(v)
}

pub fn add(app: &mut App) {
    app.add_systems(Update, poll);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portal_without_its_door() {
        let text = "world\n{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n}\nentity\n{\n\t\"id\" \"2\"\n\t\"classname\" \"func_areaportal\"\n\t\"target\" \"door1\"\n\t\"StartOpen\" \"1\"\n}\nentity\n{\n\t\"id\" \"3\"\n\t\"classname\" \"func_areaportal\"\n\t\"target\" \"door2\"\n}\nentity\n{\n\t\"id\" \"4\"\n\t\"classname\" \"func_door\"\n\t\"targetname\" \"Door2\"\n}\n";
        let d = crate::doc::Doc::from_text(PathBuf::from("t.vmf"), text.into()).unwrap();
        assert_eq!(portal_doors(&d), vec![(2, "door1".to_string())]);
    }
}
