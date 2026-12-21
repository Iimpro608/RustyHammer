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
    Erode,
}

impl Brush {
    pub const ALL: [Brush; 13] = [
        Brush::Raise,
        Brush::Lower,
        Brush::Smooth,
        Brush::Blur,
        Brush::Flatten,
        Brush::Plateau,
        Brush::Noise,
        Brush::Erode,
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
            Brush::Erode => "Обветрить",
            Brush::Paint => "Краска",
            Brush::Auto => "Авто-краска",
        }
    }

    pub fn tip(self) -> &'static str {
        match self {
            Brush::Raise => "{mouse:drag} — земля растёт",
            Brush::Lower => "{mouse:drag} — земля опускается",
            Brush::Smooth => "Сглаживает бугры и ямы",
            Brush::Flatten => "Тянет землю к высоте точки, где мазок начался",
            Brush::Noise => "Добавляет неровности",
            Brush::Blur => "Убирает мелкие бугры, а гребни и большие формы оставляет",
            Brush::Plateau => "Ровная площадка на высоте, где мазок начался; края уходят откосом",
            Brush::Ramp => "{mouse:left} — начало, второй {mouse:left} — конец: ровный склон между ними",
            Brush::Stamp => "Холм, яма, воронка… {mouse:left} — поставить, R — повернуть; {mouse:drag} — канава",
            Brush::Trail => "Точки по земле — тропа: ровная поперёк, своей текстурой",
            Brush::Erode => "{mouse:left} по склону — крутые склоны в круге осыпаются, внизу копится осыпь — как за годы ветров и дождей",
            Brush::Paint => "Смешивает две текстуры участка",
            Brush::Auto => "Камень на склонах, трава на ровном, грязь у воды; что получится, видно ещё до нажатия {mouse:left}",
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
            Brush::Erode => "erode",
            Brush::Paint => "paint",
            Brush::Auto => "auto",
        }
    }

    pub fn from_code(s: &str) -> Option<Brush> {
        Brush::ALL.into_iter().find(|b| b.code() == s)
    }
}

/// How the brush weakens from its centre to its rim.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Falloff {
    Smooth,
    Linear,
    Sphere,
    Tip,
    Flat,
}

impl Falloff {
    pub const ALL: [Falloff; 5] = [Falloff::Smooth, Falloff::Linear, Falloff::Sphere, Falloff::Tip, Falloff::Flat];

    pub fn label(self) -> &'static str {
        match self {
            Falloff::Smooth => "Плавно к краю",
            Falloff::Linear => "Ровно к краю",
            Falloff::Sphere => "Куполом",
            Falloff::Tip => "Остриём",
            Falloff::Flat => "Во весь круг",
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Falloff::Smooth => "smooth",
            Falloff::Linear => "linear",
            Falloff::Sphere => "sphere",
            Falloff::Tip => "tip",
            Falloff::Flat => "flat",
        }
    }

    /// Weight at `x` = distance / radius.
    pub fn w(self, x: f64) -> f64 {
        let x = x.clamp(0.0, 1.0);
        match self {
            Falloff::Smooth => 0.5 * (1.0 + (std::f64::consts::PI * x).cos()),
            Falloff::Linear => 1.0 - x,
            Falloff::Sphere => (1.0 - x * x).sqrt(),
            Falloff::Tip => (1.0 - x).powi(3),
            Falloff::Flat => 1.0,
        }
    }
}

/// The brush repeated mirror-wise about the middle of the map's ground.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mirror {
    Off,
    /// Across the north–south line through the middle (x mirrored).
    X,
    /// Across the east–west line (y mirrored).
    Y,
    Both,
}

impl Mirror {
    pub const ALL: [Mirror; 4] = [Mirror::Off, Mirror::X, Mirror::Y, Mirror::Both];

    pub fn code(self) -> &'static str {
        match self {
            Mirror::Off => "off",
            Mirror::X => "x",
            Mirror::Y => "y",
            Mirror::Both => "both",
        }
    }

    pub fn tip(self) -> &'static str {
        match self {
            Mirror::Off => "Без зеркала",
            Mirror::X => "Зеркально: левая и правая половины карты (по X)",
            Mirror::Y => "Зеркально: ближняя и дальняя половины карты (по Y)",
            Mirror::Both => "Зеркально на все четыре четверти карты",
        }
    }

    /// The copies of point (x, y) about `mid`, the point itself first.
    pub fn copies(self, x: f64, y: f64, mid: [f64; 2]) -> Vec<[f64; 2]> {
        let (mx, my) = (2.0 * mid[0] - x, 2.0 * mid[1] - y);
        match self {
            Mirror::Off => vec![[x, y]],
            Mirror::X => vec![[x, y], [mx, y]],
            Mirror::Y => vec![[x, y], [x, my]],
            Mirror::Both => vec![[x, y], [mx, y], [x, my], [mx, my]],
        }
    }

    /// (x, y) folded into the quarter of `mid` with the larger coordinates, so mirrored ground gets mirrored noise.
    pub fn fold(self, x: f64, y: f64, mid: [f64; 2]) -> (f64, f64) {
        let fx = mid[0] + (x - mid[0]).abs();
        let fy = mid[1] + (y - mid[1]).abs();
        match self {
            Mirror::Off => (x, y),
            Mirror::X => (fx, y),
            Mirror::Y => (x, fy),
            Mirror::Both => (fx, fy),
        }
    }
}

/// The middle of the ground's extent, Source x/y: the axis of «Зеркало».
pub fn ground_mid(t: &Terrain) -> Option<[f64; 2]> {
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for p in &t.patches {
        if !p.floor() {
            continue;
        }
        for k in 0..2 {
            lo[k] = lo[k].min(p.lo[k]);
            hi[k] = hi[k].max(p.hi[k]);
        }
    }
    (lo[0] <= hi[0]).then(|| [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0])
}

