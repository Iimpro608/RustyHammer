//! «Что тяжёлое»: what makes the map heavy, from the last compiled BSP traced back to the document,
//! with the hot faces drawn over the 3D view.

pub mod cost;
pub mod detail;
pub mod disp;
pub mod fade;
pub mod fix;
pub mod hidden;
pub mod lod;
pub mod nav;
pub mod overlap;
pub mod portal;
pub mod props;
pub mod summary;
pub mod heavy;

use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Instant, SystemTime};

use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiPrimaryContextPass, egui};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::doc::SolidOwner;
use crate::editor::Editor;
use crate::limits::fmt_n;
use crate::scene::to_bevy;
use crate::ui::theme;
use heavy::{Piece, Report};

/// What a row is measured by.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Measure {
    Seams,
    Faces,
    Brushes,
    Planes,
}

impl Measure {
    pub const ALL: [Measure; 4] = [Measure::Seams, Measure::Faces, Measure::Brushes, Measure::Planes];
    pub fn code(self) -> &'static str {
        match self {
            Measure::Seams => "tj",
            Measure::Faces => "faces",
            Measure::Brushes => "brushes",
            Measure::Planes => "planes",
        }
    }
    fn title(self) -> &'static str {
        match self {
            Measure::Seams => "Швы",
            Measure::Faces => "Грани",
            Measure::Brushes => "Блоки",
            Measure::Planes => "Плоскости",
        }
    }
    /// `v` with its word: «24 шва», «1 200 граней».
    fn amount(self, v: f64) -> String {
        let n = v.max(0.0).round() as usize;
        let w = match self {
            Measure::Seams => crate::names::plural(n, "шов", "шва", "швов"),
            Measure::Faces => crate::names::plural(n, "грань", "грани", "граней"),
            Measure::Brushes => crate::names::plural(n, "блок", "блока", "блоков"),
            Measure::Planes => crate::names::plural(n, "плоскость", "плоскости", "плоскостей"),
        };
        format!("{} {w}", fmt_n(v))
    }
    fn limit(self) -> f64 {
        match self {
            Measure::Seams | Measure::Faces | Measure::Planes => 65_536.0,
            // the compiler's 131 072 sides at six a block
            Measure::Brushes => 21_845.0,
        }
    }
    fn what(self) -> &'static str {
        match self {
            Measure::Seams => "Где угол одного блока касается ребра другого, компилятор латает щель: всю грань режет на треугольники. Чем больше таких касаний на грани, тем дороже. Предел — 65 536; сверх него в игре видны щели.",
            Measure::Faces => "Видимые грани после резки. Каждая грань — отдельный кусок освещения и отрисовки.",
            Measure::Brushes => "Блоки документа. Мировые (не func_detail) ещё и режут дерево видимости.",
            Measure::Planes => "Разные плоскости сторон. Косые и повёрнутые блоки дают новые.",
        }
    }
    fn of(self, p: &Piece) -> f64 {
        match self {
            Measure::Seams => p.cost.tj,
            Measure::Faces => p.cost.faces,
            Measure::Brushes => p.cost.brushes as f64,
            Measure::Planes => p.cost.planes as f64,
        }
    }
    fn parse(s: &str) -> Option<Measure> {
        Measure::ALL.into_iter().find(|m| m.code() == s)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum View {
    Things,
    Materials,
}

/// A row as the window and the control port show it.
#[derive(Clone, Debug)]
pub struct Row {
    pub title: String,
    pub sub: String,
    pub piece: usize,
}

#[derive(Resource)]
pub struct OptState {
    pub open: bool,
    pub measure: Measure,
    pub view: View,
    pub heat: bool,
    pub report: Option<Arc<Report>>,
    pub rows: Vec<Row>,
    pub mrows: Vec<Row>,
    pub error: Option<String>,
    pub bsp_when: Option<SystemTime>,
    pub bsp_area: bool,
    /// Models the build read last could not load, kept apart from the report: a build whose faces cannot be read
    /// still tells which models it lacks.
    pub lost: Vec<String>,
    job: Option<Arc<Mutex<Option<(Vec<String>, Result<Report, String>)>>>>,
    job_started: Option<Instant>,
    pub busy: bool,
    pub shown: Option<(bool, usize)>,
    fly: Option<(heavy::V3, heavy::V3)>,
    heat_built: Option<(usize, Option<(bool, usize)>)>,
    heat_ents: Vec<Entity>,
    heat_mat: Option<Handle<StandardMaterial>>,
    want: bool,
    pub fix: Option<fix::Fix>,
    fix_cmd: Option<FixCmd>,
    /// Pieces already made separate models since the last read of the build.
    pub done: Vec<usize>,
    pub note: Option<String>,
    /// «Модели» instead of the brush measures.
    pub models: bool,
    pub props: Vec<props::Row>,
    /// Per fix: the copies it would change and their triangles.
    pub pfix: Vec<(props::Kind, Vec<u64>, usize)>,
    props_rev: Option<u64>,
    pcmd: Option<props::Kind>,
    pub pnote: Option<String>,
    /// «Сделать LOD» panel of one model.
    pub lod: Option<lod::Lod>,
    lod_cmd: Option<FixCmd>,
    was_open: bool,
    /// «Облегчить рельеф» pressed.
    pub disp_cmd: bool,
    lod_tex: std::collections::HashMap<std::path::PathBuf, egui::TextureHandle>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum FixCmd {
    Check,
    Apply,
}

impl Default for OptState {
    fn default() -> Self {
        Self {
            open: false,
            measure: Measure::Seams,
            view: View::Things,
            heat: true,
            report: None,
            rows: Vec::new(),
            mrows: Vec::new(),
            error: None,
            bsp_when: None,
            bsp_area: false,
            lost: Vec::new(),
            job: None,
            job_started: None,
            busy: false,
            shown: None,
            fly: None,
            heat_built: None,
            heat_ents: Vec::new(),
            heat_mat: None,
            want: false,
            fix: None,
            fix_cmd: None,
            done: Vec::new(),
            note: None,
            models: false,
            props: Vec::new(),
            pfix: Vec::new(),
            props_rev: None,
            pcmd: None,
            pnote: None,
            lod: None,
            lod_cmd: None,
            was_open: false,
            disp_cmd: false,
            lod_tex: Default::default(),
        }
    }
}

fn open_cell() -> &'static Mutex<bool> {
    static C: OnceLock<Mutex<bool>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(false))
}

/// Opens the window (from «Ещё», the limits window or the command palette).
pub fn open_window() {
    *open_cell().lock().unwrap() = true;
}

static MODELS_REQ: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static SHOWN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Opens the window on «Модели» (from the build window's line about models the build lost).
pub fn open_models() {
    MODELS_REQ.store(true, std::sync::atomic::Ordering::Relaxed);
    open_window();
}

/// The window is on screen: the build window moves aside for it.
pub fn shown() -> bool {
    SHOWN.load(std::sync::atomic::Ordering::Relaxed)
}

pub fn add(app: &mut App) {
    app.init_resource::<OptState>().add_systems(Update, (forget_other_map, drive).chain()).add_systems(EguiPrimaryContextPass, window_system);
    hidden::add(app);
    overlap::add(app);
    detail::add(app);
    portal::add(app);
    fade::add(app);
    nav::add(app);
    summary::add(app);
}

/// On another map nothing read, measured or checked for the last one is shown or can be applied; the window stays
/// as it was set (open, measure, view) and reads the new map's build.
fn forget_other_map(world: &mut World, mut seen: Local<Option<u64>>) {
    let Some(e) = world.get_resource::<Editor>().map(|e| e.doc.opened) else { return };
    if *seen == Some(e) {
        return;
    }
    let first = seen.is_none();
    *seen = Some(e);
    if first {
        return;
    }
    hidden::forget();
    overlap::forget();
    detail::forget();
    fade::forget();
    portal::forget();
    nav::forget();
    summary::forget();
    let old = {
        let mut st = world.resource_mut::<OptState>();
        let keep = OptState {
            open: st.open,
            measure: st.measure,
            view: st.view,
            heat: st.heat,
            models: st.models,
            heat_mat: st.heat_mat.take(),
            lod_tex: std::mem::take(&mut st.lod_tex),
            want: st.open,
            ..Default::default()
        };
        std::mem::replace(&mut *st, keep).heat_ents
    };
    for ent in old {
        if let Ok(em) = world.get_entity_mut(ent) {
            em.despawn();
        }
    }
}

/// The newest build of any mode: draft and full compile into out/, the area build into out/area/.
fn bsp_path(world: &World) -> std::path::PathBuf {
    // any other map builds into its project's output under its own name
    if crate::app::is_plain(world) {
        if let Some((l, _)) = crate::plainbuild::current(world) {
            let map = &world.resource::<Editor>().doc.path;
            let name = map.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "map".into());
            return crate::plainbuild::out_dir(&l, map).join(format!("{name}.bsp"));
        }
    }
    let out = crate::limits::out_dir(&world.resource::<crate::AppPaths>().0);
    let name = format!("{}.bsp", crate::limits::TEST_NAME);
    let all = [out.join(&name), out.join("area").join(&name), out.join("final").join(&name), out.join("area/final").join(&name)];
    all.iter()
        .filter_map(|p| Some((std::fs::metadata(p).and_then(|m| m.modified()).ok()?, p)))
        .max_by_key(|(t, _)| *t)
        .map(|(_, p)| p.clone())
        .unwrap_or_else(|| all[0].clone())
}

const NO_BUILD: &str = "собранной карты нет";

fn read_error_ru(e: &str) -> String {
    if e.contains("os error 2") || e.contains("os error 3") {
        NO_BUILD.into()
    } else if e.contains("os error 32") || e.contains("os error 33") {
        "файл карты занят сборкой".into()
    } else {
        format!("файл карты не читается ({e})")
    }
}

fn solids_of(ed: &Editor) -> Vec<heavy::SolidIn> {
    let doc = &ed.doc;
    let class_of = |o: &SolidOwner| -> (u64, String) {
        match o {
            SolidOwner::World => (0, "worldspawn".into()),
            SolidOwner::Entity(id) => (*id, doc.get(*id).map(|e| e.class().to_string()).unwrap_or_default()),
            SolidOwner::New { id, kv, .. } => (*id, kv.iter().find(|(k, _)| k.eq_ignore_ascii_case("classname")).map(|(_, v)| v.clone()).unwrap_or_default()),
        }
    };
    doc.solids()
        .filter_map(|(id, o)| {
            let text = doc.solid(id)?.to_string();
            let (owner, class) = class_of(o);
            Some(heavy::SolidIn { id, owner, class, text })
        })
        .collect()
}

const LOST_MARK: &str = "Failed to load studio model:";
/// The rule that opens a record in the log the compilers append to; the one under the command line is shorter.
const LOG_RULE: &str = "============================================================";

/// The map a vbsp log was written for: the stem of the .vmf on its «Loading» line.
fn vbsp_log_map(text: &str) -> Option<&str> {
    let l = text.lines().find_map(|l| l.trim().strip_prefix("Loading "))?;
    let file = l.trim().rsplit(['\\', '/']).next()?;
    file.len().checked_sub(4).filter(|&n| file.is_char_boundary(n) && file[n..].eq_ignore_ascii_case(".vmf")).map(|n| &file[..n])
}

