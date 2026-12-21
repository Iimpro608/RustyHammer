//! «Лимиты движка»: how full the map's tables are, read exactly from the last compiled BSP and
//! estimated live from the open document, with what eats each limit and how to free it.
//!
//! Where a limit comes from (`Proof`):
//! - Engine: Garry's Mod x64 `bin/win64/engine.dll` compares with this constant right before
//!   its error message ("Map has too many …", "clamping to %i", "> MAX_MAP_DISPINFO").
//! - Sdk: Source SDK 2013 `public/bspfile.h` / `worldsize.h`; GMod's engine has no message to
//!   check it against.
//! - Tools: only the vbsp++/vrad++ table; the engine's value is unknown.
//! - Derived: computed from another limit.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime};

use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiPrimaryContextPass, egui};
use serde_json::{Value, json};

use crate::bsp::Bsp;
use crate::doc::{Doc, SolidOwner};
use crate::editor::Editor;
use crate::ui::{form, theme};

/// Grid of the "where" groups, in units.
const CELL: f64 = 2048.0;
const CLOSE: f64 = 0.80;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Unit {
    Count,
    Bytes,
    Coord,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Proof {
    Engine,
    Sdk,
    Tools,
    /// Found by compiling maps either side of it with the vbsp++ we ship.
    Compiler,
    Derived,
}

impl Proof {
    fn code(self) -> &'static str {
        match self {
            Proof::Engine => "engine",
            Proof::Sdk => "sdk",
            Proof::Tools => "tools",
            Proof::Compiler => "compiler",
            Proof::Derived => "derived",
        }
    }
    fn ru(self) -> &'static str {
        match self {
            Proof::Engine => "проверено по engine.dll Garry's Mod",
            Proof::Sdk => "по Source SDK 2013, в движке GMod не проверено",
            Proof::Tools => "только по таблице vbsp++/vrad++, в движке не проверено",
            Proof::Compiler => "проверено сборкой: дальше vbsp++ не собирает",
            Proof::Derived => "выведено из другого предела",
        }
    }
}

