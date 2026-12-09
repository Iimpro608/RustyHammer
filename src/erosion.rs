//! «Обветрить»: a pass of thermal erosion over the brush circle. Ground steeper than the angle of repose slides
//! down to its lower neighbours until the slopes settle; the scree gathers at their feet. The pass runs on its own
//! thread over a copy of the heights, stops at a time limit or when cancelled, and is written as one undo step
//! together with the things standing on the ground.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use bevy::prelude::*;

use crate::brush::V3;
use crate::sculpt::Falloff;
use crate::terrain::Terrain;
use crate::ui::UiState;

/// Slopes steeper than this (rise over run, about 31°) slide.
const TALUS: f64 = 0.6;
/// Share of the excess a vertex gives away per step; half keeps the pass stable.
const SHARE: f64 = 0.25;
/// A pass stops here and keeps what it has done.
const LIMIT: Duration = Duration::from_secs(4);
/// Moves below this are not written.
const MIN_MOVE: f64 = 0.05;

/// Heights, neighbours (index, horizontal distance) and how much each vertex may change (0..1) of one pass.
pub struct Field {
    pub z: Vec<f64>,
    pub nb: Vec<Vec<(u32, f64)>>,
    pub w: Vec<f64>,
}

/// Thermal erosion of `f` for `steps` steps. `done` gets the steps finished; returns None when cancelled.
pub fn erode(f: &Field, steps: usize, cancel: &AtomicBool, done: &AtomicU32, until: Instant) -> Option<Vec<f64>> {
    let n = f.z.len();
    let mut z = f.z.clone();
    let mut d = vec![0.0f64; n];
    for s in 0..steps {
        if cancel.load(Ordering::Relaxed) {
            return None;
        }
        if Instant::now() > until {
            break;
        }
        d.iter_mut().for_each(|x| *x = 0.0);
        let mut moved = false;
        for i in 0..n {
            if f.w[i] <= 0.0 {
                continue;
            }
            let (mut tot, mut most) = (0.0, 0.0f64);
            for &(j, dist) in &f.nb[i] {
                let e = z[i] - z[j as usize] - TALUS * dist;
                if e > 0.0 {
                    tot += e;
                    most = most.max(e);
                }
            }
            if most <= 1e-4 {
                continue;
            }
            moved = true;
            let give = SHARE * most;
            d[i] -= give;
            for &(j, dist) in &f.nb[i] {
                let e = z[i] - z[j as usize] - TALUS * dist;
                if e > 0.0 {
                    d[j as usize] += give * e / tot;
                }
            }
        }
        for i in 0..n {
            z[i] += d[i];
        }
        done.store(s as u32 + 1, Ordering::Relaxed);
        if !moved {
            break;
        }
    }
    // the brush fades the result toward its rim
    Some((0..n).map(|i| f.z[i] + (z[i] - f.z[i]) * f.w[i].clamp(0.0, 1.0)).collect())
}

struct Job {
    cancel: Arc<AtomicBool>,
    done: Arc<AtomicU32>,
    steps: usize,
    rx: Mutex<mpsc::Receiver<Option<Vec<f64>>>>,
    rev: u64,
    under: usize,
    c: V3,
    r: f64,
    keys: Vec<(i64, i64)>,
}

#[derive(Resource, Default)]
pub struct Erosion {
    job: Option<Job>,
    pub passes: u32,
    pub moved: usize,
}

pub fn add(app: &mut App) {
    app.init_resource::<Erosion>().add_systems(Update, poll);
}

/// A pass still running belongs to the map it was started on: the next one's ground starts again at the same
/// revision, so its result would be written there. It is stopped and forgotten.
pub fn map_replaced(world: &mut World) {
    if let Some(mut e) = world.get_resource_mut::<Erosion>() {
        if let Some(job) = e.job.take() {
            job.cancel.store(true, Ordering::Relaxed);
        }
    }
    if let Some(mut u) = world.get_resource_mut::<UiState>() {
        u.terrain.erode_busy = None;
        // a Stop pressed for the old pass must not stop the first one on the next map
        u.terrain.erode_cancel = false;
    }
}

/// Border vertices of neighbouring squares share a spot: one height for all of them.
fn key(v: V3) -> (i64, i64) {
    ((v[0] * 2.0).round() as i64, (v[1] * 2.0).round() as i64)
}

