//! Game-light view of the 3D viewport: flat editor light, a fast real-time approximation of the
//! map's lights, and the light of the last compiled map (litbake.rs).
//!
//! The main camera carries an `AmbientLight` with alpha −1 as the "game light" flag for wf.wgsl; its
//! rgb carry the mode, the light-level overlay and the "not baked" hatching. Everything else the shader
//! needs sits in one storage buffer shared by all map materials (layout in `Header`).

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant, SystemTime};

use bevy::asset::{RenderAssetUsages, uuid_handle};
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::light::{DirectionalLightShadowMap, PointLightShadowMap};
use bevy::mesh::{Indices, MeshTag, VertexAttributeValues};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat, TextureViewDescriptor, TextureViewDimension};
use bevy::render::storage::ShaderBuffer;

use crate::MainCam;
use crate::assets::Lib;
use crate::brushes::WorldChunk;
use crate::editor::{EntRoot, Ents, Kind, WorldPart};
use crate::litbake::{self, Baked, DocLight, MeshIn, PROP_REC, bv};
use crate::pick::Bvh;
use crate::render::WfMaterial;

pub const BUFFER: Handle<ShaderBuffer> = uuid_handle!("6f3c2a1e-9b7d-4c55-8e21-3a0f6b9d7c14");
pub const ATLAS: Handle<Image> = uuid_handle!("2d8e4b90-1c3f-4a77-b6e5-91c0d2f4a835");

const HEADER: usize = 36;
const LIGHT_REC: usize = 20;
const GRID_CELL: f32 = 384.0;
/// Sky cover cell. 32 took a big map 0.6-0.75 s to cover instead of 0.1-0.2, and the underside layer already keeps
/// an attic dark at 64.
const SKY_CELL: f32 = 64.0;
const SKY_MAX_CELLS: f32 = 1.0e6;
/// Air under a cell's top solid that makes it a roof: anything under its underside is covered, however close.
const UNDER_AIR: f32 = 2.0;
/// A world part is cut along the build's faces once its mesh has held still this long.
const FRESH: Duration = Duration::from_millis(300);

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Mode {
    #[default]
    Flat,
    Fast,
    Baked,
}

impl Mode {
    pub fn label(self) -> &'static str {
        match self {
            Mode::Flat => "Ровный свет",
            Mode::Fast => "Как в игре (быстро)",
            Mode::Baked => "Как в игре (запечённый)",
        }
    }
    fn code(self) -> f32 {
        match self {
            Mode::Flat => 0.0,
            Mode::Baked => 1.0,
            Mode::Fast => 2.0,
        }
    }
}

/// Shadowed lights near the camera and the moon's shadow, by quality step.
pub const QUALITY: [(&str, usize, bool); 4] = [("без теней", 0, false), ("низкое", 0, true), ("среднее", 4, true), ("высокое", 12, true)];

pub struct SkyGrid {
    cell: f32,
    x0: f32,
    z0: f32,
    w: usize,
    h: usize,
    top: Vec<f32>,
    /// The underside of the cell's top solid when there is air under it (a roof, a ceiling), else -inf.
    under: Vec<f32>,
}

impl SkyGrid {
    /// 0 under a roof or overhang, 1 under open sky; wf.wgsl `sky_open`. `up` is the surface normal's up part:
    /// see `sky_slack`.
    pub fn open(&self, p: Vec3, up: f32) -> f32 {
        let gx = ((p.x - self.x0) / self.cell).floor();
        let gz = ((p.z - self.z0) / self.cell).floor();
        if gx < 0.0 || gz < 0.0 || gx >= self.w as f32 || gz >= self.h as f32 {
            return 1.0;
        }
        let i = gz as usize * self.w + gx as usize;
        if p.y < self.top[i] - sky_slack(up) || p.y < self.under[i] { 0.0 } else { 1.0 }
    }
}

/// How far under a cell's highest surface a point must be to count as covered. Ground and floors need room for
/// the bumps of the cell they lie in. A wall must not get that much: a built ceiling's top is one unit under the
/// wall tops and its underside nine, and 24 would light a band of every inner wall right under the ceiling.
/// Under a roof the cell's underside decides instead (`SkyGrid::under`). Kept in step with wf.wgsl `sky_open`.
pub fn sky_slack(up: f32) -> f32 {
    4.0 + 20.0 * up.abs().min(1.0)
}

/// Where the fast view asks whether a surface sees the sky: a little way out from it sideways, so a wall under the
/// eaves still faces the open sky. Not upwards: a floor under a low roof (an attic by its eaves) would come out
/// over the roof. Kept in step with wf.wgsl `fast_light`.
pub fn sky_probe(p: Vec3, n: Vec3) -> Vec3 {
    p + Vec3::new(n.x, 0.0, n.z) * 64.0
}

#[derive(Default, Clone)]
pub struct BakeStats {
    pub luxels: usize,
    pub pages: usize,
    pub baked_area: f32,
    pub unbaked_area: f32,
    pub unbaked_faces: usize,
    pub props_changed: usize,
    pub lights_changed: usize,
    pub cut_ms: f32,
    pub meshes_cut: usize,
    pub meshes_left: usize,
    pub tris_in: usize,
    pub tris_out: usize,
}

/// A build reading belongs to one loaded map and one file version; anything else is stale.
type BakeFor = (Option<Instant>, PathBuf, Option<SystemTime>);

/// Sky cover belongs to one loaded map, world geometry and set of roofing props. Edits that change
/// neither (moon, fog, sky, light settings) keep the cover.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct SkyFor {
    map: Option<Instant>,
    roofs: u64,
    world: usize,
}

fn sky_for(world: &World) -> SkyFor {
    let ed = world.resource::<crate::editor::Editor>();
    let l = world.resource::<Lit>();
    // props change only through `Ents`: sculpting and painting bump the revision every dab, not this
    let ents = world.resource_ref::<Ents>();
    let at = ents.last_changed().get() as u64;
    let roofs = {
        let mut cache = l.roof_sig.lock().unwrap();
        match *cache {
            Some((t, sig)) if t == at => sig,
            _ => {
                let sig = roof_sig(&ents);
                *cache = Some((at, sig));
                sig
            }
        }
    };
    SkyFor { map: l.loaded_at, roofs, world: Arc::as_ptr(&ed.world_bvh) as usize }
}

/// A prop big enough to roof the ground; foliage lets the sky through.
fn is_roof(p: &crate::editor::PickInfo) -> Option<&String> {
    let m = p.model.as_ref()?;
    let s = m.to_ascii_lowercase();
    if ["tree", "bush", "foliage", "grass", "plant", "fern", "shrub", "leaf", "flower", "reed", "hedge"].iter().any(|k| s.contains(k)) {
        return None;
    }
    let size = p.hi - p.lo;
    (size.x >= 96.0 && size.z >= 96.0 && size.y >= 72.0).then_some(m)
}

fn roof_sig(ents: &Ents) -> u64 {
    use std::hash::{Hash, Hasher};
    // order-independent: a sum of per-prop hashes
    ents.pick
        .iter()
        .filter_map(|(id, p)| is_roof(p).map(|m| (id, m, p)))
        .map(|(id, m, p)| {
            let mut h = std::collections::hash_map::DefaultHasher::new();
            id.hash(&mut h);
            m.hash(&mut h);
            for v in p.world_from_local.to_cols_array() {
                v.to_bits().hash(&mut h);
            }
            h.finish()
        })
        .fold(0u64, |a, b| a.wrapping_add(b))
}

#[derive(Resource)]
pub struct Lit {
    pub mode: Mode,
    pub want: Option<Mode>,
    pub overlay: bool,
    pub hatch: bool,
    pub quality: usize,
    pub bsp: Option<PathBuf>,
    pub bake: Option<Arc<Baked>>,
    /// Reading a build, for the map loaded at that time and that file with its time stamp.
    job: Option<(Mutex<mpsc::Receiver<Result<Baked, String>>>, BakeFor)>,
    pub error: Option<String>,
    pub stats: BakeStats,
    /// Meshes this module made, so a mesh brushes.rs or the terrain tool rebuilds is noticed and cut again.
    made: HashSet<AssetId<Mesh>>,
    /// The uncut mesh of each world part, put back when another build's light arrives.
    orig: HashMap<Entity, Handle<Mesh>>,
    /// Each world part's mesh and since when it has had it, for [`FRESH`].
    fresh: HashMap<Entity, (AssetId<Mesh>, Instant)>,
    /// Parts with nothing left after the cut (only degenerate triangles), hidden in the build's light only.
    hidden: HashSet<Entity>,
    /// When the build on disk was last compared with the one shown.
    bsp_checked: Option<Instant>,
    /// A build file that failed to read, with its time stamp; tried again once it changes.
    failed: Option<(PathBuf, Option<SystemTime>)>,
    mat_names: HashMap<AssetId<WfMaterial>, String>,
    pub lights: Vec<DocLight>,
    pub sun: Option<litbake::DocSun>,
    pub sky: Option<Arc<SkyGrid>>,
    sky_job: Option<(Mutex<mpsc::Receiver<SkyGrid>>, SkyFor)>,
    /// What the shown cover was computed from.
    sky_for: Option<SkyFor>,
    /// Roof signature of a document revision, so it is hashed once per edit, not every frame.
    roof_sig: Mutex<Option<(u64, u64)>>,
    buffer_rev: Option<u64>,
    buffer_dirty: bool,
    last_edit: Option<Instant>,
    prop_tags: HashMap<u64, u32>,
    pub records: Vec<f32>,
    /// The map was edited after the build shown: blocks and ground show the light of their old shape.
    pub edited_since_build: bool,
    doc_saved: Option<SystemTime>,
    props_for: Option<PropsFor>,
    props_job: Option<(Mutex<mpsc::Receiver<PropsDone>>, PropsFor)>,
    /// `$illumposition` of each model read so far; a model file is read once.
    illum: HashMap<String, Option<Vec3>>,
    /// The content the cache was read from: other packs may hold another file under the same name.
    illum_vfs: usize,
    pub loaded_at: Option<Instant>,
    /// HDR exposure the engine's auto exposure would settle on, and its allowed range.
    pub exposure: f32,
    exposure_range: (f32, f32),
    exposure_aim: f32,
    exposure_probe: Option<(Vec3, Instant)>,
    /// The light on a player at the camera, being traced off the frame: it ray-casts every lamp in reach.
    /// The probe in flight and the view it was started for: kept across view changes, so there is never more
    /// than one; a result for an earlier view is dropped.
    exposure_job: Option<(Mutex<mpsc::Receiver<Option<f32>>>, u64)>,
    exposure_view: u64,
    /// Lamps allowed a shadow when the quality's count made frames too slow; see [`shadow_cap`].
    pub shadow_cap: Option<usize>,
    cap_for: Option<(usize, Option<Instant>)>,
    cap_held: (usize, Option<Instant>),
    /// A cut on trial: the cap before it, the median frame before it, when it was made.
    cap_probe: Option<(Option<usize>, f32, Instant)>,
    cap_cool: Option<Instant>,
    cap_raise: Option<Instant>,
    /// «Светлее, чтобы работать»: the view lifts a dark scene by itself; not the game's picture.
    pub brighter: bool,
    /// The far clip the view shows now, Source units.
    pub farz: Option<f32>,
    /// The far clip the map sets, in the light buffer whether or not the view shows it.
    map_farz: Option<f32>,
    /// The exposure range of the game, before «Светлее» widens it.
    exposure_base: (f32, f32),
    /// No lamp and no light_environment: the engine finds no world lights and draws the map fullbright.
    pub unlit: bool,
    /// Editor-only material preview look (ordinary stock Source vs DX12-mod PBR approximation).
    pub material_preview: crate::material::MaterialPreview,
}

impl Default for Lit {
    fn default() -> Self {
        let want = match std::env::var("WF_LIGHT_MODE").ok().as_deref() {
            Some("fast") => Some(Mode::Fast),
            Some("baked") => Some(Mode::Baked),
            _ => None,
        };
        Lit {
            mode: Mode::Flat,
            want,
            overlay: false,
            hatch: true,
            // moon shadows only: every shadowed lamp is six more views, and on a big map four of them take a
            // frame from 5 to 18 ms; a map with its own weather opens in this view
            quality: std::env::var("WF_LIGHT_QUALITY").ok().and_then(|v| v.parse().ok()).unwrap_or(1),
            bsp: None,
            bake: None,
            job: None,
            error: None,
            stats: BakeStats::default(),
            made: HashSet::new(),
            orig: HashMap::new(),
            fresh: HashMap::new(),
            hidden: HashSet::new(),
            bsp_checked: None,
            failed: None,
            mat_names: HashMap::new(),
            lights: Vec::new(),
            sun: None,
            sky: None,
            sky_job: None,
            sky_for: None,
            roof_sig: Mutex::new(None),
            buffer_rev: None,
            buffer_dirty: true,
            last_edit: None,
            prop_tags: HashMap::new(),
            records: Vec::new(),
            edited_since_build: false,
            doc_saved: None,
            props_for: None,
            props_job: None,
            illum: HashMap::new(),
            illum_vfs: 0,
            loaded_at: None,
            exposure: 1.0,
            exposure_range: TONEMAP_DEFAULT,
            exposure_aim: 1.0,
            exposure_probe: None,
            exposure_job: None,
            exposure_view: 0,
            shadow_cap: None,
            cap_for: None,
            cap_held: (0, None),
            cap_probe: None,
            cap_cool: None,
            cap_raise: None,
            brighter: false,
            farz: None,
            map_farz: None,
            exposure_base: TONEMAP_DEFAULT,
            unlit: false,
            material_preview: crate::material::MaterialPreview::Ordinary,
        }
    }
}

