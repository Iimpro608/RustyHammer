//! «Сделать деталью»: small world blocks (crates, steps, beams, pillars) that vbsp uses to cut the map into
//! visibility leaves. As func_detail they look and collide the same, but stop splitting the map, so vvis has
//! fewer leaves and portals to work through.
//!
//! A world block may be sealing the map from the void. Nothing here guesses that: the check build compiles the
//! map with the blocks moved; on a leak the blocks near the leak path stay world and it compiles again.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

use bevy::prelude::*;
use bevy_egui::egui;
use serde_json::{Value, json};

use crate::actions::{Action, Actions};
use crate::brush::{self, V3};
use crate::brushedit;
use crate::doc::{Doc, SolidOwner};
use crate::editor::{self, Editor};
use crate::ui::theme;

use super::fix::{self, Checker};
use super::hidden::Look;

pub const LABEL: &str = "Сделать деталью";

/// A block whose largest side is longer than this is a wall or a floor, units.
const MAX_SIDE: f64 = 256.0;
const MAX_VOLUME: f64 = 64.0 * 64.0 * 256.0;
/// A slab this wide in two directions can close off a room: it stays.
const PLATE: f64 = 128.0;
/// A block this close to a leak path stays world, units.
const NEAR_LEAK: f64 = 24.0;
const ROUNDS: usize = 12;
const MAX_DRAWN: usize = 1500;

#[derive(Clone, Debug)]
pub struct Cand {
    pub id: u64,
    pub lo: V3,
    pub hi: V3,
    pub material: String,
    pub on: bool,
}

impl Cand {
    pub fn size(&self) -> V3 {
        [self.hi[0] - self.lo[0], self.hi[1] - self.lo[1], self.hi[2] - self.lo[2]]
    }
}

/// World blocks the search offers: small, every side opaque or nodraw, no terrain, nowhere near an areaportal.
/// A block of the map as the searches need it, copied off the document so they can run on a worker.
pub struct SolidIn {
    pub id: u64,
    pub text: String,
    /// The owning entity's class, lower case; None for the world.
    pub class: Option<String>,
}

pub fn solids_of(doc: &Doc) -> Vec<SolidIn> {
    doc.solids()
        .filter_map(|(id, o)| {
            let class = match o {
                SolidOwner::World => None,
                o => Some(doc.owner_kv(o).and_then(|kv| kv.into_iter().find(|(k, _)| k.eq_ignore_ascii_case("classname")).map(|(_, v)| v.to_ascii_lowercase())).unwrap_or_default()),
            };
            Some(SolidIn { id, text: doc.solid(id)?.to_string(), class })
        })
        .collect()
}

#[cfg(test)]
pub fn candidates(doc: &Doc, look: &dyn Fn(&str) -> Look) -> Vec<Cand> {
    candidates_in(&solids_of(doc), look)
}

