//! Light-level checks of the game-light view: the light under the cursor and on a player standing there,
//! the darkest places a player can stand, and lights that light nothing. In the fast view every number is
//! an estimate (no bounced light), in the baked view it comes from the build.

use std::sync::mpsc;
use std::sync::{Arc, Mutex};

use bevy::prelude::*;
use bevy_egui::egui;
use rayon::prelude::*;

use crate::actions::{Action, Actions};
use crate::editor::Editor;
use crate::lit::{Lit, Mode, SkyGrid};
use crate::litbake::{bv, eval_record, src, Baked, DocLight, DocSun};
use crate::pick::Bvh;
use crate::ui::theme;

/// Player lighting sample height above the feet (the model's lighting origin is about its middle).
const CHEST: f32 = 36.0;
/// Spacing of the ground samples for the darkest places.
const STEP: f32 = 96.0;
/// Darkest places are reported one per cell of this size.
const SPOT_CELL: f32 = 512.0;
/// Below this a player sees nothing; the left label of the legend.
pub const DARK: f32 = 0.003;

pub fn lum(v: Vec3) -> f32 {
    v.dot(Vec3::new(0.2126, 0.7152, 0.0722))
}

/// What a player makes of a light level; the same steps as the legend.
pub fn words(l: f32) -> &'static str {
    if l < DARK {
        "темно"
    } else if l < 0.03 {
        "сумрак"
    } else if l < 0.5 {
        "видно"
    } else {
        "ярко"
    }
}

/// Everything the CPU needs to estimate the light the current view shows.
#[derive(Clone)]
pub struct Sampler {
    baked: Option<Arc<Baked>>,
    bvh: Arc<Bvh>,
    lights: Arc<Vec<DocLight>>,
    sun: Option<DocSun>,
    sky: Option<Arc<SkyGrid>>,
}

impl Sampler {
    pub fn new(l: &Lit, ed: &Editor) -> Option<Sampler> {
        let baked = match l.mode {
            Mode::Flat => return None,
            Mode::Fast => None,
            Mode::Baked => Some(l.bake.clone()?),
        };
        Some(Sampler { baked, bvh: ed.world_bvh.clone(), lights: Arc::new(l.lights.clone()), sun: l.sun.clone(), sky: l.sky.clone() })
    }

    pub fn exact(&self) -> bool {
        self.baked.is_some()
    }

    /// The fast view's light, with the moon and every light traced against world brushes instead of shadow maps.
    fn fast(&self, p: Vec3, n: Vec3) -> Vec3 {
        let ns = Vec3::new(n.x, -n.z, n.y);
        let open = self.sky.as_ref().map(|s| s.open(crate::lit::sky_probe(p, n), n.y)).unwrap_or(1.0);
        let o = p + n;
        let mut light = Vec3::ZERO;
        if let Some(s) = &self.sun {
            let up = ns.z.max(0.0);
            light += s.ambient * open * (up * up + 0.5 * (ns.x * ns.x + ns.y * ns.y));
            let ld = bv(s.dir_to_light).normalize_or_zero();
            let ndl = n.dot(ld);
            if ndl > 0.0 && open > 0.0 && self.bvh.ray(o, ld, 60000.0).is_none() {
                light += s.intensity * ndl;
            }
        }
        for l in self.lights.iter() {
            let c = l.at(p, n);
            if c.max_element() <= 0.0 {
                continue;
            }
            let d = bv(l.origin) - o;
            let dist = d.length();
            if dist > 2.0 && self.bvh.ray(o, d / dist, dist - 1.0).is_some() {
                continue;
            }
            light += c;
        }
        light
    }

    /// Light falling on a surface point (Bevy); `true` when it is the build's own lightmap value.
    pub fn surface(&self, p: Vec3, n: Vec3) -> (Vec3, bool) {
        if let Some(b) = &self.baked {
            if let Some(v) = b.lightmap_at(src(p), src(n)) {
                return (v, true);
            }
            let rec = b.prop_record(src(p + n * 4.0), &self.bvh);
            return (eval_record(&rec, p, n), false);
        }
        (self.fast(p, n), false)
    }

