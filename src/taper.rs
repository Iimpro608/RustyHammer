//! «Сузить кверху»: the top of each chosen block drawn in by an inset on every side, its sides leaning to
//! meet it, its bottom where it was. A plinth with a batter, a frustum, a trapezoid in section. The sides
//! keep their texture axes; only their planes change, so the block keeps its sides one to one.
//!
//! Each side keeps the edge it has on the face that stays and takes the edge it has on the moving face,
//! moved in square to the side. On any convex outline that is the outline's inset, as «Накрыть сверху»
//! grows one; its «Скос по краям» gives a slab this same shape.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::brush;
use crate::brushedit;
use crate::build::geom::{V2, V3, dot2, len2, sub2, unit2};
use crate::editor::Editor;

/// A face this near level is a top or a bottom.
const LEVEL: f64 = 0.9995;
/// A side whose square points this near the block's length is an end, drawn in by «по длине».
const END: f64 = 0.7071;
/// A point this near a height lies on it.
const ON: f64 = 0.01;

/// How the blocks are drawn in; kept in the settings between uses.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Opts {
    /// Inset on every side, units; below zero the top grows instead.
    pub inset: f64,
    /// Separate insets along the block's length and across it.
    pub split: bool,
    pub along: f64,
    pub across: f64,
    /// The bottom is drawn in, the top stays.
    pub down: bool,
}

impl Default for Opts {
    fn default() -> Self {
        Opts { inset: 16.0, split: false, along: 16.0, across: 16.0, down: false }
    }
}

impl Opts {
    pub fn clamped(mut self) -> Opts {
        let c = |v: f64| if v.is_finite() { v.clamp(-512.0, 512.0) } else { 16.0 };
        self.inset = c(self.inset);
        self.along = c(self.along);
        self.across = c(self.across);
        self
    }

    /// The insets along the length and across it.
    fn insets(&self) -> (f64, f64) {
        if self.split { (self.along, self.across) } else { (self.inset, self.inset) }
    }
}