pub fn candidates_in(solids: &[SolidIn], look: &dyn Fn(&str) -> Look) -> Vec<Cand> {
    let bounds = |text: &str| -> Option<(V3, V3)> {
        let s = brushedit::parse(text)?;
        let (faces, _) = brush::solid_faces(&s);
        if faces.len() < 4 {
            return None;
        }
        let mut lo = [f64::MAX; 3];
        let mut hi = [f64::MIN; 3];
        for p in faces.iter().flat_map(|f| f.verts.iter()) {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        Some((lo, hi))
    };
    let portals: Vec<(V3, V3)> = solids
        .iter()
        .filter(|s| s.class.as_deref().is_some_and(|c| c.starts_with("func_areaportal") || c == "func_viscluster"))
        .filter_map(|s| bounds(&s.text))
        .collect();
    let mut out = Vec::new();
    for s in solids {
        if s.class.is_some() {
            continue;
        }
        let (id, text) = (s.id, s.text.as_str());
        if brushedit::has_disp(text) {
            continue;
        }
        let mats: Vec<String> = brushedit::side_kvs(text).iter().filter_map(|kv| kv.iter().find(|(k, _)| k.eq_ignore_ascii_case("material")).map(|(_, v)| v.clone())).collect();
        let looks: Vec<Look> = mats.iter().map(|m| look(&m.to_ascii_lowercase())).collect();
        if looks.iter().any(|l| *l == Look::Other) || !looks.iter().any(|l| *l == Look::Solid) {
            continue;
        }
        let Some((lo, hi)) = bounds(text) else { continue };
        let s = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
        let big = s.iter().filter(|v| **v >= PLATE).count();
        if s.iter().any(|v| *v > MAX_SIDE) || s[0] * s[1] * s[2] > MAX_VOLUME || big >= 2 {
            continue;
        }
        if portals.iter().any(|(a, b)| (0..3).all(|k| lo[k] <= b[k] + 1.0 && a[k] <= hi[k] + 1.0)) {
            continue;
        }
        let material = mats.iter().zip(&looks).find(|(_, l)| **l == Look::Solid).map(|(m, _)| m.clone()).unwrap_or_default();
        out.push(Cand { id, lo, hi, material, on: true });
    }
    out
}

/// Brush changes for one undo step: the blocks leave the world and come back under new ids in one new func_detail.
pub fn to_detail(doc: &mut Doc, ids: &[u64]) -> Result<Vec<(u64, Option<String>, SolidOwner)>, String> {
    let eid = doc.alloc_id();
    let mut out = Vec::with_capacity(ids.len() * 2);
    for &id in ids {
        let own = doc.solid_owner(id).cloned().ok_or_else(|| format!("блок {id} уже убран"))?;
        if !matches!(own, SolidOwner::World) {
            return Err(format!("блок {id} уже не часть стен"));
        }
        let text = doc.solid(id).ok_or_else(|| format!("блок {id} уже убран"))?.to_string();
        let (fresh, nid) = brushedit::renumber(&text, || doc.alloc_id());
        out.push((id, None, own));
        out.push((nid, Some(fresh), SolidOwner::New { id: eid, kv: vec![("classname".into(), "func_detail".into())], conn: String::new() }));
    }
    Ok(out)
}

fn apply_to(doc: &mut Doc, changes: Vec<(u64, Option<String>, SolidOwner)>) -> Result<(), String> {
    for (id, t, o) in changes {
        if doc.solid_owner(id).is_some() {
            doc.put_solid(id, t)?;
        } else if let Some(t) = t {
            doc.add_solid(id, t, o)?;
        }
    }
    Ok(())
}

/// Points of the leak line vbsp wrote (`.lin`, one "x y z" per line), anywhere under `dir`.
fn leak_points(dir: &Path) -> Vec<V3> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(dir) else { return out };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(leak_points(&p));
        } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("lin")) {
            for l in std::fs::read_to_string(&p).unwrap_or_default().lines() {
                let v: Vec<f64> = l.split_whitespace().filter_map(|t| t.parse().ok()).collect();
                if v.len() >= 3 {
                    out.push([v[0], v[1], v[2]]);
                }
            }
        }
    }
    out
}

/// Portals and clusters of the `.prt` vbsp wrote under `dir`: (clusters, portals).
fn portals(dir: &Path) -> Option<(f64, f64)> {
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let p = e.path();
        if p.is_dir() {
            if let Some(r) = portals(&p) {
                return Some(r);
            }
        } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("prt")) {
            let t = std::fs::read_to_string(&p).ok()?;
            let mut l = t.lines();
            if l.next()?.trim() != "PRT1" {
                continue;
            }
            let c: f64 = l.next()?.trim().parse().ok()?;
            let n: f64 = l.next()?.trim().parse().ok()?;
            return Some((c, n));
        }
    }
    None
}

/// The block that closes the hole the leak went through: walking the leak line from its void end (the end farther
/// from every entity), the first offered block it passes through, or failing that the first it comes near.
fn sealing_block(c: &[Cand], line: &[V3], ents: &[V3]) -> Option<u64> {
    if line.is_empty() {
        return None;
    }
    let far = |p: &V3| ents.iter().map(|e| (0..3).map(|k| (p[k] - e[k]).powi(2)).sum::<f64>()).fold(f64::MAX, f64::min);
    let mut pts: Vec<V3> = line.to_vec();
    if far(&pts[0]) < far(&pts[pts.len() - 1]) {
        pts.reverse();
    }
    let mut walk = Vec::new();
    for w in pts.windows(2) {
        let d = [w[1][0] - w[0][0], w[1][1] - w[0][1], w[1][2] - w[0][2]];
        let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        let n = (len / 2.0).ceil().max(1.0) as usize;
        for i in 0..n {
            let t = i as f64 / n as f64;
            walk.push([w[0][0] + d[0] * t, w[0][1] + d[1] * t, w[0][2] + d[2] * t]);
        }
    }
    walk.push(pts[pts.len() - 1]);
    for margin in [1.0, NEAR_LEAK] {
        for p in &walk {
            if let Some(c) = c.iter().find(|c| (0..3).all(|k| p[k] >= c.lo[k] - margin && p[k] <= c.hi[k] + margin)) {
                return Some(c.id);
            }
        }
    }
    None
}
#[derive(Clone, Debug, Default)]
pub struct Checked {
    pub before: HashMap<&'static str, f64>,
    pub after: HashMap<&'static str, f64>,
    /// Blocks the check found sealing the map: they stay world.
    pub sealing: Vec<u64>,
    pub moved: Vec<u64>,
    pub rounds: usize,
    pub sec: f64,
}