#[derive(Component)]
struct ShadowLight(usize);

/// The game-light views draw the LDR set (`litbsp::Bsp::set(false)`); measured against the owner's client.
const LDR_VIEW: bool = true;

/// How much «Светлее, чтобы работать» may lift the view over the game's exposure.
pub const WORK_LIGHT_MAX: f32 = 16.0;

/// mat_autoexposure_min / max when no env_tonemap_controller input changes them.
const TONEMAP_DEFAULT: (f32, f32) = (0.5, 2.0);

/// Auto exposure range set through the map's env_tonemap_controller inputs (SetAutoExposureMin/Max).
fn tonemap_range(doc: &crate::doc::Doc) -> (f32, f32) {
    let names: Vec<String> = doc
        .points()
        .filter(|(_, e)| e.class().eq_ignore_ascii_case("env_tonemap_controller"))
        .filter_map(|(_, e)| e.get("targetname").map(|s| s.to_ascii_lowercase()))
        .collect();
    let (mut lo, mut hi) = TONEMAP_DEFAULT;
    for (_, e) in doc.points() {
        for line in e.subs.lines() {
            // "OnMapSpawn" "target,input,parameter,delay,times"
            let Some(v) = line.trim().rsplit('"').nth(1) else { continue };
            let f: Vec<&str> = v.split(',').collect();
            if f.len() < 3 || !names.contains(&f[0].trim().to_ascii_lowercase()) {
                continue;
            }
            let Ok(x) = f[2].trim().parse::<f32>() else { continue };
            if f[1].eq_ignore_ascii_case("SetAutoExposureMin") {
                lo = x;
            } else if f[1].eq_ignore_ascii_case("SetAutoExposureMax") {
                hi = x;
            }
        }
    }
    (lo, hi.max(lo))
}

/// Exposure from the light on a player at the camera: the frame's middle grey is mostly what lights the eye.
fn tonemap(world: &mut World) {
    let Some(cam) = world.query_filtered::<&GlobalTransform, With<MainCam>>().iter(world).next().map(|t| t.translation()) else { return };
    let dt = world.resource::<Time>().delta_secs().min(0.25);
    let got = world.resource::<Lit>().exposure_job.as_ref().map(|j| (j.0.lock().unwrap().try_recv(), j.1));
    let got = match got {
        Some((Ok(level), view)) => {
            world.resource_mut::<Lit>().exposure_job = None;
            (view == world.resource::<Lit>().exposure_view).then_some(level)
        }
        Some((Err(mpsc::TryRecvError::Disconnected), _)) => {
            world.resource_mut::<Lit>().exposure_job = None;
            None
        }
        _ => None,
    };
    if let Some(level) = got {
        let mut l = world.resource_mut::<Lit>();
        // Source aims the frame's 60th-percentile pixel at about 0.6; with surfaces near 0.3 albedo that is 2 / light
        let (lo, hi) = l.exposure_range;
        // the probe traces lamps and the sky; a fullbright map has neither and is lit through and through
        let level = if l.unlit { Some(2.0) } else { level };
        l.exposure_aim = (2.0 / level.unwrap_or(0.0).max(1e-4)).clamp(lo, hi);
    }
    // while flying the camera moves every frame: a probe at most four times a second, never in the frame
    let again = world.resource::<Lit>().exposure_job.is_none()
        && world.resource::<Lit>().exposure_probe.is_none_or(|(p, t)| (p.distance(cam) > 32.0 && t.elapsed() > Duration::from_millis(250)) || t.elapsed() > Duration::from_secs(1));
    if again {
        let s = crate::litcheck::Sampler::new(world.resource::<Lit>(), world.resource::<crate::editor::Editor>());
        let mut l = world.resource_mut::<Lit>();
        l.exposure_probe = Some((cam, Instant::now()));
        if let Some(s) = s {
            let (tx, rx) = mpsc::channel();
            crate::bg::spawn(move || {
                let _ = tx.send(s.player(cam - Vec3::Y * 36.0));
            });
            l.exposure_job = Some((Mutex::new(rx), l.exposure_view));
        }
    }
    let mut l = world.resource_mut::<Lit>();
    let (lo, hi) = l.exposure_range;
    l.exposure_aim = l.exposure_aim.clamp(lo, hi);
    // the engine adapts at about one stop a second; the work light is no picture of the game and need not wait
    let rate = if l.brighter { dt * 4.0 } else { dt };
    let (cur, aim) = (l.exposure.max(1e-3).log2(), l.exposure_aim.max(1e-3).log2());
    let step = (aim - cur).clamp(-rate, rate);
    // every frame's step counts: at a few hundred frames a second one is well under a thousandth
    let next = 2f32.powf(cur + step);
    if next != l.exposure {
        l.exposure = next;
    }
}

pub fn add(app: &mut App) {
    app.init_resource::<Lit>()
        .insert_resource(DirectionalLightShadowMap { size: 2048 })
        .insert_resource(PointLightShadowMap { size: 512 })
        .add_systems(Startup, placeholders)
        .add_systems(Update, (drive, crate::env::sync).chain().after(crate::actions::run_actions))
        .add_systems(bevy_egui::EguiPrimaryContextPass, bar);
}

/// The light switch over the bottom of the 3D view, with the light-level legend when the overlay is on.
const BAR_RECT: &str = "wf_light_bar_rect";

/// Where a light tool window opens and how tall it may grow without covering the light bar's mode
/// switch, wherever the layout puts the bar. `slot` shifts each window one width to the right.
pub fn tool_window_place(ctx: &bevy_egui::egui::Context, slot: usize) -> (bevy_egui::egui::Pos2, f32) {
    use bevy_egui::egui::{pos2, vec2};
    let screen = ctx.content_rect();
    let dx = slot as f32 * 390.0;
    let bar: Option<bevy_egui::egui::Rect> = ctx.data(|d| d.get_temp(bevy_egui::egui::Id::new(BAR_RECT)));
    let top = screen.top() + 60.0;
    match bar {
        Some(b) if b.center().y < screen.center().y => {
            let y = b.bottom() + 40.0;
            (pos2(b.left() + dx, y), (screen.bottom() - 48.0 - y).max(160.0))
        }
        Some(b) => (screen.left_top() + vec2(110.0 + dx, 60.0), (b.top() - 16.0 - top).max(160.0)),
        None => (screen.left_top() + vec2(110.0 + dx, 60.0), (screen.height() - 200.0).max(160.0)),
    }
}

fn bar(
    mut contexts: bevy_egui::EguiContexts,
    mut lit: ResMut<Lit>,
    mut check: ResMut<crate::litcheck::Check>,
    mut eyes: ResMut<crate::eyes::Eyes>,
    mut listen: ResMut<crate::listen::Listen>,
    mut icons: Local<Option<crate::icons::IconSet>>,
    ed: Option<Res<crate::editor::Editor>>,
    settings: Res<crate::settings::Settings>,
    mut uis: Option<ResMut<crate::ui::UiState>>,
    mut env: ResMut<crate::env::EnvState>,
    mut actions: ResMut<crate::actions::Actions>,
    mut fog_seen: Local<Option<((Option<Instant>, u64), (bool, bool))>>,
    loaded: Res<crate::Loaded>,
    lib: Option<Res<Lib>>,
) -> Result {
    use crate::icons::Icon;
    use crate::material::MaterialPreview;
    use crate::ui::theme;
    use bevy_egui::egui;
    if ed.is_none() {
        return Ok(());
    }
    // the bar lives in the «Свет» row of the tool strip, and that row stays open while game light,
    // DX12 material preview, the player's eyes or listening is on, so there is always a way back
    let pin = lit.mode != Mode::Flat
        || lit.want.is_some()
        || lit.material_preview != MaterialPreview::Ordinary
        || eyes.on
        || listen.open;
    let Some((at, row, float)) = uis.as_mut().and_then(|u| {
        u.tg.light_pin = pin;
        match u.tg.light_at {
            Some(a) => Some((Some(a), u.tg.light_row, false)),
            None if u.tg.light_float => Some((None, None, true)),
            None => None,
        }
    }) else {
        return Ok(());
    };
    let ctx = contexts.ctx_mut()?.clone();
    // inside the 3D view: over the side panel it would hide the card under it
    let zoom = ctx.zoom_factor();
    let room = uis.as_ref().and_then(|u| u.view_rect).map_or_else(crate::ui::theme::work_rect, |r| egui::Rect::from_min_max((r.min.to_vec2() / zoom).to_pos2(), (r.max.to_vec2() / zoom).to_pos2()));
    if icons.as_ref().is_some_and(|s| s.stale(&ctx)) {
        *icons = None;
    }
    let set = icons.get_or_insert_with(|| crate::icons::load(&ctx));
    // a view too narrow for the bar beside the group's row (large interface scale) gets it under the row
    // instead of pushed back over it
    let bar_id = egui::Id::new("light_bar");
    let prev = ctx.memory(|m| m.area_rect(bar_id));
    // kept alone: the top right corner of the view, out of the middle where blocks are picked and dragged
    let at = at.unwrap_or_else(|| egui::pos2(room.max.x - 4.0 - prev.map_or(560.0, |r| r.width()), room.min.y + 4.0));
    // first the mode names get short (the tooltips keep the long ones), and only a bar that still does not
    // fit goes under the row, where it covers part of the view
    let full_id = egui::Id::new("light_bar_full");
    let full = ctx.data(|d| d.get_temp::<f32>(full_id));
    let short = full.is_some_and(|w| if float { w > room.width() - 8.0 } else { at.x + w > room.max.x });
    let at = match (prev, row) {
        (Some(prev), Some(row)) if short && at.x + prev.width() > room.max.x => egui::pos2(row.min.x.max(room.min.x + 4.0), row.max.y + 4.0),
        _ => at,
    };
    // beside or under a row low in a small view it would cover the middle of the view, where the work is aimed
    // and clicked: it stands above the row, or in the top right corner of the view when there is no room above
    let at = match (prev, row) {
        (Some(prev), Some(row)) if egui::Rect::from_min_size(at, prev.size()).contains(room.center()) => {
            if row.min.y - 4.0 - prev.height() >= room.min.y + 4.0 {
                egui::pos2(at.x, row.min.y - 4.0 - prev.height())
            } else {
                egui::pos2(room.max.x - 4.0 - prev.width(), room.min.y + 4.0)
            }
        }
        _ => at,
    };
    // a bar wider than the view starts at its left edge, not past it
    let at = egui::pos2(at.x.max(room.min.x + 4.0), at.y);
    egui::Area::new(bar_id)
        .order(egui::Order::Middle)
        .fixed_pos(at)
        .constrain_to(room)
        .show(&ctx, |ui| {
            egui::Frame::new().fill(theme::PANEL).stroke(egui::Stroke::new(1.0, theme::LINE)).corner_radius(theme::RADIUS).inner_margin(egui::Margin::same(6)).show(ui, |ui| {
                // the bar's width with short names on one row, from the last frame it was laid out that way
                let short_id = egui::Id::new(("light_bar_short", lit.mode as u8, settings.simple));
                let narrow = short && ui.ctx().data(|d| d.get_temp::<f32>(short_id)).is_some_and(|w| w > room.width() - 8.0);
                let bar_row = |ui: &mut egui::Ui| {
                    let name = |m: Mode, s: &'static str| if short { s } else { m.label() };
                    let items = [
                        (Icon::Daylight, name(Mode::Flat, "Ровный"), "«Ровный свет» — свет редактора: всё видно одинаково"),
                        (Icon::EntLight, name(Mode::Fast, "Быстрый"), "«Как в игре (быстро)»: луна, небо и источники света карты сейчас, с тенями от ближних; без отражённого света"),
                        (Icon::Build, name(Mode::Baked, "Запечённый"), "«Как в игре (запечённый)»: свет последней сборки карты; изменённое после сборки — штриховкой. Яркость с игрой ещё не сверена: в игре может быть светлее или темнее"),
                    ];
                    let cur = match lit.mode {
                        Mode::Flat => 0,
                        Mode::Fast => 1,
                        Mode::Baked => 2,
                    };
                    let r = ui.scope(|ui| theme::segmented(ui, set, &items, cur));
                    theme::mark(ui.ctx(), "light:mode", r.response.rect);
                    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(BAR_RECT), r.response.rect));
                    if let Some(k) = r.inner {
                        lit.want = Some([Mode::Flat, Mode::Fast, Mode::Baked][k]);
                    }
                    let tip = "Глазами игрока: камера на высоте глаз (64 ед.) над землёй, обзор как в игре (75°); клавиши полёта ходят по земле";
                    let r = theme::icon_button(ui, set, Icon::Figure, tip, eyes.on, true);
                    theme::mark(ui.ctx(), "light:eyes", r.rect);
                    if r.clicked() {
                        eyes.want = Some(!eyes.on);
                    }
                    let r = theme::icon_button(ui, set, Icon::EntSoundscape, "Звук окружения: слушать, что играет здесь, и зоны на земле", listen.open, true);
                    theme::mark(ui.ctx(), "listen:open", r.rect);
                    if r.clicked() {
                        listen.open = !listen.open;
                    }
                    if lit.mode != Mode::Flat && !settings.simple {
                        let mut ov = lit.overlay;
                        let r = ui.checkbox(&mut ov, "Освещённость").on_hover_text("Ложные цвета: сколько света падает на поверхность, без её цвета");
                        theme::mark(ui.ctx(), "light:overlay", r.rect);
                        if r.changed() {
                            lit.overlay = ov;
                        }
                    }
                    // the build's light has its shadows baked in: the setting would change nothing there
                    if lit.mode == Mode::Fast && !settings.simple {
                        let q = lit.quality.min(QUALITY.len() - 1);
                        let r = egui::ComboBox::from_id_salt("light_quality").selected_text(format!("Тени: {}", QUALITY[q].0)).show_ui(ui, |ui| {
                            for (k, (name, n, moon)) in QUALITY.iter().enumerate() {
                                let tip = match (n, moon) {
                                    (0, false) => "Без теней: быстрее всего".to_string(),
                                    (0, true) => "Тени от луны".to_string(),
                                    (n, _) => format!("Тени от луны и от {n} {}", crate::names::plural(*n, "ближнего источника", "ближних источников", "ближних источников")),
                                };
                                let r = ui.selectable_label(k == q, *name).on_hover_text(tip);
                                theme::mark(ui.ctx(), format!("light:q{k}"), r.rect);
                                if r.clicked() {
                                    lit.quality = k;
                                    lit.buffer_dirty = true;
                                }
                            }
                        });
                        theme::mark(ui.ctx(), "light:quality", r.response.rect);
                    }
                    if lit.mode != Mode::Flat {
                        let r = theme::icon_button(ui, set, Icon::Search, "Проверка света: щуп, самые тёмные места, источники, которые ничего не освещают", check.open, true);
                        theme::mark(ui.ctx(), "light:check", r.rect);
                        if r.clicked() {
                            check.open = !check.open;
                        }
                    }
                };
                // past even the short names the view is narrower than the bar: it goes on in a second row
                let line = if narrow { ui.set_max_width(room.width() - 20.0); ui.horizontal_wrapped(bar_row) } else { ui.horizontal(bar_row) };
                if !short {
                    ui.ctx().data_mut(|d| d.insert_temp(full_id, line.response.rect.width() + 14.0));
                } else if !narrow {
                    ui.ctx().data_mut(|d| d.insert_temp(short_id, line.response.rect.width() + 14.0));
                }
                // the fog lives in things' fields: a sculpt dab or a block edit leaves it, and the map's load time
                // tells maps apart
                let key = (loaded.at, ed.as_ref().map_or(0, |e| e.doc.heads_rev()));
                let fog = match (ed.as_ref(), *fog_seen) {
                    (Some(_), Some((k, fog))) if k == key => fog,
                    (Some(e), _) => {
                        let fog = map_fog(&e.doc);
                        *fog_seen = Some((key, fog));
                        fog
                    }
                    (None, _) => (false, false),
                };
                ui.scope(|ui| {
                    let row2_w = line.response.rect.width().max(320.0).min((room.width() - 20.0).max(200.0));
                    ui.set_max_width(row2_w);
                    ui.horizontal_wrapped(|ui| {
                        material_preview_row(ui, &mut lit, lib.as_deref(), settings.material_relief);
                        atmosphere(ui, &mut lit, &mut env, &mut actions, fog);
                    });
                });
                let st = status(&lit);
                if !st.is_empty() {
                    // one line at most: on a narrow view the bar already covers part of the map
                    ui.set_max_width(line.response.rect.width());
                    ui.add(egui::Label::new(theme::faint(st.as_str())).truncate().selectable(false)).on_hover_text(&st);
                }
                // no build yet, or the map changed since: the way to the light this view shows
                if lit.mode == Mode::Baked && (lit.error.is_some() || lit.edited_since_build) && lit.job.is_none() {
                    let r = ui.button("Собрать карту…").on_hover_text("Черновая сборка займёт меньше минуты; после неё здесь будет свет как в игре");
                    theme::mark(ui.ctx(), "light:build", r.rect);
                    if r.clicked() {
                        crate::buildjob::open_dialog();
                    }
                }
                if lit.overlay && lit.mode != Mode::Flat {
                    legend(ui, lit.mode == Mode::Fast);
                }
            });
        });
    if let Some(r) = ctx.memory(|m| m.area_rect(bar_id)) {
        theme::mark(&ctx, "light:bar", r);
    }
    Ok(())
}