    /// Why a player standing at `feet` (Bevy) is in the dark, in plain words: what the moon and sky do there
    /// and what the nearest lights do.
    pub fn why_dark(&self, feet: Vec3, names: &dyn Fn(u64) -> String) -> String {
        let c = feet + Vec3::Y * CHEST;
        let m = |d: f32| (d * 0.01905).round().max(1.0) as i64;
        let mut parts: Vec<String> = Vec::new();
        let covered = self.sky.as_ref().is_some_and(|s| s.open(c, 1.0) <= 0.0);
        if covered {
            parts.push("над головой крыша: луна и небо сюда не светят".into());
        } else if let Some(s) = &self.sun {
            let ld = bv(s.dir_to_light).normalize_or_zero();
            if ld.y > 0.0 && self.bvh.ray(c, ld, 60000.0).is_some() {
                parts.push("луну загораживает стена, дом или дерево".into());
            } else if lum(s.intensity) + lum(s.ambient) < 0.05 {
                parts.push("луна на этой карте светит слабо".into());
            }
        } else {
            parts.push("на карте нет луны и неба".into());
        }
        if self.lights.is_empty() {
            parts.push("на карте нет ни одного источника света — поставьте фонарь или факел".into());
            return capital(&parts.join("; "));
        }
        // nearest lights by how far they are from reaching here
        let mut near: Vec<(f32, &DocLight)> = self.lights.iter().map(|l| (bv(l.origin).distance(c), l)).collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        let reaching: Vec<&(f32, &DocLight)> = near.iter().filter(|(d, l)| *d <= l.reach()).collect();
        if reaching.is_empty() {
            let (d, l) = near[0];
            parts.push(format!("ближайший свет — {} в {} м, а светит он только на {} м", names(l.id), m(d), m(l.reach())));
            return capital(&parts.join("; "));
        }
        let (blocked, open): (Vec<_>, Vec<_>) = reaching.into_iter().partition(|(d, l)| {
            let to = bv(l.origin) - c;
            *d > 2.0 && self.bvh.ray(c, to / *d, *d - 1.0).is_some()
        });
        match blocked.as_slice() {
            [] => {}
            [(d, l)] => parts.push(format!("{} в {} м закрыт стеной или полом", names(l.id), m(*d))),
            [(d0, _), .., (d1, _)] => parts.push(format!("{} в {}–{} м закрыты стенами или полом", crate::names::count(blocked.len(), "источник", "источника", "источников"), m(*d0), m(*d1))),
        }
        if let Some((d, l)) = open.first() {
            parts.push(format!("{} в {} м светит сюда слишком слабо: прибавьте ему яркость или дальность", names(l.id), m(*d)));
        }
        capital(&parts.join("; "))
    }

    /// Mean light over the six sides of a player whose feet are at `feet` (Bevy); `None` inside solid space.
    pub fn player(&self, feet: Vec3) -> Option<f32> {
        let c = feet + Vec3::Y * CHEST;
        let dirs = [Vec3::X, Vec3::NEG_X, Vec3::Y, Vec3::NEG_Y, Vec3::Z, Vec3::NEG_Z];
        let sum: f32 = if let Some(b) = &self.baked {
            if b.solid_at(src(c)) {
                return None;
            }
            let rec = b.prop_record(src(c), &self.bvh);
            dirs.iter().map(|d| lum(eval_record(&rec, c, *d))).sum()
        } else {
            dirs.iter().map(|d| lum(self.fast(c, *d))).sum()
        };
        Some(sum / 6.0)
    }
}

pub struct Spot {
    pub feet: Vec3,
    pub level: f32,
    /// Why it is dark there, in plain words.
    pub why: String,
}

fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// How a light is called in the explanations: its own name, else what it is.
fn light_names(ed: &Editor) -> std::collections::HashMap<u64, String> {
    ed.doc
        .points()
        .filter(|(_, e)| e.class().eq_ignore_ascii_case("light") || e.class().eq_ignore_ascii_case("light_spot"))
        .map(|(id, e)| {
            let n = match e.get("targetname").filter(|s| !s.is_empty()) {
                Some(t) => format!("источник «{t}»"),
                None if e.class().eq_ignore_ascii_case("light_spot") => "прожектор".to_string(),
                None => "источник света".to_string(),
            };
            (id, n)
        })
        .collect()
}

pub struct DarkReport {
    pub spots: Vec<Spot>,
    pub samples: usize,
    pub dark: usize,
}

pub struct BadLight {
    pub id: u64,
    pub name: String,
    pub why: String,
}

/// Results are tied to the view and the edit they were made for.
struct Stamp {
    mode: Mode,
    rev: u64,
}

#[derive(Resource, Default)]
pub struct Check {
    pub open: bool,
    pub probe: bool,
    dark: Option<(Stamp, DarkReport)>,
    dark_job: Option<Mutex<mpsc::Receiver<DarkReport>>>,
    bad: Option<(Stamp, Vec<BadLight>)>,
    bad_job: Option<Mutex<mpsc::Receiver<Vec<BadLight>>>>,
    pending: Option<Stamp>,
    pending_bad: Option<Stamp>,
    /// The probe's last reading: surface level, player level, from the build's light.
    pub last_probe: Option<(f32, Option<f32>, bool)>,
}

impl Check {
    /// For the control port's status.
    pub fn json(&self) -> serde_json::Value {
        serde_json::json!({
            "open": self.open,
            "probe": self.probe,
            "probe_reading": self.last_probe.map(|(s, p, exact)| serde_json::json!({"surface": s, "player": p, "exact": exact})),
            "dark_busy": self.dark_job.is_some(),
            "dark": self.dark.as_ref().map(|(_, r)| serde_json::json!({
                "samples": r.samples, "dark": r.dark,
                "spots": r.spots.iter().take(5).map(|s| serde_json::json!({"feet": crate::litbake::src(s.feet).to_array(), "level": s.level, "why": s.why})).collect::<Vec<_>>(),
            })),
            "bad_busy": self.bad_job.is_some(),
            "bad": self.bad.as_ref().map(|(_, l)| l.iter().map(|b| serde_json::json!({"id": b.id, "name": b.name, "why": b.why})).collect::<Vec<_>>()),
        })
    }
}

pub fn add(app: &mut App) {
    app.init_resource::<Check>().add_systems(Update, poll).add_systems(bevy_egui::EguiPrimaryContextPass, (window, probe_label));
}

fn poll(mut c: ResMut<Check>) {
    let got = c.dark_job.as_ref().and_then(|j| j.lock().unwrap().try_recv().ok());
    if let Some(r) = got {
        c.dark_job = None;
        if let Some(st) = c.pending.take() {
            c.dark = Some((st, r));
        }
    }
    let got = c.bad_job.as_ref().and_then(|j| j.lock().unwrap().try_recv().ok());
    if let Some(r) = got {
        c.bad_job = None;
        if let Some(st) = c.pending_bad.take() {
            c.bad = Some((st, r));
        }
    }
}

// ------------------------------------------------------------------------------------------ darkest places

/// Upward faces with a player's height of room above them, every `STEP` units, top to bottom of each column,
/// with the column index.
fn ground(bvh: &Bvh) -> (Vec<(usize, Vec3)>, usize) {
    let Some((lo, hi)) = bvh.bounds() else { return (Vec::new(), 1) };
    let w = ((hi.x - lo.x) / STEP).ceil() as usize;
    let h = ((hi.z - lo.z) / STEP).ceil() as usize;
    let pts = (0..w * h)
        .into_par_iter()
        .flat_map_iter(|i| {
            let x = lo.x + (i % w) as f32 * STEP + STEP * 0.5;
            let z = lo.z + (i / w) as f32 * STEP + STEP * 0.5;
            let mut o = Vec3::new(x, hi.y + 64.0, z);
            let mut above = f32::MAX;
            let mut out = Vec::new();
            for _ in 0..16 {
                let Some(hit) = bvh.ray(o, Vec3::NEG_Y, o.y - lo.y + 64.0) else { break };
                let p = o - Vec3::Y * hit.t;
                if hit.normal.y > 0.7 && above - p.y >= 72.0 {
                    out.push((i, p));
                }
                above = p.y;
                o = p - Vec3::Y * 0.5;
            }
            out.into_iter()
        })
        .collect();
    (pts, w)
}

