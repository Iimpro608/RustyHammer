//! The leak trail of the last build: vbsp's pointfile (`<map>.lin`) drawn in the 3D view as a bright line from
//! the thing that leaked to the hole, and the view flown to the hole. It stays until the next build or «Скрыть».

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use bevy::prelude::*;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::actions::ActionResult;
use crate::editor::Editor;
use crate::scene::to_bevy32;

#[derive(Clone, Debug, PartialEq)]
pub struct Trail {
    /// From the thing that leaked (first) to the outside (last), Source units.
    pub pts: Vec<[f64; 3]>,
    /// The point of `pts` where the trail leaves the map: the hole.
    pub hole: usize,
    /// The map the build was made of; the trail is drawn only over it.
    pub map: PathBuf,
    /// An areaportal leak: the gap is between two parts of the map, not to the void.
    pub portal: bool,
    pub shown: bool,
    /// The box of every brush the trail was measured against.
    pub bounds: Option<Bounds>,
}

impl Trail {
    /// The thing itself stands in the void, outside every brush: it is the trouble, not a hole in a wall.
    pub fn thing_outside(&self) -> bool {
        self.hole == 0
    }

    /// Things of the map standing where the trail starts (vbsp gives a position, not an id).
    pub fn things_at_start(&self, doc: &crate::doc::Doc) -> Vec<u64> {
        let p = self.pts[0];
        doc.heads()
            .iter()
            .map(|(id, _)| *id)
            .filter(|id| doc.get(*id).and_then(|e| e.vec3("origin")).is_some_and(|o| (0..3).all(|k| (o[k] as f64 - p[k]).abs() < 2.0)))
            .collect()
    }
}

static TRAIL: Mutex<Option<Trail>> = Mutex::new(None);

pub fn get() -> Option<Trail> {
    TRAIL.lock().unwrap().clone()
}

pub fn set(t: Option<Trail>) {
    *TRAIL.lock().unwrap() = t;
}

pub fn shown() -> bool {
    TRAIL.lock().unwrap().as_ref().is_some_and(|t| t.shown)
}

fn set_shown(on: bool) {
    if let Some(t) = TRAIL.lock().unwrap().as_mut() {
        t.shown = on;
    }
}

/// The points of a pointfile. vbsp writes them from the outside of the map to the thing that leaked.
pub fn read_lin(text: &str) -> Vec<[f64; 3]> {
    text.lines()
        .map(|l| l.split_whitespace().take(3).filter_map(|x| x.parse().ok()).collect::<Vec<f64>>())
        .filter(|p| p.len() == 3)
        .map(|p| [p[0], p[1], p[2]])
        .collect()
}

pub type Bounds = ([f64; 3], [f64; 3]);