/// The compiler's own text of the vbsp run that wrote the map in `dir`. A plain map's build keeps it as
/// `<name>.vbsp.log` when it publishes the map. Otherwise `vbsp.log`, which every build in the folder rewrites,
/// when it was written for this map: nothing if it is newer than the map (a later run that left no map says
/// nothing about this one). Else the last vbsp record of `<name>.log`.
fn vbsp_record(dir: &std::path::Path, raw: &std::path::Path) -> Option<String> {
    let read = |p: &std::path::Path| std::fs::read(p).ok().map(|b| String::from_utf8_lossy(&b).into_owned());
    let stem = raw.file_stem()?.to_string_lossy().to_string();
    if let Some(t) = read(&dir.join(crate::plainbuild::vbsp_log_name(&stem))) {
        return Some(t);
    }
    let when = |p: &std::path::Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    let own = dir.join("vbsp.log");
    if let Some(text) = read(&own).filter(|text| vbsp_log_map(text).is_some_and(|m| m.eq_ignore_ascii_case(&stem))) {
        let later = when(&own).zip(when(raw)).and_then(|(t, b)| t.duration_since(b).ok()).is_some_and(|d| d.as_secs() > 5);
        return if later { None } else { Some(text) };
    }
    let all = std::fs::read(dir.join(format!("{stem}.log"))).ok()?;
    let all = String::from_utf8_lossy(&all);
    // (start, written by vbsp): after the rule come the date and the command line
    let mut recs: Vec<(usize, bool)> = Vec::new();
    let mut at = 0;
    for l in all.split_inclusive('\n') {
        if l.starts_with(LOG_RULE) {
            let cmd = all[at + l.len()..].lines().nth(1).unwrap_or("").to_ascii_lowercase();
            let exe = cmd.split(".exe").next().unwrap_or("").rsplit(['\\', '/']).next().unwrap_or("").to_string();
            recs.push((at, exe.contains("vbsp")));
        }
        at += l.len();
    }
    let k = recs.iter().rposition(|r| r.1)?;
    let end = recs.get(k + 1).map_or(all.len(), |r| r.0);
    Some(all[recs[k].0..end].to_string())
}

/// Models the finished build at `bsp` could not load, for the build window; read off the main thread.
pub fn lost_of(bsp: &std::path::Path) -> Vec<String> {
    crate::bsp::Bsp::read(bsp).map(|b| lost_models(bsp, &placed_models(bsp, &b))).unwrap_or_default()
}

/// Water of the finished build at `bsp` that the game will not treat as water (`Bsp::dry_water`); the plain copy
/// one folder up when the packed one has its lumps compressed. Read off the main thread.
pub fn dry_water_of(bsp: &std::path::Path) -> Vec<([f32; 3], [f32; 3])> {
    let raw = bsp.parent().filter(|d| d.ends_with("final")).and_then(|d| Some(d.parent()?.join(bsp.file_name()?)));
    std::iter::once(bsp.to_path_buf()).chain(raw).find_map(|p| crate::bsp::Bsp::read(&p).ok().and_then(|b| b.dry_water())).unwrap_or_default()
}

/// Models the build that wrote `bsp` could not load: vbsp drops their static copies and still finishes. Only the
/// run that made this map counts, and only models the map really lacks (`placed` is its static prop list).
fn lost_models(bsp: &std::path::Path, placed: &[String]) -> Vec<String> {
    let Some(mut dir) = bsp.parent() else { return vec![] };
    let mut raw = bsp.to_path_buf();
    if dir.ends_with("final") {
        if let (Some(up), Some(name)) = (dir.parent(), bsp.file_name()) {
            dir = up;
            if up.join(name).is_file() {
                raw = up.join(name);
            }
        }
    }
    let Some(text) = vbsp_record(dir, &raw) else { return vec![] };
    let mut out: Vec<String> = Vec::new();
    for l in text.lines() {
        if let Some(at) = l.find(LOST_MARK) {
            let m = l[at + LOST_MARK.len()..].trim().to_ascii_lowercase().replace('\\', "/");
            if !m.is_empty() && !out.contains(&m) && !placed.contains(&m) {
                out.push(m);
            }
        }
    }
    out
}

/// Static prop models of the build of `bsp`. The packed copy may hold the list compressed; the map the compilers
/// left one folder up has the same list plain.
fn placed_models(bsp: &std::path::Path, read: &crate::bsp::Bsp) -> Vec<String> {
    if let Some(p) = read.static_props() {
        return p.names;
    }
    let raw = bsp.parent().filter(|d| d.ends_with("final")).and_then(|d| Some(d.parent()?.join(bsp.file_name()?)));
    raw.and_then(|r| crate::bsp::Bsp::read(&r).ok()).and_then(|b| b.static_props()).map(|p| p.names).unwrap_or_default()
}

/// The packed copy of a full build has its lumps compressed; the map the compilers left one folder up is the
/// same build while it is not newer than that copy.
fn same_build_raw(bsp: &std::path::Path) -> Option<std::path::PathBuf> {
    let raw = bsp.parent().filter(|d| d.ends_with("final"))?.parent()?.join(bsp.file_name()?);
    let when = |p: &std::path::Path| std::fs::metadata(p).and_then(|m| m.modified()).ok();
    (when(&raw)? <= when(bsp)?).then_some(raw)
}

/// The build at `path` as the window shows it: the models it could not load, and its faces measured.
fn read_build(path: &std::path::Path, solids: &[heavy::SolidIn]) -> (Vec<String>, Result<Report, String>) {
    let b = match crate::bsp::Bsp::read(path) {
        Ok(b) => b,
        Err(e) => return (Vec::new(), Err(e)),
    };
    let lost = lost_models(path, &placed_models(path, &b));
    let faces = heavy::read_faces(&b).or_else(|e| match same_build_raw(path) {
        Some(raw) => heavy::read_faces(&crate::bsp::Bsp::read(&raw)?),
        None => Err(e),
    });
    (lost, faces.map(|f| heavy::analyse(f, solids)))
}

/// Starts reading the last build in the background.
fn start(world: &mut World) {
    if world.resource::<OptState>().job.is_some() {
        return;
    }
    let Some(ed) = world.get_resource::<Editor>() else {
        world.resource_mut::<OptState>().error = Some("карта ещё не открыта".into());
        return;
    };
    let solids = solids_of(ed);
    let path = bsp_path(world);
    let when = std::fs::metadata(&path).and_then(|m| m.modified()).ok();
    let area = path.components().any(|c| c.as_os_str() == "area");
    let slot = Arc::new(Mutex::new(None));
    let s2 = slot.clone();
    let spawned = std::thread::Builder::new().name("wfedit-heavy".into()).spawn(move || {
        *s2.lock().unwrap() = Some(read_build(&path, &solids));
    });
    let mut st = world.resource_mut::<OptState>();
    if spawned.is_ok() {
        st.job = Some(slot);
        st.job_started = Some(Instant::now());
        st.busy = true;
        st.bsp_when = when;
        st.bsp_area = area;
        st.error = None;
    }
}

fn finish(world: &mut World) {
    let Some(job) = world.resource::<OptState>().job.clone() else { return };
    let Some((lost, r)) = job.lock().unwrap().take() else { return };
    let places = places(world);
    let mut st = world.resource_mut::<OptState>();
    st.job = None;
    st.busy = false;
    st.lost = lost;
    match r {
        Ok(rep) => {
            crate::wlog!(
                "что тяжёлое: {} граней, швы {} (без граней {}), прослежено до блоков {:.0}, кусков {}, за {:.1} с",
                rep.faces,
                rep.tj_lump,
                rep.tj_orphan,
                rep.tj_faces as f64 - rep.tj_untraced,
                rep.pieces.len(),
                st.job_started.map(|t| t.elapsed().as_secs_f32()).unwrap_or(0.0)
            );
            st.rows = rep.pieces.iter().enumerate().map(|(i, p)| Row { title: title(p), sub: sub(p, &places), piece: i }).collect();
            st.mrows = rep.materials.iter().enumerate().map(|(i, p)| Row { title: p.mats.first().map(|m| m.0.clone()).unwrap_or_default(), sub: format!("{} · {}", mat_words(p.mats.first().map(|m| m.0.as_str()).unwrap_or("")), names_faces(p.cost.faces)), piece: i }).collect();
            st.report = Some(Arc::new(rep));
            st.heat_built = None;
            st.shown = None;
            st.fix = None;
            st.done.clear();
            st.note = None;
        }
        Err(e) => {
            crate::wlog!("что тяжёлое: {e}");
            // a list from a build that is gone would point at faces that no longer exist
            st.error = Some(e);
            st.report = None;
            st.rows.clear();
            st.mrows.clear();
            st.shown = None;
            st.fix = None;
            st.done.clear();
            st.note = None;
        }
    }
}

fn names_faces(n: f64) -> String {
    crate::names::count(n.round() as usize, "грань", "грани", "граней")
}

fn places(world: &World) -> Vec<(String, [f32; 2])> {
    world
        .get_resource::<crate::Places>()
        .map(|p| p.0.iter().map(|(k, at, _)| (crate::place_label(k).to_string(), [at[0], at[1]])).collect())
        .unwrap_or_default()
}

/// A plain word for what a material looks like.
pub fn mat_words(m: &str) -> &'static str {
    let m = m.to_ascii_lowercase();
    let has = |w: &[&str]| w.iter().any(|x| m.contains(x));
    if has(&["beam"]) {
        "балки"
    } else if has(&["shingle", "roof", "thatch"]) {
        "кровля"
    } else if has(&["water"]) {
        "вода"
    } else if has(&["brick"]) {
        "кирпич"
    } else if has(&["metal"]) {
        "металл"
    } else if has(&["wood", "plank", "board"]) {
        "дерево"
    } else if has(&["plaster", "marketwall", "concrete"]) {
        "штукатурка"
    } else if has(&["rock", "cliff", "cave"]) {
        "скала"
    } else if has(&["stone", "cble", "cobble", "castle", "wall"]) {
        "камень"
    } else if has(&["field", "grass", "dirt", "ground", "mud", "sand"]) {
        "земля"
    } else {
        "разное"
    }
}

fn title(p: &Piece) -> String {
    let mut words: Vec<&str> = Vec::new();
    for (m, _) in p.mats.iter().take(4) {
        let w = mat_words(m);
        if !words.contains(&w) && words.len() < 2 {
            words.push(w);
        }
    }
    let what = if words.is_empty() { "служебные блоки".to_string() } else { words.join(", ") };
    let head = if p.kind == "area" {
        "Часть большого"
    } else if p.world * 2 > p.cost.brushes {
        "Мировые блоки"
    } else if p.cost.brushes >= 8 {
        "Постройка"
    } else {
        "Блоки"
    };
    format!("{head}: {what}")
}