/// Compact «Материалы» (`Обычные` / `DX12-мод`) editor preview selector beside the light controls.
fn material_preview_row(
    ui: &mut bevy_egui::egui::Ui,
    lit: &mut Lit,
    lib: Option<&Lib>,
    relief_on: bool,
) {
    use crate::material::MaterialPreview;
    use crate::ui::theme;
    use bevy_egui::egui::{self, Color32, FontId, Rect, Sense, Stroke, vec2};

    let row = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.label(egui::RichText::new("Материалы").size(12.5).color(theme::TEXT_DIM))
            .on_hover_text("Предпросмотр материалов в окне редактора: не меняет файлы карты, сборку и рендер игры");
        let dx12_tip = if relief_on {
            "Приближённый предпросмотр материалов PBR_Brush / PBR_Model из веток >=DX120 (цвет, неровности, металл/шероховатость/AO и глубина текстуры там, где она задана в материале). Без отражений окружения; влияет только на вид в редакторе"
        } else {
            "Приближённый предпросмотр материалов PBR_Brush / PBR_Model из веток >=DX120. Сейчас в настройках выключен «Показывать рельеф и блеск материалов»: видны цвет и затенение (AO), но неровности и блеск отключены"
        };
        let choices = [
            (
                MaterialPreview::Ordinary,
                "Обычные",
                "light:materials:ordinary",
                "Обычные материалы Source (как в базовой игре): только предпросмотр в редакторе, файлы карты не меняются",
            ),
            (
                MaterialPreview::Dx12,
                "DX12-мод",
                "light:materials:dx12",
                dx12_tip,
            ),
        ];
        let h = 24.0;
        let font = FontId::proportional(12.5);
        let widths: [f32; 2] = [
            ui.painter().layout_no_wrap(choices[0].1.to_string(), font.clone(), theme::TEXT).size().x + 16.0,
            ui.painter().layout_no_wrap(choices[1].1.to_string(), font.clone(), theme::TEXT).size().x + 16.0,
        ];
        let (rect, _) = ui.allocate_exact_size(vec2(widths[0] + widths[1], h), Sense::hover());
        ui.painter().rect(rect, theme::RADIUS, theme::SURFACE, Stroke::new(1.0, theme::LINE), egui::StrokeKind::Inside);
        let mut x = rect.left();
        for (k, (mode, text, mark_name, tip)) in choices.into_iter().enumerate() {
            let r = Rect::from_min_size(egui::pos2(x, rect.top()), vec2(widths[k], h));
            let resp = ui.interact(r, ui.id().with(("mat_preview", k)), Sense::click()).on_hover_text(tip);
            theme::mark(ui.ctx(), mark_name, r);
            let on = lit.material_preview == mode;
            if on {
                ui.painter().rect_filled(r.shrink(2.0), theme::RADIUS - 1, theme::ACCENT_BG);
            } else if resp.hovered() {
                ui.painter().rect_filled(r.shrink(2.0), theme::RADIUS - 1, theme::SURFACE_HI);
            }
            let fg = if on { theme::TEXT } else { Color32::from_gray(190) };
            ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, text, font.clone(), fg);
            if resp.clicked() {
                lit.material_preview = mode;
            }
            x += widths[k];
        }
        let busy = lib.is_some_and(|l| l.preview_busy() || l.preview_applied != lit.material_preview);
        if busy {
            let st = ui
                .label(egui::RichText::new("обновляю…").size(12.0).color(theme::ACCENT))
                .on_hover_text("Загружаются карты материалов для предпросмотра DX12-мода");
            theme::mark(ui.ctx(), "light:materials:status", st.rect);
        } else if lit.material_preview == MaterialPreview::Dx12 && !relief_on {
            let st = ui
                .label(egui::RichText::new("без рельефа и блеска").size(12.0).color(theme::WARN))
                .on_hover_text("В настройках выключен показ рельефа и блеска материалов: в DX12-моде видны цвет и затенение (AO), а неровности и блеск отключены");
            theme::mark(ui.ctx(), "light:materials:status", st.rect);
        }
    });
    theme::mark(ui.ctx(), "light:materials", row.response.rect);
}

/// «Время суток» of the light bar: weather presets of the «Мир» tab, by the names a mapper looks for.
const TIMES: [(&str, &str, &str); 4] = [
    ("day", "День", "Ясный день: высокое солнце, даль в лёгкой дымке"),
    ("dusk", "Вечер", "Солнце у края земли, рыжий свет и лиловая тень"),
    ("dead_night", "Ночь", "Тёмная ночь: низкая тусклая луна, густой туман — видно только у фонарей"),
    ("moon_night", "Ночь с луной", "Ясная ночь: луна светит холодным светом, туман только вдали"),
];

/// The second row of the bar: the map's fog in the view, the work light, the time of day.
fn atmosphere(ui: &mut bevy_egui::egui::Ui, lit: &mut Lit, env: &mut crate::env::EnvState, actions: &mut crate::actions::Actions, (has_fog, clip): (bool, bool)) {
    use crate::actions::Action;
    use crate::ui::theme;
    use crate::world::WorldReq;
    use bevy_egui::egui;
    let preset = |code: &str, op: &str| Action::World(WorldReq { op: op.into(), preset: Some(code.into()), ..Default::default() });
    if lit.mode != Mode::Flat {
        // a controller with its fog off still cuts the view at its edge: that gets a switch of its own
        if has_fog || clip {
            let (name, tip) = if has_fog {
                ("Туман", "Туман карты и край, дальше которого игра ничего не рисует. Выключается только в этом окне: на карту и игру не влияет")
            } else {
                ("Край мира", "Тумана на карте нет, но дальше края игра ничего не рисует (край задан в настройках тумана). Выключается только в этом окне: на карту и игру не влияет")
            };
            let mut on = !env.fog_off;
            let r = ui.checkbox(&mut on, name).on_hover_text(tip);
            theme::mark(ui.ctx(), "light:fog", r.rect);
            if r.changed() {
                env.fog_off = !on;
            }
        }
        if !has_fog {
            let r = egui::ComboBox::from_id_salt("light_add_fog").selected_text("Добавить туман").show_ui(ui, |ui| {
                for (code, name, tip) in [("moon_night", "Ночной туман", "Тёмный, начинается в 17 м, сплошной в 115 м"), ("day", "Дневная дымка", "Светлая, начинается в 48 м, сплошная в 305 м")] {
                    let b = ui.selectable_label(false, name).on_hover_text(tip);
                    theme::mark(ui.ctx(), format!("light:add_fog:{code}"), b.rect);
                    if b.clicked() {
                        actions.push(preset(code, "fog_preset"));
                    }
                }
                ui.label(theme::faint(crate::cmds::fill("Туман виден в игре сразу, без сборки света. Отменить — {key:edit.undo}")));
            });
            theme::mark(ui.ctx(), "light:add_fog", r.response.rect);
        }
        let tip = "Поднять яркость тёмной сцены, чтобы было видно, что строишь. В игре так светло НЕ будет: выключите, чтобы проверить, хватает ли света";
        let r = ui.selectable_label(lit.brighter, "Светлее, чтобы работать").on_hover_text(tip);
        theme::mark(ui.ctx(), "light:brighter", r.rect);
        if r.clicked() {
            lit.set_brighter(!lit.brighter);
        }
        if lit.brighter {
            let k = format!("не как в игре: светлее в {}", times(lit.lift()));
            let r = ui.label(egui::RichText::new(k).color(theme::WARN).strong());
            theme::mark(ui.ctx(), "light:brighter_tag", r.rect);
        }
    }
    let r = egui::ComboBox::from_id_salt("light_time").selected_text("Время суток…").show_ui(ui, |ui| {
        for (code, name, tip) in TIMES {
            let b = ui.selectable_label(false, name).on_hover_text(tip);
            theme::mark(ui.ctx(), format!("light:time:{code}"), b.rect);
            if b.clicked() {
                actions.push(preset(code, "preset"));
            }
        }
        ui.label(theme::faint(crate::cmds::fill("Луна, солнце, туман и небо — одним шагом, {key:edit.undo} отменит. Туман и небо в игре сразу; свет луны и солнца — после сборки карты")));
    });
    theme::mark(ui.ctx(), "light:time", r.response.rect);
}

/// Stops of the false colours in wf.wgsl `heat`, with what a player sees at that level.
fn legend(ui: &mut bevy_egui::egui::Ui, approx: bool) {
    use bevy_egui::egui;
    let stops: [(f32, [u8; 3]); 6] = [(0.0, [5, 5, 26]), (0.2, [64, 13, 140]), (0.4, [26, 115, 204]), (0.6, [51, 204, 89]), (0.8, [242, 217, 51]), (1.0, [255, 255, 255])];
    let (rect, _) = ui.allocate_exact_size(egui::vec2(420.0, 12.0), egui::Sense::hover());
    let n = 84;
    for i in 0..n {
        let x = i as f32 / (n - 1) as f32;
        let k = stops.iter().position(|s| s.0 >= x).unwrap_or(5).max(1);
        let (a, b) = (stops[k - 1], stops[k]);
        let t = (x - a.0) / (b.0 - a.0);
        let c = |j: usize| (a.1[j] as f32 + (b.1[j] as f32 - a.1[j] as f32) * t) as u8;
        let w = rect.width() / n as f32;
        ui.painter().rect_filled(egui::Rect::from_min_size(rect.min + egui::vec2(i as f32 * w, 0.0), egui::vec2(w + 0.5, rect.height())), 0, egui::Color32::from_rgb(c(0), c(1), c(2)));
    }
    // light levels where a player starts to make things out, read off x = (log2 L + 9) / 10
    let (lab, _) = ui.allocate_exact_size(egui::vec2(420.0, 16.0), egui::Sense::hover());
    for (l, t, al) in [(0.003f32, "темно, игрок ничего не видит", egui::Align2::LEFT_TOP), (0.1, "видно", egui::Align2::CENTER_TOP), (1.5, "ярко", egui::Align2::RIGHT_TOP)] {
        let x = ((l.log2() + 9.0) / 10.0).clamp(0.0, 1.0);
        let px = if al == egui::Align2::LEFT_TOP { lab.left() } else if al == egui::Align2::RIGHT_TOP { lab.right() } else { lab.left() + lab.width() * x };
        ui.painter().text(egui::pos2(px, lab.top()), al, t, egui::FontId::proportional(11.0), crate::ui::theme::TEXT_DIM);
    }
    if approx {
        ui.label(crate::ui::theme::faint("быстрый свет приблизительный: без отражённого света"));
    }
}