/// The box of every brush in a VMF text, by their plane points, leaving out brushes inside `skip` (the 3D sky
/// room, which lies far from the playable part and would swallow the hole). A displacement's brush is grown up and
/// down by how far its surface can rise or sink.
pub fn brush_box(vmf: &str, skip: Option<Bounds>) -> Option<Bounds> {
    let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
    let (mut slo, mut shi) = ([f64::MAX; 3], [f64::MIN; 3]);
    let (mut reach, mut in_dist) = (0.0f64, false);
    let inside = |a: [f64; 3], b: [f64; 3]| skip.is_some_and(|(l, h)| (0..3).all(|k| a[k] >= l[k] - 1.0 && b[k] <= h[k] + 1.0));
    let mut flush = |slo: &mut [f64; 3], shi: &mut [f64; 3], reach: &mut f64| {
        if slo[0] <= shi[0] && !inside(*slo, *shi) {
            // ground rises and sinks; sideways it stays within its walls
            for k in 0..3 {
                let r = if k == 2 { *reach } else { 0.0 };
                lo[k] = lo[k].min(slo[k] - r);
                hi[k] = hi[k].max(shi[k] + r);
            }
        }
        *slo = [f64::MAX; 3];
        *shi = [f64::MIN; 3];
        *reach = 0.0;
    };
    for line in vmf.lines() {
        let t = line.trim_start();
        if t == "solid" || t == "entity" {
            flush(&mut slo, &mut shi, &mut reach);
            continue;
        }
        if t == "distances" {
            in_dist = true;
            continue;
        }
        if t.starts_with('}') {
            in_dist = false;
            continue;
        }
        let num_after_key = |t: &str| -> Vec<f64> { t.splitn(4, '"').nth(3).unwrap_or("").trim_end_matches('"').split_whitespace().filter_map(|x| x.parse::<f64>().ok()).collect() };
        if in_dist && t.starts_with("\"row") {
            reach = num_after_key(t).into_iter().fold(reach, |m, d| m.max(d.abs()));
            continue;
        }
        if t.starts_with("\"elevation\"") {
            reach += num_after_key(t).first().map_or(0.0, |e| e.abs());
            continue;
        }
        if !t.starts_with("\"plane\"") {
            continue;
        }
        for p in t.split('(').skip(1) {
            let v: Vec<f64> = p.split(')').next().unwrap_or("").split_whitespace().filter_map(|x| x.parse().ok()).collect();
            if v.len() == 3 {
                for k in 0..3 {
                    slo[k] = slo[k].min(v[k]);
                    shi[k] = shi[k].max(v[k]);
                }
            }
        }
    }
    flush(&mut slo, &mut shi, &mut reach);
    (lo[0] <= hi[0]).then_some((lo, hi))
}

/// The trail from the thing to the outside and the index of the hole: the first point, walking out from the
/// thing, that is no longer inside the box of all brushes. The portal in the hole lies on the outer face of the
/// wall, which is the box's side for an outer wall. A thing already outside the box gets 0: it is the trouble.
pub fn trail(lin: &str, bounds: Option<Bounds>) -> Option<(Vec<[f64; 3]>, usize)> {
    let mut pts = read_lin(lin);
    if pts.len() < 2 {
        return None;
    }
    pts.reverse();
    let inside = |p: &[f64; 3]| bounds.is_some_and(|(lo, hi)| (0..3).all(|k| p[k] > lo[k] + 1.0 && p[k] < hi[k] - 1.0));
    if bounds.is_some() && !inside(&pts[0]) {
        return Some((pts, 0));
    }
    let hole = (1..pts.len()).find(|&k| !inside(&pts[k])).unwrap_or(pts.len() - 1);
    Some((pts, hole))
}

/// The trail of a VMF's leak, with the box it was judged by. A thing is called «in the void» only when it is
/// outside every brush, the sky room's and the terrain's reach too; otherwise the hole is where the trail leaves
/// that whole box.
pub fn trail_vmf(lin: &str, vmf: &str, sky_room: Option<Bounds>) -> Option<(Vec<[f64; 3]>, usize, Option<Bounds>)> {
    // a leak from inside the 3D sky room is a hole in the sky room's own walls
    let first = read_lin(lin).last().copied();
    if let (Some(room), Some(p)) = (sky_room, first) {
        if (0..3).all(|k| p[k] >= room.0[k] && p[k] <= room.1[k]) {
            let (pts, hole) = trail(lin, Some(room))?;
            return Some((pts, hole, Some(room)));
        }
    }
    let bounds = brush_box(vmf, sky_room);
    let (pts, mut hole) = trail(lin, bounds)?;
    if hole == 0 {
        let all = brush_box(vmf, None);
        let within = |p: &[f64; 3]| all.is_some_and(|(lo, hi)| (0..3).all(|k| p[k] >= lo[k] && p[k] <= hi[k]));
        if within(&pts[0]) {
            hole = (1..pts.len()).find(|&k| !within(&pts[k])).unwrap_or(pts.len() - 1);
        }
    }
    Some((pts, hole, bounds))
}

/// Back along the trail from the hole toward the thing, so the hole is seen from inside the map.
const BACK: f64 = 160.0;
/// How far inside the map's outer side the view stands for a hole in that side.
const INSET: f64 = 192.0;
/// A hole this close to the box's side is in the outer shell (its walls are thinner than this).
const SHELL: f64 = 32.0;