fn sub(p: &Piece, places: &[(String, [f32; 2])]) -> String {
    let c = [(p.lo[0] + p.hi[0]) * 0.5, (p.lo[1] + p.hi[1]) * 0.5];
    let near = places
        .iter()
        .map(|(n, at)| (n, ((at[0] as f64 - c[0]).powi(2) + (at[1] as f64 - c[1]).powi(2)).sqrt()))
        .min_by(|a, b| a.1.total_cmp(&b.1));
    // 1 unit = 1.905 cm
    let place = match near {
        Some((n, d)) if d < 6000.0 => format!("у «{n}», {} м", (d * 0.01905).round()),
        _ => format!("x {} y {}", fmt_n(c[0]), fmt_n(c[1])),
    };
    let mut s = format!("{} · {place}", crate::names::count(p.cost.brushes, "блок", "блока", "блоков"));
    if p.same > 0 {
        s += &format!(" · ещё {} таких же", p.same);
    }
    if p.world > 0 && p.world * 2 <= p.cost.brushes {
        s += &format!(" · мировых {}", p.world);
    }
    s
}

fn drive(world: &mut World) {
    if std::mem::take(&mut *open_cell().lock().unwrap()) {
        let mut st = world.resource_mut::<OptState>();
        st.open = true;
        if MODELS_REQ.swap(false, std::sync::atomic::Ordering::Relaxed) {
            st.models = true;
        }
    }
    let (open, have, busy, mut want) = {
        let st = world.resource::<OptState>();
        (st.open, st.report.is_some(), st.job.is_some(), st.want)
    };
    // reopened after the build was redone or deleted: read it again
    if open && !world.resource::<OptState>().was_open && (have || world.resource::<OptState>().error.is_some()) && !busy {
        let now = std::fs::metadata(bsp_path(world)).and_then(|m| m.modified()).ok();
        want |= now != world.resource::<OptState>().bsp_when;
    }
    world.resource_mut::<OptState>().was_open = open;
    if open && !busy && (!have && world.resource::<OptState>().error.is_none() || want) && world.contains_resource::<Editor>() {
        world.resource_mut::<OptState>().want = false;
        start(world);
    }
    finish(world);
    run_fix(world);
    run_props(world);
    run_lod(world);
    let dialog = world.get_resource::<crate::buildjob::BuildUi>().is_some_and(|b| b.dialog);
    disp::refresh(world, world.resource::<OptState>().open || dialog);
    if std::mem::take(&mut world.resource_mut::<OptState>().disp_cmd) {
        let r = disp::apply(world);
        let note = match r {
            Ok(n) => {
                crate::wlog!("рельеф: проще {n} участков");
                format!("Сделано: {} рельефа проще. Отменить — {}. Новые цифры будут после сборки.", crate::names::count(n, "участок", "участка", "участков"), crate::cmds::kt(crate::cmds::Cmd::Undo))
            }
            Err(e) => format!("Не сделано: {e}"),
        };
        world.resource_mut::<OptState>().note = Some(note.clone());
        if let Some(mut a) = world.get_resource_mut::<crate::actions::Actions>() {
            a.last_ui = Some(note);
        }
    }
    if let Some((lo, hi)) = world.resource_mut::<OptState>().fly.take() {
        let _ = focus_box(world, lo, hi);
    }
    heat(world);
}

/// The «Модели» list and its fixes: counted again after each edit, applied as one undo step.
fn run_props(world: &mut World) {
    let (open, on, cmd, seen) = {
        let st = world.resource::<OptState>();
        (st.open, st.models, st.pcmd, st.props_rev)
    };
    if !open || !on {
        return;
    }
    let Some(rev) = world.get_resource::<Editor>().map(|e| e.revision) else { return };
    if cmd.is_none() && seen == Some(rev) {
        return;
    }
    let facts = props::facts(world);
    if let Some(k) = cmd {
        let list = props::changes(&world.resource::<Editor>().doc, &facts, k);
        let r = props::apply(world, k, list);
        let mut st = world.resource_mut::<OptState>();
        st.pcmd = None;
        st.pnote = Some(match r {
            Ok(n) => {
                crate::wlog!("модели: {} — {n}", k.title());
                format!("Сделано: «{}» — {}. Отменить — {}.", k.title(), crate::names::count(n, "копия", "копии", "копий"), crate::cmds::kt(crate::cmds::Cmd::Undo))
            }
            Err(e) => format!("Не сделано: {e}"),
        });
    }
    let Some(ed) = world.get_resource::<Editor>() else { return };
    let rev = ed.revision;
    let rows = props::rows(&ed.doc, &facts);
    let fixes: Vec<_> = props::Kind::ALL
        .into_iter()
        .map(|k| {
            let ch = props::changes(&ed.doc, &facts, k);
            let tris = ch.iter().filter_map(|(_, e)| e.get("model")).map(|m| facts.get(&m.to_ascii_lowercase().replace('\\', "/")).map(|f| f.tris).unwrap_or(0)).sum();
            (k, ch.into_iter().map(|c| c.0).collect(), tris)
        })
        .collect();
    let mut st = world.resource_mut::<OptState>();
    st.props = rows;
    st.pfix = fixes;
    st.props_rev = Some(rev);
}

fn run_lod(world: &mut World) {
    let Some(mut l) = world.resource_mut::<OptState>().lod.take() else { return };
    lod::poll(&mut l);
    let cmd = world.resource_mut::<OptState>().lod_cmd.take();
    let mut keep = true;
    match cmd {
        Some(FixCmd::Check) if l.running().is_none() => {
            if let Err(e) = lod::start(world, &mut l) {
                l.made = Some(Err(e));
            }
        }
        Some(FixCmd::Apply) if l.running().is_none() => match lod::apply(world, &l) {
            Ok(n) => {
                let m = l.made.as_ref().and_then(|r| r.as_ref().ok()).map(|m| m.model.clone()).unwrap_or_default();
                crate::wlog!("LOD: {n} копий → {m}");
                world.resource_mut::<OptState>().pnote = Some(format!(
                    "Сделано: {} теперь с LOD ({m}). Отменить — {}; файл модели останется в «Ресурсах» среди неиспользуемых.",
                    crate::names::count(n, "копия", "копии", "копий"),
                    crate::cmds::kt(crate::cmds::Cmd::Undo)
                ));
                keep = false;
            }
            Err(e) => {
                crate::wlog!("LOD: не поставлен: {e}");
                world.resource_mut::<OptState>().pnote = Some(format!("Не поставлено: {e}"));
            }
        },
        _ => {}
    }
    if keep {
        world.resource_mut::<OptState>().lod = Some(l);
    }
}

fn run_fix(world: &mut World) {
    let Some(mut f) = world.resource_mut::<OptState>().fix.take() else { return };
    fix::poll(&mut f);
    let cmd = world.resource_mut::<OptState>().fix_cmd.take();
    let mut keep = true;
    match cmd {
        Some(FixCmd::Check) if f.checking().is_none() => {
            if let Err(e) = fix::start_check(world, &mut f) {
                f.checked = Some(Err(e));
            }
        }
        Some(FixCmd::Apply) if f.checking().is_none() => match fix::ready(&f, world.resource::<Editor>().revision).and_then(|_| fix::apply(world, &f.ids)) {
            Ok(n) => {
                crate::wlog!("отдельной моделью: {n} блоков");
                let mut st = world.resource_mut::<OptState>();
                st.done.push(f.piece);
                st.note = Some(format!(
                    "Сделано: {} теперь отдельная модель. Отменить — {}. Новые цифры будут после сборки.",
                    crate::names::count(n, "блок", "блока", "блоков"),
                    crate::cmds::kt(crate::cmds::Cmd::Undo)
                ));
                keep = false;
            }
            Err(e) => {
                crate::wlog!("отдельной моделью: не применено: {e}");
                world.resource_mut::<OptState>().note = Some(format!("Не применено: {e}"));
            }
        },
        _ => {}
    }
    if keep {
        world.resource_mut::<OptState>().fix = Some(f);
    }
}

/// Camera on a box of the map, looking down at it from the current side.
fn focus_box(world: &mut World, lo: heavy::V3, hi: heavy::V3) -> Result<Value, String> {
    let a = Vec3::from_array(to_bevy(lo));
    let b = Vec3::from_array(to_bevy(hi));
    let (l, h) = (a.min(b), a.max(b));
    let c = (l + h) * 0.5;
    let r = ((h - l).length() * 0.5).max(64.0);
    let (cam, tf) = crate::actions::main_cam_pub(world).ok_or("no camera")?;
    let mut dir = tf.forward().as_vec3();
    if dir.y > -0.35 {
        dir = Vec3::new(dir.x, 0.0, dir.z).normalize_or(Vec3::NEG_Z) * 0.85 + Vec3::new(0.0, -0.53, 0.0);
        dir = dir.normalize();
    }
    let eye = c - dir * (r * 2.2);
    let mut tf2 = tf;
    let pitch = -dir.y.asin().to_degrees();
    let yaw = (-dir.z).atan2(dir.x).to_degrees();
    world.resource_scope(|_, mut ctl: Mut<crate::CamCtl>| crate::place_camera(&mut tf2, &mut ctl, eye, pitch, yaw));
    world.entity_mut(cam).insert(tf2);
    Ok(json!({"eye": crate::scene::to_source(eye)}))
}

/// Lift of the heat faces off the surface they cover, units.
const HEAT_LIFT: f32 = 0.6;

#[derive(Component)]
pub struct HeatFace;

fn heat_color(t: f32) -> [f32; 4] {
    let t = t.clamp(0.0, 1.0).sqrt();
    [1.0, 0.86 - 0.7 * t, 0.25 - 0.15 * t, 0.42 + 0.33 * t]
}

