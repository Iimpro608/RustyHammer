//! «Под модель»: a door, a window or any model pushed into a wall gets the opening it needs, cut by the same
//! code as «Проём». Nothing ties the hole to the model in the file: the hole a model owns is the one its own
//! box would cut where it stands, so a map saved and opened again still knows which hole goes with which door.

use bevy::prelude::*;
use bevy_egui::egui;

use crate::brush::V3;
use crate::brushes::Brushes;
use crate::build::UNITS_PER_M;
use crate::build::geom::V2;
use crate::cutout::{self, Frame, Plan, Shape};
use crate::doc::Ent;
use crate::editor::Editor;

/// Room a door leaf needs at its sides and top so it swings without rubbing the frame, Source units.
pub const DOOR_GAP: f64 = 2.0;
/// Room round a window or any other model set into a wall, so its edges do not sit flush in the wall's faces.
pub const FIT_GAP: f64 = 1.0;
/// A model standing this close above the wall's bottom gets a hole right down to it (a doorway, no sill).
pub const FLOOR_REACH: f64 = 4.0;
/// Less than this into the wall is a model leaning on it, not pushed into it.
pub const MIN_PUSH: f64 = 2.0;
/// A hole is a model's own when every side is within this of where its box puts them, units.
const SAME: f64 = 1.5;

/// The opening a model needs: the wall brush, its frame turned toward the model, and the hole in (u, v).
#[derive(Clone, Debug)]
pub struct Cut {
    pub brush: u64,
    pub frame: Frame,
    pub lo: V2,
    pub hi: V2,
}

impl Cut {
    /// Two corners of the hole on the wall's face, as `cutout::plan_add` takes them.
    pub fn corners(&self) -> (V3, V3) {
        (self.frame.at(self.lo, self.frame.front), self.frame.at(self.hi, self.frame.front))
    }

    pub fn size(&self) -> V2 {
        [self.hi[0] - self.lo[0], self.hi[1] - self.lo[1]]
    }

    /// The hole's outline just off the face, for drawing: four Source points.
    pub fn outline(&self) -> [V3; 4] {
        let f = &self.frame;
        let w = f.front + 0.5;
        [f.at(self.lo, w), f.at([self.hi[0], self.lo[1]], w), f.at(self.hi, w), f.at([self.lo[0], self.hi[1]], w)]
    }