/// The field under the brush circle at `c`: every vertex of the reached ground, each spot once.
fn field(t: &mut Terrain, under: usize, c: V3, r: f64, walls: Option<&crate::blockwall::Walls>) -> (Field, Vec<(i64, i64)>) {
    let band = r + 64.0;
    let reach = r * 1.25;
    let surf = t.surface(under, c, reach);
    let mut ids: HashMap<(i64, i64), usize> = HashMap::new();
    let mut keys = Vec::new();
    let mut f = Field { z: Vec::new(), nb: Vec::new(), w: Vec::new() };
    let mut node: HashMap<(usize, usize), usize> = HashMap::new();
    for &pi in &surf {
        let p = &t.patches[pi];
        for (k, v) in p.pos.iter().enumerate() {
            let d = ((v[0] - c[0]).powi(2) + (v[1] - c[1]).powi(2)).sqrt();
            if d > reach || (v[2] - c[2]).abs() > band || crate::sculpt::covered(t, &surf, pi, *v, c[2]) || walls.is_some_and(|w| !w.open(c, *v)) {
                continue;
            }
            let kk = key(*v);
            let i = *ids.entry(kk).or_insert_with(|| {
                keys.push(kk);
                f.z.push(v[2]);
                f.nb.push(Vec::new());
                f.w.push(if d < r { Falloff::Smooth.w(d / r) } else { 0.0 });
                f.z.len() - 1
            });
            node.insert((pi, k), i);
        }
    }
    for &pi in &surf {
        let p = &t.patches[pi];
        let n = p.n;
        for row in 0..n {
            for col in 0..n {
                let Some(&a) = node.get(&(pi, row * n + col)) else { continue };
                for (dr, dc) in [(0i64, 1i64), (1, 0), (1, 1), (1, -1)] {
                    let (rr, cc) = (row as i64 + dr, col as i64 + dc);
                    if rr < 0 || cc < 0 || rr >= n as i64 || cc >= n as i64 {
                        continue;
                    }
                    let Some(&b) = node.get(&(pi, rr as usize * n + cc as usize)) else { continue };
                    if a == b || f.nb[a].iter().any(|x| x.0 as usize == b) {
                        continue;
                    }
                    let (va, vb) = (p.pos[row * n + col], p.pos[rr as usize * n + cc as usize]);
                    let dist = ((va[0] - vb[0]).powi(2) + (va[1] - vb[1]).powi(2)).sqrt();
                    f.nb[a].push((b as u32, dist));
                    f.nb[b].push((a as u32, dist));
                }
            }
        }
    }
    (f, keys)
}

/// Steps of one pass for the brush strength (35, the default, gives 140).
pub fn steps_for(strength: f64) -> usize {
    (strength * 4.0).round().max(8.0) as usize
}

/// Called by the «Рельеф» tool's viewport while «Обветрить» is the brush.
pub fn viewport(world: &mut World, under: Option<usize>, at: Option<V3>, over_ui: bool, just_pressed: bool) {
    if !just_pressed || over_ui || world.resource::<Erosion>().job.is_some() {
        return;
    }
    let (Some(under), Some(c)) = (under, at) else { return };
    let (r, s) = {
        let t = &world.resource::<UiState>().terrain;
        (t.radius as f64, t.strength as f64)
    };
    start(world, under, c, r, steps_for(s));
}

pub fn start(world: &mut World, under: usize, c: V3, r: f64, steps: usize) {
    let reach = r * 1.25;
    let walls = crate::blockwall::near(world, [c[0] - reach, c[1] - reach], [c[0] + reach, c[1] + reach]);
    let (f, keys, rev) = world.resource_scope(|_, mut t: Mut<Terrain>| {
        let (f, keys) = field(&mut t, under, c, r, walls.as_ref());
        (f, keys, t.rev)
    });
    let cancel = Arc::new(AtomicBool::new(false));
    let done = Arc::new(AtomicU32::new(0));
    let (tx, rx) = mpsc::channel();
    let (cc, dd) = (cancel.clone(), done.clone());
    let until = Instant::now() + LIMIT;
    let spawned = std::thread::Builder::new().name("wfedit-erosion".into()).spawn(move || {
        crate::bg::lower();
        let _ = tx.send(erode(&f, steps, &cc, &dd, until));
    });
    if spawned.is_err() {
        return;
    }
    world.resource_mut::<Erosion>().job = Some(Job { cancel, done, steps, rx: Mutex::new(rx), rev, under, c, r, keys });
    let mut u = world.resource_mut::<UiState>();
    u.terrain.erode_busy = Some(0.0);
    u.terrain.erode_said = None;
}

