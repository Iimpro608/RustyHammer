//! The «Рельеф» tool: a brush that raises, lowers, smooths, flattens or roughens the terrain, or paints the
//! blend between its two textures. Vertices move straight up or down; a stroke is one undo step and is written
//! into the brush texts as it goes, only the rows it changed.

use std::collections::{BTreeSet, HashMap};
use std::time::Instant;

use bevy::prelude::*;

use crate::brush::V3;
use crate::editor::{Editor, Ents};
use crate::scene::{to_bevy, to_source};
use crate::terrain::{self, Patch, Terrain};
use crate::ui::UiState;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Brush {
    #[default]
    Raise,
    Lower,
    Smooth,
    Flatten,
    Noise,
    Paint,
    Auto,
    Blur,
    Plateau,
    Ramp,
    Stamp,
    Trail,
}

impl Brush {
    pub const ALL: [Brush; 12] = [
        Brush::Raise,
        Brush::Lower,
        Brush::Smooth,
        Brush::Blur,
        Brush::Flatten,
        Brush::Plateau,
        Brush::Noise,
        Brush::Ramp,
        Brush::Stamp,
        Brush::Trail,
        Brush::Paint,
        Brush::Auto,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Brush::Raise => "Поднять",
            Brush::Lower => "Опустить",
            Brush::Smooth => "Сгладить",
            Brush::Flatten => "Выровнять",
            Brush::Noise => "Шум",
            Brush::Blur => "Размыть",
            Brush::Plateau => "Площадка",
            Brush::Ramp => "Склон",
            Brush::Stamp => "Штамп",
            Brush::Trail => "Тропа",
            Brush::Paint => "Краска",
            Brush::Auto => "Авто-краска",
        }
    }

    pub fn tip(self) -> &'static str {
        match self {
            Brush::Raise => "Ведите с зажатой кнопкой — земля растёт",
            Brush::Lower => "Ведите с зажатой кнопкой — земля опускается",
            Brush::Smooth => "Сглаживает бугры и ямы",
            Brush::Flatten => "Тянет землю к высоте точки, где мазок начался",
            Brush::Noise => "Добавляет неровности",
            Brush::Blur => "Убирает мелкие бугры, а гребни и большие формы оставляет",
            Brush::Plateau => "Ровная площадка на высоте, где мазок начался; края уходят откосом",
            Brush::Ramp => "Щелчок — начало, второй щелчок — конец: ровный склон между ними",
            Brush::Stamp => "Холм, яма, воронка… щелчком; R — повернуть, колесо — размер",
            Brush::Trail => "Точки по земле — тропа: ровная поперёк, своей текстурой",
            Brush::Paint => "Смешивает две текстуры участка",
            Brush::Auto => "Камень на склонах, трава на ровном, грязь у воды; что получится, видно до щелчка",
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Brush::Raise => "raise",
            Brush::Lower => "lower",
            Brush::Smooth => "smooth",
            Brush::Flatten => "flatten",
            Brush::Noise => "noise",
            Brush::Blur => "blur",
            Brush::Plateau => "plateau",
            Brush::Ramp => "ramp",
            Brush::Stamp => "stamp",
            Brush::Trail => "path",
            Brush::Paint => "paint",
            Brush::Auto => "auto",
        }
    }

    pub fn from_code(s: &str) -> Option<Brush> {
        Brush::ALL.into_iter().find(|b| b.code() == s)
    }
}

/// Brush settings, kept in the interface state so the tool card and the wheel reach them.
#[derive(Clone, Debug)]
pub struct SculptUi {
    pub create_water: bool,
    pub create_terrain: bool,
    pub brush: Brush,
    pub radius: f32,
    /// 1..100.
    pub strength: f32,
    /// Things standing on the changed ground go up and down with it.
    pub follow: bool,
    /// Paint toward the second texture; off paints back to the first.
    pub paint_second: bool,
    /// The patch under the brush: (material, first texture, second texture).
    pub pair: Option<(String, String, Option<String>)>,
    /// «Красить»: the texture of the palette in hand (path under materials/); None paints with the two chips.
    pub swatch: Option<String>,
    /// Hard edge: full strength up to the rim instead of fading out.
    pub hard: bool,
    /// The palette: (texture, name), filled when the paint brush is first used.
    pub swatches: Vec<(String, String)>,
    /// Both textures of a face show and the swatch is neither: (first, second), until the owner answers.
    pub ask: Option<(String, String)>,
    /// The edge of the square of ground the question is about, drawn while it is up: the answer changes all of it.
    pub ask_rim: Vec<V3>,
    /// (swatch, texture it may replace), as answered.
    pub allow: Vec<(String, String)>,
    /// Why the last stroke left some ground as it was.
    pub note: Option<String>,
    pub thumbs: crate::paint::Thumbs,
    /// «Авто-краска»: the texture of each role (steep, flat, by the water), the role whose texture is being chosen,
    /// the card's requests, and (faces planned, plan is for the selection) for the card.
    pub auto_roles: [Option<String>; 3],
    pub auto_pick: Option<usize>,
    pub auto_sel: bool,
    pub auto_apply: bool,
    pub auto_cancel: bool,
    pub auto_planned: (usize, bool),
    /// «Склон»: its width, and its first point once clicked.
    pub ramp_width: f32,
    pub ramp_a: Option<V3>,
    /// «Штамп»: the shape and how far it is turned, degrees.
    pub stamp: crate::shapes::Stamp,
    pub stamp_yaw: f32,
    /// «Тропа»: its points, width, texture (None: picked for the ground under it), the point being dragged, the
    /// texture chooser open, and the card's requests.
    pub path_pts: Vec<V3>,
    pub path_width: f32,
    pub path_swatch: Option<String>,
    pub path_drag: Option<usize>,
    pub path_pick: bool,
    pub path_apply: bool,
    pub path_pop: bool,
    pub path_clear: bool,
}