/// How the live estimate is made from the document.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Est {
    /// One document thing is one record: last build plus the change since it.
    Delta(DocKey),
    /// Grows with brush sides: last build scaled by sides now / sides at the build. Rough.
    Scaled,
    /// Only the compiler knows.
    Never,
    /// Read straight off the document.
    Now(DocKey),
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum DocKey {
    Entities,
    StaticProps,
    Brushes,
    Disp,
    DispVerts,
    DispTris,
    EntData,
    Models,
    /// t-junction indices the build tool's parts are expected to cost
    Seams,
    /// Farthest brush corner or entity from the centre east-west or north-south.
    Extent,
    /// The same up or down.
    ExtentZ,
    /// Lightmap bytes of the displacements.
    DispLight,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Attr {
    BrushCells,
    Props,
    Classes,
    DispCells,
    Details,
    None,
}

#[derive(Debug)]
pub struct Def {
    pub id: &'static str,
    pub title: &'static str,
    pub limit: Option<u64>,
    pub unit: Unit,
    pub proof: Proof,
    pub what: &'static str,
    pub advice: &'static str,
    pub est: Est,
    pub attr: Attr,
}

const BRUSH_ADVICE: &str = "Мелкую кладку и украшения — в func_detail или в модель; на невидимые стороны — nodraw.";

pub const DEFS: &[Def] = &[
    Def { id: "primindices", title: "Индексы швов (t-junction)", limit: Some(65_536), unit: Unit::Count, proof: Proof::Sdk,
        what: "Треугольники, которыми vbsp латает Т-образные стыки граней (лумп 39). У нас уже переполнялся на 65 536: vbsp тогда бросает латать швы, и в игре видны щели. Ест мелкая кладка func_detail вплотную к крупным граням.",
        advice: "Преврати мелкую кладку в модель (prop_static); не прижимай мелкие блоки к большим плоскостям; объедини соседние мелкие блоки в один.",
        est: Est::Delta(DocKey::Seams), attr: Attr::BrushCells },
    Def { id: "primitives", title: "Заплатки швов", limit: Some(32_768), unit: Unit::Count, proof: Proof::Sdk,
        what: "Сами заплатки Т-образных стыков (лумп 37), к ним относятся индексы швов.",
        advice: BRUSH_ADVICE, est: Est::Never, attr: Attr::BrushCells },
    Def { id: "vertexes", title: "Вершины", limit: Some(65_536), unit: Unit::Count, proof: Proof::Sdk,
        what: "Вершины всех граней мира и подвижных частей из блоков. Растут от числа видимых граней и их резки.",
        advice: BRUSH_ADVICE, est: Est::Scaled, attr: Attr::BrushCells },
    Def { id: "planes", title: "Плоскости", limit: Some(65_536), unit: Unit::Count, proof: Proof::Engine,
        what: "Разные плоскости всех сторон блоков. Каждый косой или повёрнутый блок даёт новые; при переполнении vbsp++ урезает их, и формы плывут.",
        advice: "Ставь блоки по сетке и под прямыми углами; одинаковые постройки — одинаково повёрнутыми; сложные формы — моделью.",
        est: Est::Scaled, attr: Attr::BrushCells },
    Def { id: "faces", title: "Грани", limit: Some(65_536), unit: Unit::Count, proof: Proof::Sdk,
        what: "Видимые грани после резки по дереву BSP (берётся большее из LDR и HDR).",
        advice: BRUSH_ADVICE, est: Est::Scaled, attr: Attr::BrushCells },
    Def { id: "origfaces", title: "Исходные грани", limit: Some(65_536), unit: Unit::Count, proof: Proof::Sdk,
        what: "Грани до резки: по одной на видимую сторону блока.",
        advice: BRUSH_ADVICE, est: Est::Scaled, attr: Attr::BrushCells },
    Def { id: "leaffaces", title: "Грани в листьях", limit: Some(65_536), unit: Unit::Count, proof: Proof::Sdk,
        what: "Сколько раз грани числятся в листьях дерева. Растёт от больших граней, что проходят через много листьев.",
        advice: "Мелочь — в func_detail; большие плоскости разбей по сетке блоков или сделай моделью.",
        est: Est::Never, attr: Attr::BrushCells },
    Def { id: "leafbrushes", title: "Блоки в листьях", limit: Some(65_536), unit: Unit::Count, proof: Proof::Engine,
        what: "Сколько раз блоки числятся в листьях (для столкновений). Длинные блоки через много листьев едят больше всего.",
        advice: "Не тяни длинные блоки через всю карту; мелочь — в func_detail.",
        est: Est::Never, attr: Attr::BrushCells },
    // 131 072 sides / 6: a box has six, a slanted block more with its bevels, so the sides run out first
    Def { id: "brushes", title: "Блоки", limit: Some(21_845), unit: Unit::Count, proof: Proof::Derived,
        what: "Все блоки мира, деталей и подвижных частей (земля сюда не идёт). Сам движок GMod принял бы 65 536, но vbsp++ раньше упирается в стороны блоков: у простого блока их шесть, у косого больше, так что блоков выходит не больше 21 845.",
        advice: "Склей мелкую кладку в модель; убери блоки, которых не видно и о которые никто не споткнётся.",
        est: Est::Delta(DocKey::Brushes), attr: Attr::BrushCells },
    Def { id: "brushsides", title: "Стороны блоков", limit: Some(131_072), unit: Unit::Count, proof: Proof::Compiler,
        what: "Стороны блоков плюс скосы, которые vbsp добавляет для столкновений. Карта с 130 855 сторонами собирается, с 131 455 vbsp++ останавливается на MAX_MAP_BRUSHSIDES (движок GMod принял бы 655 350).",
        advice: "Меньше многогранных блоков; сложные формы — моделью.",
        est: Est::Scaled, attr: Attr::BrushCells },
    Def { id: "edges", title: "Рёбра", limit: Some(256_000), unit: Unit::Count, proof: Proof::Sdk,
        what: "Рёбра граней мира.", advice: BRUSH_ADVICE, est: Est::Scaled, attr: Attr::BrushCells },
    Def { id: "surfedges", title: "Рёбра граней", limit: Some(512_000), unit: Unit::Count, proof: Proof::Sdk,
        what: "Ссылки граней на рёбра.", advice: BRUSH_ADVICE, est: Est::Scaled, attr: Attr::BrushCells },
    Def { id: "vertnormalindices", title: "Нормали вершин", limit: Some(256_000), unit: Unit::Count, proof: Proof::Sdk,
        what: "Сглаживание освещения по вершинам граней.", advice: BRUSH_ADVICE, est: Est::Never, attr: Attr::BrushCells },
    Def { id: "nodes", title: "Узлы дерева BSP", limit: Some(65_536), unit: Unit::Count, proof: Proof::Engine,
        what: "Узлы дерева, которое режут мировые (не detail) блоки.",
        advice: "Мелкие и неровные блоки — в func_detail: они не режут дерево.",
        est: Est::Never, attr: Attr::BrushCells },
    Def { id: "leaves", title: "Листья дерева BSP", limit: Some(65_536), unit: Unit::Count, proof: Proof::Sdk,
        what: "Листья дерева BSP.", advice: "Мелкие и неровные блоки — в func_detail.", est: Est::Never, attr: Attr::BrushCells },
    Def { id: "models", title: "Части из блоков", limit: Some(4_096), unit: Unit::Count, proof: Proof::Engine,
        what: "Мир плюс каждая подвижная часть из блоков (двери, зоны) — своя модель. В Source SDK было 1024, у GMod 4096.",
        advice: "Объединяй триггеры; лишние func_* — в мир или func_detail.",
        est: Est::Delta(DocKey::Models), attr: Attr::Classes },
    Def { id: "entities", title: "Сущности", limit: Some(8_192), unit: Unit::Count, proof: Proof::Sdk,
        what: "Сущности в карте, без prop_static (они в своём лумпе). На сервере всего 8192 сетевых сущности (MAX_EDICTS) — вместе с теми, что создаёт игра, так что запас нужен большой.",
        advice: "Убери лишние env_sprite, env_fire, звуки и свет без имени; одинаковые триггеры объедини.",
        est: Est::Delta(DocKey::Entities), attr: Attr::Classes },
    Def { id: "entdata", title: "Текст сущностей", limit: None, unit: Unit::Bytes, proof: Proof::Tools,
        what: "Все ключи сущностей текстом (лумп 0). Жёсткого предела нет: 384 КБ — число из старых Source, в bspfile.h Source SDK 2013 его уже нет, vbsp++ пишет больше (931 КБ на rooftops), а Garry's Mod играет карты из мастерской с 2 МБ (rp_southside). Больше 2 МБ не проверено — жёлтым.",
        advice: "Меньше сущностей и длинных значений (выходы, описания).",
        est: Est::Delta(DocKey::EntData), attr: Attr::Classes },
    Def { id: "static_props", title: "Статичные модели (prop_static)", limit: Some(16_384), unit: Unit::Count, proof: Proof::Engine,
        what: "prop_static. Движок GMod отбрасывает всё сверх 16 384 («clamping to 16384») — лишние модели просто исчезают.",
        advice: "Мелкие одинаковые вещи — detail props или одна модель-группа; убери то, чего не видно.",
        est: Est::Delta(DocKey::StaticProps), attr: Attr::Props },
    Def { id: "detail_props", title: "Detail props (трава, мелочь)", limit: None, unit: Unit::Count, proof: Proof::Tools,
        what: "Трава и мелочь, которую vbsp раскладывает по материалам земли. Жёсткого предела в движке не нашлось — платим FPS.",
        advice: "Реже раскладка в detail.vbsp или меньше площадь земли с травой.",
        est: Est::Never, attr: Attr::Details },
    Def { id: "dispinfo", title: "Displacement-поверхности", limit: Some(16_384), unit: Unit::Count, proof: Proof::Engine,
        what: "Полотна рельефа (displacement). В Source SDK было 2048, у GMod 16 384.",
        advice: "Крупнее полотна рельефа, меньше мелких; ровные места — обычным блоком.",
        est: Est::Delta(DocKey::Disp), attr: Attr::DispCells },
    Def { id: "dispverts", title: "Вершины рельефа", limit: Some(DISP_VERTS as u64), unit: Unit::Count, proof: Proof::Derived,
        what: "Вершины всех полотен рельефа: предел полотен × 289 (полотно степени 4).",
        advice: "Степень 2–3 там, где рельеф ровный.", est: Est::Delta(DocKey::DispVerts), attr: Attr::DispCells },
    Def { id: "disptris", title: "Треугольники рельефа", limit: Some(16_384 * 512), unit: Unit::Count, proof: Proof::Derived,
        what: "Треугольники всех полотен рельефа: предел полотен × 512.",
        advice: "Степень 2–3 там, где рельеф ровный.", est: Est::Delta(DocKey::DispTris), attr: Attr::DispCells },
    Def { id: "overlays", title: "Наклейки (info_overlay)", limit: Some(512), unit: Unit::Count, proof: Proof::Sdk,
        what: "info_overlay. Source SDK 2013 — 512; vbsp++ пишет до 8192, но что примет движок GMod, не проверено.",
        advice: "Объединяй соседние наклейки в одну.", est: Est::Never, attr: Attr::None },
    Def { id: "lighting", title: "Карты освещения", limit: None, unit: Unit::Bytes, proof: Proof::Sdk,
        what: "Размер освещения поверхностей в сборке (большее из LDR и HDR). Ориентир 16 МБ из Source SDK 2013 можно превысить. Точный предел в Garry’s Mod неизвестен.",
        advice: "Чтобы уменьшить размер, сделайте сетку освещения крупнее на дальних и скрытых поверхностях.",
        est: Est::Delta(DocKey::DispLight), attr: Attr::None },
    Def { id: "visdata", title: "Данные видимости", limit: Some(16 * 1024 * 1024), unit: Unit::Bytes, proof: Proof::Sdk,
        what: "Что видно из каждого места (vvis).", advice: "Меньше мелких мировых блоков; мелочь — в func_detail.",
        est: Est::Never, attr: Attr::None },
    Def { id: "texinfo", title: "Раскладки текстур", limit: Some(32_768), unit: Unit::Count, proof: Proof::Engine,
        what: "Сочетания материала, масштаба и сдвига текстуры. В Source SDK было 12 288.",
        advice: "Одинаковый масштаб и сдвиг текстур на похожих гранях.", est: Est::Never, attr: Attr::None },
    Def { id: "texdata", title: "Материалы блоков", limit: Some(8_192), unit: Unit::Count, proof: Proof::Engine,
        what: "Разные материалы на блоках.", advice: "Меньше разных материалов.", est: Est::Never, attr: Attr::None },
    Def { id: "worldlights", title: "Источники света", limit: Some(8_192), unit: Unit::Count, proof: Proof::Sdk,
        what: "light, light_spot, свет от материалов.", advice: "Убери слабые и лишние источники.", est: Est::Never, attr: Attr::Classes },
    Def { id: "areas", title: "Зоны (areaportal)", limit: Some(1_024), unit: Unit::Count, proof: Proof::Engine,
        what: "Зоны, разделённые func_areaportal.", advice: "—", est: Est::Never, attr: Attr::None },
    Def { id: "areaportals", title: "Порталы зон", limit: Some(1_024), unit: Unit::Count, proof: Proof::Engine,
        what: "Стороны func_areaportal.", advice: "—", est: Est::Never, attr: Attr::None },
    Def { id: "cubemaps", title: "Кубкарты", limit: Some(1_024), unit: Unit::Count, proof: Proof::Sdk,
        what: "env_cubemap.", advice: "Одной кубкарты на комнату хватает.", est: Est::Never, attr: Attr::None },
    Def { id: "extents", title: "Место вширь", limit: Some(16_384), unit: Unit::Coord, proof: Proof::Sdk,
        what: "Самая дальняя точка мира от центра по длине и ширине. За ±16 384 ломаются физика, видимость и сетевые координаты. Карта во весь размер вширь — это нормально: место кончилось только по сторонам, вверх и вниз карта растёт ярусами.",
        advice: "Новую землю — ярусом ниже или выше («Добавить землю…»), или сожми пустые края («Файл → Границы мира…»).", est: Est::Now(DocKey::Extent), attr: Attr::None },
    Def { id: "extents_z", title: "Место ввысь", limit: Some(16_384), unit: Unit::Coord, proof: Proof::Sdk,
        what: "Самая дальняя точка мира от центра вверх или вниз. Предел тот же — ±16 384; здесь помещаются ярусы один над другим.",
        advice: "Опусти небо пониже («Файл → Границы мира…») или сделай ярусы ниже ростом.", est: Est::Now(DocKey::ExtentZ), attr: Attr::None },
    Def { id: "pakfile", title: "Вложенные файлы", limit: None, unit: Unit::Bytes, proof: Proof::Tools,
        what: "Файлы внутри BSP (материалы, модели, звуки). Жёсткого предела нет, но весь BSP качает каждый игрок.",
        advice: "Не вкладывай то, что уже есть у игроков в паках мастерской.", est: Est::Never, attr: Attr::None },
];

// ---------------------------------------------------------------- last build

#[derive(Clone, Debug)]
pub struct Group {
    pub label: String,
    pub amount: usize,
    pub ids: Vec<u64>,
    /// Brushes are selected with the brush tool, point entities with the plain selection.
    pub brushes: bool,
}

#[derive(Clone, Debug, Default)]
pub struct LastBuild {
    pub bsp: PathBuf,
    pub when: Option<SystemTime>,
    pub values: HashMap<&'static str, f64>,
    pub details: Vec<Group>,
    pub classes: Vec<(String, usize)>,
    /// vbsp's own words about limits it worked around.
    pub notes: Vec<String>,
    /// Indices the t-junction fixing wanted when it gave up (vbsp prints them).
    pub tjunc_wanted: Option<u64>,
    pub error: Option<String>,
}

fn mtime(p: &Path) -> Option<SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

/// Where the open map's build lands: its project's output under its own name; nothing before a map and its
/// project are known.
pub fn target_of(world: &World) -> Option<(PathBuf, String)> {
    // only the output folder is wanted: the build's full setup looks for tools and game folders on disk, and
    // this runs every frame
    let l = world.get_resource::<crate::app::project::ProjectState>().and_then(|s| s.get())?;
    let map = &world.get_resource::<Editor>()?.doc.path;
    Some((crate::plainbuild::out_dir(&l, map), crate::mapname::of(map)))
}

pub fn read_last_named(out: &Path, name: &str) -> LastBuild {
    let bsp_path = out.join(format!("{name}.bsp"));
    let mut lb = LastBuild { bsp: bsp_path.clone(), when: mtime(&bsp_path), ..Default::default() };
    match Bsp::read_limits(&bsp_path, false) {
        Ok(b) => fill_from_bsp(&mut lb, &b),
        Err(e) => lb.error = Some(e),
    }
    let packed = out.join("final").join(format!("{name}.bsp"));
    if let Ok(p) = Bsp::read_limits(&packed, true) {
        lb.values.insert("pakfile", p.lumps[40].size() as f64);
    }
    for log in ["vbsp.log", &format!("{name}.log")] {
        if let Ok(t) = std::fs::read(out.join(log)) {
            read_log(&mut lb, &String::from_utf8_lossy(&t));
            break;
        }
    }
    lb
}

fn fill_from_bsp(lb: &mut LastBuild, b: &Bsp) {
    let v = &mut lb.values;
    let c = |i: usize, s: usize| b.count(i, s) as f64;
    v.insert("planes", c(1, 20));
    v.insert("texdata", c(2, 32));
    v.insert("vertexes", c(3, 12));
    v.insert("visdata", b.lumps[4].size() as f64);
    v.insert("nodes", c(5, 32));
    v.insert("texinfo", c(6, 72));
    v.insert("faces", c(7, 56).max(c(58, 56)));
    v.insert("lighting", (b.lumps[8].size().max(b.lumps[53].size())) as f64);
    v.insert("leaves", b.leaf_count() as f64);
    v.insert("edges", c(12, 4));
    v.insert("surfedges", c(13, 4));
    v.insert("models", c(14, 48));
    v.insert("worldlights", c(15, 88).max(c(54, 88)));
    v.insert("leaffaces", c(16, 2));
    v.insert("leafbrushes", c(17, 2));
    v.insert("brushes", c(18, 12));
    v.insert("brushsides", c(19, 8));
    v.insert("areas", c(20, 8));
    v.insert("areaportals", c(21, 12));
    v.insert("dispinfo", c(26, 176));
    v.insert("origfaces", c(27, 56));
    v.insert("vertnormalindices", c(31, 2));
    v.insert("dispverts", c(33, 20));
    v.insert("primitives", c(37, 10));
    v.insert("primindices", c(39, 2));
    v.insert("cubemaps", c(42, 16));
    v.insert("overlays", c(45, 352));
    v.insert("disptris", c(48, 2));
    v.insert("entdata", b.lumps[0].size() as f64);
    v.insert("pakfile", b.lumps[40].size() as f64);
    if let Some((n, classes)) = b.entities() {
        v.insert("entities", n as f64);
        let mut cl: Vec<(String, usize)> = classes.into_iter().collect();
        cl.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        lb.classes = cl;
    }
    if let Some(p) = b.static_props() {
        v.insert("static_props", p.count as f64);
    }
    if let Some(p) = b.detail_props() {
        v.insert("detail_props", p.count as f64);
        let mut g: Vec<Group> = p
            .names
            .iter()
            .zip(&p.per_model)
            .filter(|(_, n)| **n > 0)
            .map(|(m, n)| Group { label: if m.is_empty() { "спрайты".into() } else { m.clone() }, amount: *n, ids: vec![], brushes: false })
            .collect();
        g.sort_by(|a, b| b.amount.cmp(&a.amount));
        lb.details = g;
    }
    if let Some((lo, hi)) = b.world_bounds() {
        let m = [lo[0], lo[1], hi[0], hi[1]].iter().fold(0f32, |a, x| a.max(x.abs()));
        v.insert("extents", m as f64);
        v.insert("extents_z", lo[2].abs().max(hi[2].abs()) as f64);
    }
}

fn nums(s: &str) -> Vec<u64> {
    s.split(|c: char| !c.is_ascii_digit()).filter(|t| !t.is_empty()).filter_map(|t| t.parse().ok()).collect()
}

/// "t-junctions limit! (3303/32768 primitives, 64959/65536 indices)", "Reduced planes from N to M".
fn read_log(lb: &mut LastBuild, text: &str) {
    for l in text.lines() {
        let t = l.trim();
        let low = t.to_ascii_lowercase();
        if low.contains("t-junctions limit") {
            let n = nums(t);
            if n.len() >= 4 {
                lb.tjunc_wanted = Some(n[2]);
                lb.notes.push(format!("vbsp не долатал швы: индексов {} из {} — дальше в игре могут быть щели между гранями", fmt_n(n[2] as f64), fmt_n(n[3] as f64)));
            } else {
                lb.notes.push(format!("vbsp: {t}"));
            }
        } else if low.starts_with("reduced planes from") {
            let n = nums(t);
            if n.len() >= 2 {
                lb.notes.push(format!("vbsp урезал плоскости: {} → {} (не влезли в предел)", fmt_n(n[0] as f64), fmt_n(n[1] as f64)));
            }
        } else if low.contains("plane limit") || (low.contains("exceeded") && !low.contains("warning")) {
            lb.notes.push(format!("vbsp: {t}"));
        }
    }
    lb.notes.dedup();
}

// ---------------------------------------------------------------- document

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize, PartialEq)]
pub struct DocCounts {
    pub entities: usize,
    pub static_props: usize,
    pub brushes: usize,
    pub sides: usize,
    pub disp: usize,
    /// Vertices and triangles of the displacements, (2^p+1)² and 2·4^p each; usize::MAX in a count saved before
    /// these were counted.
    #[serde(default = "not_counted")]
    pub disp_verts: usize,
    #[serde(default = "not_counted")]
    pub disp_tris: usize,
    pub entdata: usize,
    pub models: usize,
    #[serde(default)]
    pub seams: usize,
    #[serde(default)]
    pub extent: usize,
    #[serde(default)]
    pub extent_z: usize,
    #[serde(default = "not_counted")]
    pub disp_light: usize,
}

