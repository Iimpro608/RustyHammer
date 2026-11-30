//! Soundscapes as the player hears them: «Слушать здесь» plays the soundscape the game would pick at the
//! camera, and the zone overlay shows, over the ground a player can walk to, which soundscape takes over
//! there, where none does (the previous one keeps playing) and where several compete.
//!
//! The game's rule (env_soundscape): one is in range when the eye is within its radius (−1: everywhere)
//! and a brush-only trace from it to the eye is clear; the nearest in range becomes the player's, and with
//! none in range the current one stays. Disabled and trigger-only soundscapes never take over by range.

use std::collections::HashMap;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use bevy::audio::{PlaybackSettings, Volume};
use bevy::prelude::*;
use bevy_egui::egui;
use serde_json::json;

use crate::MainCam;
use crate::editor::Editor;
use crate::litbake::{bv, src};
use crate::pick::Bvh;
use crate::sound::{self, Sounds, Wave};
use crate::ui::theme;

/// Eye above the feet, for the trace from the soundscape.
const EYE: f32 = 64.0;
/// Overlay drawn this far from the camera.
const DRAW_RANGE: f32 = 7000.0;
/// One reported problem place per cell of this size.
const SPOT_CELL: f32 = 512.0;

#[derive(Clone, Debug)]
pub struct Scape {
    pub id: u64,
    pub name: String,
    pub at: Vec3,
    /// None: no limit.
    pub radius: Option<f32>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Kind {
    Gap,
    One(usize),
    Contested,
}

pub struct Zones {
    samples: Vec<(Vec3, Kind)>,
    names: Vec<String>,
    gaps: Vec<Vec3>,
    contested: Vec<(Vec3, Vec<String>)>,
    rev: u64,
}

#[derive(Resource, Default)]
pub struct Listen {
    pub open: bool,
    pub here: bool,
    pub zones_on: bool,
    /// The soundscape playing (entity id, name), kept while the camera is out of every range.
    current: Option<(u64, String)>,
    in_range: bool,
    players: Vec<Entity>,
    /// Random parts: wave and when it plays next.
    random: Vec<(Wave, Instant)>,
    last_eval: Option<Instant>,
    error: Option<String>,
    zones: Option<Zones>,
    job: Option<Mutex<mpsc::Receiver<Zones>>>,
    seed: u64,
    /// Played by name from the «Мир» tab, not picked at the camera.
    preview: bool,
}

pub fn add(app: &mut App) {
    app.init_resource::<Listen>()
        .add_systems(Update, (drive, draw).chain().after(crate::actions::run_actions))
        .add_systems(bevy_egui::EguiPrimaryContextPass, window);
}

/// Master volume of the preview: WF_SOUND_VOLUME (0 in automated runs), else 0.8.
fn master() -> f32 {
    std::env::var("WF_SOUND_VOLUME").ok().and_then(|v| v.parse().ok()).unwrap_or(0.8f32).clamp(0.0, 1.0)
}

fn wave_volume(v: &str) -> f32 {
    let n: Vec<f32> = v.split(',').filter_map(|x| x.trim().parse().ok()).collect();
    if n.is_empty() { 1.0 } else { (n.iter().sum::<f32>() / n.len() as f32).clamp(0.0, 1.0) }
}

pub fn scapes(ed: &Editor) -> Vec<Scape> {
    ed.doc
        .points()
        .filter(|(_, e)| e.class().eq_ignore_ascii_case("env_soundscape"))
        .filter(|(_, e)| e.get("StartDisabled").or(e.get("startdisabled")).map(|v| v.trim() != "1").unwrap_or(true))
        .filter_map(|(id, e)| {
            let o = e.vec3("origin")?;
            let r: f32 = e.get("radius").and_then(|v| v.trim().parse().ok()).unwrap_or(128.0);
            Some(Scape { id, name: e.get("soundscape").unwrap_or("").to_string(), at: bv(Vec3::from_array(o)), radius: (r >= 0.0).then_some(r) })
        })
        .collect()
}

/// Soundscapes in range of an eye, nearest first.
fn in_range(list: &[Scape], bvh: &Bvh, eye: Vec3) -> Vec<(usize, f32)> {
    let mut out: Vec<(usize, f32)> = list
        .iter()
        .enumerate()
        .filter_map(|(k, s)| {
            let d = s.at.distance(eye);
            if s.radius.is_some_and(|r| d > r) {
                return None;
            }
            let dir = (eye - s.at).normalize_or_zero();
            if d > 1.0 && bvh.ray(s.at, dir, d - 1.0).is_some() {
                return None;
            }
            Some((k, d))
        })
        .collect();
    out.sort_by(|a, b| a.1.total_cmp(&b.1));
    out
}

// ------------------------------------------------------------------------------------------ listening

fn stop_all(world: &mut World) {
    let ps = std::mem::take(&mut world.resource_mut::<Listen>().players);
    for e in ps {
        if let Ok(em) = world.get_entity_mut(e) {
            em.despawn();
        }
    }
    world.resource_mut::<Listen>().random.clear();
}

fn spawn_wave(world: &mut World, w: &Wave, looped: bool) -> Result<Entity, String> {
    let vfs = world.resource::<crate::assets::Lib>().vfs.clone();
    let path = sound::wave_path(&w.path);
    let bytes = sound::playable(&vfs, &path)?;
    let h = world.resource_mut::<Assets<AudioSource>>().add(AudioSource { bytes: Arc::from(bytes) });
    let s = if looped { PlaybackSettings::LOOP } else { PlaybackSettings::DESPAWN };
    Ok(world.spawn((AudioPlayer(h), s.with_volume(Volume::Linear(master() * wave_volume(&w.volume))))).id())
}

fn start(world: &mut World, id: u64, name: &str) {
    stop_all(world);
    let vfs = world.resource::<crate::assets::Lib>().vfs.clone();
    let waves = world.resource_mut::<Sounds>().soundscape(&vfs, name).unwrap_or_default();
    let mut errs = Vec::new();
    let mut players = Vec::new();
    let mut random = Vec::new();
    for w in waves {
        if w.how == "петля" {
            match spawn_wave(world, &w, true) {
                Ok(e) => players.push(e),
                Err(e) => errs.push(e),
            }
        } else {
            random.push((w, Instant::now() + Duration::from_millis(500)));
        }
    }
    let mut l = world.resource_mut::<Listen>();
    l.players = players;
    l.random = random;
    l.current = Some((id, name.to_string()));
    l.error = (!errs.is_empty()).then(|| errs.join("; "));
}

fn drive(world: &mut World) {
    if !world.contains_resource::<Editor>() {
        if !world.resource::<Listen>().players.is_empty() {
            stop_all(world);
        }
        let mut l = world.resource_mut::<Listen>();
        l.current = None;
        l.zones = None;
        return;
    }
    poll_zones(world);
    if world.resource::<Listen>().zones_on && world.resource::<Listen>().zones.as_ref().is_none_or(|z| z.rev != world.resource::<Editor>().revision) && world.resource::<Listen>().job.is_none() {
        start_zones(world);
    }
    if !world.resource::<Listen>().here {
        if world.resource::<Listen>().current.is_some() && !world.resource::<Listen>().preview {
            stop_all(world);
            world.resource_mut::<Listen>().current = None;
        }
        return;
    }
    let due = world.resource::<Listen>().last_eval.is_none_or(|t| t.elapsed() > Duration::from_millis(300));
    if due {
        world.resource_mut::<Listen>().last_eval = Some(Instant::now());
        let Some(eye) = world.query_filtered::<&GlobalTransform, With<MainCam>>().iter(world).next().map(|t| t.translation()) else { return };
        let ed = world.resource::<Editor>();
        let list = scapes(ed);
        let near = in_range(&list, &ed.world_bvh, eye);
        let pick = near.first().map(|(k, _)| (list[*k].id, list[*k].name.clone()));
        world.resource_mut::<Listen>().in_range = pick.is_some();
        let cur = world.resource::<Listen>().current.clone();
        if let Some((id, name)) = pick {
            if cur.as_ref().map(|c| c.0) != Some(id) {
                start(world, id, &name);
            }
        }
    }
    // random parts every 4–14 s, like the game's `time` ranges of most soundscapes
    let now = Instant::now();
    let due: Vec<Wave> = world.resource::<Listen>().random.iter().filter(|(_, t)| *t <= now).map(|(w, _)| w.clone()).collect();
    for w in due {
        let _ = spawn_wave(world, &w, false);
        let mut l = world.resource_mut::<Listen>();
        l.seed = l.seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let wait = 4000 + (l.seed >> 33) % 10000;
        if let Some(r) = l.random.iter_mut().find(|(x, _)| x.path == w.path) {
            r.1 = now + Duration::from_millis(wait);
        }
    }
}

// ------------------------------------------------------------------------------------------ zones

fn start_zones(world: &mut World) {
    let ed = world.resource::<Editor>();
    let list = scapes(ed);
    let bvh = ed.world_bvh.clone();
    let rev = ed.revision;
    let spawns = crate::litcheck::spawns(ed);
    let terrain = world.get_resource::<crate::brushes::Brushes>().and_then(|b| b.terrain());
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let t = Instant::now();
        let z = zones(&list, &bvh, terrain, &spawns, rev);
        crate::wlog!("зоны звука: {} мест, без звука {}, спорных {}, {:.1} с", z.samples.len(), z.gaps.len(), z.contested.len(), t.elapsed().as_secs_f32());
        let _ = tx.send(z);
    });
    world.resource_mut::<Listen>().job = Some(Mutex::new(rx));
}