impl Default for SculptUi {
    fn default() -> Self {
        Self {
            create_water: false,
            create_terrain: false,
            brush: Brush::Raise,
            radius: 256.0,
            strength: 35.0,
            follow: true,
            paint_second: true,
            pair: None,
            swatch: None,
            hard: false,
            swatches: Vec::new(),
            ask: None,
            ask_rim: Vec::new(),
            allow: Vec::new(),
            note: None,
            thumbs: Default::default(),
            auto_roles: [None, None, None],
            auto_pick: None,
            auto_sel: false,
            auto_apply: false,
            auto_cancel: false,
            auto_planned: (0, false),
            ramp_width: 192.0,
            ramp_a: None,
            stamp: crate::shapes::Stamp::Hill,
            stamp_yaw: 0.0,
            path_pts: Vec::new(),
            path_width: 160.0,
            path_swatch: None,
            path_drag: None,
            path_pick: false,
            path_apply: false,
            path_pop: false,
            path_clear: false,
        }
    }
}

pub const RADIUS: std::ops::RangeInclusive<f32> = 16.0..=4096.0;
pub const STRENGTH: std::ops::RangeInclusive<f32> = 1.0..=100.0;

#[derive(Resource, Default)]
pub struct Stroke {
    pub id: Option<u64>,
    /// Brush centre on the terrain, Source space.
    pub at: Option<V3>,
    flatten: f64,
    /// Patch -> its vertices when the stroke reached it, for things that follow the ground.
    before: HashMap<usize, Vec<V3>>,
    last: Option<Instant>,
    pub dabs: u32,
    /// Where the cursor rests and how far the centre has risen or sunk since it came to rest there.
    hold: Option<(V3, f64)>,
    /// Shift held: the stroke smooths whatever brush is chosen.
    pub smoothing: bool,
    /// «Красить» with a swatch: per patch, the alpha it is painted toward (None: left as it is), decided once per
    /// stroke so a face swapped to another blend is not swapped again.
    paint_to: HashMap<usize, Option<f64>>,
}

/// Raise and lower: units per second at the centre per point of strength (35 gives 56 units/s).
const RATE: f64 = 1.6;
/// Holding the button without moving changes the centre by at most this much.
const HOLD_CAP: f64 = 48.0;

pub fn add(app: &mut App) {
    app.insert_gizmo_config(BrushRing, GizmoConfig { depth_bias: -0.001, line: GizmoLineConfig { width: 2.0, ..default() }, ..default() });
    app.init_resource::<Stroke>().add_systems(Update, ring);
}

/// A visible brush (a floor, a roof, a wall) is nearer along the ray than the terrain hit at `d`: the terrain
/// there is out of sight and not sculpted. Water does not hide the bed under it.
fn behind_brush(world: &World, r: Ray3d, d: f32) -> bool {
    let Some(b) = world.get_resource::<crate::brushes::Brushes>() else { return false };
    let skip: std::collections::HashSet<u64> = b.info.iter().filter(|(_, i)| i.geo.water).map(|(id, _)| *id).collect();
    let o = to_source(r.origin);
    let dir = to_source(*r.direction);
    b.ray([o[0] as f64, o[1] as f64, o[2] as f64], [dir[0] as f64, dir[1] as f64, dir[2] as f64], &skip, false)
        .is_some_and(|(_, t)| t < d as f64 - 1.0)
}