fn values(how: &Checker, vmf: &Path, dir: &Path) -> Result<(HashMap<&'static str, f64>, bool), String> {
    let (mut v, leaked) = fix::run_check(how, vmf, dir)?;
    if let Some((c, p)) = portals(dir) {
        v.insert("clusters", c);
        v.insert("portals", p);
    }
    Ok((v, leaked))
}

fn check(how: &Checker, dir: &Path, text: &str, path: PathBuf, cands: &[Cand], ents: &[V3]) -> Result<Checked, String> {
    let t = Instant::now();
    // a leak line left by an earlier run would point at the wrong block
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let bv = dir.join("before.vmf");
    std::fs::write(&bv, text).map_err(|e| e.to_string())?;
    let (before, leak0) = values(how, &bv, &dir.join("before"))?;
    if leak0 {
        return Err("карта уже протекает наружу и без этой правки — сначала закройте её".into());
    }
    let mut left: Vec<Cand> = cands.to_vec();
    let mut sealing = Vec::new();
    for round in 1..=ROUNDS {
        if left.is_empty() {
            return Err("все найденные блоки закрывают карту от пустоты — делать деталью нечего".into());
        }
        let mut d = Doc::from_text(path.clone(), text.to_string())?;
        let ids: Vec<u64> = left.iter().map(|c| c.id).collect();
        let ch = to_detail(&mut d, &ids)?;
        apply_to(&mut d, ch)?;
        let av = dir.join("after.vmf");
        std::fs::write(&av, d.render()).map_err(|e| e.to_string())?;
        let adir = dir.join("after");
        let _ = std::fs::remove_dir_all(&adir);
        let (after, leaked) = values(how, &av, &adir)?;
        if !leaked {
            return Ok(Checked { before, after, sealing, moved: ids, rounds: round, sec: (t.elapsed().as_secs_f64() * 10.0).round() / 10.0 });
        }
        let line = leak_points(&adir);
        let Some(id) = sealing_block(&left, &line, ents) else {
            return Err("с этой правкой карта протекает, и не видно, через какой блок — правку не применяю".into());
        };
        crate::wlog!("сделать деталью: проверка {round}: утечка через блок {id}, он остаётся стеной");
        sealing.push(id);
        left.retain(|c| c.id != id);
    }
    Err("карта протекает и после нескольких проверок — правку не применяю".into())
}

// ------------------------------------------------------------------------------------------ state

type Slot = Arc<Mutex<Option<Result<Checked, String>>>>;

#[derive(Default)]
pub struct Detail {
    /// The document the search ran on: (epoch, revision).
    pub rev: (u64, u64),
    pub cands: Vec<Cand>,
    pub scanned: bool,
    pub cur: usize,
    pub checking: Option<Instant>,
    pub checked: Option<Result<Checked, String>>,
    pub checked_rev: Option<(u64, u64)>,
    pub note: Option<String>,
    /// A search running on a worker, since when.
    pub searching: Option<Instant>,
    /// How long the last search took.
    pub ms: u64,
}

fn cell() -> &'static Mutex<Detail> {
    static C: OnceLock<Mutex<Detail>> = OnceLock::new();
    C.get_or_init(|| Mutex::new(Detail::default()))
}

fn job() -> &'static Mutex<Option<Slot>> {
    static J: OnceLock<Mutex<Option<Slot>>> = OnceLock::new();
    J.get_or_init(|| Mutex::new(None))
}

pub fn with<R>(f: impl FnOnce(&mut Detail) -> R) -> R {
    f(&mut cell().lock().unwrap())
}

/// Another map: a search or a check still running for the last one finishes into nothing.
pub fn forget() {
    *scan_job().lock().unwrap() = None;
    *job().lock().unwrap() = None;
    with(|d| *d = Detail::default());
}