fn placeholders(mut images: ResMut<Assets<Image>>, mut bufs: ResMut<Assets<ShaderBuffer>>) {
    let _ = images.insert(ATLAS.id(), atlas_image(1, 1, vec![0u8; 4]));
    let _ = bufs.insert(BUFFER.id(), ShaderBuffer::new(bytemuck_f32(&[0.0f32; HEADER]), RenderAssetUsages::RENDER_WORLD));
}

fn bytemuck_f32(v: &[f32]) -> &[u8] {
    // SAFETY: f32 has no padding and any byte pattern is a valid u8
    unsafe { std::slice::from_raw_parts(v.as_ptr() as *const u8, std::mem::size_of_val(v)) }
}

fn atlas_image(size: u32, layers: u32, data: Vec<u8>) -> Image {
    let mut img = Image::new(
        Extent3d { width: size, height: size, depth_or_array_layers: layers },
        TextureDimension::D2,
        data,
        TextureFormat::Rgb9e5Ufloat,
        RenderAssetUsages::RENDER_WORLD,
    );
    img.texture_view_descriptor = Some(TextureViewDescriptor { dimension: Some(TextureViewDimension::D2Array), ..default() });
    img.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::ClampToEdge,
        address_mode_v: ImageAddressMode::ClampToEdge,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        ..default()
    });
    img
}

/// The compiled map to read: WF_LIGHT_BSP, or the newest of its project's build and a BSP of the same name
/// beside it.
pub fn find_bsp(world: &World) -> Option<PathBuf> {
    if let Ok(p) = std::env::var("WF_LIGHT_BSP") {
        return Some(PathBuf::from(p));
    }
    let doc = &world.get_resource::<crate::editor::Editor>()?.doc.path;
    let mut cands = vec![doc.with_extension("bsp")];
    if let Some((out, name)) = crate::limits::target_of(world) {
        cands.push(out.join(format!("{name}.bsp")));
    }
    cands.into_iter().filter_map(|p| Some((std::fs::metadata(&p).ok()?.modified().ok()?, p))).max_by_key(|x| x.0).map(|x| x.1)
}

fn bsp_stamp(p: &std::path::Path) -> Option<SystemTime> {
    std::fs::metadata(p).and_then(|m| m.modified()).ok()
}

/// Puts the uncut meshes back, so the next build's light is laid on the editor's own geometry.
fn restore_meshes(world: &mut World) {
    let hidden: Vec<Entity> = world.resource_mut::<Lit>().hidden.drain().collect();
    for e in hidden {
        if let Ok(mut em) = world.get_entity_mut(e) {
            em.insert(Visibility::Inherited);
        }
    }
    let orig: Vec<(Entity, Handle<Mesh>)> = world.resource_mut::<Lit>().orig.drain().collect();
    for (e, h) in orig {
        if let Ok(mut em) = world.get_entity_mut(e) {
            if em.contains::<WorldPart>() {
                em.insert(Mesh3d(h));
            }
        }
    }
    let mut l = world.resource_mut::<Lit>();
    l.made.clear();
    l.stats = BakeStats::default();
}

/// The build on disk is another one than the light shown: a build finished, or another map is open.
fn check_bsp(world: &mut World, now: bool) {
    let due = now || world.resource::<Lit>().bsp_checked.is_none_or(|t| t.elapsed() > Duration::from_secs(2));
    if !due || world.resource::<Lit>().job.is_some() {
        return;
    }
    world.resource_mut::<Lit>().bsp_checked = Some(Instant::now());
    let saved = std::fs::metadata(&world.resource::<crate::editor::Editor>().doc.path).and_then(|m| m.modified()).ok();
    world.resource_mut::<Lit>().doc_saved = saved;
    let found = find_bsp(world);
    let (shown, built) = {
        let l = world.resource::<Lit>();
        (l.bake.as_ref().map(|b| b.path.clone()), l.bake.as_ref().and_then(|b| b.built))
    };
    match found {
        None => {
            if shown.is_some() {
                world.resource_mut::<Lit>().bake = None;
                restore_meshes(world);
            }
            world.resource_mut::<Lit>().error = Some("нет собранной карты: соберите её, тогда здесь будет свет сборки".into());
        }
        Some(p) => {
            let want = (p.clone(), bsp_stamp(&p));
            if shown.as_ref().is_some_and(|s| s != &p) {
                // another file: its light belongs to another map or build, never lay it on this one
                world.resource_mut::<Lit>().bake = None;
                restore_meshes(world);
            }
            if (shown.as_ref() != Some(&p) || want.1 != built) && world.resource::<Lit>().failed.as_ref() != Some(&want) {
                start_bake(world);
            }
        }
    }
}

pub(crate) fn touch_materials(world: &mut World) {
    let mut mats = world.resource_mut::<Assets<WfMaterial>>();
    let ids: Vec<AssetId<WfMaterial>> = mats.ids().collect();
    // the bind groups hold the old buffer and atlas until the material itself reports a change
    for id in ids {
        if let Some(mut m) = mats.get_mut(id) {
            let _: &mut WfMaterial = &mut m;
        }
    }
}

fn drive(world: &mut World) {
    if !world.contains_resource::<crate::editor::Editor>() {
        // the start screen: the light choice stays for the next map, its lights go
        remove_shadow_lights(world);
        return;
    }
    // a new map replaces every mesh and entity
    let loaded_at = world.resource::<crate::Loaded>().at;
    if world.resource::<Lit>().loaded_at != loaded_at {
        let mut l = world.resource_mut::<Lit>();
        l.loaded_at = loaded_at;
        l.made.clear();
        l.orig.clear();
        l.fresh.clear();
        l.hidden.clear();
        l.illum.clear();
        l.mat_names.clear();
        l.sky = None;
        l.sky_job = None;
        l.sky_for = None;
        // a reading started for the previous map never lands on this one
        l.job = None;
        l.failed = None;
        l.buffer_dirty = true;
        l.buffer_rev = None;
        l.prop_tags.clear();
        l.records.clear();
        l.props_for = None;
        l.props_job = None;
        l.stats = BakeStats::default();
        l.exposure_probe = None;
        l.exposure_view += 1;
        l.exposure = l.exposure_range.1;
        l.exposure_aim = l.exposure;
        drop(l);
        remove_shadow_lights(world);
        if world.resource::<Lit>().mode == Mode::Baked {
            check_bsp(world, true);
        }
    }
    if let Some(m) = world.resource_mut::<Lit>().want.take() {
        set_mode(world, m);
    }
    poll_jobs(world);
    let mode = world.resource::<Lit>().mode;
    if mode == Mode::Flat {
        return;
    }
    if mode == Mode::Baked {
        check_bsp(world, false);
        let built = world.resource::<Lit>().bake.as_ref().and_then(|b| b.built);
        let saved = world.resource::<Lit>().doc_saved;
        let ed = world.resource::<crate::editor::Editor>();
        let newer = ed.needs_save() || matches!((saved, built), (Some(s), Some(b)) if s > b);
        if world.resource::<Lit>().edited_since_build != newer {
            world.resource_mut::<Lit>().edited_since_build = newer;
        }
    }
    let rev = world.resource::<crate::editor::Editor>().revision;
    {
        let mut l = world.resource_mut::<Lit>();
        if l.buffer_rev.is_some() && l.buffer_rev != Some(rev) {
            l.buffer_rev = Some(rev);
            l.last_edit = Some(Instant::now());
        }
        // edits come in bursts while dragging; the buffer follows a little later
        if l.last_edit.is_some_and(|t| t.elapsed() > Duration::from_millis(400)) {
            l.last_edit = None;
            l.buffer_dirty = true;
        }
    }
    // moved walls or big props change the cover; edits come in bursts, so wait for them to settle
    let want = sky_for(world);
    let (have, pending, settled) = {
        let l = world.resource::<Lit>();
        (l.sky_for, l.sky_job.as_ref().map(|j| j.1), l.last_edit.is_none())
    };
    if have != Some(want) && pending != Some(want) && (have.is_none() || settled) {
        start_sky(world);
    }
    poll_props(world);
    if mode == Mode::Baked {
        start_props(world);
    }
    if world.resource::<Lit>().buffer_dirty {
        rebuild_buffer(world);
        world.resource_mut::<Lit>().buffer_rev = Some(rev);
    }
    if mode == Mode::Baked && world.resource::<Lit>().bake.is_some() {
        // a slice of each frame: the view keeps moving while the build's light is laid out
        cut_meshes(world, Duration::from_millis(8));
    }
    shadow_lights(world);
    tonemap(world);
    camera_flag(world);
}

/// Switches the view's light. Moon, fog and sky follow in env::sync, the same frame.
pub fn set_mode(world: &mut World, m: Mode) {
    let old = world.resource::<Lit>().mode;
    if old == m {
        return;
    }
    world.resource_mut::<Lit>().mode = m;
    if m != Mode::Fast {
        remove_shadow_lights(world);
    }
    if m == Mode::Baked {
        check_bsp(world, true);
    }
    if old == Mode::Baked {
        // the parts hidden after an empty cut show again; back in Baked they are cut and hidden again
        let hidden: Vec<Entity> = world.resource_mut::<Lit>().hidden.drain().collect();
        for e in hidden {
            let Ok(mut em) = world.get_entity_mut(e) else { continue };
            em.insert(Visibility::Inherited);
            if let Some(id) = em.get::<Mesh3d>().map(|m| m.0.id()) {
                world.resource_mut::<Lit>().made.remove(&id);
            }
        }
    }
    {
        let mut l = world.resource_mut::<Lit>();
        l.buffer_dirty = true;
        // start where the engine would have settled instead of fading in
        l.exposure_probe = None;
        l.exposure_view += 1;
        l.exposure = l.exposure_range.1;
        l.exposure_aim = l.exposure;
    }
    camera_flag(world);
}

pub fn start_bake(world: &mut World) {
    let Some(path) = find_bsp(world) else {
        world.resource_mut::<Lit>().error = Some("нет собранной карты: соберите её, тогда здесь будет свет сборки".into());
        return;
    };
    let (tx, rx) = mpsc::channel();
    let p = path.clone();
    crate::bg::spawn(move || {
        let _ = tx.send(Baked::load(&p));
    });
    let stamp = bsp_stamp(&path);
    let mut l = world.resource_mut::<Lit>();
    let tag = (l.loaded_at, path.clone(), stamp);
    l.bsp = Some(path);
    l.error = None;
    l.job = Some((Mutex::new(rx), tag));
}

fn poll_jobs(world: &mut World) {
    let got = world.resource::<Lit>().job.as_ref().and_then(|j| j.0.lock().unwrap().try_recv().ok().map(|r| (r, j.1.clone())));
    if let Some((r, tag)) = got {
        world.resource_mut::<Lit>().job = None;
        // published only for the map and the build file it was read for
        let now_for = world.resource::<Lit>().loaded_at;
        if tag.0 != now_for || find_bsp(world).as_ref() != Some(&tag.1) {
            crate::wlog!("свет сборки {} отброшен: открыта другая карта или другая сборка", tag.1.display());
            world.resource_mut::<Lit>().bsp_checked = None;
            return;
        }
        match r {
            Ok(b) => {
                let pages = b.pages.len() as u32;
                let mut data = Vec::with_capacity(b.pages.len() * (litbake::PAGE * litbake::PAGE) as usize * 4);
                for p in &b.pages {
                    for v in p {
                        data.extend_from_slice(&v.to_le_bytes());
                    }
                }
                let _ = world.resource_mut::<Assets<Image>>().insert(ATLAS.id(), atlas_image(litbake::PAGE, pages, data));
                restore_meshes(world);
                let mut l = world.resource_mut::<Lit>();
                l.stats = BakeStats { luxels: b.luxels, pages: pages as usize, ..default() };
                l.bake = Some(Arc::new(b));
                l.buffer_dirty = true;
                drop(l);
                touch_materials(world);
                crate::wlog!("свет сборки прочитан");
            }
            Err(e) => {
                crate::wlog!("свет сборки не прочитан: {e}");
                let mut l = world.resource_mut::<Lit>();
                l.failed = l.bsp.clone().map(|p| {
                    let t = bsp_stamp(&p);
                    (p, t)
                });
                l.error = Some(e);
            }
        }
    }
    let sky = world.resource::<Lit>().sky_job.as_ref().and_then(|j| j.0.lock().unwrap().try_recv().ok().map(|s| (s, j.1)));
    if let Some((s, tag)) = sky {
        let current = world.contains_resource::<crate::editor::Editor>().then(|| sky_for(world));
        let mut l = world.resource_mut::<Lit>();
        l.sky_job = None;
        // a newer edit already asked for another cover; this one still beats none on the same map
        if current.is_some_and(|c| c.map == tag.map) {
            l.sky = Some(Arc::new(s));
            l.sky_for = Some(tag);
            l.buffer_dirty = true;
        }
    }
}