impl DocCounts {
    pub fn get(&self, k: DocKey) -> usize {
        match k {
            DocKey::Entities => self.entities,
            DocKey::StaticProps => self.static_props,
            DocKey::Brushes => self.brushes,
            DocKey::Disp => self.disp,
            DocKey::DispVerts => self.disp_verts,
            DocKey::DispTris => self.disp_tris,
            DocKey::EntData => self.entdata,
            DocKey::Models => self.models,
            DocKey::Seams => self.seams,
            DocKey::Extent => self.extent,
            DocKey::ExtentZ => self.extent_z,
            DocKey::DispLight => self.disp_light,
        }
    }
}

fn not_counted() -> usize {
    usize::MAX
}

/// The engine's cap on displacement vertices in a map: 16 384 displacements of power 4.
pub const DISP_VERTS: usize = 16_384 * 289;

/// Vertices and triangles of the displacements of a brush text, from their powers.
pub fn disp_size(text: &str) -> (usize, usize) {
    let (mut v, mut t) = (0, 0);
    for l in text.lines() {
        if let Some(p) = l.trim_start().strip_prefix("\"power\" \"").and_then(|r| r.trim_end().strip_suffix('"')).and_then(|x| x.parse::<u32>().ok()) {
            let n = (1usize << p.min(4)) + 1;
            v += n * n;
            t += 2 * (n - 1) * (n - 1);
        }
    }
    (v, t)
}

#[derive(Clone, Debug, Default)]
pub struct DocScan {
    pub counts: DocCounts,
    pub cells: Vec<Group>,
    pub disp_cells: Vec<Group>,
    pub props: Vec<Group>,
    pub classes: Vec<Group>,
    /// Parts of the build tool (brush entities with `rh_part`): parts, brushes, sides; already in `counts`.
    pub built: BuiltCount,
}

#[derive(Default, Clone, Debug, serde::Serialize)]
pub struct BuiltCount {
    pub parts: usize,
    pub brushes: usize,
    pub sides: usize,
    /// Expected t-junction indices (`crate::build::seam_cost`).
    pub seams: usize,
    #[serde(skip)]
    pub solids: Vec<u64>,
}

/// Classes vbsp folds away: they never reach the entity lump.
const FOLDED: &[&str] = &["prop_static", "func_detail", "env_cubemap", "info_overlay", "info_overlay_accessor", "func_viscluster", "func_ladder"];