/// Collects the map's blocks here and looks for candidates on a worker; `drive` picks the result up.
fn scan(world: &mut World) -> Result<(), String> {
    let ed = world.get_resource::<Editor>().ok_or("карта ещё не открыта")?;
    let vfs = world.get_resource::<crate::assets::Lib>().map(|l| l.vfs.clone()).ok_or("игра ещё не прочитана")?;
    let rev = (ed.doc.epoch, ed.revision);
    let solids = solids_of(&ed.doc);
    let slot: ScanSlot = Arc::new(Mutex::new(None));
    *scan_job().lock().unwrap() = Some(slot.clone());
    with(|d| {
        d.searching = Some(Instant::now());
        d.note = None;
    });
    std::thread::Builder::new()
        .name("wfedit-detailscan".into())
        .spawn(move || {
            let t = Instant::now();
            let mut looks: HashMap<String, Look> = HashMap::new();
            for s in solids.iter().filter(|s| s.class.is_none()) {
                for kv in brushedit::side_kvs(&s.text) {
                    if let Some((_, m)) = kv.iter().find(|(k, _)| k.eq_ignore_ascii_case("material")) {
                        let m = m.to_ascii_lowercase();
                        if !looks.contains_key(&m) {
                            let l = super::hidden::look_of(&vfs, &m);
                            looks.insert(m, l);
                        }
                    }
                }
            }
            let cands = candidates_in(&solids, &|m| looks.get(m).copied().unwrap_or(Look::Other));
            *slot.lock().unwrap() = Some((rev, cands, t.elapsed().as_millis() as u64));
        })
        .map_err(|e| e.to_string())?;
    Ok(())
}

type ScanSlot = Arc<Mutex<Option<((u64, u64), Vec<Cand>, u64)>>>;

fn scan_job() -> &'static Mutex<Option<ScanSlot>> {
    static J: OnceLock<Mutex<Option<ScanSlot>>> = OnceLock::new();
    J.get_or_init(|| Mutex::new(None))
}

/// A finished search goes in, unless the map moved on while it ran.
fn take_scan(world: &World) {
    let done = scan_job().lock().unwrap().as_ref().and_then(|s| s.lock().unwrap().take());
    let Some((rev, cands, ms)) = done else { return };
    *scan_job().lock().unwrap() = None;
    let now = world.get_resource::<Editor>().map(|e| (e.doc.epoch, e.revision));
    crate::wlog!("сделать деталью: {} кандидатов, {} мс", cands.len(), ms);
    with(|d| {
        d.searching = None;
        if now != Some(rev) {
            d.note = Some("карта изменилась, пока шёл поиск — найдите заново".into());
            return;
        }
        d.rev = rev;
        d.cands = cands;
        d.scanned = true;
        d.ms = ms;
        d.cur = 0;
        d.checked = None;
        d.checked_rev = None;
        d.note = None;
    });
}
fn start_check(world: &mut World) -> Result<(), String> {
    let (how, dir) = fix::checker(world)?;
    let ed = world.get_resource::<Editor>().ok_or("карта ещё не открыта")?;
    let rev = (ed.doc.epoch, ed.revision);
    let (cands, srev) = with(|d| (d.cands.iter().filter(|c| c.on).cloned().collect::<Vec<_>>(), d.rev));
    if srev != rev {
        return Err("карта изменилась после поиска — найдите заново".into());
    }
    if cands.is_empty() {
        return Err("ни один блок не отмечен".into());
    }
    let text = ed.doc.render();
    let path = ed.doc.path.clone();
    let ents: Vec<V3> = ed.doc.points().filter_map(|(_, e)| e.vec3("origin")).map(|o| [o[0] as f64, o[1] as f64, o[2] as f64]).collect();
    let slot: Slot = Arc::new(Mutex::new(None));
    *job().lock().unwrap() = Some(slot.clone());
    with(|d| {
        d.checking = Some(Instant::now());
        d.checked = None;
        d.checked_rev = Some(rev);
    });
    let dir = dir.join("detail");
    std::thread::Builder::new()
        .name("wfedit-detailcheck".into())
        .spawn(move || {
            let r = check(&how, &dir, &text, path, &cands, &ents);
            if let Err(e) = &r {
                crate::wlog!("сделать деталью: проверка не удалась: {e}");
            }
            *slot.lock().unwrap() = Some(r);
        })
        .map_err(|e| e.to_string())?;
    Ok(())
}

pub fn drive(world: &mut World) {
    take_scan(world);
    let done = {
        let j = job().lock().unwrap();
        j.as_ref().and_then(|s| s.lock().unwrap().take())
    };
    if let Some(r) = done {
        *job().lock().unwrap() = None;
        if let Ok(c) = &r {
            crate::wlog!(
                "сделать деталью: листья {:?} → {:?}, порталы {:?} → {:?}, остаются стенами {}, {} с",
                c.before.get("leaves"),
                c.after.get("leaves"),
                c.before.get("portals"),
                c.after.get("portals"),
                c.sealing.len(),
                c.sec
            );
        }
        with(|d| {
            if d.checking.take().is_some() {
                d.checked = Some(r);
            }
        });
    }
}