fn heat(world: &mut World) {
    let (on, key) = {
        let st = world.resource::<OptState>();
        let on = st.open && st.heat && st.report.is_some();
        (on, st.report.as_ref().map(|r| (Arc::as_ptr(r) as usize, st.shown)))
    };
    let built = world.resource::<OptState>().heat_built;
    if on && built == key {
        return;
    }
    if !on && built.is_none() && world.resource::<OptState>().heat_ents.is_empty() {
        return;
    }
    let old = std::mem::take(&mut world.resource_mut::<OptState>().heat_ents);
    for e in old {
        if let Ok(e) = world.get_entity_mut(e) {
            e.despawn();
        }
    }
    world.resource_mut::<OptState>().heat_built = None;
    if !on {
        return;
    }
    let Some(rep) = world.resource::<OptState>().report.clone() else { return };
    let shown = world.resource::<OptState>().shown;
    let mut mark = vec![false; rep.bsp.faces.len()];
    if let Some((mat, i)) = shown {
        let list = if mat { rep.materials.get(i) } else { rep.pieces.get(i) };
        for &f in list.map(|p| p.faces.as_slice()).unwrap_or(&[]) {
            mark[f as usize] = true;
        }
    }
    // colours are relative to the busiest face: on a light map that paints harmless faces (the sky box) hot,
    // so there only what was asked for with «Показать» is drawn
    let light = (rep.tj_lump as f64).max(rep.faces as f64) / Measure::Seams.limit() < 0.5;
    let mut cells: std::collections::HashMap<(i32, i32), crate::scene::Acc> = std::collections::HashMap::new();
    for (fi, f) in rep.bsp.faces.iter().enumerate() {
        if f.tj == 0 || f.pts.len() < 3 || (light && !mark[fi]) {
            continue;
        }
        let p0 = [f.pts[0][0] as f64, f.pts[0][1] as f64, f.pts[0][2] as f64];
        let acc = cells.entry(crate::scene::cell_of(p0)).or_default();
        let base = acc.pos.len() as u32;
        let mut col = heat_color(rep.heat[fi]);
        // the shown thing stays bright, the rest of the map fades
        if shown.is_some() && !mark[fi] {
            col[3] *= 0.35;
        }
        let nb = to_bevy([f.n[0] as f64, f.n[1] as f64, f.n[2] as f64]);
        for p in &f.pts {
            let q = [p[0] + f.n[0] * HEAT_LIFT, p[1] + f.n[1] * HEAT_LIFT, p[2] + f.n[2] * HEAT_LIFT];
            acc.pos.push(to_bevy([q[0] as f64, q[1] as f64, q[2] as f64]));
            acc.nrm.push(nb);
            acc.uv.push([0.0, 0.0]);
            acc.col.push(col);
        }
        for k in 1..f.pts.len() as u32 - 1 {
            acc.idx.extend_from_slice(&[base, base + k, base + k + 1]);
        }
    }
    let mat = match world.resource::<OptState>().heat_mat.clone() {
        Some(m) => m,
        None => {
            let m = world.resource_mut::<Assets<StandardMaterial>>().add(StandardMaterial {
                base_color: Color::WHITE,
                unlit: true,
                alpha_mode: AlphaMode::Blend,
                double_sided: true,
                cull_mode: None,
                ..default()
            });
            world.resource_mut::<OptState>().heat_mat = Some(m.clone());
            m
        }
    };
    let mut ents = Vec::new();
    for (_, acc) in cells {
        let (mesh, aabb) = crate::render::make_world_mesh(acc.into_mesh(true));
        let h = world.resource_mut::<Assets<Mesh>>().add(mesh);
        ents.push(world.spawn((Mesh3d(h), MeshMaterial3d(mat.clone()), Transform::IDENTITY, aabb, HeatFace)).id());
    }
    let mut st = world.resource_mut::<OptState>();
    st.heat_ents = ents;
    st.heat_built = key;
}

fn ago_ru(t: Option<SystemTime>) -> String {
    let Some(d) = t.and_then(|w| w.elapsed().ok()) else { return String::new() };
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

/// The lump value of the last build for a measure.
fn total(rep: &Report, m: Measure, ed_brushes: usize) -> f64 {
    match m {
        Measure::Seams => rep.tj_lump as f64,
        Measure::Faces => rep.faces as f64,
        Measure::Brushes => ed_brushes as f64,
        Measure::Planes => rep.pieces.iter().map(|p| p.cost.planes as f64).sum(),
    }
}

fn show(st: &mut OptState, actions: &mut crate::actions::Actions, material: bool, i: usize) {
    let Some(rep) = st.report.clone() else { return };
    let Some(p) = (if material { rep.materials.get(i) } else { rep.pieces.get(i) }) else { return };
    st.shown = Some((material, i));
    st.fly = Some((p.lo, p.hi));
    if !p.solids.is_empty() {
        if let Ok(a) = serde_json::from_value::<crate::actions::Action>(json!({"cmd": "brush", "op": "select", "ids": p.solids})) {
            actions.push(a);
        }
    }
}

fn select_ids(actions: &mut crate::actions::Actions, ids: &[u64]) {
    for a in [json!({"cmd": "select", "ids": ids}), json!({"cmd": "focus", "ids": ids})] {
        if let Ok(a) = serde_json::from_value::<crate::actions::Action>(a) {
            actions.push(a);
        }
    }
}

fn model_name(path: &str) -> String {
    let file = path.rsplit('/').next().unwrap_or(path).trim_end_matches(".mdl");
    let folder = path.trim_start_matches("models/").rsplit_once('/').map(|(d, _)| d).unwrap_or("");
    if folder.is_empty() { file.to_string() } else { format!("{file}  ({folder})") }
}

/// «Модели»: the fixes for all copies at once, then the models that draw the most triangles.
fn models_ui(ui: &mut egui::Ui, st: &mut OptState, actions: &mut crate::actions::Actions) {
    ui.label(egui::RichText::new("Модели не считаются в пределах карты, но каждый их треугольник рисуется в кадре. Ниже — что можно облегчить для всех копий разом, затем самые тяжёлые модели.").size(12.5).color(theme::TEXT_DIM));
    if let Some(n) = &st.pnote {
        ui.label(egui::RichText::new(n).size(13.0).color(theme::AXIS[1]));
    }
    let lost = st.lost.clone();
    if !lost.is_empty() {
        let names = lost.iter().take(4).map(|m| model_name(m)).collect::<Vec<_>>().join(", ");
        let more = if lost.len() > 4 { format!(" и ещё {}", lost.len() - 4) } else { String::new() };
        let r = ui.label(
            egui::RichText::new(format!(
                "В последней сборке компилятор не нашёл файлы моделей: {names}{more}. Их копий в собранной карте нет — в игре они не появятся. Проверьте, что файлы этих моделей лежат в «Ресурсах» проекта, и соберите карту ещё раз. Не помогло — верните прежние модели ({}).",
                crate::cmds::kt(crate::cmds::Cmd::Undo)
            ))
            .size(13.0)
            .color(theme::WARN),
        );
        theme::mark(ui.ctx(), "opt:models:lost", r.rect);
    }
    if st.props_rev.is_none() {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(theme::dim("Считаю модели…"));
        });
        return;
    }
    let mut apply = None;
    let mut sel: Option<Vec<u64>> = None;
    let mut lod_open: Option<(String, bool)> = None;
    let mut lod_cmd: Option<Option<FixCmd>> = None;
    let lod_st = &st.lod;
    let lod_tex = &mut st.lod_tex;
    let has_models = st.props.iter().any(|r| r.tris > 0);
    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
        if !has_models {
            let r = ui.label(egui::RichText::new("На карте пока нет моделей — облегчать нечего.").size(13.0).color(theme::TEXT_DIM));
            theme::mark(ui.ctx(), "opt:models:none", r.rect);
            return;
        }
        if st.pfix.iter().all(|(_, ids, _)| ids.is_empty()) {
            ui.label(egui::RichText::new("Для всех копий разом менять нечего: дальность исчезания, тени и неподвижность уже в порядке.").size(13.0).color(theme::TEXT_DIM));
        }
        // a card with nothing to change is only noise
        for (kind, ids, tris) in st.pfix.iter().filter(|(_, ids, _)| !ids.is_empty()) {
            let fr = egui::Frame::new().fill(theme::SURFACE).corner_radius(theme::RADIUS).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(egui::RichText::new(kind.title()).size(14.5).color(theme::TEXT));
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let b = ui.add_enabled(!ids.is_empty(), egui::Button::new(egui::RichText::new("Применить").size(13.5)).min_size(egui::vec2(104.0, 30.0)));
                        theme::mark(ui.ctx(), format!("opt:prop:{}:apply", kind.code()), b.rect);
                        if b.on_hover_text(crate::cmds::fill("Одним шагом; отменить — {key:edit.undo}")).clicked() {
                            apply = Some(*kind);
                        }
                        let b = ui.add_enabled(!ids.is_empty(), egui::Button::new(egui::RichText::new("Показать").size(13.5)).min_size(egui::vec2(92.0, 30.0)));
                        theme::mark(ui.ctx(), format!("opt:prop:{}:show", kind.code()), b.rect);
                        if b.on_hover_text("Выделить эти копии").clicked() {
                            sel = Some(ids.clone());
                        }
                    });
                });
                let gain = match kind {
                    props::Kind::Fade => format!("{} · {} треугольников перестанут рисоваться вдали", crate::names::count(ids.len(), "копия", "копии", "копий"), fmt_n(*tris as f64)),
                    props::Kind::Shadows => format!("{} без тени в свете карты", crate::names::count(ids.len(), "копия", "копии", "копий")),
                    props::Kind::Static => format!("−{} на сервере", crate::names::count(ids.len(), "сущность", "сущности", "сущностей")),
                };
                ui.label(egui::RichText::new(if ids.is_empty() { "нечего менять".to_string() } else { gain }).size(13.0).color(if ids.is_empty() { theme::TEXT_FAINT } else { theme::ACCENT }));
                ui.label(egui::RichText::new(kind.what()).size(12.0).color(theme::TEXT_DIM));
            });
            theme::mark(ui.ctx(), format!("opt:prop:{}", kind.code()), fr.response.rect);
            ui.add_space(4.0);
        }
        theme::rule(ui);
        ui.label(egui::RichText::new("Самые тяжёлые модели").size(14.5).color(theme::TEXT));
        for (k, r) in st.props.iter().take(40).enumerate() {
            if r.tris == 0 {
                break;
            }
            let fr = egui::Frame::new().fill(theme::SURFACE).corner_radius(theme::RADIUS).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                // name, numbers and buttons on lines of their own: long model names must not run into the buttons
                ui.horizontal_wrapped(|ui| {
                    ui.label(egui::RichText::new(format!("{}.", k + 1)).size(14.0).color(theme::TEXT_FAINT));
                    ui.label(egui::RichText::new(model_name(&r.model)).size(14.0).color(theme::TEXT));
                });
                let lod = if r.facts.lods > 1 {
                    format!("упрощённых копий вдали (LOD): {}", r.facts.lods - 1)
                } else {
                    "без LOD — вдали рисуется целиком".to_string()
                };
                ui.horizontal_wrapped(|ui| {
                    ui.label(egui::RichText::new(format!("{} треуг. в кадре", fmt_n(r.tris as f64))).size(13.0).color(theme::ACCENT));
                    ui.label(
                        egui::RichText::new(format!("= {} × {} · {lod}", crate::names::count(r.ids.len(), "копия", "копии", "копий"), fmt_n(r.facts.tris as f64)))
                            .size(12.0)
                            .color(if r.facts.lods > 1 { theme::TEXT_DIM } else { theme::WARN }),
                    );
                });
                ui.horizontal(|ui| {
                    let b = ui.add(egui::Button::new(egui::RichText::new("Показать").size(13.5)).min_size(egui::vec2(92.0, 28.0)));
                    theme::mark(ui.ctx(), format!("opt:model:{k}:show"), b.rect);
                    if b.on_hover_text("Выделить все копии").clicked() {
                        sel = Some(r.ids.clone());
                    }
                    if lod_can(&r.facts) {
                        let on = lod_st.as_ref().is_some_and(|l| l.src == r.model);
                        let b = ui.add(egui::Button::new(egui::RichText::new("Сделать LOD").size(13.5)).selected(on).min_size(egui::vec2(110.0, 28.0)));
                        theme::mark(ui.ctx(), format!("opt:model:{k}:lod"), b.rect);
                        if b.on_hover_text("Упрощённые копии модели для дальних расстояний").clicked() {
                            lod_open = Some((r.model.clone(), !on));
                        }
                    }
                });
                if lost.iter().any(|m| m.eq_ignore_ascii_case(&r.model.replace('\\', "/"))) {
                    let l = ui.label(egui::RichText::new("В последней сборке этой модели нет: компилятор не нашёл её файл.").size(12.5).color(theme::WARN));
                    theme::mark(ui.ctx(), format!("opt:model:{k}:lost"), l.rect);
                }
                if lod_wanted(&r.facts) && lod_cards(&r.facts) {
                    let l = ui.add(egui::Label::new(egui::RichText::new(LOD_CARDS_WHY).size(12.0).color(theme::TEXT_DIM)).wrap());
                    theme::mark(ui.ctx(), format!("opt:model:{k}:nolod"), l.rect);
                }
                if let Some(l) = lod_st.as_ref().filter(|l| l.src == r.model) {
                    lod_panel(ui, l, lod_tex, &mut lod_cmd);
                }
            });
            theme::mark(ui.ctx(), format!("opt:model:{k}"), fr.response.rect);
            ui.add_space(4.0);
        }
    });
    if let Some(ids) = sel {
        select_ids(actions, &ids);
    }
    if let Some(k) = apply {
        st.pcmd = Some(k);
        st.pnote = None;
    }
    match lod_open {
        Some((m, true)) => {
            st.lod = Some(lod::Lod::new(&m));
            st.pnote = None;
        }
        Some((_, false)) => st.lod = None,
        None => {}
    }
    match lod_cmd {
        Some(None) => st.lod = None,
        Some(c) => st.lod_cmd = c,
        None => {}
    }
}