fn sub3(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross3(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

fn dot3(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn far_from(a: V3, pts: &[V3]) -> V3 {
    *pts.iter().max_by(|p, q| dot3(sub3(**p, a), sub3(**p, a)).total_cmp(&dot3(sub3(**q, a), sub3(**q, a)))).unwrap_or(&a)
}

/// The block `text` drawn in by `o`, or why it cannot be.
pub fn tapered(text: &str, o: &Opts) -> Result<String, &'static str> {
    if brushedit::has_disp(text) {
        return Err("это земля с рельефом");
    }
    let s = brushedit::parse(text).ok_or("блок не читается")?;
    let (faces, _) = brush::solid_faces(&s);
    let tops: Vec<_> = faces.iter().filter(|f| f.normal[2] > LEVEL).collect();
    let bottoms: Vec<_> = faces.iter().filter(|f| f.normal[2] < -LEVEL).collect();
    let ([top], [bottom]) = (tops.as_slice(), bottoms.as_slice()) else {
        return Err("у блока нет ровного верха и низа");
    };
    let (z1, z0) = (top.verts[0][2], bottom.verts[0][2]);
    let (moving, zm, zf) = if o.down { (bottom, z0, z1) } else { (top, z1, z0) };
    // the length runs along the moving face's longest edge
    let n = moving.verts.len();
    let axis = (0..n)
        .map(|i| sub2([moving.verts[(i + 1) % n][0], moving.verts[(i + 1) % n][1]], [moving.verts[i][0], moving.verts[i][1]]))
        .max_by(|a, b| len2(*a).total_cmp(&len2(*b)))
        .map(unit2)
        .ok_or("у блока нет ровного верха и низа")?;
    let (along, across) = o.insets();
    let mut out = text.to_string();
    for f in &faces {
        if f.side_index == top.side_index || f.side_index == bottom.side_index {
            continue;
        }
        if f.verts.iter().any(|v| (v[2] - z0).abs() > ON && (v[2] - z1).abs() > ON) {
            return Err("бока блока не идут прямо от низа до верха");
        }
        let fixed: Vec<V3> = f.verts.iter().copied().filter(|v| (v[2] - zf).abs() <= ON).collect();
        let held: Vec<V3> = f.verts.iter().copied().filter(|v| (v[2] - zm).abs() <= ON).collect();
        if fixed.len() < 2 || held.is_empty() {
            return Err("бока блока не идут прямо от низа до верха");
        }
        let nh: V2 = unit2([f.normal[0], f.normal[1]]);
        let d = if dot2(nh, axis).abs() > END { along } else { across };
        let a = fixed[0];
        let b = far_from(a, &fixed);
        let c = far_from(a, &held);
        let c = [c[0] - nh[0] * d, c[1] - nh[1] * d, c[2]];
        // Source reads a side's outward normal as (p2 - p0) x (p1 - p0)
        let m = cross3(sub3(c, a), sub3(b, a));
        if dot3(m, m) < 1e-9 {
            return Err("бока блока не идут прямо от низа до верха");
        }
        // the plane holds the fixed edge, so whatever its lean its normal looks the side's way in plan; the old
        // normal cannot tell, as a side leaning in can become one leaning out
        let (b, c) = if m[0] * nh[0] + m[1] * nh[1] > 0.0 { (b, c) } else { (c, b) };
        let num = crate::reshape::num;
        let plane = [a, b, c].iter().map(|p| format!("({} {} {})", num(p[0]), num(p[1]), num(p[2]))).collect::<Vec<_>>().join(" ");
        out = brushedit::set_side(&out, f.side_index, &[("plane", plane)]);
    }
    let s = brushedit::parse(&out).ok_or("блок не читается")?;
    let (after, _) = brush::solid_faces(&s);
    let face = after.iter().find(|f| f.side_index == moving.side_index);
    let area = face.map_or(0.0, |f| {
        let p: Vec<V2> = f.verts.iter().map(|v| [v[0], v[1]]).collect();
        (0..p.len()).map(|i| crate::build::geom::cross2(p[i], p[(i + 1) % p.len()])).sum::<f64>().abs() / 2.0
    });
    if area < 1.0 {
        return Err(if o.down { "отступ больше, чем позволяет низ блока" } else { "отступ больше, чем позволяет верх блока" });
    }
    if let Some(e) = crate::freecut::fault(&out) {
        return Err(e);
    }
    Ok(out)
}

// ------------------------------------------------------------------------------------------ the map

/// What the chosen blocks would give, worked out on the map as it is.
#[derive(Clone, Debug, Default)]
pub struct Plan {
    pub made: Vec<(u64, String)>,
    pub lines: Vec<(V3, V3)>,
    pub skipped: Vec<(u64, String)>,
}

pub fn plan(world: &World, o: &Opts) -> Result<Plan, String> {
    let ed = world.get_resource::<Editor>().ok_or("Карта не открыта")?;
    let ids: Vec<u64> = world.resource::<crate::brushes::BrushSel>().ids.iter().copied().collect();
    if ids.is_empty() {
        return Err("Выберите блоки, которые надо сузить".into());
    }
    let mut pl = Plan::default();
    for id in ids {
        let Some(t) = ed.doc.solid(id) else { continue };
        match tapered(t, o) {
            Ok(n) => {
                let cs = crate::reshape::corners(&n);
                pl.lines.extend(crate::reshape::edges(&n).into_iter().map(|(a, b)| (cs[a], cs[b])));
                pl.made.push((id, n));
            }
            Err(e) => pl.skipped.push((id, e.to_string())),
        }
    }
    if pl.made.is_empty() {
        return Err(match pl.skipped.first() {
            Some((_, e)) => format!("Сузить не вышло: {e}"),
            None => "Выберите блоки, которые надо сузить".into(),
        });
    }
    Ok(pl)
}

pub fn words(p: &Plan) -> String {
    let mut s = format!("Изменится {}", crate::names::count(p.made.len(), "блок", "блока", "блоков"));
    if let Some((_, why)) = p.skipped.first() {
        s.push_str(&format!(". Пропущу {}: {why}", crate::names::count(p.skipped.len(), "блок", "блока", "блоков")));
    }
    s
}

// ------------------------------------------------------------------------------------------ requests

#[derive(Deserialize, Debug, Clone)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum TaperReq {
    /// Opens the window.
    Open,
    /// What the selection would give with these settings (the saved ones where left out).
    Check {
        #[serde(default)]
        opts: Option<Opts>,
    },
    Make {
        #[serde(default)]
        opts: Option<Opts>,
    },
}

/// The brush card and the command search ask for the window here: they have no hold of its state.
static ASK: AtomicBool = AtomicBool::new(false);

pub fn ask() {
    ASK.store(true, Ordering::Relaxed);
}

#[derive(Clone, Debug, Default)]
pub struct Form {
    pub opts: Opts,
    pub check: Option<Result<String, String>>,
}

pub static FORM: Mutex<Option<Form>> = Mutex::new(None);
static LINES: Mutex<Vec<(V3, V3)>> = Mutex::new(Vec::new());

fn form<R>(f: impl FnOnce(&mut Option<Form>) -> R) -> R {
    f(&mut FORM.lock().unwrap_or_else(|e| e.into_inner()))
}

fn saved(world: &World) -> Opts {
    world.get_resource::<crate::settings::Settings>().map(|s| s.taper.clone()).unwrap_or_default()
}

fn report(p: &Plan) -> Value {
    json!({"ok": true, "blocks": p.made.iter().map(|m| m.0).collect::<Vec<_>>(), "skipped": p.skipped.iter().map(|(id, w)| json!({"id": id, "why": w})).collect::<Vec<_>>(), "text": words(p)})
}

pub fn action(world: &mut World, r: TaperReq) -> crate::actions::ActionResult {
    match r {
        TaperReq::Open => {
            ask();
            Ok(json!({"ok": true}))
        }
        TaperReq::Check { opts } => {
            let o = opts.unwrap_or_else(|| saved(world)).clamped();
            Ok(match plan(world, &o) {
                Ok(p) => report(&p),
                Err(e) => json!({"ok": false, "why": e}),
            })
        }
        TaperReq::Make { opts } => {
            let o = opts.unwrap_or_else(|| saved(world)).clamped();
            make(world, o)
        }
    }
}

fn make(world: &mut World, o: Opts) -> crate::actions::ActionResult {
    let p = plan(world, &o)?;
    let solids: Vec<(u64, Option<String>, crate::doc::SolidOwner)> = {
        let ed = world.resource::<Editor>();
        p.made.iter().filter_map(|(id, t)| ed.doc.solid_owner(*id).map(|ow| (*id, Some(t.clone()), ow.clone()))).collect()
    };
    let label = if o.down { "Сузить книзу" } else { "Сузить кверху" };
    crate::editor::apply_mixed(world, label, Vec::new(), solids)?;
    form(|f| *f = None);
    if let Some(mut s) = world.get_resource_mut::<crate::settings::Settings>() {
        if s.taper != o {
            s.taper = o.clone();
        }
    }
    let mut said = format!("Сужено: {}", crate::names::count(p.made.len(), "блок", "блока", "блоков"));
    if let Some((_, why)) = p.skipped.first() {
        said.push_str(&format!(". Пропущено {}: {why}", crate::names::count(p.skipped.len(), "блок", "блока", "блоков")));
    }
    world.resource_mut::<crate::actions::Actions>().last_ui = Some(said.clone());
    crate::wlog!("сужено: {} блоков", p.made.len());
    Ok(json!({"brushes": p.made.iter().map(|m| m.0).collect::<Vec<_>>(), "skipped": p.skipped.len(), "text": said}))
}

// ------------------------------------------------------------------------------------------ the window's work

/// Opens the window on request and keeps its outline in step with the selection and its settings.
fn refresh(world: &mut World, mut frame: Local<u64>) {
    *frame += 1;
    if ASK.swap(false, Ordering::Relaxed) {
        let opts = saved(world);
        form(|f| *f = Some(Form { opts, ..Default::default() }));
    }
    let Some(f) = form(|f| f.clone()) else {
        let mut l = LINES.lock().unwrap_or_else(|e| e.into_inner());
        if !l.is_empty() {
            l.clear();
        }
        return;
    };
    if *frame % 6 != 0 && f.check.is_some() {
        return;
    }
    let check = match plan(world, &f.opts.clone().clamped()) {
        Ok(p) => {
            *LINES.lock().unwrap_or_else(|e| e.into_inner()) = p.lines.clone();
            Ok(words(&p))
        }
        Err(e) => {
            LINES.lock().unwrap_or_else(|e| e.into_inner()).clear();
            Err(e)
        }
    };
    form(|g| {
        if let Some(g) = g.as_mut() {
            g.check = Some(check);
        }
    });
}

fn draw(mut g: Gizmos) {
    let l = LINES.lock().unwrap_or_else(|e| e.into_inner());
    if l.is_empty() {
        return;
    }
    let c = Color::srgb(1.0, 0.82, 0.2);
    let v = |p: V3| Vec3::from_array(crate::scene::to_bevy([p[0], p[1], p[2]]));
    for (a, b) in l.iter() {
        g.line(v(*a), v(*b), c);
    }
}

pub fn add(app: &mut App) {
    app.add_systems(Update, (refresh.after(crate::actions::run_actions), draw));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn boxed(lo: V3, hi: V3) -> String {
        let mut n = 0;
        brushedit::box_solid(lo, hi, "BRICK/BRICKWALL001A", || {
            n += 1;
            n
        })
    }

    fn opts(inset: f64) -> Opts {
        Opts { inset, ..Default::default() }
    }

    fn level(text: &str, up: bool) -> Vec<V2> {
        let s = brushedit::parse(text).unwrap();
        let (faces, _) = brush::solid_faces(&s);
        let f = faces.iter().find(|f| if up { f.normal[2] > LEVEL } else { f.normal[2] < -LEVEL }).unwrap();
        let r = |x: f64| (x * 1000.0).round() / 1000.0;
        let mut p: Vec<V2> = f.verts.iter().map(|v| [r(v[0]), r(v[1])]).collect();
        p.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
        p
    }

    fn turn(text: &str, deg: f64) -> String {
        let (s, c) = deg.to_radians().sin_cos();
        let pts: Vec<V3> = crate::reshape::corners(text).into_iter().map(|p| [p[0] * c - p[1] * s, p[0] * s + p[1] * c, p[2]]).collect();
        let mut n = 100;
        crate::reshape::solid_from_points(&pts, "BRICK/BRICKWALL001A", || {
            n += 1;
            n
        })
        .unwrap()
    }

    #[test]
    fn box_top_is_drawn_in_and_bottom_stays() {
        let b = boxed([0.0, 0.0, 0.0], [128.0, 64.0, 64.0]);
        let t = tapered(&b, &opts(16.0)).unwrap();
        assert_eq!(level(&t, true), vec![[16.0, 16.0], [16.0, 48.0], [112.0, 16.0], [112.0, 48.0]]);
        assert_eq!(level(&t, false), level(&b, false));
        assert_eq!(brushedit::side_kvs(&t).len(), 6);
        // the sides keep their texture
        for (x, y) in brushedit::side_kvs(&b).iter().zip(brushedit::side_kvs(&t)) {
            let get = |kv: &[(String, String)], k: &str| kv.iter().find(|p| p.0 == k).map(|p| p.1.clone());
            assert_eq!(get(x, "uaxis"), get(&y, "uaxis"));
            assert_eq!(get(x, "vaxis"), get(&y, "vaxis"));
            assert_eq!(get(x, "material"), get(&y, "material"));
        }
    }

    #[test]
    fn length_and_width_apart_and_downward() {
        let b = boxed([0.0, 0.0, 0.0], [128.0, 64.0, 64.0]);
        let o = Opts { split: true, along: 32.0, across: 8.0, ..Default::default() };
        assert_eq!(level(&tapered(&b, &o).unwrap(), true), vec![[32.0, 8.0], [32.0, 56.0], [96.0, 8.0], [96.0, 56.0]]);
        let o = Opts { down: true, ..opts(16.0) };
        let t = tapered(&b, &o).unwrap();
        assert_eq!(level(&t, false), vec![[16.0, 16.0], [16.0, 48.0], [112.0, 16.0], [112.0, 48.0]]);
        assert_eq!(level(&t, true), level(&b, true));
    }

    #[test]
    fn below_zero_grows_the_top() {
        let b = boxed([0.0, 0.0, 0.0], [64.0, 64.0, 64.0]);
        let t = tapered(&b, &opts(-8.0)).unwrap();
        assert_eq!(level(&t, true), vec![[-8.0, -8.0], [-8.0, 72.0], [72.0, -8.0], [72.0, 72.0]]);
    }

    #[test]
    fn a_frustum_grown_past_its_bottom_turns_out() {
        // 64×64 below, 32×32 on top, 16 high: grown by 48 the top is 128×128 and the sides lean out
        let b = boxed([0.0, 0.0, 0.0], [64.0, 64.0, 16.0]);
        let f = tapered(&b, &opts(16.0)).unwrap();
        assert_eq!(level(&f, true), vec![[16.0, 16.0], [16.0, 48.0], [48.0, 16.0], [48.0, 48.0]]);
        let t = tapered(&f, &opts(-48.0)).unwrap();
        assert_eq!(level(&t, true), vec![[-32.0, -32.0], [-32.0, 96.0], [96.0, -32.0], [96.0, 96.0]]);
        assert_eq!(level(&t, false), vec![[0.0, 0.0], [0.0, 64.0], [64.0, 0.0], [64.0, 64.0]]);
        // and back by 48 it is the frustum again
        let back = tapered(&t, &opts(48.0)).unwrap();
        assert_eq!(level(&back, true), level(&f, true));
    }

    #[test]
    fn too_much_is_refused() {
        let b = boxed([0.0, 0.0, 0.0], [64.0, 64.0, 64.0]);
        assert!(tapered(&b, &opts(32.0)).is_err());
        assert!(tapered(&b, &opts(40.0)).is_err());
        assert!(tapered(&b, &opts(31.0)).is_ok());
    }

    #[test]
    fn turned_block_is_drawn_in_square_to_its_sides() {
        let b = turn(&boxed([-64.0, -32.0, 0.0], [64.0, 32.0, 64.0]), 30.0);
        let t = tapered(&b, &opts(16.0)).unwrap();
        let (s, c) = 30f64.to_radians().sin_cos();
        let want = |x: f64, y: f64| [x * c - y * s, x * s + y * c];
        let got = level(&t, true);
        for p in [want(-48.0, -16.0), want(48.0, -16.0), want(48.0, 16.0), want(-48.0, 16.0)] {
            assert!(got.iter().any(|q| (q[0] - p[0]).abs() < 0.01 && (q[1] - p[1]).abs() < 0.01), "{p:?} in {got:?}");
        }
    }

    #[test]
    fn eight_sided_top_is_inset_evenly() {
        // an octagonal pillar: every side drawn in by 8 leaves an octagon whose sides lie 8 further in
        let r = 64.0 / 22.5f64.to_radians().cos();
        let mut pts = Vec::new();
        for k in 0..8 {
            let a = (22.5 + 45.0 * k as f64).to_radians();
            pts.push([r * a.cos(), r * a.sin(), 0.0]);
            pts.push([r * a.cos(), r * a.sin(), 96.0]);
        }
        let mut n = 0;
        let b = crate::reshape::solid_from_points(&pts, "BRICK/BRICKWALL001A", || {
            n += 1;
            n
        })
        .unwrap();
        let t = tapered(&b, &opts(8.0)).unwrap();
        let top = level(&t, true);
        assert_eq!(top.len(), 8);
        for p in top {
            assert!((len2(p) - 56.0 / 22.5f64.to_radians().cos()).abs() < 0.01, "{p:?}");
        }
        assert!(crate::freecut::fault(&t).is_none());
    }

    #[test]
    fn needs_a_level_top_and_straight_sides() {
        let b = boxed([0.0, 0.0, 0.0], [64.0, 64.0, 64.0]);
        let once = tapered(&b, &opts(8.0)).unwrap();
        // a block drawn in once can be drawn in again
        assert!(tapered(&once, &opts(8.0)).is_ok());
        let wedge = crate::reshape::solid_from_points(&[[0.0, 0.0, 0.0], [64.0, 0.0, 0.0], [0.0, 64.0, 0.0], [64.0, 64.0, 0.0], [0.0, 0.0, 64.0], [0.0, 64.0, 64.0]], "X", {
            let mut n = 0;
            move || {
                n += 1;
                n
            }
        })
        .unwrap();
        // a wedge has an edge on top, not a face
        assert!(tapered(&wedge, &opts(4.0)).is_err());
        let pyramid = crate::reshape::solid_from_points(&[[0.0, 0.0, 0.0], [64.0, 0.0, 0.0], [0.0, 64.0, 0.0], [64.0, 64.0, 0.0], [32.0, 32.0, 64.0]], "X", {
            let mut n = 0;
            move || {
                n += 1;
                n
            }
        })
        .unwrap();
        assert_eq!(tapered(&pyramid, &opts(4.0)), Err("у блока нет ровного верха и низа"));
    }
}