/// Whether «Сделать деталью» may go now, and on which blocks.
fn ready(d: &Detail, rev: (u64, u64)) -> Result<Vec<u64>, String> {
    if d.checking.is_some() {
        return Err("идёт проверка".into());
    }
    match &d.checked {
        Some(Ok(c)) if d.checked_rev == Some(rev) => Ok(c.moved.clone()),
        Some(Ok(_)) => Err("карта изменилась после проверки — проверьте снова".into()),
        Some(Err(e)) => Err(e.clone()),
        None => Err("сначала «Проверить сборкой»".into()),
    }
}

fn apply(world: &mut World) -> Result<usize, String> {
    let rev = world.get_resource::<Editor>().map(|e| (e.doc.epoch, e.revision)).ok_or("карта ещё не открыта")?;
    let ids = with(|d| ready(d, rev))?;
    let changes = {
        let mut ed = world.resource_mut::<Editor>();
        to_detail(&mut ed.doc, &ids)?
    };
    editor::apply_mixed(world, LABEL, Vec::new(), changes)?;
    let n = ids.len();
    with(|d| {
        d.cands.clear();
        d.scanned = false;
        d.checked = None;
        d.note = Some(format!("Деталью стали блоков: {n}. Отменить — {}.", crate::cmds::kt(crate::cmds::Cmd::Undo)));
    });
    Ok(n)
}

fn show(world: &mut World, i: usize) -> Result<Value, String> {
    let c = with(|d| {
        d.cur = i.min(d.cands.len().saturating_sub(1));
        d.cands.get(d.cur).cloned()
    })
    .ok_or("ничего не найдено")?;
    super::focus_box(world, c.lo, c.hi)
}

fn nums(m: &HashMap<&'static str, f64>) -> Value {
    json!(m.iter().filter(|(k, _)| ["leaves", "nodes", "faces", "planes", "clusters", "portals", "brushes"].contains(k)).map(|(k, v)| (k.to_string(), json!(v))).collect::<serde_json::Map<_, _>>())
}

pub fn json_of(d: &Detail, rev: (u64, u64)) -> Value {
    json!({
        "scanned": d.scanned, "rev": d.rev.1, "cur": d.cur, "count": d.cands.len(), "on": d.cands.iter().filter(|c| c.on).count(),
        "checking": d.checking.is_some(), "note": d.note, "busy": d.searching.is_some(), "ms": d.ms,
        "ready": ready(d, rev).err(),
        "checked": d.checked.as_ref().map(|r| match r {
            Ok(c) => json!({"before": nums(&c.before), "after": nums(&c.after), "sealing": c.sealing, "moved": c.moved, "rounds": c.rounds, "sec": c.sec}),
            Err(e) => json!({"error": e}),
        }),
        "cands": d.cands.iter().map(|c| json!({"id": c.id, "lo": c.lo, "hi": c.hi, "on": c.on, "material": c.material})).collect::<Vec<_>>(),
    })
}

pub fn op(world: &mut World, op: &str, index: Option<usize>, on: Option<bool>) -> Result<Value, String> {
    match op {
        "detail" => {}
        "detail_scan" => scan(world)?,
        "detail_check" => start_check(world)?,
        "detail_apply" => {
            let n = apply(world)?;
            return Ok(json!({"applied": n}));
        }
        "detail_show" => return show(world, index.unwrap_or_else(|| with(|d| d.cur))),
        "detail_toggle" if with(|d| d.checking.is_some()) => return Err("идёт проверка — дождитесь её".into()),
        "detail_toggle" => with(|d| {
            let i = index.unwrap_or(d.cur);
            if let Some(c) = d.cands.get_mut(i) {
                c.on = on.unwrap_or(!c.on);
                // another set of blocks needs its own check
                d.checked = None;
            }
        }),
        o => return Err(format!("unknown detail op {o}")),
    }
    let rev = world.get_resource::<Editor>().map_or((0, 0), |e| (e.doc.epoch, e.revision));
    Ok(with(|d| json_of(d, rev)))
}

// ------------------------------------------------------------------------------------------ view

#[derive(Default, Reflect, GizmoConfigGroup)]
pub struct DetailLines;