/// «Сделать LOD» is offered for a static model with no levels and enough triangles to gain from them.
fn lod_can(f: &props::Facts) -> bool {
    lod_wanted(f) && !lod_cards(f)
}

fn lod_wanted(f: &props::Facts) -> bool {
    f.ok && f.lods <= 1 && f.static_prop && f.tris >= lod::MIN_TRIS
}

/// Mostly loose leaf cards: the first level has to drop a fifth of the triangles and cards cannot lose any, so with
/// more than 60 % of the triangles in cards simplification refuses anyway.
fn lod_cards(f: &props::Facts) -> bool {
    f.cards > 0.6
}

const LOD_CARDS_WHY: &str = "LOD не сделать: модель почти вся из плоских карточек листвы, упрощать в ней нечего. Облегчить можно, поставив её копии реже или заменив дальние похожей моделью с LOD.";

fn lod_image(ctx: &egui::Context, tex: &mut std::collections::HashMap<std::path::PathBuf, egui::TextureHandle>, p: &std::path::Path) -> Option<egui::TextureHandle> {
    if let Some(t) = tex.get(p) {
        return Some(t.clone());
    }
    let img = image::open(p).ok()?.to_rgba8();
    let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
    // nearest: the at-distance pictures must keep their real pixels
    let t = ctx.load_texture(p.display().to_string(), ci, egui::TextureOptions::NEAREST);
    tex.insert(p.to_path_buf(), t.clone());
    Some(t)
}

/// What «Сделать LOD» will do, its run, the levels with their triangles and switch distances, and how each looks.
fn lod_panel(ui: &mut egui::Ui, l: &lod::Lod, tex: &mut std::collections::HashMap<std::path::PathBuf, egui::TextureHandle>, cmd: &mut Option<Option<FixCmd>>) {
    ui.add_space(6.0);
    let fr = egui::Frame::new().fill(theme::BG).corner_radius(theme::RADIUS).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(egui::RichText::new("Сделать LOD").size(14.5).color(theme::TEXT));
        ui.label(
            egui::RichText::new(
                "LOD — упрощённые копии модели: вдали игра рисует их вместо полной. Получится новая модель под своим именем в «Ресурсах» \
                 проекта; исходная модель и папка игры не меняются. Сначала соберите уровни и посмотрите, потом ставьте на карту.",
            )
            .size(12.5)
            .color(theme::TEXT_DIM),
        );
        ui.add_space(6.0);
        let made = matches!(l.made, Some(Ok(_)));
        ui.horizontal(|ui| {
            let busy = l.running().is_some();
            let b = ui.add_enabled(!busy, egui::Button::new(egui::RichText::new(if made { "Собрать заново" } else { "Собрать уровни" }).size(13.5)).min_size(egui::vec2(140.0, 32.0)));
            theme::mark(ui.ctx(), "opt:lod:make", b.rect);
            if b.on_hover_text("Упростить и собрать модель во временной папке. Карта не меняется").clicked() {
                *cmd = Some(Some(FixCmd::Check));
            }
            let b = ui.add_enabled(made && !busy, egui::Button::new(egui::RichText::new("Поставить на карту").size(13.5)).min_size(egui::vec2(150.0, 32.0)));
            theme::mark(ui.ctx(), "opt:lod:apply", b.rect);
            if b.on_hover_text(crate::cmds::fill("Положить модель в «Ресурсы» и перевести на неё все копии одним шагом; {key:edit.undo} вернёт как было")).clicked() {
                *cmd = Some(Some(FixCmd::Apply));
            }
            let b = ui.add(egui::Button::new(egui::RichText::new("Отмена").size(13.5)).min_size(egui::vec2(90.0, 32.0)));
            theme::mark(ui.ctx(), "opt:lod:cancel", b.rect);
            if b.clicked() {
                *cmd = Some(None);
            }
        });
        if let Some(s) = l.running() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(theme::dim(format!("Упрощаю и собираю модель, {s:.0} с…")));
            });
        }
        match &l.made {
            Some(Err(e)) => {
                ui.colored_label(theme::WARN, format!("Не получилось: {e}"));
            }
            Some(Ok(m)) => {
                ui.add_space(4.0);
                egui::Grid::new("opt_lod_levels").num_columns(3).spacing(egui::vec2(18.0, 4.0)).show(ui, |ui| {
                    for h in ["", "треугольников", "включается"] {
                        ui.label(theme::faint(h));
                    }
                    ui.end_row();
                    for (i, lv) in m.levels.iter().enumerate() {
                        ui.label(egui::RichText::new(if i == 0 { "полная".to_string() } else { format!("LOD {i}") }).size(13.0));
                        let less = 100.0 - lv.tris as f64 * 100.0 / m.src_tris.max(1) as f64;
                        ui.label(egui::RichText::new(if i == 0 { fmt_n(lv.tris as f64) } else { format!("{}  (−{:.0} %)", fmt_n(lv.tris as f64), less) }).size(13.0).color(if i == 0 { theme::TEXT } else { theme::AXIS[1] }));
                        ui.label(egui::RichText::new(match lv.units {
                            Some(u) if i > 0 => format!("дальше ≈ {} м", lod::metres(u)),
                            _ => "вблизи".to_string(),
                        }).size(13.0));
                        ui.end_row();
                    }
                });
                ui.label(
                    egui::RichText::new(
                        "Уровень в модели переключается не по расстоянию, а по размеру модели на экране. Расстояния даны для экрана 1920×1080 \
                         и обычного угла обзора; на 2560×1440 переход случится примерно в 1,3 раза дальше, на экране меньше — ближе.",
                    )
                    .size(12.0)
                    .color(theme::TEXT_FAINT),
                );
                ui.add_space(6.0);
                ui.label(egui::RichText::new("Вблизи, без текстур — видна форма").size(13.0).color(theme::TEXT));
                ui.horizontal_wrapped(|ui| {
                    for (i, lv) in m.levels.iter().enumerate() {
                        if let Some(t) = lod_image(ui.ctx(), tex, &lv.close) {
                            ui.vertical(|ui| {
                                let r = ui.add(egui::Image::new(&t).fit_to_exact_size(egui::vec2(120.0, 120.0)));
                                theme::mark(ui.ctx(), format!("opt:lod:close:{i}"), r.rect);
                                ui.label(theme::faint(if i == 0 { "полная".to_string() } else { format!("LOD {i}") }));
                            });
                        }
                    }
                });
                ui.add_space(6.0);
                ui.label(egui::RichText::new("На расстоянии смены — в настоящую величину на экране").size(13.0).color(theme::TEXT));
                let ppp = ui.ctx().pixels_per_point();
                for (i, lv) in m.levels.iter().enumerate().skip(1) {
                    let (Some(at), Some(u)) = (&lv.at, lv.units) else { continue };
                    let Some(t) = lod_image(ui.ctx(), tex, at) else { continue };
                    ui.label(theme::faint(format!("{} → LOD {i}, ≈ {} м: слева было, справа станет", if i == 1 { "полная".to_string() } else { format!("LOD {}", i - 1) }, lod::metres(u))));
                    let sz = t.size_vec2() / ppp;
                    let r = ui.add(egui::Image::new(&t).fit_to_exact_size(sz));
                    theme::mark(ui.ctx(), format!("opt:lod:at:{i}"), r.rect);
                }
                ui.label(theme::faint(format!("Новая модель: {} · {} (уйдёт в карту при сборке)", m.model, crate::content::mb(m.bytes))));
            }
            None => {}
        }
    });
    theme::mark(ui.ctx(), "opt:lod:panel", fr.response.rect);
    let key = egui::Id::new("opt_lod_seen");
    let now = (l.src.clone(), l.made.is_some());
    if ui.ctx().data(|d| d.get_temp::<(String, bool)>(key)) != Some(now.clone()) {
        ui.scroll_to_rect(fr.response.rect, None);
        ui.ctx().data_mut(|d| d.insert_temp(key, now));
    }
}

/// The heaviest thing in one plain sentence, and the fix that needs no build to offer.
/// A share in Russian style: «3,4 %», and «меньше 0,1 %» instead of a bare zero.
fn pct_ru(p: f64) -> String {
    if p < 0.1 { "меньше 0,1 %".into() } else { format!("{p:.1} %").replace('.', ",") }
}

/// The panel's first line from a build's report: (heavy, the answer). Heavy from half the engine limit on.
pub fn plain_of(rep: &Report) -> (bool, String) {
    let shares = [(Measure::Seams, rep.tj_lump as f64), (Measure::Faces, rep.faces as f64)];
    let (m, v) = shares.into_iter().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
    let pct = v / m.limit() * 100.0;
    if pct < 50.0 {
        return (false, format!("Карта лёгкая: швы {:.0} %, грани {:.0} % предела движка", rep.tj_lump as f64 / 655.36, rep.faces as f64 / 655.36));
    }
    let top = rep.pieces.iter().max_by(|a, b| m.of(a).total_cmp(&m.of(b)));
    match top {
        Some(p) => (true, format!("Тяжело вот здесь: «{}» — {} занято на {pct:.0} %", title(p), m.title().to_lowercase())),
        None => (true, format!("Тяжело: {} занято на {pct:.0} % предела движка", m.title().to_lowercase())),
    }
}