/// Where the view stands to look at the hole: on the trail, `BACK` units before the hole (or at the thing, when
/// the trail inside is shorter), a little higher; Source position and [pitch, yaw] in degrees.
pub fn view(t: &Trail) -> ([f64; 3], [f64; 2]) {
    let hole = t.pts[t.hole];
    if t.thing_outside() {
        return look_at(away_from(hole, t.bounds), hole);
    }
    let mut at = t.pts[0];
    let mut left = BACK;
    for k in (1..=t.hole).rev() {
        let (a, b) = (t.pts[k], t.pts[k - 1]);
        let d = dist(a, b);
        if d >= left {
            let f = left / d;
            at = [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f, a[2] + (b[2] - a[2]) * f];
            left = 0.0;
            break;
        }
        left -= d;
    }
    if left > 0.0 {
        at = t.pts[0];
    }
    // a hole in the map's outer shell: the trail often runs inside the gap along the wall, so the view steps in
    // from that side to see the wall and its gap
    if let Some((lo, hi)) = t.bounds {
        for k in 0..3 {
            if hole[k] >= hi[k] - SHELL {
                at[k] = at[k].min(hi[k] - INSET);
            } else if hole[k] <= lo[k] + SHELL {
                at[k] = at[k].max(lo[k] + INSET);
            }
        }
    }
    at[2] += 24.0;
    look_at(at, hole)
}

/// A thing in the void is seen from the map's side of it, `BACK` units off and a little above.
fn away_from(p: [f64; 3], bounds: Option<Bounds>) -> [f64; 3] {
    let c = bounds.map(|(lo, hi)| [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, (lo[2] + hi[2]) / 2.0]).unwrap_or([0.0; 3]);
    let d = [c[0] - p[0], c[1] - p[1], 0.0];
    let len = (d[0] * d[0] + d[1] * d[1]).sqrt();
    let (dx, dy) = if len > 1.0 { (d[0] / len, d[1] / len) } else { (1.0, 0.0) };
    [p[0] + dx * BACK, p[1] + dy * BACK, p[2] + 64.0]
}

fn look_at(at: [f64; 3], to: [f64; 3]) -> ([f64; 3], [f64; 2]) {
    let d = [to[0] - at[0], to[1] - at[1], to[2] - at[2]];
    let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(1e-6);
    let pitch = -(d[2] / len).clamp(-1.0, 1.0).asin().to_degrees();
    let yaw = d[1].atan2(d[0]).to_degrees();
    (at, [pitch, yaw])
}

fn dist(a: [f64; 3], b: [f64; 3]) -> f64 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

/// After a build: the trail of a leak, or nothing. A new build always drops the old trail.
pub fn after_build(map: &Path, lin: Option<&str>, vmf: Option<&str>, sky_room: Option<Bounds>, portal: bool) -> Option<Trail> {
    let t = lin.and_then(|l| match vmf {
        Some(v) => trail_vmf(l, v, sky_room),
        None => trail(l, None).map(|(p, h)| (p, h, None)),
    });
    let t = t.map(|(pts, hole, bounds)| Trail { pts, hole, map: map.to_path_buf(), portal, shown: false, bounds });
    set(t.clone());
    t
}

#[derive(Deserialize, Debug, Clone, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct LeakReq {
    /// state (default), show (draw it and fly to the hole), hide.
    #[serde(default)]
    pub op: Option<String>,
}

pub fn state_json() -> Value {
    match get() {
        None => json!({"trail": false}),
        Some(t) => {
            let (p, a) = view(&t);
            json!({
            "trail": true,
            "shown": t.shown,
            "points": t.pts.len(),
            "hole": t.pts[t.hole],
            "thing": t.pts[0],
            "portal": t.portal,
            "map": t.map.display().to_string(),
            "view": {"pos": p, "ang": a},
            })
        }
    }
}