/// The floor patch at (x, y) nearest in height to `near_z`, and the height there.
pub(crate) fn floor_at(t: &Terrain, x: f64, y: f64, near_z: f64) -> Option<(usize, f64)> {
    let mut best: Option<(usize, f64)> = None;
    for (i, p) in t.patches.iter().enumerate() {
        if !p.floor() {
            continue;
        }
        if let Some(h) = p.height_at(x, y, near_z) {
            if best.is_none_or(|b| (h - near_z).abs() < (b.1 - near_z).abs()) {
                best = Some((i, h));
            }
        }
    }
    best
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
    /// Blocks stop the brush: ground behind a wall, seen from where the stroke began, is not changed. Kept in
    /// the settings file; `walls_read` once it was taken from there, `walls_save` while a change waits to be written.
    pub walls: bool,
    pub walls_read: bool,
    pub walls_save: Option<bool>,
    pub falloff: Falloff,
    pub mirror: Mirror,
    /// «Выровнять» and «Площадка» go to this height instead of the one the stroke began at; `level_pick`: the next
    /// click on the ground takes it.
    pub level_z: Option<f64>,
    pub level_pick: bool,
    /// What the wheel just changed, shown by the cursor for a moment.
    pub wheel_said: Option<(String, Instant)>,
    /// «Обветрить»: share done while a pass runs, the card's stop request, and what the last pass did.
    pub erode_busy: Option<f32>,
    pub erode_cancel: bool,
    pub erode_said: Option<String>,
    /// Paint toward the second texture; off paints back to the first.
    pub paint_second: bool,
    /// The patch under the brush: (material, first texture, second texture).
    pub pair: Option<(String, String, Option<String>)>,
    /// «Красить»: the texture of the palette in hand (path under materials/); None paints with the two chips.
    pub swatch: Option<String>,
    /// Specific source material of the swatch in hand when chosen from «Другая…» (disambiguates shared albedos).
    pub swatch_mat: Option<String>,
    /// Hard edge: full strength up to the rim instead of fading out.
    pub hard: bool,
    /// The palette: (texture, name), filled when the paint brush is first used.
    pub swatches: Vec<(String, String)>,
    /// Source material parallel to `swatches` (`Some` for entries added via «Другая…»).
    pub swatch_mats: Vec<Option<String>>,
    /// Those of them some blend of the map has: what «Авто-краска» and «Тропа» offer, as they make no blends.
    pub paired: Vec<(String, String)>,
    /// Both textures of a face show and the swatch is neither: (first, second), until the owner answers.
    pub ask: Option<(String, String)>,
    /// The edge of the square of ground the question is about, drawn while it is up: the answer changes all of it.
    pub ask_rim: Vec<V3>,
    /// That square (brush, side): the answer replaces the texture on it alone, at once.
    pub ask_at: Option<(u64, usize)>,
    /// A stroke ends by stitching the borders it painted with the neighbouring squares.
    pub seams: bool,
    /// Border pieces the last stitching could not close, drawn on the ground.
    pub seam_open: Vec<[V3; 2]>,
    /// The square the card shows, the one pinned with Ctrl+click, the place of it being chosen from the palette,
    /// and the card's request to change it.
    pub square: Option<crate::seams::Square>,
    pub square_pin: Option<(u64, usize)>,
    pub square_pick: Option<usize>,
    pub square_do: Option<((u64, usize), crate::seams::SquareOp)>,
    /// The card's «Сшить швы» request: Some(true) for all the ground.
    pub stitch_do: Option<bool>,
    /// The last patch and point the brush was on.
    pub last_at: Option<(usize, V3)>,
    /// Why the last stroke left some ground as it was.
    pub note: Option<String>,
    /// «Другая…»: Some(false) asks for the material browser, Some(true) while it is open for the palette.
    pub pick_other: Option<bool>,
    pub thumbs: crate::paint::Thumbs,
    /// «Авто-краска»: the texture of each role (steep, flat, by the water), the role whose texture is being chosen,
    /// the card's requests, and (faces planned, plan is for the selection) for the card.
    pub auto_roles: [Option<String>; 4],
    pub auto_rules: crate::autopaint::Rules,
    pub auto_all: bool,
    pub auto_whole: bool,
    pub auto_pick: Option<usize>,
    pub auto_sel: bool,
    pub auto_apply: bool,
    pub auto_cancel: bool,
    pub auto_planned: (usize, bool),
    pub auto_said: Option<String>,
    /// «Склон»: its width, and its first point once clicked.
    pub ramp_width: f32,
    pub ramp_a: Option<V3>,
    pub ramp_said: Option<String>,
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
            walls: true,
            walls_read: false,
            walls_save: None,
            falloff: Falloff::Smooth,
            mirror: Mirror::Off,
            level_z: None,
            level_pick: false,
            wheel_said: None,
            erode_busy: None,
            erode_cancel: false,
            erode_said: None,
            paint_second: true,
            pair: None,
            swatch: None,
            swatch_mat: None,
            hard: false,
            swatches: Vec::new(),
            swatch_mats: Vec::new(),
            paired: Vec::new(),
            ask: None,
            ask_rim: Vec::new(),
            ask_at: None,
            seams: true,
            seam_open: Vec::new(),
            square: None,
            square_pin: None,
            square_pick: None,
            square_do: None,
            stitch_do: None,
            last_at: None,
            note: None,
            pick_other: None,
            thumbs: Default::default(),
            auto_roles: [None, None, None, None],
            auto_rules: Default::default(),
            auto_all: false,
            auto_whole: false,
            auto_pick: None,
            auto_sel: false,
            auto_apply: false,
            auto_cancel: false,
            auto_planned: (0, false),
            auto_said: None,
            ramp_width: 192.0,
            ramp_a: None,
            ramp_said: None,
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
    /// Where the press began: the side of the blocks the stroke works on.
    pub from: Option<V3>,
    /// Footprints of the blocks met during the press, by block id.
    feet: HashMap<u64, Option<crate::blockwall::Foot>>,
    flatten: f64,
    /// Patch -> its vertices when the stroke reached it, for things that follow the ground.
    before: HashMap<usize, Vec<V3>>,
    last: Option<Instant>,
    pub dabs: u32,
    /// Per patch, per vertex: how far this stroke may move it from where the stroke found it (HOLD_CAP times
    /// the highest brush weight it has had). Only patches the stroke reached; dropped at release.
    allow: HashMap<usize, Allow>,
    /// The terrain's patch count when the record was started: a rebuilt patch list drops the record.
    allow_of: usize,
    /// The window lost focus during the press.
    lost_focus: bool,
    /// Which terrain load the press began on: what the press recorded belongs to that map only.
    map: u64,
    /// The brush centre at the last dab, and seconds since it last moved: «Поднять», «Опустить» and «Шум» work by
    /// the distance the brush travels, and by time only once it has come to rest.
    prev: Option<V3>,
    still: f64,
    /// The cursor's ray last frame, and whether it is the same this frame (None: the dab is not from the mouse).
    /// Rest is judged by the cursor, not by the ground point under it: from a low camera the ground rising under
    /// a still cursor slides that point along the ray, which would read as travel.
    ray: Option<Ray3d>,
    cursor_still: Option<bool>,
    /// Shift held: the stroke smooths whatever brush is chosen.
    pub smoothing: bool,
    /// «Красить» with a swatch: per patch, the alpha it is painted toward (None: left as it is), decided once per
    /// stroke so a face swapped to another blend is not swapped again.
    paint_to: HashMap<usize, Option<f64>>,
    /// Blends (kept texture, new texture) that could not be written this stroke: tried again on the next press.
    no_blend: BTreeSet<(String, String)>,
    /// Own blends checked for freshness during this stroke: normalized old material -> replacement if stale.
    upgraded_blends: HashMap<String, Option<String>>,
    /// Materials met this stroke that are no blend: normalized name -> the one texture they show, if any.
    lone: HashMap<String, Option<String>>,
    /// Squares the paint of this stroke changed: their borders are stitched at its end.
    painted: BTreeSet<usize>,
    /// The terrain's patch count when the first of them was painted.
    painted_of: usize,
    /// The button went down in the view and is still held: the stroke begins as soon as the brush is on the ground,
    /// so a press just off its edge is not lost.
    armed: bool,
    /// The stroke paints a side of a block (`wallpaint`), not the ground: distances are along the wall.
    pub wall: bool,
}

/// Raise and lower while the brush moves: one pass over a spot lifts it by this much per point of strength, at any
/// speed (with the smooth falloff the weights along a pass through the centre add up to one radius). 35, the
/// default, gives a person's height.
const PASS: f64 = 72.0 / 35.0;
/// Raise and lower while the brush rests in one place: units per second at the centre per point of strength.
const RATE: f64 = 1.6;
/// «Красить» by the distance the brush travels: alpha (0..255) one pass moves the centre by, per point of
/// strength. 35 takes it about two thirds of the way, so one quick stroke shows.
const PAINT_PASS: f64 = 170.0 / 35.0;
/// «Красить» by time: alpha per second at the centre per point of strength.
const PAINT_RATE: f64 = 8.0;
/// One press moves any point of the ground by at most this much, times the highest brush weight it got. Above
/// what one pass at the default strength gives (72, a person's height), so a stroke or a newcomer circling with
/// the button held still makes a full hill; a long hold in one place stops here instead of growing a spike.
const HOLD_CAP: f64 = 96.0;

/// One patch's limits in the press record, with what the patch was when the record began: a patch refined or
/// replaced since does not match and starts a fresh record.
struct Allow {
    solid: u64,
    side: usize,
    lim: Vec<f64>,
}

/// The limit of vertex `k` of patch `pi` after a brush weight `w`; the record is redone when it does not fit
/// the patch as it is now.
fn limit(allow: &mut HashMap<usize, Allow>, pi: usize, (solid, side, n): (u64, usize, usize), k: usize, w: f64) -> f64 {
    let a = allow.entry(pi).or_insert_with(|| Allow { solid, side, lim: vec![0.0; n] });
    if a.solid != solid || a.side != side || a.lim.len() != n {
        *a = Allow { solid, side, lim: vec![0.0; n] };
    }
    let Some(l) = a.lim.get_mut(k) else { return 0.0 };
    *l = l.max(HOLD_CAP * w);
    *l
}

/// Where the press found vertex `k` of patch `pi`, or None when the snapshot does not fit the patch any more.
fn base_of(before: &HashMap<usize, Vec<V3>>, pi: usize, n: usize, k: usize) -> Option<f64> {
    before.get(&pi).filter(|b| b.len() == n).and_then(|b| b.get(k)).map(|v| v[2])
}

/// Patches seam closing moved but the brush did not: their heights from before the dab become their
/// baseline, so the brush reaching them later in the press measures its limit from where the press found them.
fn note_seams(before: &mut HashMap<usize, Vec<V3>>, snap: HashMap<usize, Vec<V3>>, touched: &BTreeSet<usize>) {
    for (pi, pos) in snap {
        if touched.contains(&pi) {
            before.entry(pi).or_insert(pos);
        }
    }
}

/// A stroke held over a map change belongs to the old ground: its record names that ground's patches.
pub fn map_replaced(world: &mut World) {
    if let Some(mut s) = world.get_resource_mut::<Stroke>() {
        *s = Stroke::default();
    }
}