pub fn verdict_text(rep: &Report) -> String {
    let shares = [(Measure::Seams, rep.tj_lump as f64), (Measure::Faces, rep.faces as f64)];
    let (m, v) = shares.into_iter().max_by(|a, b| a.1.total_cmp(&b.1)).unwrap();
    let pct = v / m.limit() * 100.0;
    let top = rep.pieces.iter().enumerate().max_by(|a, b| m.of(a.1).total_cmp(&m.of(b.1)));
    if pct < 50.0 {
        return format!(
            "Карта лёгкая: швы {:.0} %, грани {:.0} % предела движка. Ниже — что занимает больше всего, если захотите облегчить заранее.",
            rep.tj_lump as f64 / 655.36,
            rep.faces as f64 / 655.36
        );
    }
    // each sentence goes through the dictionary on its own: glued together they match no key, and the split
    // at paint time cuts the keys' own dots and spaces off
    use crate::lang::tr;
    let mut s = tr(&format!("Больше всего занято: {} — {pct:.0} % предела движка.", m.title().to_lowercase())).into_owned();
    if let Some((_, p)) = top {
        s += &tr(&format!(" Больше всех берёт «{}» — {} %.", title(p), format!("{:.1}", m.of(p) / m.limit() * 100.0).replace('.', ",")));
        if m == Measure::Seams && p.world < p.solids.len() {
            s += &tr(" Кнопка «Облегчить» в его строке уберёт эти швы из предела.");
        } else if p.world * 2 > p.cost.brushes {
            s += &tr(" Это мировые блоки: они держат карту замкнутой и закрывают вид за собой, поэтому одной кнопкой их не переделать.");
        }
    }
    s
}

/// Limits the map is over, before anything else: past them the map does not build or load right.
pub fn over_text() -> Option<String> {
    let over = crate::limits::over();
    (!over.is_empty()).then(|| {
        format!("Сверх предела движка: {}. Это важнее всего, что ниже, — подробности в «Лимитах» (строка внизу окна).", over.iter().map(|t| t.to_lowercase()).collect::<Vec<_>>().join(", "))
    })
}

fn main_ui(ui: &mut egui::Ui, st: &mut OptState, _brushes: usize) {
    if let Some(t) = over_text() {
        let r = ui.label(egui::RichText::new(t).size(13.5).color(theme::WARN));
        theme::mark(ui.ctx(), "opt:over", r.rect);
    }
    if let Some(rep) = &st.report {
        let r = ui.label(egui::RichText::new(verdict_text(rep)).size(13.5).color(theme::TEXT));
        theme::mark(ui.ctx(), "opt:verdict", r.rect);
    }
    let Some(p) = disp::cached() else { return };
    if p.lowered == 0 {
        if !p.held_text().is_empty() {
            let r = ui.label(theme::faint(format!("{}. {}", disp::LABEL, p.held_text())));
            theme::mark(ui.ctx(), "opt:disp:held", r.rect);
        }
        return;
    }
    ui.add_space(4.0);
    let fr = egui::Frame::new().fill(theme::SURFACE).corner_radius(theme::RADIUS).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(disp::LABEL).size(14.5).color(theme::TEXT));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let b = ui.add(egui::Button::new(egui::RichText::new("Применить").size(13.5)).min_size(egui::vec2(104.0, 30.0)));
                theme::mark(ui.ctx(), "opt:disp:apply", b.rect);
                if b.on_hover_text(crate::cmds::fill("Одним шагом; отменить — {key:edit.undo}")).clicked() {
                    st.disp_cmd = true;
                }
            });
        });
        ui.label(egui::RichText::new(disp_gain(&p)).size(13.0).color(theme::ACCENT));
        ui.label(egui::RichText::new(DISP_WHAT).size(12.0).color(theme::TEXT_DIM));
        let held = p.held_text();
        if !held.is_empty() {
            let r = ui.label(egui::RichText::new(held).size(12.0).color(theme::TEXT_DIM));
            theme::mark(ui.ctx(), "opt:disp:held", r.rect);
        }
    });
    theme::mark(ui.ctx(), "opt:disp", fr.response.rect);
}

pub const DISP_WHAT: &str = "Ровные и плавные участки рельефа построены гуще, чем видно глазу. Их сетка станет реже — форма и раскраска \
    остаются (отличие меньше 2 см), соседние участки меняются только вместе, чтобы не было щелей. Меньше треугольников в кадре и быстрее свет.";

pub fn disp_gain(p: &disp::Plan) -> String {
    format!(
        "{} из {} · −{} вершин, −{} треугольников",
        crate::names::count(p.lowered, "участок", "участка", "участков"),
        p.total,
        fmt_n((p.verts_before - p.verts_after) as f64),
        fmt_n((p.tris_before - p.tris_after) as f64)
    )
}

/// What «Облегчить» offers for a row: the change, the expected gain, the check build and its numbers.
/// `cmd`: Some(None) closes the panel.
fn fix_panel(ui: &mut egui::Ui, f: &fix::Fix, rev: u64, cmd: &mut Option<Option<FixCmd>>) {
    ui.add_space(6.0);
    let fr = egui::Frame::new().fill(theme::BG).corner_radius(theme::RADIUS).inner_margin(egui::Margin::same(10)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("Сделать отдельной моделью").size(14.5).color(theme::TEXT));
            ui.label(egui::RichText::new("не сверено с игрой").size(12.0).color(theme::WARN)).on_hover_text("В игре этот приём ещё не смотрели: после сборки пройдите по постройке и проверьте стыки");
        });
        ui.label(
            egui::RichText::new(
                "Эти блоки станут отдельной моделью из блоков. Внутри отдельной модели компилятор швы не латает, поэтому они уходят из предела. \
                 Взамен прибавится граней и вершин. Свет, тени и столкновения остаются. Применить можно только после проверки сборкой.",
            )
            .size(12.5)
            .color(theme::TEXT_DIM),
        );
        ui.add_space(2.0);
        let seams = match &f.checked {
            Some(Ok(c)) => format!("−{} швов", fmt_n(c.before.get("primindices").copied().unwrap_or(0.0) - c.after.get("primindices").copied().unwrap_or(0.0))),
            _ => format!("примерно −{} швов", fmt_n(f.est)),
        };
        ui.label(egui::RichText::new(format!("{seams}; +1 сущность; возможны тонкие искры на стыках внутри постройки — посмотрите в игре")).size(13.5).color(theme::ACCENT));
        ui.label(theme::faint(format!("Переедет {}", crate::names::count(f.ids.len(), "блок", "блока", "блоков"))));
        let ready = fix::ready(f, rev);
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let busy = f.checking().is_some();
            let b = ui.add_enabled(!busy, egui::Button::new(egui::RichText::new("Проверить сборкой").size(13.5)).min_size(egui::vec2(150.0, 32.0)));
            theme::mark(ui.ctx(), "opt:fix:check", b.rect);
            if b.on_hover_text("Собрать карту до и после во временной папке и сравнить. Около полуминуты; карта не меняется").clicked() {
                *cmd = Some(Some(FixCmd::Check));
            }
            let b = ui.add_enabled(ready.is_ok() && !f.ids.is_empty(), egui::Button::new(egui::RichText::new("Применить").size(13.5)).min_size(egui::vec2(110.0, 32.0)));
            theme::mark(ui.ctx(), "opt:fix:apply", b.rect);
            if b.on_hover_text(crate::cmds::fill("Одним шагом; {key:edit.undo} вернёт как было")).clicked() {
                *cmd = Some(Some(FixCmd::Apply));
            }
            let b = ui.add(egui::Button::new(egui::RichText::new("Отмена").size(13.5)).min_size(egui::vec2(90.0, 32.0)));
            theme::mark(ui.ctx(), "opt:fix:cancel", b.rect);
            if b.clicked() {
                *cmd = Some(None);
            }
        });
        if let Some(s) = f.checking() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(theme::dim(format!("Проверяю сборкой: карта до и после, {s:.0} с…")));
            });
        }
        match &f.checked {
            Some(Ok(c)) => {
                ui.add_space(4.0);
                egui::Grid::new("opt_fix_res").num_columns(4).spacing(egui::vec2(18.0, 4.0)).show(ui, |ui| {
                    for h in ["", "сейчас", "после", ""] {
                        ui.label(theme::faint(h));
                    }
                    ui.end_row();
                    for (k, name) in fix::SHOWN {
                        let (b, a) = (c.before.get(k).copied().unwrap_or(0.0), c.after.get(k).copied().unwrap_or(0.0));
                        let d = a - b;
                        let col = if d == 0.0 { theme::TEXT_FAINT } else if d < 0.0 { theme::AXIS[1] } else { theme::WARN };
                        ui.label(egui::RichText::new(name).size(13.0));
                        ui.label(egui::RichText::new(fmt_n(b)).size(13.0));
                        ui.label(egui::RichText::new(fmt_n(a)).size(13.0));
                        ui.label(egui::RichText::new(if d == 0.0 { "—".into() } else { format!("{}{}", if d > 0.0 { "+" } else { "−" }, fmt_n(d.abs())) }).size(13.0).color(col));
                        ui.end_row();
                    }
                });
                let (near, refuse) = fix::verdict(c);
                for n in &near {
                    ui.colored_label(theme::WARN, format!("Близко к пределу — {n}"));
                }
                match refuse {
                    Some(why) => {
                        ui.colored_label(theme::ERROR, format!("Применять нельзя: {why}."));
                    }
                    None => {
                        ui.label(theme::faint(format!("Проверено сборкой за {:.0} с, утечек нет.", c.sec)));
                    }
                }
            }
            Some(Err(e)) => {
                ui.colored_label(theme::WARN, format!("Проверка не удалась: {e}"));
            }
            None => {}
        }
    });
    theme::mark(ui.ctx(), "opt:fix:panel", fr.response.rect);
    // brought into view when it opens and when the check result arrives
    let key = egui::Id::new("opt_fix_seen");
    let now = (f.piece, f.checked.is_some());
    if ui.ctx().data(|d| d.get_temp::<(usize, bool)>(key)) != Some(now) {
        ui.scroll_to_rect(fr.response.rect, None);
        ui.ctx().data_mut(|d| d.insert_temp(key, now));
    }
}

