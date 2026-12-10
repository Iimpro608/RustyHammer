//! Helpers that look over the whole map: "where else is this", counts, the problems list, saved
//! variants of the map, camera bookmarks, history jumps and the expression filter.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::time::Instant;

use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::actions::{self, ActionResult};
use crate::catalog::{self, Catalog};
use crate::doc::Ent;
use crate::editor::{self, Editor, Ents, History, Selection, ViewState};
use crate::layers::Layer;
use crate::scene;
use crate::tools::{self, Groups};
use crate::{AppPaths, MainCam, Places};

/// Saved variants, bookmarks: next to the settings file, so test runs keep their own.
pub fn state_dir() -> PathBuf {
    crate::settings::file().parent().map(|p| p.to_path_buf()).unwrap_or_else(catalog::cache_dir)
}

fn map_key(world: &World) -> String {
    let p = &world.resource::<AppPaths>().0;
    let vmf = world.get_resource::<Editor>().map(|e| e.doc.path.clone()).unwrap_or_else(|| p.vmf.clone());
    catalog::copy_key(&p.map_name, &vmf)
}

fn now_stamp() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn model_key(e: &Ent) -> Option<String> {
    scene::prop_model(e).map(|m| m.to_ascii_lowercase().replace('\\', "/"))
}

/// What "the same thing" means: the model for props, the class for everything else.
pub fn kind_key(e: &Ent) -> String {
    model_key(e).unwrap_or_else(|| format!("class:{}", e.class().to_ascii_lowercase()))
}

pub fn kind_title(key: &str, cat: Option<&Catalog>) -> String {
    match key.strip_prefix("class:") {
        Some(c) => c.to_string(),
        None => cat.map(|c| c.display(key)).unwrap_or_else(|| crate::names::short(key)),
    }
}

// ------------------------------------------------------------------------------------------ where on the map

/// Boxes of the map's brushes, for the flat views, and the brush of each once the brushes are loaded
/// (empty until then: the boxes of the first load come before the brushes have their ids).
#[derive(Resource, Default)]
pub struct BrushBoxes(pub Vec<([f32; 3], [f32; 3])>, pub Vec<u64>);

#[derive(Resource, Default)]
pub struct Finder {
    pub ids: Vec<u64>,
    pub cur: Option<usize>,
    pub label: String,
    pub keys: Vec<String>,
}

impl Finder {
    pub fn active(&self) -> bool {
        !self.ids.is_empty()
    }
}

pub struct WhereQuery {
    pub ids: Option<Vec<u64>>,
    pub model: Option<String>,
    pub class: Option<String>,
    pub exact: bool,
    pub tag: Option<String>,
    pub site: Option<String>,
    pub layer: Option<String>,
    pub expr: Option<String>,
}

/// Fills the finder: everything of the same kinds as `ids` (or exactly them), of a model or class, with
/// a tag, at a site, on a layer or matching an expression. Nearest to the camera first.
pub fn where_find(world: &mut World, q: WhereQuery, step: Option<i64>, select_all: bool, clear: bool) -> ActionResult {
    if clear {
        *world.resource_mut::<Finder>() = Finder::default();
        return Ok(json!({"count": 0}));
    }
    let filtered = q.tag.is_some() || q.site.is_some() || q.layer.is_some() || q.expr.is_some();
    let searching = q.ids.is_some() || q.model.is_some() || q.class.is_some() || filtered;
    if searching {
        let layer = match &q.layer {
            Some(c) => Some(Layer::from_code(c).ok_or_else(|| format!("no layer {c}"))?),
            None => None,
        };
        let expr = match &q.expr {
            Some(x) => Some(parse_expr(x)?),
            None => None,
        };
        let mut keys: Vec<String> = Vec::new();
        let mut label: Vec<String> = Vec::new();
        let picked: Vec<u64> = if q.exact || filtered {
            let mut ids: Vec<u64> = if q.tag.is_some() || q.site.is_some() || layer.is_some() {
                ids_with(world, q.tag.as_deref(), q.site.as_deref(), layer)
            } else if q.exact {
                q.ids.clone().unwrap_or_default()
            } else {
                world.resource::<Editor>().doc.points().map(|(id, _)| id).collect()
            };
            if let Some(x) = &expr {
                let ed = world.resource::<Editor>();
                let ents = world.resource::<Ents>();
                ids.retain(|id| ed.doc.get(*id).is_some_and(|e| expr_match(x, *id, e, ents)));
                let raw = q.expr.clone().unwrap_or_default();
                label.push(match raw.replace(' ', "").as_str() {
                    "mine=true" => "мои правки".to_string(),
                    "mine=false" => "не тронуто мной".to_string(),
                    _ => raw,
                });
            }
            if let Some(t) = &q.tag {
                label.push(crate::tagger::label(t));
            }
            if let Some(s) = &q.site {
                label.push(s.clone());
            }
            if let Some(l) = layer {
                label.push(l.label().to_string());
            }
            if q.exact && label.is_empty() {
                let ed = world.resource::<Editor>();
                let cat = world.get_resource::<Catalog>();
                let mut k: Vec<String> = ids.iter().filter_map(|id| ed.doc.get(*id)).map(kind_key).collect();
                k.sort();
                k.dedup();
                label.push(k.iter().take(3).map(|x| kind_title(x, cat)).collect::<Vec<_>>().join(", "));
            }
            ids
        } else {
            let ed = world.resource::<Editor>();
            for id in q.ids.clone().unwrap_or_default() {
                if let Some(e) = ed.doc.get(id) {
                    let key = kind_key(e);
                    if !keys.contains(&key) {
                        keys.push(key);
                    }
                }
            }
            if let Some(m) = &q.model {
                keys.push(crate::vfs::normalize(m).to_ascii_lowercase());
            }
            if let Some(c) = &q.class {
                keys.push(format!("class:{}", c.to_ascii_lowercase()));
            }
            if keys.is_empty() {
                return Err("nothing to look for: select something or give model / class".into());
            }
            let ks: HashSet<&str> = keys.iter().map(|s| s.as_str()).collect();
            let cat = world.get_resource::<Catalog>();
            label.push(keys.iter().map(|k| kind_title(k, cat)).collect::<Vec<_>>().join(", "));
            ed.doc.points().filter(|(_, e)| ks.contains(kind_key(e).as_str())).map(|(id, _)| id).collect()
        };
        let cam = world.query_filtered::<&Transform, With<MainCam>>().iter(world).next().map(|t| t.translation).unwrap_or(Vec3::ZERO);
        let mut found: Vec<(f32, u64)> = {
            let ed = world.resource::<Editor>();
            let ents = world.resource::<Ents>();
            picked
                .into_iter()
                .filter_map(|id| {
                    let e = ed.doc.get(id)?;
                    let p = ents.pick.get(&id).map(|p| p.world_from_local.w_axis.truncate()).unwrap_or_else(|| editor::ent_transform(e).translation);
                    Some((p.distance(cam), id))
                })
                .collect()
        };
        found.sort_by(|a, b| a.0.total_cmp(&b.0));
        found.dedup_by_key(|x| x.1);
        *world.resource_mut::<Finder>() = Finder { ids: found.into_iter().map(|x| x.1).collect(), cur: None, label: label.join(" · "), keys };
    }
    if !world.resource::<Finder>().active() {
        return Err("nothing found yet: give ids, model or class".into());
    }
    if let Some(s) = step {
        let (n, next) = {
            let f = world.resource::<Finder>();
            let n = f.ids.len() as i64;
            let c = match f.cur {
                None if s > 0 => 0,
                None => n - 1,
                Some(c) => (c as i64 + s).rem_euclid(n),
            };
            (n, c as usize)
        };
        let _ = n;
        world.resource_mut::<Finder>().cur = Some(next);
        let id = world.resource::<Finder>().ids[next];
        actions::focus_ids(world, &[id])?;
    }
    if select_all {
        let ids = world.resource::<Finder>().ids.clone();
        let visible: Vec<u64> = {
            let v = world.resource::<ViewState>();
            ids.into_iter().filter(|id| !v.hidden.contains(id)).collect()
        };
        crate::modes::follow(world, &visible, &[]);
        world.resource_mut::<Selection>().ids = visible.into_iter().collect();
    }
    let f = world.resource::<Finder>();
    let by_site = by_site(world, &f.ids);
    Ok(json!({"label": f.label, "count": f.ids.len(), "cur": f.cur, "ids": f.ids.iter().take(500).collect::<Vec<_>>(), "by_site": by_site}))
}