/// The brush follows the cursor over the terrain; holding the left button applies it.
pub fn viewport(world: &mut World, ray: Option<Ray3d>, over_ui: bool, pressed: bool, just_pressed: bool) {
    let hit = match (ray, over_ui) {
        (Some(r), false) => world
            .get_resource::<Terrain>()
            .and_then(|t| t.pick(r.origin, *r.direction))
            .filter(|&(_, d)| !behind_brush(world, r, d))
            .map(|(i, d)| (i, to_source(r.origin + *r.direction * d))),
        _ => None,
    };
    let at = hit.map(|(_, p)| [p[0] as f64, p[1] as f64, p[2] as f64]);
    world.resource_mut::<Stroke>().at = at;
    let under = hit.map(|(i, _)| i);
    if let Some((i, _)) = hit {
        update_pair(world, i);
        if matches!(world.resource::<UiState>().terrain.brush, Brush::Paint | Brush::Auto | Brush::Trail) {
            crate::paint::share(world);
        }
    }
    if world.resource::<UiState>().terrain.brush == Brush::Auto && world.resource::<Stroke>().id.is_none() {
        crate::autopaint::viewport(world, hit.map(|(i, _)| i), at, over_ui, just_pressed);
        return;
    }
    if world.resource::<UiState>().terrain.brush == Brush::Trail && world.resource::<Stroke>().id.is_none() {
        crate::trail::viewport(world, at, over_ui, pressed, just_pressed);
        return;
    }
    if matches!(world.resource::<UiState>().terrain.brush, Brush::Ramp | Brush::Stamp) && world.resource::<Stroke>().id.is_none() {
        crate::shapes::viewport(world, under, at, over_ui, just_pressed);
        return;
    }
    let active = world.resource::<Stroke>().id.is_some();
    if active && !pressed {
        finish(world);
        return;
    }
    if !active {
        if !(just_pressed && !over_ui) {
            return;
        }
        let Some(c) = at else { return };
        let alt = world.get_resource::<ButtonInput<KeyCode>>().is_some_and(|k| k.pressed(KeyCode::AltLeft) || k.pressed(KeyCode::AltRight));
        if alt && world.resource::<UiState>().terrain.brush == Brush::Paint {
            if let Some(i) = under {
                eyedrop(world, i, c);
            }
            return;
        }
        let mut s = world.resource_mut::<Stroke>();
        s.id = Some(crate::tools::seed_now());
        s.paint_to.clear();
        // a note belongs to the stroke that left ground unpainted
        world.resource_mut::<UiState>().terrain.note = None;
        let mut s = world.resource_mut::<Stroke>();
        s.flatten = c[2];
        s.before.clear();
        s.last = None;
        s.dabs = 0;
        s.hold = None;
        world.resource_mut::<Terrain>().busy = true;
        let _s = info_span!("sculpt_start").entered();
    }
    let (Some(c), Some(under)) = (at, under) else { return };
    let now = Instant::now();
    let dt = {
        let mut s = world.resource_mut::<Stroke>();
        let dt = s.last.map_or(1.0 / 60.0, |l| now.duration_since(l).as_secs_f64()).clamp(0.0, 0.1);
        s.last = Some(now);
        dt
    };
    dab(world, under, c, dt);
}

/// `a` moved toward `to` by at most `step`. (f64::signum(0.0) is 1.0, so a signed step would push an alpha
/// already at its target off it.)
fn toward(a: f64, to: f64, step: f64) -> f64 {
    if a < to { (a + step).min(to) } else { (a - step).max(to) }
}

/// Alt+click with «Красить»: the texture showing most under the cursor becomes the swatch in hand.
fn eyedrop(world: &mut World, i: usize, c: V3) {
    crate::paint::build(world);
    let tex = {
        let pal = world.resource::<crate::paint::Palette>();
        crate::paint::texture_at(&pal.pairs, &world.resource::<Terrain>().patches[i], c[0], c[1])
    };
    let sw: Vec<(String, String)> = world.resource::<crate::paint::Palette>().swatches.iter().map(|s| (s.tex.clone(), s.name.clone())).collect();
    let mut u = world.resource_mut::<UiState>();
    u.terrain.swatches = sw;
    if let Some(t) = tex {
        u.terrain.swatch = Some(t);
        u.terrain.ask = None;
    }
}