/// Samples a player can walk to from the spawns: neighbouring columns joined when the step between them is
/// small enough to climb or slide. Drops the hull floor under the terrain, sealed voids and most roofs.
fn reachable(pts: &[(usize, Vec3)], w: usize, seeds: &[Vec3]) -> Vec<bool> {
    let mut by_col: std::collections::HashMap<usize, Vec<usize>> = std::collections::HashMap::new();
    for (k, (c, _)) in pts.iter().enumerate() {
        by_col.entry(*c).or_default().push(k);
    }
    let mut seen = vec![false; pts.len()];
    let mut queue = std::collections::VecDeque::new();
    for s in seeds {
        if let Some(k) = (0..pts.len()).min_by(|a, b| pts[*a].1.distance_squared(*s).total_cmp(&pts[*b].1.distance_squared(*s))) {
            if !seen[k] {
                seen[k] = true;
                queue.push_back(k);
            }
        }
    }
    if queue.is_empty() {
        return vec![true; pts.len()];
    }
    while let Some(k) = queue.pop_front() {
        let (c, p) = pts[k];
        let (cx, cz) = ((c % w) as i64, (c / w) as i64);
        for dz in -1..=1 {
            for dx in -1..=1 {
                let (nx, nz) = (cx + dx, cz + dz);
                if nx < 0 || nz < 0 || nx >= w as i64 {
                    continue;
                }
                for &j in by_col.get(&((nz * w as i64 + nx) as usize)).into_iter().flatten() {
                    if !seen[j] && (pts[j].1.y - p.y).abs() <= STEP * 0.75 {
                        seen[j] = true;
                        queue.push_back(j);
                    }
                }
            }
        }
    }
    seen
}

/// The first thing straight above is displacement ground: the point is under the terrain.
fn under_terrain(world: &Bvh, terrain: &Bvh, p: Vec3) -> bool {
    let o = p + Vec3::Y;
    match (terrain.ray(o, Vec3::Y, 1e5), world.ray(o, Vec3::Y, 1e5)) {
        (Some(t), Some(w)) => (t.t - w.t).abs() < 0.5,
        _ => false,
    }
}

/// Feet places a player can walk to from the spawns, every `STEP` units.
pub fn walkable(bvh: &Bvh, terrain: Option<&Bvh>, spawns: &[Vec3]) -> Vec<Vec3> {
    let (pts, w) = ground(bvh);
    let pts: Vec<(usize, Vec3)> = match terrain {
        Some(t) => pts.into_par_iter().filter(|(_, p)| !under_terrain(bvh, t, *p)).collect(),
        None => pts,
    };
    let ok = reachable(&pts, w, spawns);
    pts.into_iter().zip(ok).filter(|(_, ok)| *ok).map(|((_, p), _)| p).collect()
}

/// Player spawn points, Bevy axes.
pub fn spawns(ed: &Editor) -> Vec<Vec3> {
    ed.doc
        .points()
        .filter(|(_, e)| e.class().eq_ignore_ascii_case("info_player_start") || e.class().eq_ignore_ascii_case("info_player_deathmatch"))
        .filter_map(|(_, e)| {
            let v: Vec<f32> = e.get("origin")?.split_whitespace().filter_map(|t| t.parse().ok()).collect();
            (v.len() >= 3).then(|| bv(Vec3::new(v[0], v[1], v[2])))
        })
        .collect()
}