/// The `leak` command and the window's buttons.
pub fn op(world: &mut World, r: LeakReq) -> ActionResult {
    match r.op.as_deref().unwrap_or("state") {
        "state" => {}
        "show" => {
            let Some(t) = get() else { return Err("Дорожки утечки нет: последняя сборка не нашла дыры.".into()) };
            set_shown(true);
            let (p, a) = view(&t);
            let Some((cam, mut tf)) = crate::actions::main_cam_pub(world) else { return Err("no camera".into()) };
            let at = Vec3::from_array(to_bevy32([p[0] as f32, p[1] as f32, p[2] as f32]));
            world.resource_scope(|_, mut ctl: Mut<crate::CamCtl>| crate::place_camera(&mut tf, &mut ctl, at, a[0] as f32, a[1] as f32));
            world.entity_mut(cam).insert(tf);
        }
        "hide" => set_shown(false),
        o => return Err(format!("leak: unknown op {o}")),
    }
    Ok(state_json())
}

#[derive(Default, Reflect, GizmoConfigGroup)]
struct LeakGizmo;

pub fn add(app: &mut App) {
    // drawn over the walls: the trail runs inside them and through the hole
    app.insert_gizmo_config(LeakGizmo, GizmoConfig { depth_bias: -1.0, line: GizmoLineConfig { width: 4.0, ..default() }, ..default() });
    app.add_systems(Update, draw);
}

fn draw(ed: Option<Res<Editor>>, time: Res<Time>, mut g: Gizmos<LeakGizmo>) {
    let Some(t) = get().filter(|t| t.shown) else { return };
    let Some(ed) = ed else { return };
    if ed.doc.path != t.map {
        return;
    }
    let p = |a: [f64; 3]| Vec3::from_array(to_bevy32([a[0] as f32, a[1] as f32, a[2] as f32]));
    // the part inside the map bright, the rest out in the void dimmer; a slow pulse so it reads as a marker
    let pulse = 0.75 + 0.25 * (time.elapsed_secs() * 3.0).sin();
    let hot = Color::srgb(1.0, 0.15 * pulse, 0.85 * pulse);
    g.linestrip(t.pts[..=t.hole].iter().map(|&a| p(a)), hot);
    g.linestrip(t.pts[t.hole..].iter().map(|&a| p(a)), Color::srgba(1.0, 0.4, 0.9, 0.45));
    let iso = |c: Vec3| Isometry3d::from_translation(c);
    g.sphere(iso(p(t.pts[t.hole])), 24.0, Color::srgb(1.0, 0.9, 0.1));
    g.sphere(iso(p(t.pts[t.hole])), 12.0, Color::srgb(1.0, 0.9, 0.1));
    g.sphere(iso(p(t.pts[0])), 16.0, Color::srgb(0.2, 1.0, 0.4));
}

#[cfg(test)]
mod tests {
    use super::*;

    // vbsp order: outside first, the thing last
    const LIN: &str = "-16384 0 64\n300 0 64\n264 0 64\n100 0 40\n0 0 40\n";

    #[test]
    fn hole_is_where_the_trail_leaves_the_brushes() {
        let b = Some(([-272.0, -272.0, -16.0], [272.0, 272.0, 272.0]));
        let (pts, hole) = trail(LIN, b).unwrap();
        assert_eq!(pts[0], [0.0, 0.0, 40.0], "the thing first");
        assert_eq!(pts[hole], [300.0, 0.0, 64.0], "the first point out of the box");
        let t = Trail { pts, hole, map: PathBuf::new(), portal: false, shown: true, bounds: None };
        let (at, ang) = view(&t);
        assert!(dist(at, t.pts[t.hole]) < BACK + 40.0, "near the hole: {at:?}");
        assert!(ang[1].abs() < 1.0, "looks east: {ang:?}");
    }