/// One frame of the brush at `c` (Source space, on patch `under`) over `dt` seconds.
pub fn dab(world: &mut World, under: usize, c: V3, dt: f64) {
    let _s = info_span!("sculpt_dab").entered();
    let ui = world.resource::<UiState>().terrain.clone();
    let r = ui.radius as f64;
    let s = ui.strength as f64;
    let (flat_z, mut before) = {
        let mut st = world.resource_mut::<Stroke>();
        st.dabs += 1;
        (st.flatten, std::mem::take(&mut st.before))
    };
    let shift = world.get_resource::<ButtonInput<KeyCode>>().is_some_and(|k| k.pressed(KeyCode::ShiftLeft) || k.pressed(KeyCode::ShiftRight));
    let brush = if shift { Brush::Smooth } else { ui.brush };
    let paint = brush == Brush::Paint;
    // a press held in one place stops changing the height after HOLD_CAP: one long click cannot make a spike
    let shaping = matches!(brush, Brush::Raise | Brush::Lower | Brush::Noise);
    let capped = {
        let mut st = world.resource_mut::<Stroke>();
        st.smoothing = shift;
        let moved = st.hold.is_none_or(|(at, _)| ((at[0] - c[0]).powi(2) + (at[1] - c[1]).powi(2)).sqrt() > r * 0.25);
        if moved {
            st.hold = Some((c, 0.0));
        }
        let (at, done) = st.hold.unwrap();
        let step = if shaping { s * RATE * dt } else { 0.0 };
        if done >= HOLD_CAP {
            true
        } else {
            st.hold = Some((at, done + step));
            false
        }
    };
    if capped && shaping {
        let mut st = world.resource_mut::<Stroke>();
        st.before = before;
        return;
    }
    let pairs: Vec<crate::paint::Pair> = if paint {
        crate::paint::build(world);
        world.resource::<crate::paint::Palette>().pairs.clone()
    } else {
        Vec::new()
    };
    let mut paint_to = std::mem::take(&mut world.resource_mut::<Stroke>().paint_to);
    let mut ask: Option<(String, String)> = None;
    let mut ask_rim: Vec<V3> = Vec::new();
    let mut note: Option<String> = None;
    let touched = world.resource_scope(|_, mut t: Mut<Terrain>| {
        let mut changed = BTreeSet::new();
        let ease = |rate: f64, w: f64| 1.0 - (-rate * dt * w).exp();
        let band = r + 64.0;
        let surf = t.surface(under, c, r);
        for &pi in &surf {
            // which vertices the brush reaches: inside the circle, near its height, and not under another
            // floor of the same surface (a hill over a cave mouth hides the ground below it)
            let reach: Vec<bool> = {
                let p = &t.patches[pi];
                p.pos
                    .iter()
                    .map(|v| {
                        let d = ((v[0] - c[0]).powi(2) + (v[1] - c[1]).powi(2)).sqrt();
                        d < r && (v[2] - c[2]).abs() <= band && !covered(&t, &surf, pi, *v, c[2])
                    })
                    .collect()
            };
            let p = &mut t.patches[pi];
            let old: Vec<f64> = p.pos.iter().map(|v| v[2]).collect();
            let mut any = false;
            // «Размыть»: a whole smoothing step and a slightly larger step back (Taubin's λ|μ), mixed in by the brush
            // weight. Bumps a few vertices across lose height; broad forms such as ridges and hills keep it, where
            // plain smoothing wears them down. The steps must be whole: scaled down, the pair amplifies bumps.
            let blurred: Vec<f64> = if brush == Brush::Blur {
                let e: Vec<f64> = (0..old.len())
                    .map(|k| {
                        if !reach[k] {
                            return 0.0;
                        }
                        let v = p.pos[k];
                        let d = ((v[0] - c[0]).powi(2) + (v[1] - c[1]).powi(2)).sqrt();
                        ease(s / 100.0 * 8.0, 0.5 * (1.0 + (std::f64::consts::PI * d / r).cos()))
                    })
                    .collect();
                let full = taubin(&old, p.n);
                (0..old.len()).map(|k| old[k] + e[k] * (full[k] - old[k])).collect()
            } else {
                Vec::new()
            };
            let to = match (&ui.swatch, paint) {
                (Some(sw), true) => *paint_to.entry(pi).or_insert_with(|| match crate::paint::plan(&pairs, &p.material, &p.alpha, sw, &ui.allow) {
                    crate::paint::Plan::Alpha(to) => Some(to),
                    crate::paint::Plan::Swap { mat, flip, to } => {
                        p.material = mat;
                        if flip {
                            p.alpha.iter_mut().for_each(|a| *a = 255.0 - *a);
                        }
                        any = true;
                        Some(to)
                    }
                    crate::paint::Plan::Ask { a, b } => {
                        if ask.is_none() {
                            ask_rim = rim(p);
                        }
                        ask.get_or_insert((a, b));
                        None
                    }
                    crate::paint::Plan::No(why) => {
                        note.get_or_insert(why);
                        None
                    }
                }),
                _ => Some(if ui.paint_second { 255.0 } else { 0.0 }),
            };
            if paint && to.is_none() {
                continue;
            }
            for k in 0..p.pos.len() {
                if !reach[k] {
                    continue;
                }
                let v = p.pos[k];
                let d = ((v[0] - c[0]).powi(2) + (v[1] - c[1]).powi(2)).sqrt();
                let w = if ui.hard && paint { 1.0 } else { 0.5 * (1.0 + (std::f64::consts::PI * d / r).cos()) };
                if paint {
                    let to = to.unwrap_or(0.0);
                    let a = p.alpha[k];
                    let na = toward(a, to, s * 8.0 * dt * w);
                    if (na - a).abs() > 1e-9 {
                        p.alpha[k] = na;
                        any = true;
                    }
                    continue;
                }
                let z = v[2];
                let nz = match brush {
                    Brush::Raise => z + s * RATE * dt * w,
                    Brush::Lower => z - s * RATE * dt * w,
                    Brush::Smooth => z + (neighbour_mean(&old, p.n, k) - z) * ease(s / 100.0 * 8.0, w),
                    Brush::Flatten => z + (flat_z - z) * ease(s / 100.0 * 6.0, w),
                    Brush::Noise => {
                        let scale = (r / 2.5).max(24.0);
                        z + s * RATE * dt * w * (value_noise(v[0] / scale, v[1] / scale) * 2.0 - 1.0)
                    }
                    Brush::Blur => blurred[k],
                    Brush::Plateau => {
                        // toward the height the stroke began at, from the ground as the stroke found it; a stroke
                        // only ever brings the ground nearer to it, so going back over its own path changes nothing
                        let base = before.get(&pi).map_or(z, |b| b[k][2]);
                        let f = 1.0 - smooth(0.65, 1.0, d / r);
                        let goal = base + (flat_z - base) * f;
                        if (flat_z - goal).abs() < (flat_z - z).abs() { goal } else { z }
                    }
                    Brush::Paint | Brush::Auto | Brush::Ramp | Brush::Stamp | Brush::Trail => z,
                };
                if (nz - z).abs() > 1e-9 {
                    if !before.contains_key(&pi) {
                        before.insert(pi, old.iter().zip(&p.pos).map(|(z, v)| [v[0], v[1], *z]).collect());
                    }
                    p.set_z(k, nz);
                    any = true;
                }
            }
            if any {
                changed.insert(pi);
            }
        }
        if changed.is_empty() {
            return changed;
        }
        if paint {
            let of = |m: &str| crate::paint::pair_of(&pairs, m).map(|q| (q.a.clone(), q.b.clone()));
            t.weld_alpha(&changed, &of)
        } else {
            t.close_seams(&changed)
        }
    });
    world.resource_mut::<Stroke>().paint_to = paint_to;
    if paint && ui.swatch.is_some() {
        let mut u = world.resource_mut::<UiState>();
        if ask.is_some() && u.terrain.ask.is_none() {
            u.terrain.ask = ask;
            u.terrain.ask_rim = ask_rim;
        }
        if note.is_some() {
            u.terrain.note = note;
        }
    }
    world.resource_mut::<Stroke>().before = before;
    if touched.is_empty() {
        return;
    }
    write(world, &touched);
}