fn dark_report(s: Sampler, spawns: Vec<Vec3>, terrain: Option<Arc<Bvh>>, names: std::collections::HashMap<u64, String>) -> DarkReport {
    let pts = walkable(&s.bvh, terrain.as_deref(), &spawns);
    let levels: Vec<(Vec3, f32)> = pts.par_iter().filter_map(|p| s.player(*p).map(|l| (*p, l))).collect();
    let dark = levels.iter().filter(|(_, l)| *l < DARK).count();
    let mut best: std::collections::HashMap<(i32, i32), (Vec3, f32)> = std::collections::HashMap::new();
    for (p, l) in &levels {
        let k = ((p.x / SPOT_CELL).floor() as i32, (p.z / SPOT_CELL).floor() as i32);
        let e = best.entry(k).or_insert((*p, *l));
        if *l < e.1 {
            *e = (*p, *l);
        }
    }
    let mut spots: Vec<Spot> = best.into_values().map(|(feet, level)| Spot { feet, level, why: String::new() }).collect();
    spots.sort_by(|a, b| a.level.total_cmp(&b.level));
    spots.truncate(30);
    let name = |id: u64| names.get(&id).cloned().unwrap_or_else(|| "источник света".into());
    for sp in spots.iter_mut().filter(|sp| sp.level < 0.03) {
        sp.why = s.why_dark(sp.feet, &name);
    }
    DarkReport { spots, samples: levels.len(), dark }
}

// ------------------------------------------------------------------------------------------ useless lights

fn fib_dirs(n: usize) -> Vec<Vec3> {
    let g = std::f32::consts::PI * (3.0 - 5f32.sqrt());
    (0..n)
        .map(|i| {
            let y = 1.0 - 2.0 * (i as f32 + 0.5) / n as f32;
            let r = (1.0 - y * y).max(0.0).sqrt();
            Vec3::new(r * (g * i as f32).cos(), y, r * (g * i as f32).sin())
        })
        .collect()
}

/// `buried`: lights inside a brush, found on the main thread from the brush planes.
fn bad_report(lights: Vec<(DocLight, String)>, buried: Vec<u64>, bvh: Arc<Bvh>, terrain: Option<Arc<Bvh>>) -> Vec<BadLight> {
    let dirs = fib_dirs(160);
    let mut out: Vec<BadLight> = lights
        .par_iter()
        .filter_map(|(l, name)| {
            let why = if buried.contains(&l.id) {
                "внутри блока: свет не выходит наружу".to_string()
            } else {
                let o = bv(l.origin);
                if let Some(t) = &terrain {
                    if under_terrain(&bvh, t, o) {
                        let depth = t.ray(o, Vec3::Y, 1e5).map(|h| h.t).unwrap_or(0.0);
                        return Some(BadLight { id: l.id, name: name.clone(), why: format!("под землёй, на {depth:.0} ед. ниже поверхности") });
                    }
                }
                let reach = l.reach();
                let mut most = 0.0f32;
                let mut hits = 0;
                for d in &dirs {
                    if let Some(h) = bvh.ray(o, *d, reach) {
                        hits += 1;
                        most = most.max(lum(l.at(o + *d * h.t, h.normal)));
                    }
                }
                if hits == 0 {
                    format!("до стен и земли не достаёт: в {:.0} ед. вокруг ничего нет", reach)
                } else if most < DARK {
                    format!("светит слишком слабо: ярче {most:.4} нигде не даёт")
                } else {
                    return None;
                }
            };
            Some(BadLight { id: l.id, name: name.clone(), why })
        })
        .collect();
    out.sort_by_key(|b| b.id);
    out
}