fn poll_zones(world: &mut World) {
    let got = world.resource::<Listen>().job.as_ref().and_then(|j| j.lock().unwrap().try_recv().ok());
    if let Some(z) = got {
        let mut l = world.resource_mut::<Listen>();
        l.job = None;
        l.zones = Some(z);
    }
}

fn zones(list: &[Scape], bvh: &Bvh, terrain: Option<Arc<Bvh>>, spawns: &[Vec3], rev: u64) -> Zones {
    use rayon::prelude::*;
    let pts = crate::litcheck::walkable(bvh, terrain.as_deref(), spawns);
    let mut names: Vec<String> = list.iter().map(|s| s.name.to_ascii_lowercase()).collect();
    names.sort();
    names.dedup();
    let samples: Vec<(Vec3, Kind)> = pts
        .par_iter()
        .map(|p| {
            let near = in_range(list, bvh, *p + Vec3::Y * EYE);
            let mut got: Vec<usize> = near.iter().map(|(k, _)| names.binary_search(&list[*k].name.to_ascii_lowercase()).unwrap_or(0)).collect();
            got.sort();
            got.dedup();
            let kind = match got.len() {
                0 => Kind::Gap,
                1 => Kind::One(got[0]),
                _ => Kind::Contested,
            };
            (*p, kind)
        })
        .collect();
    let mut gap_cells: HashMap<(i32, i32), Vec3> = HashMap::new();
    let mut con_cells: HashMap<(i32, i32), (Vec3, Vec<String>)> = HashMap::new();
    for (p, k) in &samples {
        let key = ((p.x / SPOT_CELL).floor() as i32, (p.z / SPOT_CELL).floor() as i32);
        match k {
            Kind::Gap => {
                gap_cells.entry(key).or_insert(*p);
            }
            Kind::Contested => {
                con_cells.entry(key).or_insert_with(|| {
                    let near = in_range(list, bvh, *p + Vec3::Y * EYE);
                    let mut n: Vec<String> = near.iter().map(|(k, _)| list[*k].name.clone()).collect();
                    n.dedup();
                    (*p, n)
                });
            }
            Kind::One(_) => {}
        }
    }
    let mut gaps: Vec<Vec3> = gap_cells.into_values().collect();
    gaps.sort_by(|a, b| a.x.total_cmp(&b.x).then(a.z.total_cmp(&b.z)));
    let mut contested: Vec<(Vec3, Vec<String>)> = con_cells.into_values().collect();
    contested.sort_by(|a, b| a.0.x.total_cmp(&b.0.x).then(a.0.z.total_cmp(&b.0.z)));
    Zones { samples, names, gaps, contested, rev }
}