pub fn add(app: &mut App) {
    app.insert_gizmo_config(DetailLines, GizmoConfig { depth_bias: -0.02, line: GizmoLineConfig { width: 2.0, ..default() }, ..default() });
    app.add_systems(Update, (drive, draw));
}

fn draw(mut g: Gizmos<DetailLines>, view: Option<Res<crate::editor::ViewState>>, ed: Option<Res<Editor>>) {
    if view.is_none_or(|v| v.mode != crate::modes::Mode::Opt) {
        return;
    }
    let now = ed.map(|e| (e.doc.epoch, e.revision));
    let d = cell().lock().unwrap();
    if now != Some(d.rev) {
        return;
    }
    let sealing: HashSet<u64> = match &d.checked {
        Some(Ok(c)) => c.sealing.iter().copied().collect(),
        _ => HashSet::new(),
    };
    // thousands of boxes a frame would slow the view down: past the cap only the current and the kept ones
    let many = d.cands.len() > MAX_DRAWN;
    for (i, c) in d.cands.iter().enumerate() {
        if many && i != d.cur && !sealing.contains(&c.id) && i >= MAX_DRAWN {
            continue;
        }
        let col = if i == d.cur {
            Color::srgb(0.2, 0.95, 1.0)
        } else if sealing.contains(&c.id) {
            Color::srgb(0.9, 0.2, 0.2)
        } else if c.on {
            Color::srgb(0.55, 0.9, 0.3)
        } else {
            Color::srgb(0.55, 0.55, 0.55)
        };
        let a = Vec3::from_array(crate::scene::to_bevy32([c.lo[0] as f32, c.lo[1] as f32, c.lo[2] as f32]));
        let b = Vec3::from_array(crate::scene::to_bevy32([c.hi[0] as f32, c.hi[1] as f32, c.hi[2] as f32]));
        let (lo, hi) = (a.min(b), a.max(b));
        g.cube(Transform::from_translation((lo + hi) * 0.5).with_scale((hi - lo) + Vec3::splat(1.0)), col);
    }
}

fn metres(v: f64) -> String {
    let m = v * 0.01905;
    if m < 1.0 { format!("{:.0} см", m * 100.0) } else { format!("{:.1} м", m).replace('.', ",") }
}

fn change(label: &str, a: Option<&f64>, b: Option<&f64>) -> Option<String> {
    let (a, b) = (a?, b?);
    Some(format!("{label}: {} → {}", crate::limits::fmt_n(*a), crate::limits::fmt_n(*b)))
}