    pub fn plan(&self, b: &Brushes, ed: &Editor) -> Result<Plan, String> {
        let (lo, hi) = self.corners();
        let mut p = cutout::plan_add(b, ed, self.brush, self.frame.n, lo, hi, Shape::Rect, 0)?;
        p.label = "Проём под модель";
        Ok(p)
    }
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// Whether a model spanning w0..w1 across a wall between ack and ront is in it rather than leaning on it:
/// [MIN_PUSH] deep, or half its own depth for a leaf thinner than that.
fn pushed(w0: f64, w1: f64, front: f64, back: f64) -> bool {
    w1.min(front) - w0.max(back) >= MIN_PUSH.min(0.5 * (w1 - w0))
}

fn span(xs: impl Iterator<Item = f64>) -> (f64, f64) {
    xs.fold((f64::MAX, f64::MIN), |(a, b), x| (a.min(x), b.max(x)))
}

/// Whether a model is hung in a doorway: it gets room round it to swing.
pub fn is_door(class: &str, model: &str) -> bool {
    class.eq_ignore_ascii_case("prop_door_rotating") || {
        let m = model.to_ascii_lowercase().replace('\\', "/");
        let name = m.rsplit('/').next().unwrap_or(&m);
        word(name, "door") && !name.contains("frame")
    }
}

/// Whether a part of the file name (between _, -, .) starts with w: door01_left is a door,
/// outdoor_lamp is not.
fn word(name: &str, w: &str) -> bool {
    name.split(|c: char| !c.is_ascii_alphanumeric()).any(|p| p.starts_with(w))
}

/// Whether a model placed into a wall gets its opening by itself: a door or a window, by its class or by the
/// name of its file. Anything else (a crate, a lamp, a shelf against a wall) leaves the wall alone; it can still
/// be given one on purpose with «Под модель».
pub fn opens(class: &str, model: &str) -> bool {
    let m = model.to_ascii_lowercase().replace('\\', "/");
    let name = m.rsplit('/').next().unwrap_or(&m);
    is_door(class, model) || word(name, "window") || word(name, "door")
}

/// Whether the model's box stands square to the wall: its sides along or across it. A box at a slant would
/// need a crooked hole, which is refused instead.
pub fn square(f: &Frame, pts: &[V3; 8]) -> bool {
    let mut us: Vec<f64> = pts.iter().map(|p| f.uv(*p)[0]).collect();
    us.sort_by(f64::total_cmp);
    let (lo, hi) = (us[0], us[7]);
    us.iter().all(|u| (u - lo).abs() < 0.25 || (u - hi).abs() < 0.25)
}

const TOUCH: &str = "Модель только касается стены — вдвиньте её в стену, тогда под ней будет проём";

const LOW: &str = "Модель стоит слишком низко — под ней не осталось бы стены. Поднимите её или поставьте дверь";

const SLANT: &str = "Модель стоит к стене наискось — поверните её ровно вдоль или поперёк стены, тогда проём прорежется";

/// The eight corners of a model's box (its own space, Bevy axes) placed by `tf`, in Source coordinates.
pub fn corners(tf: &Transform, min: Vec3, max: Vec3) -> [V3; 8] {
    let m = tf.to_matrix();
    std::array::from_fn(|i| {
        let p = Vec3::new(if i & 1 == 0 { min.x } else { max.x }, if i & 2 == 0 { min.y } else { max.y }, if i & 4 == 0 { min.z } else { max.z });
        let s = crate::scene::to_source(m.transform_point3(p));
        [s[0] as f64, s[1] as f64, s[2] as f64]
    })
}

/// The hole (u, v box, whole units) the model's corners need in a wall with frame `f` whose bottom is at
/// `bottom`: the model's outline across the wall; a door gets room round it and goes down to the bottom when it
/// stands near it, anything else keeps the wall under it.
pub fn hole_for(f: &Frame, pts: &[V3; 8], door: bool, bottom: f64) -> (V2, V2) {
    let (u0, u1) = span(pts.iter().map(|p| f.uv(*p)[0]));
    let (v0, v1) = span(pts.iter().map(|p| p[2]));
    let gap = if door { DOOR_GAP } else { FIT_GAP };
    // a door swings clear of the sill it stands on; anything else has room under it too
    let under = if door { 0.0 } else { FIT_GAP };
    let mut a = [(u0 - gap).floor(), (v0 - under).floor().max(bottom)];
    if door && a[1] - bottom <= FLOOR_REACH {
        a[1] = bottom;
    }
    let c = [(u1 + gap).ceil(), (v1 + gap).ceil().max(a[1] + cutout::MIN_SIZE)];
    (a, c)
}

/// The wall frame of a block: its thinnest way through. A square pillar is as thin both ways; of those the one
/// the model goes through the short way, so a door pointed at its face is across the faces it looks at.
fn across(text: &str, pts: &[V3; 8]) -> Option<Frame> {
    let depth = |f: &Frame| {
        let (w0, w1) = span(pts.iter().map(|p| dot(f.n, *p)));
        w1 - w0
    };
    let fs = cutout::frames(text);
    let thin = fs.first()?.thick();
    fs.into_iter().take_while(|f| f.thick() < thin + 1.0).min_by(|a, b| depth(a).total_cmp(&depth(b)))
}

/// The hole a model with these corners needs, and in which wall. `Ok(None)`: the model is in no block at all.
/// `Err`: it is in one but no hole can be made, said for a beginner.
pub fn find(b: &Brushes, ed: &Editor, pts: &[V3; 8], door: bool) -> Result<Option<Cut>, String> {
    let lo: V3 = std::array::from_fn(|k| span(pts.iter().map(|p| p[k])).0);
    let hi: V3 = std::array::from_fn(|k| span(pts.iter().map(|p| p[k])).1);
    let mut why: Option<String> = None;
    let mut found: Vec<(f64, f64, Cut)> = Vec::new();
    let mut ids: Vec<u64> = b.info.iter().filter(|(_, i)| (0..3).all(|k| i.geo.lo[k] < hi[k] + 0.01 && i.geo.hi[k] > lo[k] - 0.01)).map(|(id, _)| *id).collect();
    ids.sort_unstable();
    for id in ids {
        let g = &b.info[&id].geo;
        if g.tools || g.water {
            continue;
        }
        // standing on a floor or hanging under a ceiling is not being pushed into a wall
        let rise = hi[2].min(g.hi[2]) - lo[2].max(g.lo[2]);
        if rise < 0.5 * (hi[2] - lo[2]).min(g.hi[2] - g.lo[2]) {
            continue;
        }
        if g.disp {
            why.get_or_insert_with(|| "Землю так не прорезать — проём под модель режется только в стене из блоков".into());
            continue;
        }
        let Some(text) = ed.doc.solid(id) else { continue };
        let Some(f) = across(text, pts) else { continue };
        let (w0, w1) = span(pts.iter().map(|p| dot(f.n, *p)));
        let push = w1.min(f.front) - w0.max(f.back);
        if !pushed(w0, w1, f.front, f.back) {
            why.get_or_insert_with(|| TOUCH.into());
            continue;
        }
        // the face the model stands out of is the front
        let f = if (w0 + w1) / 2.0 < (f.front + f.back) / 2.0 { cutout::frame_of(text, [-f.n[0], -f.n[1], 0.0]).unwrap_or(f) } else { f };
        if !square(&f, pts) {
            why = Some(SLANT.into());
            continue;
        }
        let Some((wlo, whi, _)) = cutout::extent(b, ed, id, &f) else { continue };
        let (a, c) = hole_for(&f, pts, door, wlo[1]);
        if c[0] - a[0] > whi[0] - wlo[0] - 2.0 * cutout::MIN_SIZE + 0.5 {
            why = Some(format!(
                "Модель шире стены ({} м против {} м) — проём под ней не прорезать, от стены ничего бы не осталось",
                format!("{:.2}", (c[0] - a[0]) / UNITS_PER_M).replace('.', ","),
                format!("{:.2}", (whi[0] - wlo[0]) / UNITS_PER_M).replace('.', ",")
            ));
            continue;
        }
        if !door && a[1] < wlo[1] + cutout::MIN_SIZE - 0.5 {
            why = Some(LOW.into());
            continue;
        }
        if c[1] > whi[1] - cutout::MIN_SIZE + 0.5 {
            why = Some("Модель выше стены — проём под ней не прорезать: над ним не осталось бы стены".into());
            continue;
        }
        // the wall the model goes through the short way first: at a T the return wall may hold it as deep,
        // but along its own width, not its thickness
        let fill = if w1 - w0 > 1e-6 { push / (w1 - w0) } else { 1.0 };
        found.push((fill, push, Cut { brush: id, frame: f, lo: a, hi: c }));
    }
    found.sort_by(|x, y| y.0.total_cmp(&x.0).then(y.1.total_cmp(&x.1)));
    // the first wall the hole can really be cut in, else why the best one cannot
    let mut first: Option<String> = None;
    for (_, _, c) in found {
        match c.plan(b, ed) {
            Ok(_) => return Ok(Some(c)),
            Err(e) => {
                first.get_or_insert(e);
            }
        }
    }
    match (first, why) {
        (Some(w), _) | (None, Some(w)) => Err(w),
        (None, None) => Ok(None),
    }
}

/// How far to move a model standing against a wall's face, square to it, so that it is in the middle of the
/// wall's thickness, a door also down to the bottom of the wall. None when it stands against no wall, is turned
/// to it at a slant, or is thicker than it.
fn into_wall(b: &Brushes, ed: &Editor, pts: &[V3; 8], door: bool) -> Option<V3> {
    // standing on the face, give or take the rounding of a placed model's position
    const NEAR: f64 = 1.0;
    let lo: V3 = std::array::from_fn(|k| span(pts.iter().map(|p| p[k])).0);
    let hi: V3 = std::array::from_fn(|k| span(pts.iter().map(|p| p[k])).1);
    let mut ids: Vec<u64> = b.info.iter().filter(|(_, i)| (0..3).all(|k| i.geo.lo[k] < hi[k] + NEAR && i.geo.hi[k] > lo[k] - NEAR)).map(|(id, _)| *id).collect();
    ids.sort_unstable();
    let mut best: Option<(f64, V3)> = None;
    for id in ids {
        let g = &b.info[&id].geo;
        if g.tools || g.water || g.disp {
            continue;
        }
        let rise = hi[2].min(g.hi[2]) - lo[2].max(g.lo[2]);
        if rise < 0.5 * (hi[2] - lo[2]).min(g.hi[2] - g.lo[2]) {
            continue;
        }
        let Some(text) = ed.doc.solid(id) else { continue };
        let Some(f) = across(text, pts) else { continue };
        if f.n[2].abs() > 0.01 || !square(&f, pts) {
            continue;
        }
        let (w0, w1) = span(pts.iter().map(|p| dot(f.n, *p)));
        let gap = (w0 - f.front).max(f.back - w1);
        // leaning on the face or barely in it; one sunk deeper was refused for another reason that stands
        if gap > NEAR || gap < -MIN_PUSH || w1 - w0 >= f.front - f.back {
            continue;
        }
        // the model's side across the wall must face it, not run past its end
        let (u0, u1) = span(pts.iter().map(|p| f.uv(*p)[0]));
        let Some((wlo, whi, _)) = cutout::extent(b, ed, id, &f) else { continue };
        if u1 <= wlo[0] || u0 >= whi[0] {
            continue;
        }
        let by = (f.front + f.back) / 2.0 - (w0 + w1) / 2.0;
        if best.as_ref().is_none_or(|(gb, _)| gap < *gb) {
            let down = if door { wlo[1] - lo[2] } else { 0.0 };
            best = Some((gap, [f.n[0] * by, f.n[1] * by, down]));
        }
    }
    best.map(|(_, d)| d)
}

/// Model path and whether it hangs in a doorway, for an entity that is a prop with a model.
pub fn model_of(e: &Ent) -> Option<(String, bool)> {
    let class = e.class();
    if !class.to_ascii_lowercase().starts_with("prop_") {
        return None;
    }
    let m = e.get("model")?.to_string();
    let door = is_door(class, &m);
    Some((m, door))
}

/// The hole a model standing with these corners made: a brush of that wall and the hole's number in it.
pub fn owned(b: &Brushes, ed: &Editor, pts: &[V3; 8], door: bool) -> Option<(u64, usize)> {
    let reach = DOOR_GAP + 1.0;
    let lo: V3 = std::array::from_fn(|k| span(pts.iter().map(|p| p[k])).0 - reach);
    let hi: V3 = std::array::from_fn(|k| span(pts.iter().map(|p| p[k])).1 + reach);
    let mut ids: Vec<u64> = b.info.iter().filter(|(_, i)| !i.geo.disp && (0..3).all(|k| i.geo.lo[k] < hi[k] && i.geo.hi[k] > lo[k])).map(|(id, _)| *id).collect();
    ids.sort_unstable();
    let mut seen: Vec<u64> = Vec::new();
    for id in ids {
        if seen.contains(&id) {
            continue;
        }
        let Some(w) = cutout::wall_of(b, ed, id) else { continue };
        seen.extend(w.ids.iter().copied());
        let (a, c) = hole_for(&w.frame, pts, door, w.bottom);
        let (w0, w1) = span(pts.iter().map(|p| dot(w.frame.n, *p)));
        if !pushed(w0, w1, w.frame.front, w.frame.back) {
            continue;
        }
        if let Some(k) = w.holes.iter().position(|h| is_rect(h, a, c)) {
            return Some((id, k));
        }
    }
    None
}

/// Whether hole `h` is the rectangle `a`–`c` the model would cut: each corner there and every point on its
/// sides. An oval or an arch with the same box is someone's own shape, not the model's.
fn is_rect(h: &[V2], a: V2, c: V2) -> bool {
    let near = |x: f64, y: f64| (x - y).abs() < SAME;
    let corners = [a, [c[0], a[1]], c, [a[0], c[1]]];
    let on_side = |p: &V2| {
        let inside = |k: usize| p[k] > a[k] - SAME && p[k] < c[k] + SAME;
        ((near(p[0], a[0]) || near(p[0], c[0])) && inside(1)) || ((near(p[1], a[1]) || near(p[1], c[1])) && inside(0))
    };
    corners.iter().all(|q| h.iter().any(|p| near(p[0], q[0]) && near(p[1], q[1]))) && h.iter().all(on_side)
}

/// A model placed from the catalogue: its corners from its box and the entity's own place and turn.
pub fn ent_corners(world: &World, e: &Ent) -> Option<([V3; 8], bool)> {
    let (m, door) = model_of(e)?;
    let m = crate::vfs::normalize(&m);
    let info = world.get_resource::<crate::assets::Lib>()?.models.get(&m).map(|r| r.info.clone())?;
    if !info.ok || info.min.x > info.max.x {
        return None;
    }
    Some((corners(&crate::editor::ent_transform(e), info.min, info.max), door))
}

/// Where a model pointed at a wall face goes so that it is in the wall (Bevy origin and yaw): turned so its
/// thinnest side runs through the wall (the half-turn nearest `yaw`), its middle in the middle of the wall's
/// thickness under the pointer, a door down on the floor in front of the wall, anything else with its bottom
/// where the pointer is. None when `n` is not a wall's face or no block is behind it.
#[allow(clippy::too_many_arguments)]
pub fn seat(world: &mut World, hp: Vec3, n: Vec3, min: Vec3, max: Vec3, scale: f32, yaw: f32, door: bool) -> Option<(Vec3, f32)> {
    if n.y.abs() > 0.3 {
        return None;
    }
    let n = Vec3::new(n.x, 0.0, n.z).normalize_or_zero();
    let src = |p: Vec3| {
        let s = crate::scene::to_source(p);
        [s[0] as f64, s[1] as f64, s[2] as f64]
    };
    let (a, b) = (src(hp + n), src(hp));
    let ns = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    let (id, t) = world.resource::<Brushes>().pick_ray([b[0] + ns[0], b[1] + ns[1], b[2] + ns[2]], [-ns[0], -ns[1], -ns[2]])?;
    // the face under the pointer must be the block's own, not a model standing in front of a wall
    if t > 1.5 {
        return None;
    }
    let thick = {
        let text = world.resource::<Editor>().doc.solid(id)?;
        let f = cutout::frames(text).into_iter().find(|f| dot(f.n, ns).abs() > 0.99)?;
        f.thick() as f32
    };
    // a wall standing on a floor slab starts above the ground in front of it: the door stands on the slab
    let foot = crate::scene::to_bevy([0.0, 0.0, world.resource::<Brushes>().info.get(&id)?.geo.lo[2]])[1];
    // the model's thin side, in its own space
    let ext = max - min;
    let thin = if ext.x <= ext.z { Vec3::X } else { Vec3::Z };
    let best = (0..360)
        .map(|d| d as f32)
        .filter(|d| (scene_rot(*d) * thin).dot(n).abs() > 0.9999)
        .min_by(|a, b| ang_gap(*a, yaw).total_cmp(&ang_gap(*b, yaw)))
        .or_else(|| (0..3600).map(|d| d as f32 / 10.0).max_by(|a, b| (scene_rot(*a) * thin).dot(n).abs().total_cmp(&(scene_rot(*b) * thin).dot(n).abs())))?;
    let rot = scene_rot(best);
    let mid = (min + max) * 0.5 * scale;
    let centre = hp - n * (thick * 0.5);
    let mut o = centre - rot * mid;
    o.y = if door {
        // the floor just in front of the wall
        let from = hp + n * (ext.max_element() * scale + 4.0) + Vec3::Y * 2.0;
        let floor = crate::editor::cast(world, from, -Vec3::Y, &Default::default(), false).map(|h| from.y - h.t)?;
        floor.max(foot) - min.y * scale
    } else {
        hp.y - min.y * scale
    };
    Some((o, best))
}

fn scene_rot(yaw: f32) -> Quat {
    crate::scene::angles_to_quat(0.0, yaw, 0.0)
}

fn ang_gap(a: f32, b: f32) -> f32 {
    let d = (a - b).rem_euclid(360.0);
    d.min(360.0 - d)
}

/// What the model in hand would do to a wall where it would go now.
#[derive(Clone, Debug)]
pub struct Ghost {
    /// The hole's corners just off the wall's face, Source.
    pub outline: [V3; 4],
    pub size: V2,
    /// No hole this time: the setting is off or Shift is held.
    pub off: bool,
    /// In a block, but no hole can be made: why.
    pub why: Option<String>,
    /// Where the width and the height are written, interface points.
    pub labels: Vec<(egui::Pos2, String)>,
}

/// The opening a model being placed would get, worked out again only when it or the blocks change.
pub fn ghost(world: &mut World, model: &str, tf: &Transform, min: Vec3, max: Vec3, want: bool) -> Option<Ghost> {
    type Memo = Option<(String, [i64; 5], u64, Option<Ghost>)>;
    static MEMO: std::sync::Mutex<Memo> = std::sync::Mutex::new(None);
    let q = |x: f32| (x * 8.0).round() as i64;
    let yaw = tf.rotation.to_euler(EulerRot::YXZ).0;
    let key = [q(tf.translation.x), q(tf.translation.y), q(tf.translation.z), q(yaw.to_degrees()), q(tf.scale.x)];
    let rev = world.resource::<Brushes>().rev;
    let known = MEMO.lock().ok().and_then(|m| m.as_ref().filter(|(m, k, v, _)| m == model && *k == key && *v == rev).map(|x| x.3.clone()));
    let mut g = match known {
        Some(g) => g,
        None => {
            let pts = corners(tf, min, max);
            let (b, ed) = (world.resource::<Brushes>(), world.resource::<Editor>());
            let g = match find(b, ed, &pts, is_door("", model)) {
                Ok(None) => None,
                // green only for the cut the click would really make
                Ok(Some(c)) => Some(match c.plan(b, ed) {
                    Ok(_) => Ghost { outline: c.outline(), size: c.size(), off: false, why: None, labels: Vec::new() },
                    Err(why) => Ghost { outline: [[0.0; 3]; 4], size: [0.0, 0.0], off: false, why: Some(why), labels: Vec::new() },
                }),
                Err(why) =>Some(Ghost { outline: [[0.0; 3]; 4], size: [0.0, 0.0], off: false, why: Some(why), labels: Vec::new() }),
            };
            if let Ok(mut m) = MEMO.lock() {
                *m = Some((model.to_string(), key, rev, g.clone()));
            }
            g
        }
    }?;
    g.off = !want;
    if g.why.is_none() {
        // the camera may have moved even when the model did not: the labels are placed every frame
        let zoom = world.resource::<crate::ui::UiState>().zoom.max(0.1);
        let mid = |a: V3, b: V3| [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0, (a[2] + b[2]) / 2.0];
        let o = g.outline;
        for (p, text) in [(mid(o[2], o[3]), format!("ширина {}", metres(g.size[0]))), (mid(o[1], o[2]), format!("высота {}", metres(g.size[1])))] {
            if let Some(s) = crate::ui::shapecut::screen_of(world, p) {
                g.labels.push((egui::pos2(s.x / zoom, s.y / zoom), text));
            }
        }
    }
    Some(g)
}

fn placing(u: &crate::ui::UiState) -> bool {
    matches!(u.tool, crate::ui::Tool::Place(_))
}

/// The hole's outline in the view: green where it will be cut, grey when not this time.
pub fn draw(mut g: Gizmos, u: Res<crate::ui::UiState>) {
    let Some(c) = u.model_cut.as_ref().filter(|c| c.why.is_none() && placing(&u)) else { return };
    let col = if c.off { Color::srgba(0.7, 0.7, 0.7, 0.7) } else { Color::srgb(0.45, 0.95, 0.55) };
    let mut strip: Vec<Vec3> = c.outline.iter().map(|p| Vec3::from_array(crate::scene::to_bevy(*p))).collect();
    strip.push(strip[0]);
    g.linestrip(strip, col);
}

/// Width and height by the outline, a line under the pointer on what the click will do, and the state for
/// the `ui` command.
pub fn overlay(mut contexts: bevy_egui::EguiContexts, u: Res<crate::ui::UiState>, mut actions: ResMut<crate::actions::Actions>) {
    use crate::ui::theme;
    let Ok(ctx) = contexts.ctx_mut() else { return };
    offer_ui(ctx, &mut actions);
    let Some(c) = u.model_cut.as_ref().filter(|_| placing(&u)) else { return };
    let col = if c.why.is_some() { theme::WARN } else if c.off { theme::TEXT_DIM } else { egui::Color32::from_rgb(130, 220, 140) };
    let mut shown = Vec::new();
    let zoom = u.zoom.max(0.1);
    let cursor = u.cursor.map(|c| egui::pos2(c.x / zoom, c.y / zoom));
    if !u.over_ui {
        for (i, (p, text)) in c.labels.iter().enumerate() {
            let r = crate::ui::linelabel::paint(ctx, &format!("modelcut{i}"), *p, text.clone(), col, cursor);
            shown.push([r.min.x, r.min.y, r.max.x, r.max.y]);
        }
        let note = match (&c.why, c.off) {
            (Some(w), _) => format!("Проёма не будет: {w}"),
            (None, true) => "Без проёма в этот раз".to_string(),
            (None, false) => "Под моделью прорежется проём · Shift — без проёма".to_string(),
        };
        if let Some(cur) = cursor {
            let r = crate::ui::linelabel::paint(ctx, "modelcut_note", egui::pos2(cur.x + 20.0, cur.y + 40.0), note, col, None);
            theme::mark(ctx, "modelcut:note", r);
        }
    }
    if actions.ui_report.is_object() {
        actions.ui_report["model_cut"] = serde_json::json!({"outline": c.outline, "size": c.size, "off": c.off, "why": c.why, "labels": shown});
    }
}

fn metres(units: f64) -> String {
    format!("{} м ({} ед.)", format!("{:.2}", units / UNITS_PER_M).replace('.', ","), units.round())
}

/// Puts the new entity `id` in and cuts its opening, both in one undo step. `Ok(None)`: the model is in no
/// wall, nothing done. `Err`: it is in one but cannot have a hole there; nothing done either.
pub fn cut_with(world: &mut World, id: u64, e: &Ent) -> Result<Option<serde_json::Value>, String> {
    let Some((pts, door)) = ent_corners(world, e) else { return Ok(None) };
    let plan = {
        let (b, ed) = (world.resource::<Brushes>(), world.resource::<Editor>());
        let Some(cut) = find(b, ed, &pts, door)? else { return Ok(None) };
        (cut.plan(b, ed)?, cut)
    };
    let (plan, cut) = plan;
    let mut e = e.clone();
    if door {
        hinge(&mut e);
    }
    apply(world, plan, vec![(id, Some(e))], "Модель с проёмом")?;
    let s = cut.size();
    Ok(Some(serde_json::json!({"brush": cut.brush, "lo": cut.lo, "hi": cut.hi, "size": s, "normal": cut.frame.n})))
}

/// A door leaf put into its doorway opens on use in the game, the way «Строить» hangs its doors.
fn hinge(e: &mut Ent) {
    if e.class().eq_ignore_ascii_case("prop_door_rotating") {
        return;
    }
    // a door reads its size from modelscale: a static prop's own size is in uniformscale
    let was_static = e.class().eq_ignore_ascii_case("prop_static");
    e.set("classname", "prop_door_rotating".to_string());
    if let Some(s) = e.get("uniformscale").map(|s| s.to_string()).filter(|_| was_static) {
        e.set("modelscale", s);
    }
    for (k, v) in crate::build::leaf::DOOR_KEYS {
        if e.get(k).is_none() {
            e.set(k, v.to_string());
        }
    }
}

/// A hole left behind by a model taken away or carried out of its wall, offered to be filled in.
#[derive(Clone, Debug)]
pub struct Offer {
    pub brush: u64,
    pub hole: usize,
    pub text: String,
}

fn offer_cell() -> &'static std::sync::Mutex<Option<Offer>> {
    static C: std::sync::Mutex<Option<Offer>> = std::sync::Mutex::new(None);
    &C
}