// ------------------------------------------------------------------------------------------ sky cover

/// Highest solid surface over each cell (`SKY_CELL`): world brushes, and big props (houses) where they have air
/// under them. A pile, cart or cauldron standing on the ground covers nothing.
fn start_sky(world: &mut World) {
    let ed = world.resource::<crate::editor::Editor>();
    let bvh = ed.world_bvh.clone();
    let Some((lo, hi)) = bvh.bounds() else { return };
    let ents = world.resource::<Ents>();
    let lib = world.resource::<Lib>();
    let mut roofs: Vec<(Arc<Bvh>, Mat4, Vec3, Vec3)> = Vec::new();
    for p in ents.pick.values() {
        let Some(m) = is_roof(p) else { continue };
        if let Some(rt) = lib.models.get(m) {
            roofs.push((rt.bvh.clone(), p.world_from_local, p.lo, p.hi));
        }
    }
    let (tx, rx) = mpsc::channel();
    crate::bg::spawn(move || crate::bg::low_pool().install(|| {
        use rayon::prelude::*;
        let t0 = std::time::Instant::now();
        let count = |c: f32| ((hi.x - lo.x) / c).ceil().max(1.0) * ((hi.z - lo.z) / c).ceil().max(1.0);
        // a map too big for the cap: cells doubled until it fits
        let mut cell = SKY_CELL;
        while count(cell) > SKY_MAX_CELLS {
            cell *= 2.0;
        }
        let w = ((hi.x - lo.x) / cell).ceil().max(1.0) as usize;
        let h = ((hi.z - lo.z) / cell).ceil().max(1.0) as usize;
        // props by cell column, coarse
        let mut by_col: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
        for (i, r) in roofs.iter().enumerate() {
            for cx in ((r.2.x - lo.x) / 512.0).floor() as i32..=((r.3.x - lo.x) / 512.0).floor() as i32 {
                for cz in ((r.2.z - lo.z) / 512.0).floor() as i32..=((r.3.z - lo.z) / 512.0).floor() as i32 {
                    by_col.entry((cx, cz)).or_default().push(i);
                }
            }
        }
        let cells: Vec<(f32, f32)> = (0..w * h)
            .into_par_iter()
            .map(|i| {
                let x = lo.x + (i % w) as f32 * cell + cell * 0.5;
                let z = lo.z + (i / w) as f32 * cell + cell * 0.5;
                let o = Vec3::new(x, hi.y + 64.0, z);
                let span = hi.y - lo.y + 128.0;
                let ground = bvh.ray(o, Vec3::NEG_Y, span).map(|h| h.t);
                let mut best = ground.map(|t| o.y - t).unwrap_or(f32::MIN);
                // the first underside with air and then a top under it: a roof or a ceiling over a room. Which way
                // a face is wound tells a top from an underside, the first hit being a top; counting hits would not:
                // a kerb on the ground meets it face to face and the ray sees one of the two faces
                let mut under = f32::NEG_INFINITY;
                if let Some(first) = bvh.ray(o, Vec3::NEG_Y, span) {
                    let mut prev = first;
                    let mut at = first.t;
                    for _ in 0..8 {
                        let Some(h) = bvh.ray(o + Vec3::NEG_Y * (at + 0.01), Vec3::NEG_Y, span - at - 0.01) else { break };
                        let t = at + 0.01 + h.t;
                        if prev.along != first.along && h.along == first.along && t - at >= UNDER_AIR {
                            under = o.y - at;
                            break;
                        }
                        prev = h;
                        at = t;
                    }
                }
                let ground_t = ground.unwrap_or(span);
                let key = (((x - lo.x) / 512.0).floor() as i32, ((z - lo.z) / 512.0).floor() as i32);
                for &k in by_col.get(&key).into_iter().flatten() {
                    let r = &roofs[k];
                    if x < r.2.x || x > r.3.x || z < r.2.z || z > r.3.z || r.3.y <= best {
                        continue;
                    }
                    if let Some(t) = roof_over_air(&r.0, &r.1, o, ground_t) {
                        best = best.max(o.y - t);
                    }
                }
                (best, under)
            })
            .collect();
        let (top, under) = cells.into_iter().unzip();
        crate::wlog!("крыши над землёй: {w}×{h} по {cell}, {:.0} мс", t0.elapsed().as_secs_f32() * 1000.0);
        let _ = tx.send(SkyGrid { cell, x0: lo.x, z0: lo.z, w, h, top, under });
    }));
    let tag = sky_for(world);
    crate::wlog!("крыши над землёй: пересчёт");
    world.resource_mut::<Lit>().sky_job = Some((Mutex::new(rx), tag));
}

/// Head room a covered place needs under a prop's surface.
const ROOF_AIR: f32 = 64.0;

/// The prop's top along a downward ray from `o`, if a player could stand under it somewhere above the
/// ground. Hits alternate entering and leaving a closed mesh, so the gaps after every second hit are air;
/// a single hit is a sheet with air under it.
fn roof_over_air(bvh: &crate::pick::Bvh, m: &Mat4, o: Vec3, ground_t: f32) -> Option<f32> {
    let mut ts: Vec<f32> = Vec::new();
    let mut t0 = 0.0;
    while ts.len() < 8 && t0 < ground_t {
        let Some(h) = crate::pick::ray_model(bvh, m, o + Vec3::NEG_Y * t0, Vec3::NEG_Y, ground_t - t0) else { break };
        ts.push(t0 + h.t);
        t0 += h.t + 0.5;
    }
    let first = *ts.first()?;
    let exits: Vec<usize> = if ts.len() == 1 { vec![0] } else { (1..ts.len()).step_by(2).collect() };
    exits.into_iter().any(|i| ts.get(i + 1).copied().unwrap_or(ground_t) - ts[i] >= ROOF_AIR).then_some(first)
}

// ------------------------------------------------------------------------------------------ buffer

fn get_fn(e: &crate::doc::Ent) -> impl Fn(&str) -> Option<String> + '_ {
    move |k: &str| e.get(k).map(|s| s.to_string())
}

/// Partition by height too: a city street and a room far below it can have the same footprint.
/// Coarsen the grid for long-range lights instead of dropping any of them or growing without bound.
struct LightGrid {
    lo: Vec3,
    cell: f32,
    dims: UVec3,
    cells: Vec<Vec<u32>>,
}

impl LightGrid {
    fn build(lights: &[DocLight]) -> Self {
        let spheres: Vec<_> = lights.iter().enumerate().filter_map(|(id, l)| {
            let p = bv(l.origin);
            let r = l.reach() + 0.05;
            (p.is_finite() && r.is_finite()).then_some((id, p, r))
        }).collect();
        if spheres.is_empty() {
            return Self { lo: Vec3::ZERO, cell: GRID_CELL, dims: UVec3::ZERO, cells: vec![] };
        }
        let mut lo = Vec3::splat(f32::MAX);
        let mut hi = Vec3::splat(f32::MIN);
        for &(_, p, r) in &spheres {
            lo = lo.min(p - Vec3::splat(r));
            hi = hi.max(p + Vec3::splat(r));
        }
        let mut cell = GRID_CELL;
        let dims = loop {
            let d = ((hi - lo) / cell).ceil().max(Vec3::ONE);
            let total = d.x * d.y * d.z;
            let refs: f32 = spheres.iter().map(|&(_, _, r)| (1.0 + 2.0 * r / cell).powi(3)).sum();
            if (total <= 524_288.0 && refs <= 3_000_000.0) || total <= 1.0 {
                break d.as_uvec3();
            }
            cell *= 1.5;
            if !cell.is_finite() {
                return Self { lo: Vec3::ZERO, cell: GRID_CELL, dims: UVec3::ZERO, cells: vec![] };
            }
        };
        let mut cells = vec![Vec::new(); (dims.x * dims.y * dims.z) as usize];
        let index = |p: Vec3| ((p - lo) / cell).floor().as_uvec3().min(dims - UVec3::ONE);
        for (id, p, r) in spheres {
            let a = index(p - Vec3::splat(r));
            let b = index(p + Vec3::splat(r));
            for y in a.y..=b.y {
                for z in a.z..=b.z {
                    for x in a.x..=b.x {
                        let min = lo + Vec3::new(x as f32, y as f32, z as f32) * cell;
                        if p.distance_squared(p.clamp(min, min + Vec3::splat(cell))) <= r * r {
                            cells[((y * dims.z + z) * dims.x + x) as usize].push(id as u32);
                        }
                    }
                }
            }
        }
        Self { lo, cell, dims, cells }
    }
}

fn rebuild_buffer(world: &mut World) {
    let t = Instant::now();
    let (lights, sun, range) = {
        let ed = world.resource::<crate::editor::Editor>();
        // The views show the LDR light set, and an LDR client (mat_hdr_level 0) has no auto exposure:
        // env_tonemap_controller acts only on HDR, so the range collapses to 1.
        let range = if LDR_VIEW { (1.0, 1.0) } else { tonemap_range(&ed.doc) };
        let mut lights = Vec::new();
        let mut sun = None;
        for (id, e) in ed.doc.points() {
            let cls = e.class();
            if cls.eq_ignore_ascii_case("light_environment") && sun.is_none() {
                sun = Some(litbake::parse_sun(&get_fn(e)));
            } else if let Some(l) = litbake::parse_light(id, cls, &get_fn(e)) {
                lights.push(l);
            }
        }
        (lights, sun, range)
    };
    {
        let mut l = world.resource_mut::<Lit>();
        l.exposure_base = range;
        l.exposure_range = l.work_range();
    }
    let mut buf = vec![0.0f32; HEADER];
    // world lights for the fast view
    let lights_off = buf.len();
    for l in &lights {
        let mut r = [0.0f32; LIGHT_REC];
        r[0..3].copy_from_slice(&bv(l.origin).to_array());
        r[3] = if l.spot { 2.0 } else { 1.0 };
        r[4..7].copy_from_slice(&l.intensity.to_array());
        r[7] = l.reach();
        r[8..11].copy_from_slice(&l.attn);
        r[11] = l.radius;
        r[12..15].copy_from_slice(&bv(l.dir).to_array());
        r[15] = l.stopdot;
        r[16] = l.stopdot2;
        r[17] = l.exponent;
        r[18] = l.fade.0;
        r[19] = l.fade.1;
        buf.extend_from_slice(&r);
    }
    let LightGrid { lo, cell, dims, cells } = LightGrid::build(&lights);
    let cells_off = buf.len();
    let mut list = Vec::new();
    // Most lamps are points without a fade. Their uninterrupted run avoids the spot and fade
    // branches for every pixel. reach() already includes any hard radius.
    let simple = |i: u32| {
        let l = &lights[i as usize];
        !l.spot && l.fade.1 <= l.fade.0
    };
    for c in &cells {
        // The shader reads four nearby lamp addresses at once, including in odd-sized grids.
        list.resize(list.len().next_multiple_of(4), 0.0);
        buf.push(list.len() as f32);
        list.extend(c.iter().copied().filter(|i| simple(*i)).map(|i| ((lights_off + i as usize * LIGHT_REC) / 4) as f32));
        buf.push(list.len() as f32);
        list.extend(c.iter().copied().filter(|i| !simple(*i)).map(|i| i as f32));
        buf.push(list.len() as f32);
    }
    buf.resize(buf.len().next_multiple_of(4), 0.0);
    let list_off = buf.len();
    buf.extend_from_slice(&list);
    // props: engine static prop light from the compiled map, at the prop's current place
    let props_off = buf.len();
    let records = world.resource::<Lit>().records.clone();
    buf.extend_from_slice(&records);
    let sky = world.resource::<Lit>().sky.clone();
    let sky_off = buf.len();
    if let Some(s) = &sky {
        buf.extend_from_slice(&s.top);
        // -inf does not survive every path to the GPU: far under the map instead
        buf.extend(s.under.iter().map(|u| u.max(-1.0e9)));
    }
    // the shader sees the buffer as vec4s: a tail short of four floats would be read past the end
    buf.resize(buf.len().next_multiple_of(4), 0.0);
    let moon_shadow = world.resource::<Lit>().moon_shadow();
    let farz = map_farz(&world.resource::<crate::editor::Editor>().doc);
    world.resource_mut::<Lit>().map_farz = farz;
    // R_LevelInit: a level without world lights runs with mat_fullbright 1
    let unlit = lights.is_empty() && sun.is_none();
    world.resource_mut::<Lit>().unlit = unlit;
    let h = &mut buf[..HEADER];
    h[29] = farz.unwrap_or(0.0);
    h[30] = if unlit { 1.0 } else { 0.0 };
    h[2] = lights.len() as f32;
    h[3] = lights_off as f32;
    h[4] = lo.x;
    h[5] = lo.z;
    h[6] = cell;
    h[7] = dims.x as f32;
    h[8] = dims.z as f32;
    h[31] = lo.y;
    h[32] = dims.y as f32;
    h[9] = cells_off as f32;
    h[10] = list_off as f32;
    h[11] = props_off as f32;
    if let Some(s) = &sun {
        h[12..15].copy_from_slice(&bv(s.dir_to_light).normalize().to_array());
        h[15] = 1.0;
        h[16..19].copy_from_slice(&s.intensity.to_array());
        h[20..23].copy_from_slice(&s.ambient.to_array());
    }
    if let Some(s) = &sky {
        h[19] = sky_off as f32;
        h[23] = s.cell;
        h[24] = s.x0;
        h[25] = s.z0;
        h[26] = s.w as f32;
        h[27] = s.h as f32;
    }
    h[28] = if moon_shadow { 1.0 } else { 0.0 };
    let _ = world.resource_mut::<Assets<ShaderBuffer>>().insert(BUFFER.id(), ShaderBuffer::new(bytemuck_f32(&buf), RenderAssetUsages::RENDER_WORLD));
    touch_materials(world);
    {
        let mut l = world.resource_mut::<Lit>();
        l.lights = lights;
        l.sun = sun;
        l.buffer_dirty = false;
    }
    crate::wlog!("свет: буфер {} КБ за {:.0} мс", buf.len() * 4 / 1024, t.elapsed().as_secs_f32() * 1000.0);
}