fn start_bad(world: &mut World) {
    let rev = world.resource::<Editor>().revision;
    let mode = world.resource::<Lit>().mode;
    let lights = world.resource::<Lit>().lights.clone();
    let ed = world.resource::<Editor>();
    let named: Vec<(DocLight, String)> = lights
        .into_iter()
        .map(|l| {
            let name = ed.doc.get(l.id).map(|e| e.get("targetname").filter(|s| !s.is_empty()).map(|s| s.to_string()).unwrap_or_else(|| format!("{} #{}", e.class(), l.id))).unwrap_or_default();
            (l, name)
        })
        .collect();
    let bvh = ed.world_bvh.clone();
    let mut buried = Vec::new();
    if let Some(b) = world.get_resource::<crate::brushes::Brushes>() {
        for (l, _) in &named {
            let p = [l.origin.x as f64, l.origin.y as f64, l.origin.z as f64];
            let inside = b.info.values().any(|i| {
                !i.geo.disp
                    && !i.geo.tools
                    && (0..3).all(|k| p[k] > i.geo.lo[k] && p[k] < i.geo.hi[k])
                    && i.geo.planes.iter().all(|(n, d)| n[0] * p[0] + n[1] * p[1] + n[2] * p[2] < d - 1.0)
            });
            if inside {
                buried.push(l.id);
            }
        }
    }
    let terrain = world.get_resource::<crate::brushes::Brushes>().and_then(|b| b.terrain());
    let (tx, rx) = mpsc::channel();
    crate::bg::spawn(move || {
        let _ = tx.send(bad_report(named, buried, bvh, terrain));
    });
    let mut c = world.resource_mut::<Check>();
    c.bad_job = Some(Mutex::new(rx));
    c.pending_bad = Some(Stamp { mode, rev });
}

fn start_dark(world: &mut World) {
    let rev = world.resource::<Editor>().revision;
    let Some(s) = Sampler::new(world.resource::<Lit>(), world.resource::<Editor>()) else { return };
    let mode = world.resource::<Lit>().mode;
    let spawns = spawns(world.resource::<Editor>());
    let terrain = world.get_resource::<crate::brushes::Brushes>().and_then(|b| b.terrain());
    let names = light_names(world.resource::<Editor>());
    let (tx, rx) = mpsc::channel();
    crate::bg::spawn(move || {
        let t = std::time::Instant::now();
        let r = dark_report(s, spawns, terrain, names);
        crate::wlog!("тёмные места: {} точек у ног, темно в {}, {:.1} с", r.samples, r.dark, t.elapsed().as_secs_f32());
        let _ = tx.send(r);
    });
    let mut c = world.resource_mut::<Check>();
    c.dark_job = Some(Mutex::new(rx));
    c.pending = Some(Stamp { mode, rev });
}

// ------------------------------------------------------------------------------------------ UI

enum Ask {
    Dark,
    Bad,
}

/// Names a spot by the nearest named place («у «Хутор — улица», 40 м»); without places, by its distance
/// from the camera.
pub fn spot_names(world: &mut World) -> impl Fn(Vec3) -> String + use<> {
    let places: Vec<(String, Vec3)> = world
        .get_resource::<crate::Places>()
        .map(|p| {
            p.0.iter()
                .filter(|(k, _, _)| crate::PLACE_NAMES.iter().any(|(n, _)| n == k))
                .map(|(k, at, _)| (crate::place_label(k).to_string(), Vec3::from_array(*at)))
                .collect()
        })
        .unwrap_or_default();
    let cam = world.query_filtered::<&GlobalTransform, With<crate::MainCam>>().iter(world).next().map(|t| src(t.translation()));
    move |p: Vec3| {
        let m = |d: f32| (d * 0.01905).round() as i64;
        let flat = |a: Vec3, b: Vec3| a.truncate().distance(b.truncate());
        if let Some((n, at)) = places.iter().min_by(|a, b| flat(a.1, p).total_cmp(&flat(b.1, p))) {
            return format!("у «{n}», {} м", m(flat(*at, p)));
        }
        match cam {
            Some(c) => format!("{} м от камеры", m(c.distance(p))),
            None => String::new(),
        }
    }
}