pub fn add(app: &mut App) {
    // the bright line is biased nearer than its dark band so it always lies on top of it
    app.insert_gizmo_config(BrushRing, GizmoConfig { depth_bias: -0.002, line: GizmoLineConfig { width: RING_W, joints: GizmoLineJoint::Round(3), ..default() }, ..default() });
    app.insert_gizmo_config(BrushShade, GizmoConfig { depth_bias: -0.001, line: GizmoLineConfig { width: SHADE_W, joints: GizmoLineJoint::Round(3), ..default() }, ..default() });
    app.init_resource::<Stroke>().add_systems(Update, (ring_width, ring));
    app.add_systems(PreUpdate, (note_focus, guard_stroke).chain().after(bevy::input::InputSystems));
}

fn note_focus(mut focus: MessageReader<bevy::window::WindowFocused>, mut st: ResMut<Stroke>) {
    if focus.read().any(|f| !f.focused) && st.id.is_some() {
        st.lost_focus = true;
    }
}

/// A press the brush will not see released: the tool left, Esc, the window lost focus, the button is up, or the
/// map was replaced. It ends here as a release would (one undo step for what was done), not on the tool's next use.
fn guard_stroke(world: &mut World) {
    if world.resource::<Stroke>().id.is_none() {
        return;
    }
    let tool = world.get_resource::<UiState>().is_none_or(|u| u.tool != crate::ui::Tool::Terrain);
    let esc = world.get_resource::<ButtonInput<KeyCode>>().is_some_and(|k| k.just_pressed(KeyCode::Escape));
    let up = world.get_resource::<ButtonInput<MouseButton>>().is_none_or(|m| !m.pressed(MouseButton::Left) && !m.just_released(MouseButton::Left));
    let unfocused = std::mem::take(&mut world.resource_mut::<Stroke>().lost_focus);
    // a sculpt dab takes the terrain out and back each frame, which reads as added: maps are told apart by load
    let gone = !world.contains_resource::<Terrain>() || world.resource::<Stroke>().map != terrain::LOADS.load(std::sync::atomic::Ordering::Relaxed);
    if gone {
        let mut s = world.resource_mut::<Stroke>();
        s.id = None;
        s.before.clear();
        s.allow = HashMap::new();
        return;
    }
    if tool || esc || up || unfocused {
        finish(world);
    }
}

/// A visible brush (a floor, a roof, a wall) is nearer along the ray than the terrain hit at `d`: the terrain
/// there is out of sight and not sculpted. Water does not hide the bed under it, nor do the see-through zones
/// and invisible walls.
fn behind_brush(world: &World, r: Ray3d, d: f32) -> bool {
    let Some(b) = world.get_resource::<crate::brushes::Brushes>() else { return false };
    let skip: std::collections::HashSet<u64> = b.info.iter().filter(|(_, i)| i.geo.water).map(|(id, _)| *id).collect();
    let o = to_source(r.origin);
    let dir = to_source(*r.direction);
    b.cast([o[0] as f64, o[1] as f64, o[2] as f64], [dir[0] as f64, dir[1] as f64, dir[2] as f64], &skip, false, false)
        .is_some_and(|(_, t)| t < d as f64 - 1.0)
}