fn window_system(mut contexts: EguiContexts, mut st: ResMut<OptState>, mut actions: ResMut<crate::actions::Actions>, ed: Option<Res<Editor>>) -> Result {
    SHOWN.store(st.open, std::sync::atomic::Ordering::Relaxed);
    if !st.open {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?.clone();
    let mut open = st.open;
    let brushes = ed.as_ref().map(|e| e.doc.solids().count()).unwrap_or(0);
    let rev = ed.as_ref().map(|e| e.revision).unwrap_or(0);
    // the left of the 3D view: the build window keeps its bottom right while this one is open
    let at = theme::view_rect().left_top() + egui::vec2(16.0, 16.0);
    let resp = egui::Window::new("Что тяжёлое").id(egui::Id::new("opt_heavy")).constrain_to(theme::work_rect()).open(&mut open).default_pos(at).default_size(theme::fit_size([560.0, 620.0])).resizable(true).show(&ctx, |ui| {
        let st = &mut *st;
        ui.horizontal(|ui| {
            for (on, name, code) in [(false, "Блоки и швы", "brushes"), (true, "Модели", "models")] {
                let r = ui.add(egui::Button::new(egui::RichText::new(name).size(14.5)).selected(st.models == on).min_size(egui::vec2(140.0, 32.0)));
                theme::mark(ui.ctx(), format!("opt:part:{code}"), r.rect);
                if r.clicked() {
                    st.models = on;
                }
            }
        });
        if st.models {
            models_ui(ui, st, &mut actions);
            return;
        }
        ui.horizontal_wrapped(|ui| {
            let txt = if st.busy {
                "Читаю последнюю сборку…".to_string()
            } else if st.report.is_some() {
                format!("По последней сборке {}{}", ago_ru(st.bsp_when), if st.bsp_area { " (сборка участка: видно только то, что в него вошло)" } else { "" })
            } else {
                "Сборки ещё нет".to_string()
            };
            ui.label(theme::dim(txt));
            let r = ui.add_enabled(!st.busy, egui::Button::new("Обновить")).on_hover_text("Прочитать последнюю собранную карту заново");
            theme::mark(ui.ctx(), "opt:refresh", r.rect);
            if r.clicked() {
                st.want = true;
            }
        });
        if let Some(e) = &st.error {
            let why = read_error_ru(&e.to_string());
            if why == NO_BUILD {
                // an unbuilt map is the normal start, not an error
                ui.label(egui::RichText::new("Здесь появится, что в карте тяжелее всего, когда её соберёте: «Собрать» слева, потом «Обновить».").size(13.0).color(theme::TEXT_DIM));
            } else {
                ui.colored_label(theme::WARN, format!("Не прочитать сборку: {why}. Соберите карту ещё раз («Собрать»), потом «Обновить»."));
            }
        }
        main_ui(ui, st, brushes);
        let Some(rep) = st.report.clone() else { return };
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            for m in Measure::ALL {
                let on = st.measure == m;
                let r = ui.add(egui::Button::new(egui::RichText::new(m.title()).size(14.0)).selected(on).min_size(egui::vec2(96.0, 30.0)));
                theme::mark(ui.ctx(), format!("opt:measure:{}", m.code()), r.rect);
                if r.clicked() {
                    st.measure = m;
                }
            }
        });
        let m = st.measure;
        let tot = total(&rep, m, brushes);
        let frac = (tot / m.limit()) as f32;
        let col = if frac > 1.0 { theme::ERROR } else if frac >= 0.8 { theme::WARN } else { theme::AXIS[1] };
        ui.add(egui::ProgressBar::new(frac.min(1.0)).fill(col).desired_height(10.0));
        ui.label(egui::RichText::new(format!("{}: {} из {} ({:.0} %)", m.title(), fmt_n(tot), fmt_n(m.limit()), frac * 100.0)).size(14.0).color(col));
        ui.label(egui::RichText::new(m.what()).size(12.5).color(theme::TEXT_DIM));
        if m == Measure::Seams && rep.tj_orphan > 0 {
            ui.label(egui::RichText::new(format!("Из них {} ({:.0} %) — заплатки, которые компилятор оставил без граней. Правкой карты их не убрать.", fmt_n(rep.tj_orphan as f64), rep.tj_orphan as f64 / m.limit() * 100.0)).size(12.5).color(theme::TEXT_FAINT));
        }
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            for (v, name) in [(View::Things, "Что на карте"), (View::Materials, "Материалы")] {
                let r = ui.add(egui::Button::new(name).selected(st.view == v).min_size(egui::vec2(120.0, 26.0)));
                theme::mark(ui.ctx(), format!("opt:view:{}", if v == View::Things { "things" } else { "materials" }), r.rect);
                if r.clicked() {
                    st.view = v;
                }
            }
            let r = ui.checkbox(&mut st.heat, "Подсветить на виде");
            theme::mark(ui.ctx(), "opt:heat", r.rect);
        });
        theme::rule(ui);
        let mats = st.view == View::Materials;
        if mats && matches!(m, Measure::Brushes | Measure::Planes) {
            ui.label(theme::faint("По материалам — только швы и грани."));
        }
        let mut order: Vec<usize> = (0..if mats { st.mrows.len() } else { st.rows.len() }).collect();
        let val = |i: usize| -> f64 {
            let r = if mats { &st.mrows[i] } else { &st.rows[i] };
            let p = if mats { &rep.materials[r.piece] } else { &rep.pieces[r.piece] };
            m.of(p)
        };
        order.sort_by(|a, b| val(*b).total_cmp(&val(*a)));
        let mut click = None;
        let mut fix_open: Option<(usize, bool)> = None;
        let mut fix_cmd: Option<Option<FixCmd>> = None;
        if let Some(n) = &st.note {
            ui.label(egui::RichText::new(n).size(13.0).color(theme::AXIS[1]));
        }
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            for (k, &i) in order.iter().take(40).enumerate() {
                let v = val(i);
                if v <= 0.0 {
                    break;
                }
                let r = if mats { &st.mrows[i] } else { &st.rows[i] };
                let shown = st.shown == Some((mats, r.piece));
                let fr = egui::Frame::new().fill(if shown { theme::ACCENT_BG } else { theme::SURFACE }).corner_radius(theme::RADIUS).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    // title, numbers and buttons on lines of their own: nothing runs into anything at any scale
                    ui.horizontal_wrapped(|ui| {
                        ui.label(egui::RichText::new(format!("{}.", k + 1)).size(14.0).color(theme::TEXT_FAINT));
                        ui.label(egui::RichText::new(&r.title).size(14.5).color(theme::TEXT));
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.label(egui::RichText::new(format!("{} · {} предела", m.amount(v), pct_ru(v / m.limit() * 100.0))).size(13.5).color(theme::ACCENT));
                        ui.label(egui::RichText::new(&r.sub).size(12.0).color(theme::TEXT_DIM));
                    });
                    {
                        ui.horizontal(|ui| {
                            let b = ui.add(egui::Button::new(egui::RichText::new("Показать").size(13.5)).min_size(egui::vec2(92.0, 28.0)));
                            theme::mark(ui.ctx(), format!("opt:show:{k}"), b.rect);
                            if b.on_hover_text("Перелететь туда и выделить").clicked() {
                                click = Some(r.piece);
                            }
                            let p = &rep.pieces[r.piece];
                            let can = !mats && m == Measure::Seams && p.world < p.solids.len() && !st.done.contains(&r.piece);
                            if can {
                                let on = st.fix.as_ref().is_some_and(|f| f.piece == r.piece);
                                let b = ui.add(egui::Button::new(egui::RichText::new("Облегчить").size(13.5)).selected(on).min_size(egui::vec2(100.0, 28.0)));
                                theme::mark(ui.ctx(), format!("opt:fix:{k}"), b.rect);
                                if b.on_hover_text("Как убрать эти швы из предела").clicked() {
                                    fix_open = Some((r.piece, !on));
                                }
                            } else if st.done.contains(&r.piece) {
                                ui.label(egui::RichText::new("сделано").size(13.0).color(theme::AXIS[1]));
                            }
                        });
                    }
                    if let Some(f) = st.fix.as_ref().filter(|f| f.piece == r.piece && !mats) {
                        fix_panel(ui, f, rev, &mut fix_cmd);
                    }
                });
                theme::mark(ui.ctx(), format!("opt:row:{k}"), fr.response.rect);
                ui.add_space(4.0);
            }
        });
        if let Some(i) = click {
            show(st, &mut actions, mats, i);
        }
        match fix_open {
            Some((i, true)) => {
                let ids = ed.as_ref().map(|e| fix::movable(&e.doc, &rep.pieces[i].solids)).unwrap_or_default();
                st.fix = Some(fix::Fix::new(i, ids, rep.pieces[i].cost.tj));
                st.note = None;
            }
            Some((_, false)) => st.fix = None,
            None => {}
        }
        match fix_cmd {
            Some(None) => st.fix = None,
            Some(c) => st.fix_cmd = c,
            None => {}
        }
    });
    if let Some(r) = resp {
        theme::mark(&ctx, "opt:win", r.response.rect);
    }
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) && !ctx.egui_wants_keyboard_input() {
        open = false;
    }
    st.open = open;
    Ok(())
}

// ---------------------------------------------------------------- control port

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct OptReq {
    /// heavy or wait: the report (`measure`, `view`, `top`); models: the «Модели» part (`top`).
    pub op: String,
    #[serde(default)]
    pub open: Option<bool>,
    #[serde(default)]
    pub refresh: bool,
    #[serde(default)]
    pub measure: Option<String>,
    #[serde(default)]
    pub view: Option<String>,
    #[serde(default)]
    pub top: Option<usize>,
    #[serde(default)]
    pub heat: Option<bool>,
    /// Switch to «Модели» (true) or «Блоки и швы».
    #[serde(default)]
    pub models: Option<bool>,
    /// hidden_show / hidden_toggle: which found face.
    #[serde(default)]
    pub index: Option<usize>,
    #[serde(default)]
    pub on: Option<bool>,
    /// overlap_show / overlap_fix / overlap_fix_all: which kind of place (into, inside, twin).
    #[serde(default)]
    pub kind: Option<String>,
    /// nav_path: where NavGen.exe is.
    #[serde(default)]
    pub path: Option<String>,
}

fn lod_json(st: &OptState) -> Value {
    st.lod.as_ref().map(|l| {
        let mut v = l.json();
        v["queued"] = json!(st.lod_cmd.is_some());
        v
    }).unwrap_or(Value::Null)
}

fn piece_json(p: &Piece, r: &Row, m: Measure) -> Value {
    json!({
        "piece": r.piece, "title": r.title, "sub": r.sub, "kind": p.kind, "value": m.of(p),
        "tj": (p.cost.tj * 10.0).round() / 10.0, "faces": p.cost.faces.round(), "brushes": p.cost.brushes, "sides": p.cost.sides, "planes": p.cost.planes,
        "world": p.world, "same": p.same, "lo": p.lo, "hi": p.hi, "mats": p.mats.iter().take(4).collect::<Vec<_>>(),
        "solids": p.solids.len(), "hot_faces": p.faces.len(),
    })
}