fn window(world: &mut World) {
    if !world.resource::<Check>().open || !world.contains_resource::<Editor>() {
        return;
    }
    let mode = world.resource::<Lit>().mode;
    let rev = world.resource::<Editor>().revision;
    let mut ctx = {
        let mut q = world.query_filtered::<&mut bevy_egui::EguiContext, With<bevy_egui::PrimaryEguiContext>>();
        let Ok(c) = q.single_mut(world) else { return };
        c.into_inner().get_mut().clone()
    };
    let mut ask = None;
    let mut acts: Vec<Action> = Vec::new();
    let mut open = true;
    let (pos, max_h) = crate::lit::tool_window_place(&ctx, 0);
    // the two lists share what is left under the fixed rows
    let list_h = ((max_h - 330.0) / 2.0).clamp(70.0, 220.0);
    let where_ = spot_names(world);
    // «Осветить» puts the light tool's current lamp down; window light needs a wall, so a lantern there
    let mut lamp = world.get_resource::<crate::ui::UiState>().map(|u| u.lamp.clone()).unwrap_or_default();
    if lamp.kind == crate::lamp::Kind::Window {
        lamp.pick(crate::lamp::Kind::Lantern);
    }
    let lamp_word = crate::lamp::info(lamp.kind).label;
    {
        let mut c = world.resource_mut::<Check>();
        let c = &mut *c;
        egui::Window::new("Проверка света").constrain_to(crate::ui::theme::work_rect())
            .id(egui::Id::new("light_check"))
            .open(&mut open)
            .resizable(false)
            .default_width(380.0)
            .max_width(380.0)
            .default_pos(pos)
            .show(&mut ctx, |ui| {
                if mode == Mode::Flat {
                    ui.label(theme::dim("Включите «Как в игре»: проверка смотрит на свет, который там виден."));
                    return;
                }
                ui.label(theme::faint(if mode == Mode::Fast {
                    "Быстрый свет: числа приблизительные, без отражённого света"
                } else {
                    "Свет последней сборки"
                }));
                let r = ui.checkbox(&mut c.probe, "Свет под курсором").on_hover_text("Сколько света на поверхности под курсором и на игроке, стоящем там");
                theme::mark(ui.ctx(), "light:probe", r.rect);
                theme::section(ui, "Самые тёмные места");
                let busy = c.dark_job.is_some();
                ui.horizontal(|ui| {
                    let r = ui.add_enabled(!busy, egui::Button::new(if busy { "Ищу…" } else { "Найти" }));
                    theme::mark(ui.ctx(), "light:dark", r.rect);
                    if r.clicked() {
                        ask = Some(Ask::Dark);
                    }
                    if let Some((st, _)) = &c.dark {
                        if st.mode != mode || st.rev != rev {
                            ui.label(theme::faint("устарело: свет или карта изменились"));
                        }
                    }
                });
                if let Some((_, r)) = &c.dark {
                    ui.label(theme::dim(format!(
                        "Проверено мест, куда может дойти игрок: {}, из них тёмных {} ({:.0}%).",
                        r.samples,
                        r.dark,
                        100.0 * r.dark as f32 / r.samples.max(1) as f32,
                    )));
                    if r.spots.iter().all(|s| s.why.is_empty()) {
                        ui.label(theme::dim("Тёмных мест нет: луна и источники света достают везде, куда можно дойти. Ниже — самые тёмные из проверенных, по одному на каждые 10 м:"));
                    } else {
                        ui.label(theme::dim("Самые тёмные, по одному на каждые 10 м:"));
                    }
                    egui::ScrollArea::vertical().id_salt("dark_spots").max_height(list_h).show(ui, |ui| {
                        for (k, s) in r.spots.iter().enumerate() {
                            let p = src(s.feet);
                            ui.horizontal(|ui| {
                                ui.label(where_(p)).on_hover_text(format!("{:.0} {:.0} {:.0}", p.x, p.y, p.z));
                                ui.label(theme::dim(words(s.level))).on_hover_text(format!("свет на игроке {:.4}", s.level));
                                let r = ui.small_button("Встать").on_hover_text("Камера на высоту глаз игрока в этом месте");
                                theme::mark(ui.ctx(), format!("light:dark:{k}"), r.rect);
                                if r.clicked() {
                                    acts.push(Action::Camera { pos: Some((p + bevy::math::Vec3::Z * 64.0).to_array()), ang: None });
                                }
                                if !s.why.is_empty() {
                                    let r = ui.small_button("Осветить").on_hover_text(format!("Поставить здесь {} из инструмента «Свет»", lamp_word.to_lowercase()));
                                    theme::mark(ui.ctx(), format!("light:fix:{k}"), r.rect);
                                    if r.clicked() {
                                        acts.push(lamp.place(s.feet, bevy::math::Vec3::Y));
                                    }
                                }
                            });
                            if !s.why.is_empty() {
                                ui.label(theme::faint(&s.why));
                            }
                            ui.add_space(2.0);
                        }
                    });
                }
                theme::section(ui, "Источники, которые ничего не освещают");
                let busy = c.bad_job.is_some();
                ui.horizontal(|ui| {
                    let r = ui.add_enabled(!busy, egui::Button::new(if busy { "Проверяю…" } else { "Проверить" }));
                    theme::mark(ui.ctx(), "light:bad", r.rect);
                    if r.clicked() {
                        ask = Some(Ask::Bad);
                    }
                    if let Some((st, _)) = &c.bad {
                        if st.rev != rev {
                            ui.label(theme::faint("устарело: карта изменилась"));
                        }
                    }
                });
                if let Some((_, list)) = &c.bad {
                    if list.is_empty() {
                        ui.label(theme::dim("Все источники что-то освещают."));
                    }
                    egui::ScrollArea::vertical().id_salt("bad_lights").max_height(list_h).show(ui, |ui| {
                        for (k, b) in list.iter().enumerate() {
                            ui.horizontal_wrapped(|ui| {
                                let r = ui.small_button(&b.name).on_hover_text("Выбрать и показать");
                                theme::mark(ui.ctx(), format!("light:bad:{k}"), r.rect);
                                if r.clicked() {
                                    acts.push(Action::Select { ids: Some(vec![b.id]), add: false, remove: false, toggle: false, clear: false, min: None, max: None, exact: true });
                                    acts.push(Action::Focus { ids: Some(vec![b.id]) });
                                }
                                ui.label(theme::dim(&b.why));
                            });
                        }
                    });
                }
            });
    }
    if !open {
        world.resource_mut::<Check>().open = false;
    }
    match ask {
        Some(Ask::Dark) => start_dark(world),
        Some(Ask::Bad) => start_bad(world),
        None => {}
    }
    if !acts.is_empty() {
        let mut a = world.resource_mut::<Actions>();
        for x in acts {
            a.push(x);
        }
    }
}