/// Brush entities vbsp turns into something other than a brush model.
const NO_MODEL: &[&str] = &["func_areaportal", "func_areaportalwindow", "func_occluder"];

/// Size of an entity in the entity lump: `"key" "value"` lines in braces; the VMF `id` becomes `hammerid`.
fn kv_bytes(kv: &[(String, String)]) -> usize {
    kv.iter().map(|(k, v)| if k == "id" { 8 } else { k.len() } + v.len() + 6).sum::<usize>() + 4
}

/// Sides, displacement sides and the middle of the brush's plane points.
pub fn solid_stats(text: &str) -> (usize, usize, [f64; 3]) {
    let mut sides = 0;
    let mut disp = 0;
    let mut sum = [0.0; 3];
    let mut n = 0.0;
    for l in text.lines() {
        let t = l.trim_start();
        if t == "side" {
            sides += 1;
        } else if t == "dispinfo" {
            disp += 1;
        } else if let Some(rest) = t.strip_prefix("\"plane\" \"") {
            for p in rest.split(')') {
                let v: Vec<f64> = p.trim_start_matches([' ', '(']).split_whitespace().filter_map(|x| x.parse().ok()).collect();
                if v.len() == 3 {
                    for k in 0..3 {
                        sum[k] += v[k];
                    }
                    n += 1.0;
                }
            }
        }
    }
    let c = if n > 0.0 { [sum[0] / n, sum[1] / n, sum[2] / n] } else { [0.0; 3] };
    (sides, disp, c)
}

fn cell_label(k: (i64, i64)) -> String {
    let (x, y) = (k.0 as f64 * CELL, k.1 as f64 * CELL);
    format!("квадрат x {}…{}, y {}…{}", fmt_n(x), fmt_n(x + CELL), fmt_n(y), fmt_n(y + CELL))
}

fn top(map: HashMap<String, (usize, Vec<u64>)>, brushes: bool, n: usize) -> Vec<Group> {
    let mut g: Vec<Group> = map.into_iter().map(|(label, (amount, ids))| Group { label, amount, ids, brushes }).collect();
    g.sort_by(|a, b| b.amount.cmp(&a.amount).then(a.label.cmp(&b.label)));
    g.truncate(n);
    g
}

/// Per-brush figures of `solid_stats`, by (doc epoch, brush id) with the text version.
pub type StatCache = HashMap<(u64, u64), (u32, (usize, usize, [f64; 3]), [f64; 2], usize)>;

/// The largest absolute coordinate of a brush's plane points across (x, y) and up or down (z).
fn solid_reach(text: &str) -> [f64; 2] {
    let mut m = [0f64; 2];
    for l in text.lines() {
        if let Some(rest) = l.trim_start().strip_prefix("\"plane\" \"") {
            for (k, v) in rest.split(|c: char| c == '(' || c == ')' || c == ' ' || c == '"').filter_map(|x| x.parse::<f64>().ok()).enumerate() {
                let a = usize::from(k % 3 == 2);
                m[a] = m[a].max(v.abs());
            }
        }
    }
    m
}

/// Lightmap bytes the displacements of a brush text cost: per displaced side (extent / lightmapscale + 1)² luxels
/// of 4 bytes, the extent being the brush's longest side across. vrad keeps LDR and HDR apart, each against the
/// limit.
pub fn disp_light(text: &str) -> usize {
    let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
    let mut scale = 16.0;
    let mut out = 0usize;
    let mut sides: Vec<f64> = Vec::new();
    for l in text.lines() {
        let t = l.trim_start();
        if let Some(rest) = t.strip_prefix("\"plane\" \"") {
            let v: Vec<f64> = rest.split(|c: char| c == '(' || c == ')' || c == ' ' || c == '"').filter_map(|x| x.parse::<f64>().ok()).collect();
            for p in v.chunks(3).filter(|p| p.len() == 3) {
                for a in 0..3 {
                    lo[a] = lo[a].min(p[a]);
                    hi[a] = hi[a].max(p[a]);
                }
            }
        } else if let Some(v) = t.strip_prefix("\"lightmapscale\" \"").and_then(|r| r.trim_end().strip_suffix('"')).and_then(|x| x.parse::<f64>().ok()) {
            scale = v.max(1.0);
        } else if t == "dispinfo" {
            sides.push(scale);
        }
    }
    if sides.is_empty() || lo[0] > hi[0] {
        return 0;
    }
    let mut ext = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
    ext.sort_by(|a, b| b.total_cmp(a));
    for s in sides {
        out += disp_light_of(ext[0], ext[1], s);
    }
    out
}

/// Bytes of lighting one displacement face of `a` × `b` units takes at lightmap scale `s`: vbsp gives it
/// ceil(extent / scale) + 1 luxels a side, vrad samples one more each way, 4 bytes a luxel and 4 for the average.
pub fn disp_light_of(a: f64, b: f64, s: f64) -> usize {
    let lux = |e: f64| (e / s.max(1.0)).ceil() as usize + 2;
    lux(a) * lux(b) * 4 + 4
}

pub fn scan(doc: &Doc) -> DocScan {
    scan_cached(doc, &mut StatCache::new())
}

pub fn scan_cached(doc: &Doc, cache: &mut StatCache) -> DocScan {
    cache.retain(|k, _| k.0 == doc.epoch);
    let mut c = DocCounts { entities: 1, models: 1, ..Default::default() };
    let world_kv: Vec<(String, String)> = Vec::new();
    c.entdata += kv_bytes(&world_kv) + 64;
    let mut classes: HashMap<String, (usize, Vec<u64>)> = HashMap::new();
    let mut props: HashMap<String, (usize, Vec<u64>)> = HashMap::new();
    let mut reach = [0f64; 2];
    for (id, e) in doc.points() {
        if let Some(o) = e.vec3("origin") {
            reach[0] = reach[0].max((o[0].abs()).max(o[1].abs()) as f64);
            reach[1] = reach[1].max(o[2].abs() as f64);
        }
        let cls = e.class().to_ascii_lowercase();
        if cls == "prop_static" {
            c.static_props += 1;
            let m = e.get("model").unwrap_or("?").to_ascii_lowercase().replace('\\', "/");
            let s = props.entry(m).or_default();
            s.0 += 1;
            s.1.push(id);
            continue;
        }
        if FOLDED.contains(&cls.as_str()) {
            continue;
        }
        c.entities += 1;
        c.entdata += kv_bytes(&e.kv);
        let s = classes.entry(cls).or_default();
        s.0 += 1;
        s.1.push(id);
    }
    let mut owners: HashMap<u64, ()> = HashMap::new();
    let mut built = BuiltCount::default();
    let mut is_built: HashMap<u64, bool> = HashMap::new();
    let part_of = |kv: &[(String, String)]| kv.iter().find(|(k, _)| k.eq_ignore_ascii_case(crate::build::parts::KEY)).map(|(_, v)| v.clone());
    let mut cells: HashMap<(i64, i64), (usize, Vec<u64>)> = HashMap::new();
    let mut dcells: HashMap<(i64, i64), (usize, Vec<u64>)> = HashMap::new();
    for (sid, owner) in doc.solids() {
        let Some(text) = doc.solid(sid) else { continue };
        let ver = doc.solid_ver(sid);
        let ((sides, disp, mid), light) = match cache.get(&(doc.epoch, sid)) {
            Some((v, st, r, l)) if *v == ver => {
                reach = [reach[0].max(r[0]), reach[1].max(r[1])];
                (*st, *l)
            }
            _ => {
                let st = solid_stats(text);
                let r = solid_reach(text);
                let l = if st.1 > 0 { disp_light(text) } else { 0 };
                reach = [reach[0].max(r[0]), reach[1].max(r[1])];
                cache.insert((doc.epoch, sid), (ver, st, r, l));
                (st, l)
            }
        };
        let key = ((mid[0] / CELL).floor() as i64, (mid[1] / CELL).floor() as i64);
        if disp > 0 {
            c.disp += disp;
            c.disp_light += light;
            let (v, t) = disp_size(text);
            c.disp_verts += v;
            c.disp_tris += t;
            let s = dcells.entry(key).or_default();
            s.0 += disp;
            s.1.push(sid);
        } else {
            c.brushes += 1;
            c.sides += sides;
            let s = cells.entry(key).or_default();
            s.0 += sides;
            s.1.push(sid);
            if let Some(eid) = owner.entity() {
                let b = match is_built.get(&eid) {
                    Some(b) => *b,
                    None => {
                        let key = match owner {
                            SolidOwner::New { kv, .. } => part_of(kv),
                            _ => doc.get(eid).and_then(|e| part_of(&e.kv)),
                        };
                        if let Some(p) = key.as_deref().and_then(crate::build::parts::parse) {
                            built.seams += crate::build::seam_cost(&p.part);
                        }
                        is_built.insert(eid, key.is_some());
                        key.is_some()
                    }
                };
                if b {
                    built.brushes += 1;
                    built.sides += sides;
                    built.solids.push(sid);
                }
            }
        }
        if let Some(eid) = owner.entity() {
            if owners.insert(eid, ()).is_none() {
                let kv = match owner {
                    SolidOwner::New { kv, .. } => Some(kv.clone()),
                    _ => doc.get(eid).map(|e| e.kv.clone()),
                };
                let cls = kv
                    .as_ref()
                    .and_then(|kv| kv.iter().find(|(k, _)| k.eq_ignore_ascii_case("classname")).map(|(_, v)| v.to_ascii_lowercase()))
                    .unwrap_or_default();
                if !FOLDED.contains(&cls.as_str()) {
                    c.entities += 1;
                    c.models += usize::from(!NO_MODEL.contains(&cls.as_str()));
                    c.entdata += kv.as_deref().map(kv_bytes).unwrap_or(0) + 12;
                    let s = classes.entry(cls).or_default();
                    s.0 += 1;
                }
            }
        }
    }
    let cells = cells.into_iter().map(|(k, v)| (cell_label(k), v)).collect();
    let dcells = dcells.into_iter().map(|(k, v)| (cell_label(k), v)).collect();
    built.parts = is_built.values().filter(|b| **b).count();
    c.seams = built.seams;
    c.extent = reach[0].ceil() as usize;
    c.extent_z = reach[1].ceil() as usize;
    DocScan { counts: c, cells: top(cells, true, 8), disp_cells: top(dcells, true, 8), props: top(props, false, 10), classes: top(classes, false, 10), built }
}