// ------------------------------------------------------------------------------------------ places

/// Named places reduced to sites ("Хутор — улица" and "Хутор — сверху" are one), with a centre each.
pub fn sites(places: &Places) -> Vec<(String, Vec2)> {
    let mut acc: BTreeMap<String, (Vec2, f32)> = BTreeMap::new();
    for (key, pos, _) in &places.0 {
        if !crate::PLACE_NAMES.iter().any(|(k, _)| k == key) {
            continue;
        }
        let name = crate::place_label(key).split(" — ").next().unwrap_or(key).to_string();
        let e = acc.entry(name).or_insert((Vec2::ZERO, 0.0));
        e.0 += Vec2::new(pos[0], pos[1]);
        e.1 += 1.0;
    }
    acc.into_iter().map(|(k, (s, n))| (k, s / n)).collect()
}

/// Sites farther than this from an entity do not claim it, units.
const SITE_REACH: f32 = 3200.0;

pub fn site_of(sites: &[(String, Vec2)], p: [f32; 3]) -> Option<usize> {
    let q = Vec2::new(p[0], p[1]);
    sites
        .iter()
        .enumerate()
        .map(|(k, (_, c))| (k, c.distance(q)))
        .filter(|(_, d)| *d < SITE_REACH)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(k, _)| k)
}

pub const NO_SITE: &str = "в поле, вне мест";

fn by_site(world: &World, ids: &[u64]) -> Value {
    json!(site_counts(world, ids).into_iter().collect::<BTreeMap<_, _>>())
}

/// How many of `ids` stand at each site, most first.
pub fn site_counts(world: &World, ids: &[u64]) -> Vec<(String, usize)> {
    let s = sites(world.resource::<Places>());
    let ed = world.resource::<Editor>();
    let mut n: HashMap<String, usize> = HashMap::new();
    for id in ids {
        let Some(o) = ed.doc.get(*id).and_then(|e| e.vec3("origin")) else { continue };
        let name = site_of(&s, o).map(|k| s[k].0.clone()).unwrap_or_else(|| NO_SITE.into());
        *n.entry(name).or_default() += 1;
    }
    let mut v: Vec<(String, usize)> = n.into_iter().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    v
}

// ------------------------------------------------------------------------------------------ statistics

#[derive(Default, Clone)]
pub struct Stats {
    pub total: usize,
    pub by_layer: Vec<(Layer, usize)>,
    /// kind key, count, of them mine
    pub by_model: Vec<(String, usize, usize)>,
    pub by_tag: Vec<(String, usize)>,
    pub by_site: Vec<(String, usize)>,
    pub added: usize,
    pub changed: usize,
    pub removed: usize,
    pub generated: usize,
    /// Parts of the build tool by kind: label, parts, brushes.
    pub built: Vec<(String, usize, usize)>,
    pub rev: u64,
}

pub fn stats(world: &World) -> Stats {
    let ed = world.resource::<Editor>();
    let ents = world.resource::<Ents>();
    let cat = world.get_resource::<Catalog>();
    let s = sites(world.resource::<Places>());
    let mut layer: HashMap<Layer, usize> = HashMap::new();
    let mut model: HashMap<String, (usize, usize)> = HashMap::new();
    let mut tags: HashMap<String, usize> = HashMap::new();
    let mut site: HashMap<String, usize> = HashMap::new();
    let mut total = 0;
    for (id, e) in ed.doc.points() {
        total += 1;
        if let Some(l) = ents.layer.get(&id) {
            *layer.entry(*l).or_default() += 1;
        }
        let k = kind_key(e);
        let m = model.entry(k.clone()).or_default();
        m.0 += 1;
        if ents.mine.contains(&id) {
            m.1 += 1;
        }
        if let (Some(c), false) = (cat, k.starts_with("class:")) {
            for t in c.tags_of(&k) {
                *tags.entry(t).or_default() += 1;
            }
        }
        if let Some(o) = e.vec3("origin") {
            let name = site_of(&s, o).map(|k| s[k].0.clone()).unwrap_or_else(|| NO_SITE.into());
            *site.entry(name).or_default() += 1;
        }
    }
    let (mut added, mut changed) = (0, 0);
    for id in ed.doc.changed_ids() {
        match (ed.doc.orig(id).is_some(), ed.doc.get(id).is_some()) {
            (false, true) => added += 1,
            (true, true) => changed += 1,
            _ => {}
        }
    }
    let removed = ed.doc.changed_ids().into_iter().filter(|id| ed.doc.get(*id).is_none() && ed.doc.orig(*id).is_some()).count();
    let mut by_layer: Vec<(Layer, usize)> = layer.into_iter().collect();
    by_layer.sort_by(|a, b| b.1.cmp(&a.1));
    let mut by_model: Vec<(String, usize, usize)> = model.into_iter().map(|(k, (n, m))| (k, n, m)).collect();
    by_model.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let mut by_tag: Vec<(String, usize)> = tags.into_iter().collect();
    by_tag.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let mut by_site: Vec<(String, usize)> = site.into_iter().collect();
    by_site.sort_by(|a, b| b.1.cmp(&a.1));
    let built = crate::build::built_summary(world);
    Stats { total, by_layer, by_model, by_tag, by_site, added, changed, removed, generated: total - added, built, rev: ed.revision }
}

pub fn stats_json(world: &World, top: usize) -> Value {
    let s = stats(world);
    json!({
        "total": s.total,
        "generated": s.generated,
        "mine": {"added": s.added, "changed": s.changed, "removed": s.removed},
        "built": s.built.iter().map(|(k, n, b)| json!({"kind": k, "parts": n, "brushes": b})).collect::<Vec<_>>(),
        "by_layer": s.by_layer.iter().map(|(l, n)| json!({"layer": l.code(), "label": l.label(), "count": n})).collect::<Vec<_>>(),
        "by_model": s.by_model.iter().take(top).map(|(k, n, m)| json!({"key": k, "count": n, "mine": m})).collect::<Vec<_>>(),
        "models": s.by_model.len(),
        "by_tag": s.by_tag.iter().map(|(t, n)| json!({"tag": t, "count": n})).collect::<Vec<_>>(),
        "by_site": s.by_site.iter().map(|(t, n)| json!({"site": t, "count": n})).collect::<Vec<_>>(),
    })
}

/// Ids of everything carrying a tag, or standing at a site.
pub fn ids_with(world: &World, tag: Option<&str>, site: Option<&str>, layer: Option<Layer>) -> Vec<u64> {
    let ed = world.resource::<Editor>();
    let ents = world.resource::<Ents>();
    let cat = world.get_resource::<Catalog>();
    let s = sites(world.resource::<Places>());
    ed.doc
        .points()
        .filter(|(id, e)| {
            if let Some(l) = layer {
                if ents.layer.get(id) != Some(&l) {
                    return false;
                }
            }
            if let Some(t) = tag {
                let ok = model_key(e).zip(cat).map(|(m, c)| c.tags_of(&m).iter().any(|x| x == t)).unwrap_or(false);
                if !ok {
                    return false;
                }
            }
            if let Some(want) = site {
                let name = e.vec3("origin").and_then(|o| site_of(&s, o)).map(|k| s[k].0.as_str()).unwrap_or(NO_SITE);
                if name != want {
                    return false;
                }
            }
            true
        })
        .map(|(id, _)| id)
        .collect()
}