/// Another floor of the surface lies over vertex `v` of patch `pi`, more than a seam's gap above it and not
/// above the brush itself (an overhang over the brush does not hide what the brush is on).
pub(crate) fn covered(t: &Terrain, surf: &[usize], pi: usize, v: V3, brush_z: f64) -> bool {
    let lo = v[2] + 16.0;
    let hi = brush_z + 32.0;
    if lo >= hi {
        return false;
    }
    surf.iter().any(|&o| {
        if o == pi {
            return false;
        }
        let q = &t.patches[o];
        if q.hi[2] < lo || q.lo[2] > hi || v[0] < q.lo[0] || v[0] > q.hi[0] || v[1] < q.lo[1] || v[1] > q.hi[1] {
            return false;
        }
        q.height_at(v[0], v[1], hi).is_some_and(|h| h > lo && h < hi)
    })
}

/// Writes the touched patches into their brushes as one step of the current stroke.
fn write(world: &mut World, touched: &BTreeSet<usize>) {
    let _s = info_span!("sculpt_write", n = touched.len()).entered();
    let id = world.resource::<Stroke>().id;
    write_as(world, touched, id, "Рельеф");
}

/// The changed patches (shape, alpha, material) written into their brushes as one undo step `id`.
pub fn write_as(world: &mut World, touched: &BTreeSet<usize>, id: Option<u64>, label: &str) {
    let mut by_solid: HashMap<u64, Vec<usize>> = HashMap::new();
    {
        let t = world.resource::<Terrain>();
        for &pi in touched {
            by_solid.entry(t.patches[pi].solid).or_default().push(pi);
        }
    }
    let mats: BTreeSet<String> = touched.iter().map(|&pi| world.resource::<Terrain>().patches[pi].material.clone()).collect();
    for m in &mats {
        crate::brushes::ensure_material(world, m);
    }
    let mut solids = Vec::new();
    {
        let t = world.resource::<Terrain>();
        let ed = world.resource::<Editor>();
        for (sid, list) in &by_solid {
            let (Some(text), Some(owner)) = (ed.doc.solid(*sid), ed.doc.solid_owner(*sid)) else { continue };
            let mut text = text.to_string();
            for &pi in list {
                text = write_patch(&text, &t.patches[pi]);
                text = crate::paint::set_material(&text, t.patches[pi].side, &t.patches[pi].material);
            }
            solids.push((*sid, Some(text), owner.clone()));
        }
    }
    if let Err(e) = crate::editor::apply_mixed_stroke(world, label, Vec::new(), solids, id) {
        crate::wlog!("рельеф: {e}");
    }
}