// ---------------------------------------------------------------- rows

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Level {
    Ok,
    Close,
    Over,
}

/// Where a limit without a known end stops being proven: past it the row is a caution, never red.
pub fn proven_up_to(d: &Def) -> Option<u64> {
    match d.id {
        // the biggest entity lump seen loading in Garry's Mod: rp_southside from the workshop, 2033 KB
        "entdata" => Some(2 << 20),
        _ => None,
    }
}

impl Level {
    fn of(v: f64, lim: Option<u64>) -> Level {
        match lim {
            Some(l) if v > l as f64 => Level::Over,
            Some(l) if v >= l as f64 * CLOSE => Level::Close,
            _ => Level::Ok,
        }
    }
    fn of_def(v: f64, d: &Def) -> Level {
        match (d.limit, proven_up_to(d)) {
            (None, Some(p)) if v > p as f64 => Level::Close,
            _ => Level::of(v, d.limit),
        }
    }
    fn code(self) -> &'static str {
        match self {
            Level::Ok => "ok",
            Level::Close => "close",
            Level::Over => "over",
        }
    }
    pub fn ru(self) -> &'static str {
        match self {
            Level::Ok => "ок",
            Level::Close => "близко",
            Level::Over => "переполнено",
        }
    }
    pub fn color(self) -> egui::Color32 {
        match self {
            Level::Ok => theme::AXIS[1],
            Level::Close => theme::WARN,
            Level::Over => theme::ERROR,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Row {
    pub def: &'static Def,
    pub last: Option<f64>,
    pub est: Option<f64>,
    pub level: Level,
}

impl Row {
    pub fn pct(&self) -> Option<f64> {
        let v = self.est.or(self.last)?;
        self.def.limit.map(|l| v / l as f64)
    }
}

pub fn rows(last: Option<&LastBuild>, now: Option<&DocCounts>, snap: Option<&DocCounts>) -> Vec<Row> {
    DEFS.iter()
        .map(|d| {
            let mut l = last.and_then(|b| b.values.get(d.id).copied());
            if d.id == "primindices" {
                // after an overflow the lump is capped; what vbsp wanted is the real use
                if let Some(w) = last.and_then(|b| b.tjunc_wanted) {
                    l = Some(l.unwrap_or(0.0).max(w as f64));
                }
            }
            let est = match (d.est, now) {
                (Est::Delta(k), Some(n)) => match (l, snap) {
                    // Terrain is only part of a build's lighting. Its absolute size cannot stand in for the total.
                    (None, _) | (_, None) if d.id == "lighting" => None,
                    (_, Some(s)) if s.get(k) == usize::MAX => None,
                    (Some(lv), Some(s)) => Some((lv + n.get(k) as f64 - s.get(k) as f64).max(0.0)),
                    (_, None) => Some(n.get(k) as f64),
                    (None, Some(_)) => Some(n.get(k) as f64),
                },
                (Est::Now(k), Some(n)) => Some(n.get(k) as f64),
                (Est::Scaled, Some(n)) => match (l, snap) {
                    (Some(lv), Some(s)) if s.sides > 0 => Some(lv * n.sides as f64 / s.sides as f64),
                    _ => None,
                },
                _ => None,
            };
            let level = Level::of_def(l.unwrap_or(0.0), d).max(Level::of_def(est.unwrap_or(0.0), d));
            Row { def: d, last: l, est, level }
        })
        .collect()
}

/// How many more grounds needing `need` (displacements, their vertices, their lightmap bytes) the budgets still
/// take, and the limit that runs out first. None when nothing is known of the map yet.
pub fn room_for(rows: &[Row], need: [usize; 3]) -> Option<(usize, &'static Def)> {
    let mut best: Option<(usize, &'static Def)> = None;
    for (id, n) in ["dispinfo", "dispverts", "lighting"].into_iter().zip(need) {
        let Some(r) = rows.iter().find(|r| r.def.id == id) else { continue };
        let (Some(lim), Some(used)) = (r.def.limit, r.est.or(r.last)) else { continue };
        if n == 0 {
            continue;
        }
        let k = ((lim as f64 - used).max(0.0) / n as f64).floor() as usize;
        if best.is_none_or(|b| k < b.0) {
            best = Some((k, r.def));
        }
    }
    best
}

/// The rows as the limits window shows them now.
pub fn rows_now(world: &World) -> Vec<Row> {
    let Some(st) = world.get_resource::<LimitsState>() else { return Vec::new() };
    let fresh;
    let scan = match &st.scan {
        Some(s) => &s.counts,
        None => match world.get_resource::<Editor>() {
            Some(ed) => {
                fresh = scan(&ed.doc).counts;
                &fresh
            }
            None => return Vec::new(),
        },
    };
    rows(st.last.as_deref(), Some(scan), st.base())
}

pub fn fmt_n(v: f64) -> String {
    let neg = v < 0.0;
    let s = format!("{:.0}", v.abs());
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push('\u{202f}');
        }
        out.push(ch);
    }
    if neg { format!("−{out}") } else { out }
}

pub fn fmt_val(v: f64, unit: Unit) -> String {
    match unit {
        Unit::Bytes if v >= 1024.0 * 1024.0 => format!("{:.1} МБ", v / (1024.0 * 1024.0)),
        Unit::Bytes if v >= 1024.0 => format!("{:.0} КБ", v / 1024.0),
        Unit::Bytes => format!("{} Б", fmt_n(v)),
        Unit::Coord => format!("±{}", fmt_n(v)),
        Unit::Count => fmt_n(v),
    }
}

// ---------------------------------------------------------------- state

/// What the status bar shows, shared without a system parameter.
#[derive(Clone, Debug, Default)]
pub struct Chip {
    pub text: String,
    pub level: Option<Level>,
    pub tip: String,
    pub open_req: bool,
    pub over: Vec<String>,
}

fn chip_cell() -> &'static Mutex<Chip> {
    static C: OnceLock<Mutex<Chip>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(Chip::default()))
}

/// What the status bar shows now: the fullest limit and its level.
pub fn chip() -> Chip {
    chip_cell().lock().unwrap().clone()
}

/// Titles of the limits the map is over now.
pub fn over() -> Vec<String> {
    chip_cell().lock().unwrap().over.clone()
}

/// Status bar indicator: the fullest limit; a click opens the window.
pub fn status_chip(ui: &mut egui::Ui) {
    let c = chip_cell().lock().unwrap().clone();
    let Some(level) = c.level else { return };
    let r = ui.add(egui::Label::new(egui::RichText::new(&c.text).color(level.color()).size(12.5)).sense(egui::Sense::click())).on_hover_text(&c.tip);
    crate::ui::theme::mark(ui.ctx(), "status:limits", r.rect);
    if r.clicked() {
        chip_cell().lock().unwrap().open_req = true;
    }
}

/// Limits already over before a build starts (for the warning in the build dialog).
pub fn over_now() -> Vec<String> {
    chip_cell().lock().unwrap().over.clone()
}

pub fn open_window() {
    chip_cell().lock().unwrap().open_req = true;
}

#[derive(Resource)]
pub struct LimitsState {
    pub open: bool,
    pub last: Option<Arc<LastBuild>>,
    last_job: Option<Arc<Mutex<Option<LastBuild>>>>,
    bsp_seen: Option<SystemTime>,
    checked: Instant,
    pub scan: Option<DocScan>,
    scan_rev: Option<(u64, usize)>,
    scanned: Instant,
    pub snap: Option<DocCounts>,
    /// Without a snapshot from a build: the document as first seen, taken to match the last build.
    snap_mem: Option<DocCounts>,
    snap_seen: Option<SystemTime>,
    pub only_bad: bool,
    pub expanded: Option<&'static str>,
    stats: StatCache,
    /// Output folder and map name of the open map's build.
    target: Option<(PathBuf, String)>,
}