/// Set when another map (tab) replaces the open one: its undo list is not a step just done here.
static NEW_MAP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Another map took the place of the open one: the offer named a block of the old map, and the new map's last
/// step was followed when it was made.
pub fn map_replaced() {
    if let Ok(mut o) = offer_cell().lock() {
        *o = None;
    }
    NEW_MAP.store(true, std::sync::atomic::Ordering::Relaxed);
}

const OWN: [&str; 2] = ["Модель с проёмом", "Проём под модель"];

/// After each new step: a model that owned a hole and moved within its wall takes the hole along in the
/// same step; one taken out of the wall or deleted leaves it, with an offer to fill it in. Waits while a
/// mouse button is held, so a drag is followed once, when it ends.
pub fn follow(world: &mut World, mut seen: Local<Option<(u64, usize)>>) {
    if world.get_resource::<ButtonInput<MouseButton>>().is_some_and(|b| b.pressed(MouseButton::Left)) {
        return;
    }
    let (branch, depth, last) = {
        let h = world.resource::<crate::editor::History>();
        (h.branch, h.undo.len(), h.undo.last().map(|g| (g.label.clone(), g.changes.clone())))
    };
    let before = seen.replace((branch, depth));
    if NEW_MAP.swap(false, std::sync::atomic::Ordering::Relaxed) {
        return;
    }
    if before == Some((branch, depth)) {
        return;
    }
    // a step done, undone or redone: whatever was offered may point at a hole that is no longer there
    if let Ok(mut o) = offer_cell().lock() {
        *o = None;
    }
    // undo and redo bring back steps already followed when they were made
    if before.is_none_or(|(b, _)| b == branch) {
        return;
    }
    let Some((label, changes)) = last else { return };
    // working together, a step may be someone else's, already with its blocks: cutting here again would part
    // the copies of the map
    if OWN.contains(&label.as_str()) || crate::collab::client::active(world) {
        return;
    }
    // every hole is matched to its model before any block changes: a door may be moved into the place another
    // one is leaving, so each wall is cut once with all its holes in their new places
    let mut walls: Vec<WallMoves> = Vec::new();
    // an offer to fill a hole is found again once the walls are cut: the cut gives them new blocks
    let mut offer: Option<([V3; 8], bool, String)> = None;
    {
        let w: &World = world;
        let (b, ed) = (w.resource::<Brushes>(), w.resource::<Editor>());
        let moving: Vec<u64> = changes.iter().map(|c| c.id).collect();
        for c in changes {
            let Some(before) = c.before.as_ref() else { continue };
            let Some((old, door)) = ent_corners(w, before) else { continue };
            let Some((brush, k)) = owned(b, ed, &old, door) else { continue };
            let Some(wall) = cutout::wall_of(b, ed, brush) else { continue };
            // another model left standing in the same hole keeps it: the one that went needs its own
            let shared = held_by_other(w, &wall, k, &moving);
            let name = if door { "двери" } else { "модели" };
            let after = c.after.as_ref().and_then(|e| ent_corners(w, e));
            let Some((new, _)) = after else {
                if !shared {
                    offer = Some((old, door, format!("Проём от удалённой {name} остался в стене. Заделать его?")));
                }
                continue;
            };
            if old.iter().zip(new.iter()).all(|(a, b)| (0..3).all(|i| (a[i] - b[i]).abs() < 0.01)) {
                continue;
            }
            let (w0, w1) = span(new.iter().map(|p| dot(wall.frame.n, *p)));
            let stays = if !pushed(w0, w1, wall.frame.front, wall.frame.back) {
                Some(format!("{} вынесена из стены, проём остался. Заделать его?", if door { "Дверь" } else { "Модель" }))
            } else if !square(&wall.frame, &new) {
                Some(format!("Проём остался на месте: {}. Или заделать его?", SLANT.to_lowercase()))
            } else {
                None
            };
            let to = hole_for(&wall.frame, &new, door, wall.bottom);
            let stays = stays.or_else(|| (!door && to.0[1] < wall.bottom + cutout::MIN_SIZE - 0.5).then(|| format!("Проём остался на месте: {}. Или заделать его?", LOW.to_lowercase())));
            if let Some(text) = stays {
                if !shared {
                    offer = Some((old, door, text));
                }
                continue;
            }
            let from = (!shared).then(|| hole_for(&wall.frame, &old, door, wall.bottom));
            match walls.iter_mut().find(|m| m.ids.contains(&brush)) {
                Some(m) => m.moves.push((from, to)),
                None => walls.push(WallMoves { ids: wall.ids.clone(), brush, moves: vec![(from, to)] }),
            }
        }
    }
    for m in walls {
        let plan = {
            let (b, ed) = (world.resource::<Brushes>(), world.resource::<Editor>());
            cutout::wall_of(b, ed, m.brush).ok_or_else(|| "стены больше нет".to_string()).and_then(|w| {
                let mut moved: Vec<(Option<usize>, Vec<V2>)> = Vec::new();
                for (from, (a, z)) in &m.moves {
                    let k = match from {
                        Some(from) => match w.holes.iter().position(|h| is_rect(h, from.0, from.1)) {
                            Some(k) => Some(k),
                            None => continue,
                        },
                        None => None,
                    };
                    // two models standing in one hole: neither can say where it goes
                    if k.is_some() && moved.iter().any(|(j, _)| *j == k) {
                        return Err("в нём стояли две модели".to_string());
                    }
                    moved.push((k, vec![*a, [z[0], a[1]], *z, [a[0], z[1]]]));
                }
                if moved.is_empty() {
                    return Ok(None);
                }
                cutout::plan_replace_all(b, ed, m.brush, moved, "Проём за моделью").map(Some)
            })
        };
        let plan = match plan {
            Ok(None) => continue,
            Ok(Some(p)) => Ok(p),
            Err(why) => Err(why),
        };
        let fresh = m.moves.iter().all(|(from, _)| from.is_none());
        match plan.and_then(|p| apply(world, p, Vec::new(), "Проём за моделью")) {
            Ok(_) => {
                join_last_two(world);
                let h = world.resource::<crate::editor::History>();
                *seen = Some((h.branch, h.undo.len()));
            }
            Err(why) if fresh => crate::ui::toast(world, &format!("Под сдвинутой моделью проём не прорезан: {why}")),
            Err(why) => crate::ui::toast(world, &format!("Проём остался на старом месте: {why}")),
        }
    }
    if let Some((old, door, text)) = offer {
        let (b, ed) = (world.resource::<Brushes>(), world.resource::<Editor>());
        if let Some((brush, hole)) = owned(b, ed, &old, door) {
            set_offer(Offer { brush, hole, text });
        }
    }
}