    #[test]
    fn a_hole_in_the_shell_is_seen_from_inside() {
        // the trail runs inside a slit of the east wall, out at its south end
        let pts = vec![[0.0, 0.0, 8.0], [2056.0, 0.0, 64.0], [2056.0, -2000.0, 64.0], [2056.0, -2064.0, 64.0], [2056.0, -16384.0, 64.0]];
        let t = Trail { pts, hole: 3, map: PathBuf::new(), portal: false, shown: true, bounds: Some(([-2064.0, -2064.0, -64.0], [2064.0, 2064.0, 3088.0])) };
        let (at, ang) = view(&t);
        assert!(at[0] <= 2064.0 - INSET && at[1] >= -2064.0 + INSET, "stepped in from both sides: {at:?}");
        assert!(dist(at, t.pts[3]) < 300.0, "still near: {at:?}");
        assert!(ang[1] < -10.0 && ang[1] > -80.0, "looks south-east: {ang:?}");
    }

    #[test]
    fn short_trail_views_from_the_thing() {
        let t = Trail { pts: vec![[0.0, 0.0, 0.0], [50.0, 0.0, 0.0], [5000.0, 0.0, 0.0]], hole: 1, map: PathBuf::new(), portal: false, shown: true, bounds: None };
        let (at, _) = view(&t);
        assert_eq!(at, [0.0, 0.0, 24.0]);
    }

    #[test]
    fn the_sky_room_is_left_out_of_the_box() {
        let solid = |a: f64, b: f64| format!("\tsolid\n\t{{\n\t\tside\n\t\t{{\n\t\t\t\"plane\" \"({a} {a} {a}) ({b} {b} {b}) ({a} {b} {a})\"\n\t\t}}\n\t}}\n");
        let vmf = format!("world\n{{\n{}{}}}\n", solid(-512.0, 512.0), solid(9000.0, 9500.0));
        assert_eq!(brush_box(&vmf, None), Some(([-512.0; 3], [9500.0; 3])));
        assert_eq!(brush_box(&vmf, Some(([8900.0; 3], [9600.0; 3]))), Some(([-512.0; 3], [512.0; 3])));
        // a leak that starts in the sky room is a hole, not a thing in the void
        let (_, hole, b) = trail_vmf("20000 9400 9400\n9400 9400 9400\n9200 9200 9200\n", &vmf, Some(([8900.0; 3], [9600.0; 3]))).unwrap();
        assert_eq!((hole, b), (2, Some(([8900.0; 3], [9600.0; 3]))));
    }

    #[test]
    fn terrain_reaches_past_its_brush() {
        let vmf = "world\n{\n\tsolid\n\t{\n\t\tside\n\t\t{\n\t\t\t\"plane\" \"(0 0 0) (100 100 10) (0 100 0)\"\n\t\t\tdispinfo\n\t\t\t{\n\t\t\t\t\"elevation\" \"0\"\n\t\t\t\tdistances\n\t\t\t\t{\n\t\t\t\t\t\"row0\" \"0 40 -5\"\n\t\t\t\t}\n\t\t\t\tnormals\n\t\t\t\t{\n\t\t\t\t\t\"row0\" \"0 0 900\"\n\t\t\t\t}\n\t\t\t}\n\t\t}\n\t}\n}\n";
        assert_eq!(brush_box(vmf, None), Some(([0.0, 0.0, -40.0], [100.0, 100.0, 50.0])));
    }

    #[test]
    fn a_thing_in_the_void_is_the_trouble() {
        let b = Some(([-1024.0, -1024.0, -64.0], [1024.0, 1024.0, 512.0]));
        let (pts, hole) = trail("3076 512 3344\n17000 0 0\n", b).unwrap();
        assert_eq!((pts[0], hole), ([17000.0, 0.0, 0.0], 0));
        let t = Trail { pts, hole, map: PathBuf::new(), portal: false, shown: false, bounds: b };
        let (at, _) = view(&t);
        assert!(dist(at, [17000.0, 0.0, 0.0]) < 300.0 && at[0] < 17000.0);
    }

    #[test]
    fn no_trail_without_points() {
        assert!(trail("", None).is_none());
        assert!(trail("1 2 3\n", None).is_none());
    }
}