/// The brush text with the rows of one patch that differ from its current numbers rewritten.
pub fn write_patch(text: &str, p: &Patch) -> String {
    let n = p.n;
    let text = edit_rows(text, p.side, "distances", |r, toks| {
        let mut ch = false;
        for c in 0..n {
            ch |= put(toks, c, p.dist[r * n + c], 3, 5e-4);
        }
        ch
    });
    let text = edit_rows(&text, p.side, "normals", |r, toks| {
        let mut ch = false;
        for c in 0..n {
            let v = p.nrm[r * n + c];
            for a in 0..3 {
                ch |= put(toks, c * 3 + a, v[a], 6, 5e-7);
            }
        }
        ch
    });
    edit_rows(&text, p.side, "alphas", |r, toks| {
        let mut ch = false;
        for c in 0..n {
            ch |= put(toks, c, p.alpha[r * n + c], 2, 5e-3);
        }
        ch
    })
}

/// Sets token `i` to `v` when the written number is off by more than `tol`; true when it changed.
fn put(toks: &mut Vec<String>, i: usize, v: f64, nd: usize, tol: f64) -> bool {
    while toks.len() <= i {
        toks.push("0".into());
    }
    let old: f64 = toks[i].parse().unwrap_or(f64::NAN);
    if (old - v).abs() <= tol {
        return false;
    }
    toks[i] = fmt(v, nd);
    true
}

/// A number as the generator writes it: `nd` decimals, trailing zeros and point dropped.
pub fn fmt(v: f64, nd: usize) -> String {
    let t = format!("{v:.nd$}");
    let t = if t.contains('.') { t.trim_end_matches('0').trim_end_matches('.').to_string() } else { t };
    if t == "-0" { "0".into() } else { t }
}

/// The text with `"rowN"` lines of one dispinfo sub-block of side `side` passed through `f`; a row is
/// written anew only when `f` says it changed, every other byte is kept.
pub fn edit_rows(text: &str, side: usize, block: &str, mut f: impl FnMut(usize, &mut Vec<String>) -> bool) -> String {
    let mut out = String::with_capacity(text.len());
    let mut stack: Vec<String> = Vec::new();
    let mut pending: Option<String> = None;
    let mut side_no: i64 = -1;
    for line in text.split_inclusive('\n') {
        let t = line.trim();
        if t == "{" {
            let name = pending.take().unwrap_or_default();
            if stack.len() == 1 && name == "side" {
                side_no += 1;
            }
            stack.push(name);
            out.push_str(line);
            continue;
        }
        if t == "}" {
            stack.pop();
            pending = None;
            out.push_str(line);
            continue;
        }
        if !t.is_empty() && !t.starts_with('"') {
            pending = Some(t.to_string());
            out.push_str(line);
            continue;
        }
        pending = None;
        if stack.len() == 4 && side_no == side as i64 && stack[2] == "dispinfo" && stack[3] == block {
            if let Some((ind, k, v, tail)) = kv_parts(line) {
                if let Some(r) = k.strip_prefix("row").and_then(|x| x.parse::<usize>().ok()) {
                    let mut toks: Vec<String> = v.split_whitespace().map(String::from).collect();
                    if f(r, &mut toks) {
                        out.push_str(&format!("{ind}\"{k}\" \"{}\"{tail}", toks.join(" ")));
                        continue;
                    }
                }
            }
        }
        out.push_str(line);
    }
    out
}

fn kv_parts(line: &str) -> Option<(&str, &str, &str, &str)> {
    let ind_end = line.len() - line.trim_start().len();
    let rest = line[ind_end..].strip_prefix('"')?;
    let k_end = rest.find('"')?;
    let k = &rest[..k_end];
    let rest = rest[k_end + 1..].trim_start();
    let rest = rest.strip_prefix('"')?;
    let v_end = rest.find('"')?;
    Some((&line[..ind_end], k, &rest[..v_end], &rest[v_end + 1..]))
}

/// One λ|μ pass over a patch's heights.
fn taubin(z: &[f64], n: usize) -> Vec<f64> {
    let step = |z: &[f64], f: f64| -> Vec<f64> { (0..z.len()).map(|k| z[k] + f * (neighbour_mean(z, n, k) - z[k])).collect() };
    step(&step(z, 0.6), -0.63)
}