fn color(k: Kind, n: usize) -> Color {
    match k {
        Kind::Gap => Color::srgb(0.95, 0.15, 0.15),
        Kind::Contested => Color::srgb(1.0, 0.85, 0.1),
        Kind::One(i) => {
            // calm hues for the soundscapes themselves, far from the warning colours
            let h = 140.0 + 160.0 * (i as f32 / n.max(1) as f32);
            Color::hsl(h, 0.55, 0.55)
        }
    }
}

fn draw(mut g: Gizmos, l: Res<Listen>, cam: Query<&GlobalTransform, With<MainCam>>, ed: Option<Res<Editor>>) {
    let (Some(z), true, Some(ed)) = (&l.zones, l.zones_on, ed) else { return };
    let Some(c) = cam.iter().next().map(|t| t.translation()) else { return };
    for (p, k) in &z.samples {
        if p.distance(c) > DRAW_RANGE {
            continue;
        }
        let col = color(*k, z.names.len());
        let s = if matches!(k, Kind::One(_)) { 14.0 } else { 26.0 };
        let q = *p + Vec3::Y * 4.0;
        g.line(q - Vec3::X * s, q + Vec3::X * s, col);
        g.line(q - Vec3::Z * s, q + Vec3::Z * s, col);
    }
    // each soundscape's range at its own height
    for s in scapes(&ed) {
        if let Some(r) = s.radius {
            if s.at.distance(c) < DRAW_RANGE + r {
                let k = z.names.binary_search(&s.name.to_ascii_lowercase()).unwrap_or(0);
                g.circle(Isometry3d::new(s.at, Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)), r, color(Kind::One(k), z.names.len()));
            }
        }
    }
}