/// Where the game stops drawing the map: the master env_fog_controller's farz (−1 or 0 is off), fog on or off:
/// the engine's GetZFar takes farz whenever it is above zero. The view leaves it out while the person has the
/// fog switched off or looks at the whole map (`camera_flag`).
fn map_farz(doc: &crate::doc::Doc) -> Option<f32> {
    let (_, e) = crate::world::fog_controller(doc)?;
    e.get("farz").and_then(|v| v.trim().parse::<f32>().ok()).filter(|z| *z > 0.0)
}

/// What the map's fog controller shows: (its fog is on, it cuts the view at farz).
fn map_fog(doc: &crate::doc::Doc) -> (bool, bool) {
    let on = crate::world::fog_controller(doc).is_some_and(|(_, e)| e.get("fogenable").is_none_or(|v| v.trim() != "0"));
    (on, map_farz(doc).is_some())
}

/// One record per drawn model, and the MeshTag on its parts pointing at it.
/// A model's `$illumposition` (studiohdr_t, after the eye position), in Bevy model space.
pub(crate) fn illum_position(b: &[u8]) -> Option<Vec3> {
    if b.get(0..4) != Some(b"IDST") {
        return None;
    }
    let f = |o: usize| b.get(o..o + 4).map(|s| f32::from_le_bytes([s[0], s[1], s[2], s[3]]));
    let p = [f(92)?, f(96)?, f(100)?];
    p.iter().all(|v| v.is_finite()).then(|| Vec3::from_array(crate::scene::to_bevy32(p)))
}

/// What the props' light records were computed for: the build shown and the document revision.
type PropsFor = (usize, u64, Option<Instant>);

/// The props' light records: each is the build's light at one prop, traced against the world, and a big map has
/// thousands of props. They are traced off the frame; until they arrive the old ones stay (a prop new since then
/// takes the fast light).
fn start_props(world: &mut World) {
    let Some(bake) = world.resource::<Lit>().bake.clone() else {
        let mut l = world.resource_mut::<Lit>();
        if !l.records.is_empty() || l.props_for.is_some() {
            l.records.clear();
            l.prop_tags.clear();
            l.props_for = None;
            l.props_job = None;
            l.buffer_dirty = true;
        }
        return;
    };
    let key = (Arc::as_ptr(&bake) as usize, world.resource::<crate::editor::Editor>().revision, world.resource::<Lit>().loaded_at);
    {
        let l = world.resource::<Lit>();
        if l.props_for == Some(key) || l.props_job.as_ref().is_some_and(|j| j.1 == key) || l.last_edit.is_some() {
            return;
        }
    }
    let bvh = world.resource::<crate::editor::Editor>().world_bvh.clone();
    let vfs_id = world.get_resource::<crate::assets::Lib>().map_or(0, |l| Arc::as_ptr(&l.vfs) as usize);
    let mut illum = std::mem::take(&mut world.resource_mut::<Lit>().illum);
    if world.resource::<Lit>().illum_vfs != vfs_id {
        illum.clear();
        world.resource_mut::<Lit>().illum_vfs = vfs_id;
    }
    let scene = crate::proplight::Scene::of(world);
    let roots: Vec<(u64, Entity, Vec3, Option<(Vec3, Vec3)>)> = {
        let ents = world.resource::<Ents>();
        let ed = world.resource::<crate::editor::Editor>();
        let vfs = world.get_resource::<crate::assets::Lib>().map(|l| l.vfs.clone());
        let mut q = world.try_query::<(Entity, &EntRoot, &Kind)>().unwrap();
        q.iter(world)
            .filter(|(_, _, k)| matches!(k, Kind::Model { .. }))
            .filter_map(|(e, r, _)| {
                let p = ents.pick.get(&r.id)?;
                // the engine lights a prop at origin + illumposition, not at the middle of its box: a model whose
                // mesh lies to one side of its origin is lit where the origin stands (against a wall: in it)
                let at = ed.doc.get(r.id).and_then(|d| {
                    let m = crate::vfs::normalize(d.get("model")?);
                    let ip = *illum.entry(m.clone()).or_insert_with(|| vfs.as_ref().and_then(|v| v.read(&m)).and_then(|b| illum_position(&b)));
                    Some(crate::editor::ent_transform(d).transform_point(ip?))
                });
                // the build moves the lighting point of a model lit from under water, inside a block or from the
                // shade under most of it (proplight.rs): the view takes the same point
                let moved = ed.doc.get(r.id).is_some_and(|d| d.class().to_ascii_lowercase().starts_with("prop_") && d.get("lightingorigin").is_none_or(|v| v.trim().is_empty()));
                Some((r.id, e, at.unwrap_or((p.lo + p.hi) * 0.5), moved.then_some((p.lo, p.hi))))
            })
            .collect()
    };
    world.resource_mut::<Lit>().illum = illum;
    // changed since the build: props not where the build has them, lights the build does not have
    let (props_changed, lights_changed) = {
        let ed = world.resource::<crate::editor::Editor>();
        let mut pc = 0;
        let mut lc = 0;
        for (_, e) in ed.doc.points() {
            let cls = e.class().to_ascii_lowercase();
            let o = e.vec3("origin").unwrap_or([0.0; 3]);
            let key = [o[0].round() as i32, o[1].round() as i32, o[2].round() as i32];
            if cls == "prop_static" {
                let m = e.get("model").unwrap_or("").to_ascii_lowercase();
                if !bake.static_props.contains(&(m, key)) {
                    pc += 1;
                }
            } else if (cls == "light" || cls == "light_spot") && !bake.light_origins.contains(&key) {
                lc += 1;
            }
        }
        (pc, lc)
    };
    let (tx, rx) = mpsc::channel();
    crate::bg::spawn(move || {
        use rayon::prelude::*;
        let recs: Vec<[f32; PROP_REC]> = crate::bg::low_pool().install(|| {
            roots
                .par_iter()
                .map(|(_, _, c, bx)| {
                    let at = litbake::src(*c);
                    let moved = bx.and_then(|(lo, hi)| {
                        let (a, b) = (litbake::src(lo), litbake::src(hi));
                        scene.lighting_point(at, a.min(b), a.max(b))
                    });
                    bake.prop_record(moved.unwrap_or(at), &bvh)
                })
                .collect()
        });
        let _ = tx.send(PropsDone { roots: roots.into_iter().map(|(id, e, _, _)| (id, e)).collect(), recs, props_changed, lights_changed });
    });
    world.resource_mut::<Lit>().props_job = Some((Mutex::new(rx), key));
}

struct PropsDone {
    roots: Vec<(u64, Entity)>,
    recs: Vec<[f32; PROP_REC]>,
    props_changed: usize,
    lights_changed: usize,
}

/// Records traced for `key` describe the map now only if the build, the document revision and the map are the same.
fn props_still_fit(now: (Option<usize>, u64, Option<Instant>), key: PropsFor) -> bool {
    now == (Some(key.0), key.1, key.2)
}

fn poll_props(world: &mut World) {
    let got = world.resource::<Lit>().props_job.as_ref().and_then(|j| j.0.lock().unwrap().try_recv().ok().map(|d| (d, j.1)));
    let Some((d, key)) = got else { return };
    world.resource_mut::<Lit>().props_job = None;
    // traced for another build, map or state of the map (a prop moved or deleted since): dropped, the next
    // pass starts over
    let now = (world.resource::<Lit>().bake.as_ref().map(|b| Arc::as_ptr(b) as usize), world.resource::<crate::editor::Editor>().revision, world.resource::<Lit>().loaded_at);
    if !props_still_fit(now, key) {
        return;
    }
    let mut out = Vec::with_capacity(d.recs.len() * PROP_REC);
    let mut tags = HashMap::new();
    for (k, ((id, root), r)) in d.roots.iter().zip(d.recs.iter()).enumerate() {
        out.extend_from_slice(r);
        let tag = k as u32 + 1;
        tags.insert(*id, tag);
        let kids: Vec<Entity> = world.get::<Children>(*root).map(|c| c.iter().collect()).unwrap_or_default();
        for c in kids {
            if world.get::<Mesh3d>(c).is_some() {
                world.entity_mut(c).insert(MeshTag(tag));
            }
        }
    }
    let mut l = world.resource_mut::<Lit>();
    l.prop_tags = tags;
    l.records = out;
    l.stats.props_changed = d.props_changed;
    l.stats.lights_changed = d.lights_changed;
    l.props_for = Some(key);
    l.buffer_dirty = true;
}

// ------------------------------------------------------------------------------------------ meshes

fn read_mesh(m: &Mesh) -> Option<MeshIn> {
    let pos = m.attribute(Mesh::ATTRIBUTE_POSITION)?.as_float3()?.to_vec();
    let nrm = m.attribute(Mesh::ATTRIBUTE_NORMAL)?.as_float3()?.to_vec();
    let uv = match m.attribute(Mesh::ATTRIBUTE_UV_0)? {
        VertexAttributeValues::Float32x2(v) => v.clone(),
        _ => return None,
    };
    let col = match m.attribute(Mesh::ATTRIBUTE_COLOR) {
        Some(VertexAttributeValues::Float32x4(v)) => Some(v.clone()),
        _ => None,
    };
    let idx = match m.indices()? {
        Indices::U32(v) => v.clone(),
        Indices::U16(v) => v.iter().map(|i| *i as u32).collect(),
    };
    Some(MeshIn { pos, nrm, uv, col, idx })
}

fn show_again(world: &mut World, e: Entity) {
    if world.resource_mut::<Lit>().hidden.remove(&e) {
        if let Ok(mut em) = world.get_entity_mut(e) {
            em.insert(Visibility::Inherited);
        }
    }
}

fn cut_meshes(world: &mut World, budget: Duration) {
    let t = Instant::now();
    let bake = world.resource::<Lit>().bake.clone().unwrap();
    if world.resource::<Lit>().mat_names.is_empty() {
        let names: HashMap<AssetId<WfMaterial>, String> = world.resource::<Lib>().mats.iter().map(|(k, h)| (h.id(), k.clone())).collect();
        world.resource_mut::<Lit>().mat_names = names;
    }
    let now = Instant::now();
    let (todo, waiting): (Vec<(Entity, Handle<Mesh>, AssetId<WfMaterial>, Option<String>)>, usize) = {
        let mut seen = std::mem::take(&mut world.resource_mut::<Lit>().fresh);
        let made = &world.resource::<Lit>().made;
        let mut q = world.try_query_filtered::<(Entity, &Mesh3d, &MeshMaterial3d<WfMaterial>, Option<&WorldChunk>), With<WorldPart>>().unwrap();
        let all: Vec<_> = q.iter(world).filter(|(_, m, _, _)| !made.contains(&m.0.id())).map(|(e, m, mat, ch)| (e, m.0.clone(), mat.0.id(), ch.map(|c| c.0.0.clone()))).collect();
        // a brush being dragged or sculpted ground gets a new mesh every frame: it is cut once it holds still,
        // and meanwhile shows the fast light, hatched as not in the build
        let mut ready = Vec::new();
        let mut waiting = 0;
        let mut reshow = Vec::new();
        let mut keep = HashMap::new();
        for x in all {
            if world.resource::<Lit>().hidden.contains(&x.0) {
                reshow.push(x.0);
            }
            let since = match seen.get(&x.0) {
                Some((id, t)) if *id == x.1.id() => *t,
                _ => now,
            };
            keep.insert(x.0, (x.1.id(), since));
            if world.resource::<Lit>().stats.meshes_cut == 0 || now.duration_since(since) >= FRESH {
                ready.push(x);
            } else {
                waiting += 1;
            }
        }
        seen.clear();
        seen.extend(keep);
        world.resource_mut::<Lit>().fresh = seen;
        // a part hidden after an empty cut got a new mesh: shown until its own cut says otherwise
        for e in reshow {
            show_again(world, e);
        }
        (ready, waiting)
    };
    // parts gone with an edit: their uncut meshes are not kept for them
    {
        let gone: Vec<Entity> = world.resource::<Lit>().orig.keys().copied().filter(|e| world.get_entity(*e).is_err()).collect();
        let mut l = world.resource_mut::<Lit>();
        for e in gone {
            l.orig.remove(&e);
        }
    }
    let mut done = 0;
    for (e, h, mat, chunk_mat) in &todo {
        if t.elapsed() > budget {
            break;
        }
        world.resource_mut::<Lit>().orig.insert(*e, h.clone());
        let name = chunk_mat.clone().or_else(|| world.resource::<Lit>().mat_names.get(mat).cloned()).unwrap_or_default();
        let Some(mesh_in) = world.resource::<Assets<Mesh>>().get(h).and_then(read_mesh) else {
            // a mesh without a CPU copy can not be cut; leave it to the fast light
            world.resource_mut::<Lit>().made.insert(h.id());
            continue;
        };
        let tris_in = mesh_in.idx.len() / 3;
        let out = bake.cut(&mesh_in, &name);
        let tris_out = out.pos.len() / 3;
        if out.pos.is_empty() {
            // only degenerate triangles: Bevy's mesh allocator logs «Use-after-free» for an empty mesh
            world.resource_mut::<Lit>().made.insert(h.id());
            world.entity_mut(*e).insert(Visibility::Hidden);
            world.resource_mut::<Lit>().hidden.insert(*e);
            done += 1;
            continue;
        }
        let mut mesh = Mesh::new(bevy::mesh::PrimitiveTopology::TriangleList, RenderAssetUsages::default());
        let n = out.pos.len() as u32;
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, out.pos);
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, out.nrm);
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, out.uv);
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_1, out.uv_b);
        if let Some(c) = out.col {
            mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, c);
        }
        mesh.insert_indices(Indices::U32((0..n).collect()));
        let nh = world.resource_mut::<Assets<Mesh>>().add(mesh);
        {
            let mut l = world.resource_mut::<Lit>();
            l.made.insert(nh.id());
            l.stats.baked_area += out.baked_area;
            l.stats.unbaked_area += out.unbaked_area;
            l.stats.unbaked_faces += out.unbaked_faces;
            l.stats.meshes_cut += 1;
            l.stats.tris_in += tris_in;
            l.stats.tris_out += tris_out;
        }
        world.entity_mut(*e).insert(Mesh3d(nh));
        done += 1;
    }
    if done > 0 && done == todo.len() && waiting == 0 {
        // meshes replaced by edits since: their ids only grow the set
        let live: HashSet<AssetId<Mesh>> = world.resource::<Assets<Mesh>>().ids().collect();
        world.resource_mut::<Lit>().made.retain(|id| live.contains(id));
    }
    let mut l = world.resource_mut::<Lit>();
    l.stats.meshes_left = todo.len() - done.min(todo.len()) + waiting;
    if done > 0 {
        l.stats.cut_ms += t.elapsed().as_secs_f32() * 1000.0;
        if l.stats.meshes_left == 0 {
            let st = l.stats.clone();
            crate::wlog!(
                "свет сборки разложен: {} сеток, треугольников {} → {}, за {:.0} мс, без света сборки {:.1}% площади",
                st.meshes_cut,
                st.tris_in,
                st.tris_out,
                st.cut_ms,
                100.0 * st.unbaked_area / (st.baked_area + st.unbaked_area).max(1.0)
            );
        }
    }
}