impl Default for LimitsState {
    fn default() -> Self {
        let past = Instant::now() - Duration::from_secs(60);
        Self {
            open: false,
            last: None,
            last_job: None,
            bsp_seen: None,
            checked: past,
            scan: None,
            scan_rev: None,
            scanned: past,
            snap: None,
            snap_mem: None,
            snap_seen: None,
            only_bad: false,
            expanded: None,
            stats: StatCache::new(),
            target: None,
        }
    }
}

/// Another map opened: the last build and the snapshot belong to the old one.
fn track_target(world: &mut World) {
    let t = target_of(world);
    let Some(mut st) = world.get_resource_mut::<LimitsState>() else { return };
    if st.target == t {
        return;
    }
    let past = Instant::now() - Duration::from_secs(60);
    st.target = t;
    st.last = None;
    st.last_job = None;
    st.bsp_seen = None;
    st.checked = past;
    st.snap = None;
    st.snap_mem = None;
    st.snap_seen = None;
    st.scan_rev = None;
    st.scanned = past;
}

impl LimitsState {
    pub fn base(&self) -> Option<&DocCounts> {
        self.snap.as_ref().or(self.snap_mem.as_ref())
    }
}

pub fn snapshot_path(out: &Path) -> PathBuf {
    out.join("limits_doc.json")
}

pub fn add(app: &mut App) {
    app.init_resource::<LimitsState>().add_systems(Update, (track_target, refresh).chain()).add_systems(EguiPrimaryContextPass, window_system);
}

fn refresh(mut st: ResMut<LimitsState>, ed: Option<Res<Editor>>) {
    let Some((out, name)) = st.target.clone() else { return };
    if let Some(job) = st.last_job.clone() {
        if let Some(lb) = job.lock().unwrap().take() {
            st.last = Some(Arc::new(lb));
            st.last_job = None;
        }
    }
    if st.last_job.is_none() && st.checked.elapsed() > Duration::from_secs(2) {
        st.checked = Instant::now();
        let bsp = out.join(format!("{name}.bsp"));
        let seen = mtime(&bsp).or_else(|| mtime(&out.join("vbsp.log")));
        if seen != st.bsp_seen || st.last.is_none() && seen.is_some() {
            st.bsp_seen = seen;
            let slot = Arc::new(Mutex::new(None));
            st.last_job = Some(slot.clone());
            let out2 = out.clone();
            crate::bg::spawn(move || {
                let lb = read_last_named(&out2, &name);
                *slot.lock().unwrap() = Some(lb);
            });
        }
        let sp = snapshot_path(&out);
        let ss = mtime(&sp);
        if ss != st.snap_seen {
            st.snap_seen = ss;
            st.snap = std::fs::read_to_string(&sp).ok().and_then(|t| serde_json::from_str(&t).ok());
        }
    }
    if let Some(ed) = ed.as_deref() {
        let key = (ed.revision, ed.doc.changed_solid_count());
        if st.scan_rev != Some(key) && st.scanned.elapsed() > Duration::from_millis(1500) {
            let s = {
                let st = &mut *st;
                scan_cached(&ed.doc, &mut st.stats)
            };
            if st.snap_mem.is_none() && st.last.is_some() {
                st.snap_mem = Some(s.counts.clone());
            }
            st.scan = Some(s);
            st.scan_rev = Some(key);
            st.scanned = Instant::now();
        }
    }
    let rows = rows(st.last.as_deref(), st.scan.as_ref().map(|s| &s.counts), st.base());
    let mut chip = chip_cell().lock().unwrap();
    // a map as wide as the engine allows is not full: it grows up and down, so the width speaks only once it is over
    let worst = rows.iter().filter(|r| r.def.limit.is_some() && (r.def.id != "extents" || r.level == Level::Over)).max_by(|a, b| a.level.cmp(&b.level).then(a.pct().unwrap_or(0.0).total_cmp(&b.pct().unwrap_or(0.0))));
    if let Some(w) = worst.filter(|w| w.pct().is_some()) {
        chip.level = Some(w.level);
        chip.text = format!("Лимиты: {} {:.0}%", w.def.title.to_lowercase(), w.pct().unwrap_or(0.0) * 100.0);
        chip.tip = format!("Самый полный предел движка — {}: {}. Нажмите — все лимиты.", w.def.title, w.level.ru());
        if let Some(r) = rows.iter().find(|r| r.def.id == "extents" && r.level == Level::Close) {
            chip.tip.push_str(&format!("\nВширь карта во весь размер движка ({:.0}%): это не переполнение — новая земля ляжет ярусом ниже или выше.", r.pct().unwrap_or(0.0) * 100.0));
        }
        chip.over = rows.iter().filter(|r| r.level == Level::Over).map(|r| r.def.title.to_string()).collect();
    } else {
        chip.level = None;
    }
    if chip.open_req {
        chip.open_req = false;
        st.open = true;
    }
}

// ---------------------------------------------------------------- window

fn select_group(actions: &mut crate::actions::Actions, g: &Group) {
    let v = if g.brushes { json!({"cmd": "brush", "op": "select", "ids": g.ids}) } else { json!({"cmd": "select", "ids": g.ids, "exact": true}) };
    if let Ok(a) = serde_json::from_value::<crate::actions::Action>(v) {
        actions.push(a);
    }
    if !g.brushes {
        if let Ok(a) = serde_json::from_value::<crate::actions::Action>(json!({"cmd": "focus", "ids": g.ids})) {
            actions.push(a);
        }
    }
}

fn groups_for<'a>(d: &Def, scan: Option<&'a DocScan>, last: Option<&'a LastBuild>) -> (Vec<Group>, &'static str) {
    match d.attr {
        Attr::BrushCells => (scan.map(|s| s.cells.clone()).unwrap_or_default(), "где больше всего сторон блоков (по документу)"),
        Attr::DispCells => (scan.map(|s| s.disp_cells.clone()).unwrap_or_default(), "где больше всего полотен рельефа"),
        Attr::Props => (scan.map(|s| s.props.clone()).unwrap_or_default(), "какие модели стоят чаще всего"),
        Attr::Classes => match scan {
            Some(s) => (s.classes.clone(), "какие классы сущностей (по документу)"),
            None => (
                last.map(|b| b.classes.iter().take(10).map(|(c, n)| Group { label: c.clone(), amount: *n, ids: vec![], brushes: false }).collect()).unwrap_or_default(),
                "какие классы сущностей (по сборке)",
            ),
        },
        Attr::Details => (last.map(|b| b.details.iter().take(10).cloned().collect()).unwrap_or_default(), "какие модели травы (по сборке)"),
        Attr::None => (vec![], ""),
    }
}