/// Progress for the card; the result written once it comes, if the ground is still as the pass found it.
fn poll(world: &mut World) {
    let Some(job) = &world.resource::<Erosion>().job else { return };
    if world.resource::<UiState>().terrain.erode_cancel {
        job.cancel.store(true, Ordering::Relaxed);
    }
    let share = job.done.load(Ordering::Relaxed) as f32 / job.steps.max(1) as f32;
    let got = job.rx.lock().ok().and_then(|r| r.try_recv().ok());
    let Some(got) = got else {
        let mut u = world.resource_mut::<UiState>();
        if u.terrain.erode_busy != Some(share) {
            u.terrain.erode_busy = Some(share);
        }
        return;
    };
    let job = world.resource_mut::<Erosion>().job.take().unwrap();
    let said = match got {
        None => "Остановлено — земля не тронута".to_string(),
        Some(_) if world.get_resource::<Terrain>().is_none_or(|t| t.rev != job.rev || job.under >= t.patches.len()) => {
            "Земля изменилась, пока шёл расчёт — ничего не записано".to_string()
        }
        Some(z) => {
            let goal: HashMap<(i64, i64), f64> = job.keys.iter().copied().zip(z).collect();
            let n = crate::shapes::reshape(world, job.under, job.c, job.r * 1.25, job.r + 64.0, "Обветрить", |v| {
                goal.get(&key(v)).copied().filter(|z| (z - v[2]).abs() > MIN_MOVE)
            });
            let mut e = world.resource_mut::<Erosion>();
            e.passes += 1;
            e.moved = n;
            if n == 0 { "Склоны здесь пологие — осыпаться нечему".to_string() } else { format!("Готово: осыпалось {n} точек земли") }
        }
    };
    let mut u = world.resource_mut::<UiState>();
    u.terrain.erode_busy = None;
    u.terrain.erode_cancel = false;
    u.terrain.erode_said = Some(said);
}

pub fn report(world: &World) -> serde_json::Value {
    let e = world.resource::<Erosion>();
    serde_json::json!({"running": e.job.is_some(), "passes": e.passes, "moved": e.moved})
}

/// The «Обветрить» part of the tool card.
pub fn card(ui: &mut bevy_egui::egui::Ui, t: &mut crate::sculpt::SculptUi) {
    use crate::ui::{prop, theme};
    match t.erode_busy {
        Some(f) => {
            ui.add(bevy_egui::egui::ProgressBar::new(f).text("Склоны осыпаются…"));
            prop::buttons(ui, |ui| {
                let r = ui.button("Остановить").on_hover_text("Ничего не записывать; то же — Esc");
                theme::mark(ui.ctx(), "erode:stop", r.rect);
                if r.clicked() {
                    t.erode_cancel = true;
                }
            });
        }
        None => {
            if let Some(s) = &t.erode_said {
                let r = ui.colored_label(theme::ACCENT, s.as_str());
                theme::mark(ui.ctx(), "erode:said", r.rect);
            }
            prop::note(ui, "{mouse:left} по склону · сила — как долго осыпается");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A row of vertices 64 apart with a cliff in the middle.
    fn cliff() -> Field {
        let n = 21;
        let z: Vec<f64> = (0..n).map(|i| if i < 10 { 400.0 } else { 0.0 }).collect();
        let nb = (0..n).map(|i| {
            let mut v = Vec::new();
            if i > 0 {
                v.push((i as u32 - 1, 64.0));
            }
            if i + 1 < n {
                v.push((i as u32 + 1, 64.0));
            }
            v
        }).collect();
        Field { z, nb, w: vec![1.0; n] }
    }

    #[test]
    fn a_cliff_settles_to_the_angle_of_repose() {
        let f = cliff();
        let z = erode(&f, 2000, &AtomicBool::new(false), &AtomicU32::new(0), Instant::now() + Duration::from_secs(10)).unwrap();
        let steepest = z.windows(2).map(|w| (w[0] - w[1]).abs() / 64.0).fold(0.0, f64::max);
        assert!(steepest <= TALUS + 0.05, "steepest {steepest}");
        // what left the top lies at the foot
        let (before, after): (f64, f64) = (f.z.iter().sum(), z.iter().sum());
        assert!((before - after).abs() < 1e-6, "{before} {after}");
        assert!(z[12] > 1.0, "foot {}", z[12]);
    }

    #[test]
    fn cancel_leaves_nothing() {
        let f = cliff();
        assert!(erode(&f, 100, &AtomicBool::new(true), &AtomicU32::new(0), Instant::now() + LIMIT).is_none());
    }

    #[test]
    fn outside_the_brush_nothing_moves() {
        let mut f = cliff();
        f.w = (0..f.z.len()).map(|i| if i < 15 { 1.0 } else { 0.0 }).collect();
        let z = erode(&f, 200, &AtomicBool::new(false), &AtomicU32::new(0), Instant::now() + LIMIT).unwrap();
        for i in 15..z.len() {
            assert_eq!(z[i], f.z[i]);
        }
    }
}