// ------------------------------------------------------------------------------------------ lights and camera

fn quality(world: &World) -> (usize, bool) {
    let l = world.resource::<Lit>();
    let q = QUALITY[l.quality.min(QUALITY.len() - 1)];
    (q.1, q.2)
}

/// Moons and shadowed engine lights in the world, for the checks: one moon at most, lights only in the fast view.
pub fn light_counts(world: &mut World) -> (usize, usize) {
    let moons = world.query_filtered::<Entity, With<crate::env::Moon>>().iter(world).count();
    let shadow = world.query_filtered::<Entity, With<ShadowLight>>().iter(world).count();
    (moons, shadow)
}

fn remove_shadow_lights(world: &mut World) {
    let old: Vec<Entity> = world.query_filtered::<Entity, With<ShadowLight>>().iter(world).collect();
    for e in old {
        world.entity_mut(e).despawn();
    }
}

/// The lights nearest the camera also exist as engine lights with shadow maps; wf.wgsl takes back the
/// share their shadow hides. The light's index rides in `radius` (index + 1).
const SLOT_GRACE: std::time::Duration = std::time::Duration::from_millis(300);

/// When each light was last in the view, for [`SLOT_GRACE`].
#[derive(Resource, Default)]
struct ShadowSeen(HashMap<usize, std::time::Instant>);

/// Frames slower than this with lamp shadows on halve the lamps that keep one.
const SLOW_MS: f32 = 28.0;

/// Every shadowed lamp is six more views, and bevy's cost per view grows with the map, not with what the
/// lamp lights: 4 lamps take a 16k-prop map from 75 to 15 fps. While the median frame of the last second
/// stays over [`SLOW_MS`] with lamps shadowed, half of them lose the shadow for a try; the cut stays only
/// if frames got clearly faster (other load on the machine is not the lamps' doing), until quality or map
/// change.
fn shadow_cap(world: &mut World, n: usize) -> usize {
    let key = (world.resource::<Lit>().quality, world.resource::<Lit>().loaded_at);
    let held = world.query_filtered::<(), With<ShadowLight>>().iter(world).count();
    let limit = {
        let focused = world.query_filtered::<&Window, With<bevy::window::PrimaryWindow>>().iter(world).next().is_none_or(crate::input::in_front);
        let set = world.resource::<crate::settings::Settings>();
        if !focused && set.background_fps > 0 { set.background_fps } else { set.fps_limit }
    };
    // a slow map gives few frames a second: take a longer window then, so the cut can still start
    let (median, frames, window) = {
        let p = world.resource::<crate::perf::Perf>();
        let (m, n) = p.median_ms(1.0);
        if n >= 10 { (m, n, 1.0) } else { let (m, n) = p.median_ms(5.0); (m, n, 5.0) }
    };
    let busy = world.resource::<crate::actions::Actions>().saving() || world.resource::<Lit>().busy();
    let auto = world.resource::<crate::settings::Settings>().shadow_auto_cut;
    let mut l = world.resource_mut::<Lit>();
    if !auto {
        l.shadow_cap = None;
        l.cap_for = None;
        l.cap_probe = None;
        return n;
    }
    if l.cap_for != Some(key) {
        l.cap_for = Some(key);
        l.shadow_cap = None;
        l.cap_probe = None;
        l.cap_cool = None;
        l.cap_raise = None;
    }
    let now = Instant::now();
    if l.cap_held.0 != held || l.cap_held.1.is_none() {
        l.cap_held = (held, Some(now));
    }
    // a frame limit near the threshold would read as slowness
    let limited = limit > 0 && 1000.0 / limit as f32 > SLOW_MS * 0.7;
    // the window must hold only frames drawn with the current number of shadows
    let settled = l.cap_held.1.is_some_and(|t| now.duration_since(t).as_secs_f32() > window + 0.2);
    let measured = settled && !limited && !busy && frames >= 8;
    if let Some((prev, before, at)) = l.cap_probe {
        if measured {
            l.cap_probe = None;
            if median < before * 0.75 {
                info!("lamp shadows: cut kept, median frame {before:.0} -> {median:.0} ms");
                l.cap_raise = Some(now + Duration::from_secs(60));
            } else {
                info!("lamp shadows: cut undone, median frame {before:.0} -> {median:.0} ms");
                l.shadow_cap = prev;
                l.cap_cool = Some(now + Duration::from_secs(30));
            }
            l.cap_held = (held, Some(now));
        } else if now.duration_since(at) > Duration::from_secs(10) {
            // never measured (saving, building, a frame limit): undo, and wait as after a failed try
            l.cap_probe = None;
            l.shadow_cap = prev;
            l.cap_cool = Some(now + Duration::from_secs(30));
            l.cap_held = (held, Some(now));
        }
    } else if let Some(c) = l.shadow_cap.filter(|_| measured && median < SLOW_MS * 0.5 && l.cap_raise.is_some_and(|t| now > t)) {
        // the machine may have been busy with something else when the cut was made: give one lamp back
        // now and then while there is plenty of headroom; a slow result is cut again the normal way
        info!("lamp shadows {c} -> {}: median frame {median:.0} ms", c + 1);
        l.shadow_cap = if c + 1 >= n { None } else { Some(c + 1) };
        l.cap_raise = Some(now + Duration::from_secs(60));
        l.cap_held = (held, Some(now));
    } else if held > 0 && measured && median > SLOW_MS && l.cap_cool.is_none_or(|t| now > t) {
        let cap = held / 2;
        info!("lamp shadows {held} -> {cap} for a try: median frame {median:.0} ms");
        l.cap_probe = Some((l.shadow_cap, median, now));
        l.shadow_cap = Some(cap);
        l.cap_held = (held, Some(now));
    }
    l.shadow_cap.map_or(n, |c| n.min(c))
}

fn shadow_lights(world: &mut World) {
    let (n, _) = quality(world);
    let n = if world.resource::<Lit>().mode == Mode::Baked { 0 } else { n };
    let n = if n > 0 { shadow_cap(world, n) } else { n };
    if n == 0 {
        remove_shadow_lights(world);
        if let Some(mut seen) = world.get_resource_mut::<ShadowSeen>() {
            seen.0.clear();
        }
        return;
    }
    let Some((cam, frustum)) = world.query_filtered::<(&GlobalTransform, &bevy::camera::primitives::Frustum), With<MainCam>>().iter(world).next().map(|(t, f)| (t.translation(), *f)) else { return };
    // a light whose reach misses the view lights nothing on screen, so its shadow slot goes to the next
    // one; a light that has a slot keeps it for SLOT_GRACE after leaving the view, so turning the camera
    // does not rebuild shadow maps back and forth
    let held: HashSet<usize> = world.query::<&ShadowLight>().iter(world).map(|s| s.0).collect();
    let now = std::time::Instant::now();
    let mut seen = std::mem::take(&mut world.get_resource_or_insert_with(ShadowSeen::default).0);
    let mut near: Vec<(f32, usize)> = {
        let l = world.resource::<Lit>();
        l.lights
            .iter()
            .enumerate()
            .filter_map(|(i, x)| {
                let p = bv(x.origin);
                let radius = x.reach();
                let dist2 = p.distance_squared(cam);
                if dist2 >= (1.25 * radius).powi(2) {
                    return None;
                }
                let on = frustum.intersects_sphere(&bevy::camera::primitives::Sphere { center: p.into(), radius }, false);
                if on {
                    seen.insert(i, now);
                }
                (on || (held.contains(&i) && seen.get(&i).is_some_and(|t| now.duration_since(*t) < SLOT_GRACE)))
                    .then(|| (dist2.sqrt() - 0.25 * radius, i))
            })
            .collect()
    };
    seen.retain(|_, t| now.duration_since(*t) < SLOT_GRACE);
    world.resource_mut::<ShadowSeen>().0 = seen;
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    near.truncate(n);
    let want: HashSet<usize> = near.iter().map(|x| x.1).collect();
    let have: Vec<(Entity, usize)> = world.query::<(Entity, &ShadowLight)>().iter(world).map(|(e, s)| (e, s.0)).collect();
    let mut kept = HashSet::new();
    for (e, i) in have {
        if want.contains(&i) && kept.insert(i) {
            continue;
        }
        world.entity_mut(e).despawn();
    }
    for i in want {
        if kept.contains(&i) {
            continue;
        }
        let l = world.resource::<Lit>().lights[i].clone();
        let at = bv(l.origin);
        let range = l.reach();
        if l.spot {
            let d = bv(l.dir).normalize_or(Vec3::NEG_Y);
            let up = if d.y.abs() > 0.99 { Vec3::X } else { Vec3::Y };
            world.spawn((
                SpotLight {
                    intensity: 1.0,
                    range,
                    radius: i as f32 + 1.0,
                    shadow_maps_enabled: true,
                    outer_angle: l.stopdot2.clamp(-1.0, 1.0).acos().min(1.55),
                    inner_angle: l.stopdot.clamp(-1.0, 1.0).acos().min(1.55),
                    ..default()
                },
                Transform::from_translation(at).looking_to(d, up),
                ShadowLight(i),
            ));
        } else {
            world.spawn((PointLight { intensity: 1.0, range, radius: i as f32 + 1.0, shadow_maps_enabled: true, ..default() }, Transform::from_translation(at), ShadowLight(i)));
        }
    }
}

fn camera_flag(world: &mut World) {
    let (mode, overlay, hatch, exposure) = {
        let l = world.resource::<Lit>();
        (l.mode, l.overlay, l.hatch, l.exposure)
    };
    // the far clip off rides here too (+4 on the overlay channel): a change of the light buffer makes every
    // material rebuild its bind group, a hitch of a few hundred ms on a big map for a click on «Туман»
    let clip_off = world.get_resource::<crate::env::EnvState>().is_some_and(|e| e.no_fog || e.fog_off);
    {
        let mut l = world.resource_mut::<Lit>();
        let farz = l.map_farz.filter(|_| !clip_off);
        if l.farz != farz {
            l.farz = farz;
        }
    }
    // shot cameras see what the main view sees
    let cams: Vec<Entity> = world.query_filtered::<Entity, (Or<(With<MainCam>, With<crate::actions::ShotCam>)>, Without<crate::actions::EvenShot>)>().iter(world).collect();
    for c in cams {
        if mode == Mode::Flat {
            world.entity_mut(c).remove::<AmbientLight>();
        } else {
            let a = AmbientLight {
                color: Color::linear_rgba(
                    mode.code(),
                    (if std::env::var_os("WF_LIGHT_DEBUG_COLORS").is_some() { 2.0 } else if overlay { 1.0 } else { 0.0 }) + if clip_off { 4.0 } else { 0.0 },
                    if hatch { -exposure } else { exposure },
                    -1.0,
                ),
                brightness: 1.0,
                ..default()
            };
            if world.get::<AmbientLight>(c).map(|x| x.color != a.color).unwrap_or(true) {
                world.entity_mut(c).insert(a);
            }
        }
    }
}