pub fn op(world: &mut World, req: OptReq) -> Result<Value, String> {
    if req.op.starts_with("hidden") {
        return hidden::op(world, &req.op, req.index, req.on);
    }
    if req.op.starts_with("overlap") {
        return overlap::op(world, &req.op, req.kind.as_deref(), req.index);
    }
    if req.op == "summary" {
        return summary::op(world, &req.op);
    }
    if req.op.starts_with("nav") {
        return nav::op(world, &req.op, req.path, req.index);
    }
    if req.op.starts_with("fade") {
        return fade::op(world, &req.op, req.index);
    }
    if req.op.starts_with("portal") {
        return portal::op(world, &req.op, req.index, req.on);
    }
    if req.op.starts_with("detail") {
        return detail::op(world, &req.op, req.index, req.on);
    }
    {
        let mut st = world.resource_mut::<OptState>();
        if let Some(o) = req.open {
            st.open = o;
        }
        if let Some(h) = req.heat {
            st.heat = h;
        }
        if let Some(m) = req.models {
            st.models = m;
        }
        if let Some(m) = req.measure.as_deref() {
            st.measure = Measure::parse(m).ok_or_else(|| format!("measure: tj, faces, brushes or planes, not {m}"))?;
        }
        match req.view.as_deref() {
            Some("things") => st.view = View::Things,
            Some("materials") => st.view = View::Materials,
            Some(v) => return Err(format!("view: things or materials, not {v}")),
            None => {}
        }
        if req.refresh {
            st.want = true;
        }
        if req.op == "disp_apply" {
            st.disp_cmd = true;
        }
    }
    if req.op == "disp" {
        disp::refresh(world, true);
    }
    let rev = world.get_resource::<Editor>().map(|e| e.revision).unwrap_or(0);
    let st = world.resource::<OptState>();
    let busy = st.job.is_some() || st.want;
    match req.op.as_str() {
        "heavy" | "wait" => {
            let Some(rep) = st.report.clone() else {
                return Ok(json!({"busy": busy, "error": st.error, "open": st.open}));
            };
            let m = st.measure;
            let mats = st.view == View::Materials;
            let rows = if mats { &st.mrows } else { &st.rows };
            let list = |r: &Row| if mats { &rep.materials[r.piece] } else { &rep.pieces[r.piece] };
            let mut order: Vec<&Row> = rows.iter().collect();
            order.sort_by(|a, b| m.of(list(b)).total_cmp(&m.of(list(a))));
            Ok(json!({
                "busy": busy, "open": st.open, "area": st.bsp_area, "heat": st.heat, "heat_meshes": st.heat_ents.len(), "measure": m.code(), "view": if mats { "materials" } else { "things" },
                "tj_lump": rep.tj_lump, "tj_orphan": rep.tj_orphan, "tj_faces": rep.tj_faces, "tj_untraced": rep.tj_untraced.round(), "faces": rep.faces, "solids": rep.solids,
                "shown": st.shown.map(|(m, i)| json!({"materials": m, "piece": i})),
                "fix": st.fix.as_ref().map(|f| {
                    let mut v = f.json();
                    v["ready"] = json!(fix::ready(f, rev).err().unwrap_or_default());
                    if let Some(Ok(c)) = &f.checked {
                        let (near, refuse) = fix::verdict(c);
                        v["near"] = json!(near);
                        v["refuse"] = json!(refuse);
                    }
                    v
                }), "done": st.done, "note": st.note,
                "rows": order.iter().take(req.top.unwrap_or(10)).map(|r| piece_json(list(r), r, m)).collect::<Vec<_>>(),
            }))
        }
        "models" => Ok(json!({
            "open": st.open, "models": st.models, "ready": st.props_rev.is_some() && st.pcmd.is_none(), "note": st.pnote, "lod": lod_json(st),
            "lod_can": st.props.iter().filter(|r| lod_can(&r.facts)).map(|r| &r.model).collect::<Vec<_>>(),
            "lost": st.lost,
            // the build the window has read (file time, seconds), once it has
            "built": if busy || (st.report.is_none() && st.error.is_none()) { None } else { st.bsp_when.and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok()).map(|d| d.as_secs_f64()) },
            "lod_cards": st.props.iter().filter(|r| lod_wanted(&r.facts) && lod_cards(&r.facts)).map(|r| &r.model).collect::<Vec<_>>(),
            "fixes": st.pfix.iter().map(|(k, ids, tris)| json!({"kind": k.code(), "copies": ids.len(), "tris": tris, "ids": ids.iter().take(2000).collect::<Vec<_>>()})).collect::<Vec<_>>(),
            "rows": st.props.iter().take(req.top.unwrap_or(10)).map(props::row_json).collect::<Vec<_>>(),
        })),
        "disp" | "disp_apply" => Ok(json!({"plan": disp::cached().map(|p| disp::json_of(&p)), "queued": st.disp_cmd, "note": st.note, "verdict": st.report.as_ref().map(|r| verdict_text(r)), "over": over_text()})),
        o => Err(format!("op: heavy, wait, models, disp or disp_apply, not {o}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lost_dir(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("rh_lost_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("final")).unwrap();
        d
    }

    fn record(tool: &str, body: &str) -> String {
        format!("\r\n{LOG_RULE}======\r\nDate: 2026-11-29 04:34:29\r\nC:\\t\\{tool}++.exe -game g C:\\maps\\vbsp_map\r\n===============================\r\n{body}\r\n")
    }

    #[test]
    fn lost_models_come_from_the_run_that_made_the_map() {
        let d = lost_dir("run");
        std::fs::write(d.join("vbsp.log"), "Loading C:\\out\\.rh_build\\1-2-0\\map.vmf\nProcessing...\nFailed to load studio model: models\\RH_X\\lod\\Oak.mdl\nFailed to load studio model: models/rh_x/lod/oak.mdl\nFailed to load studio model: models/rh_x/lod/elm.mdl\n").unwrap();
        // earlier runs in the appended log and logs of other folders say nothing about this map
        std::fs::write(d.join("map.log"), record("vbsp", "Failed to load studio model: models/old.mdl")).unwrap();
        std::fs::write(d.join("final/map.log"), "Failed to load studio model: models/stump.mdl\n").unwrap();
        std::fs::write(d.join("map.bsp"), b"VBSP").unwrap();
        std::fs::write(d.join("final/map.bsp"), b"VBSP").unwrap();
        assert_eq!(lost_models(&d.join("final/map.bsp"), &[]), vec!["models/rh_x/lod/oak.mdl".to_string(), "models/rh_x/lod/elm.mdl".to_string()]);
        assert_eq!(lost_models(&d.join("map.bsp"), &["models/rh_x/lod/oak.mdl".to_string()]), vec!["models/rh_x/lod/elm.mdl".to_string()]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_later_run_that_left_no_map_is_not_this_map() {
        let d = lost_dir("later");
        let bsp = d.join("map.bsp");
        std::fs::write(&bsp, b"VBSP").unwrap();
        std::fs::write(d.join("vbsp.log"), "Loading C:/out/map.vmf\nFailed to load studio model: models/a.mdl\n").unwrap();
        let f = std::fs::File::options().write(true).open(&bsp).unwrap();
        f.set_modified(SystemTime::now() - std::time::Duration::from_secs(600)).unwrap();
        drop(f);
        assert!(lost_models(&bsp, &[]).is_empty());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_appended_log_gives_its_last_vbsp_record_only() {
        let d = lost_dir("appended");
        let bsp = d.join("map.bsp");
        std::fs::write(&bsp, b"VBSP").unwrap();
        let log = [
            record("vbsp", "Failed to load studio model: models/old.mdl"),
            record("vrad", "done"),
            record("vbsp", "Failed to load studio model: models/new.mdl"),
            record("vvis", "Failed to load studio model: models/not_vbsp.mdl"),
        ]
        .concat();
        std::fs::write(d.join("map.log"), log).unwrap();
        assert_eq!(lost_models(&bsp, &[]), vec!["models/new.mdl".to_string()]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_map_reads_its_own_vbsp_log_not_the_last_one_of_the_folder() {
        let d = lost_dir("shared");
        std::fs::write(d.join("a.bsp"), b"VBSP").unwrap();
        std::fs::write(d.join("b.bsp"), b"VBSP").unwrap();
        // b built last into the same folder
        std::fs::write(d.join("vbsp.log"), "Loading C:\\out\\.rh_build\\9-1-0\\b.vmf\nFailed to load studio model: models/b.mdl\n").unwrap();
        assert!(lost_models(&d.join("a.bsp"), &[]).is_empty());
        assert_eq!(lost_models(&d.join("b.bsp"), &[]), vec!["models/b.mdl".to_string()]);
        std::fs::write(d.join(crate::plainbuild::vbsp_log_name("a")), "Loading C:/out/.rh_build/5-1-0/a.vmf\nFailed to load studio model: models/a.mdl\n").unwrap();
        assert_eq!(lost_models(&d.join("a.bsp"), &[]), vec!["models/a.mdl".to_string()]);
        // kept with the map: a newer run of another map does not hide it
        let f = std::fs::File::options().write(true).open(d.join("a.bsp")).unwrap();
        f.set_modified(SystemTime::now() - std::time::Duration::from_secs(600)).unwrap();
        drop(f);
        assert_eq!(lost_models(&d.join("a.bsp"), &[]), vec!["models/a.mdl".to_string()]);
        // nor a later run of this map that was cancelled or failed and left the published map as it was
        std::fs::write(d.join("vbsp.log"), "Loading C:/out/.rh_build/7-1-0/a.vmf\nProcessing...\n").unwrap();
        assert_eq!(lost_models(&d.join("a.bsp"), &[]), vec!["models/a.mdl".to_string()]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_dotted_name_reads_its_own_appended_log() {
        let d = lost_dir("dotted");
        let bsp = d.join("house.v2.bsp");
        std::fs::write(&bsp, b"VBSP").unwrap();
        std::fs::write(d.join("house.v2.log"), record("vbsp", "Failed to load studio model: models/v2.mdl")).unwrap();
        std::fs::write(d.join("house.log"), record("vbsp", "Failed to load studio model: models/house.mdl")).unwrap();
        assert_eq!(lost_models(&bsp, &[]), vec!["models/v2.mdl".to_string()]);
        let _ = std::fs::remove_dir_all(&d);
    }

    /// An empty version 20 BSP; `packed` marks the face lump LZMA-compressed as bspzip -compress leaves it.
    fn empty_bsp(packed: bool) -> Vec<u8> {
        let mut b = b"VBSP".to_vec();
        b.extend(20i32.to_le_bytes());
        b.resize(8 + 16 * crate::bsp::HEADER_LUMPS + 4, 0);
        if packed {
            b[8 + 16 * 7 + 12..8 + 16 * 7 + 16].copy_from_slice(&56i32.to_le_bytes());
        }
        b
    }

    #[test]
    fn a_compressed_full_build_keeps_its_model_warning() {
        let d = lost_dir("packed");
        let fin = d.join("final/map.bsp");
        std::fs::write(d.join("vbsp.log"), "Loading C:/out/map.vmf\nFailed to load studio model: models/gone.mdl\n").unwrap();
        std::fs::write(d.join("map.bsp"), empty_bsp(false)).unwrap();
        std::fs::write(&fin, empty_bsp(true)).unwrap();
        assert!(heavy::read_faces(&crate::bsp::Bsp::read(&fin).unwrap()).is_err());
        // faces from the map the compilers left, the same build
        let (lost, rep) = read_build(&fin, &[]);
        assert_eq!(lost, vec!["models/gone.mdl".to_string()]);
        assert!(rep.is_ok());
        // a raw map newer than the packed copy is another build: no faces, the warning stays
        let f = std::fs::File::options().write(true).open(&fin).unwrap();
        f.set_modified(SystemTime::now() - std::time::Duration::from_secs(3)).unwrap();
        drop(f);
        let (lost, rep) = read_build(&fin, &[]);
        assert_eq!(lost, vec!["models/gone.mdl".to_string()]);
        assert!(rep.is_err());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn leaf_card_models_are_not_offered_a_lod() {
        let f = |cards: f32| props::Facts { ok: true, tris: 466, lods: 1, size: 190.0, static_prop: true, cards };
        assert!(!lod_can(&f(0.65)) && lod_wanted(&f(0.65)));
        assert!(lod_can(&f(0.29)));
    }
}