fn smooth(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn neighbour_mean(z: &[f64], n: usize, k: usize) -> f64 {
    let (r, c) = ((k / n) as i64, (k % n) as i64);
    let mut sum = 0.0;
    let mut cnt = 0.0;
    for dr in -1..=1 {
        for dc in -1..=1 {
            let (rr, cc) = (r + dr, c + dc);
            if rr < 0 || cc < 0 || rr >= n as i64 || cc >= n as i64 {
                continue;
            }
            sum += z[(rr as usize) * n + cc as usize];
            cnt += 1.0;
        }
    }
    sum / cnt
}

fn hash2(x: i64, y: i64) -> f64 {
    let mut h = (x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (y as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F);
    h ^= h >> 31;
    h = h.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    h ^= h >> 29;
    (h >> 11) as f64 / (1u64 << 53) as f64
}

/// Smooth value noise in 0..1.
fn value_noise(x: f64, y: f64) -> f64 {
    let (xi, yi) = (x.floor(), y.floor());
    let (fx, fy) = (x - xi, y - yi);
    let s = |t: f64| t * t * (3.0 - 2.0 * t);
    let (u, v) = (s(fx), s(fy));
    let (xi, yi) = (xi as i64, yi as i64);
    let a = hash2(xi, yi) + (hash2(xi + 1, yi) - hash2(xi, yi)) * u;
    let b = hash2(xi, yi + 1) + (hash2(xi + 1, yi + 1) - hash2(xi, yi + 1)) * u;
    a + (b - a) * v
}

/// The stroke is over: things on the changed ground follow it, in the same undo step.
fn finish(world: &mut World) {
    let (id, before) = {
        let mut s = world.resource_mut::<Stroke>();
        (s.id.take(), std::mem::take(&mut s.before))
    };
    world.resource_mut::<Terrain>().busy = false;
    let follow = world.resource::<UiState>().terrain.follow;
    if follow && !before.is_empty() {
        follow_ground(world, &before, id, "Рельеф");
    }
}

/// Things whose base stood on the changed ground move up or down by as much as the ground did under them.
/// `label` is the ground change's own: a history step joins only one of the same id and label.
pub(crate) fn follow_ground(world: &mut World, before: &HashMap<usize, Vec<V3>>, stroke: Option<u64>, label: &str) {
    let mut states = Vec::new();
    {
        let t = world.resource::<Terrain>();
        let ents = world.resource::<Ents>();
        let ed = world.resource::<Editor>();
        let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
        for &pi in before.keys() {
            let p = &t.patches[pi];
            for k in 0..2 {
                lo[k] = lo[k].min(p.lo[k]);
                hi[k] = hi[k].max(p.hi[k]);
            }
        }
        for (id, pk) in &ents.pick {
            let Some(e) = ed.doc.get(*id) else { continue };
            if !ed.doc.is_point(*id) || e.get("parentname").is_some_and(|s| !s.is_empty()) {
                continue;
            }
            let Some(o) = e.vec3("origin") else { continue };
            let (x, y, z) = (o[0] as f64, o[1] as f64, o[2] as f64);
            if x < lo[0] || x > hi[0] || y < lo[1] || y > hi[1] {
                continue;
            }
            let foot = pk.lo.y as f64;
            let mut best: Option<(f64, f64)> = None;
            for (&pi, old) in before {
                let p = &t.patches[pi];
                if x < p.lo[0] - 0.01 || x > p.hi[0] + 0.01 || y < p.lo[1] - 0.01 || y > p.hi[1] + 0.01 {
                    continue;
                }
                let Some(was) = terrain::height_in(old, &p.tris, x, y, z) else { continue };
                let Some(now) = p.height_at(x, y, was) else { continue };
                let on = (-64.0..=16.0).contains(&(z - was)) || (-64.0..=16.0).contains(&(foot - was));
                if on && best.is_none_or(|b| (z - was).abs() < b.0) {
                    best = Some(((z - was).abs(), now - was));
                }
            }
            let Some((_, dz)) = best else { continue };
            if dz.abs() < 0.05 {
                continue;
            }
            let mut ne = e.clone();
            ne.set("origin", crate::doc::fmt_vec3([o[0], o[1], (z + dz) as f32]));
            states.push((*id, Some(ne)));
        }
    }
    if states.is_empty() {
        return;
    }
    if let Err(e) = crate::editor::apply_mixed_stroke(world, label, states, Vec::new(), stroke) {
        crate::wlog!("рельеф: вещи за землёй: {e}");
    }
}

/// Names of the two textures of the patch under the brush, for the card.
fn update_pair(world: &mut World, i: usize) {
    let mat = world.resource::<Terrain>().patches[i].material.clone();
    if world.resource::<UiState>().terrain.pair.as_ref().is_some_and(|p| p.0 == mat) {
        return;
    }
    let vfs = world.resource::<crate::Lib>().vfs.clone();
    let d = crate::material::resolve(&vfs, &mat);
    let stem = |p: &str| p.rsplit('/').next().unwrap_or(p).trim_end_matches(".vtf").to_string();
    let first = d.base.as_deref().map(stem).unwrap_or_else(|| mat.rsplit('/').next().unwrap_or(&mat).to_string());
    let second = d.base2.as_deref().map(stem);
    world.resource_mut::<UiState>().terrain.pair = Some((mat, first, second));
}

#[derive(Default, Reflect, GizmoConfigGroup)]
struct BrushRing;

/// The brush circle laid on the ground, with a fainter one where its strength halves.
/// [x0, y0, x1, y1] of the square the paint question is about, for the report.
pub fn rim_box(rim: &[V3]) -> Option<[f64; 4]> {
    (!rim.is_empty()).then(|| rim.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, v| [b[0].min(v[0]), b[1].min(v[1]), b[2].max(v[0]), b[3].max(v[1])]))
}

/// The patch's outer vertices in order around it, closed.
fn rim(p: &Patch) -> Vec<V3> {
    let n = p.n;
    let mut k: Vec<usize> = (0..n).collect();
    k.extend((1..n).map(|r| r * n + n - 1));
    k.extend((0..n - 1).rev().map(|c| (n - 1) * n + c));
    k.extend((0..n - 1).rev().map(|r| r * n));
    k.into_iter().map(|i| p.pos[i]).collect()
}

fn ring(ui: Option<Res<UiState>>, stroke: Res<Stroke>, t: Option<Res<Terrain>>, mut g: Gizmos<BrushRing>) {
    let (Some(ui), Some(t)) = (ui, t) else { return };
    if ui.tool != crate::ui::Tool::Terrain {
        return;
    }
    if ui.terrain.ask.is_some() && !ui.terrain.ask_rim.is_empty() {
        let warn = Color::srgb(1.0, 0.55, 0.2);
        for lift in [3.0, 10.0] {
            g.linestrip(ui.terrain.ask_rim.iter().map(|v| Vec3::from_array(to_bevy([v[0], v[1], v[2] + lift]))), warn);
        }
    }
    let Some(c) = stroke.at else { return };
    if matches!(ui.terrain.brush, Brush::Ramp | Brush::Trail) {
        return;
    }
    let r = ui.terrain.radius as f64;
    let col = if matches!(ui.terrain.brush, Brush::Paint | Brush::Auto) { Color::srgb(0.45, 0.75, 1.0) } else { Color::srgb(1.0, 0.82, 0.35) };
    for (rr, a) in [(r, 1.0), (r * 0.5, 0.45)] {
        let n = 72;
        let pts: Vec<Vec3> = (0..=n)
            .map(|k| {
                let ang = k as f64 / n as f64 * std::f64::consts::TAU;
                let (x, y) = (c[0] + rr * ang.cos(), c[1] + rr * ang.sin());
                let z = t.height_at(x, y, c[2]).unwrap_or(c[2]);
                Vec3::from_array(to_bevy([x, y, z + 3.0]))
            })
            .collect();
        g.linestrip(pts, col.with_alpha(a));
    }
    let top = Vec3::from_array(to_bevy([c[0], c[1], c[2] + 3.0]));
    g.line(top, top + Vec3::Y * 24.0, col);
}

#[cfg(test)]
mod tests {
    #[test]
    fn blur_keeps_broad_forms() {
        // a ridge 24 vertices across with small bumps on it
        let n = 33;
        let ridge = |k: usize| 100.0 * (std::f64::consts::PI * ((k % n) as f64 - 4.0) / 24.0).sin().max(0.0);
        let bump = |k: usize| if (k / n + k % n) % 2 == 0 { 6.0 } else { -6.0 };
        let z0: Vec<f64> = (0..n * n).map(|k| ridge(k) + bump(k)).collect();
        // as the brush does it: a small share of a whole pass every frame
        let e = 0.05;
        let (mut blur, mut plain) = (z0.clone(), z0.clone());
        for _ in 0..300 {
            let t = super::taubin(&blur, n);
            blur = (0..n * n).map(|k| blur[k] + e * (t[k] - blur[k])).collect();
            plain = (0..n * n).map(|k| plain[k] + e * (super::neighbour_mean(&plain, n, k) - plain[k])).collect();
        }
        let crest = 16 * n + 16;
        let rough = |z: &[f64]| (0..n * n).filter(|k| (k % n) > 1 && (k % n) < n - 2 && k / n > 1 && k / n < n - 2).map(|k| (z[k] - super::neighbour_mean(z, n, k)).abs()).sum::<f64>();
        assert!(rough(&blur) < rough(&z0) * 0.5, "bumps stay: {} of {}", rough(&blur), rough(&z0));
        assert!(blur[crest] > ridge(crest) - 3.0, "crest worn to {}", blur[crest]);
        assert!(plain[crest] < blur[crest] - 3.0, "plain smoothing should wear the crest more: {} vs {}", plain[crest], blur[crest]);
    }

    #[test]
    fn paint_stops_at_its_target() {
        // the signed step this replaced pushed an alpha of 0 painted toward 0 up by a whole step
        assert_eq!(super::toward(0.0, 0.0, 5.0), 0.0);
        assert_eq!(super::toward(255.0, 255.0, 5.0), 255.0);
        assert_eq!(super::toward(3.0, 0.0, 5.0), 0.0);
        assert_eq!(super::toward(100.0, 255.0, 5.0), 105.0);
    }
}