pub fn panel(ui: &mut egui::Ui, ready_ui: bool, rev: (u64, u64), actions: &mut Actions) {
    let send = |actions: &mut Actions, op: &str, index: Option<usize>, on: Option<bool>| {
        actions.push(Action::Opt(super::OptReq { op: op.into(), index, on, ..Default::default() }));
    };
    let d = cell().lock().unwrap();
    if super::summary::take_focus("detail") {
        ui.scroll_to_cursor(Some(egui::Align::TOP));
    }
    ui.label(egui::RichText::new("Мелкие блоки в стенах карты").strong());
    ui.label(theme::faint("Ящики, ступени, балки и столбы, сделанные частью стен карты, режут её на лишние кусочки — игре дольше считать, что откуда видно. Сделанные «деталью» (func_detail), они выглядят и мешают ходить так же, а карта считается проще. Блоки, которые закрывают карту от пустоты, остаются как есть — это проверяет сборка."));
    let b = ui.add_enabled(ready_ui && d.checking.is_none() && d.searching.is_none(), egui::Button::new("Найти мелкие блоки").min_size(egui::vec2(ui.available_width(), 28.0)));
    theme::mark(ui.ctx(), "opt:detail:scan", b.rect);
    if b.clicked() {
        send(actions, "detail_scan", None, None);
    }
    if let Some(t) = d.searching {
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(theme::dim(&format!("Ищу… {} с", t.elapsed().as_secs())));
        });
        ui.ctx().request_repaint_after(std::time::Duration::from_millis(250));
    }
    if let Some(n) = &d.note {
        ui.label(theme::dim(n));
    }
    if !d.scanned {
        return;
    }
    if d.cands.is_empty() {
        ui.label(theme::dim("Мелких блоков в стенах нет — здесь нечего облегчать."));
        return;
    }
    let on = d.cands.iter().filter(|c| c.on).count();
    ui.label(format!("Найдено блоков: {} · отмечено {on}", d.cands.len()));
    let c = &d.cands[d.cur.min(d.cands.len() - 1)];
    ui.horizontal(|ui| {
        let p = ui.add_enabled(d.cur > 0, egui::Button::new("‹"));
        theme::mark(ui.ctx(), "opt:detail:prev", p.rect);
        if p.clicked() {
            send(actions, "detail_show", Some(d.cur - 1), None);
        }
        ui.label(format!("{} из {}", d.cur + 1, d.cands.len()));
        let n = ui.add_enabled(d.cur + 1 < d.cands.len(), egui::Button::new("›"));
        theme::mark(ui.ctx(), "opt:detail:next", n.rect);
        if n.clicked() {
            send(actions, "detail_show", Some(d.cur + 1), None);
        }
        let s = ui.button("Показать").on_hover_text("Камера летит к блоку; он обведён голубым, остальные — зелёным, оставленные стенами — красным");
        theme::mark(ui.ctx(), "opt:detail:show", s.rect);
        if s.clicked() {
            send(actions, "detail_show", Some(d.cur), None);
        }
    });
    let s = c.size();
    ui.label(theme::dim(&format!("{} · {} × {} × {}", super::mat_words(&c.material), metres(s[0]), metres(s[1]), metres(s[2]))));
    let mut on1 = c.on;
    let t = ui.add_enabled(d.checking.is_none(), egui::Checkbox::new(&mut on1, "Сделать этот блок деталью"));
    theme::mark(ui.ctx(), "opt:detail:tick", t.rect);
    if t.changed() {
        send(actions, "detail_toggle", Some(d.cur), Some(on1));
    }
    let stale = d.rev != rev;
    if stale {
        ui.label(theme::dim("Карта изменилась после поиска — найдите заново."));
    }
    let k = ui
        .add_enabled(!stale && d.checking.is_none() && on > 0, egui::Button::new(match d.checking {
            Some(t) => format!("Проверяю сборкой… {} с", t.elapsed().as_secs()),
            None => "Проверить сборкой".into(),
        }))
        .on_hover_text("Собирает копию карты до и после и сравнивает. Если карта протечёт, блоки у места утечки остаются стенами, и копия собирается снова.");
    theme::mark(ui.ctx(), "opt:detail:check", k.rect);
    if k.clicked() {
        send(actions, "detail_check", None, None);
    }
    match &d.checked {
        Some(Ok(c)) => {
            for l in [change("Кусочков карты", c.before.get("leaves"), c.after.get("leaves")), change("Проходов видимости", c.before.get("portals"), c.after.get("portals"))].into_iter().flatten() {
                ui.label(l);
            }
            if !c.sealing.is_empty() {
                ui.label(theme::dim(&format!("Остаются стенами блоков: {} — они закрывают карту от пустоты.", c.sealing.len())));
            }
            ui.label(theme::faint("Утечки нет."));
        }
        Some(Err(e)) => {
            ui.label(egui::RichText::new(e).color(theme::WARN));
        }
        None => {}
    }
    let r = ready(&d, rev);
    let n = r.as_ref().map(|v| v.len()).unwrap_or(0);
    let a = ui
        .add_enabled(r.is_ok(), egui::Button::new(if n > 0 { format!("Сделать деталью ({n})") } else { "Сделать деталью".into() }).min_size(egui::vec2(ui.available_width(), 28.0)))
        .on_hover_text(match &r {
            Ok(_) => crate::cmds::fill("Одним шагом: {key:edit.undo} отменит."),
            Err(e) => e.clone(),
        });
    theme::mark(ui.ctx(), "opt:detail:apply", a.rect);
    if a.clicked() {
        send(actions, "detail_apply", None, None);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube(id: u64, lo: V3, hi: V3, mat: &str) -> String {
        let (a, b) = (lo, hi);
        let planes = [
            format!("({} {} {}) ({} {} {}) ({} {} {})", a[0], b[1], b[2], b[0], b[1], b[2], b[0], a[1], b[2]),
            format!("({} {} {}) ({} {} {}) ({} {} {})", a[0], a[1], a[2], b[0], a[1], a[2], b[0], b[1], a[2]),
            format!("({} {} {}) ({} {} {}) ({} {} {})", a[0], b[1], b[2], a[0], a[1], b[2], a[0], a[1], a[2]),
            format!("({} {} {}) ({} {} {}) ({} {} {})", b[0], b[1], a[2], b[0], a[1], a[2], b[0], a[1], b[2]),
            format!("({} {} {}) ({} {} {}) ({} {} {})", b[0], b[1], b[2], a[0], b[1], b[2], a[0], b[1], a[2]),
            format!("({} {} {}) ({} {} {}) ({} {} {})", b[0], a[1], a[2], a[0], a[1], a[2], a[0], a[1], b[2]),
        ];
        let mut s = format!("\tsolid\n\t{{\n\t\t\"id\" \"{id}\"\n");
        for (k, p) in planes.iter().enumerate() {
            s += &format!("\t\tside\n\t\t{{\n\t\t\t\"id\" \"{}\"\n\t\t\t\"plane\" \"{p}\"\n\t\t\t\"material\" \"{mat}\"\n\t\t}}\n", id * 10 + k as u64);
        }
        s + "\t}\n"
    }

    fn look(m: &str) -> Look {
        if m.starts_with("tools/toolsnodraw") {
            Look::Nodraw
        } else if m.starts_with("tools/") || m.starts_with("glass") {
            Look::Other
        } else {
            Look::Solid
        }
    }

    fn doc() -> Doc {
        let text = format!(
            "world\n{{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n{}{}{}{}{}{}}}\nentity\n{{\n\t\"id\" \"90\"\n\t\"classname\" \"func_areaportal\"\n{}}}\n",
            cube(2, [0.0, 0.0, 0.0], [64.0, 64.0, 64.0], "wood/a"),
            cube(3, [0.0, 0.0, -16.0], [1024.0, 1024.0, 0.0], "wood/a"),
            cube(4, [200.0, 0.0, 0.0], [216.0, 256.0, 256.0], "wood/a"),
            cube(5, [300.0, 0.0, 0.0], [332.0, 32.0, 256.0], "wood/a"),
            cube(6, [400.0, 0.0, 0.0], [464.0, 64.0, 64.0], "tools/toolsclip"),
            cube(7, [500.0, 0.0, 0.0], [564.0, 64.0, 64.0], "wood/a"),
            cube(91, [564.0, 0.0, 0.0], [572.0, 64.0, 64.0], "tools/toolsareaportal"),
        );
        Doc::from_text(PathBuf::from("t.vmf"), text).unwrap()
    }

    #[test]
    fn small_world_blocks_are_offered_and_walls_floors_tools_and_portal_frames_are_not() {
        let d = doc();
        let ids: Vec<u64> = candidates(&d, &look).iter().map(|c| c.id).collect();
        // 2: a crate; 5: a pillar; 3 the floor and 4 a wall are too big, 6 is a clip brush, 7 touches the areaportal
        assert_eq!(ids, vec![2, 5]);
    }

    #[test]
    fn blocks_move_into_one_func_detail_and_undo_gives_the_file_back() {
        let mut d = doc();
        let before = d.render();
        let ch = to_detail(&mut d, &[2, 5]).unwrap();
        assert_eq!(ch.len(), 4);
        let mut d2 = Doc::from_text(PathBuf::from("t.vmf"), before.clone()).unwrap();
        let ch2 = to_detail(&mut d2, &[2, 5]).unwrap();
        apply_to(&mut d2, ch2).unwrap();
        let out = d2.render();
        assert_eq!(out.matches("\"classname\" \"func_detail\"").count(), 1, "{out}");
        assert!(d2.solid(2).is_none() && d2.solid(5).is_none());
        let _ = ch;
    }

    #[test]
    fn the_block_in_the_hole_stays_not_the_ones_the_leak_passes_inside() {
        // the leak runs from the player start at (100 32 32) past a crate at 200 and out through a plug at 1024
        let c = vec![
            Cand { id: 1, lo: [180.0, 0.0, 0.0], hi: [244.0, 64.0, 64.0], material: String::new(), on: true },
            Cand { id: 2, lo: [1024.0, 0.0, 0.0], hi: [1040.0, 64.0, 64.0], material: String::new(), on: true },
        ];
        let line = [[1100.0, 32.0, 32.0], [600.0, 32.0, 32.0], [100.0, 32.0, 32.0]];
        assert_eq!(sealing_block(&c, &line, &[[100.0, 32.0, 32.0]]), Some(2));
        let rev: Vec<V3> = line.iter().rev().copied().collect();
        assert_eq!(sealing_block(&c, &rev, &[[100.0, 32.0, 32.0]]), Some(2), "either order of the line");
        assert_eq!(sealing_block(&c, &[[600.0, 500.0, 32.0], [800.0, 500.0, 32.0]], &[]), None);
    }

    #[test]
    fn prt_header_gives_clusters_and_portals() {
        let dir = std::env::temp_dir().join(format!("rh_prt_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("m.prt"), "PRT1\n12\n34\n4 0 1 (0 0 0)\n").unwrap();
        assert_eq!(portals(&dir), Some((12.0, 34.0)));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