impl Lit {
    /// The moon casts shadows: the fast view at any quality but «без теней». The build already has them.
    pub fn moon_shadow(&self) -> bool {
        self.mode == Mode::Fast && QUALITY[self.quality.min(QUALITY.len() - 1)].2
    }

    /// Still reading the build, cutting meshes or tracing the sky cover.
    /// Shadow setting from outside the light panel (the picture presets).
    pub fn set_quality(&mut self, q: usize) {
        self.quality = q.min(QUALITY.len() - 1);
        self.buffer_dirty = true;
    }

    /// «Светлее, чтобы работать» on or off. Off goes straight back to the game's exposure, without a fade.
    pub fn set_brighter(&mut self, on: bool) {
        if self.brighter == on {
            return;
        }
        self.brighter = on;
        self.exposure_range = self.work_range();
        self.exposure_probe = None;
        self.exposure_view += 1;
        if !on {
            self.exposure = 1.0;
            self.exposure_aim = 1.0;
        }
    }

    /// The exposure range in view: the work light lifts up to four stops over the game, aimed like the engine's
    /// auto exposure.
    fn work_range(&self) -> (f32, f32) {
        if self.brighter { (self.exposure_base.0, WORK_LIGHT_MAX) } else { self.exposure_base }
    }

    /// How many times brighter than the game the view is drawn now (1 in the game's own exposure).
    pub fn lift(&self) -> f32 {
        if self.brighter { self.exposure.max(1.0) } else { 1.0 }
    }

    /// The game light's exposure is still fading toward its aim: it moves only while frames are drawn.
    pub fn adapting(&self) -> bool {
        self.mode != Mode::Flat && (self.exposure_aim - self.exposure).abs() > 0.005
    }

    pub fn busy(&self) -> bool {
        self.want.is_some()
            || self.job.is_some()
            || self.sky_job.is_some()
            || (self.mode == Mode::Baked && self.props_job.is_some())
            || (self.mode != Mode::Flat && self.buffer_dirty)
            || (self.mode == Mode::Baked && self.error.is_none() && (self.bake.is_none() || self.stats.meshes_left > 0 || self.stats.meshes_cut == 0))
    }
}

/// Short line for the view's status: how old the light is and what changed since.
pub fn status(l: &Lit) -> String {
    // what a dark place looks like is the point of this view: first say whose brightness it is
    let exposure = if l.mode == Mode::Flat {
        String::new()
    } else if l.brighter {
        format!("СВЕТЛЕЕ, ЧЕМ В ИГРЕ, в {} · ", times(l.lift()))
    } else {
        "яркость как в игре · ".to_string()
    };
    if l.mode == Mode::Fast && l.unlit {
        return exposure + "на карте нет ни ламп, ни луны: игра рисует такую карту ровно, без теней. Поставьте лампу или выберите «Время суток»";
    }
    exposure + &status_light(l)
}

/// «2 раза», «5,5 раза»: how much the work light lifts the view.
fn times(k: f32) -> String {
    let k = (k * 2.0).round() / 2.0;
    if k.fract() == 0.0 {
        let n = k as usize;
        format!("{n} {}", crate::names::plural(n, "раз", "раза", "раз"))
    } else {
        format!("{} раза", format!("{k:.1}").replace('.', ","))
    }
}

fn status_light(l: &Lit) -> String {
    match l.mode {
        Mode::Flat => String::new(),
        Mode::Fast => {
            let (n, moon) = (QUALITY[l.quality.min(QUALITY.len() - 1)].1.min(l.lights.len()), QUALITY[l.quality.min(QUALITY.len() - 1)].2);
            // a cut still on trial may be undone within a second: say nothing until it is kept
            let cut = l.shadow_cap.filter(|c| l.cap_probe.is_none() && *c < n);
            let shadows = match (moon, n, cut) {
                (false, _, _) => "теней нет".to_string(),
                (true, 0, _) => "тени только от луны: лампы светят сквозь вещи".to_string(),
                (true, n, None) => format!("тени от луны и {n} {}", lamps(n)),
                (true, n, Some(0)) => format!("тени только от луны: с тенями {n} {} кадр был слишком долгим", lamps(n)),
                (true, n, Some(c)) => format!("тени от луны и {c} {} из {n}: с большим числом кадр слишком долгий", lamps(c)),
            };
            format!("{shadows} · {} света, без отражённого: в домах темнее, чем после сборки", crate::names::count(l.lights.len(), "источник", "источника", "источников"))
        }
        Mode::Baked => {
            if let Some(e) = &l.error {
                return e.clone();
            }
            let Some(b) = &l.bake else { return "читаю свет сборки…".into() };
            let age = b.built.and_then(|t| SystemTime::now().duration_since(t).ok()).map(ago).unwrap_or_else(|| "неизвестно когда".into());
            let changed = l.stats.props_changed + l.stats.lights_changed;
            let file = b.path.file_name().map(|f| f.to_string_lossy().to_string()).unwrap_or_default();
            // the line is cut to the bar's width: what the person needs goes first, the accuracy note last
            let mut s = format!("свет сборки {file} {age}");
            if changed > 0 {
                s += &format!(", после неё изменено {changed} {}: на них свет показан приблизительно", things(changed));
            }
            if l.edited_since_build {
                // blocks and ground keep the light they had in the build until it is made again
                s += " · карта изменена после сборки: у изменённого свет старый, его покажет новая сборка";
            }
            if l.stats.meshes_left > 0 {
                s += &format!(" · раскладываю: осталось {}", l.stats.meshes_left);
            }
            s + " · сверено с игрой 30.11: улица до +13 %, подземелья ±2 %, тёмные комнаты ±5 %"
        }
    }
}

fn ago(d: Duration) -> String {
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

fn lamps(n: usize) -> &'static str {
    crate::names::plural(n, "ближней лампы", "ближних ламп", "ближних ламп")
}

fn things(n: usize) -> &'static str {
    let (a, b) = (n % 10, n % 100);
    if a == 1 && b != 11 {
        "вещь"
    } else if (2..=4).contains(&a) && !(12..=14).contains(&b) {
        "вещи"
    } else {
        "вещей"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lights_reach_every_intersected_cell_but_not_distant_floors() {
        let lamp = |z: f32| DocLight {
            id: 1, origin: Vec3::new(-640.0, 75.0, z), spot: false, intensity: Vec3::ONE,
            attn: [1.0, 0.0, 0.0], radius: 480.0, dir: Vec3::ZERO, stopdot: 0.0,
            stopdot2: 0.0, exponent: 0.0, fade: (0.0, -1.0),
        };
        let lights = [lamp(-8200.0), lamp(20.0), lamp(120.0)];
        let grid = LightGrid::build(&lights);
        let at = |p: Vec3| {
            let a = ((p - grid.lo) / grid.cell).floor().as_uvec3();
            &grid.cells[((a.y * grid.dims.z + a.z) * grid.dims.x + a.x) as usize]
        };
        assert_eq!(at(bv(lights[0].origin)), &[0]);
        assert_eq!(at(bv(lights[1].origin)), &[1, 2]);
        for (i, l) in lights.iter().enumerate() {
            for d in [Vec3::X, Vec3::Y, Vec3::Z, Vec3::ONE.normalize()] {
                for sign in [-1.0, 1.0] {
                    assert!(at(bv(l.origin) + d * l.reach() * sign).contains(&(i as u32)));
                }
            }
        }
        assert!(LightGrid::build(&[]).cells.is_empty());
        let huge = LightGrid::build(&[lamp(-1.0e6), lamp(1.0e6)]);
        assert!(huge.cells.len() <= 524_288);
    }

    #[test]
    fn a_fog_controller_with_its_fog_off_still_cuts_the_view() {
        let ent = |id: u32, kv: &str| format!("entity\n{{\n\t\"id\" \"{id}\"\n\t\"classname\" \"env_fog_controller\"\n{kv}}}\n");
        let doc = |ents: String| crate::doc::Doc::from_text("t.vmf".into(), format!("world\n{{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n}}\n{ents}")).unwrap();
        let d = doc(ent(10, "\t\"fogenable\" \"1\"\n\t\"farz\" \"-1\"\n") + &ent(11, "\t\"spawnflags\" \"1\"\n\t\"fogenable\" \"0\"\n\t\"farz\" \"4600\"\n"));
        assert_eq!(map_fog(&d), (false, true));
        assert_eq!(map_farz(&d), Some(4600.0));
        let d = doc(ent(10, "\t\"fogenable\" \"1\"\n"));
        assert_eq!(map_fog(&d), (true, false));
    }

    #[test]
    fn a_map_without_lights_says_it_is_drawn_fullbright() {
        let mut l = Lit { mode: Mode::Fast, unlit: true, ..Default::default() };
        assert!(status(&l).contains("нет ни ламп, ни луны"), "{}", status(&l));
        l.unlit = false;
        assert!(!status(&l).contains("нет ни ламп"), "{}", status(&l));
    }

    #[test]
    fn the_fast_view_says_which_shadows_are_on() {
        let mut l = Lit { mode: Mode::Fast, quality: 2, ..Default::default() };
        assert!(status_light(&l).starts_with("тени только от луны: лампы светят сквозь вещи · 0 источников"), "{}", status_light(&l));
        let lamp = crate::litbake::DocLight { id: 0, origin: Vec3::ZERO, spot: false, intensity: Vec3::ONE, attn: [0.0, 0.0, 1.0], radius: 0.0, dir: Vec3::Z, stopdot: 0.0, stopdot2: 0.0, exponent: 0.0, fade: (0.0, 0.0) };
        l.lights = vec![lamp; 6];
        assert!(status_light(&l).starts_with("тени от луны и 4 ближних ламп ·"), "{}", status_light(&l));
        l.shadow_cap = Some(1);
        assert!(status_light(&l).starts_with("тени от луны и 1 ближней лампы из 4: с большим числом кадр слишком долгий"), "{}", status_light(&l));
        l.shadow_cap = Some(0);
        assert!(status_light(&l).starts_with("тени только от луны:"), "{}", status_light(&l));
        l.quality = 0;
        assert!(status_light(&l).starts_with("теней нет"), "{}", status_light(&l));
        l.mode = Mode::Baked;
        l.bake = None;
        assert_eq!(status_light(&l), "читаю свет сборки…");
        assert_eq!(status(&l), "яркость как в игре · читаю свет сборки…");
        l.brighter = true;
        l.exposure = 4.0;
        assert!(status(&l).starts_with("СВЕТЛЕЕ, ЧЕМ В ИГРЕ, в 4 раза · "), "{}", status(&l));
        l.mode = Mode::Flat;
        assert_eq!(status(&l), "");
    }

    #[test]
    fn prop_records_for_an_older_map_state_are_dropped() {
        let t = Some(Instant::now());
        let key: PropsFor = (7, 12, t);
        assert!(props_still_fit((Some(7), 12, t), key));
        // a prop moved or deleted after the trace started
        assert!(!props_still_fit((Some(7), 13, t), key));
        assert!(!props_still_fit((Some(8), 12, t), key));
        assert!(!props_still_fit((None, 12, t), key));
        assert!(!props_still_fit((Some(7), 12, Some(Instant::now() + Duration::from_secs(1))), key));
    }

    #[test]
    fn a_hidden_part_with_a_new_mesh_shows_again() {
        let mut world = World::new();
        world.insert_resource(Lit::default());
        let e = world.spawn(Visibility::Hidden).id();
        world.resource_mut::<Lit>().hidden.insert(e);
        show_again(&mut world, e);
        assert_eq!(world.get::<Visibility>(e), Some(&Visibility::Inherited));
        assert!(world.resource::<Lit>().hidden.is_empty());
        // a part that was never hidden keeps what the layers gave it
        let f = world.spawn(Visibility::Hidden).id();
        show_again(&mut world, f);
        assert_eq!(world.get::<Visibility>(f), Some(&Visibility::Hidden));
    }

    #[test]
    fn illum_position_is_read_after_the_eye_position() {
        let mut b = vec![0u8; 128];
        b[0..4].copy_from_slice(b"IDST");
        for (k, v) in [1.5f32, -2.0, 3.25].iter().enumerate() {
            b[92 + k * 4..96 + k * 4].copy_from_slice(&v.to_le_bytes());
        }
        // Source (x, y, z) -> Bevy (x, z, -y)
        assert_eq!(illum_position(&b), Some(Vec3::new(1.5, 3.25, 2.0)));
        assert_eq!(illum_position(b"MDLX"), None);
    }

    #[test]
    fn material_preview_defaults_to_ordinary_and_stays_independent_of_light_mode() {
        let mut world = World::new();
        world.insert_resource(Lit::default());
        assert_eq!(world.resource::<Lit>().material_preview, crate::material::MaterialPreview::Ordinary);
        world.resource_mut::<Lit>().material_preview = crate::material::MaterialPreview::Dx12;
        set_mode(&mut world, Mode::Fast);
        assert_eq!(world.resource::<Lit>().mode, Mode::Fast);
        assert_eq!(world.resource::<Lit>().material_preview, crate::material::MaterialPreview::Dx12);
        set_mode(&mut world, Mode::Flat);
        assert_eq!(world.resource::<Lit>().mode, Mode::Flat);
        assert_eq!(world.resource::<Lit>().material_preview, crate::material::MaterialPreview::Dx12);
        assert_eq!(status(world.resource::<Lit>()), "");
    }
}