fn window_system(mut contexts: EguiContexts, mut st: ResMut<LimitsState>, mut actions: ResMut<crate::actions::Actions>, ui_state: Option<Res<crate::ui::UiState>>) -> Result {
    if !st.open {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?.clone();
    let mut open = st.open;
    let rows = rows(st.last.as_deref(), st.scan.as_ref().map(|s| &s.counts), st.base());
    let icons = ui_state.as_deref().map(|u| &u.icons);
    egui::Window::new("Лимиты движка").constrain_to(crate::ui::theme::work_rect()).open(&mut open).default_size(crate::ui::theme::fit_size([640.0, 560.0])).resizable(true).show(&ctx, |ui| {
        let last = st.last.clone();
        // where the numbers come from and what changed since: one framed section above the list
        let outer = ui;
        let mut about = form::begin(outer, icons, Some(crate::icons::Icon::Stats), "Откуда числа");
        let ui = &mut about.content_ui;
        ui.horizontal_wrapped(|ui| {
            match last.as_deref() {
                Some(b) if b.error.is_none() => {
                    let ago = b.when.and_then(|w| w.elapsed().ok()).map(|d| ago_ru(d)).unwrap_or_default();
                    ui.label(theme::dim(format!("«по сборке» — точно, из последней собранной карты {ago}")));
                }
                _ => {
                    ui.label(theme::dim("Сборки ещё не было — точных чисел нет, только оценка"));
                }
            }
        });
        let intro = ui.label(theme::faint(
            "«оценка сейчас» — по документу: сущности, модели, блоки и рельеф считаются почти точно; плоскости, вершины и грани — грубо, пропорционально сторонам блоков; швы, листья и свет — только после сборки.",
        ));
        theme::mark(ui.ctx(), "limits:intro", intro.rect);
        if let Some(r) = rows.iter().find(|r| r.def.id == "extents" && r.level == Level::Close) {
            let up = rows.iter().find(|r| r.def.id == "extents_z").and_then(|r| r.est.or(r.last)).unwrap_or(0.0);
            let free = (2.0 * 16_384.0 - 2.0 * up).max(0.0) / crate::tools::UNITS_PER_M as f64;
            let l = ui.label(egui::RichText::new(format!(
                "Вширь карта во весь размер движка ({:.0}%) — это не переполнение: вверх и вниз свободно ещё не меньше {:.0} м, туда ложатся новые земли ярусами («Добавить землю…»).",
                r.pct().unwrap_or(0.0) * 100.0,
                free
            )).color(theme::ACCENT));
            theme::mark(ui.ctx(), "limits:wide", l.rect);
        }
        if let (Some(n), Some(s)) = (st.scan.as_ref(), st.base()) {
            let d = |a: usize, b: usize| a as i64 - b as i64;
            let parts: Vec<String> = [
                (d(n.counts.static_props, s.static_props), "моделей"),
                (d(n.counts.entities, s.entities), "сущностей"),
                (d(n.counts.brushes, s.brushes), "блоков"),
                (d(n.counts.disp, s.disp), "полотен рельефа"),
            ]
            .iter()
            .filter(|(v, _)| *v != 0)
            .map(|(v, w)| format!("{}{} {w}", if *v > 0 { "+" } else { "" }, v))
            .collect();
            if !parts.is_empty() {
                ui.label(egui::RichText::new(format!("{}: {}", if st.snap.is_some() { "После сборки" } else { "С открытия редактора" }, parts.join(", "))).color(theme::ACCENT));
            }
        }
        if let Some(b) = st.scan.as_ref().map(|s| s.built.clone()).filter(|b| b.parts > 0) {
            let r = ui
                .add(egui::Label::new(theme::dim(format!("Из них постройки «Строить»: {} частей · {} блоков · {} сторон", b.parts, b.brushes, b.sides))).sense(egui::Sense::click()))
                .on_hover_text("Нажмите — выделить их блоки");
            theme::mark(ui.ctx(), "limits:built", r.rect);
            if r.clicked() {
                select_group(&mut actions, &Group { label: String::new(), amount: b.brushes, ids: b.solids.clone(), brushes: true });
            }
        }
        if let Some(b) = last.as_deref() {
            for n in &b.notes {
                ui.colored_label(theme::WARN, n);
            }
        }
        form::end(about, outer, "limits:about");
        let ui = outer;
        ui.horizontal(|ui| {
            ui.checkbox(&mut st.only_bad, "только близкие к пределу");
            let r = ui.button("Что тяжёлое…").on_hover_text("Какие постройки и материалы съедают пределы — с показом на карте");
            theme::mark(ui.ctx(), "limits:heavy", r.rect);
            if r.clicked() {
                crate::opt::open_window();
            }
        });
        let mut sorted: Vec<&Row> = rows.iter().filter(|r| !st.only_bad || r.level != Level::Ok).collect();
        sorted.sort_by(|a, b| b.level.cmp(&a.level).then(b.pct().unwrap_or(-1.0).total_cmp(&a.pct().unwrap_or(-1.0))));
        form::boxed(ui, icons, Some(crate::icons::Icon::Limits), "Пределы карты", "limits:list_box", |ui| {
            let sa = egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                for r in sorted {
                    row_ui(ui, &mut st, &mut actions, r);
                }
            });
            theme::mark(ui.ctx(), "limits:scroll", sa.inner_rect);
        });
    });
    st.open = open;
    Ok(())
}

fn ago_ru(d: Duration) -> String {
    let m = d.as_secs() / 60;
    if m < 1 {
        "только что".into()
    } else if m < 60 {
        format!("{m} мин назад")
    } else if m < 48 * 60 {
        format!("{} ч назад", m / 60)
    } else {
        format!("{} дн назад", m / 60 / 24)
    }
}

fn row_ui(ui: &mut egui::Ui, st: &mut LimitsState, actions: &mut crate::actions::Actions, r: &Row) {
    let d = r.def;
    let open = st.expanded == Some(d.id);
    ui.horizontal(|ui| {
        let title = egui::RichText::new(d.title).size(13.5).color(if r.level == Level::Ok { theme::TEXT } else { r.level.color() });
        if ui.add(egui::Label::new(title).sense(egui::Sense::click())).on_hover_text(d.what).clicked() {
            st.expanded = if open { None } else { Some(d.id) };
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let s = if d.id == "lighting" {
                ui.label(theme::faint("предел неизвестен"))
            } else {
                ui.label(egui::RichText::new(r.level.ru()).color(r.level.color()).size(12.0))
            };
            theme::mark(ui.ctx(), format!("limits:status:{}", d.id), s.rect);
        });
    });
    let frac = match (r.last.or(r.est), d.limit) {
        (Some(v), Some(l)) => Some((v / l as f64) as f32),
        _ => None,
    };
    if let Some(f) = frac {
        ui.add(egui::ProgressBar::new(f.min(1.0)).fill(r.level.color()).desired_height(8.0));
    }
    ui.horizontal_wrapped(|ui| {
        let lim = match (d.limit, proven_up_to(d)) {
            (Some(l), _) => fmt_val(l as f64, d.unit),
            (None, Some(p)) => format!("неизвестен, проверено до {}", fmt_val(p as f64, d.unit)),
            (None, None) => "без предела".into(),
        };
        if d.id == "lighting" {
            if let Some(last) = r.last {
                ui.label(format!("По сборке {}", fmt_val(last, d.unit)));
                if let Some(delta) = r.est.map(|e| e - last).filter(|x| x.abs() >= 0.5) {
                    let sign = if delta > 0.0 { "+" } else { "−" };
                    ui.label(theme::faint(format!("· изменение от рельефа ≈ {sign}{}", fmt_val(delta.abs(), d.unit))));
                }
            } else {
                ui.label(theme::faint("Размер будет известен после сборки"));
            }
            return;
        }
        match r.last {
            Some(v) => {
                let pct = d.limit.map(|l| format!(" ({:.0}%)", v / l as f64 * 100.0)).unwrap_or_default();
                ui.label(egui::RichText::new(format!("по сборке {} / {lim}{pct}", fmt_val(v, d.unit))).size(12.5));
            }
            None => {
                ui.label(theme::faint(format!("по сборке — нет · предел {lim}")));
            }
        }
        match (r.est, d.est) {
            (Some(e), _) => {
                // the blanks of «· сейчас {}{}{}{}» stand side by side and reach the dictionary as one piece, which
                // no entry matches: each part is put into English on its own
                let tr = |s: String| crate::lang::tr(&s).into_owned();
                let delta = r.last.map(|l| e - l).filter(|x| x.abs() >= 0.5).map(|x| format!(" ({}{})", if x > 0.0 { "+" } else { "" }, tr(fmt_val(x, d.unit)))).unwrap_or_default();
                let pct = d.limit.map(|l| format!(" {:.0}%", e / l as f64 * 100.0)).unwrap_or_default();
                let rough = if d.est == Est::Scaled { format!("≈ {} ", tr("грубо".into())) } else { "≈ ".into() };
                ui.label(egui::RichText::new(format!("· сейчас {rough}{}{pct}{delta}", tr(fmt_val(e, d.unit)))).size(12.5).color(theme::TEXT_DIM));
            }
            (None, Est::Never) => {
                ui.label(theme::faint("· до сборки не оценить"));
            }
            (None, _) => {
                ui.label(theme::faint("· оценка после первой сборки"));
            }
        }
    });
    if open || r.level != Level::Ok && st.expanded.is_none() && r.level == Level::Over {
        egui::Frame::new().fill(theme::SURFACE).corner_radius(theme::RADIUS).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
            ui.label(egui::RichText::new(d.what).size(12.5));
            ui.label(egui::RichText::new(format!("Что делать: {}", d.advice)).size(12.5).color(theme::ACCENT));
            if d.id != "lighting" {
                ui.label(theme::faint(format!("Предел {}", d.proof.ru())));
            }
            let (groups, caption) = groups_for(d, st.scan.as_ref(), st.last.as_deref());
            if !groups.is_empty() {
                ui.label(theme::dim(format!("Больше всего едят — {caption}:")));
                for g in groups.iter().take(8) {
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(format!("{} — {}", g.label, fmt_n(g.amount as f64))).size(12.5));
                        if !g.ids.is_empty() && ui.small_button("выбрать").on_hover_text("Выделить эти вещи на карте").clicked() {
                            select_group(actions, g);
                        }
                    });
                }
            }
        });
    }
    ui.add_space(6.0);
}

// ---------------------------------------------------------------- control port