/// Whether a model other than those in `moving` stands in hole `k` of `wall` as its own.
fn held_by_other(w: &World, wall: &cutout::CutWall, k: usize, moving: &[u64]) -> bool {
    let Some(hole) = wall.holes.get(k) else { return false };
    w.resource::<Editor>().doc.points().any(|(id, e)| {
        if moving.contains(&id) {
            return false;
        }
        let Some((pts, door)) = ent_corners(w, e) else { return false };
        let (w0, w1) = span(pts.iter().map(|p| dot(wall.frame.n, *p)));
        if !pushed(w0, w1, wall.frame.front, wall.frame.back) {
            return false;
        }
        let (a, c) = hole_for(&wall.frame, &pts, door, wall.bottom);
        is_rect(hole, a, c)
    })
}

/// The holes of one wall that follow their models: where each was (none: the model left a hole another one
/// keeps, and gets a new one) and where it goes, (lo, hi) on the wall.
struct WallMoves {
    ids: Vec<u64>,
    brush: u64,
    moves: Vec<(Option<(V2, V2)>, (V2, V2))>,
}

fn set_offer(o: Offer) {
    if let Ok(mut c) = offer_cell().lock() {
        *c = Some(o);
    }
}

/// The hole that followed its model is part of the model's own step: one undo takes back both.
fn join_last_two(world: &mut World) {
    let mut h = world.resource_mut::<crate::editor::History>();
    if h.undo.len() < 2 {
        return;
    }
    let g2 = h.undo.pop().unwrap();
    let g1 = h.undo.last_mut().unwrap();
    g1.changes.extend(g2.changes);
    g1.solids.extend(g2.solids);
    g1.heads.extend(g2.heads);
    g1.world.extend(g2.world);
    g1.forget.extend(g2.forget);
    g1.shells.extend(g2.shells);
}