// ------------------------------------------------------------------------------------------ problems

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub enum Trouble {
    Floating,
    Sunk,
    Twin,
    Banned,
    NotStatic,
    Outside,
    /// The map has nowhere for a player to appear; a map-wide problem, kept under id 0.
    NoSpawn,
    /// A spawn in the ground, in a block or under a low ceiling.
    SpawnStuck,
    /// An action aimed at a name no thing in the map carries.
    BrokenLink,
    /// A hinged door turned so that its hinge lies between the grid's axes: the engine turns it about the nearest one.
    TiltedHinge,
    /// A func_areaportal the walls do not close on every edge, or aimed at a door that is not there.
    Portal,
    /// A picture (info_overlay) whose faces are all gone: deleted or rebuilt away from under it.
    LostDecal,
    /// A model whose .mdl, .vvd or every .vtx is nowhere the editor reads: drawn as a box, dropped by the build.
    NoModel,
}

impl Trouble {
    pub const ALL: [Trouble; 13] = [Trouble::NoSpawn, Trouble::SpawnStuck, Trouble::BrokenLink, Trouble::TiltedHinge, Trouble::Portal, Trouble::LostDecal, Trouble::NoModel, Trouble::Floating, Trouble::Sunk, Trouble::Twin, Trouble::Banned, Trouble::NotStatic, Trouble::Outside];