/// The brush follows the cursor over the terrain; holding the left button applies it.
pub fn viewport(world: &mut World, ray: Option<Ray3d>, over_ui: bool, pressed: bool, just_pressed: bool) {
    crate::seams::requests(world);
    // paint on the sides of blocks takes only the paint brush; the other brushes look past it for the ground
    let sheets = world.resource::<UiState>().terrain.brush == Brush::Paint;
    let raw = match (ray, over_ui) {
        (Some(r), false) => world.get_resource::<Terrain>().and_then(|t| t.pick_with(r.origin, *r.direction, sheets)).map(|h| (r, h)),
        _ => None,
    };
    let hidden = raw.is_some_and(|(r, (_, d))| behind_brush(world, r, d));
    let hit = raw.filter(|_| !hidden).map(|(r, (i, d))| (i, to_source(r.origin + *r.direction * d)));
    {
        let mut st = world.resource_mut::<Stroke>();
        if just_pressed && !over_ui {
            st.armed = true;
        }
        if !pressed {
            st.armed = false;
        }
    }
    // held in the view with nothing to work under the cursor: said by the cursor for as long as it lasts
    if world.resource::<Stroke>().armed && hit.is_none() && world.resource::<Stroke>().id.is_none() {
        let why = if hidden { "Земля здесь закрыта блоком — кисть берёт только видимую землю" } else { "Здесь нет рельефа — кисть лепит только землю, сделанную рельефом" };
        world.resource_mut::<UiState>().terrain.wheel_said = Some((why.into(), Instant::now()));
    }
    let at = hit.map(|(_, p)| [p[0] as f64, p[1] as f64, p[2] as f64]);
    {
        let mut st = world.resource_mut::<Stroke>();
        st.at = at;
        st.cursor_still = Some(matches!((st.ray, ray), (Some(a), Some(b)) if a.origin.distance(b.origin) < 1e-3 && (*a.direction - *b.direction).length() < 1e-5));
        st.ray = ray;
    }
    let under = hit.map(|(i, _)| i);
    if let Some((i, _)) = hit {
        update_pair(world, i);
        world.resource_mut::<UiState>().terrain.last_at = at.map(|c| (i, c));
    }
    if world.resource::<UiState>().terrain.brush == Brush::Paint {
        crate::seams::track(world, under);
    }
    // the card shows the palette before the brush first reaches the ground
    if matches!(world.resource::<UiState>().terrain.brush, Brush::Paint | Brush::Auto | Brush::Trail) {
        crate::paint::share(world);
    }
    if world.resource::<UiState>().terrain.brush == Brush::Auto && world.resource::<Stroke>().id.is_none() {
        crate::autopaint::viewport(world, hit.map(|(i, _)| i), at, over_ui, just_pressed);
        return;
    }
    if world.resource::<UiState>().terrain.brush == Brush::Trail && world.resource::<Stroke>().id.is_none() {
        crate::trail::viewport(world, at, over_ui, pressed, just_pressed);
        return;
    }
    if world.resource::<UiState>().terrain.brush == Brush::Erode && world.resource::<Stroke>().id.is_none() {
        crate::erosion::viewport(world, under, at, over_ui, just_pressed);
        return;
    }
    if matches!(world.resource::<UiState>().terrain.brush, Brush::Ramp | Brush::Stamp) && world.resource::<Stroke>().id.is_none() {
        crate::shapes::viewport(world, under, at, over_ui, pressed, just_pressed);
        return;
    }
    let active = world.resource::<Stroke>().id.is_some();
    if active && !pressed {
        finish(world);
        return;
    }
    if !active {
        if !(just_pressed && !over_ui) && !(pressed && world.resource::<Stroke>().armed) {
            return;
        }
        let Some(c) = at else { return };
        let alt = world.get_resource::<ButtonInput<KeyCode>>().is_some_and(|k| k.pressed(KeyCode::AltLeft) || k.pressed(KeyCode::AltRight));
        let ctrl = world.get_resource::<ButtonInput<KeyCode>>().is_some_and(|k| k.pressed(KeyCode::ControlLeft) || k.pressed(KeyCode::ControlRight));
        if ctrl && world.resource::<UiState>().terrain.brush == Brush::Paint {
            if let Some(i) = under {
                let p = &world.resource::<Terrain>().patches[i];
                let at = (p.solid, p.side);
                let mut u = world.resource_mut::<UiState>();
                u.terrain.square_pin = if u.terrain.square_pin == Some(at) { None } else { Some(at) };
                u.terrain.square_pick = None;
            }
            world.resource_mut::<Stroke>().armed = false;
            crate::seams::track(world, under);
            return;
        }
        if alt && world.resource::<UiState>().terrain.brush == Brush::Paint {
            if let Some(i) = under {
                eyedrop(world, i, c);
            }
            world.resource_mut::<Stroke>().armed = false;
            return;
        }
        let levels = matches!(world.resource::<UiState>().terrain.brush, Brush::Flatten | Brush::Plateau);
        if levels && (alt || world.resource::<UiState>().terrain.level_pick) {
            world.resource_mut::<Stroke>().armed = false;
            let mut u = world.resource_mut::<UiState>();
            u.terrain.level_z = Some((c[2] * 10.0).round() / 10.0);
            u.terrain.level_pick = false;
            return;
        }
        let mut s = world.resource_mut::<Stroke>();
        s.id = Some(crate::tools::seed_now());
        s.paint_to.clear();
        s.no_blend.clear();
        s.upgraded_blends.clear();
        s.lone.clear();
        s.painted.clear();
        // a note belongs to the stroke that left ground unpainted, the marked seams to the last stitching
        let mut u = world.resource_mut::<UiState>();
        u.terrain.note = None;
        u.terrain.seam_open.clear();
        let level = world.resource::<UiState>().terrain.level_z;
        let mut s = world.resource_mut::<Stroke>();
        s.flatten = level.unwrap_or(c[2]);
        s.from = Some(c);
        s.feet.clear();
        s.before.clear();
        s.last = None;
        s.dabs = 0;
        s.allow.clear();
        s.lost_focus = false;
        s.map = terrain::LOADS.load(std::sync::atomic::Ordering::Relaxed);
        s.prev = None;
        s.still = 0.0;
        let wall = under.is_some_and(|i| world.resource::<Terrain>().patches.get(i).is_some_and(|p| p.sheet));
        let count = world.resource::<Terrain>().patches.len();
        world.resource_mut::<Stroke>().allow_of = count;
        world.resource_mut::<Stroke>().wall = wall;
        world.resource_mut::<Terrain>().busy = true;
        let _s = info_span!("sculpt_start").entered();
    }
    let (Some(c), Some(under)) = (at, under) else { return };
    // a stroke stays on what it began on: paint on a wall or the ground
    if world.resource::<Terrain>().patches.get(under).is_some_and(|p| p.sheet) != world.resource::<Stroke>().wall {
        return;
    }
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

/// `z` moved by `dz`, but no further than `lim` from `base` (where the stroke found it); never moved back.
fn within(z: f64, dz: f64, base: f64, lim: f64) -> f64 {
    if dz >= 0.0 { z.max((z + dz).min(base + lim)) } else { z.min((z + dz).max(base - lim)) }
}

/// Alt+click with «Красить»: the texture showing most under the cursor becomes the swatch in hand.
fn eyedrop(world: &mut World, i: usize, c: V3) {
    crate::paint::build(world);
    let tex = {
        let pal = world.resource::<crate::paint::Palette>();
        crate::paint::texture_at(&pal.pairs, &world.resource::<Terrain>().patches[i], c)
    };
    crate::paint::share(world);
    let mut u = world.resource_mut::<UiState>();
    if let Some(t) = tex {
        u.terrain.swatch = Some(t);
        u.terrain.swatch_mat = None;
        u.terrain.ask = None;
    }
}

/// The blocks that may stop a dab at `c` whose press began at `from`, with the mirror copies of both.
fn dab_walls(world: &mut World, c: V3, from: V3, r: f64, mirror: Mirror) -> crate::blockwall::Walls {
    let mid = ground_mid(world.resource::<Terrain>()).unwrap_or([c[0], c[1]]);
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for (q, m) in mirror.copies(c[0], c[1], mid).into_iter().map(|q| (q, r)).chain(mirror.copies(from[0], from[1], mid).into_iter().map(|q| (q, 0.0))) {
        for k in 0..2 {
            lo[k] = lo[k].min(q[k] - m);
            hi[k] = hi[k].max(q[k] + m);
        }
    }
    let mut cache = std::mem::take(&mut world.resource_mut::<Stroke>().feet);
    let w = crate::blockwall::gather(world, lo, hi, &mut cache);
    world.resource_mut::<Stroke>().feet = cache;
    w
}

/// Brush centres (with mirror copies), candidate patches, and per-patch vertex reach mask for a dab at `c`.
/// With `walls`, a vertex is reached only when it can be seen past the blocks from where the press began (the
/// matching mirror copy of `from` for a copy of the brush), at the height the press found it.
#[allow(clippy::too_many_arguments)]
fn brush_reach(
    t: &mut Terrain,
    under: usize,
    c: V3,
    r: f64,
    band: f64,
    mirror: Mirror,
    walls: Option<(&crate::blockwall::Walls, V3)>,
    before: &HashMap<usize, Vec<V3>>,
) -> ([f64; 2], Vec<(usize, V3)>, Vec<usize>, Vec<Vec<bool>>) {
    // the brush and its mirror copies, each on the floor under it; a vertex takes the nearest copy, so where
    // the copies overlap at the axis the ground is not worked twice
    let mid = ground_mid(t).unwrap_or([c[0], c[1]]);
    let mut centres: Vec<(usize, V3)> = vec![(under, c)];
    let from_copies = walls.map(|(_, f)| mirror.copies(f[0], f[1], mid)).unwrap_or_default();
    let mut starts: Vec<V3> = walls.map(|(_, f)| vec![f]).unwrap_or_default();
    for (j, q) in mirror.copies(c[0], c[1], mid).into_iter().enumerate().skip(1) {
        if centres.iter().any(|(_, o)| (o[0] - q[0]).abs() < 1.0 && (o[1] - q[1]).abs() < 1.0) {
            continue;
        }
        if let Some((i, z)) = floor_at(t, q[0], q[1], c[2]) {
            centres.push((i, [q[0], q[1], z]));
            if let (Some((_, f)), Some(s)) = (walls, from_copies.get(j)) {
                let z = floor_at(t, s[0], s[1], f[2]).map_or(f[2], |x| x.1);
                starts.push([s[0], s[1], z]);
            }
        }
    }
    let mut surf: Vec<usize> = Vec::new();
    for &(u0, cc) in &centres {
        for pi in t.surface(u0, cc, r) {
            if !surf.contains(&pi) {
                surf.push(pi);
            }
        }
    }
    // which vertices the brush reaches: inside the circle, near its height, and not under another floor of the
    // same surface (a hill over a cave mouth hides the ground below it). Decided before anything moves: a
    // square already moved would hide its neighbour's border.
    let reaches: Vec<Vec<bool>> = surf
        .iter()
        .map(|&pi| {
            let n = t.patches[pi].pos.len();
            t.patches[pi]
                .pos
                .iter()
                .enumerate()
                .map(|(k, v)| {
                    let (d, cc, ci) = centres.iter().enumerate().map(|(ci, (_, cc))| (((v[0] - cc[0]).powi(2) + (v[1] - cc[1]).powi(2)).sqrt(), *cc, ci)).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
                    d < r
                        && (v[2] - cc[2]).abs() <= band
                        && !covered(t, &surf, pi, *v, cc[2])
                        && walls.is_none_or(|(w, _)| w.open(starts[ci], [v[0], v[1], base_of(before, pi, n, k).unwrap_or(v[2])]))
                })
                .collect()
        })
        .collect();
    (mid, centres, surf, reaches)
}

/// [`brush_reach`] for paint on the sides of blocks: one brush (no mirror, no blocks in the way), a ball of radius `r`
/// around `c`, over the sheets facing the same way as the one under it.
fn sheet_reach(t: &Terrain, under: usize, c: V3, r: f64) -> ([f64; 2], Vec<(usize, V3)>, Vec<usize>, Vec<Vec<bool>>) {
    let surf = t.sheet_surface(under, c, r);
    let reaches = surf.iter().map(|&pi| t.patches[pi].pos.iter().map(|v| (0..3).map(|k| (v[k] - c[k]).powi(2)).sum::<f64>() < r * r).collect()).collect();
    ([c[0], c[1]], vec![(under, c)], surf, reaches)
}

/// The undo step a stroke goes into: paint on a wall is not «Рельеф».
pub(crate) fn stroke_label(world: &World) -> &'static str {
    if world.resource::<Stroke>().wall { "Краска на стене" } else { "Рельеф" }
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
    // paint on a block stays flat: nothing but paint works there, and the ball of the brush is measured along it
    let wall = world.resource::<Terrain>().patches.get(under).is_some_and(|p| p.sheet);
    let shift = shift && !wall;
    let brush = if wall { Brush::Paint } else if shift { Brush::Smooth } else { ui.brush };
    let paint = brush == Brush::Paint;
    // Raise, Lower and Noise move each point at most HOLD_CAP (times its brush weight) per press: a long press,
    // a rub or a slow drift cannot build a spike, and a stroke digs evenly however it is drawn.
    let shaping = matches!(brush, Brush::Raise | Brush::Lower | Brush::Noise);
    let (amount, tint, mut allow, allow_of) = {
        let mut st = world.resource_mut::<Stroke>();
        st.smoothing = shift;
        let still_cursor = st.cursor_still.take();
        // a still cursor over ground that rises or sinks slides the hit point along the view: that is rest, not travel
        let up = if wall { 1.0 } else { 0.0 };
        let ds = match st.prev {
            Some(p) if still_cursor != Some(true) => ((p[0] - c[0]).powi(2) + (p[1] - c[1]).powi(2) + up * (p[2] - c[2]).powi(2)).sqrt(),
            _ => 0.0,
        };
        st.prev = Some(c);
        // the cursor reports a move every few frames: frames between moves are not rest
        st.still = if ds > 0.5 { 0.0 } else { st.still + dt };
        let resting = st.still > 0.2;
        let amount = s * if resting { RATE * dt } else { PASS * ds / r };
        // whichever is more: a quick stroke paints by its length, a slow one or a rub in place by time
        let tint = s * (PAINT_RATE * dt).max(PAINT_PASS * ds / r);
        (amount, tint, std::mem::take(&mut st.allow), st.allow_of)
    };
    let mut stopped = false;
    let band = r + 64.0;
    // decided before the edit is made, so what goes to the other editors of a shared map is already masked
    let walls = (ui.walls && !wall).then(|| {
        let from = world.resource::<Stroke>().from.unwrap_or(c);
        (dab_walls(world, c, from, r, ui.mirror), from)
    });
    let walls = walls.as_ref().filter(|(w, _)| !w.is_empty()).map(|(w, f)| (w, *f));
    let (mid, centres, surf, reaches) = if wall {
        world.resource_scope(|_, t: Mut<Terrain>| sheet_reach(&t, under, c, r))
    } else {
        world.resource_scope(|_, mut t: Mut<Terrain>| brush_reach(&mut t, under, c, r, band, ui.mirror, walls, &before))
    };
    let mut paint_to = std::mem::take(&mut world.resource_mut::<Stroke>().paint_to);
    let mut upgraded = if paint { world.resource::<Stroke>().upgraded_blends.clone() } else { HashMap::new() };
    let (pairs, extras, vfs, own_dir) = if paint {
        crate::paint::build(world);
        let (mut pairs, mut extras) = {
            let p = world.resource::<crate::paint::Palette>();
            (p.pairs.clone(), p.extras.clone())
        };
        let vfs = world.get_resource::<crate::assets::Lib>().map(|l| l.vfs.clone());
        let own_dir = crate::groundsel::map_own_dir(world, "").ok().map(|(_, d)| d);
        // prepare fresh blend files for any stale own blends reached by this dab before mutating Terrain,
        // so the triggering dab swaps the side and lands its painted alpha in one ordinary edit
        let candidates: Vec<String> = {
            let same_slot = |pair: &crate::paint::Pair, second: bool| -> bool {
                match (ui.swatch_mat.as_deref(), vfs.as_deref()) {
                    (Some(sm), Some(v)) => crate::paint::slot_matches_material(v, pair, second, sm, &pairs, &extras, own_dir.as_deref()),
                    _ => true,
                }
            };
            let t = world.resource::<Terrain>();
            let mut cands = Vec::new();
            for (&pi, reach) in surf.iter().zip(&reaches) {
                if !reach.iter().any(|&x| x) || paint_to.contains_key(&pi) {
                    continue;
                }
                let p = &t.patches[pi];
                let cand = match &ui.swatch {
                    Some(sw) => match crate::paint::plan_for(&pairs, &p.material, &p.alpha, sw, &[], &same_slot) {
                        crate::paint::Plan::Alpha(_) => Some(p.material.clone()),
                        crate::paint::Plan::Swap { mat, .. } => Some(mat),
                        crate::paint::Plan::Ask { .. } | crate::paint::Plan::No(_) => None,
                    },
                    None => Some(p.material.clone()),
                };
                if let Some(m) = cand {
                    if !cands.iter().any(|x: &String| x.eq_ignore_ascii_case(&m)) {
                        cands.push(m);
                    }
                }
            }
            cands
        };
        let mut any_upgraded = false;
        for cand in candidates {
            let norm = crate::vfs::normalize(&cand);
            if upgraded.contains_key(&norm) {
                continue;
            }
            match crate::paint::upgrade_stale_blend(world, &cand) {
                Ok(Some(new_mat)) => {
                    upgraded.insert(norm, Some(new_mat.clone()));
                    upgraded.insert(crate::vfs::normalize(&new_mat), None);
                    any_upgraded = true;
                }
                Ok(None) => {
                    upgraded.insert(norm, None);
                }
                Err(e) => {
                    crate::wlog!("краска: не обновить смесь {cand}: {e}");
                    upgraded.insert(norm, None);
                }
            }
        }
        world.resource_mut::<Stroke>().upgraded_blends = upgraded.clone();
        if any_upgraded {
            let p = world.resource::<crate::paint::Palette>();
            pairs = p.pairs.clone();
            extras = p.extras.clone();
        }
        (pairs, extras, vfs, own_dir)
    } else {
        (Vec::new(), Vec::new(), None, None)
    };
    let same_slot = |pair: &crate::paint::Pair, second: bool| -> bool {
        match (ui.swatch_mat.as_deref(), vfs.as_deref()) {
            (Some(sm), Some(v)) => crate::paint::slot_matches_material(v, pair, second, sm, &pairs, &extras, own_dir.as_deref()),
            _ => true,
        }
    };
    let mut ask: Option<(String, String)> = None;
    let mut ask_rim: Vec<V3> = Vec::new();
    let mut ask_at: Option<(u64, usize)> = None;
    let mut note: Option<String> = None;
    let mut make: BTreeSet<(String, String)> = BTreeSet::new();
    // the material a kept texture comes from, so its blend layer keeps that material's surface maps and tiling
    let mut keep_mat: HashMap<String, String> = HashMap::new();
    let no_blend = world.resource::<Stroke>().no_blend.clone();
    let mut lone = if paint { std::mem::take(&mut world.resource_mut::<Stroke>().lone) } else { HashMap::new() };
    if let (true, Some(v)) = (paint && ui.swatch.is_some(), vfs.as_deref()) {
        let t = world.resource::<Terrain>();
        for &pi in &surf {
            let m = &t.patches[pi].material;
            lone.entry(crate::vfs::normalize(m)).or_insert_with(|| crate::paint::lone_texture(v, &pairs, m));
        }
    }
    let touched = world.resource_scope(|_, mut t: Mut<Terrain>| {
        let mut changed = BTreeSet::new();
        if t.patches.len() != allow_of {
            allow.clear();
        }
        let ease = |rate: f64, w: f64| 1.0 - (-rate * dt * w).exp();
        let up = if wall { 1.0 } else { 0.0 };
        let near = |v: &V3| -> (f64, V3) {
            centres.iter().map(|(_, cc)| (((v[0] - cc[0]).powi(2) + (v[1] - cc[1]).powi(2) + up * (v[2] - cc[2]).powi(2)).sqrt(), *cc)).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap()
        };
        let fall = |d: f64| ui.falloff.w(d / r);
        for (&pi, reach) in surf.iter().zip(&reaches) {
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
                        ease(s / 100.0 * 8.0, fall(near(&p.pos[k]).0))
                    })
                    .collect();
                let full = taubin(&old, p.n);
                (0..old.len()).map(|k| old[k] + e[k] * (full[k] - old[k])).collect()
            } else {
                Vec::new()
            };
            // a square found by its box but out of the brush's reach is not planned: a swap would recolour all of it
            if paint && !reach.iter().any(|&x| x) {
                continue;
            }
            let to = match (&ui.swatch, paint) {
                (Some(sw), true) => match paint_to.get(&pi) {
                    Some(to) => *to,
                    None => {
                        let fresh = |m: &str| upgraded.get(&crate::vfs::normalize(m)).and_then(|x| x.clone());
                        // ground under one plain material: it moves to the blend of its texture and the swatch
                        if let Some(own) = lone.get(&crate::vfs::normalize(&p.material)).and_then(|x| x.clone()) {
                            if own == *sw {
                                paint_to.insert(pi, None);
                                continue;
                            }
                            let q = pairs.iter().find(|q| (q.a == own && q.b == *sw && same_slot(q, true)) || (q.b == own && q.a == *sw && same_slot(q, false)));
                            let Some(q) = q else {
                                if !no_blend.contains(&(own.clone(), sw.clone())) {
                                    keep_mat.entry(own.clone()).or_insert_with(|| p.material.clone());
                                    make.insert((own, sw.clone()));
                                } else {
                                    paint_to.insert(pi, None);
                                }
                                continue;
                            };
                            let first = q.a == own;
                            p.material = fresh(&q.mat).unwrap_or_else(|| q.mat.clone());
                            p.alpha.iter_mut().for_each(|a| *a = if first { 0.0 } else { 255.0 });
                            any = true;
                        }
                        let planned = match crate::paint::plan_for(&pairs, &p.material, &p.alpha, sw, &[], &same_slot) {
                            crate::paint::Plan::Alpha(to) => match fresh(&p.material) {
                                Some(mat) => crate::paint::Plan::Swap { mat, flip: false, to },
                                None => crate::paint::Plan::Alpha(to),
                            },
                            crate::paint::Plan::Swap { mat, flip, to } => crate::paint::Plan::Swap {
                                mat: fresh(&mat).unwrap_or(mat),
                                flip,
                                to,
                            },
                            other => other,
                        };
                        let to = match planned {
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
                                    ask_at = Some((p.solid, p.side));
                                }
                                ask.get_or_insert((a, b));
                                None
                            }
                            crate::paint::Plan::No(why) => match crate::paint::needs_blend_for(&pairs, &p.material, &p.alpha, sw, &[], &same_slot) {
                                // the blend is made after this dab; the face is planned again on the next one
                                Some(keep) if !no_blend.contains(&(keep.clone(), sw.clone())) => {
                                    make.insert((keep, sw.clone()));
                                    continue;
                                }
                                Some(_) => None,
                                None => {
                                    note.get_or_insert(why);
                                    None
                                }
                            },
                        };
                        paint_to.insert(pi, to);
                        to
                    }
                },
                (None, true) => {
                    let to = Some(if ui.paint_second { 255.0 } else { 0.0 });
                    if !paint_to.contains_key(&pi) {
                        if let Some(mat) = upgraded.get(&crate::vfs::normalize(&p.material)).and_then(|x| x.clone()) {
                            p.material = mat;
                            any = true;
                        }
                        paint_to.insert(pi, to);
                    }
                    to
                }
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
                let d = near(&v).0;
                let w = fall(d);
                if paint {
                    let to = to.unwrap_or(0.0);
                    let a = p.alpha[k];
                    let na = toward(a, to, tint * w);
                    if (na - a).abs() > 1e-9 {
                        p.alpha[k] = na;
                        any = true;
                    }
                    continue;
                }
                let z = v[2];
                // Shift-smoothing does not count against the limit; shaping after it measures from where the press
                // found the point and never takes a point already outside the limit further out
                let base = base_of(&before, pi, old.len(), k).unwrap_or(z);
                let lim = if shaping { limit(&mut allow, pi, (p.solid, p.side, old.len()), k, w) } else { f64::MAX };
                let dz = match brush {
                    Brush::Raise => amount * w,
                    Brush::Lower => -amount * w,
                    Brush::Noise => {
                        let scale = (r / 2.5).max(24.0);
                        let (x, y) = ui.mirror.fold(v[0], v[1], mid);
                        amount * w * (value_noise(x / scale, y / scale) * 2.0 - 1.0)
                    }
                    _ => 0.0,
                };
                let nz = match brush {
                    Brush::Raise | Brush::Lower | Brush::Noise => within(z, dz, base, lim),
                    Brush::Smooth => z + (neighbour_mean(&old, p.n, k) - z) * ease(s / 100.0 * 8.0, w),
                    Brush::Flatten => z + (flat_z - z) * ease(s / 100.0 * 6.0, w),
                    Brush::Blur => blurred[k],
                    Brush::Plateau => {
                        // toward the height the stroke began at, from the ground as the stroke found it; a stroke
                        // only ever brings the ground nearer to it, so going back over its own path changes nothing
                        let f = 1.0 - smooth(0.65, 1.0, d / r);
                        let goal = base + (flat_z - base) * f;
                        if (flat_z - goal).abs() < (flat_z - z).abs() { goal } else { z }
                    }
                    Brush::Paint | Brush::Auto | Brush::Ramp | Brush::Stamp | Brush::Trail | Brush::Erode => z,
                };
                // the hint is for the limit holding back the middle of the brush, not its rim
                if shaping && w > 0.8 && dz.abs() > 1e-6 && (nz - (z + dz)).abs() > dz.abs() * 0.5 {
                    stopped = true;
                }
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
            // seam closing reaches only patches that touch a changed one (shared edges, T-junctions)
            let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
            for &pi in &changed {
                let p = &t.patches[pi];
                for a in 0..2 {
                    lo[a] = lo[a].min(p.lo[a] - 1.0);
                    hi[a] = hi[a].max(p.hi[a] + 1.0);
                }
            }
            let snap: HashMap<usize, Vec<V3>> = t
                .patches
                .iter()
                .enumerate()
                .filter(|(pi, p)| !before.contains_key(pi) && p.lo[0] <= hi[0] && p.hi[0] >= lo[0] && p.lo[1] <= hi[1] && p.hi[1] >= lo[1])
                .map(|(pi, p)| (pi, p.pos.clone()))
                .collect();
            let touched = t.close_seams(&changed);
            note_seams(&mut before, snap, &touched);
            touched
        }
    });
    {
        let mut st = world.resource_mut::<Stroke>();
        st.lone = lone;
        st.paint_to = paint_to;
        st.allow = allow;
    }
    // said again every dab the cap holds the brush, so it stays by the cursor while the press goes on
    if stopped {
        let more = match brush {
            Brush::Raise => "поднять выше",
            Brush::Lower => "опустить ниже",
            _ => "продолжить",
        };
        world.resource_mut::<UiState>().terrain.wheel_said = Some((format!("Здесь предел одного нажатия. Отпустите кнопку и нажмите снова, чтобы {more}"), Instant::now()));
    }
    for (keep, with) in make {
        if let Err(e) = crate::paint::make_blend_from(world, &keep, keep_mat.get(&keep).map(String::as_str), &with, ui.swatch_mat.as_deref()) {
            world.resource_mut::<Stroke>().no_blend.insert((keep, with));
            note = Some(e);
        }
    }
    if paint && ui.swatch.is_some() {
        let mut u = world.resource_mut::<UiState>();
        if ask.is_some() && u.terrain.ask.is_none() {
            u.terrain.ask = ask;
            u.terrain.ask_rim = ask_rim;
            u.terrain.ask_at = ask_at;
        }
        if note.is_some() {
            u.terrain.note = note;
        }
    }
    world.resource_mut::<Stroke>().before = before;
    if touched.is_empty() {
        if paint && ui.swatch.is_none() {
            // without a swatch the stroke shows the second texture, and a fresh map is already all of it
            world.resource_mut::<UiState>().terrain.wheel_said = Some(("Выберите цвет в палитре справа".into(), Instant::now()));
        }
        return;
    }
    if paint {
        let n = world.resource::<Terrain>().patches.len();
        let mut st = world.resource_mut::<Stroke>();
        if st.painted.is_empty() {
            st.painted_of = n;
        }
        st.painted.extend(touched.iter().copied());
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
    let label = stroke_label(world);
    write_as(world, touched, id, label);
}