/// The offer to fill a hole a model left, over the bottom of the view.
fn offer_ui(ctx: &egui::Context, actions: &mut crate::actions::Actions) {
    use crate::ui::theme;
    let Some(o) = offer_cell().lock().ok().and_then(|c| c.clone()) else { return };
    let view = theme::work_rect();
    let mut close = false;
    egui::Area::new(egui::Id::new("modelcut_offer")).order(egui::Order::Foreground).anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -64.0)).constrain_to(view).show(ctx, |ui| {
        egui::Frame::new().fill(theme::PANEL).stroke(egui::Stroke::new(1.0, theme::LINE)).corner_radius(theme::RADIUS).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
            ui.set_max_width(360.0);
            ui.label(&o.text);
            ui.horizontal(|ui| {
                let yes = ui.button("Заделать");
                theme::mark(ui.ctx(), "modelcut:fill", yes.rect);
                let no = ui.button("Оставить");
                theme::mark(ui.ctx(), "modelcut:keep", no.rect);
                if yes.clicked() {
                    actions.push(crate::actions::Action::Brush(crate::brushes::BrushReq { op: "cut_fill".into(), brush: Some(o.brush), side: Some(o.hole), ..Default::default() }));
                    close = true;
                }
                close |= no.clicked();
            });
        });
    });
    if actions.ui_report.is_object() {
        actions.ui_report["model_cut_offer"] = serde_json::json!({"text": o.text, "brush": o.brush, "hole": o.hole});
    }
    if close {
        if let Ok(mut c) = offer_cell().lock() {
            *c = None;
        }
    }
}