/// Plays one soundscape by name, the way «Слушать здесь» plays it; None stops it.
pub fn preview(world: &mut World, name: Option<&str>) {
    match name {
        Some(n) => {
            world.resource_mut::<Listen>().here = false;
            start(world, 0, n);
            world.resource_mut::<Listen>().preview = true;
        }
        None => {
            stop_all(world);
            let mut l = world.resource_mut::<Listen>();
            l.preview = false;
            l.current = None;
        }
    }
}

// ------------------------------------------------------------------------------------------ UI

impl Listen {
    /// The soundscape played by name, if one is.
    pub fn previewing(&self) -> Option<&str> {
        self.current.as_ref().filter(|_| self.preview).map(|c| c.1.as_str())
    }

    /// Places with no soundscape and places where several compete, one per cell (Bevy space), once counted.
    pub fn holes(&self) -> Option<(&[Vec3], &[(Vec3, Vec<String>)])> {
        self.zones.as_ref().filter(|_| self.zones_on).map(|z| (z.gaps.as_slice(), z.contested.as_slice()))
    }

    pub fn holes_busy(&self) -> bool {
        self.job.is_some()
    }

    pub fn set_holes(&mut self, on: bool) {
        self.zones_on = on;
    }

    pub fn holes_on(&self) -> bool {
        self.zones_on
    }

    pub fn json(&self) -> serde_json::Value {
        json!({
            "open": self.open,
            "here": self.here,
            "current": self.current.as_ref().map(|c| json!({"id": c.0, "name": c.1})),
            "in_range": self.in_range,
            "players": self.players.len(),
            "random_parts": self.random.len(),
            "volume": master(),
            "error": self.error,
            "zones_on": self.zones_on,
            "zones_busy": self.job.is_some(),
            "zones": self.zones.as_ref().map(|z| json!({
                "samples": z.samples.len(),
                "gap_samples": z.samples.iter().filter(|s| s.1 == Kind::Gap).count(),
                "contested_samples": z.samples.iter().filter(|s| s.1 == Kind::Contested).count(),
                "gaps": z.gaps.iter().take(10).map(|p| src(*p).to_array()).collect::<Vec<_>>(),
                "contested": z.contested.iter().take(10).map(|(p, n)| json!({"at": src(*p).to_array(), "names": n})).collect::<Vec<_>>(),
            })),
        })
    }
}