    pub fn code(self) -> &'static str {
        match self {
            Trouble::Floating => "floating",
            Trouble::Sunk => "sunk",
            Trouble::Twin => "twin",
            Trouble::Banned => "banned",
            Trouble::NotStatic => "not_static",
            Trouble::Outside => "outside",
            Trouble::NoSpawn => "no_spawn",
            Trouble::SpawnStuck => "spawn_stuck",
            Trouble::BrokenLink => "broken_link",
            Trouble::TiltedHinge => "tilted_hinge",
            Trouble::Portal => "portal",
            Trouble::LostDecal => "lost_decal",
            Trouble::NoModel => "no_model",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Trouble::Floating => "висит над землёй",
            Trouble::Sunk => "утонула в земле",
            Trouble::Twin => "двойник на том же месте",
            Trouble::Banned => "запрещённая модель",
            Trouble::NotStatic => "статичная без $staticprop",
            Trouble::Outside => "далеко за краем карты",
            Trouble::NoSpawn => "на карте нет точки появления",
            Trouble::SpawnStuck => "точка появления в земле или в блоке",
            Trouble::BrokenLink => "действие ни к чему не ведёт",
            Trouble::TiltedHinge => "петли стоят наискось",
            Trouble::Portal => "портал в двери не работает",
            Trouble::LostDecal => "наклейке не на чем держаться",
            Trouble::NoModel => "модели нет — в карту не попадёт",
        }
    }

    /// What the one-click fix does, as the button says it, or `None`.
    pub fn fix(self) -> Option<&'static str> {
        match self {
            Trouble::Floating => Some("опустить на землю"),
            Trouble::Sunk => Some("поднять на землю"),
            Trouble::Twin => Some("удалить лишнюю копию"),
            Trouble::Outside => Some("удалить"),
            Trouble::NotStatic => Some("сделать подвижной (prop_dynamic)"),
            Trouble::NoSpawn => Some("поставить точку появления"),
            Trouble::LostDecal => Some("прикрепить заново"),
            Trouble::Banned | Trouble::SpawnStuck | Trouble::BrokenLink | Trouble::TiltedHinge | Trouble::Portal | Trouble::NoModel => None,
        }
    }

    /// The fix in a word or two, for a button in a row.
    pub fn fix_short(self) -> Option<&'static str> {
        match self {
            Trouble::Floating => Some("Опустить"),
            Trouble::Sunk => Some("Поднять"),
            Trouble::Twin => Some("Удалить копию"),
            Trouble::Outside => Some("Удалить"),
            Trouble::NotStatic => Some("Сделать подвижной"),
            Trouble::NoSpawn => Some("Поставить"),
            Trouble::LostDecal => Some("Прикрепить заново"),
            Trouble::Banned | Trouble::SpawnStuck | Trouble::BrokenLink | Trouble::TiltedHinge | Trouble::Portal | Trouble::NoModel => None,
        }
    }

    /// Why it matters in the game, in plain words.
    pub fn why(self) -> &'static str {
        match self {
            Trouble::Floating => "В игре вещь будет парить в воздухе — игроки это сразу заметят.",
            Trouble::Sunk => "Вещь почти целиком под землёй: её не видно, а место на карте она занимает.",
            Trouble::Twin => "Две одинаковые вещи в одной точке мерцают и вдвое нагружают карту.",
            Trouble::Banned => "Эта модель запрещена на сервере. Замените её другой — кнопкой «Заменить» в карточке.",
            Trouble::NotStatic => "Модель не умеет стоять неподвижной вещью: в игре она растопырится в позе привязки. Подвижная выглядит так же и стоит правильно.",
            Trouble::Outside => "Вещь далеко за краем карты: её никто не увидит, а сборка карты может на неё ругаться.",
            Trouble::NoSpawn => "Игроку негде появиться: игра поставит его в случайное место, часто внутри стены или под землёй.",
            Trouble::SpawnStuck => "Игрок появится застрявшим и не сможет сдвинуться. Перенесите точку или поднимите её на землю.",
            Trouble::TiltedHinge => "Дверь на петлях может висеть только прямо или лежать вдоль сетки. Эту повернули наискось: в игре она повернётся вокруг ближайшего прямого направления, как показывает «Показать движение». Поверните её на 90° или поставьте петли заново.",
            Trouble::Portal => "Портал прячет то, что за закрытой дверью, только когда стены проёма закрывают его со всех сторон и дверь с его именем есть на карте. Иначе сборка карты разобьёт её неправильно: за дверью будут пропадать или просвечивать места. Удалите портал и поставьте заново в «Оптимизация» → «Порталы в дверях».",
            Trouble::BrokenLink => "В «Что происходит» есть действие с вещью, которой на карте нет: в игре ничего не случится. Выберите цель заново или уберите строку.",
            Trouble::LostDecal => "Наклейка держится за стену или пол под ней, а их убрали или передвинули. В игре её не будет. «Прикрепить заново» положит её на поверхность прямо под ней; если там пусто — поставьте наклейку заново.",
            Trouble::NoModel => "Редактор не нашёл файл этой модели — какой и откуда она, написано в строке. Здесь вместо неё стоит ящик-заглушка, в игре будет красная надпись ERROR, а неподвижную сборка выбросит. Поставьте другую модель или добавьте недостающий файл.",
        }
    }

    /// 2 — breaks the map in the game, 1 — easy to see, 0 — tidiness.
    pub fn severity(self) -> u8 {
        match self {
            Trouble::Banned | Trouble::NotStatic | Trouble::NoSpawn | Trouble::SpawnStuck | Trouble::BrokenLink | Trouble::TiltedHinge | Trouble::Portal | Trouble::LostDecal | Trouble::NoModel => 2,
            Trouble::Floating | Trouble::Twin => 1,
            Trouble::Sunk | Trouble::Outside => 0,
        }
    }

    pub fn from_code(c: &str) -> Option<Trouble> {
        Trouble::ALL.into_iter().find(|t| t.code() == c)
    }

    pub fn icon(self) -> crate::icons::Icon {
        use crate::icons::Icon;
        match self {
            Trouble::Floating => Icon::WarnFloating,
            Trouble::Sunk => Icon::WarnSunk,
            Trouble::Twin => Icon::WarnTwin,
            Trouble::Banned => Icon::WarnBanned,
            Trouble::NoModel => Icon::WarnNoModel,
            Trouble::NotStatic => Icon::WarnNotStatic,
            Trouble::Outside => Icon::WarnOutside,
            Trouble::NoSpawn => Icon::WarnNoSpawn,
            Trouble::SpawnStuck => Icon::WarnSpawnStuck,
            Trouble::BrokenLink => Icon::WarnBrokenLink,
            Trouble::TiltedHinge => Icon::WarnTiltedHinge,
            Trouble::Portal => Icon::WarnPortal,
            Trouble::LostDecal => Icon::WarnLostDecal,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Problem {
    pub id: u64,
    pub kind: Trouble,
    pub detail: String,
    /// For floating and sunk things: how far up (+) or down (-) the ground is, units.
    pub lift: Option<f32>,
}

/// The key a single dismissed problem is kept under in the settings.
pub fn ignore_key(id: u64, kind: Trouble) -> String {
    format!("{id}:{}", kind.code())
}

#[derive(Resource, Default)]
pub struct Problems {
    pub items: Vec<Problem>,
    pub ms: f64,
    pub at_rev: Option<u64>,
    /// Kinds turned off in the list and on the map.
    pub off: HashSet<Trouble>,
    bounds: Option<(Vec3, Vec3)>,
    pub by_id: HashMap<u64, Vec<Trouble>>,
}

/// Gap under a prop's lowest point, units, before it counts as floating.
const FLOAT_GAP: f32 = 12.0;
/// Share of the height under the ground before a prop counts as sunk.
const SUNK_SHARE: f32 = 0.6;
/// Two props of one model closer than this are one copy too many, units.
const TWIN_DIST: f32 = 2.0;
/// Origins this far past the brushes' box are off the map, units.
const OUTSIDE_MARGIN: f32 = 512.0;

/// Things that hang from above or are meant to float are left alone.
/// Rocks, stumps and roots are dug in on purpose; only nearly hidden ones count.
const SUNK_SHARE_DEEP: f32 = 0.95;

fn dug_in(model: &str) -> bool {
    let m = model.to_ascii_lowercase();
    ["rock", "stone", "cliff", "stump", "knee", "root", "boulder", "log"].iter().any(|k| m.contains(k))
}

fn may_float(model: &str) -> bool {
    let m = model.to_ascii_lowercase();
    ["lamp", "lantern", "chandelier", "banner", "flag", "rope", "chain", "hanging", "sign", "torch", "cobweb", "web", "bird", "crow", "cloud", "smoke", "skybox", "fog", "_sky", "shelf", "picture", "painting", "candle", "waterplant", "lily", "reed_water"]
        .iter()
        .any(|k| m.contains(k))
}

pub fn scan(world: &mut World) -> ActionResult {
    let t0 = Instant::now();
    let bounds = match world.resource::<Problems>().bounds {
        Some(b) => b,
        None => {
            let b = world.resource::<Editor>().world_bvh.bounds();
            world.resource_mut::<Problems>().bounds = b;
            b.unwrap_or((Vec3::splat(-1e6), Vec3::splat(1e6)))
        }
    };
    // the drawn world leaves out the sky walls; a thing anywhere in the sealed box is inside the map
    let hull = world.get_resource::<crate::brushes::Brushes>().and_then(|b| {
        b.info.values().fold(None, |acc: Option<([f64; 3], [f64; 3])>, i| {
            Some(match acc {
                None => (i.geo.lo, i.geo.hi),
                Some((lo, hi)) => ([0, 1, 2].map(|k| lo[k].min(i.geo.lo[k])), [0, 1, 2].map(|k| hi[k].max(i.geo.hi[k]))),
            })
        })
    });
    let mut items = Vec::new();
    let mut spawns: Vec<(u64, [f32; 3])> = Vec::new();
    // where a carrying zone puts the player: checked like a spawn
    let mut arrivals: Vec<(u64, [f32; 3])> = Vec::new();
    {
        let ed = world.resource::<Editor>();
        let ents = world.resource::<Ents>();
        let lib = world.resource::<crate::assets::Lib>();
        let cat = world.get_resource::<Catalog>();
        let bvh = ed.world_bvh.clone();
        let mut twins: HashMap<(String, i64, i64, i64), u64> = HashMap::new();
        let mut on_ground: Vec<(u64, String)> = Vec::new();
        let mut lacking: HashMap<String, Option<String>> = HashMap::new();
        for (id, e) in ed.doc.points() {
            if crate::things::is_spawn(e.class()) {
                spawns.push((id, e.vec3("origin").unwrap_or([0.0; 3])));
            }
            if e.class().eq_ignore_ascii_case("info_teleport_destination") {
                arrivals.push((id, e.vec3("origin").unwrap_or([0.0; 3])));
            }
            let o = e.vec3("origin").unwrap_or([0.0; 3]);
            let b = scene::to_bevy32(o);
            let b = Vec3::from_array(b);
            // sun, fog, shadow and the like act on the whole map from wherever they stand
            let whole_map = crate::plainbuild::GLOBAL.iter().any(|c| e.class().eq_ignore_ascii_case(c));
            let in_hull = hull.is_some_and(|(lo, hi)| (0..3).all(|k| (o[k] as f64) >= lo[k] && (o[k] as f64) <= hi[k]));
            if !whole_map && !in_hull && (0..3).any(|k| b[k] < bounds.0[k] - OUTSIDE_MARGIN || b[k] > bounds.1[k] + OUTSIDE_MARGIN) {
                items.push(Problem { id, kind: Trouble::Outside, detail: format!("{:.0} {:.0} {:.0}", o[0], o[1], o[2]), lift: None });
                continue;
            }
            let Some(m) = model_key(e) else { continue };
            let q = |v: f32| (v / TWIN_DIST).round() as i64;
            let key = (m.clone(), q(o[0]), q(o[1]), q(o[2]));
            if let Some(first) = twins.get(&key) {
                items.push(Problem { id, kind: Trouble::Twin, detail: format!("та же модель, что у №{first}"), lift: None });
            } else {
                twins.insert(key, id);
            }
            if let Some(c) = cat {
                if c.item(&m).map(|i| i.banned).unwrap_or(false) {
                    items.push(Problem { id, kind: Trouble::Banned, detail: c.display(&m), lift: None });
                }
            }
            // the lookup the view draws with and the build unpacks from; with no game content read there is
            // nothing to judge by
            if lib.vfs.file_count() > 0 {
                let t = lacking.entry(m.clone()).or_insert_with(|| crate::content::model_trouble(&lib.vfs, &m));
                if let Some(detail) = t {
                    items.push(Problem { id, kind: Trouble::NoModel, detail: detail.clone(), lift: None });
                }
            }
            if e.class().eq_ignore_ascii_case("prop_static") {
                if let Some(rt) = lib.models.get(&m) {
                    if rt.info.ok && !rt.info.static_prop {
                        items.push(Problem { id, kind: Trouble::NotStatic, detail: "в игре встанет в позу привязки".into(), lift: None });
                    }
                }
            }
            // a door or window leaf stands in its opening under the lintel: the ray from above lands on the wall
            let leaf = e.get(crate::build::leaf::KEY).is_some() || crate::modelcut::opens(e.class(), &m);
            if ents.pick.contains_key(&id) && e.class().to_ascii_lowercase().starts_with("prop_") && !may_float(&m) && !leaf {
                on_ground.push((id, m));
            }
        }
        // the ground checks cast rays (against things too, for what holds a prop up): 1–1.5 s on a 14k-prop
        // map after a big move, so they run on the pool; the list is sorted below either way
        use rayon::prelude::*;
        let w: &World = world;
        items.par_extend(on_ground.par_iter().filter_map(|(id, m)| {
            let id = *id;
            let p = ents.pick.get(&id)?;
            let x = (p.lo.x + p.hi.x) * 0.5;
            let z = (p.lo.z + p.hi.z) * 0.5;
            let top = p.hi.y + 2000.0;
            let h = bvh.ray(Vec3::new(x, top, z), Vec3::NEG_Y, 6000.0)?;
            let ground = top - h.t;
            let gap = p.lo.y - ground;
            let height = (p.hi.y - p.lo.y).max(1.0);
            if gap > FLOAT_GAP && ground < p.lo.y {
                // something under it may be holding it up: a table, a shelf, another prop
                let held = editor::cast(w, Vec3::new(x, p.lo.y - 0.5, z), Vec3::NEG_Y, &[id].into_iter().collect(), true).map(|r| r.t < gap - 4.0).unwrap_or(false);
                (!held).then(|| Problem { id, kind: Trouble::Floating, detail: format!("на {:.0} ед. ({:.1} м)", gap, gap / tools::UNITS_PER_M), lift: Some(-gap) })
            } else if ground - p.lo.y > height * if dug_in(m) { SUNK_SHARE_DEEP } else { SUNK_SHARE } && ground < p.hi.y + height && ents.mine.contains(&id) {
                // the generator sinks rocks, roots and ruins on purpose; only the owner's own things count
                Some(Problem { id, kind: Trouble::Sunk, detail: format!("в земле {:.0} % высоты", ((ground - p.lo.y) / height * 100.0).min(100.0)), lift: Some(ground - p.lo.y) })
            } else {
                None
            }
        }));
    }
    {
        let ix = crate::mech::index(&world.resource::<Editor>().doc, 0);
        for (from, r) in ix.broken() {
            let class = ix.info.get(&from).map(|i| i.0.as_str()).unwrap_or("");
            items.push(Problem { id: from, kind: Trouble::BrokenLink, detail: format!("{} → «{}» — такой вещи нет", crate::mech::moment_label(class, &r.event), r.target), lift: None });
        }
        for (id, h) in &ix.heads {
            if h.get(crate::mech::TILT_KEY).is_some() {
                items.push(Problem { id: *id, kind: Trouble::TiltedHinge, detail: format!("{}: петли наискось", crate::mech::shown_name(h)), lift: None });
            }
        }
    }
    for (id, why) in crate::opt::portal::troubles(world) {
        items.push(Problem { id, kind: Trouble::Portal, detail: why, lift: None });
    }
    {
        let ed = world.resource::<Editor>();
        let quads: Vec<(u64, crate::decal::Quad)> = ed.doc.points().filter_map(|(id, e)| crate::decal::quad(e).map(|q| (id, q))).collect();
        if !quads.is_empty() {
            let have = crate::decal::side_ids(ed);
            for (id, q) in quads {
                if crate::decal::lost(&q, &have) {
                    let name = q.material.rsplit('/').next().unwrap_or("").to_string();
                    items.push(Problem { id, kind: Trouble::LostDecal, detail: format!("«{name}»: стены или пола под ней больше нет"), lift: None });
                }
            }
        }
    }
    if spawns.is_empty() {
        items.push(Problem { id: 0, kind: Trouble::NoSpawn, detail: "игроку негде появиться".into(), lift: None });
    }
    for (id, o) in spawns {
        if let Some(t) = crate::things::spawn_trouble(world, o) {
            items.push(Problem { id, kind: Trouble::SpawnStuck, detail: t.text().into(), lift: None });
        }
    }
    for (id, o) in arrivals {
        if let Some(t) = crate::things::spawn_trouble(world, o) {
            items.push(Problem { id, kind: Trouble::SpawnStuck, detail: format!("точка прибытия зоны: {}", t.text()), lift: None });
        }
    }
    {
        let set = world.resource::<crate::settings::Settings>();
        let kinds: HashSet<&str> = set.problems_ignored_kinds.iter().map(|s| s.as_str()).collect();
        let one: HashSet<&str> = set.problems_ignored.iter().map(|s| s.as_str()).collect();
        items.retain(|p| !kinds.contains(p.kind.code()) && !one.contains(ignore_key(p.id, p.kind).as_str()));
    }
    items.sort_by(|a, b| b.kind.severity().cmp(&a.kind.severity()).then(a.kind.cmp(&b.kind)).then(a.id.cmp(&b.id)));
    let ms = t0.elapsed().as_secs_f64() * 1000.0;
    let rev = world.resource::<Editor>().revision;
    let mut by_id: HashMap<u64, Vec<Trouble>> = HashMap::new();
    for p in items.iter().filter(|p| p.id != 0) {
        by_id.entry(p.id).or_default().push(p.kind);
    }
    let mut pr = world.resource_mut::<Problems>();
    pr.items = items;
    pr.ms = ms;
    pr.at_rev = Some(rev);
    pr.by_id = by_id;
    Ok(problems_json(&pr))
}

pub fn problems_json(pr: &Problems) -> Value {
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    for p in &pr.items {
        *counts.entry(p.kind.code()).or_default() += 1;
    }
    json!({
        "total": pr.items.len(),
        "counts": counts,
        "ms": (pr.ms * 10.0).round() / 10.0,
        "items": pr.items.iter().take(300).map(|p| json!({"id": p.id, "kind": p.kind.code(), "label": p.kind.label(), "detail": p.detail, "fix": p.kind.fix(), "why": p.kind.why(), "severity": p.kind.severity(), "lift": p.lift})).collect::<Vec<_>>(),
    })
}

/// One-click fixes for these entities' problems (all kinds, or only `kind`), as one undo step.
pub fn fix(world: &mut World, ids: &[u64], kind: Option<Trouble>) -> ActionResult {
    let want: HashSet<u64> = ids.iter().copied().collect();
    let list: Vec<Problem> = world.resource::<Problems>().items.iter().filter(|p| want.contains(&p.id) && kind.is_none_or(|k| k == p.kind)).cloned().collect();
    if list.is_empty() {
        return Err("no fixable problems for these ids; scan first".into());
    }
    let mut delete: Vec<u64> = Vec::new();
    let mut ground: Vec<u64> = Vec::new();
    let mut dynamic: Vec<u64> = Vec::new();
    let mut reattach: Vec<u64> = Vec::new();
    for p in &list {
        match p.kind {
            Trouble::Twin | Trouble::Outside => delete.push(p.id),
            Trouble::Floating | Trouble::Sunk => ground.push(p.id),
            Trouble::NotStatic => dynamic.push(p.id),
            Trouble::LostDecal => reattach.push(p.id),
            Trouble::Banned | Trouble::NoSpawn | Trouble::SpawnStuck | Trouble::BrokenLink | Trouble::TiltedHinge | Trouble::Portal | Trouble::NoModel => {}
        }
    }
    ground.retain(|id| !delete.contains(id));
    dynamic.retain(|id| !delete.contains(id));
    let mut states: Vec<(u64, Option<Ent>)> = delete.iter().map(|id| (*id, None)).collect();
    for id in &dynamic {
        let mut e = actions::get_ent(world, *id);
        e.set("classname", "prop_dynamic".to_string());
        editor::fix_scale_key(&mut e);
        states.push((*id, Some(e)));
    }
    let mut steps = 0;
    if !states.is_empty() {
        actions::edited(world, "Исправить проблемы", states)?;
        steps += 1;
    }
    if !ground.is_empty() {
        let skip: HashSet<u64> = ground.iter().copied().collect();
        let mut st = Vec::new();
        for id in &ground {
            if let Some(o) = editor::ground_origin(world, *id, &skip) {
                let mut e = actions::get_ent(world, *id);
                let mut tf = editor::ent_transform(&e);
                tf.translation = o;
                editor::set_transform(&mut e, &tf);
                st.push((*id, Some(e)));
            }
        }
        if !st.is_empty() {
            actions::edited(world, "Исправить проблемы", st)?;
            steps += 1;
        }
    }
    let mut attached = 0;
    let mut why: Option<String> = None;
    for id in &reattach {
        match crate::decal::reattach(world, *id) {
            Ok(_) => {
                attached += 1;
                steps += 1;
            }
            Err(e) => why = why.or(Some(e)),
        }
    }
    if steps >= 2 {
        merge_last(world, steps, "Исправить проблемы");
    }
    let fixed = delete.len() + ground.len() + dynamic.len() + attached;
    if fixed == 0 {
        if let Some(e) = why {
            return Err(e);
        }
    }
    scan(world)?;
    Ok(json!({"fixed": fixed, "deleted": delete.len(), "grounded": ground.len(), "made_dynamic": dynamic.len(), "attached": attached, "left": world.resource::<Problems>().items.len()}))
}

/// Joins the last `n` undo steps into one.
pub fn merge_last(world: &mut World, n: usize, label: &str) {
    let mut h = world.resource_mut::<History>();
    if h.undo.len() < n || n < 2 {
        return;
    }
    let at = h.undo.len() - n;
    let tail: Vec<editor::Group> = h.undo.split_off(at);
    let mut order: Vec<u64> = Vec::new();
    let mut map: HashMap<u64, editor::Change> = HashMap::new();
    let mut heads: Vec<(u64, crate::doc::Head, crate::doc::Head)> = Vec::new();
    let mut groups: Vec<Vec<u64>> = Vec::new();
    for g in tail {
        groups.extend(g.groups);
        for (id, before, after) in g.heads {
            match heads.iter_mut().find(|c| c.0 == id) {
                Some(c) => c.2 = after,
                None => heads.push((id, before, after)),
            }
        }
        for c in g.changes {
            match map.get_mut(&c.id) {
                Some(have) => have.after = c.after,
                None => {
                    order.push(c.id);
                    map.insert(c.id, c);
                }
            }
        }
    }
    let changes = order.into_iter().filter_map(|id| map.remove(&id)).collect();
    h.undo.push(editor::Group { label: label.to_string(), changes, solids: Vec::new(), stroke: None, forget: Vec::new(), world: Vec::new(), heads, cordons: None, shells: Vec::new(), groups, strict_ground_size: false, strict_id: None });
}

// ------------------------------------------------------------------------------------------ natural look

/// Any yaw, a few percent of size; trees and bushes set down upright, the rest follow the slope. One step.
pub fn natural(world: &mut World, ids: &[u64], seed: Option<u64>) -> ActionResult {
    if ids.is_empty() {
        return Err("nothing selected".into());
    }
    tools::randomize(world, ids, 180.0, 0.0, Some([0.92, 1.1]), seed)?;
    let (upright, slope): (Vec<u64>, Vec<u64>) = {
        let ents = world.resource::<Ents>();
        ids.iter().partition(|id| matches!(ents.layer.get(id), Some(Layer::Trees) | Some(Layer::Plants)))
    };
    let mut steps = 1;
    if !slope.is_empty() && tools::align_to_ground(world, &slope).is_ok() {
        steps += 1;
    }
    if !upright.is_empty() {
        let skip: HashSet<u64> = upright.iter().copied().collect();
        let mut st = Vec::new();
        for id in &upright {
            if let Some(o) = editor::ground_origin(world, *id, &skip) {
                let mut e = actions::get_ent(world, *id);
                let mut tf = editor::ent_transform(&e);
                tf.translation = o;
                editor::set_transform(&mut e, &tf);
                st.push((*id, Some(e)));
            }
        }
        if !st.is_empty() && actions::edited(world, "На землю", st).is_ok() {
            steps += 1;
        }
    }
    merge_last(world, steps, "Естественно");
    Ok(json!({"changed": ids.len(), "upright": upright.len(), "on_slope": slope.len()}))
}

// ------------------------------------------------------------------------------------------ history

pub fn history_json(world: &World) -> Value {
    let h = world.resource::<History>();
    json!({
        "undo": h.undo.iter().map(|g| json!({"label": g.label, "things": g.changes.len(), "brushes": g.solids.len()})).collect::<Vec<_>>(),
        "redo": h.redo.iter().rev().map(|g| json!({"label": g.label, "things": g.changes.len(), "brushes": g.solids.len()})).collect::<Vec<_>>(),
    })
}

/// Undo or redo until exactly `keep` steps are done.
pub fn history_goto(world: &mut World, keep: usize) -> ActionResult {
    let total = {
        let h = world.resource::<History>();
        h.undo.len() + h.redo.len()
    };
    if keep > total {
        return Err(format!("only {total} steps"));
    }
    let mut n = 0;
    while world.resource::<History>().undo.len() > keep {
        if editor::undo(world, false).is_none() {
            break;
        }
        n += 1;
    }
    while world.resource::<History>().undo.len() < keep {
        if editor::undo(world, true).is_none() {
            break;
        }
        n += 1;
    }
    let mut v = history_json(world);
    v["moved"] = json!(n);
    Ok(v)
}

// ------------------------------------------------------------------------------------------ saved variants

#[derive(Serialize, Deserialize)]
struct SnapEnt {
    kv: Vec<(String, String)>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    subs: String,
}

#[derive(Serialize, Deserialize)]
struct Snapshot {
    name: String,
    time: u64,
    ents: BTreeMap<u64, SnapEnt>,
    /// Brushes that differed from the file, and that file's fingerprint: brush states only mean
    /// something against the same file. Old checkpoints have neither.
    #[serde(default)]
    solids: Vec<crate::doc::SolidState>,
    #[serde(default)]
    base: u64,
}

#[derive(Clone)]
pub struct VariantInfo {
    pub file: PathBuf,
    pub name: String,
    pub time: u64,
    pub count: usize,
}

pub const MAX_VARIANTS: usize = 20;

fn variants_dir(world: &World) -> PathBuf {
    state_dir().join("variants").join(map_key(world))
}

#[derive(Serialize, Deserialize)]
struct VariantMeta {
    name: String,
    time: u64,
    count: usize,
}

/// Saved variants, newest first; read from the small `.meta.json` files beside the snapshots.
pub fn variants(world: &World) -> Vec<VariantInfo> {
    let dir = variants_dir(world);
    let mut out: Vec<VariantInfo> = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().ends_with(".meta.json"))
        .filter_map(|e| {
            let m: VariantMeta = serde_json::from_str(&std::fs::read_to_string(e.path()).ok()?).ok()?;
            let file = dir.join(format!("{}.json", m.time));
            file.exists().then_some(VariantInfo { file, name: m.name, time: m.time, count: m.count })
        })
        .collect();
    out.sort_by(|a, b| b.time.cmp(&a.time));
    out
}

fn meta_file(v: &std::path::Path) -> PathBuf {
    v.with_extension("meta.json")
}

pub fn variant_save(world: &mut World, name: &str) -> ActionResult {
    let mut time = now_stamp();
    let dir = variants_dir(world);
    while dir.join(format!("{time}.json")).exists() {
        time += 1;
    }
    let name = if name.trim().is_empty() { format!("Вариант {}", variants(world).len() + 1) } else { name.trim().to_string() };
    let ents: BTreeMap<u64, SnapEnt> = world.resource::<Editor>().doc.points().map(|(id, e)| (id, SnapEnt { kv: e.kv.clone(), subs: e.subs.clone() })).collect();
    let (solids, base) = {
        let d = &world.resource::<Editor>().doc;
        (d.solid_states(), d.base_hash())
    };
    let n = ents.len();
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file = dir.join(format!("{time}.json"));
    std::fs::write(&file, serde_json::to_string(&Snapshot { name: name.clone(), time, ents, solids, base }).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    std::fs::write(meta_file(&file), serde_json::to_string(&VariantMeta { name: name.clone(), time, count: n }).unwrap_or_default()).map_err(|e| e.to_string())?;
    let all = variants(world);
    for old in all.iter().skip(MAX_VARIANTS) {
        let _ = std::fs::remove_file(&old.file);
        let _ = std::fs::remove_file(meta_file(&old.file));
    }
    let bytes = std::fs::metadata(&file).map(|m| m.len()).unwrap_or(0);
    Ok(json!({"saved": name, "things": n, "file": file, "bytes": bytes, "kept": all.len().min(MAX_VARIANTS)}))
}

fn find_variant(world: &World, name: &str) -> Result<VariantInfo, String> {
    let list = variants(world);
    list.iter()
        .find(|v| v.name == name || v.time.to_string() == name)
        .cloned()
        .ok_or_else(|| format!("no variant {name}; have: {}", list.iter().map(|v| v.name.as_str()).collect::<Vec<_>>().join(", ")))
}

/// Puts the map back as the variant had it, as one undo step. Refuses a variant of another lineage
/// of the working copy (most ids gone) unless `force`.
pub fn variant_restore(world: &mut World, name: &str, force: bool) -> ActionResult {
    let v = find_variant(world, name)?;
    let s: Snapshot = serde_json::from_str(&std::fs::read_to_string(&v.file).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    let mut states: Vec<(u64, Option<Ent>)> = Vec::new();
    let (now_ids, missing) = {
        let ed = world.resource::<Editor>();
        let now: HashMap<u64, &Ent> = ed.doc.points().collect();
        let mut missing = 0;
        for (id, se) in &s.ents {
            let want = Ent { kv: se.kv.clone(), subs: se.subs.clone() };
            match now.get(id) {
                Some(have) if **have == want => {}
                Some(_) => states.push((*id, Some(want))),
                None => {
                    if ed.doc.get(*id).is_none() && ed.doc.orig(*id).is_none() {
                        missing += 1;
                    }
                    states.push((*id, Some(want)));
                }
            }
        }
        for id in now.keys() {
            if !s.ents.contains_key(id) {
                states.push((*id, None));
            }
        }
        (now.len(), missing)
    };
    let gone_share = missing as f32 / s.ents.len().max(1) as f32;
    if gone_share > 0.05 && !force {
        return Err(format!("variant «{}» does not match this working copy: {missing} of {} things never existed here (map regenerated?); force to restore anyway", s.name, s.ents.len()));
    }
    // brushes: back to the file, then the checkpoint's own states on top
    let (solids, brushes_note) = {
        let d = &world.resource::<Editor>().doc;
        let same_file = s.base != 0 && s.base == d.base_hash();
        let mut want: BTreeMap<u64, (Option<String>, crate::doc::SolidOwner)> = BTreeMap::new();
        for id in d.changed_solids() {
            if let Some(o) = d.solid_owner(id) {
                want.insert(id, (d.solid_orig(id).map(str::to_string), o.clone()));
            }
        }
        for (id, t, o) in &s.solids {
            want.insert(*id, (t.clone(), o.clone()));
        }
        let out: Vec<crate::doc::SolidState> = want.into_iter().filter(|(id, (t, _))| d.solid(*id).map(str::to_string) != *t).map(|(id, (t, o))| (id, t, o)).collect();
        if same_file {
            (out, None)
        } else if s.base == 0 {
            (vec![], Some("старая точка: блоки в ней не сохранены и не тронуты".to_string()))
        } else if !s.solids.is_empty() && !force {
            return Err(format!("variant «{}»: the map file was saved since, its brushes cannot be put back; force restores only the things", s.name));
        } else {
            (vec![], Some("файл сохранён после этой точки: блоки не тронуты".to_string()))
        }
    };
    if let Some(n) = &brushes_note {
        world.resource_mut::<actions::Actions>().report = Some(actions::Report { title: format!("Вариант «{}»: только вещи", s.name), lines: vec![], warnings: vec![n.clone()], error: false });
    }
    let changes = states.len() + solids.len();
    if changes == 0 {
        return Ok(json!({"restored": s.name, "changes": 0, "brushes_note": brushes_note}));
    }
    let nb = solids.len();
    editor::apply_mixed(world, &format!("Вариант «{}»", s.name), states, solids)?;
    Ok(json!({"restored": s.name, "changes": changes, "brushes": nb, "brushes_note": brushes_note, "things_now": now_ids}))
}

pub fn variant_delete(world: &World, name: &str) -> ActionResult {
    let v = find_variant(world, name)?;
    std::fs::remove_file(&v.file).map_err(|e| e.to_string())?;
    let _ = std::fs::remove_file(meta_file(&v.file));
    Ok(json!({"deleted": v.name}))
}

pub fn variants_json(world: &World) -> Value {
    json!(variants(world).iter().map(|v| json!({"name": v.name, "time": v.time, "things": v.count})).collect::<Vec<_>>())
}

// ------------------------------------------------------------------------------------------ camera bookmarks

#[derive(Serialize, Deserialize, Clone)]
pub struct Bookmark {
    pub name: String,
    pub pos: [f32; 3],
    pub ang: [f32; 2],
}

fn bookmarks_file(world: &World) -> PathBuf {
    state_dir().join("bookmarks").join(format!("{}.json", map_key(world)))
}

/// The map's project keeps them; the file beside the settings is for when there is none.
pub fn bookmarks(world: &World) -> Vec<Bookmark> {
    if let Some(list) = crate::app::project::bookmarks(world) {
        return list;
    }
    std::fs::read_to_string(bookmarks_file(world)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn write_bookmarks(world: &World, list: &[Bookmark]) -> Result<(), String> {
    if crate::app::project::set_bookmarks(world, list)? {
        return Ok(());
    }
    let f = bookmarks_file(world);
    if let Some(d) = f.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    std::fs::write(f, serde_json::to_string_pretty(list).unwrap_or_default()).map_err(|e| e.to_string())
}

pub fn bookmark(world: &mut World, save: Option<String>, go: Option<String>, delete: Option<String>) -> ActionResult {
    let mut list = bookmarks(world);
    if let Some(n) = save {
        let (_, tf) = actions::main_cam_pub(world).ok_or("no camera")?;
        let ctl = *world.resource::<crate::CamCtl>();
        let cj = actions::camera_json(&tf, &ctl);
        let pos: [f32; 3] = serde_json::from_value(cj["pos"].clone()).unwrap_or([0.0; 3]);
        let ang: [f32; 2] = serde_json::from_value(cj["ang"].clone()).unwrap_or([0.0; 2]);
        let name = if n.trim().is_empty() {
            let s = sites(world.resource::<Places>());
            let place = site_of(&s, pos).map(|k| s[k].0.clone()).unwrap_or_else(|| "Вид".into());
            let k = list.iter().filter(|b| b.name.starts_with(&place)).count() + 1;
            format!("{place} {k}")
        } else {
            n.trim().to_string()
        };
        list.retain(|b| b.name != name);
        list.push(Bookmark { name: name.clone(), pos, ang });
        write_bookmarks(world, &list)?;
        return Ok(json!({"saved": name, "bookmarks": list.len()}));
    }
    if let Some(n) = go {
        let b = list.iter().find(|b| b.name == n).cloned().ok_or_else(|| format!("no bookmark {n}"))?;
        return actions::set_camera(world, b.pos, b.ang);
    }
    if let Some(n) = delete {
        let before = list.len();
        list.retain(|b| b.name != n);
        if list.len() == before {
            return Err(format!("no bookmark {n}"));
        }
        write_bookmarks(world, &list)?;
    }
    Ok(json!(list.iter().map(|b| json!({"name": b.name, "pos": b.pos, "ang": b.ang})).collect::<Vec<_>>()))
}

// ------------------------------------------------------------------------------------------ expression filter

/// `class=prop_static & scale>1.2 & model~tree`: fields are class, model, name, x, y, z, scale, skin, id,
/// layer, mine, or any key; operators = != ~ !~ > < >= <=; `&`, `и` or `,` join conditions.
#[derive(Clone, Debug, PartialEq)]
pub struct Expr(Vec<Cond>);

#[derive(Clone, Debug, PartialEq)]
struct Cond {
    field: String,
    op: Op,
    value: String,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Op {
    Eq,
    Ne,
    Has,
    HasNot,
    Gt,
    Lt,
    Ge,
    Le,
}

pub fn looks_like_expr(s: &str) -> bool {
    ["=", ">", "<", "~"].iter().any(|o| s.contains(o))
}

pub fn parse_expr(s: &str) -> Result<Expr, String> {
    let mut out = Vec::new();
    let norm = s.replace(" и ", "&").replace(" and ", "&").replace(',', "&");
    for part in norm.split('&').map(str::trim).filter(|p| !p.is_empty()) {
        let ops = [("!~", Op::HasNot), ("!=", Op::Ne), (">=", Op::Ge), ("<=", Op::Le), ("~", Op::Has), ("=", Op::Eq), (">", Op::Gt), ("<", Op::Lt)];
        let Some((at, len, op)) = ops.iter().filter_map(|(t, o)| part.find(t).map(|i| (i, t.len(), *o))).min_by_key(|x| (x.0, std::cmp::Reverse(x.1))) else {
            return Err(format!("в «{part}» нет сравнения (= != ~ > <)"));
        };
        let field = part[..at].trim().to_lowercase();
        let value = part[at + len..].trim().trim_matches('"').to_lowercase();
        if field.is_empty() {
            return Err(format!("в «{part}» нет поля слева"));
        }
        out.push(Cond { field, op, value });
    }
    if out.is_empty() {
        return Err("пустое условие".into());
    }
    Ok(Expr(out))
}

fn field_value(id: u64, e: &Ent, f: &str, ents: &Ents) -> Option<String> {
    let o = e.vec3("origin");
    Some(match f {
        "id" => id.to_string(),
        "class" | "класс" => e.class().to_lowercase(),
        "model" | "модель" => e.get("model")?.to_lowercase(),
        "name" | "имя" => e.get("targetname")?.to_lowercase(),
        "x" => o?[0].to_string(),
        "y" => o?[1].to_string(),
        "z" | "высота" => o?[2].to_string(),
        "scale" | "размер" => editor::ent_scale(e).to_string(),
        "skin" | "окраска" => e.get("skin").unwrap_or("0").to_string(),
        "layer" | "слой" => ents.layer.get(&id).map(|l| l.code().to_string())?,
        "mine" | "моё" => ents.mine.contains(&id).to_string(),
        k => e.get(k)?.to_lowercase(),
    })
}

pub fn expr_match(x: &Expr, id: u64, e: &Ent, ents: &Ents) -> bool {
    x.0.iter().all(|c| {
        let v = field_value(id, e, &c.field, ents);
        let num = |s: &str| s.split_whitespace().next().and_then(|t| t.parse::<f64>().ok());
        match (c.op, v) {
            (Op::Ne, None) | (Op::HasNot, None) => true,
            (_, None) => false,
            (Op::Eq, Some(v)) => v == c.value || matches!((num(&v), num(&c.value)), (Some(a), Some(b)) if (a - b).abs() < 1e-6),
            (Op::Ne, Some(v)) => v != c.value,
            (Op::Has, Some(v)) => v.contains(&c.value),
            (Op::HasNot, Some(v)) => !v.contains(&c.value),
            (op, Some(v)) => match (num(&v), num(&c.value)) {
                (Some(a), Some(b)) => match op {
                    Op::Gt => a > b,
                    Op::Lt => a < b,
                    Op::Ge => a >= b,
                    Op::Le => a <= b,
                    _ => false,
                },
                _ => false,
            },
        }
    })
}

// ------------------------------------------------------------------------------------------ repeat placement

/// Isolate: hide every visible point entity outside the selection (`Show` brings them back).
pub fn isolate(world: &mut World) -> ActionResult {
    let keep: HashSet<u64> = {
        let sel = world.resource::<Selection>();
        world.resource::<Groups>().expand(&sel.ids.iter().copied().collect::<Vec<_>>()).into_iter().collect()
    };
    if keep.is_empty() {
        return Err("nothing selected".into());
    }
    let hide: Vec<u64> = {
        let ed = world.resource::<Editor>();
        let v = world.resource::<ViewState>();
        ed.doc.points().map(|(id, _)| id).filter(|id| !keep.contains(id) && !v.hidden.contains(id)).collect()
    };
    let n = hide.len();
    for id in &hide {
        world.resource_mut::<ViewState>().hidden.insert(*id);
        if let Some(r) = world.resource::<Ents>().roots.get(id).copied() {
            world.entity_mut(r).insert(Visibility::Hidden);
        }
    }
    Ok(json!({"hidden": n, "kept": keep.len()}))
}

/// A copy of the selection stood with its bottom centre at `pos` and set down; with `vary`, its own turn
/// and size. One undo step; the copy becomes the selection, so the next stamp copies it again.
pub fn stamp(world: &mut World, pos: [f32; 3], vary: Option<(f32, f32)>, seed: Option<u64>) -> ActionResult {
    let ids: Vec<u64> = {
        let sel = world.resource::<Selection>();
        world.resource::<Groups>().expand(&sel.ids.iter().copied().collect::<Vec<_>>())
    };
    let ids = actions::target_ids(world, &Some(ids))?;
    let (lo, hi) = {
        let ents = world.resource::<Ents>();
        let mut lo = Vec3::splat(f32::MAX);
        let mut hi = Vec3::splat(f32::MIN);
        for id in &ids {
            if let Some(p) = ents.pick.get(id) {
                lo = lo.min(p.lo);
                hi = hi.max(p.hi);
            }
        }
        (lo, hi)
    };
    if lo.x > hi.x {
        return Err("the selection has no bounds".into());
    }
    let base = Vec3::new((lo.x + hi.x) * 0.5, lo.y, (lo.z + hi.z) * 0.5);
    let delta = Vec3::from_array(scene::to_bevy32(pos)) - base;
    let ids = crate::rope::copy_set(&world.resource::<Editor>().doc, &ids);
    let src: Vec<(u64, Ent)> = ids.iter().map(|id| (*id, actions::get_ent(world, *id))).collect();
    let mut names = crate::mech::Names::of(&world.resource::<Editor>().doc);
    let states = crate::rope::copy_batch(world, &mut names, &src, |_, e| {
        let mut tf = editor::ent_transform(e);
        tf.translation += delta;
        editor::set_transform(e, &tf);
    });
    let new_ids: Vec<u64> = states.iter().map(|s| s.0).collect();
    actions::edited(world, "Копия сюда", states)?;
    let mut steps = 1;
    if let Some((yaw, spread)) = vary {
        let sc = (spread > 0.0).then(|| [1.0 - spread, 1.0 + spread]);
        if tools::randomize(world, &new_ids, yaw, 0.0, sc, seed).is_ok() {
            steps += 1;
        }
    }
    let skip: HashSet<u64> = new_ids.iter().copied().collect();
    let mut st = Vec::new();
    for id in &new_ids {
        if let Some(o) = editor::ground_origin(world, *id, &skip) {
            let mut e = actions::get_ent(world, *id);
            let mut tf = editor::ent_transform(&e);
            tf.translation = o;
            editor::set_transform(&mut e, &tf);
            st.push((*id, Some(e)));
        }
    }
    if !st.is_empty() && actions::edited(world, "На землю", st).is_ok() {
        steps += 1;
    }
    merge_last(world, steps, "Копия сюда");
    world.resource_mut::<Selection>().ids = new_ids.iter().copied().collect();
    Ok(json!({"ids": new_ids}))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ent(kv: &[(&str, &str)]) -> Ent {
        Ent { kv: kv.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(), subs: String::new() }
    }

    #[test]
    fn expressions() {
        let ents = Ents::default();
        let e = ent(&[("classname", "prop_static"), ("model", "models/Trees/Oak_01.mdl"), ("origin", "10 20 -30"), ("uniformscale", "1.5")]);
        let ok = |s: &str| expr_match(&parse_expr(s).unwrap(), 7, &e, &ents);
        assert!(ok("class=prop_static"));
        assert!(ok("model~oak & scale>1.2"));
        assert!(ok("z<0 и x>=10"));
        assert!(!ok("model!~oak"));
        assert!(ok("targetname!=door"));
        assert!(!ok("skin>0"));
        assert!(ok("id=7"));
        assert!(parse_expr("tree").is_err());
        assert!(looks_like_expr("z<10") && !looks_like_expr("дуб"));
    }
}