/// The card of «Под модель».
pub fn options(ui: &mut egui::Ui, u: &mut crate::ui::UiState) {
    crate::ui::cutpick::bar(ui, u, crate::build::Kind::Edit);
    ui.label(crate::cmds::fill("{mouse:left} по двери, окну или другой модели в стене или вплотную к ней — она встанет в стену, и под ней прорежется проём точно по её размеру. У двери остаётся зазор, чтобы она открывалась, и проём идёт до пола."));
    ui.add_space(4.0);
    ui.label(egui::RichText::new("Модель из каталога, поставленная прямо в стену, получает проём сразу. Shift при установке — без проёма. Выключить совсем — «Прорезать стену под дверь и окно» в настройках.").color(crate::ui::theme::TEXT_DIM));
    if let Some(l) = &u.model_cut_last {
        ui.add_space(4.0);
        ui.colored_label(crate::ui::theme::WARN, l);
    }
}

/// «Под модель»: the model under the pointer gets its opening, or the reason it cannot.
pub fn click(world: &mut World) {
    if crate::collab::client::viewer(world) {
        crate::collab::client::viewer_refusal(world);
        return;
    }
    let ids = world.resource::<crate::ui::UiState>().overlay.hover.clone();
    let id = ids.into_iter().find(|i| world.resource::<Editor>().doc.get(*i).is_some_and(|e| model_of(e).is_some()));
    let said = match id {
        None => Some(crate::cmds::fill("{mouse:left} по модели в стене или вплотную к ней")),
        Some(id) => match cut_existing(world, id) {
            Ok(_) => None,
            Err(why) => Some(why),
        },
    };
    world.resource_mut::<crate::ui::UiState>().model_cut_last = said;
}