fn window(world: &mut World) {
    if !world.resource::<Listen>().open || !world.contains_resource::<Editor>() {
        return;
    }
    let ctx = {
        let mut q = world.query_filtered::<&mut bevy_egui::EguiContext, With<bevy_egui::PrimaryEguiContext>>();
        let Ok(c) = q.single_mut(world) else { return };
        c.into_inner().get_mut().clone()
    };
    let (pos, max_h) = crate::lit::tool_window_place(&ctx, 1);
    let where_ = crate::litcheck::spot_names(world);
    let mut go = None;
    let mut l = world.resource_mut::<Listen>();
    let mut open = true;
    egui::Window::new("Звук окружения")
        .id(egui::Id::new("listen_win"))
        .open(&mut open)
        .resizable(false)
        .default_width(360.0)
        .max_width(360.0)
        .default_pos(pos)
        .show(&ctx, |ui| {
            let mut here = l.here;
            let r = ui.checkbox(&mut here, "Слушать здесь").on_hover_text("Играет звук окружения, который игра выбрала бы у камеры: ближний, до которого достаёт радиус и не мешают стены");
            theme::mark(ui.ctx(), "listen:here", r.rect);
            if r.changed() {
                l.here = here;
                l.preview = false;
            }
            if l.here {
                let line = match (&l.current, l.in_range) {
                    (Some((_, n)), true) => format!("играет «{n}»"),
                    (Some((_, n)), false) => format!("вне всех зон: остаётся прежний «{n}»"),
                    (None, _) => "вне всех зон, а до этого ничего не играло: тишина".to_string(),
                };
                ui.label(theme::dim(line));
                if let Some(e) = &l.error {
                    ui.label(theme::faint(format!("не играет: {e}")));
                }
            }
            let mut z = l.zones_on;
            let r = ui.checkbox(&mut z, "Зоны на земле").on_hover_text("По местам, куда можно дойти: чей звук берёт верх, где ни один (красное) и где спорят несколько (жёлтое)");
            theme::mark(ui.ctx(), "listen:zones", r.rect);
            if r.changed() {
                l.zones_on = z;
            }
            if l.job.is_some() {
                ui.label(theme::faint("считаю…"));
            }
            if let (true, Some(zs)) = (l.zones_on, &l.zones) {
                ui.label(theme::dim(format!("Мест: {}, без звука окружения: {} клеток, спорных: {} клеток ({} ед.)", zs.samples.len(), zs.gaps.len(), zs.contested.len(), SPOT_CELL as i32)));
                egui::ScrollArea::vertical().id_salt("listen_spots").max_height((max_h - 200.0).clamp(70.0, 200.0)).show(ui, |ui| {
                    egui::Grid::new("listen_grid").num_columns(3).spacing([10.0, 4.0]).show(ui, |ui| {
                        for (k, p) in zs.gaps.iter().take(30).enumerate() {
                            let s = src(*p);
                            ui.label(where_(s)).on_hover_text(format!("{:.0} {:.0} {:.0}", s.x, s.y, s.z));
                            ui.label(theme::dim("нет звука"));
                            let r = ui.small_button("Встать");
                            theme::mark(ui.ctx(), format!("listen:gap:{k}"), r.rect);
                            if r.clicked() {
                                go = Some(s);
                            }
                            ui.end_row();
                        }
                        for (k, (p, n)) in zs.contested.iter().take(30).enumerate() {
                            let s = src(*p);
                            ui.label(where_(s)).on_hover_text(format!("{:.0} {:.0} {:.0}", s.x, s.y, s.z));
                            ui.label(theme::dim(format!("спорят: {}", n.join(", "))));
                            let r = ui.small_button("Встать");
                            theme::mark(ui.ctx(), format!("listen:contested:{k}"), r.rect);
                            if r.clicked() {
                                go = Some(s);
                            }
                            ui.end_row();
                        }
                    });
                });
            }
        });
    if !open {
        l.open = false;
    }
    if let Some(s) = go {
        world.resource_mut::<crate::actions::Actions>().push(crate::actions::Action::Camera { pos: Some((s + Vec3::Z * EYE).to_array()), ang: None });
    }
}