/// `{"cmd":"limits"}`: every limit with both numbers; `open` shows the window, `refresh` rereads the build.
pub fn action(world: &mut World, open: Option<bool>, refresh: bool, id: Option<String>) -> Result<Value, String> {
    let fresh = !world.contains_resource::<LimitsState>();
    if fresh {
        world.init_resource::<LimitsState>();
    }
    track_target(world);
    if refresh || fresh {
        let lb = target_of(world).map(|(out, name)| read_last_named(&out, &name));
        let mut st = world.resource_mut::<LimitsState>();
        st.last = lb.map(Arc::new);
        st.checked = Instant::now();
    }
    if world.get_resource::<Editor>().is_some() {
        let s = scan(&world.resource::<Editor>().doc);
        let mut st = world.resource_mut::<LimitsState>();
        if st.snap_mem.is_none() && st.last.is_some() {
            st.snap_mem = Some(s.counts.clone());
        }
        st.scan = Some(s);
    }
    if let Some(o) = open {
        world.resource_mut::<LimitsState>().open = o;
    }
    let st = world.resource::<LimitsState>();
    let rows = rows(st.last.as_deref(), st.scan.as_ref().map(|s| &s.counts), st.base());
    let one = |r: &Row| {
        let (groups, caption) = groups_for(r.def, st.scan.as_ref(), st.last.as_deref());
        json!({
            "id": r.def.id, "title": r.def.title, "limit": r.def.limit, "proven_up_to": proven_up_to(r.def), "source": r.def.proof.code(),
            "last_build": r.last, "estimate": r.est, "estimate_kind": match r.def.est { Est::Delta(_) => "delta", Est::Scaled => "scaled", Est::Never => "none", Est::Now(_) => "now" },
            "percent": r.pct().map(|p| (p * 1000.0).round() / 10.0), "level": r.level.code(),
            "what": r.def.what, "advice": r.def.advice,
            "top": {"by": caption, "groups": groups.iter().take(8).map(|g| json!({"label": g.label, "amount": g.amount, "ids": g.ids.len()})).collect::<Vec<_>>()},
        })
    };
    if let Some(id) = id {
        let r = rows.iter().find(|r| r.def.id == id).ok_or_else(|| format!("{id}: unknown limit; known: {}", DEFS.iter().map(|d| d.id).collect::<Vec<_>>().join(", ")))?;
        return Ok(one(r));
    }
    let last = st.last.as_deref();
    Ok(json!({
        "open": st.open,
        "bsp": last.map(|b| b.bsp.display().to_string()),
        "bsp_error": last.and_then(|b| b.error.clone()),
        "notes": last.map(|b| b.notes.clone()).unwrap_or_default(),
        "doc": st.scan.as_ref().map(|s| serde_json::to_value(&s.counts).unwrap_or(Value::Null)),
        "built": st.scan.as_ref().map(|s| serde_json::to_value(&s.built).unwrap_or(Value::Null)),
        "doc_at_build": st.base().map(|s| serde_json::to_value(s).unwrap_or(Value::Null)),
        "baseline": if st.snap.is_some() { "build" } else if st.snap_mem.is_some() { "editor_open" } else { "none" },
        "over": rows.iter().filter(|r| r.level == Level::Over).map(|r| r.def.id).collect::<Vec<_>>(),
        "close": rows.iter().filter(|r| r.level == Level::Close).map(|r| r.def.id).collect::<Vec<_>>(),
        "limits": rows.iter().map(one).collect::<Vec<_>>(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lighting_is_a_measurement_and_terrain_is_only_a_delta() {
        let mut last = LastBuild::default();
        last.values.insert("lighting", 42_045_352.0);
        let mut counts = DocCounts { disp_light: 3_639_232, ..Default::default() };
        let row = |now: &DocCounts, snap: Option<&DocCounts>| {
            rows(Some(&last), Some(now), snap).into_iter().find(|r| r.def.id == "lighting").unwrap()
        };
        let r = row(&counts, None);
        assert_eq!((r.level, r.last, r.est, r.pct()), (Level::Ok, Some(42_045_352.0), None, None));
        let base = counts.clone();
        counts.disp_light += 100;
        assert_eq!(row(&counts, Some(&base)).est, Some(42_045_452.0));
    }

    /// The largest new map: wide as the engine allows, so the width is close, but the height and the budgets are
    /// not, and the status bar speaks of the budgets.
    #[test]
    fn widest_map_is_not_full() {
        use crate::app::newmap::{MAX_SIDE, NewMapReq, Spec, vmf_text};
        let spec = Spec::of(&NewMapReq { width: Some(MAX_SIDE), length: Some(MAX_SIDE), ..Default::default() }).unwrap();
        let d = Doc::from_text("x.vmf".into(), vmf_text(&spec).unwrap()).unwrap();
        let c = scan(&d).counts;
        assert_eq!(c.disp, 62 * 62);
        assert_eq!(c.extent, 15_888);
        assert!(c.extent_z < 6_200, "{}", c.extent_z);
        // a ground this big is lit at 32: a square of 512 is 18 × 18 luxels of 4 bytes and the average
        assert_eq!(c.disp_light, 62 * 62 * (18 * 18 * 4 + 4));
        let r = rows(None, Some(&c), None);
        let get = |id: &str| r.iter().find(|r| r.def.id == id).unwrap().clone();
        assert_eq!(get("extents").level, Level::Close);
        assert_eq!(get("extents_z").level, Level::Ok);
        assert_eq!(get("lighting").level, Level::Ok);
        assert!(get("dispinfo").pct().unwrap() < 0.25);
        // Only a known limit can keep a new ground from fitting.
        let (k, by) = room_for(&r, [c.disp, c.disp_verts, c.disp_light]).unwrap();
        assert_eq!((k, by.id), (3, "dispinfo"));
        // «Большая» keeps the finer light
        let large = Spec::of(&NewMapReq { size: Some("large".into()), ..Default::default() }).unwrap();
        let d = Doc::from_text("x.vmf".into(), vmf_text(&large).unwrap()).unwrap();
        // 64 such squares built by vrad came to 296 192 bytes: 4 628 a square
        assert_eq!(scan(&d).counts.disp_light, 1024 * 4628);
    }

    #[test]
    fn levels_and_format() {
        assert_eq!(Level::of(64_959.0, Some(65_536)), Level::Close);
        assert_eq!(Level::of(65_537.0, Some(65_536)), Level::Over);
        assert_eq!(Level::of(10.0, None), Level::Ok);
        assert_eq!(fmt_n(65536.0), "65\u{202f}536");
        assert_eq!(fmt_n(999.0), "999");
    }

    #[test]
    fn log_notes() {
        let mut lb = LastBuild::default();
        read_log(&mut lb, "Reduced planes from 82356 to 43430\nt-junctions limit! (3303/32768 primitives, 70123/65536 indices)\n");
        assert_eq!(lb.tjunc_wanted, Some(70123));
        assert_eq!(lb.notes.len(), 2);
        let r = rows(Some(&lb), None, None);
        let p = r.iter().find(|r| r.def.id == "primindices").unwrap();
        assert_eq!(p.level, Level::Over);
    }

    #[test]
    fn delta_estimate() {
        let mut lb = LastBuild::default();
        lb.values.insert("static_props", 8974.0);
        lb.values.insert("planes", 40000.0);
        let snap = DocCounts { static_props: 9000, sides: 1000, ..Default::default() };
        let now = DocCounts { static_props: 9212, sides: 1100, ..Default::default() };
        let r = rows(Some(&lb), Some(&now), Some(&snap));
        let sp = r.iter().find(|r| r.def.id == "static_props").unwrap();
        assert_eq!(sp.est, Some(9186.0));
        let pl = r.iter().find(|r| r.def.id == "planes").unwrap();
        assert_eq!(pl.est, Some(44000.0));
    }

    #[test]
    fn disp_estimate() {
        // power 3: 81 vertices and 128 triangles, as vbsp++ wrote them for scripts/checks/disp_rules.py
        let t = "side\n{\ndispinfo\n{\n\t\"power\" \"3\"\n}\n}\nside\n{\ndispinfo\n{\n\t\"power\" \"2\"\n}\n}\n";
        assert_eq!(disp_size(t), (81 + 25, 128 + 32));
        let mut lb = LastBuild::default();
        lb.values.insert("dispverts", 1000.0);
        let now = DocCounts { disp_verts: 1081, ..Default::default() };
        let r = rows(Some(&lb), Some(&now), Some(&DocCounts { disp_verts: 1000, ..Default::default() }));
        assert_eq!(r.iter().find(|r| r.def.id == "dispverts").unwrap().est, Some(1081.0));
        // a count saved before vertices were counted gives no estimate
        let old: DocCounts = serde_json::from_str(r#"{"entities":1,"static_props":0,"brushes":0,"sides":0,"disp":5,"entdata":0,"models":1}"#).unwrap();
        let r = rows(Some(&lb), Some(&now), Some(&old));
        assert_eq!(r.iter().find(|r| r.def.id == "dispverts").unwrap().est, None);
    }

    #[test]
    fn solid_parse() {
        let t = "solid\n{\n\"id\" \"1\"\nside\n{\n\"plane\" \"(0 0 0) (10 0 0) (10 10 0)\"\n}\nside\n{\n\"plane\" \"(0 0 8) (10 0 8) (10 10 8)\"\n}\n}\n";
        let (s, d, c) = solid_stats(t);
        assert_eq!((s, d), (2, 0));
        assert!((c[2] - 4.0).abs() < 1e-9);
    }
}