/// The opening under a model already on the map, as its own step.
pub fn cut_existing(world: &mut World, id: u64) -> Result<serde_json::Value, String> {
    let e = world.resource::<Editor>().doc.get(id).cloned().ok_or("Такой вещи нет")?;
    let (pts, door) = ent_corners(world, &e).ok_or("Это не модель, или она ещё не загрузилась")?;
    let (plan, cut, shift) = {
        let (b, ed) = (world.resource::<Brushes>(), world.resource::<Editor>());
        if owned(b, ed, &pts, door).is_some() {
            return Err("Под этой моделью проём уже есть".into());
        }
        let (cut, shift) = match find(b, ed, &pts, door) {
            Ok(Some(c)) => (c, None),
            Err(why) if why != TOUCH => return Err(why),
            first => {
                // standing against the wall's face rather than in it: the model goes into the wall first
                let Some(d) = into_wall(b, ed, &pts, door) else {
                    return Err(first.err().unwrap_or_else(|| "Модель не стоит в стене — вдвиньте её в стену".into()));
                };
                let moved = pts.map(|p| [p[0] + d[0], p[1] + d[1], p[2] + d[2]]);
                (find(b, ed, &moved, door)?.ok_or("Модель не стоит в стене — вдвиньте её в стену")?, Some(d))
            }
        };
        (cut.plan(b, ed)?, cut, shift)
    };
    let mut moved = e.clone();
    if let Some(d) = shift {
        let o = moved.vec3("origin").unwrap_or([0.0; 3]);
        moved.set("origin", crate::doc::fmt_vec3([o[0] + d[0] as f32, o[1] + d[1] as f32, o[2] + d[2] as f32]));
    }
    if door {
        hinge(&mut moved);
    }
    let ents = if moved == e { Vec::new() } else { vec![(id, Some(moved))] };
    apply(world, plan, ents, "Проём под модель")?;
    world.resource_mut::<crate::editor::Selection>().ids = [id].into_iter().collect();
    Ok(serde_json::json!({"brush": cut.brush, "lo": cut.lo, "hi": cut.hi, "size": cut.size()}))
}