/// The probe's reading beside the cursor.
fn probe_label(mut contexts: bevy_egui::EguiContexts, mut c: ResMut<Check>, lit: Res<Lit>, ed: Option<Res<Editor>>, st: Option<Res<crate::ui::UiState>>) -> Result {
    if !c.open || !c.probe {
        c.last_probe = None;
        return Ok(());
    }
    let (Some(ed), Some(st)) = (ed, st) else { return Ok(()) };
    let Some((p, n)) = st.hit else { return Ok(()) };
    let Some(s) = Sampler::new(&lit, &ed) else { return Ok(()) };
    let ctx = contexts.ctx_mut()?.clone();
    let Some(at) = ctx.pointer_hover_pos() else { return Ok(()) };
    let (v, lm) = s.surface(p, n);
    let sl = lum(v);
    let pl = s.player(p);
    c.last_probe = Some((sl, pl, s.exact()));
    let approx = if s.exact() { "" } else { " ≈" };
    egui::Area::new(egui::Id::new("light_probe")).order(egui::Order::Tooltip).fixed_pos(at + egui::vec2(18.0, 18.0)).constrain_to(theme::view_rect()).interactable(false).show(&ctx, |ui| {
        egui::Frame::new().fill(theme::PANEL).stroke(egui::Stroke::new(1.0, theme::LINE)).corner_radius(theme::RADIUS).inner_margin(egui::Margin::same(6)).show(ui, |ui| {
            ui.label(format!("поверхность{approx} {sl:.4} · {}", words(sl)));
            match pl {
                Some(l) => ui.label(format!("игрок здесь{approx} {l:.4} · {}", words(l))),
                None => ui.label(theme::dim("игрок здесь: в толще блока")),
            };
            if s.exact() && !lm {
                ui.label(theme::faint("не грань сборки: по кубу освещения"));
            }
        });
    });
    Ok(())
}