/// The changed patches (shape, alpha, material) written into their brushes as one undo step `id`.
pub fn write_as(world: &mut World, touched: &BTreeSet<usize>, id: Option<u64>, label: &str) {
    let solids = terrain_solids(world, touched);
    if let Err(e) = crate::editor::apply_mixed_stroke(world, label, Vec::new(), solids, id) {
        crate::wlog!("рельеф: {e}");
    }
}

/// The brush texts of the ground squares `touched` as the terrain now has them, not yet written: a change that
/// writes them with others in one step, or not at all.
pub fn terrain_solids(world: &mut World, touched: &BTreeSet<usize>) -> Vec<(u64, Option<String>, crate::doc::SolidOwner)> {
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
    let solids: Vec<_> = {
        use rayon::prelude::*;
        let t = world.resource::<Terrain>();
        let ed = world.resource::<Editor>();
        let vfs = world.resource::<crate::assets::Lib>().vfs.clone();
        let keep = |o: &str, n: &str| crate::paint::keep_factor(&vfs, o, n);
        // each brush text is rewritten whole per patch: a long river touches dozens of them
        let jobs: Vec<(u64, &Vec<usize>, &str, &crate::doc::SolidOwner)> =
            by_solid.iter().filter_map(|(sid, list)| Some((*sid, list, ed.doc.solid(*sid)?, ed.doc.solid_owner(*sid)?))).collect();
        jobs.into_par_iter()
            .map(|(sid, list, text, owner)| {
                let mut text = text.to_string();
                for &pi in list {
                    let p = &t.patches[pi];
                    if crate::disp_make::side_power(&text, p.side) != Some(p.power) {
                        match crate::disp_make::rewrite_disp(&text, p) {
                            Some(x) => text = x,
                            None => crate::wlog!("рельеф: не переписать квадрат {} стороны {}", p.solid, p.side),
                        }
                    }
                    text = write_patch(&text, p);
                    text = crate::paint::set_material_sized(&text, p.side, &p.material, keep);
                }
                (sid, Some(text), owner.clone())
            })
            .collect()
    };
    solids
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
pub(crate) fn finish(world: &mut World) {
    let label = stroke_label(world);
    let (id, before, painted, same_ground) = {
        let mut s = world.resource_mut::<Stroke>();
        s.allow = HashMap::new();
        s.feet = HashMap::new();
        let n = s.painted_of;
        (s.id.take(), std::mem::take(&mut s.before), std::mem::take(&mut s.painted), n)
    };
    match world.get_resource_mut::<Terrain>() {
        Some(mut t) => t.busy = false,
        None => return,
    }
    // the stroke's own step takes the stitching; a rebuilt patch list no longer has the squares it names
    if !painted.is_empty() && world.resource::<UiState>().terrain.seams && world.resource::<Terrain>().patches.len() == same_ground {
        crate::seams::run(world, &painted, &painted, id, label);
    }
    let follow = world.resource::<UiState>().terrain.follow;
    if follow && !before.is_empty() {
        follow_ground(world, &before, id, label);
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
            // a record from other ground names patches this one may not have
            let Some(p) = t.patches.get(pi) else { continue };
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
                let Some(p) = t.patches.get(pi) else { continue };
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
pub(crate) struct BrushRing;

/// The dark band under the brush ring: a bright line alone vanishes on snow, a dark one on rock in shadow.
#[derive(Default, Reflect, GizmoConfigGroup)]
pub(crate) struct BrushShade;

/// Line widths in logical pixels; gizmo widths are physical pixels, so `ring_width` scales them with the window.
const RING_W: f32 = 2.5;
const SHADE_W: f32 = 6.0;
const SHADE: Color = Color::srgba(0.04, 0.03, 0.02, 0.72);

fn ring_width(win: Query<&Window, With<bevy::window::PrimaryWindow>>, mut store: ResMut<GizmoConfigStore>) {
    let s = win.iter().next().map_or(1.0, |w| w.scale_factor());
    let (c, _) = store.config_mut::<BrushRing>();
    if (c.line.width - RING_W * s).abs() > 1e-3 {
        c.line.width = RING_W * s;
    }
    let (c, _) = store.config_mut::<BrushShade>();
    if (c.line.width - SHADE_W * s).abs() > 1e-3 {
        c.line.width = SHADE_W * s;
    }
}

/// A line drawn bright over a dark band, readable on light and dark ground alike.
pub(crate) fn two_tone(g: &mut Gizmos<BrushRing>, shade: &mut Gizmos<BrushShade>, pts: Vec<Vec3>, col: Color) {
    shade.linestrip(pts.iter().copied(), SHADE.with_alpha(SHADE.alpha() * col.alpha()));
    g.linestrip(pts, col);
}

/// [x0, y0, x1, y1] of the square the paint question is about, for the report.
pub fn rim_box(rim: &[V3]) -> Option<[f64; 4]> {
    (!rim.is_empty()).then(|| rim.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, v| [b[0].min(v[0]), b[1].min(v[1]), b[2].max(v[0]), b[3].max(v[1])]))
}

/// The patch's outer vertices in order around it, closed.
pub(crate) fn rim(p: &Patch) -> Vec<V3> {
    let n = p.n;
    let mut k: Vec<usize> = (0..n).collect();
    k.extend((1..n).map(|r| r * n + n - 1));
    k.extend((0..n - 1).rev().map(|c| (n - 1) * n + c));
    k.extend((0..n - 1).rev().map(|r| r * n));
    k.into_iter().map(|i| p.pos[i]).collect()
}

/// The brush circle laid on the ground, with a dashed one where its strength halves.
#[allow(clippy::too_many_arguments)]
fn ring(
    ui: Option<Res<UiState>>,
    stroke: Res<Stroke>,
    t: Option<Res<Terrain>>,
    shapes: Option<Res<crate::shapes::Shapes>>,
    brushes: Option<Res<crate::brushes::Brushes>>,
    ed: Option<Res<Editor>>,
    mut g: Gizmos<BrushRing>,
    mut shade: Gizmos<BrushShade>,
) {
    let (Some(ui), Some(t)) = (ui, t) else { return };
    if ui.tool != crate::ui::Tool::Terrain {
        return;
    }
    let warn = Color::srgb(1.0, 0.55, 0.2);
    if ui.terrain.ask.is_some() && !ui.terrain.ask_rim.is_empty() {
        for lift in [3.0, 10.0] {
            g.linestrip(crate::wallpaint::lift(&t, &ui.terrain.ask_rim, lift).into_iter().map(|v| Vec3::from_array(to_bevy(v))), warn);
        }
    }
    if ui.terrain.brush == Brush::Paint {
        for s in &ui.terrain.seam_open {
            two_tone(&mut g, &mut shade, crate::wallpaint::lift(&t, s, 4.0).into_iter().map(|v| Vec3::from_array(to_bevy(v))).collect(), warn);
        }
        // the square the card shows: always when pinned, and while the cursor is off the ground
        if let Some(sq) = ui.terrain.square.as_ref().filter(|s| s.pinned || stroke.at.is_none()) {
            let col = if sq.pinned { Color::srgb(0.35, 0.8, 1.0) } else { Color::srgba(0.35, 0.8, 1.0, 0.6) };
            two_tone(&mut g, &mut shade, crate::wallpaint::lift(&t, &sq.rim, 6.0).into_iter().map(|v| Vec3::from_array(to_bevy(v))).collect(), col);
        }
    }
    let Some(c) = stroke.at else { return };
    // a ditch being led draws its own edges
    if matches!(ui.terrain.brush, Brush::Ramp | Brush::Trail) || shapes.is_some_and(|s| s.leading()) {
        return;
    }
    let r = ui.terrain.radius as f64;
    let col = if matches!(ui.terrain.brush, Brush::Paint | Brush::Auto) { Color::srgb(0.45, 0.75, 1.0) } else { Color::srgb(1.0, 0.82, 0.35) };
    // on paint over a block the circle lies flat on the wall, just off it
    if let Some(p) = ui.terrain.last_at.and_then(|(i, _)| t.patches.get(i)).filter(|p| p.sheet && ui.terrain.brush == Brush::Paint) {
        let n = crate::brush::normalize3(p.normal);
        let a = crate::brush::normalize3(if n[2].abs() < 0.9 { [-n[1], n[0], 0.0] } else { [1.0, 0.0, 0.0] });
        let b = [n[1] * a[2] - n[2] * a[1], n[2] * a[0] - n[0] * a[2], n[0] * a[1] - n[1] * a[0]];
        let at = |rr: f64, k: usize, of: usize| {
            let ang = k as f64 / of as f64 * std::f64::consts::TAU;
            let (x, y) = (rr * ang.cos(), rr * ang.sin());
            Vec3::from_array(to_bevy([c[0] + a[0] * x + b[0] * y + n[0] * 3.0, c[1] + a[1] * x + b[1] * y + n[1] * 3.0, c[2] + a[2] * x + b[2] * y + n[2] * 3.0]))
        };
        let half = (1..100).map(|k| k as f64 / 100.0).find(|&x| ui.terrain.falloff.w(x) <= 0.5).unwrap_or(1.0);
        two_tone(&mut g, &mut shade, (0..=72).map(|k| at(r, k, 72)).collect(), col);
        for k in (0..72).step_by(2) {
            two_tone(&mut g, &mut shade, vec![at(r * half, k, 72), at(r * half, k + 1, 72)], col.with_alpha(0.85 * col.alpha()));
        }
        let tip = Vec3::from_array(to_bevy([c[0] + n[0] * 3.0, c[1] + n[1] * 3.0, c[2] + n[2] * 3.0]));
        two_tone(&mut g, &mut shade, vec![tip, tip + Vec3::from_array(to_bevy(n)) * 24.0], col);
        return;
    }
    // the inner ring sits where the chosen falloff halves the strength
    let half = (1..100).map(|k| k as f64 / 100.0).find(|&x| ui.terrain.falloff.w(x) <= 0.5).unwrap_or(1.0);
    let mirrored = ui.terrain.mirror != Mirror::Off && !matches!(ui.terrain.brush, Brush::Stamp | Brush::Auto | Brush::Erode);
    let mid = if mirrored { ground_mid(&t) } else { None };
    let copies = match mid {
        Some(m) => ui.terrain.mirror.copies(c[0], c[1], m),
        None => vec![[c[0], c[1]]],
    };
    // the part of the circle behind a block, as seen from where the press began (or the brush, before it), dimmed
    let walls = match (&brushes, ui.terrain.walls) {
        (Some(b), true) => {
            let from = stroke.from.filter(|_| stroke.id.is_some()).unwrap_or(c);
            let lo = [(c[0] - r).min(from[0]), (c[1] - r).min(from[1])];
            let hi = [(c[0] + r).max(from[0]), (c[1] + r).max(from[1])];
            Some((crate::blockwall::gather_from(b, ed.as_deref(), lo, hi, &mut HashMap::new()), from)).filter(|(w, _)| !w.is_empty())
        }
        _ => None,
    };
    for (i, q) in copies.iter().enumerate() {
        let cz = if i == 0 { c[2] } else { t.height_at(q[0], q[1], c[2]).unwrap_or(c[2]) };
        let col = if i == 0 { col } else { col.with_alpha(0.6) };
        let n = 72;
        let ground = |rr: f64, k: usize| {
            let ang = k as f64 / n as f64 * std::f64::consts::TAU;
            let (x, y) = (q[0] + rr * ang.cos(), q[1] + rr * ang.sin());
            [x, y, t.height_at(x, y, cz).unwrap_or(cz)]
        };
        let on_ground = |rr: f64, k: usize| {
            let p = ground(rr, k);
            Vec3::from_array(to_bevy([p[0], p[1], p[2] + 3.0]))
        };
        match (&walls, i) {
            (Some((w, from)), 0) => {
                let open: Vec<bool> = (0..=n).map(|k| w.open(*from, ground(r, k))).collect();
                let mut k = 0;
                while k < n {
                    let mut e = k + 1;
                    while e < n && open[e] == open[k] {
                        e += 1;
                    }
                    let pts: Vec<Vec3> = (k..=e).map(|j| on_ground(r, j)).collect();
                    two_tone(&mut g, &mut shade, pts, if open[k] { col } else { col.with_alpha(0.25 * col.alpha()) });
                    k = e;
                }
            }
            _ => two_tone(&mut g, &mut shade, (0..=n).map(|k| on_ground(r, k)).collect(), col),
        }
        // the inner ring dashed rather than faint: a faint line is the first to vanish on light ground
        for k in (0..n).step_by(2) {
            two_tone(&mut g, &mut shade, vec![on_ground(r * half, k), on_ground(r * half, k + 1)], col.with_alpha(0.85 * col.alpha()));
        }
        let top = Vec3::from_array(to_bevy([q[0], q[1], cz + 3.0]));
        two_tone(&mut g, &mut shade, vec![top, top + Vec3::Y * 24.0], col);
    }
    // the mirror line(s) on the ground near the brush
    if let Some(m) = mid {
        let axis = Color::srgb(0.75, 0.55, 1.0);
        let span = (r * 4.0).max(1024.0);
        let mut lines: Vec<([f64; 2], [f64; 2])> = Vec::new();
        if matches!(ui.terrain.mirror, Mirror::X | Mirror::Both) {
            lines.push(([m[0], c[1] - span], [m[0], c[1] + span]));
        }
        if matches!(ui.terrain.mirror, Mirror::Y | Mirror::Both) {
            lines.push(([c[0] - span, m[1]], [c[0] + span, m[1]]));
        }
        for (a, b) in lines {
            let n = 64;
            let pts: Vec<Vec3> = (0..=n)
                .map(|k| {
                    let f = k as f64 / n as f64;
                    let (x, y) = (a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f);
                    let z = t.height_at(x, y, c[2]).unwrap_or(c[2]);
                    Vec3::from_array(to_bevy([x, y, z + 4.0]))
                })
                .collect();
            g.linestrip(pts, axis);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stroke_held_over_a_map_change_is_forgotten() {
        let mut w = World::new();
        let mut s = Stroke::default();
        s.id = Some(3);
        s.before.insert(5, Vec::new());
        s.map = 1;
        w.insert_resource(s);
        map_replaced(&mut w);
        let s = w.resource::<Stroke>();
        assert!(s.id.is_none() && s.before.is_empty() && s.allow.is_empty());
    }

    #[test]
    fn the_old_grounds_patch_numbers_are_not_read_on_new_ground() {
        let mut w = World::new();
        // the new map has no ground; the record names patch 5 of the old one
        w.init_resource::<Terrain>();
        w.init_resource::<Ents>();
        let bvh = std::sync::Arc::new(crate::pick::Bvh::new(Vec::new()));
        let doc = crate::doc::Doc::from_text("m.vmf".into(), "world\n{\n\t\"id\" \"1\"\n}\n".into()).unwrap();
        w.insert_resource(Editor {
            doc, world_bvh: bvh.clone(), water_bvh: bvh, revision: 0, saved_revision: 0,
            touched: Default::default(), found: Default::default(),
        });
        let before: HashMap<usize, Vec<V3>> = [(5, vec![[0.0; 3]])].into_iter().collect();
        follow_ground(&mut w, &before, Some(1), "Рельеф");
    }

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

    /// One press on a row of points, brush radius 100, «Поднять» at strength 35: the per-point cap as `dab` keeps it.
    fn press(centres: &[f64], amount: f64) -> Vec<f64> {
        let xs: Vec<f64> = (-200..=1200).step_by(4).map(f64::from).collect();
        let (base, mut z, mut allow) = (vec![0.0; xs.len()], vec![0.0; xs.len()], vec![0.0; xs.len()]);
        for &c in centres {
            for k in 0..xs.len() {
                let w = super::Falloff::Smooth.w((xs[k] - c).abs() / 100.0);
                allow[k] = f64::max(allow[k], super::HOLD_CAP * w);
                z[k] = super::within(z[k], amount * w, base[k], allow[k]);
            }
        }
        z
    }

    #[test]
    fn one_press_moves_a_point_at_most_the_cap() {
        let cap = super::HOLD_CAP + 1e-9;
        // held in place: a smooth bump whose top stops at the cap
        let held = press(&[0.0; 2000], 2.0);
        assert!((held[50] - super::HOLD_CAP).abs() < 1e-6, "centre {}", held[50]);
        assert!(held.iter().all(|&z| z <= cap));
        assert!(held[50 + 13] < held[50 + 12] && held[50 + 12] < held[50], "the bump keeps the brush's falloff");
        // a slow drift in steps just over a quarter radius, resting at each: no point past the cap
        let drift: Vec<f64> = (0..30).flat_map(|i| std::iter::repeat_n(i as f64 * 26.0, 200)).collect();
        assert!(press(&drift, 2.0).iter().all(|&z| z <= cap));
        // a long quick stroke: the middle of it is even, at the cap
        let stroke: Vec<f64> = (0..=1000).map(f64::from).collect();
        let z = press(&stroke, 144.0 / 100.0);
        let mid = &z[150..=250];
        assert!(mid.iter().all(|&h| h > super::HOLD_CAP - 1e-6 && h <= cap), "{:?}", &mid[..4]);
    }

    #[test]
    fn a_record_that_no_longer_fits_its_patch_starts_again() {
        let mut allow = std::collections::HashMap::new();
        assert_eq!(super::limit(&mut allow, 0, (7, 1, 25), 24, 1.0), super::HOLD_CAP);
        // the patch refined (25 -> 81 vertices) or replaced by another face during the press
        assert_eq!(super::limit(&mut allow, 0, (7, 1, 81), 80, 0.5), super::HOLD_CAP * 0.5);
        assert_eq!(super::limit(&mut allow, 0, (9, 1, 81), 3, 0.25), super::HOLD_CAP * 0.25);
        // a vertex past the record gives no room rather than a panic
        assert_eq!(super::limit(&mut allow, 0, (9, 1, 81), 500, 1.0), 0.0);
        let mut before = std::collections::HashMap::new();
        before.insert(0, vec![[0.0, 0.0, 5.0]; 25]);
        assert_eq!(super::base_of(&before, 0, 25, 3), Some(5.0));
        assert_eq!(super::base_of(&before, 0, 81, 3), None);
    }

    #[test]
    fn a_seam_moved_by_its_neighbour_keeps_where_the_press_found_it() {
        // patch 1 shares a seam with patch 0; closing the seam lifted its border vertex to 30 before the brush came
        let mut before = std::collections::HashMap::new();
        before.insert(0, vec![[0.0, 0.0, 0.0]; 4]);
        let mut snap = std::collections::HashMap::new();
        snap.insert(1, vec![[0.0, 0.0, 0.0]; 4]);
        snap.insert(2, vec![[0.0, 0.0, 0.0]; 4]);
        super::note_seams(&mut before, snap, &[0, 1].into_iter().collect());
        assert!(before.contains_key(&1) && !before.contains_key(&2), "only the patches the seam closing moved");
        let base = super::base_of(&before, 1, 4, 0).unwrap();
        assert_eq!(super::within(30.0, super::HOLD_CAP, base, super::HOLD_CAP), super::HOLD_CAP);
    }

    #[test]
    fn shaping_after_smoothing_never_goes_further_out() {
        // smoothing during the press took the point to 60, past the limit of 48 from 0
        assert_eq!(super::within(60.0, 5.0, 0.0, 48.0), 60.0);
        assert_eq!(super::within(60.0, -5.0, 0.0, 48.0), 55.0);
        assert_eq!(super::within(-60.0, -5.0, 0.0, 48.0), -60.0);
        assert_eq!(super::within(-60.0, 20.0, 0.0, 48.0), -40.0);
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