/// What the port tells about a model: the hole its box needs and the hole of its wall it owns, if any.
pub fn report(world: &mut World, id: u64) -> Result<serde_json::Value, String> {
    let e = world.resource::<Editor>().doc.get(id).cloned().ok_or("no such entity")?;
    let (pts, door) = ent_corners(world, &e).ok_or("not a model, or not loaded yet")?;
    let (b, ed) = (world.resource::<Brushes>(), world.resource::<Editor>());
    let need = find(b, ed, &pts, door);
    let own = owned(b, ed, &pts, door);
    let hole = own.and_then(|(brush, k)| cutout::wall_of(b, ed, brush).map(|w| (brush, k, cutout::bbox2(&w.holes[k]), w.frame.n, w.ids)));
    Ok(serde_json::json!({
        "door": door,
        "corners": pts,
        "need": need.as_ref().ok().and_then(|c| c.as_ref()).map(|c| serde_json::json!({"brush": c.brush, "lo": c.lo, "hi": c.hi, "normal": c.frame.n})),
        "why": need.err(),
        "owned": hole.map(|(brush, k, (lo, hi), n, ids)| serde_json::json!({"brush": brush, "hole": k, "lo": lo, "hi": hi, "normal": n, "wall": ids})),
    }))
}

/// Writes a planned cut with entity changes in the same step.
fn apply(world: &mut World, plan: Plan, ents: Vec<(u64, Option<Ent>)>, label: &str) -> Result<Vec<u64>, String> {
    let (changes, mut keep) = {
        let mut ed = world.resource_mut::<Editor>();
        let mut changes: Vec<crate::brushes::SolidChange> = plan.remove.iter().map(|(id, o)| (*id, None, o.clone())).collect();
        let mut made = plan.keep.clone();
        for (t, o) in &plan.add {
            let nid = ed.doc.alloc_id();
            changes.push((nid, Some(crate::reshape::with_new_ids(t, nid, || ed.doc.alloc_id())), o.clone()));
            made.push(nid);
        }
        (changes, made)
    };
    keep.sort_unstable();
    let (made, _) = crate::brushes::apply_hand_edit_ents(world, label, changes, &keep, ents)?;
    Ok(made)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wall() -> Frame {
        // a wall along x, 16 thick, its front face toward -y
        Frame { n: [0.0, -1.0, 0.0], t: [1.0, 0.0, 0.0], d: [0.0, -1.0, 0.0], front: 8.0, back: -8.0 }
    }

    fn boxed(lo: V3, hi: V3) -> [V3; 8] {
        std::array::from_fn(|i| [if i & 1 == 0 { lo[0] } else { hi[0] }, if i & 2 == 0 { lo[1] } else { hi[1] }, if i & 4 == 0 { lo[2] } else { hi[2] }])
    }

    #[test]
    fn a_door_on_the_floor_gets_room_round_it_and_no_sill() {
        let (a, c) = hole_for(&wall(), &boxed([-26.0, -4.0, 1.0], [26.0, 4.0, 108.0]), true, 0.0);
        assert_eq!((a, c), ([-28.0, 0.0], [28.0, 110.0]));
    }

    #[test]
    fn a_window_keeps_its_own_outline_and_its_sill() {
        let (a, c) = hole_for(&wall(), &boxed([-20.5, -4.0, 40.0], [20.5, 4.0, 88.2]), false, 0.0);
        assert_eq!((a, c), ([-22.0, 39.0], [22.0, 90.0]));
    }

    #[test]
    fn doors_and_windows_by_their_file_name() {
        assert!(opens("prop_dynamic", "models/props_c17/door01_left.mdl"));
        assert!(opens("prop_static", "models/props/de_dust/du_window_6x8_shutters.mdl"));
        assert!(opens("prop_static", "models/props_c17/door_frame01.mdl"));
        assert!(!is_door("prop_static", "models/props_c17/door_frame01.mdl"));
        assert!(!opens("prop_static", "models/props/outdoor_lamp.mdl"));
        assert!(!opens("prop_physics", "models/props_junk/wood_crate001a.mdl"));
    }

    #[test]
    fn only_a_door_goes_down_to_the_floor() {
        let low = boxed([-20.0, -4.0, 3.0], [20.0, 4.0, 50.0]);
        assert_eq!(hole_for(&wall(), &low, false, 0.0).0, [-21.0, 2.0]);
        assert_eq!(hole_for(&wall(), &low, true, 0.0).0, [-22.0, 0.0]);
    }

    #[test]
    fn a_hole_of_another_shape_with_the_same_box_is_not_the_models() {
        let (a, c) = ([-22.0, 0.0], [22.0, 110.0]);
        assert!(is_rect(&[a, [c[0], a[1]], c, [a[0], c[1]]], a, c));
        // read back with a point halfway up a side, and a unit off as rounding leaves it
        assert!(is_rect(&[[-21.5, 0.0], [22.0, 0.0], [22.0, 55.0], [22.0, 110.0], [-22.0, 110.0], [-22.0, 0.5]], a, c));
        let oval: Vec<V2> = (0..16).map(|i| {
            let t = i as f64 / 16.0 * std::f64::consts::TAU;
            [22.0 * t.cos(), 55.0 + 55.0 * t.sin()]
        }).collect();
        assert!(!is_rect(&oval, a, c));
        let arch = [a, [c[0], a[1]], [c[0], 88.0], [11.0, 107.0], [0.0, 110.0], [-11.0, 107.0], [a[0], 88.0]];
        assert!(!is_rect(&arch, a, c));
    }

    #[test]
    fn doors_are_known_by_class_or_name() {
        assert!(is_door("prop_door_rotating", "models/props_c17/door01_left.mdl"));
        assert!(is_door("prop_dynamic", "models/props_c17/door02_double.mdl"));
        assert!(!is_door("prop_static", "models/props_c17/door01_frame.mdl"));
        assert!(!is_door("prop_static", "models/props_c17/window001a.mdl"));
    }
}
