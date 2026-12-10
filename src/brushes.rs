//! Brushes in the editor: picking, selection, whole structures, and the edits on them (move, turn,
//! copy, delete, hide, set down). A brush that is selected or edited is drawn on its own; the merged
//! chunk it came from is rebuilt without it. Displacements stay read-only.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::sync::{Arc, Mutex, mpsc};
use std::time::Instant;

use bevy::prelude::*;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::actions::{Action, ActionResult};
use crate::assets::Lib;
use crate::brushedit::{self, Rigid};
use crate::doc::{Ent, SolidOwner};
use crate::editor::{self, Editor, Ents, Selection, ViewState, WorldPart};
use crate::layers;
use crate::pick::Bvh;
use crate::render::{self, WfMaterial};
use crate::scene::{self, Acc, BrushCtx, BrushSet, ChunkKey, SolidGeo, to_bevy32, to_source};

/// A chunk mesh of the merged world, by its key.
#[derive(Component)]
pub struct WorldChunk(pub ChunkKey);

/// Faces of zones: on a map with many of them they are drawn only in «Игровое».
#[derive(Component)]
pub struct ZoneFaces;

pub fn zone_faces(material: &str) -> bool {
    crate::vfs::normalize(material) == crate::mech::TRIGGER_MATERIAL
}

/// A brush drawn on its own.
#[derive(Component)]
pub struct BrushLive;

/// Brushes bigger than this across are ground shells and slabs: never part of a structure.
const HUGE: f64 = 1500.0;
/// Boxes this close count as touching.
const TOUCH: f64 = 1.0;
/// How far the structure search reaches from the clicked brush, by step of [ and ].
pub const REACH: [f64; 9] = [0.0, 256.0, 512.0, 768.0, 1024.0, 1536.0, 2048.0, 3072.0, f64::INFINITY];
pub const REACH_DEFAULT: usize = 3;
/// A first pick that would take more brushes than this steps the reach down (not below 256): a hall of
/// a dungeon, not the whole dungeon. [ and ] still go anywhere.
const FIRST_PICK_MAX: usize = 120;
/// A point entity this close to a brush of the structure goes with it.
const CARRY_MARGIN: f64 = 8.0;
/// A structure's bottom this far above the ground under it all round is hanging; this deep is sunk.
const HANG_GAP: f64 = 4.0;
const SINK_DEPTH: f64 = 48.0;
/// Classes that belong to the whole map, never to a building.
const GLOBAL_CLASSES: &[&str] = &["light_environment", "env_sun", "shadow_control", "env_fog_controller", "env_skypaint", "env_tonemap_controller", "sky_camera", "env_wind", "info_player_start"];

pub struct Info {
    pub geo: SolidGeo,
    pub owner: SolidOwner,
    pub key: brushedit::SolidKey,
    /// Current faces when they differ from the file's; the file's are in `Brushes::orig`.
    cur: Option<Vec<(ChunkKey, Acc)>>,
}

impl Info {
    pub fn huge(&self) -> bool {
        (0..3).any(|k| self.geo.hi[k] - self.geo.lo[k] > HUGE)
    }
}

/// Records that hold a list of brushes (a moved structure, a separate model), forgotten brush by brush.
fn keyed(op: &str) -> bool {
    matches!(op, "move_structure" | "to_entity")
}

/// A brush record of the edits file that found nothing in this generation.
#[derive(Clone, Debug, Deserialize)]
pub struct Stale {
    pub id: String,
    pub op: String,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub total: usize,
    #[serde(default)]
    pub missing: Vec<Miss>,
    #[serde(default)]
    pub transform: Option<TfRec>,
    #[serde(default)]
    pub solid: Option<Value>,
    /// disp_edit: why the terrain shape was not laid on (changed, power, missing)
    #[serde(default)]
    pub reason: String,
    /// disp_edit: the stored sides that did not lie on, {side, dispinfo}
    #[serde(default)]
    pub sides: Vec<Value>,
    /// disp_edit: other sides of the record did lie on, so the record stays and is rebased on save
    #[serde(default)]
    pub partial: bool,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Miss {
    pub hash: String,
    pub center: [f64; 3],
    pub size: [f64; 3],
    pub target: [f64; 3],
    #[serde(default)]
    pub mats: Vec<String>,
    #[serde(default)]
    pub sides: usize,
}

#[derive(Clone, Copy, Debug, Deserialize)]
pub struct TfRec {
    pub r: [[f64; 3]; 3],
    pub t: [f64; 3],
    #[serde(default = "yes")]
    pub lock: bool,
}

fn yes() -> bool {
    true
}

impl TfRec {
    fn rigid(&self) -> Rigid {
        Rigid { r: self.r, t: self.t, lock: self.lock }
    }
}

#[derive(Resource)]
pub struct Brushes {
    pub info: HashMap<u64, Info>,
    ctx: BrushCtx,
    orig: HashMap<u64, Vec<(ChunkKey, Acc)>>,
    chunks: HashMap<ChunkKey, (Entity, Vec<u64>)>,
    detached: HashSet<u64>,
    live: HashMap<u64, Entity>,
    dirty_chunks: HashSet<ChunkKey>,
    static_tris: Arc<Vec<[Vec3; 3]>>,
    terrain: Option<Arc<Bvh>>,
    terrain_job: Option<Mutex<mpsc::Receiver<Bvh>>>,
    bvh_job: Option<Mutex<mpsc::Receiver<Bvh>>>,
    bvh_dirty: bool,
    /// Brushes changed since the input of the published picking mesh, and since that of the one being built.
    since_pub: HashSet<u64>,
    since_job: HashSet<u64>,
    /// The published picking mesh needs its patch redone from `since_pub`.
    patch_dirty: bool,
    adj: Option<HashMap<u64, Vec<u64>>>,
    /// Brushes by 512-unit column, for vertical rays (ground probes); rebuilt after brush changes.
    cols: std::sync::OnceLock<HashMap<(i64, i64), Vec<u64>>>,
    pub hidden: HashSet<u64>,
    /// Layer switches of the view: «Блоки мира» off, «Вода» off. What is not drawn is not picked.
    off: (bool, bool, bool),
    /// Zones are left out of the view and of picking: many of them, and not «Игровое».
    zones_quiet: bool,
    /// Structures moved this session, for the height check.
    moved: Vec<Vec<u64>>,
    pub stale: Vec<Stale>,
    pub rev: u64,
}

#[derive(Resource, Default)]
pub struct BrushSel {
    pub ids: BTreeSet<u64>,
    pub seed: Option<u64>,
    /// Index into REACH; none for brushes picked one by one.
    pub reach: Option<usize>,
    pub take_along: bool,
    pub carried: Vec<u64>,
    /// The selection and take-along flag `carried` was found for. It is fixed then: a structure that
    /// moves onto other things must not pick them up on the next step. Only things made after it was found
    /// (ids from `carried_mark` on) are looked at again when the map changes: a lamp put into the house
    /// goes along, a barrel the house was moved onto does not.
    carried_key: Option<(Vec<u64>, bool)>,
    carried_mark: u64,
    carried_rev: u64,
    /// Walled in but open to the sky and on bare ground: these stay, and the outline says so.
    pub doubtful: Vec<u64>,
    /// How long finding what goes along took the last time it ran, ms.
    carried_ms: f32,
    pub name: Option<String>,
    pub split_next: bool,
    /// Brushes a hand edit just turned from built parts into plain ones, and how many parts: the card
    /// says so while they stay selected.
    pub released: Option<(BTreeSet<u64>, usize)>,
    /// Pieces of an outline block a hand edit just made plain: the card says so while they stay selected.
    pub outline_plain: Option<BTreeSet<u64>>,
    last_click: Option<(Instant, u64)>,
    /// The brush «Вычесть» cuts out of the others: the one picked last, or the one «Поменять» chose.
    pub cutter: Option<u64>,
    /// Walls «Сделать полым» just made and their thickness: the card says so while they stay selected.
    pub hollowed: Option<(BTreeSet<u64>, f64)>,
    drag: Option<(Transform, Vec<(u64, Transform)>)>,
    /// Blocks inside the selection and on it that go along with it, like `carried`; whole brush entities only.
    pub carried_solids: Vec<u64>,
    /// The last turn: the selection, its box after the turn and the pivot. A selection still standing
    /// exactly there turns about the same pivot again, so four quarter turns bring it back bit for bit.
    turned: Option<(BTreeSet<u64>, [f64; 3], [f64; 3], [f64; 3])>,
    /// The material «Полоса вдоль края» gives the next strip; none: the selection's own main one.
    pub strip_mat: Option<String>,
    /// Delete was asked for with things that would go too: blocks, things going with «Удалить всё», things
    /// going with «Только блоки» (door leaves, decals lying only on these blocks). The question shows until it
    /// is answered or the selection changes.
    pub ask_delete: Option<(usize, usize, usize)>,
}

/// Blocks selected at most for the card to look for edges a strip can follow, and edges it lists.
const EDGE_STRIP_SEL: usize = 200;
const EDGE_STRIP_ROWS: usize = 8;

/// The edge row of «Полоса вдоль края» the pointer is over, and when it was: the view lights that edge.
static EDGE_HOVER: std::sync::Mutex<Option<(usize, Instant)>> = std::sync::Mutex::new(None);

/// Lights edge `k` of the selection in the view for a moment (a row of «Полоса вдоль края» is under the pointer).
pub fn hover_edge(k: usize) {
    *EDGE_HOVER.lock().unwrap_or_else(|e| e.into_inner()) = Some((k, Instant::now()));
}

/// The strip settings the card holds, for the menu and the command: width, height, shift.
pub fn strip_size(ctx: &egui::Context, deep: f64) -> [f64; 3] {
    let id = |k: &str| egui::Id::new(("edge_strip", k));
    ctx.data(|d| [d.get_temp(id("w")).unwrap_or(64.0), d.get_temp(egui::Id::new(("edge_strip", "h", deep.round() as i64))).unwrap_or(deep.round().max(1.0)), d.get_temp(id("s")).unwrap_or(0.0)])
}

/// How near the pulled side of the selection's box a corner must be to go with it, Source units: the end
/// wall of a room goes along whole, the side walls and the floor stretch, a window in the middle stays.
pub const STRETCH_REACH: f64 = 48.0;

/// The brushes `ids` with that end of them moved by `dist` outward through side `side` (−x, +x, −y, +y,
/// −z, +z) of the box round them: every corner within [`STRETCH_REACH`] of that side goes. Brushes with no
/// such corner are left out. New side ids start at the document's next free one; the last one used comes
/// back with the changes.
pub fn stretch_plan(world: &World, ids: &[u64], side: usize, dist: f64) -> Result<(Vec<SolidChange>, u64), String> {
    let (k, up) = (side / 2, side % 2 == 1);
    if k > 2 {
        return Err("stretch: side is 0..5".into());
    }
    let b = world.resource::<Brushes>();
    let set: BTreeSet<u64> = ids.iter().copied().collect();
    let Some((lo, hi)) = b.bounds(&set) else { return Err("Растянуть: выберите блоки".into()) };
    let plane = if up { hi[k] } else { lo[k] };
    let step = if up { dist } else { -dist };
    let through = crate::refusal::STRETCH_THROUGH;
    if hi[k] - lo[k] + dist < 1.0 {
        return Err(through.into());
    }
    let ed = world.resource::<Editor>();
    let mut fresh = ed.doc.peek_id().saturating_sub(1);
    let mut out = Vec::new();
    for id in ids {
        let (Some(text), Some(owner)) = (ed.doc.solid(*id), ed.doc.solid_owner(*id)) else { continue };
        let from: Vec<[f64; 3]> = crate::reshape::corners(text).into_iter().filter(|c| (c[k] - plane).abs() <= STRETCH_REACH).collect();
        if from.is_empty() {
            continue;
        }
        let to: Vec<[f64; 3]> = from.iter().map(|c| {
            let mut c = *c;
            // the side goes by the drag's whole units from where it stood: a side on a half unit keeps it
            c[k] = ((c[k] + step) * 1000.0).round() / 1000.0;
            c
        }).collect();
        // the hull of the moved and the staying corners is a box again even when the moved side went past the
        // staying one, turned round: that must not pass for a stretch
        let stay = crate::reshape::corners(text).into_iter().filter(|c| (c[k] - plane).abs() > STRETCH_REACH).map(|c| c[k]);
        let crossed = if up {
            stay.fold(f64::MIN, f64::max) + 1.0 > to.iter().map(|c| c[k]).fold(f64::MAX, f64::min)
        } else {
            stay.fold(f64::MAX, f64::min) - 1.0 < to.iter().map(|c| c[k]).fold(f64::MIN, f64::max)
        };
        if crossed {
            return Err(through.into());
        }
        let s = crate::reshape::move_corners(text, &from, &to, || {
            fresh += 1;
            fresh
        })
        .map_err(|e| format!("Так не растянуть: {}", e.text()))?;
        out.push((*id, Some(s), owner.clone()));
    }
    Ok((out, fresh))
}

/// Said wherever «with the things inside» is switched.
pub const CARRY_TIP: &str = "Мебель, лампы, двери с кнопками, лестницы, наклейки и блоки внутри постройки и на ней едут, поворачиваются, копируются и удаляются вместе с ней. Что поедет — обведено, пока мышь здесь или пока тянете. То, что стоит снаружи на земле, остаётся; то, что торчит наружу больше чем на 16 ед., тоже";

/// The outline of what goes along is drawn while the pointer is over its switch (this frame or the last few).
static CARRY_SHOWN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

pub fn show_carry() {
    CARRY_SHOWN.store(now_ms(), std::sync::atomic::Ordering::Relaxed);
}

fn carry_shown() -> bool {
    now_ms().saturating_sub(CARRY_SHOWN.load(std::sync::atomic::Ordering::Relaxed)) < 250
}

impl BrushView {
    /// Separate things going along: point things and pieces of blocks (a brush entity is one piece).
    pub fn carried_things(&self) -> usize {
        self.carried + self.carried_pieces
    }

    /// What the card calls an opening whose low corner is `lo`.
    pub fn hole_kind(&self, lo: &[f64; 3]) -> &'static str {
        if lo[2] <= self.wall_floor + 0.5 { "дверь" } else { "окно" }
    }
}

impl BrushSel {
    /// What «Вычесть» would cut out: the chosen brush, else the smallest one selected.
    pub fn cutter(&self, b: &Brushes) -> Option<u64> {
        if self.ids.len() < 2 {
            return None;
        }
        self.cutter.filter(|c| self.ids.contains(c)).or_else(|| {
            let vol = |id: &u64| b.info.get(id).map_or(f64::MAX, |i| (0..3).map(|k| i.geo.hi[k] - i.geo.lo[k]).product::<f64>());
            self.ids.iter().copied().min_by(|x, y| vol(x).total_cmp(&vol(y)))
        })
    }
}

/// What the interface shows about brushes; rebuilt when they change.
#[derive(Resource, Default, Clone)]
pub struct BrushView {
    pub count: usize,
    /// Roads and rivers drawn by points taken whole into a selection with other things: name and pieces.
    pub whole: Vec<(&'static str, usize)>,
    pub structure: bool,
    pub reach: Option<usize>,
    pub carried: usize,
    pub take_along: bool,
    pub name: Option<String>,
    pub lo: [f64; 3],
    pub hi: [f64; 3],
    pub mats: Vec<(String, usize)>,
    pub water: Option<crate::water::WaterView>,
    pub mirror: Option<crate::mirror::MirrorView>,
    pub screen: Option<crate::screen::ScreenView>,
    /// The selection is a road made by points.
    pub road: Option<crate::shape::RoadCard>,
    pub owners: String,
    pub height: Option<Height>,
    pub names: Vec<(String, usize, usize)>,
    pub problems: Vec<BProblem>,
    /// Slits light gets through, of the selected plates.
    pub gaps: Vec<crate::gaps::Gap>,
    pub ghosts: Vec<([f64; 3], [f64; 3])>,
    pub boxes: Vec<([f64; 3], [f64; 3])>,
    /// The brush of each of oxes.
    pub ids: Vec<u64>,
    pub hidden: usize,
    pub split_next: bool,
    pub forget: usize,
    /// Selected brushes that belong to parts of «Строить», and how many parts.
    pub built: usize,
    /// Parts a hand edit just made plain, when the selection is still those brushes.
    pub released: usize,
    /// What «Вычесть» would cut out, with two or more selected.
    pub cutter: Option<u64>,
    /// Two or more things selected: which gives way to «Состыковать» and what comes off it.
    pub join: Option<crate::join::JoinView>,
    /// Outer edges of the selection's top a strip can be built along (not for a road: its card has its own).
    pub edges: Vec<crate::edgestrip::Edge>,
    /// The material the next strip along an edge takes.
    pub strip_mat: Option<String>,
    /// One brush with a level top: a typed height moves that top.
    pub flat_top: bool,
    /// One brush: its turn about the vertical and its width, depth and height along that turn.
    pub own: Option<(f64, [f64; 3])>,
    /// The selection is the walls «Сделать полым» made, this thick.
    pub hollowed: Option<f64>,
    /// Classnames of the selected brushes' owners («мир» for the world), with counts.
    pub kinds: Vec<(String, usize)>,
    /// The openings of the wall the selected brush belongs to, and the wall's long axis.
    pub holes: Vec<crate::openings::Aabb>,
    pub wall_axis: usize,
    /// The bottom of the wall the openings are in: an opening down to it is a door.
    pub wall_floor: f64,
    /// The openings as the card lists them: those of `holes`, or those of a wall with round ones.
    pub cuts: Vec<crate::cutout::HoleRow>,
    /// Blocks and brush entities' blocks going along with the selection, and their boxes.
    pub carried_solids: usize,
    /// The same blocks as separate pieces: a brush entity counts once.
    pub carried_pieces: usize,
    pub carry_boxes: Vec<([f64; 3], [f64; 3])>,
    /// Things going along with the selection, for their outline.
    pub carried_ids: Vec<u64>,
    /// Selected blocks turned off the right angle: their corners are not on whole units.
    pub off_turn: usize,
    /// Delete waits for an answer: blocks, things that go with all, things that go with the blocks only.
    pub ask_delete: Option<(usize, usize, usize)>,
    /// Things that stay although they stand walled in by the selection: a yard.
    pub doubtful_ids: Vec<u64>,
    /// The selection is all of one outline block.
    pub outline: Option<OutlineView>,
    /// A hand edit just made the selected outline block plain.
    pub outline_plain: bool,
    /// The selection is all of one pipe or dome.
    pub round: Option<RoundView>,
    /// The selection is all of one shape of «Фигуры» that its numbers still make.
    pub figure: Option<crate::figure::Fig>,
    /// The selection is all the letters of one «Надпись» that its keys still make.
    pub text: Option<crate::textblock::Text>,
}

/// A pipe or dome on the card: what it was made from, and whether its pieces still are that.
#[derive(Clone, Debug, Default)]
pub struct RoundView {
    pub recipe: Option<crate::roundblock::Round>,
    pub editable: bool,
}

impl RoundView {
    pub fn live(&self) -> Option<&crate::roundblock::Round> {
        self.recipe.as_ref().filter(|_| self.editable)
    }
}

/// The pipe or dome `ids` are, when they are all the pieces of one.
pub fn round_view(ed: &Editor, ids: &BTreeSet<u64>) -> Option<RoundView> {
    let first = *ids.iter().next()?;
    let o = ed.doc.solid_owner(first)?;
    let e = o.entity()?;
    let kv = ed.doc.owner_kv(o)?;
    let raw = kv.iter().find(|(k, _)| k == crate::roundblock::KEY)?.1.clone();
    let all: BTreeSet<u64> = ed.doc.solids().filter(|(_, so)| so.entity() == Some(e)).map(|(s, _)| s).collect();
    if all != *ids {
        return None;
    }
    let Some(r) = crate::roundblock::parse(&raw) else { return Some(RoundView::default()) };
    let texts: Vec<&str> = all.iter().filter_map(|s| ed.doc.solid(*s)).collect();
    let editable = crate::roundblock::fits(&r, &texts);
    Some(RoundView { recipe: Some(r), editable })
}

/// The shape of «Фигуры» `ids` are, when they are all the pieces of one and its numbers still make it.
pub fn figure_view(ed: &Editor, ids: &BTreeSet<u64>) -> Option<crate::figure::Fig> {
    let first = *ids.iter().next()?;
    let o = ed.doc.solid_owner(first)?;
    let e = o.entity()?;
    let kv = ed.doc.owner_kv(o)?;
    kv.iter().find(|(k, _)| k == crate::figure::KEY)?;
    let all: BTreeSet<u64> = ed.doc.solids().filter(|(_, so)| so.entity() == Some(e)).map(|(s, _)| s).collect();
    if all != *ids {
        return None;
    }
    let texts: Vec<&str> = all.iter().filter_map(|s| ed.doc.solid(*s)).collect();
    crate::figure::live(&kv, &texts)
}

/// The text `ids` are, when they are all the pieces of one that its keys still make.
pub fn text_view(ed: &Editor, ids: &BTreeSet<u64>) -> Option<crate::textblock::Text> {
    let first = *ids.iter().next()?;
    let o = ed.doc.solid_owner(first)?;
    let e = o.entity()?;
    let kv = ed.doc.owner_kv(o)?;
    kv.iter().find(|(k, _)| k == crate::textblock::KEY)?;
    let all: BTreeSet<u64> = ed.doc.solids().filter(|(_, so)| so.entity() == Some(e)).map(|(s, _)| s).collect();
    if all != *ids {
        return None;
    }
    let texts: Vec<&str> = all.iter().filter_map(|s| ed.doc.solid(*s)).collect();
    crate::textblock::live(&kv, &texts)
}

/// The back wall cut text left of its block: the solid outside the text's entity that is it.
fn text_wall(world: &World, t: &crate::textblock::Text, entity: u64) -> Option<u64> {
    let made = crate::textblock::wall_text(t)?;
    let cs = crate::reshape::corners(&made);
    let lo = [0, 1, 2].map(|k| cs.iter().map(|p| p[k]).fold(f64::MAX, f64::min));
    let hi = [0, 1, 2].map(|k| cs.iter().map(|p| p[k]).fold(f64::MIN, f64::max));
    let ed = world.resource::<Editor>();
    let b = world.resource::<Brushes>();
    b.info
        .iter()
        .filter(|(_, i)| i.owner.entity() != Some(entity) && (0..3).all(|k| (i.geo.lo[k] - lo[k]).abs() < 1.0 && (i.geo.hi[k] - hi[k]).abs() < 1.0))
        .find(|(id, _)| ed.doc.solid(**id).is_some_and(|s| crate::polyblock::same_pieces(std::slice::from_ref(&made), &[s], 1.0)))
        .map(|(id, _)| *id)
}

/// A plain paint named `paint:<file>` as its material, made on first use; any other name as it is.
fn paint_of(world: &mut World, m: &str) -> Result<String, String> {
    let Some(file) = m.strip_prefix("paint:") else { return Ok(m.to_string()) };
    if let Some(rgb) = file.strip_prefix('#').and_then(crate::content::colors::hex) {
        return crate::content::own_color(world, rgb);
    }
    let made = crate::content::starter_colors(world)?;
    made.into_iter().find(|(x, _)| x.rsplit('/').next() == Some(file)).map(|x| x.0).ok_or_else(|| format!("нет краски {file}"))
}

fn text_paints(world: &mut World, t: &mut crate::textblock::Text) -> Result<(), String> {
    t.mat = paint_of(world, &t.mat)?;
    if let Some(b) = t.back.clone() {
        t.back = Some(paint_of(world, &b)?);
    }
    for m in std::iter::once(t.mat.clone()).chain(t.back.clone()) {
        if !ensure_material(world, &m) {
            return Err(format!("Материала «{m}» нет ни в игре, ни в подключённых папках"));
        }
    }
    Ok(())
}

/// What a text says, short enough for an undo step.
fn text_label(s: &str) -> String {
    let cut: String = s.chars().take(24).collect();
    if cut.chars().count() < s.chars().count() { format!("«{cut}…»") } else { format!("«{cut}»") }
}

/// Refused when the map would have more blocks than the game takes; `more` is how many the step adds.
fn text_fits(world: &World, more: isize) -> Result<(), String> {
    let limit = crate::limits::DEFS.iter().find(|d| d.id == "brushes").and_then(|d| d.limit).unwrap_or(21_845) as isize;
    let now = world.resource::<Brushes>().info.len() as isize;
    if more > 0 && now + more > limit {
        return Err(format!("На карте можно не больше {} блоков, а с этой надписью их стало бы {} — сделайте её короче или нажмите «проще»", crate::limits::fmt_n(limit as f64), crate::limits::fmt_n((now + more) as f64)));
    }
    Ok(())
}

/// A block inside a door, a breakable and the like keeps a back wall: cut through it, it would come back as a
/// plain block when the text is deleted. World and func_detail blocks come back as world.
fn built_in(world: &World, owner: &SolidOwner) -> bool {
    let kv = world.resource::<Editor>().doc.owner_kv(owner);
    kv.is_some_and(|kv| !kv.iter().any(|(k, v)| k == "classname" && v == "func_detail"))
}

const THROUGH_OWNED: &str = "Насквозь можно вырезать только в обычном блоке — этот блок часть другой постройки. Сделайте глубину меньше толщины блока";

/// Said when a text was cut, moved apart or reshaped and its words no longer rebuild it.
const TEXT_PLAIN: &str = "Эта надпись больше не правится: её резали, разбирали или меняли по-другому — теперь это обычные блоки";

/// The changes that give the block cut text was cut into its face back, for the texts `ids` belong to.
fn text_restores(world: &mut World, ids: &[u64]) -> Vec<SolidChange> {
    let ents: BTreeSet<u64> = {
        let ed = world.resource::<Editor>();
        ids.iter().filter_map(|id| ed.doc.solid_owner(*id).and_then(|o| o.entity())).collect()
    };
    let mut out = Vec::new();
    for e in ents {
        let (kv, texts, owner) = {
            let ed = world.resource::<Editor>();
            let pieces: Vec<u64> = ed.doc.solids().filter(|(_, so)| so.entity() == Some(e)).map(|(s, _)| s).collect();
            let Some(o) = pieces.first().and_then(|s| ed.doc.solid_owner(*s)).cloned() else { continue };
            let texts: Vec<String> = pieces.iter().filter_map(|s| ed.doc.solid(*s).map(String::from)).collect();
            (ed.doc.owner_kv(&o).unwrap_or_default(), texts, o)
        };
        let _ = owner;
        let refs: Vec<&str> = texts.iter().map(|s| s.as_str()).collect();
        let Some(t) = crate::textblock::live(&kv, &refs).filter(|t| t.host.is_some()) else { continue };
        let wall = text_wall(world, &t, e);
        // the block itself is deleted too: nothing to give back
        if wall.is_some_and(|w| ids.contains(&w)) {
            continue;
        }
        let (wall_text, wall_owner) = {
            let ed = world.resource::<Editor>();
            (wall.and_then(|w| ed.doc.solid(w).map(String::from)), wall.and_then(|w| ed.doc.solid_owner(w).cloned()))
        };
        if wall.is_none() && t.d < t.host.as_ref().map_or(0.0, |h| h.t) {
            continue;
        }
        let olds: Vec<&str> = refs.iter().copied().chain(wall_text.as_deref()).collect();
        let mut ed = world.resource_mut::<Editor>();
        let Ok(whole) = crate::textblock::restored(&t, &olds, || ed.doc.alloc_id()) else { continue };
        let id = wall.unwrap_or_else(|| ed.doc.alloc_id());
        let whole = crate::reshape::with_new_ids(&whole, id, || ed.doc.alloc_id());
        out.push((id, Some(whole), wall_owner.unwrap_or(SolidOwner::World)));
    }
    out
}

/// An outline block on the card: its outline and level, and whether its corners can still be edited.
#[derive(Clone, Debug, Default)]
pub struct OutlineView {
    pub pts: Vec<crate::build::geom::V2>,
    pub z0: f64,
    pub z1: f64,
    /// The plane of an outline drawn on a wall or carried off the level; None on the ground.
    pub frame: Option<crate::polyblock::Frame>,
    pub editable: bool,
}

/// The outline block `ids` are, when they are all the pieces of one: what its recipe says, or a plain one
/// (cut or reshaped since) with no outline.
pub fn outline_view(ed: &Editor, ids: &BTreeSet<u64>) -> Option<OutlineView> {
    let first = *ids.iter().next()?;
    let o = ed.doc.solid_owner(first)?;
    let e = o.entity()?;
    let kv = ed.doc.owner_kv(o)?;
    let raw = kv.iter().find(|(k, _)| k == crate::polyblock::KEY)?.1.clone();
    let all: BTreeSet<u64> = ed.doc.solids().filter(|(_, so)| so.entity() == Some(e)).map(|(s, _)| s).collect();
    if all != *ids {
        return None;
    }
    let Some(r) = crate::polyblock::parse(&raw) else { return Some(OutlineView::default()) };
    let texts: Vec<&str> = all.iter().filter_map(|s| ed.doc.solid(*s)).collect();
    let editable = crate::polyblock::fits(&r, &texts);
    Some(OutlineView { pts: r.pts, z0: r.z0, z1: r.z1, frame: r.frame, editable })
}

/// A hollowed block looks the same from outside: its emptiness is drawn through the walls for a moment.
#[derive(Resource)]
pub struct HollowFlash {
    pub at: Instant,
    pub boxes: Vec<([f64; 3], [f64; 3])>,
}

impl HollowFlash {
    pub const SECS: f32 = 3.0;
    pub fn live(&self) -> bool {
        self.at.elapsed().as_secs_f32() < Self::SECS
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Height {
    /// Smallest and largest bottom-minus-ground under the footprint.
    pub min: f64,
    pub max: f64,
}

impl Height {
    pub fn text(&self) -> String {
        if self.min > HANG_GAP {
            format!("висит: низ выше земли на {:.0}–{:.0} ед.", self.min, self.max)
        } else if -self.min > SINK_DEPTH {
            format!("утоплена: до {:.0} ед. в земле", -self.min)
        } else {
            format!("стоит на земле (от {:+.0} до {:+.0} ед.)", self.min.round() + 0.0, self.max.round() + 0.0)
        }
    }

    pub fn bad(&self) -> bool {
        self.min > HANG_GAP || -self.min > SINK_DEPTH
    }
}

#[derive(Clone, Debug)]
pub enum BKind {
    Stale,
    Height,
    /// A floor, ceiling or slab short of the wall: `key` is the plate brush.
    Gap,
}

#[derive(Clone, Debug)]
pub struct BProblem {
    pub kind: BKind,
    /// Record id for stale ones, the first brush for height ones.
    pub key: String,
    pub text: String,
    pub ids: Vec<u64>,
    pub at: [f64; 3],
    pub can_apply: bool,
    /// asks before applying: it overwrites what the generator made
    pub confirm: bool,
}

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct BrushReq {
    pub op: String,
    #[serde(default)]
    pub brush: Option<u64>,
    #[serde(default)]
    pub ids: Option<Vec<u64>>,
    /// Source origin and direction of a pick ray.
    #[serde(default)]
    pub ray: Option<[f32; 6]>,
    /// A Source point: the smallest brush around it.
    #[serde(default)]
    pub at: Option<[f64; 3]>,
    #[serde(default)]
    pub add: bool,
    #[serde(default)]
    pub remove: bool,
    #[serde(default)]
    pub toggle: bool,
    #[serde(default)]
    pub exact: bool,
    #[serde(default)]
    pub structure: bool,
    #[serde(default)]
    pub delta: Option<[f64; 3]>,
    #[serde(default)]
    pub deg: Option<f64>,
    #[serde(default)]
    pub pivot: Option<[f64; 3]>,
    #[serde(default)]
    pub r: Option<[[f64; 3]; 3]>,
    #[serde(default)]
    pub t: Option<[f64; 3]>,
    #[serde(default)]
    pub lock: Option<bool>,
    #[serde(default)]
    pub on: Option<bool>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub rec: Option<String>,
    #[serde(default)]
    pub reach: Option<usize>,
    /// «box»: two opposite Source corners, the material of every side, and whether it is func_detail
    /// (default) or a world brush that seals.
    #[serde(default)]
    pub lo: Option<[f64; 3]>,
    #[serde(default)]
    pub hi: Option<[f64; 3]>,
    #[serde(default)]
    pub material: Option<String>,
    #[serde(default)]
    pub detail: Option<bool>,
    /// «box»: block, wedge, cylinder or spike, and the cylinder's sides.
    #[serde(default)]
    pub shape: Option<String>,
    #[serde(default)]
    pub sides: Option<u32>,
    /// «face_move»: the side and how far along its outward normal.
    #[serde(default)]
    pub side: Option<usize>,
    #[serde(default)]
    pub dist: Option<f64>,
    /// «face_toward»: instead of side, the side whose outward normal is this one.
    #[serde(default)]
    pub normal: Option<[f64; 3]>,
    /// «corners_move»: corners as they are and where they go, pairwise.
    #[serde(default)]
    pub from: Option<Vec<[f64; 3]>>,
    #[serde(default)]
    pub to: Option<Vec<[f64; 3]>>,
    /// «tie»: the class of the new brush entity.
    #[serde(default)]
    pub class: Option<String>,
    /// «cut_size», «hole_size»: an opening's width, height and height above the wall's bottom.
    #[serde(default)]
    pub size: Option<[f64; 3]>,
    /// «delete» from the interface: with things inside, ask first instead of deleting.
    #[serde(default)]
    pub ask: Option<bool>,
    /// «clip»: what to keep, "both" (default), "left" or "right" of the line seen from outside the face.
    #[serde(default)]
    pub keep: Option<String>,
    /// «round», «round_edit»: a dome's rings, the wall's thickness (0 makes a dome solid), the degrees of
    /// the circle a pipe takes.
    #[serde(default)]
    pub rings: Option<u32>,
    #[serde(default)]
    pub wall: Option<f64>,
    #[serde(default)]
    pub arc: Option<u32>,
    /// «figure», «figure_edit»: the shape and its numbers, as the entity keeps them (`figure::format`).
    #[serde(default)]
    pub fig: Option<String>,
    /// «lettering», «lettering_edit»: the text and how it is made (`textblock::format`); a material written `paint:<file>`
    /// is one of the plain paints, made on first use.
    #[serde(default)]
    pub txt: Option<String>,
}

/// Material of a new block when none is given: plain stone from the stock HL2 content, which every GMod has.
pub const BOX_MATERIAL: &str = "STONE/STONEWALL006A";
/// Smallest side of a new block, Source units: thinner blocks make vbsp drop faces.
pub const BOX_MIN: f64 = 1.0;
pub type SolidChange = (u64, Option<String>, SolidOwner);

/// A hand edit (grips, «Вершины», «Резать», «Сделать полым», a move between entities) on a part made by
/// «Строить»: the build tool would redo the part's brushes from its recipe and lose the edit, so the part
/// gives up the recipe. All its brushes move, under new ids, into a plain entity with the same keys but
/// `rh_part`, in the same undo step. The door, window and gate props of a released wall stay where they
/// are but lose `rh_leaf`, or the next wall built on the same line would take them for its own. Returns
/// the brush changes, the prop changes, old id → new id, and how many parts.
fn release_parts(world: &mut World, solids: Vec<SolidChange>) -> (Vec<SolidChange>, Vec<(u64, Option<Ent>)>, HashMap<u64, u64>, usize) {
    use crate::build::{leaf, parts};
    let key = parts::KEY;
    let mut ed = world.resource_mut::<Editor>();
    // a part built in this session is still a `New` owner until the next save: key parts by entity id
    let managed = |ed: &Editor, o: &SolidOwner| o.entity().filter(|_| ed.doc.owner_kv(o).is_some_and(|kv| kv.iter().any(|(k, _)| k == key)));
    let parts: BTreeMap<u64, SolidOwner> = solids.iter().filter_map(|(_, _, o)| managed(&ed, o).map(|e| (e, o.clone()))).collect();
    if parts.is_empty() {
        return (solids, Vec::new(), HashMap::new(), 0);
    }
    let mut tags: HashSet<String> = HashSet::new();
    let mut plain: HashMap<u64, SolidOwner> = HashMap::new();
    for (e, o) in &parts {
        let kv_all = ed.doc.owner_kv(o).unwrap_or_default();
        let recipe = kv_all.iter().find(|(k, _)| k == key).and_then(|(_, v)| parts::parse(v));
        if let Some(parts::Part::Wall(w)) = recipe.map(|b| b.part) {
            tags.extend(w.openings.iter().filter(|o| o.leaf).flat_map(|o| [leaf::tag(&w, o), leaf::legacy_tag(&w, o)]));
        }
        let kv: Vec<(String, String)> = kv_all.into_iter().filter(|(k, _)| k != key && k != "id").collect();
        let conn = ed.doc.owner_conn(o);
        let id = ed.doc.alloc_id();
        plain.insert(*e, SolidOwner::New { id, kv, conn });
    }
    let mut out = Vec::new();
    let mut renames = HashMap::new();
    let mut touched = HashSet::new();
    let rehome = |ed: &mut Editor, out: &mut Vec<SolidChange>, renames: &mut HashMap<u64, u64>, id: u64, text: Option<String>, e: u64| {
        if ed.doc.solid(id).is_some() {
            out.push((id, None, parts[&e].clone()));
        }
        if let Some(t) = text {
            let nid = ed.doc.alloc_id();
            let t = crate::reshape::with_new_ids(&t, nid, || ed.doc.alloc_id());
            out.push((nid, Some(t), plain[&e].clone()));
            renames.insert(id, nid);
        }
    };
    for (id, text, o) in solids {
        match o.entity() {
            Some(e) if parts.contains_key(&e) => {
                touched.insert(id);
                rehome(&mut ed, &mut out, &mut renames, id, text, e);
            }
            _ => out.push((id, text, o)),
        }
    }
    let rest: Vec<(u64, u64, String)> = ed
        .doc
        .solids()
        .filter_map(|(id, o)| o.entity().filter(|e| parts.contains_key(e) && !touched.contains(&id)).map(|e| (id, e)))
        .collect::<Vec<_>>()
        .into_iter()
        .filter_map(|(id, e)| ed.doc.solid(id).map(|t| (id, e, t.to_string())))
        .collect();
    for (id, e, t) in rest {
        rehome(&mut ed, &mut out, &mut renames, id, Some(t), e);
    }
    let leaves: Vec<(u64, Option<Ent>)> = ed
        .doc
        .points()
        .filter(|(_, e)| e.get(leaf::KEY).is_some_and(|t| tags.contains(t)))
        .map(|(id, e)| {
            let mut e = e.clone();
            e.remove(leaf::KEY);
            (id, Some(e))
        })
        .collect();
    (out, leaves, renames, parts.len())
}

/// `apply_mixed` for a hand edit of brushes, with [`release_parts`]; the ids it returns are the brushes'
/// ids after the step.
pub(crate) fn apply_hand_edit(world: &mut World, label: &str, solids: Vec<SolidChange>, ids: &[u64]) -> Result<(Vec<u64>, usize), String> {
    apply_hand_edit_ents(world, label, solids, ids, Vec::new())
}

/// [`apply_hand_edit`] with entity changes in the same step.
pub(crate) fn apply_hand_edit_ents(world: &mut World, label: &str, solids: Vec<SolidChange>, ids: &[u64], ents: Vec<(u64, Option<Ent>)>) -> Result<(Vec<u64>, usize), String> {
    {
        let ed = world.resource::<Editor>();
        if solids.iter().any(|(sid, _, o)| crate::modeldoor::is_controller_solid(&ed.doc, *sid, o)) {
            return Err(crate::modeldoor::HAND_EDIT_REFUSAL.into());
        }
    }
    let (solids, mut leaves, renames, parts) = release_parts(world, solids);
    leaves.extend(ents);
    let mechs = crate::mech::owners_moving(world, &solids.iter().filter(|s| s.1.is_some()).map(|s| s.0).collect());
    // an outline block cut or reshaped by hand is no longer the block its outline makes
    let outlines: BTreeSet<u64> = {
        let ed = world.resource::<Editor>();
        solids.iter().filter_map(|(_, _, o)| o.entity().filter(|_| ed.doc.owner_kv(o).is_some_and(|kv| crate::roundblock::shaped(&kv)))).collect()
    };
    editor::apply_mixed(world, label, leaves, solids)?;
    // a reshaped hinged door keeps its hinge on the same edge
    let (mut heads, _) = crate::mech::moved_heads(world, mechs.into_iter().map(|m| m.partly()).collect(), &brushedit::Rigid::translate([0.0; 3]));
    for e in &outlines {
        let Some(before) = world.resource::<Editor>().doc.head(*e) else { continue };
        let mut h = heads.iter().find(|x| x.0 == *e).map_or_else(|| before.clone(), |x| x.2.clone());
        crate::roundblock::make_plain(&mut h);
        heads.retain(|x| x.0 != *e);
        heads.push((*e, before, h));
    }
    editor::join_heads(world, heads)?;
    let ids: Vec<u64> = ids.iter().map(|id| *renames.get(id).unwrap_or(id)).collect();
    if !outlines.is_empty() {
        world.resource_mut::<BrushSel>().outline_plain = Some(ids.iter().copied().collect());
    }
    if parts > 0 {
        crate::build::refresh(world);
        world.resource_mut::<BrushSel>().released = Some((ids.iter().copied().collect(), parts));
    }
    Ok((ids, parts))
}

/// The brushes `ids` cut by `pl`, keeping "both" parts or only the "left" or "right" one. A brush the plane
/// does not cross stays as it is. Returns the changes, the brushes after them, and how many were cut.
fn clip_solids(world: &mut World, ids: &[u64], pl: &crate::freecut::CutPlane, keep: &str) -> Result<(Vec<SolidChange>, Vec<u64>, usize), String> {
    let mut solids = Vec::new();
    let mut pieces = Vec::new();
    let mut cut = 0;
    let mut why: Option<String> = None;
    let mut ed = world.resource_mut::<Editor>();
    for id in ids {
        let (Some(text), Some(owner)) = (ed.doc.solid(*id).map(str::to_string), ed.doc.solid_owner(*id).cloned()) else { continue };
        let (l, r) = match crate::freecut::split(&text, pl, &mut || ed.doc.alloc_id()) {
            Ok(x) => x,
            Err(e) => {
                why = Some(e);
                continue;
            }
        };
        let (Some(l), Some(r)) = (l, r) else {
            pieces.push(*id);
            continue;
        };
        let kept: Vec<&String> = match keep {
            "left" => vec![&l],
            "right" => vec![&r],
            _ => vec![&l, &r],
        };
        if let Some(f) = kept.iter().find_map(|t| crate::freecut::fault(t)) {
            return Err(format!("Не разрезано: {f}"));
        }
        cut += 1;
        match keep {
            "left" => {
                solids.push((*id, Some(l), owner));
                pieces.push(*id);
            }
            "right" => {
                solids.push((*id, Some(r), owner));
                pieces.push(*id);
            }
            _ => {
                let nid = ed.doc.alloc_id();
                let r = crate::reshape::with_new_ids(&r, nid, || ed.doc.alloc_id());
                solids.push((*id, Some(l), owner.clone()));
                solids.push((nid, Some(r), owner));
                pieces.extend([*id, nid]);
            }
        }
    }
    if cut == 0 {
        return Err(format!("Не разрезано: {}", why.as_deref().unwrap_or("линия не проходит через выбранные блоки")));
    }
    Ok((solids, pieces, cut))
}

/// A pipe or dome written again from `recipe` in one undo step, dressed like its old pieces `olds`. Returns
/// the pieces' ids.
fn round_rebuild(world: &mut World, owner: &SolidOwner, olds: &[(u64, String)], recipe: &crate::roundblock::Round, label: &str) -> Result<Vec<u64>, String> {
    let texts: Vec<&str> = olds.iter().map(|o| o.1.as_str()).collect();
    let mat = crate::polyblock::main_material(&texts).unwrap_or_else(|| BOX_MATERIAL.to_string());
    let solids = {
        let mut ed = world.resource_mut::<Editor>();
        let made = recipe.solids(&mat, || ed.doc.alloc_id())?;
        let made: Vec<String> = made.iter().map(|t| crate::roundblock::repaint(t, &texts)).collect();
        // the old pieces' ids go to the new ones as far as they reach, so the entity is never left empty
        let mut solids: Vec<SolidChange> = Vec::new();
        for (k, t) in made.into_iter().enumerate() {
            let sid = olds.get(k).map_or_else(|| ed.doc.alloc_id(), |o| o.0);
            let t = crate::reshape::with_new_ids(&t, sid, || ed.doc.alloc_id());
            solids.push((sid, Some(t), owner.clone()));
        }
        for (oid, _) in olds.iter().skip(solids.len()) {
            solids.push((*oid, None, owner.clone()));
        }
        solids
    };
    let ids: Vec<u64> = solids.iter().filter(|s| s.1.is_some()).map(|s| s.0).collect();
    editor::apply_mixed(world, label, Vec::new(), solids)?;
    let e = owner.entity().unwrap_or_default();
    if let Some(before) = world.resource::<Editor>().doc.head(e) {
        let mut h = before.clone();
        h.set(crate::roundblock::KEY, crate::roundblock::format(recipe));
        editor::join_heads(world, vec![(e, before, h)])?;
    }
    Ok(ids)
}

/// The answer of a hand edit, with a word when parts of «Строить» became plain brushes.
fn with_release(mut v: Value, parts: usize) -> Value {
    if parts > 0 {
        v["notice"] = json!(format!("Постройка стала обычными блоками ({parts}): «Строить» её больше не правит"));
    }
    v
}

/// Wall thickness of «Сделать полым» when none is given.
pub const HOLLOW_DEFAULT: f64 = 16.0;
/// Classes a brush can be tied to from the card.
/// Every side of a brush in one material.
fn all_sides(text: &str, mat: &str) -> String {
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let n = crate::disp_make::side_spans(&text.split(nl).collect::<Vec<_>>()).len();
    (0..n).fold(text.to_string(), |t, s| crate::paint::set_material(&t, s, mat))
}

pub const TIE_CLASSES: [&str; 3] = ["func_detail", "func_brush", "func_illusionary"];

/// Lines drawn over the level geometry: the last place of a missing brush is often inside a wall.
#[derive(Default, Reflect, GizmoConfigGroup)]
struct ThroughWalls;

pub fn add(app: &mut App) {
    app.insert_gizmo_config(ThroughWalls, GizmoConfig { depth_bias: -1.0, ..default() });
    app.init_resource::<BrushSel>().init_resource::<BrushView>().add_systems(Update, (whole_roads, update, draw).chain());
}

// ------------------------------------------------------------------------------------------ set-up

/// After the map is on screen: the brush index, the chunk entities and the stale records.
pub fn install(world: &mut World, set: BrushSet) {
    let BrushSet { ctx, pieces, static_tris, geo } = set;
    let mut chunks: HashMap<ChunkKey, (Entity, Vec<u64>)> = {
        let mut q = world.query::<(Entity, &WorldChunk)>();
        q.iter(world).map(|(e, c)| (c.0.clone(), (e, Vec::new()))).collect()
    };
    let mut orig = HashMap::new();
    for (id, v) in pieces {
        for (k, _) in &v {
            if let Some(c) = chunks.get_mut(k) {
                c.1.push(id);
            }
        }
        orig.insert(id, v);
    }
    let info: HashMap<u64, Info> = geo.into_iter().map(|(g, key, owner)| (g.id, Info { key, geo: g, owner, cur: None })).collect();
    let static_tris = Arc::new(static_tris);
    let (tx, rx) = mpsc::channel();
    let st = static_tris.clone();
    crate::bg::spawn(move || {
        let _ = tx.send(Bvh::new(st.as_ref().clone()));
    });
    let stale = read_stale(world);
    if !stale.is_empty() {
        crate::wlog!("правки блоков без своего блока: {}", stale.len());
    }
    world.insert_resource(Brushes {
        info,
        ctx,
        orig,
        chunks,
        detached: HashSet::new(),
        live: HashMap::new(),
        dirty_chunks: HashSet::new(),
        static_tris,
        terrain: None,
        terrain_job: Some(Mutex::new(rx)),
        bvh_job: None,
        // the mesh from the scene does not know which triangle is whose brush; one that does is built at once
        bvh_dirty: true,
        since_pub: HashSet::new(),
        since_job: HashSet::new(),
        patch_dirty: false,
        adj: None,
        cols: std::sync::OnceLock::new(),
        hidden: HashSet::new(),
        off: (false, false, false),
        zones_quiet: false,
        moved: Vec::new(),
        stale,
        rev: 1,
    });
    let take = world.resource::<crate::settings::Settings>().take_along;
    *world.resource_mut::<BrushSel>() = BrushSel { take_along: take, ..Default::default() };
}

fn read_stale(world: &World) -> Vec<Stale> {
    let paths = &world.resource::<crate::AppPaths>().0;
    let ed = world.resource::<Editor>();
    let same = match (ed.doc.path.canonicalize(), paths.edit_vmf().canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    };
    if !same {
        return Vec::new();
    }
    let p = paths.edit_dir.join(".snapshot.json");
    let Ok(t) = std::fs::read_to_string(&p) else { return Vec::new() };
    let Ok(v) = serde_json::from_str::<Value>(&t) else { return Vec::new() };
    v.get("_stale").and_then(|s| serde_json::from_value::<Vec<Stale>>(s.clone()).ok()).unwrap_or_default()
}

// ------------------------------------------------------------------------------------------ geometry

fn src_box_dist(lo: [f64; 3], hi: [f64; 3], p: [f64; 3]) -> f64 {
    let mut d = 0.0;
    for k in 0..3 {
        let e = (lo[k] - p[k]).max(0.0).max(p[k] - hi[k]);
        d += e * e;
    }
    d.sqrt()
}

fn boxes_touch(a: &SolidGeo, b: &SolidGeo) -> bool {
    (0..3).all(|k| a.lo[k] <= b.hi[k] + TOUCH && b.lo[k] <= a.hi[k] + TOUCH)
}

/// Entry distance of a ray into a convex brush, Source units; none when it misses.
fn convex_ray(planes: &[([f64; 3], f64)], o: [f64; 3], d: [f64; 3]) -> Option<f64> {
    let mut t0 = f64::MIN;
    let mut t1 = f64::MAX;
    for (n, dist) in planes {
        let den = n[0] * d[0] + n[1] * d[1] + n[2] * d[2];
        let num = dist - (n[0] * o[0] + n[1] * o[1] + n[2] * o[2]);
        if den.abs() < 1e-12 {
            if num < 0.0 {
                return None;
            }
            continue;
        }
        let t = num / den;
        if den < 0.0 {
            t0 = t0.max(t);
        } else {
            t1 = t1.min(t);
        }
        if t0 > t1 {
            return None;
        }
    }
    (t1 >= 0.0 && planes.len() >= 4).then_some(t0.max(0.0))
}

fn slab(o: [f64; 3], d: [f64; 3], lo: [f64; 3], hi: [f64; 3]) -> Option<f64> {
    let mut t0 = 0.0f64;
    let mut t1 = f64::MAX;
    for k in 0..3 {
        if d[k].abs() < 1e-12 {
            if o[k] < lo[k] || o[k] > hi[k] {
                return None;
            }
            continue;
        }
        let a = (lo[k] - o[k]) / d[k];
        let b = (hi[k] - o[k]) / d[k];
        t0 = t0.max(a.min(b));
        t1 = t1.min(a.max(b));
        if t0 > t1 {
            return None;
        }
    }
    Some(t0)
}

impl Brushes {
    /// The ground: displacement triangles, without see-through materials (water among them).
    pub fn ground_tris(&self) -> &[[Vec3; 3]] {
        &self.static_tris
    }

    pub(crate) fn pickable(&self, id: u64) -> bool {
        self.info.get(&id).is_some_and(|i| !i.geo.disp && (!i.geo.tools || i.geo.trigger || i.geo.clip) && !self.hidden.contains(&id) && self.shown(i))
    }

    fn shown(&self, i: &Info) -> bool {
        !(if i.geo.trigger { self.off.2 || self.zones_quiet } else if i.geo.clip { self.off.2 } else if i.geo.water { self.off.1 } else { self.off.0 })
    }

    /// The nearest brush under a click: like [`Self::ray`], without the layers switched off.
    pub fn pick_ray(&self, o: [f64; 3], d: [f64; 3]) -> Option<(u64, f64)> {
        let off: HashSet<u64> = if self.off == (false, false, false) && !self.zones_quiet { HashSet::new() } else { self.info.iter().filter(|(_, i)| !self.shown(i)).map(|(id, _)| *id).collect() };
        self.ray(o, d, &off, false)
    }

    /// The nearest brush under the pointer of any kind, the ones of tool textures too, without the layers
    /// switched off.
    pub fn pick_any(&self, o: [f64; 3], d: [f64; 3]) -> Option<(u64, f64)> {
        let off: HashSet<u64> = if self.off == (false, false, false) { HashSet::new() } else { self.info.iter().filter(|(_, i)| !self.shown(i)).map(|(id, _)| *id).collect() };
        self.ray(o, d, &off, true)
    }

    /// The nearest pickable brush on a Source ray.
    pub fn ray(&self, o: [f64; 3], d: [f64; 3], skip: &HashSet<u64>, any_kind: bool) -> Option<(u64, f64)> {
        self.cast(o, d, skip, any_kind, true)
    }

    /// The outward normal of the side of brush `id` a ray from `o` along `d` comes in through.
    pub fn entry_normal(&self, id: u64, o: [f64; 3], d: [f64; 3]) -> Option<[f64; 3]> {
        let i = self.info.get(&id)?;
        let mut best: Option<(f64, [f64; 3])> = None;
        for (n, dist) in &i.geo.planes {
            let den = n[0] * d[0] + n[1] * d[1] + n[2] * d[2];
            if den >= -1e-12 {
                continue;
            }
            let t = (dist - (n[0] * o[0] + n[1] * o[1] + n[2] * o[2])) / den;
            if best.is_none_or(|b| t > b.0) {
                best = Some((t, *n));
            }
        }
        best.map(|b| b.1)
    }

    /// [Self::ray]; without helpers zones and invisible walls are passed through: nothing stands on them.
    pub(crate) fn cast(&self, o: [f64; 3], d: [f64; 3], skip: &HashSet<u64>, any_kind: bool, helpers: bool) -> Option<(u64, f64)> {
        let mut best: Option<(u64, f64)> = None;
        // a vertical ray only meets the brushes of its column; the height check fires hundreds of them
        let all: Box<dyn Iterator<Item = (&u64, &Info)>> = if d[0] == 0.0 && d[1] == 0.0 {
            match self.columns().get(&Self::col(o[0], o[1])) {
                Some(c) => Box::new(c.iter().filter_map(|id| self.info.get_key_value(id))),
                None => Box::new(self.columns().get(&(i64::MIN, i64::MIN)).into_iter().flatten().filter_map(|id| self.info.get_key_value(id))),
            }
        } else {
            Box::new(self.info.iter())
        };
        for (id, i) in all {
            if skip.contains(id) || i.geo.disp || self.hidden.contains(id) || (!any_kind && i.geo.tools && !i.geo.trigger && !i.geo.clip) || (!helpers && (i.geo.trigger || i.geo.clip)) {
                continue;
            }
            let Some(t0) = slab(o, d, i.geo.lo, i.geo.hi) else { continue };
            if best.is_some_and(|b| t0 > b.1) {
                continue;
            }
            if let Some(t) = convex_ray(&i.geo.planes, o, d) {
                if best.is_none_or(|b| t < b.1) {
                    best = Some((*id, t));
                }
            }
        }
        best
    }

    /// The ground probe ([`Self::ground_z`]) knows the terrain: its surface is built in the background after a load
    /// or a sculpt, and until then a point on the ground finds nothing under it.
    pub fn ground_ready(&self) -> bool {
        self.terrain_job.is_none()
    }

    /// A mesh rebuild or a picking job still to finish.
    pub fn working(&self) -> bool {
        self.terrain_job.is_some() || self.bvh_job.is_some() || self.bvh_dirty || !self.dirty_chunks.is_empty()
    }

    const COL: f64 = 512.0;

    fn col(x: f64, y: f64) -> (i64, i64) {
        ((x / Self::COL).floor() as i64, (y / Self::COL).floor() as i64)
    }

    fn columns(&self) -> &HashMap<(i64, i64), Vec<u64>> {
        self.cols.get_or_init(|| {
            let mut grid: HashMap<(i64, i64), Vec<u64>> = HashMap::new();
            let mut huge = Vec::new();
            for (id, i) in &self.info {
                if i.geo.disp {
                    continue;
                }
                let (a, b) = (Self::col(i.geo.lo[0], i.geo.lo[1]), Self::col(i.geo.hi[0], i.geo.hi[1]));
                // a map-sized brush (sky walls) would fill thousands of cells; it joins every column instead
                if (b.0 - a.0 + 1) * (b.1 - a.1 + 1) > 4096 {
                    huge.push(*id);
                    continue;
                }
                for x in a.0..=b.0 {
                    for y in a.1..=b.1 {
                        grid.entry((x, y)).or_default().push(*id);
                    }
                }
            }
            if !huge.is_empty() {
                for v in grid.values_mut() {
                    v.extend(huge.iter().copied());
                }
            }
            // columns with no small brush: only the huge ones can be hit there
            grid.insert((i64::MIN, i64::MIN), huge);
            grid
        })
    }

    /// Brushes whose columns meet the ground rectangle of `lo`..`hi` (Source), each once; map-sized ones left out.
    pub fn in_columns(&self, lo: [f64; 3], hi: [f64; 3]) -> Vec<u64> {
        let cols = self.columns();
        let (a, b) = (Self::col(lo[0], lo[1]), Self::col(hi[0], hi[1]));
        let huge: HashSet<u64> = cols.get(&(i64::MIN, i64::MIN)).map(|v| v.iter().copied().collect()).unwrap_or_default();
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for x in a.0..=b.0 {
            for y in a.1..=b.1 {
                for id in cols.get(&(x, y)).into_iter().flatten() {
                    if !huge.contains(id) && seen.insert(*id) {
                        out.push(*id);
                    }
                }
            }
        }
        out
    }

    fn adjacency(&mut self) -> &HashMap<u64, Vec<u64>> {
        if self.adj.is_none() {
            let g = 512.0;
            let mut grid: HashMap<(i64, i64), Vec<u64>> = HashMap::new();
            for (id, i) in &self.info {
                if i.geo.disp || i.huge() {
                    continue;
                }
                for x in (i.geo.lo[0] / g).floor() as i64..=(i.geo.hi[0] / g).floor() as i64 {
                    for y in (i.geo.lo[1] / g).floor() as i64..=(i.geo.hi[1] / g).floor() as i64 {
                        grid.entry((x, y)).or_default().push(*id);
                    }
                }
            }
            let mut adj: HashMap<u64, Vec<u64>> = HashMap::new();
            for cell in grid.values() {
                for (a, ia) in cell.iter().enumerate() {
                    for ib in &cell[a + 1..] {
                        if boxes_touch(&self.info[ia].geo, &self.info[ib].geo) {
                            adj.entry(*ia).or_default().push(*ib);
                            adj.entry(*ib).or_default().push(*ia);
                        }
                    }
                }
            }
            for v in adj.values_mut() {
                v.sort_unstable();
                v.dedup();
            }
            self.adj = Some(adj);
        }
        self.adj.as_ref().unwrap()
    }

    /// The touching brushes around `seed` within `reach` of its centre, the hidden ones left out.
    pub fn structure(&mut self, seed: u64, reach: f64, cut: &HashSet<u64>) -> Vec<u64> {
        let Some(s) = self.info.get(&seed) else { return vec![] };
        let c = [(s.geo.lo[0] + s.geo.hi[0]) / 2.0, (s.geo.lo[1] + s.geo.hi[1]) / 2.0, (s.geo.lo[2] + s.geo.hi[2]) / 2.0];
        if s.huge() || reach <= 0.0 {
            return vec![seed];
        }
        let hidden = self.hidden.clone();
        let adj = self.adjacency().clone();
        let mut seen: BTreeSet<u64> = BTreeSet::from([seed]);
        let mut todo = vec![seed];
        while let Some(a) = todo.pop() {
            for b in adj.get(&a).into_iter().flatten() {
                if seen.contains(b) || cut.contains(b) || hidden.contains(b) {
                    continue;
                }
                let i = &self.info[b];
                if src_box_dist(i.geo.lo, i.geo.hi, c) <= reach {
                    seen.insert(*b);
                    todo.push(*b);
                }
            }
        }
        seen.into_iter().collect()
    }

    pub fn bounds(&self, ids: &BTreeSet<u64>) -> Option<([f64; 3], [f64; 3])> {
        let mut lo = [f64::MAX; 3];
        let mut hi = [f64::MIN; 3];
        for id in ids {
            let Some(i) = self.info.get(id) else { continue };
            for k in 0..3 {
                lo[k] = lo[k].min(i.geo.lo[k]);
                hi[k] = hi[k].max(i.geo.hi[k]);
            }
        }
        (lo[0] <= hi[0]).then_some((lo, hi))
    }

    /// Materials on the map's brushes.
    pub fn material_names(&self) -> Vec<String> {
        self.ctx.sizes.keys().filter(|n| !n.starts_with("tools/")).cloned().collect()
    }

    /// A brush's faces as they are drawn now, by chunk.
    pub fn faces(&self, id: u64) -> Option<&Vec<(ChunkKey, Acc)>> {
        self.info.get(&id)?.cur.as_ref().or_else(|| self.orig.get(&id))
    }

    /// Displacement triangles, once their tree is built.
    pub fn terrain(&self) -> Option<Arc<Bvh>> {
        self.terrain.clone()
    }

    /// Height of the ground (terrain or other brushes) under a Source point, probing down from `from`. A start
    /// point inside a hill (terrain is the first surface above it within `reach`) gives the hill's surface.
    pub fn ground_z(&self, x: f64, y: f64, from: f64, reach: f64, skip: &HashSet<u64>) -> Option<f64> {
        let o = Vec3::from_array(to_bevy32([x as f32, y as f32, from as f32]));
        if let Some(t) = &self.terrain {
            if let Some(up) = t.ray(o, Vec3::Y, reach as f32) {
                let other = self.cast([x, y, from], [0.0, 0.0, 1.0], skip, false, false).map(|h| h.1).unwrap_or(f64::MAX);
                if up.t as f64 <= other + 0.5 {
                    return Some(from + up.t as f64);
                }
            }
        }
        let mut best: Option<f64> = None;
        if let Some(t) = &self.terrain {
            if let Some(h) = t.ray(o, Vec3::NEG_Y, 1e6) {
                best = Some(from - h.t as f64);
            }
        }
        if let Some((_, t)) = self.cast([x, y, from], [0.0, 0.0, -1.0], skip, false, false) {
            let z = from - t;
            best = Some(best.map_or(z, |b: f64| b.max(z)));
        }
        best
    }

    /// Where the ground probe for a brush selection starts above its bottom, and how far up a buried bottom looks.
    fn probe_from(lo: [f64; 3], hi: [f64; 3]) -> (f64, f64) {
        let h = hi[2] - lo[2];
        (lo[2] + crate::ground::lift_for(h as f32) as f64, h.max(64.0))
    }

    /// Bottom of the brushes against the ground under their lowest layer.
    pub fn height(&self, ids: &BTreeSet<u64>) -> Option<Height> {
        let (lo, hi) = self.bounds(ids)?;
        let bottom = lo[2];
        let skip: HashSet<u64> = ids.iter().copied().collect();
        let (from, reach) = Self::probe_from(lo, hi);
        let mut diffs = Vec::new();
        for id in ids {
            let Some(i) = self.info.get(id) else { continue };
            if i.geo.lo[2] > bottom + 8.0 || i.geo.tools {
                continue;
            }
            for fx in [0.1, 0.5, 0.9] {
                for fy in [0.1, 0.5, 0.9] {
                    let x = i.geo.lo[0] + (i.geo.hi[0] - i.geo.lo[0]) * fx;
                    let y = i.geo.lo[1] + (i.geo.hi[1] - i.geo.lo[1]) * fy;
                    if let Some(g) = self.ground_z(x, y, from, reach, &skip) {
                        diffs.push(bottom - g);
                    }
                }
            }
        }
        if diffs.is_empty() {
            return None;
        }
        let min = diffs.iter().copied().fold(f64::MAX, f64::min);
        let max = diffs.iter().copied().fold(f64::MIN, f64::max);
        Some(Height { min, max })
    }
}

// ------------------------------------------------------------------------------------------ drawing

/// Per material and kind: displacements keep their vertex alphas, or a blend shows only its first texture.
fn live_mesh(b: &Brushes, id: u64) -> Vec<((String, bool), Acc)> {
    let mut by: BTreeMap<(String, bool), Acc> = BTreeMap::new();
    for (k, a) in b.faces(id).into_iter().flatten() {
        by.entry((k.0.clone(), k.3)).or_default().append(a);
    }
    by.into_iter().collect()
}

fn respawn(world: &mut World, id: u64) {
    if let Some(e) = world.resource_mut::<Brushes>().live.remove(&id) {
        if let Ok(e) = world.get_entity_mut(e) {
            e.despawn();
        }
    }
    let parts = {
        let b = world.resource::<Brushes>();
        if b.hidden.contains(&id) || !b.info.contains_key(&id) {
            return;
        }
        live_mesh(b, id)
    };
    let root = world.spawn((Transform::IDENTITY, Visibility::Inherited, BrushLive)).id();
    for ((mat, disp), acc) in parts {
        let Some(m) = world.resource::<Lib>().mats.get(&mat).cloned() else { continue };
        let (mesh, aabb) = render::make_world_mesh(acc.into_mesh(disp));
        let h = world.resource_mut::<Assets<Mesh>>().add(mesh);
        let e = world.spawn((Mesh3d(h), MeshMaterial3d::<WfMaterial>(m), Transform::IDENTITY, aabb, WorldPart(layers::of_world(&mat)), ChildOf(root))).id();
        if zone_faces(&mat) {
            world.entity_mut(e).insert(ZoneFaces);
        }
    }
    world.resource_mut::<Brushes>().live.insert(id, root);
}

/// Takes brushes out of their merged chunks and draws them on their own.
fn detach(world: &mut World, ids: &[u64]) {
    for id in unchunk(&mut world.resource_mut::<Brushes>(), ids) {
        respawn(world, id);
    }
}

/// Marks brushes as drawn on their own and their chunks for a rebuild, without drawing them: for callers
/// that respawn every one of them next anyway. The ones newly taken out.
fn unchunk(b: &mut Brushes, ids: &[u64]) -> Vec<u64> {
    let fresh: Vec<u64> = ids.iter().copied().filter(|id| !b.detached.contains(id)).collect();
    for id in &fresh {
        b.detached.insert(*id);
        let keys: Vec<ChunkKey> = b.orig.get(id).map(|v| v.iter().map(|(k, _)| k.clone()).collect()).unwrap_or_default();
        b.dirty_chunks.extend(keys);
    }
    fresh
}

fn rebuild_chunks(world: &mut World) {
    let keys: Vec<ChunkKey> = world.resource_mut::<Brushes>().dirty_chunks.drain().collect();
    for k in keys {
        let (ent, acc) = {
            let b = world.resource::<Brushes>();
            let Some((ent, members)) = b.chunks.get(&k) else { continue };
            let mut acc = Acc::default();
            for m in members {
                if b.detached.contains(m) {
                    continue;
                }
                for (kk, a) in b.orig.get(m).into_iter().flatten() {
                    if *kk == k {
                        acc.append(a);
                    }
                }
            }
            (*ent, acc)
        };
        let (mesh, aabb) = render::make_world_mesh(acc.into_mesh(k.3));
        let h = world.resource_mut::<Assets<Mesh>>().add(mesh);
        if let Ok(mut e) = world.get_entity_mut(ent) {
            e.insert((Mesh3d(h), aabb));
        }
    }
}

/// The picking triangles of one brush as it is now; none when it is gone, hidden or a displacement.
fn brush_tris(b: &Brushes, id: u64, out: &mut Vec<[Vec3; 3]>) {
    let Some(i) = b.info.get(&id) else { return };
    if i.geo.disp || b.hidden.contains(&id) {
        return;
    }
    for (k, a) in b.faces(id).into_iter().flatten() {
        if b.ctx.blend.contains(&k.0) {
            continue;
        }
        for t in a.idx.chunks_exact(3) {
            out.push([Vec3::from_array(a.pos[t[0] as usize]), Vec3::from_array(a.pos[t[1] as usize]), Vec3::from_array(a.pos[t[2] as usize])]);
        }
    }
}

fn start_bvh(b: &mut Brushes) {
    let mut tris: Vec<[Vec3; 3]> = b.static_tris.as_ref().clone();
    let mut ids = vec![0u64; tris.len()];
    for id in b.info.keys() {
        brush_tris(b, *id, &mut tris);
        ids.resize(tris.len(), *id);
    }
    let (tx, rx) = mpsc::channel();
    crate::bg::spawn(move || {
        let _ = tx.send(Bvh::tagged(tris, ids));
    });
    b.bvh_job = Some(Mutex::new(rx));
    b.bvh_dirty = false;
    b.since_job.clear();
}

/// Brushes whose picking triangles changed: the full rebuild is queued and the published mesh patched.
fn bvh_touch(b: &mut Brushes, ids: impl IntoIterator<Item = u64>) {
    for id in ids {
        b.since_pub.insert(id);
        b.since_job.insert(id);
    }
    b.bvh_dirty = true;
    b.patch_dirty = true;
}

/// Meshes of brush texts that are not in the map, by material: previews of parts being built.
pub fn mesh_preview(world: &World, texts: &[String]) -> Vec<(String, Acc)> {
    let Some(b) = world.get_resource::<Brushes>() else { return Vec::new() };
    let mut map = HashMap::new();
    for t in texts {
        if let Some(s) = brushedit::parse(t) {
            scene::mesh_solid(&s, &b.ctx, &mut map, &mut scene::MeshCount::default());
        }
    }
    let mut by: BTreeMap<String, Acc> = BTreeMap::new();
    for (k, a) in &map {
        by.entry(k.0.clone()).or_default().append(a);
    }
    by.into_iter().collect()
}

/// Texture size of a brush material in texels (512 for an unknown one, as the mesher assumes).
pub fn tex_size(world: &World, material: &str) -> (u32, u32) {
    let n = crate::vfs::normalize(material);
    world.get_resource::<Brushes>().and_then(|b| b.ctx.sizes.get(&n).copied()).unwrap_or((512, 512))
}

/// A material whose file came (back) after the map was drawn without it: loaded now, and what was drawn with the
/// stand-in is drawn with it.
pub fn material_arrived(world: &mut World, material: &str) {
    let n = crate::vfs::normalize(material);
    let old_size = world.get_resource::<Brushes>().and_then(|b| b.ctx.sizes.get(&n).copied());
    if !reload_material(world, &n) {
        return;
    }
    let new_size = world.resource::<Brushes>().ctx.sizes.get(&n).copied();
    let Some(h) = world.resource::<Lib>().mats.get(&n).cloned() else { return };
    let mut q = world.query::<(&WorldChunk, &mut MeshMaterial3d<WfMaterial>)>();
    for (c, mut m) in q.iter_mut(world) {
        if c.0.0 == n {
            m.0 = h.clone();
        }
    }
    if old_size != new_size {
        let affected: Vec<u64> = {
            let b = world.resource::<Brushes>();
            b.info.keys().copied().filter(|id| b.faces(*id).into_iter().flatten().any(|(k, _)| k.0 == n)).collect()
        };
        if !affected.is_empty() {
            remesh_uv(world, &affected, &n);
        }
    }
    let live: Vec<u64> = {
        let b = world.resource::<Brushes>();
        b.live.keys().copied().filter(|id| b.faces(*id).into_iter().flatten().any(|(k, _)| k.0 == n)).collect()
    };
    for id in live {
        respawn(world, id);
    }
}

/// Recomputes brush UVs for `material` after its active VTF dimensions changed, keeping welded normals and chunks.
fn remesh_uv(world: &mut World, ids: &[u64], material: &str) {
    let texts: Vec<(u64, String)> = {
        let Some(ed) = world.get_resource::<Editor>() else { return };
        ids.iter().filter_map(|id| ed.doc.solid(*id).map(|t| (*id, t.to_string()))).collect()
    };
    let ctx = world.resource::<Brushes>().ctx.clone();
    use rayon::prelude::*;
    let rebuilt: Vec<(u64, HashMap<ChunkKey, Acc>)> = texts
        .par_iter()
        .filter_map(|(id, t)| {
            let solid = brushedit::parse(t)?;
            let mut map = HashMap::new();
            scene::mesh_solid(&solid, &ctx, &mut map, &mut scene::MeshCount::default());
            map.retain(|k, _| k.0 == material);
            (!map.is_empty()).then_some((*id, map))
        })
        .collect();
    {
        let mut b = world.resource_mut::<Brushes>();
        let Brushes { info, orig, detached, dirty_chunks, rev, .. } = &mut *b;
        for (id, mut map) in rebuilt {
            let is_detached = detached.contains(&id);
            let mut updated = false;
            if let Some(cur) = info.get_mut(&id).and_then(|i| i.cur.as_mut()) {
                for (k, acc) in cur.iter_mut() {
                    if let Some(fresh) = map.remove(k) {
                        if acc.uv.len() == fresh.uv.len() {
                            acc.uv = fresh.uv;
                        } else {
                            *acc = fresh;
                        }
                        updated = true;
                    }
                }
            } else if let Some(pieces) = orig.get_mut(&id) {
                for (k, acc) in pieces.iter_mut() {
                    if let Some(fresh) = map.remove(k) {
                        if acc.uv.len() == fresh.uv.len() {
                            acc.uv = fresh.uv;
                        } else {
                            *acc = fresh;
                        }
                        if !is_detached {
                            dirty_chunks.insert(k.clone());
                        }
                        updated = true;
                    }
                }
            }
            if updated {
                *rev += 1;
            }
        }
    }
    rebuild_chunks(world);
}

/// Forgets what was known of a material, so [`ensure_material`] reads its files again (they have just arrived).
pub fn forget_material(world: &mut World, material: &str) {
    let n = crate::vfs::normalize(material);
    if let Some(mut b) = world.get_resource_mut::<Brushes>() {
        b.ctx.known.remove(&n);
        b.ctx.sizes.remove(&n);
        b.ctx.blend.remove(&n);
    }
}

/// Re-reads a material's files and updates its cached handle (and model copy) in place.
/// False when the game has no such material.
pub fn reload_material(world: &mut World, material: &str) -> bool {
    forget_material(world, material);
    ensure_material_inner(world, material, true)
}

/// Makes a material usable on brushes: loaded for drawing and with its texture size for mapping.
/// False when the game has no such material.
pub fn ensure_material(world: &mut World, material: &str) -> bool {
    ensure_material_inner(world, material, false)
}

fn ensure_material_inner(world: &mut World, material: &str, force: bool) -> bool {
    let n = crate::vfs::normalize(material);
    // no brushes drawn yet (a map still opening): nothing to make usable
    let Some(b) = world.get_resource::<Brushes>() else { return false };
    if !force && b.ctx.known.contains(&n) {
        return true;
    }
    let (vfs, mut have_m, have_t, relief) = {
        let lib = world.resource::<Lib>();
        (lib.vfs.clone(), lib.have_mats(), lib.have_tex(), lib.relief_applied)
    };
    if !vfs.exists(&crate::material::vmt_path(&n)) {
        return false;
    }
    if force {
        have_m.remove(&n);
    }
    let desc = crate::material::resolve(&vfs, &n);
    let size = desc.base.as_ref().and_then(|p| vfs.read(p)).and_then(|b| crate::texture::vtf_size(&b)).unwrap_or((512, 512));
    let mut st = scene::Stats::default();
    let batch = scene::build_assets(&vfs, &[], &[n.clone()], &have_m, &have_t, relief, None, &mut st);
    let blend = batch.materials.iter().any(|(k, m)| *k == n && m.mode == scene::Mode::Blend);
    world.resource_scope(|world, mut lib: Mut<Lib>| {
        world.resource_scope(|world, mut images: Mut<Assets<Image>>| {
            world.resource_scope(|world, mut meshes: Mut<Assets<Mesh>>| {
                let mut mats = world.resource_mut::<Assets<WfMaterial>>();
                lib.upload(batch, &mut images, &mut meshes, &mut mats);
            });
        });
    });
    let mut b = world.resource_mut::<Brushes>();
    b.ctx.known.insert(n.clone());
    b.ctx.sizes.insert(n.clone(), size);
    if blend {
        b.ctx.blend.insert(n);
    } else {
        b.ctx.blend.remove(&n);
    }
    true
}

/// Shading across the borders of changed displacements: every square whose footprint touches one of them takes
/// part, and the points they share get the normal of all their triangles. Returns the neighbours whose drawing
/// changed with them.
fn weld_around(b: &mut Brushes, ids: &[u64]) -> Vec<u64> {
    let changed: Vec<u64> = ids.iter().copied().filter(|id| b.info.get(id).is_some_and(|i| i.geo.disp)).collect();
    if changed.is_empty() {
        return Vec::new();
    }
    let boxes: Vec<([f64; 3], [f64; 3])> = changed.iter().map(|id| (b.info[id].geo.lo, b.info[id].geo.hi)).collect();
    let touches = |lo: &[f64; 3], hi: &[f64; 3]| boxes.iter().any(|(l, h)| lo[0] <= h[0] + 1.0 && hi[0] >= l[0] - 1.0 && lo[1] <= h[1] + 1.0 && hi[1] >= l[1] - 1.0);
    // sets: the loops below go over every brush of the map
    let changed: std::collections::HashSet<u64> = changed.into_iter().collect();
    let near: Vec<u64> = b
        .info
        .iter()
        .filter(|(id, i)| i.geo.disp && !changed.contains(id) && touches(&i.geo.lo, &i.geo.hi))
        .map(|(id, _)| *id)
        .collect();
    let near_set: std::collections::HashSet<u64> = near.iter().copied().collect();
    let Brushes { info, orig, .. } = b;
    for id in &near {
        if let Some(i) = info.get_mut(id) {
            if i.cur.is_none() {
                i.cur = orig.get(id).cloned();
            }
        }
    }
    let mut meshes: Vec<&mut Acc> = Vec::new();
    let mut only: Vec<usize> = Vec::new();
    for (id, i) in info.iter_mut() {
        let mine = changed.contains(id);
        if !mine && !near_set.contains(id) {
            continue;
        }
        for (k, a) in i.cur.iter_mut().flatten() {
            if k.3 {
                if mine {
                    only.push(meshes.len());
                }
                meshes.push(a);
            }
        }
    }
    scene::weld_disp_normals(&mut meshes, Some(&only));
    near
}

/// Port `disp op:seams rect`: over the drawn displacements inside [x0, y0, x1, y1] (Source units), the points that
/// squares share, the largest height gap and the largest angle between the normals they are lit with.
pub fn seams(world: &World, rect: [f64; 4]) -> serde_json::Value {
    let b = world.resource::<Brushes>();
    let q = |p: [f32; 3]| ((p[0] * 2.0).round() as i64, (p[2] * 2.0).round() as i64);
    let mut at: HashMap<(i64, i64), Vec<(u64, f32, [f32; 3])>> = HashMap::new();
    for (id, i) in &b.info {
        if !i.geo.disp || i.geo.hi[0] < rect[0] || i.geo.lo[0] > rect[2] || i.geo.hi[1] < rect[1] || i.geo.lo[1] > rect[3] {
            continue;
        }
        for (k, a) in b.faces(*id).into_iter().flatten() {
            if !k.3 {
                continue;
            }
            for (p, n) in a.pos.iter().zip(&a.nrm) {
                let s = scene::to_source(Vec3::from_array(*p)).map(f64::from);
                if s[0] < rect[0] || s[0] > rect[2] || s[1] < rect[1] || s[1] > rect[3] {
                    continue;
                }
                // ground only: walls and ceilings of caves are not this check's business
                if n[1] < 0.5 {
                    continue;
                }
                at.entry(q(*p)).or_default().push((*id, p[1], *n));
            }
        }
    }
    let (mut dz, mut ang, mut shared) = (0.0f32, 0.0f32, 0usize);
    let mut worst: Option<serde_json::Value> = None;
    for (key, v) in &at {
        if v.iter().all(|(id, _, _)| *id == v[0].0) {
            continue;
        }
        // one floor at this spot: points of different floors (an overhang) are far apart in height
        let lo = v.iter().map(|x| x.1).fold(f32::MAX, f32::min);
        let near: Vec<_> = v.iter().filter(|x| x.1 - lo < 32.0).collect();
        if near.iter().all(|(id, _, _)| *id == near[0].0) {
            continue;
        }
        shared += 1;
        for a in &near {
            for c in &near {
                if a.0 == c.0 {
                    continue;
                }
                let d = (a.1 - c.1).abs();
                let dot = (a.2[0] * c.2[0] + a.2[1] * c.2[1] + a.2[2] * c.2[2]).clamp(-1.0, 1.0);
                let g = dot.acos().to_degrees();
                if d > dz || g > ang {
                    worst = Some(serde_json::json!({"at": [key.0 as f32 / 2.0, -(key.1 as f32) / 2.0], "squares": [a.0, c.0], "dz": d, "deg": g}));
                }
                dz = dz.max(d);
                ang = ang.max(g);
            }
        }
    }
    // a finer square's point inside a coarser square's edge: on that edge in height, and shaded alike
    let meshes: Vec<&Acc> = b
        .info
        .iter()
        .filter(|(_, i)| i.geo.disp && !(i.geo.hi[0] < rect[0] || i.geo.lo[0] > rect[2] || i.geo.hi[1] < rect[1] || i.geo.lo[1] > rect[3]))
        .flat_map(|(id, _)| b.faces(*id).into_iter().flatten().filter(|(k, _)| k.3).map(|(_, a)| a))
        .collect();
    let mut tjoins = 0usize;
    for (mi, v, mj, a, e, t) in scene::disp_tjoins(&meshes) {
        let (p, n) = (meshes[mi].pos[v], meshes[mi].nrm[v]);
        let s = scene::to_source(Vec3::from_array(p)).map(f64::from);
        if s[0] < rect[0] || s[0] > rect[2] || s[1] < rect[1] || s[1] > rect[3] || n[1] < 0.5 {
            continue;
        }
        tjoins += 1;
        let (pa, pb) = (meshes[mj].pos[a], meshes[mj].pos[e]);
        let d = (p[1] - (pa[1] + (pb[1] - pa[1]) * t)).abs();
        let m = scene::edge_normal(meshes[mj], a, e, t);
        let g = (n[0] * m[0] + n[1] * m[1] + n[2] * m[2]).clamp(-1.0, 1.0).acos().to_degrees();
        if d > dz || g > ang {
            worst = Some(serde_json::json!({"at": [s[0], s[1]], "tjoin": true, "dz": d, "deg": g}));
        }
        dz = dz.max(d);
        ang = ang.max(g);
    }
    serde_json::json!({"shared": shared, "tjoins": tjoins, "max_dz": dz, "max_deg": ang, "worst": worst})
}

/// After the document's brushes changed: their index, their drawing, the picking mesh and names.
pub fn changed(world: &mut World, ids: &[u64]) {
    if !world.contains_resource::<Brushes>() {
        return;
    }
    let states: Vec<(u64, Option<String>, Option<SolidOwner>)> = {
        let ed = world.resource::<Editor>();
        ids.iter().map(|id| (*id, ed.doc.solid(*id).map(str::to_string), ed.doc.solid_owner(*id).cloned())).collect()
    };
    let mut renames: Vec<(String, String)> = Vec::new();
    {
        let ctx = world.resource::<Brushes>().ctx.clone();
        // parse, mesh and key are per brush: thousands of them after a big move or undo
        use rayon::prelude::*;
        let built: Vec<(u64, Option<Option<Info>>)> = states
            .par_iter()
            .map(|(id, text, owner)| match (text, owner) {
                (Some(t), Some(o)) => {
                    let Some(solid) = brushedit::parse(t) else { return (*id, None) };
                    let geo = scene::solid_geo(&solid);
                    let mut map = HashMap::new();
                    scene::mesh_solid(&solid, &ctx, &mut map, &mut scene::MeshCount::default());
                    let mut v: Vec<(ChunkKey, Acc)> = map.into_iter().collect();
                    v.sort_by(|a, b| a.0.cmp(&b.0));
                    (*id, Some(Some(Info { geo, owner: o.clone(), key: brushedit::key(t), cur: Some(v) })))
                }
                _ => (*id, Some(None)),
            })
            .collect();
        let mut b = world.resource_mut::<Brushes>();
        for (id, info) in built {
            match info {
                None => {}
                Some(Some(info)) => {
                    if let Some(o) = b.info.get(&id).map(|i| i.key.hash.clone()) {
                        if o != info.key.hash {
                            renames.push((o, info.key.hash.clone()));
                        }
                    }
                    b.info.insert(id, info);
                }
                Some(None) => {
                    b.info.remove(&id);
                }
            }
        }
        b.adj = None;
        b.cols = std::sync::OnceLock::new();
        // terrain is in the picking mesh through static_tris, which the terrain module replaces itself
        if !states.iter().all(|(id, _, _)| b.info.get(id).is_some_and(|i| i.geo.disp)) {
            bvh_touch(&mut b, states.iter().map(|s| s.0));
        }
        b.rev += 1;
    }
    let mut live: Vec<u64> = ids.to_vec();
    live.extend(weld_around(&mut world.resource_mut::<Brushes>(), ids));
    unchunk(&mut world.resource_mut::<Brushes>(), &live);
    for id in &live {
        respawn(world, *id);
    }
    if !renames.is_empty() {
        if let Some(mut cat) = world.get_resource_mut::<crate::catalog::Catalog>() {
            let mut touched = false;
            for list in cat.structures.values_mut() {
                for h in list.iter_mut() {
                    if let Some((_, n)) = renames.iter().find(|(o, _)| o == h) {
                        *h = n.clone();
                        touched = true;
                    }
                }
            }
            if touched {
                cat.save_prefs();
            }
        }
    }
    let alive: Vec<u64> = {
        let b = world.resource::<Brushes>();
        world.resource::<BrushSel>().ids.iter().copied().filter(|id| b.info.contains_key(id)).collect()
    };
    world.resource_mut::<BrushSel>().ids = alive.into_iter().collect();
    refresh_boxes(world);
    crate::terrain::changed(world, ids);
}

/// The terrain surface changed (a sculpt): the ground probe and the picking mesh are rebuilt from these
/// triangles, by material; see-through materials stay out as at load.
pub fn replace_terrain(world: &mut World, parts: Vec<(String, Vec<[Vec3; 3]>)>) {
    let Some(mut b) = world.get_resource_mut::<Brushes>() else { return };
    let tris: Vec<[Vec3; 3]> = parts.into_iter().filter(|(m, _)| !b.ctx.blend.contains(m)).flat_map(|(_, t)| t).collect();
    let tris = Arc::new(tris);
    let (tx, rx) = mpsc::channel();
    let st = tris.clone();
    crate::bg::spawn(move || {
        let _ = tx.send(Bvh::new(st.as_ref().clone()));
    });
    b.static_tris = tris;
    b.terrain_job = Some(Mutex::new(rx));
    b.bvh_dirty = true;
}

fn refresh_boxes(world: &mut World) {
    let (v, ids): (Vec<([f32; 3], [f32; 3])>, Vec<u64>) = {
        let b = world.resource::<Brushes>();
        b.info
            .iter()
            .filter(|(id, i)| !i.geo.disp && !i.geo.tools && !b.hidden.contains(id) && i.geo.lo != i.geo.hi)
            .map(|(id, i)| (([i.geo.lo[0] as f32, i.geo.lo[1] as f32, i.geo.lo[2] as f32], [i.geo.hi[0] as f32, i.geo.hi[1] as f32, i.geo.hi[2] as f32]), *id))
            .unzip()
    };
    world.insert_resource(crate::work::BrushBoxes(v, ids));
}

// ------------------------------------------------------------------------------------------ frame

fn update(world: &mut World) {
    if !world.contains_resource::<Brushes>() || !world.contains_resource::<Editor>() {
        return;
    }
    let off = {
        let v = world.resource::<ViewState>();
        (v.layers_off.contains(&crate::layers::Layer::Brushes), v.layers_off.contains(&crate::layers::Layer::Water), v.layers_off.contains(&crate::layers::Layer::Helpers))
    };
    if world.resource::<Brushes>().off != off {
        world.resource_mut::<Brushes>().off = off;
    }
    let quiet = world.resource::<ViewState>().zones_quiet();
    if world.resource::<Brushes>().zones_quiet != quiet {
        world.resource_mut::<Brushes>().zones_quiet = quiet;
    }
    if world.get_resource::<crate::work::BrushBoxes>().is_none_or(|b| b.1.is_empty()) && !world.resource::<Brushes>().info.is_empty() {
        refresh_boxes(world);
    }
    let sel: Vec<u64> = {
        let s = world.resource::<BrushSel>();
        s.ids.iter().chain(&s.carried_solids).copied().collect()
    };
    if !sel.is_empty() && sel.iter().any(|id| !world.resource::<Brushes>().detached.contains(id)) {
        let _s = info_span!("brushes_detach", n = sel.len()).entered();
        detach(world, &sel);
    }
    if !world.resource::<Brushes>().dirty_chunks.is_empty() {
        let _s = info_span!("brushes_rebuild_chunks", n = world.resource::<Brushes>().dirty_chunks.len()).entered();
        rebuild_chunks(world);
    }
    {
        let mut b = world.resource_mut::<Brushes>();
        if let Some(rx) = &b.terrain_job {
            let got = rx.lock().ok().and_then(|r| r.try_recv().ok());
            if let Some(t) = got {
                b.terrain = Some(Arc::new(t));
                b.terrain_job = None;
                b.rev += 1;
            }
        }
        if let Some(rx) = &b.bvh_job {
            let got = rx.lock().ok().and_then(|r| r.try_recv().ok());
            if let Some(t) = got {
                b.bvh_job = None;
                // what changed while it was built still needs the patch
                b.since_pub = b.since_job.clone();
                b.patch_dirty = true;
                drop(b);
                world.resource_mut::<Editor>().world_bvh = Arc::new(t);
                b = world.resource_mut::<Brushes>();
            }
        }
        if b.bvh_dirty && b.bvh_job.is_none() {
            start_bvh(&mut b);
        }
        if b.patch_dirty {
            b.patch_dirty = false;
            let mut extra = Vec::new();
            for id in &b.since_pub {
                brush_tris(&b, *id, &mut extra);
            }
            let skip = b.since_pub.clone();
            drop(b);
            let mut ed = world.resource_mut::<Editor>();
            ed.world_bvh = Arc::new(ed.world_bvh.patched(skip, extra));
        }
    }
    let rev = world.resource::<Brushes>().rev;
    let seen = world.resource::<BrushViewRev>().0;
    if seen != rev {
        world.resource_mut::<BrushViewRev>().0 = rev;
        let _s = info_span!("brushes_refresh_view").entered();
        refresh_view(world);
    }
}

#[derive(Resource, Default)]
pub struct BrushViewRev(u64);

/// The card is read again next frame: something it shows changed outside the brushes (a material's file).
pub fn stale_view(world: &mut World) {
    if let Some(mut r) = world.get_resource_mut::<BrushViewRev>() {
        r.0 = u64::MAX;
    }
}

fn refresh_view(world: &mut World) {
    // the card of water drawn by points offers the ground's paints for its bank
    let first = world.resource::<BrushSel>().ids.iter().next().copied();
    if first.is_some_and(|id| crate::shape::card_info(world.resource::<Editor>(), id).is_some()) {
        crate::paint::build(world);
    }
    let key = {
        let s = world.resource::<BrushSel>();
        (s.ids.iter().copied().collect::<Vec<u64>>(), s.take_along)
    };
    let (rev, mark) = {
        let ed = world.resource::<Editor>();
        (ed.revision, ed.doc.peek_id())
    };
    // a thing hidden after the list was made stays behind, like one hidden before
    let t0 = std::time::Instant::now();
    let (carried, carried_solids, doubtful) = if world.resource::<BrushSel>().carried_key.as_ref() == Some(&key) {
        let ed = world.resource::<Editor>();
        let hidden = &world.resource::<crate::editor::ViewState>().hidden;
        let s = world.resource::<BrushSel>();
        let b = world.resource::<Brushes>();
        let mut c: Vec<u64> = s.carried.iter().copied().filter(|id| ed.doc.get(*id).is_some() && !hidden.contains(id)).collect();
        let mut cs: Vec<u64> = s.carried_solids.iter().copied().filter(|id| b.info.contains_key(id) && !b.hidden.contains(id) && !s.ids.contains(id)).collect();
        let mut d: Vec<u64> = s.doubtful.iter().copied().filter(|id| ed.doc.get(*id).is_some() && !hidden.contains(id)).collect();
        if s.carried_rev != rev && mark > s.carried_mark {
            let _s = info_span!("brushes_carried_new").entered();
            let new = carried(world, s.carried_mark);
            for id in new.points {
                if !c.contains(&id) {
                    c.push(id);
                }
            }
            for id in new.solids {
                if !cs.contains(&id) {
                    cs.push(id);
                }
            }
            d.extend(new.doubtful);
        }
        (c, cs, d)
    } else {
        let _s = info_span!("brushes_carried").entered();
        let c = carried(world, 0);
        (c.points, c.solids, c.doubtful)
    };
    {
        let mut s = world.resource_mut::<BrushSel>();
        let fresh = s.carried_key.as_ref() != Some(&key);
        if fresh {
            s.ask_delete = None;
        }
        if fresh || s.carried_rev != rev {
            s.carried_ms = t0.elapsed().as_secs_f32() * 1000.0;
        }
        s.carried = carried.clone();
        s.carried_solids = carried_solids.clone();
        s.doubtful = doubtful.clone();
        s.carried_key = Some(key);
        s.carried_rev = rev;
        s.carried_mark = s.carried_mark.max(mark);
    }
    let names: Vec<(String, Vec<String>)> = world.get_resource::<crate::catalog::Catalog>().map(|c| c.structures.iter().map(|(k, v)| (k.clone(), v.clone())).collect()).unwrap_or_default();
    let s = world.resource::<BrushSel>();
    let forget = world.resource::<Editor>().forget.clone();
    let b = world.resource::<Brushes>();
    // a selection made by clicking still shows its remembered name when it is exactly that structure
    let name = s.name.clone().or_else(|| {
        let mine: HashSet<&str> = s.ids.iter().filter_map(|id| b.info.get(id)).map(|i| i.key.hash.as_str()).collect();
        (!mine.is_empty()).then(|| names.iter().find(|(_, hs)| hs.len() == mine.len() && hs.iter().all(|h| mine.contains(h.as_str()))).map(|(n, _)| n.clone())).flatten()
    });
    let mut v = BrushView { count: s.ids.len(), structure: s.reach.is_some_and(|r| r > 0), reach: s.reach, carried: carried.len(), take_along: s.take_along, name, split_next: s.split_next, hidden: b.hidden.len(), forget: forget.len(), ..Default::default() };
    v.released = s.released.as_ref().filter(|(ids, _)| *ids == s.ids).map_or(0, |x| x.1);
    v.carried_solids = carried_solids.len();
    v.carried_pieces = things_of(world.resource::<Editor>(), &carried_solids);
    v.carry_boxes = carried_solids.iter().filter_map(|id| b.info.get(id)).map(|i| (i.geo.lo, i.geo.hi)).collect();
    v.carried_ids = carried.clone();
    v.ask_delete = s.ask_delete;
    v.doubtful_ids = doubtful;
    v.cutter = s.cutter(b);
    v.hollowed = s.hollowed.as_ref().filter(|(ids, _)| *ids == s.ids).map(|x| x.1);
    v.outline = outline_view(world.resource::<Editor>(), &s.ids);
    v.outline_plain = s.outline_plain.as_ref().is_some_and(|ids| *ids == s.ids);
    v.round = round_view(world.resource::<Editor>(), &s.ids);
    v.figure = figure_view(world.resource::<Editor>(), &s.ids);
    v.text = text_view(world.resource::<Editor>(), &s.ids);
    // an outline block is one thing: its pieces are not blocks to merge or to cut out of each other
    if v.outline.is_some() || v.round.is_some() || v.text.is_some() {
        v.cutter = None;
    }
    // one brush, or pieces of one wall: that wall's openings
    if let Some(first) = s.ids.iter().next().copied().filter(|_| s.ids.len() <= 64) {
        if let Some(w) = crate::openings::wall_of(b, world.resource::<Editor>(), first) {
            if s.ids.iter().all(|id| w.ids.contains(id)) {
                v.holes = w.holes.clone();
                v.wall_axis = w.axis;
                v.wall_floor = w.lo[2];
            }
        } else if let Some(w) = crate::cutout::wall_of(b, world.resource::<Editor>(), first) {
            if s.ids.iter().all(|id| w.ids.contains(id)) {
                v.cuts = crate::cutout::rows(&w);
            }
        }
    }
    if v.cuts.is_empty() {
        let mut along = [0.0; 3];
        along[v.wall_axis] = 1.0;
        v.cuts = v
            .holes
            .iter()
            .map(|(lo, hi)| crate::cutout::HoleRow {
                shape: "rect",
                name: v.hole_kind(lo),
                w: hi[v.wall_axis] - lo[v.wall_axis],
                h: hi[2] - lo[2],
                z0: lo[2] - v.wall_floor,
                sides: 0,
                at: [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, (lo[2] + hi[2]) / 2.0],
                along,
                boxed: true,
            })
            .collect();
    }
    // pieces of one wall with openings are not a block and its cutter
    if !v.cuts.is_empty() {
        v.cutter = None;
    }
    // not while the selection is dragged: it is worked out again when it lands
    if s.ids.len() >= 2 && s.ids.len() <= 4000 && s.drag.is_none() {
        let _s = info_span!("brushes_join_view").entered();
        v.join = crate::join::view(world, &s.ids);
    }
    if s.ids.len() <= 400 {
        let ed = world.resource::<Editor>();
        // a side standing across the grid's axes: built pieces may have corners off whole units and still be
        // square, a built part's mitred corners and hips are meant to stand across, and so are the joints of a
        // block cut to a shape
        let built = |id: &u64| ed.doc.solid_owner(*id).and_then(|o| ed.doc.owner_kv(o)).is_some_and(|kv| kv.iter().any(|(k, _)| k == crate::build::parts::KEY || k == "rh_cut"));
        v.off_turn = s.ids.iter().filter(|id| !built(id)).filter_map(|id| ed.doc.solid(*id)).filter(|t| !brushedit::has_disp(t)).filter_map(|t| brushedit::parse(t)).filter(|solid| {
            crate::brush::solid_faces(solid).0.iter().any(|f| {
                let (x, y) = (f.normal[0].abs(), f.normal[1].abs());
                x.hypot(y) > 0.05 && x.min(y) / x.hypot(y) > 0.01
            })
        }).count();
    }
    if s.ids.len() == 1 {
        let id = *s.ids.iter().next().unwrap();
        v.flat_top =world.resource::<Editor>().doc.solid(id).and_then(brushedit::parse).is_some_and(|solid| crate::brush::solid_faces(&solid).0.iter().any(|f| f.normal[2] > 0.999));
        v.own = world.resource::<Editor>().doc.solid(id).filter(|t| !brushedit::has_disp(t)).and_then(crate::reshape::own_frame).map(|(yaw, size, _)| (yaw, size));
    }
    if let Some(c) = world.get_resource::<crate::build::BuiltCache>() {
        v.built = c.parts.iter().filter(|f| f.solids.iter().any(|id| s.ids.contains(id))).count();
    }
    if let Some((lo, hi)) = b.bounds(&s.ids) {
        v.lo = lo;
        v.hi = hi;
        // a block put on a wall holds on to it: how far it is off the ground says nothing wrong
        v.height = b.height(&s.ids).filter(|_| !v.outline.as_ref().is_some_and(|o| o.frame.is_some()));
        v.water = crate::water::view(b, &s.ids);
        v.mirror = crate::mirror::view(world.resource::<Editor>(), b, &s.ids);
        v.screen = crate::screen::view(world.resource::<Editor>(), b, &s.ids);
        // a thing drawn by points shows its card only when it is selected alone
        let alone = s.ids.iter().next().and_then(|id| crate::shape::body(world.resource::<Editor>(), *id)).is_some_and(|own| s.ids.iter().all(|i| own.contains(i)));
        if let Some(w) = v.water.as_mut() {
            w.shape = s.ids.iter().next().filter(|_| alone).and_then(|id| crate::shape::card_info(world.resource::<Editor>(), *id));
            w.material = crate::water::water_material(world);
            w.look = crate::water::look_of(world, &w.material);
        }
        // a bank takes one of the ground's own paints
        if v.water.as_ref().is_some_and(|w| w.shape.is_some()) {
            let paints = world.resource::<crate::paint::Palette>().paired().map(|s| (s.tex.clone(), s.name.clone())).collect();
            if let Some(w) = v.water.as_mut() {
                w.paints = paints;
            }
        }
        v.road = s.ids.iter().next().filter(|_| alone && v.water.is_none()).and_then(|id| crate::shape::road_info(world.resource::<Editor>(), *id));
        if !alone {
            v.whole = crate::shape::wholes(world.resource::<Editor>(), &s.ids).into_iter().map(|(label, own)| (label, own.len())).collect();
        }
        if v.road.is_none() && v.water.is_none() && s.ids.len() <= EDGE_STRIP_SEL && s.drag.is_none() {
            let ed = world.resource::<Editor>();
            let texts: Vec<String> = s.ids.iter().filter_map(|i| ed.doc.solid(*i)).map(str::to_string).collect();
            v.edges = crate::edgestrip::edges(&texts).into_iter().take(EDGE_STRIP_ROWS).collect();
        }
    }
    v.strip_mat = s.strip_mat.clone();
    let mut mats: HashMap<String, usize> = HashMap::new();
    let mut owners: BTreeMap<String, usize> = BTreeMap::new();
    let ed = world.resource::<Editor>();
    for id in &s.ids {
        let Some(i) = b.info.get(id) else { continue };
        for m in &i.key.mats {
            if !m.starts_with("TOOLS/") {
                *mats.entry(m.to_ascii_lowercase()).or_default() += 1;
            }
        }
        let o = match &i.owner {
            SolidOwner::World => "мир".to_string(),
            // a part that turns by an angle is a rotating door to the engine, not to the one who made it
            o if ed.doc.owner_kv(o).is_some_and(|kv| kv.iter().any(|(k, v)| k == crate::mech::MECH_KEY && v == "turn")) => "поворачивается".to_string(),
            o => ed.doc.owner_kv(o).and_then(|kv| kv.iter().find(|(k, _)| k == "classname").map(|(_, c)| c.clone())).unwrap_or_else(|| "сущность".into()),
        };
        *owners.entry(o).or_default() += 1;
        v.boxes.push((i.geo.lo, i.geo.hi));
        v.ids.push(*id);
    }
    let mut mats: Vec<(String, usize)> = mats.into_iter().collect();
    mats.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    v.mats = mats;
    v.owners = owners.iter().map(|(k, n)| if *n > 1 { format!("{k} ×{n}") } else { k.clone() }).collect::<Vec<_>>().join(", ");
    v.kinds = owners.into_iter().collect();
    let hashes: HashSet<&str> = b.info.values().map(|i| i.key.hash.as_str()).collect();
    v.names = names.iter().map(|(n, l)| (n.clone(), l.iter().filter(|h| hashes.contains(h.as_str())).count(), l.len())).collect();
    for st in &b.stale {
        if forget.iter().any(|f| f == &st.id || f.starts_with(&format!("{}:", st.id))) {
            continue;
        }
        let text = if st.op == "disp_edit" {
            match st.reason.as_str() {
                "changed" => "рельеф не наложен: генератор переделал эту землю (правка хранится)".to_string(),
                "power" => "рельеф не наложен: генератор сменил густоту этой земли (правка хранится)".to_string(),
                _ => "рельеф не наложен: этой земли больше нет (правка хранится)".to_string(),
            }
        } else if st.op == "water_level" {
            "уровень воды не применён: этой воды больше нет на её месте (правка хранится)".to_string()
        } else if keyed(&st.op) {
            format!("{} ({}): не найдено {}", if st.label.is_empty() { "постройка" } else { &st.label }, crate::names::count(st.total, "блок", "блока", "блоков"), st.missing.len())
        } else {
            format!("блок не найден ({})", match st.op.as_str() {
                "remove_solid" => "удаление",
                "replace_solid" => "замена",
                _ => "правка",
            })
        };
        let at = st.missing.first().map(|m| m.target).unwrap_or([0.0; 3]);
        let can_apply = if st.op == "disp_edit" {
            crate::disp_stale::can_apply(b, st)
        } else if st.op == "water_level" {
            // the water is gone from where it was: there is nothing to move
            false
        } else {
            st.op == "replace_solid" && st.solid.is_some() || st.missing.iter().any(|m| candidate(b, m, &HashSet::new()).is_some())
        };
        v.problems.push(BProblem { kind: BKind::Stale, key: st.id.clone(), text, ids: vec![], at, can_apply, confirm: st.op == "disp_edit" });
        for m in &st.missing {
            // the box of the moved brush: extents through the absolute rotation
            let size = match &st.transform {
                Some(t) => [0, 1, 2].map(|i| (0..3).map(|j| t.r[i][j].abs() * m.size[j]).sum::<f64>()),
                None => m.size,
            };
            v.ghosts.push((m.target, size));
        }
    }
    for g in &b.moved {
        let ids: BTreeSet<u64> = g.iter().copied().filter(|id| b.info.contains_key(id)).collect();
        if ids.is_empty() {
            continue;
        }
        if let Some(h) = b.height(&ids) {
            if h.bad() {
                let (lo, hi) = b.bounds(&ids).unwrap();
                v.problems.push(BProblem {
                    kind: BKind::Height,
                    key: format!("{}", ids.iter().next().unwrap()),
                    text: format!("постройка ×{}: {}", ids.len(), h.text()),
                    ids: ids.into_iter().collect(),
                    at: [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, lo[2]],
                    can_apply: true,
                    confirm: false,
                });
            }
        }
    }
    let gaps = crate::gaps::current(world);
    let mut plates: Vec<u64> = gaps.iter().map(|g| g.plate).collect();
    plates.dedup();
    for plate in plates.into_iter().take(GAP_ROWS) {
        let Some(g) = crate::gaps::widest(&gaps, plate) else { continue };
        v.problems.push(BProblem { kind: BKind::Gap, key: plate.to_string(), text: gap_text(g), ids: vec![plate], at: g.at, can_apply: true, confirm: false });
    }
    v.gaps = gaps.into_iter().filter(|g| s.ids.contains(&g.plate)).collect();
    world.insert_resource(v);
}

/// Slit rows in the problems window; the rest show as the earlier ones are closed.
const GAP_ROWS: usize = 20;

/// «Щель: свет пройдёт» and where, in centimetres.
pub fn gap_text(g: &crate::gaps::Gap) -> String {
    let cm = g.width * 100.0 / crate::tools::UNITS_PER_M as f64;
    let cm = if cm < 10.0 { format!("{:.1}", cm).replace('.', ",") } else { format!("{cm:.0}") };
    match g.side {
        4 => format!("Щель: свет пройдёт — потолок не лежит на стене, зазор {cm} см"),
        5 => format!("Щель: свет пройдёт — над плитой зазор {cm} см до блока"),
        _ => format!("Щель: свет пройдёт — край пола или потолка не доходит до стены на {cm} см"),
    }
}

fn draw(mut g: Gizmos, mut over: Gizmos<ThroughWalls>, v: Option<Res<BrushView>>, flash: Option<Res<HollowFlash>>, sel: Option<Res<BrushSel>>, ents: Option<Res<Ents>>, tfs: Query<&Transform>) {
    if let Some(f) = flash.filter(|f| f.live()) {
        // the hollow, through the walls, fading out
        let a = 1.0 - f.at.elapsed().as_secs_f32() / HollowFlash::SECS;
        let c = Color::srgba(0.45, 0.85, 1.0, a);
        for (lo, hi) in &f.boxes {
            let p = Vec3::from_array(to_bevy32([lo[0] as f32, lo[1] as f32, lo[2] as f32]));
            let q = Vec3::from_array(to_bevy32([hi[0] as f32, hi[1] as f32, hi[2] as f32]));
            let tf = Transform::from_translation((p + q) * 0.5).with_scale((q - p).abs().max(Vec3::splat(1.0)));
            over.cube(tf, c);
            // its floor crossed, so it reads as a room and not as one more outline
            let y = p.y.min(q.y);
            over.line(Vec3::new(p.x, y, p.z), Vec3::new(q.x, y, q.z), c);
            over.line(Vec3::new(p.x, y, q.z), Vec3::new(q.x, y, p.z), c);
        }
    }
    let Some(v) = v else { return };
    let drag = sel.as_ref().and_then(|s| s.drag.as_ref().map(|d| d.0));
    if (drag.is_some() || carry_shown()) && v.count > 0 {
        // faint, through the walls too: most of it stands inside
        let c = Color::srgba(0.55, 0.9, 0.6, 0.55);
        let delta = drag.unwrap_or(Transform::IDENTITY);
        for (lo, hi) in &v.carry_boxes {
            let a = Vec3::from_array(to_bevy32([lo[0] as f32, lo[1] as f32, lo[2] as f32]));
            let b = Vec3::from_array(to_bevy32([hi[0] as f32, hi[1] as f32, hi[2] as f32]));
            let tf = Transform::from_translation((a + b) * 0.5).with_scale((b - a).abs().max(Vec3::splat(1.0)));
            over.cube(delta * tf, c);
        }
        if let Some(ents) = ents {
            let stay = Color::srgba(0.95, 0.45, 0.35, 0.55);
            for (id, c) in v.carried_ids.iter().map(|id| (id, c)).chain(v.doubtful_ids.iter().map(|id| (id, stay))) {
                let Some(root) = ents.roots.get(id) else { continue };
                let Ok(tf) = tfs.get(*root) else { continue };
                let (lo, hi) = match ents.pick.get(id).filter(|p| p.model.is_some()) {
                    Some(p) => (p.local_min, p.local_max),
                    None => (Vec3::splat(-8.0), Vec3::splat(8.0)),
                };
                let local = Transform::from_translation((lo + hi) * 0.5).with_scale((hi - lo).abs().max(Vec3::splat(2.0)));
                over.cube(*tf * local, c);
            }
        }
    }
    // bright where it is in the open, dimmer where geometry covers it
    let ghost = Color::srgba(0.9, 0.55, 0.35, 0.95);
    let hidden = Color::srgba(0.9, 0.55, 0.35, 0.4);
    for (c, s) in &v.ghosts {
        let cb = Vec3::from_array(to_bevy32([c[0] as f32, c[1] as f32, c[2] as f32]));
        let sb = Vec3::new(s[0] as f32, s[2] as f32, s[1] as f32);
        let tf = Transform::from_translation(cb).with_scale(sb.max(Vec3::splat(2.0)));
        over.cube(tf, hidden);
        g.cube(tf, ghost);
    }
    if v.count > 0 && v.count <= 400 {
        let c = Color::srgba(0.886, 0.69, 0.36, 0.35);
        // what «Вычесть» would cut out stands red, through walls too: it is often inside the other
        let cut = Color::srgba(0.95, 0.25, 0.2, 1.0);
        let cut_hidden = Color::srgba(0.95, 0.25, 0.2, 0.45);
        for ((lo, hi), id) in v.boxes.iter().zip(&v.ids) {
            let a = Vec3::from_array(to_bevy32([lo[0] as f32, lo[1] as f32, lo[2] as f32]));
            let b = Vec3::from_array(to_bevy32([hi[0] as f32, hi[1] as f32, hi[2] as f32]));
            let tf = Transform::from_translation((a + b) * 0.5).with_scale((b - a).abs().max(Vec3::splat(1.0)));
            if v.cutter == Some(*id) {
                g.cube(tf.with_scale(tf.scale + Vec3::splat(1.0)), cut);
                over.cube(tf, cut_hidden);
            } else {
                g.cube(tf, c);
            }
        }
        // the edge under the pointer in «Полоса вдоль края», bright and a little raised so it reads over the top
        let hover = *EDGE_HOVER.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(e) = hover.filter(|h| h.1.elapsed().as_millis() < 300).and_then(|h| v.edges.get(h.0)) {
            let c = Color::srgba(0.3, 0.95, 1.0, 1.0);
            for w in e.pts.windows(2) {
                for lift in [0.5f32, 1.5, 2.5] {
                    let pa = Vec3::from_array(to_bevy32([w[0][0] as f32, w[0][1] as f32, w[0][2] as f32 + lift]));
                    let pb = Vec3::from_array(to_bevy32([w[1][0] as f32, w[1][1] as f32, w[1][2] as f32 + lift]));
                    over.line(pa, pb, c);
                }
            }
        }
        // what «Состыковать» takes off the giving block, yellow, through the other one too
        if let Some(j) = &v.join {
            // lemon, not amber: it has to read over the orange of the selection; three close lines make it thick
            let (y, y_hidden) = (Color::srgba(1.0, 1.0, 0.25, 1.0), Color::srgba(1.0, 1.0, 0.25, 0.8));
            let nudge = [Vec3::ZERO, Vec3::splat(0.6), Vec3::splat(-0.6)];
            for (a, b) in j.edges.iter().chain(&j.reach) {
                let pa = Vec3::from_array(to_bevy32(a.map(|x| x as f32)));
                let pb = Vec3::from_array(to_bevy32(b.map(|x| x as f32)));
                for d in nudge {
                    g.line(pa + d, pb + d, y);
                    over.line(pa + d, pb + d, y_hidden);
                }
            }
        }
    } else if v.count > 400 {
        // too many boxes to draw each: one round the whole selection
        let a = Vec3::from_array(to_bevy32(v.lo.map(|x| x as f32)));
        let b = Vec3::from_array(to_bevy32(v.hi.map(|x| x as f32)));
        g.cube(Transform::from_translation((a + b) * 0.5).with_scale((b - a).abs().max(Vec3::splat(1.0))), Color::srgba(0.886, 0.69, 0.36, 0.6));
    }
}

/// Selected brushes' live roots, for the outline: (key that cannot clash with an entity id, root).
pub fn outline_targets(world: &World) -> Vec<(u64, Entity)> {
    let (Some(b), Some(s)) = (world.get_resource::<Brushes>(), world.get_resource::<BrushSel>()) else { return vec![] };
    s.ids.iter().filter_map(|id| b.live.get(id).map(|e| (*id | (1 << 63), *e))).collect()
}

// ------------------------------------------------------------------------------------------ carried things

/// What goes along with the selection, and what stands walled in by it but stays.
#[derive(Default)]
struct Carried {
    points: Vec<u64>,
    solids: Vec<u64>,
    doubtful: Vec<u64>,
}

/// What goes along with the selected brushes (see `carry`): point things, and other brushes, whole brush
/// entities at a time. Ladders take their step-off points; overlays lying on selected faces always go. Only
/// things with ids from `since` on are looked at.
fn carried(world: &World, since: u64) -> Carried {
    let mut out = Carried::default();
    let s = world.resource::<BrushSel>();
    if s.ids.is_empty() || !s.take_along {
        return out;
    }
    let b = world.resource::<Brushes>();
    let boxes: Vec<([f64; 3], [f64; 3])> = s.ids.iter().filter_map(|id| b.info.get(id)).map(|i| (i.geo.lo, i.geo.hi)).collect();
    let Some(shape) = crate::carry::Shape::new(boxes) else { return out };
    let (lo, hi) = (shape.lo, shape.hi);
    let reach = crate::carry::BLOCK_PAD.max(CARRY_MARGIN);
    let far = |a: [f64; 3], c: [f64; 3]| (0..3).any(|k| c[k] < lo[k] - reach || a[k] > hi[k] + reach);
    let ed = world.resource::<Editor>();
    let hidden = &world.resource::<crate::editor::ViewState>().hidden;
    let skip: HashSet<u64> = s.ids.iter().copied().collect();
    let faces: HashSet<u64> = s.ids.iter().filter_map(|id| ed.doc.solid(*id)).flat_map(crate::carry::side_ids).collect();
    for (id, e) in ed.doc.points() {
        // a counter is not seen in the view: one going along would be a thing nobody can find
        if id < since || GLOBAL_CLASSES.contains(&e.class()) || hidden.contains(&id) || crate::mechcount::backstage(e) || crate::rope::is_node(e) {
            continue;
        }
        if crate::carry::is_overlay(e) && crate::carry::overlay_sides(e).iter().any(|f| faces.contains(f)) {
            out.points.push(id);
            continue;
        }
        let Some(o) = e.vec3("origin") else { continue };
        let p = [o[0] as f64, o[1] as f64, o[2] as f64];
        if (0..3).any(|k| p[k] < lo[k] - CARRY_MARGIN || p[k] > hi[k] + CARRY_MARGIN) {
            continue;
        }
        // what stands under a thing near a wall: the ground or a block not selected means it is not fixed to the wall
        if shape.takes_point(p, b.ground_z(p[0], p[1], p[2] + 2.0, 4.0, &skip)) {
            out.points.push(id);
        } else if shape.doubtful(p) {
            out.doubtful.push(id);
        }
    }
    // a ladder's step-off points go with it, wherever they stand
    let ladders: Vec<u64> = out.points.iter().copied().filter(|id| ed.doc.get(*id).is_some_and(|e| e.class().eq_ignore_ascii_case("func_useableladder"))).collect();
    for l in ladders {
        for d in crate::ladder::dismounts(&ed.doc, l) {
            if !out.points.contains(&d) && !hidden.contains(&d) {
                out.points.push(d);
            }
        }
    }
    // brushes: a brush entity is one piece, a world brush is one piece on its own
    let mut units: BTreeMap<(u8, u64), (Vec<u64>, [f64; 3], [f64; 3], bool)> = BTreeMap::new();
    for (id, i) in &b.info {
        if *id < since || i.geo.disp || i.huge() || b.hidden.contains(id) {
            continue;
        }
        let key = match i.owner.entity() {
            Some(e) => (1, e),
            None if far(i.geo.lo, i.geo.hi) => continue,
            None => (0, *id),
        };
        let u = units.entry(key).or_insert((Vec::new(), i.geo.lo, i.geo.hi, false));
        u.0.push(*id);
        for k in 0..3 {
            u.1[k] = u.1[k].min(i.geo.lo[k]);
            u.2[k] = u.2[k].max(i.geo.hi[k]);
        }
        u.3 |= skip.contains(id);
    }
    // a text goes with a selected block whose face it lies on (the wall it is written on, the block it is cut
    // into) and with a text that goes; a selected text alone takes no other text along
    let recipe = |id: u64| b.info.get(&id).and_then(|i| ed.doc.owner_kv(&i.owner)).and_then(|kv| kv.iter().find(|(k, v)| k == crate::textblock::KEY && v != crate::textblock::PLAIN).and_then(|(_, v)| crate::textblock::parse_new(v)));
    let corners = |ids: &[u64]| -> Vec<[f64; 3]> { ids.iter().filter_map(|id| ed.doc.solid(*id)).flat_map(crate::reshape::corners).collect() };
    type Host = ([f64; 3], [f64; 3], Vec<[f64; 3]>);
    let mut hosts: Vec<Host> = s.ids.iter().filter(|id| recipe(**id).is_none()).filter_map(|id| b.info.get(id).map(|i| (i.geo.lo, i.geo.hi, corners(&[*id])))).collect();
    let mut texts = Vec::new();
    for (key, (ids, ulo, uhi, part_selected)) in units {
        if part_selected || far(ulo, uhi) {
            continue;
        }
        if shape.takes_box(ulo, uhi) {
            out.solids.extend(ids);
        } else if key.0 == 1 {
            if let Some(t) = recipe(ids[0]) {
                texts.push((ids, ulo, uhi, t));
            }
        }
    }
    let on = |hosts: &[Host], a: [f64; 3], c: [f64; 3], t: &crate::textblock::Text| {
        let n = t.frame.n;
        let face = n[0] * t.frame.o[0] + n[1] * t.frame.o[1] + n[2] * t.frame.o[2];
        // raised and standing letters lie on the face; the back wall of a cut text is the face less the depth
        let levels = if t.mode == crate::textblock::Mode::Cut { [face, face - t.d.round()] } else { [face, face] };
        hosts.iter().any(|(lo, hi, cs)| {
            let top = cs.iter().map(|p| n[0] * p[0] + n[1] * p[1] + n[2] * p[2]).fold(f64::MIN, f64::max);
            (0..3).all(|k| a[k] <= hi[k] + 1.0 && c[k] >= lo[k] - 1.0) && levels.iter().any(|l| (top - l).abs() < 0.6)
        })
    };
    while let Some(k) = texts.iter().position(|(_, a, c, t)| on(&hosts, *a, *c, t)) {
        let (ids, a, c, _) = texts.swap_remove(k);
        let cs = corners(&ids);
        hosts.push((a, c, cs));
        out.solids.extend(ids);
    }
    // a converted model door carries both halves together when taken along with a building
    for mid in out.points.clone() {
        if let Some(sid) = crate::modeldoor::solid_of_model(&ed.doc, mid) {
            if !skip.contains(&sid) && !out.solids.contains(&sid) {
                out.solids.push(sid);
            }
        }
    }
    for sid in out.solids.clone() {
        if let Some(mid) = crate::modeldoor::model_of_solid(&ed.doc, sid) {
            if !hidden.contains(&mid) && !out.points.contains(&mid) {
                out.points.push(mid);
            }
        }
    }
    out
}

// ------------------------------------------------------------------------------------------ edits

pub(crate) fn src_m3_to_bevy_quat(r: &[[f64; 3]; 3]) -> Quat {
    // bevy = (x, z, -y) of Source
    let b = |i: usize, j: usize| -> f32 {
        let map = [(0usize, 1.0f64), (2, 1.0), (1, -1.0)];
        let (si, sa) = map[i];
        let (sj, sb) = map[j];
        (r[si][sj] * sa * sb) as f32
    };
    let m = Mat3::from_cols(Vec3::new(b(0, 0), b(1, 0), b(2, 0)), Vec3::new(b(0, 1), b(1, 1), b(2, 1)), Vec3::new(b(0, 2), b(1, 2), b(2, 2)));
    Quat::from_mat3(&m).normalize()
}

fn bevy_quat_to_src_m3(q: Quat) -> [[f64; 3]; 3] {
    let m = Mat3::from_quat(q);
    let map = [(0usize, 1.0f64), (2, -1.0), (1, 1.0)];
    let mut r = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            let (bi, sa) = map[i];
            let (bj, sb) = map[j];
            let v = m.col(bj)[bi] as f64 * sa * sb;
            let rv = v.round();
            r[i][j] = if (v - rv).abs() < 1e-4 { rv } else { v };
        }
    }
    r
}

/// The selection moved: new brush texts and carried entity states.
/// The brushes with the other leaf of every double door one of them is in: a pair moves and copies whole.
fn with_pairs(world: &World, ids: impl IntoIterator<Item = u64>) -> Vec<u64> {
    let ed = world.resource::<Editor>();
    let mut out: Vec<u64> = ids.into_iter().collect();
    let leaves: HashSet<u64> = out.iter().filter_map(|id| ed.doc.solid_owner(*id).and_then(|o| o.entity())).filter_map(|e| crate::mechpair::leaves(&ed.doc, e)).flatten().collect();
    if leaves.is_empty() {
        return out;
    }
    let mut more: Vec<u64> = ed.doc.solids().filter(|(i, o)| !out.contains(i) && o.entity().is_some_and(|e| leaves.contains(&e))).map(|(i, _)| i).collect();
    more.sort_unstable();
    out.extend(more);
    out
}

/// Point entities that travel with the brush selection: auto-carried items plus any explicitly selected
/// point entities, deduplicated and restricted to live point entities.
fn selected_and_carried(world: &World) -> Vec<u64> {
    let doc = &world.resource::<Editor>().doc;
    let bs = world.resource::<BrushSel>();
    let mut out: Vec<u64> = bs.carried.iter().copied().filter(|id| doc.is_point(*id)).collect();
    if let Some(sel) = world.get_resource::<Selection>() {
        for id in &sel.ids {
            if doc.is_point(*id) && !out.contains(id) {
                out.push(*id);
            }
        }
    }
    // a model-door controller brush always carries its paired visual model, even when selected alone
    for sid in bs.ids.iter().chain(&bs.carried_solids) {
        if let Some(mid) = crate::modeldoor::model_of_solid(doc, *sid) {
            if !out.contains(&mid) {
                out.push(mid);
            }
        }
    }
    out
}

fn moved_states(world: &World, m: &Rigid) -> (Vec<(u64, Option<String>, SolidOwner)>, Vec<(u64, Option<Ent>)>) {
    let s = world.resource::<BrushSel>();
    let picked = with_pairs(world, s.ids.iter().copied());
    let mut ids: Vec<u64> = picked.iter().copied().chain(s.carried_solids.iter().filter(|id| !picked.contains(id)).copied()).collect();
    ids.extend(plinths_of_sel(world).into_iter().filter(|id| !ids.contains(id)).collect::<Vec<_>>());
    let ents = selected_and_carried(world);
    states_of(world, &ids, &ents, m)
}

/// The brushes a copy of the selection takes, as «Копия рядом» does: the picked ones with their mech pairs,
/// what they carry and the plinths of built walls.
pub(crate) fn copy_set(world: &World) -> Vec<u64> {
    let s = world.resource::<BrushSel>();
    let mut ids = with_pairs(world, s.ids.iter().copied());
    for id in s.carried_solids.iter().copied().chain(plinths_of_sel(world)) {
        if !ids.contains(&id) {
            ids.push(id);
        }
    }
    ids
}

/// Brushes of the plinths the selected built walls and rooms take along, not selected themselves.
fn plinths_of_sel(world: &World) -> Vec<u64> {
    let s = world.resource::<BrushSel>();
    let set: HashSet<u64> = s.ids.iter().copied().collect();
    crate::build::follow::plinths_along(world, &set).into_iter().flat_map(|x| x.1).filter(|id| !set.contains(id)).collect()
}

type DeletePlan = (Vec<(u64, Option<String>, SolidOwner)>, Vec<(u64, Option<Ent>)>);

/// Everything a delete of the selection removes: its blocks, with `things` what goes along with them, and
/// in either case what cannot stay without them: decals lying only on these blocks' faces, a built wall's
/// door leaf. Hidden things are left.
fn delete_plan(world: &mut World, things: bool) -> DeletePlan {
    let (mut ids, mut carried, inner) = {
        let s = world.resource::<BrushSel>();
        if things { (s.ids.clone(), s.carried.clone(), s.carried_solids.clone()) } else { (s.ids.clone(), Vec::new(), Vec::new()) }
    };
    {
        let doc = &world.resource::<Editor>().doc;
        if let Some(sel) = world.get_resource::<Selection>() {
            for id in &sel.ids {
                if doc.is_point(*id) && !carried.contains(id) {
                    carried.push(*id);
                }
            }
        }
    }
    ids.extend(plinths_of_sel(world));
    let solids: Vec<(u64, Option<String>, SolidOwner)> = {
        let ed = world.resource::<Editor>();
        ids.iter().chain(inner.iter().filter(|id| !ids.contains(id))).filter_map(|id| ed.doc.solid_owner(*id).map(|o| (*id, None, o.clone()))).collect()
    };
    {
        let ed = world.resource::<Editor>();
        for (sid, _, _) in &solids {
            if let Some(mid) = crate::modeldoor::model_of_solid(&ed.doc, *sid) {
                if !carried.contains(&mid) {
                    carried.push(mid);
                }
            }
        }
        let hidden = &world.resource::<crate::editor::ViewState>().hidden;
        let gone: HashSet<u64> = solids.iter().filter_map(|(id, _, _)| ed.doc.solid(*id)).flat_map(crate::carry::side_ids).collect();
        for (id, e) in ed.doc.points() {
            if !crate::carry::is_overlay(e) || carried.contains(&id) || hidden.contains(&id) {
                continue;
            }
            let sides = crate::carry::overlay_sides(e);
            if !sides.is_empty() && sides.iter().all(|s| gone.contains(s)) {
                carried.push(id);
            }
        }
    }
    let ents: Vec<(u64, Option<Ent>)> = carried.iter().map(|id| (*id, None)).collect();
    let (solids, ents, _, _) = crate::build::follow::follow(world, None, solids, ents);
    (solids, ents)
}

/// How many separate things a list of brushes is: a brush entity counts once, a plain block each.
fn things_of(ed: &Editor, solids: &[u64]) -> usize {
    let mut seen = HashSet::new();
    solids.iter().filter(|id| ed.doc.solid_owner(**id).map_or(true, |o| o.entity().is_none_or(|e| seen.insert(e)))).count()
}

/// Old side id → new one, for brushes written again under new ids: the sides keep their order.
fn side_map(ed: &Editor, pairs: &[(u64, &str)]) -> HashMap<u64, u64> {
    let mut out = HashMap::new();
    for (old, new) in pairs {
        let Some(t) = ed.doc.solid(*old) else { continue };
        out.extend(crate::carry::side_ids(t).into_iter().zip(crate::carry::side_ids(new)));
    }
    out
}

/// Brushes `ids` and things `carried` (the hidden ones stay) as the motion `m` leaves them.
fn states_of(world: &World, ids: &[u64], carried: &[u64], m: &Rigid) -> (Vec<(u64, Option<String>, SolidOwner)>, Vec<(u64, Option<Ent>)>) {
    let ed = world.resource::<Editor>();
    use rayon::prelude::*;
    let solids: Vec<(u64, Option<String>, SolidOwner)> = ids
        .par_iter()
        .filter_map(|id| {
            let (Some(t), Some(o)) = (ed.doc.solid(*id), ed.doc.solid_owner(*id)) else { return None };
            (!brushedit::has_disp(t)).then(|| (*id, Some(brushedit::transform(t, m)), o.clone()))
        })
        .collect();
    let q = src_m3_to_bevy_quat(&m.r);
    let mut ents = Vec::new();
    let hidden = &world.resource::<crate::editor::ViewState>().hidden;
    let mirror = crate::arrange::mirror_axis(&m.r);
    for id in carried.iter().filter(|id| !hidden.contains(id)) {
        let Some(e) = ed.doc.get(*id) else { continue };
        let mut e = e.clone();
        if crate::carry::is_overlay(&e) {
            crate::carry::move_overlay(&mut e, m);
            ents.push((*id, Some(e)));
            continue;
        }
        // no turn makes a mirror image: the place and the facing are mirrored by hand
        if let Some(k) = mirror {
            crate::arrange::mirror_ent(&mut e, m, k);
            ents.push((*id, Some(e)));
            continue;
        }
        // a ladder's climb runs between its own two points, turned with it
        if e.class().eq_ignore_ascii_case("func_useableladder") {
            for k in ["point0", "point1"] {
                if let Some(v) = e.vec3(k) {
                    let q = m.point([v[0] as f64, v[1] as f64, v[2] as f64]);
                    e.set(k, q.iter().map(|x| brushedit::fmt(*x, 2)).collect::<Vec<_>>().join(" "));
                }
            }
        }
        let mut tf = editor::ent_transform(&e);
        let p = to_source(tf.translation);
        let np = m.point([p[0] as f64, p[1] as f64, p[2] as f64]);
        tf.translation = Vec3::from_array(to_bevy32([np[0] as f32, np[1] as f32, np[2] as f32]));
        tf.rotation = q * tf.rotation;
        editor::set_transform(&mut e, &tf);
        ents.push((*id, Some(e)));
    }
    // ropes on what moves: a rope with both ends on it goes whole, one end of another rope goes with its thing
    let things: HashSet<u64> = solids.iter().filter_map(|s| s.2.entity()).chain(carried.iter().copied()).collect();
    let (whole, ends) = crate::rope::going_with(&ed.doc, &things);
    for id in whole.into_iter().chain(ends) {
        if !carried.contains(&id) && !ents.iter().any(|e| e.0 == id) {
            if let Some(e) = crate::rope::moved(&ed.doc, id, &|p| m.point(p)) {
                ents.push((id, Some(e)));
            }
        }
    }
    (solids, ents)
}

/// Where the selected blocks turn: the middle of their bottom on the move step (whole units with snapping
/// off), so a quarter turn leaves whole-unit corners on whole units. A selection still standing where the
/// last turn put it turns about that turn's pivot again.
pub fn turn_pivot(world: &World) -> Option<[f64; 3]> {
    let s = world.get_resource::<BrushSel>()?;
    let b = world.get_resource::<Brushes>()?;
    let (lo, hi) = b.bounds(&s.ids)?;
    if let Some((ids, l, h, p)) = &s.turned {
        if *ids == s.ids && *l == lo && *h == hi {
            return Some(*p);
        }
    }
    let v = world.resource::<ViewState>();
    let step = if v.snap { v.block_grid() as f64 } else { 1.0 };
    let r = |x: f64| (x / step).round() * step;
    Some([r((lo[0] + hi[0]) / 2.0), r((lo[1] + hi[1]) / 2.0), lo[2].round()])
}

/// The turning point chosen by hand for the selection as it is, or none for the middle.
pub fn set_turn_pivot(world: &mut World, pivot: Option<[f64; 3]>) {
    match pivot {
        Some(p) => remember_turn(world, p),
        None => world.resource_mut::<BrushSel>().turned = None,
    }
}

fn remember_turn(world: &mut World, pivot: [f64; 3]) {
    let ids = world.resource::<BrushSel>().ids.clone();
    let bx = world.resource::<Brushes>().bounds(&ids);
    world.resource_mut::<BrushSel>().turned = bx.map(|(lo, hi)| (ids, lo, hi, pivot));
}

/// A move made for given blocks (a number typed on their card, written late) runs only while they are the ones
/// selected: what goes with them is the selection's.
fn still_selected(world: &World, r: &BrushReq) -> Result<(), String> {
    match &r.ids {
        Some(ids) if ids.iter().copied().collect::<BTreeSet<u64>>() != world.resource::<BrushSel>().ids => Err("the blocks are no longer selected".into()),
        _ => Ok(()),
    }
}

fn commit(world: &mut World, label: &str, m: &Rigid) -> ActionResult {
    let before = world.resource::<BrushSel>().ids.clone();
    let ids = with_pairs(world, before.iter().copied());
    let v = commit_moves(world, label, vec![(ids, *m)], true)?;
    crate::repeat::moved_brushes(&before, &world.resource::<BrushSel>().ids, m);
    Ok(v)
}

/// Each group of brushes moved by its own motion, all in one step. Things carried along all go with the one
/// group when carry_all, else with the group whose box holds them; groups that stay are not given, so a
/// thing held by none of these stays too.
pub(crate) fn commit_moves(world: &mut World, label: &str, moves: Vec<(Vec<u64>, Rigid)>, carry_all: bool) -> ActionResult {
    if moves.iter().all(|g| g.0.is_empty()) {
        return Err("no brushes selected".into());
    }
    let mut carried = if carry_all { selected_and_carried(world) } else { world.resource::<BrushSel>().carried.clone() };
    let mut moves = moves;
    // a built wall or room taken whole takes the plinth it stands on
    {
        let mut taken: HashSet<u64> = moves.iter().flat_map(|g| g.0.iter().copied()).collect();
        for g in moves.iter_mut() {
            let set: HashSet<u64> = g.0.iter().copied().collect();
            for (_, ids) in crate::build::follow::plinths_along(world, &set) {
                for id in ids {
                    if taken.insert(id) {
                        g.0.push(id);
                    }
                }
            }
        }
    }
    {
        let s = world.resource::<BrushSel>();
        let b = world.resource::<Brushes>();
        let taken: HashSet<u64> = moves.iter().flat_map(|g| g.0.iter().copied()).collect();
        let boxes: Vec<Option<([f64; 3], [f64; 3])>> = moves.iter().map(|g| b.bounds(&g.0.iter().copied().collect())).collect();
        // a brush entity goes whole with the group its middle is over
        let mut by_unit: BTreeMap<u64, Vec<u64>> = BTreeMap::new();
        for id in s.carried_solids.iter().filter(|id| !taken.contains(id) && b.info.contains_key(id)) {
            let key = b.info[id].owner.entity().unwrap_or(*id);
            by_unit.entry(key).or_default().push(*id);
        }
        for (_, ids) in by_unit {
            let g = if carry_all && moves.len() == 1 {
                Some(0)
            } else {
                let Some((lo, hi)) = b.bounds(&ids.iter().copied().collect()) else { continue };
                let c = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0];
                boxes.iter().position(|bx| bx.is_some_and(|(a, z)| (0..2).all(|k| a[k] - 1.0 <= c[k] && c[k] <= z[k] + 1.0)))
            };
            if let Some(g) = g {
                moves[g].0.extend(ids);
            }
        }
    }
    let mut carrier: Vec<Option<usize>> = if carry_all && moves.len() == 1 {
        vec![Some(0); carried.len()]
    } else {
        let b = world.resource::<Brushes>();
        let ed = world.resource::<Editor>();
        let boxes: Vec<Option<([f64; 3], [f64; 3])>> = moves.iter().map(|g| b.bounds(&g.0.iter().copied().collect())).collect();
        carried
            .iter()
            .map(|id| {
                // over the group's footprint; of several, the nearest in height (a lamp on a block, in it)
                let o = ed.doc.get(*id)?.vec3("origin")?.map(|c| c as f64);
                let off = |lo: [f64; 3], hi: [f64; 3]| (lo[2] - o[2]).max(o[2] - hi[2]).max(0.0);
                boxes
                    .iter()
                    .enumerate()
                    .filter_map(|(g, bx)| bx.filter(|(lo, hi)| (0..2).all(|k| lo[k] - 1.0 <= o[k] && o[k] <= hi[k] + 1.0)).map(|(lo, hi)| (g, off(lo, hi))))
                    .min_by(|a, b| a.1.total_cmp(&b.1))
                    .map(|(g, _)| g)
            })
            .collect()
    };
    {
        let doc = &world.resource::<Editor>().doc;
        for (g, (ids, _)) in moves.iter().enumerate() {
            for sid in ids {
                if let Some(mid) = crate::modeldoor::model_of_solid(doc, *sid) {
                    if let Some(pos) = carried.iter().position(|id| *id == mid) {
                        carrier[pos] = Some(g);
                    } else {
                        carried.push(mid);
                        carrier.push(Some(g));
                    }
                }
            }
        }
    }
    let (mut solids, mut ents, mut remap, mut mechs, mut released) = (Vec::new(), Vec::new(), HashMap::new(), Vec::new(), 0);
    for (g, (ids, m)) in moves.iter().enumerate() {
        let mine: Vec<u64> = carried.iter().zip(&carrier).filter(|(_, c)| **c == Some(g)).map(|(id, _)| *id).collect();
        let (s, e) = {
            let _s = info_span!("brushes_moved_states").entered();
            states_of(world, ids, &mine, m)
        };
        // a free turn writes planes through rounded corners: a sliver could lose a face, and such a brush
        // must never reach the file
        if brushedit::free_turn(m) {
            let ed = world.resource::<Editor>();
            for (id, t, o) in &s {
                if crate::modeldoor::is_controller_solid(&ed.doc, *id, o) {
                    continue;
                }
                if let (Some(new), Some(old)) = (t.as_deref(), ed.doc.solid(*id)) {
                    if brushedit::face_count(new) < brushedit::face_count(old) {
                        return Err("Так не повернуть: у блока пропала бы грань — он слишком тонкий для такого угла. Поверните на угол, кратный 90°, или сделайте блок толще".into());
                    }
                }
            }
        }
        mechs.push((crate::mech::owners_moving(world, &s.iter().map(|s| s.0).collect()), *m));
        // built parts take their recipe along, or become plain brushes
        let (s, e, r, gave_up) = crate::build::follow::follow(world, Some(m), s, e);
        solids.extend(s);
        ents.extend(e);
        remap.extend(r);
        released += gave_up;
    }
    if !remap.is_empty() {
        let ed = world.resource::<Editor>();
        let texts: HashMap<u64, &str> = solids.iter().filter_map(|(id, t, _)| t.as_deref().map(|t| (*id, t))).collect();
        let pairs: Vec<(u64, &str)> = remap.iter().filter_map(|(old, new)| texts.get(new).map(|t| (*old, *t))).collect();
        let map = side_map(ed, &pairs);
        let mut touched: Vec<(u64, Option<Ent>)> = Vec::new();
        for (id, e) in ed.doc.points().filter(|(_, e)| crate::carry::is_overlay(e)) {
            let cur = ents.iter().find(|(i, _)| *i == id).and_then(|(_, x)| x.clone()).unwrap_or_else(|| e.clone());
            let sides = crate::carry::overlay_sides(&cur);
            if sides.iter().any(|s| map.contains_key(s)) {
                let mut n = cur.clone();
                n.set("sides", sides.iter().map(|s| map.get(s).unwrap_or(s).to_string()).collect::<Vec<_>>().join(" "));
                touched.push((id, Some(n)));
            }
        }
        for (id, e) in touched {
            ents.retain(|(i, _)| *i != id);
            ents.push((id, e));
        }
    }
    let n = solids.iter().filter(|s| s.1.is_some()).count();
    let count = |it: &mut dyn Iterator<Item = (usize, usize)>| it.fold((0, 0), |a, b| (a.0 + b.0, a.1 + b.1));
    let ints_before = {
        let ed = world.resource::<Editor>();
        count(&mut solids.iter().filter_map(|(id, _, _)| ed.doc.solid(*id)).map(brushedit::integer_coords))
    };
    let ints = count(&mut solids.iter().filter_map(|(_, t, _)| t.as_deref()).map(brushedit::integer_coords));
    let ids: Vec<u64> = solids.iter().filter(|x| x.1.is_some()).map(|x| x.0).collect();
    // the selection follows brushes a built part wrote again under new ids; set before the apply, which drops
    // ids that are gone from the selection
    let keep = {
        let s = world.resource::<BrushSel>();
        (s.ids.clone(), s.carried_solids.clone())
    };
    if !remap.is_empty() {
        let mut s = world.resource_mut::<BrushSel>();
        let fixed = s.carried_key.as_ref().is_some_and(|k| k.0.iter().copied().eq(s.ids.iter().copied()));
        s.ids = s.ids.iter().map(|id| remap.get(id).copied().unwrap_or(*id)).collect();
        s.carried_solids = s.carried_solids.iter().map(|id| remap.get(id).copied().unwrap_or(*id)).collect();
        if fixed {
            s.carried_key = Some((s.ids.iter().copied().collect(), s.take_along));
        }
    }
    {
        let _s = info_span!("brushes_apply_mixed").entered();
        if let Err(e) = editor::apply_mixed(world, label, ents.clone(), solids) {
            let mut s = world.resource_mut::<BrushSel>();
            (s.ids, s.carried_solids) = keep;
            return Err(e);
        }
    }
    // what was made by this move (renumbered built parts) is the selection's own, not something new to take
    {
        let mark = world.resource::<Editor>().doc.peek_id();
        let mut s = world.resource_mut::<BrushSel>();
        s.carried_mark = s.carried_mark.max(mark);
    }
    let (mut heads, mut tilted) = (Vec::new(), false);
    for (list, m) in mechs {
        let (h, t) = crate::mech::moved_heads(world, list, &m);
        heads.extend(h);
        tilted |= t;
    }
    editor::join_heads(world, heads)?;
    {
        let mut b = world.resource_mut::<Brushes>();
        let set: HashSet<u64> = ids.iter().copied().collect();
        b.moved.retain(|g| !g.iter().any(|id| set.contains(id)));
        b.moved.push(ids.clone());
        b.rev += 1;
    }
    let h = {
        let b = world.resource::<Brushes>();
        b.height(&ids.iter().copied().collect())
    };
    let mut v = json!({"brushes": n, "whole_coords_before": [ints_before.0, ints_before.1], "whole_coords": [ints.0, ints.1], "carried": ents.len(), "height": h.map(|h| json!({"min": h.min, "max": h.max, "text": h.text()}))});
    if tilted {
        v["notice"] = json!(crate::mech::TILT_NOTICE);
    }
    if released > 0 {
        let sel = world.resource::<BrushSel>().ids.clone();
        world.resource_mut::<BrushSel>().released = Some((sel, released));
        // only a part taken whole keeps its recipe through a move, a turn or a mirror
        v["notice"] = json!(crate::cmds::fill(&format!("Постройка стала простыми блоками ({released}): взята не целиком. Чтобы она осталась постройкой, выберите её всю: {{mouse:double}} по ней. {} вернёт её", crate::cmds::kt(crate::cmds::Cmd::Undo))));
        v["released"] = json!(released);
    }
    Ok(v)
}

/// A selection made any other way than `select` (an undo or redo, a paste, a tool that sets it directly) takes a
/// road or river whole too: a part of one has no points of its own to be changed by.
fn whole_roads(mut sel: ResMut<BrushSel>, ed: Option<Res<Editor>>) {
    let Some(ed) = ed else { return };
    if !sel.is_changed() || sel.ids.is_empty() {
        return;
    }
    let more: Vec<u64> = crate::shape::wholes(&ed, &sel.ids).into_iter().flat_map(|(_, own)| own).filter(|i| !sel.ids.contains(i)).collect();
    if !more.is_empty() {
        sel.ids.extend(more);
    }
}

pub(crate) fn select(world: &mut World, ids: Vec<u64>, add: bool, seed: Option<u64>, reach: Option<usize>) {
    if !add && !ids.is_empty() {
        world.resource_mut::<Selection>().ids.clear();
    }
    let mut s = world.resource_mut::<BrushSel>();
    if !add {
        s.ids.clear();
        s.name = None;
        s.cutter = None;
    }
    s.ids.extend(ids);
    // a piece of a road or river brings the rest of it: Delete or a move then acts on what is highlighted
    let picked = s.ids.clone();
    drop(s);
    let more: Vec<u64> = crate::shape::wholes(world.resource::<Editor>(), &picked).into_iter().flat_map(|(_, own)| own).collect();
    let mut s = world.resource_mut::<BrushSel>();
    s.ids.extend(more);
    s.seed = seed;
    s.reach = reach;
    s.split_next = false;
    s.ask_delete = None;
    // picked anew: what goes along is judged anew, where the house stands now
    s.carried_key = None;
    world.resource_mut::<Brushes>().rev += 1;
}

/// Removes `ids` (and whole roads/rivers they belong to) from `BrushSel` without touching `Selection`.
pub(crate) fn deselect(world: &mut World, ids: &[u64]) {
    if ids.is_empty() {
        return;
    }
    let mut gone: HashSet<u64> = ids.iter().copied().collect();
    let caught: BTreeSet<u64> = gone.iter().copied().collect();
    gone.extend(crate::shape::wholes(world.resource::<Editor>(), &caught).into_iter().flat_map(|(_, own)| own));
    let mut s = world.resource_mut::<BrushSel>();
    let before = s.ids.len();
    s.ids.retain(|id| !gone.contains(id));
    if s.ids.len() != before {
        if s.ids.is_empty() {
            s.seed = None;
            s.reach = None;
            s.name = None;
            s.cutter = None;
        }
        s.carried_key = None;
        s.ask_delete = None;
        world.resource_mut::<Brushes>().rev += 1;
    }
}

/// The blocks a click takes: all pieces of a block cut by «Вырезать форму» (one entity with `rh_cut`), else
/// the block alone.
fn cut_group(world: &World, id: u64) -> Vec<u64> {
    let ed = world.resource::<Editor>();
    let Some(o) = ed.doc.solid_owner(id) else { return vec![id] };
    let Some(e) = o.entity() else { return vec![id] };
    // a leaf of a double door is taken with the other leaf: the pair is one thing
    if let Some(p) = crate::mechpair::leaves(&ed.doc, e) {
        let mut v: Vec<u64> = ed.doc.solids().filter(|(_, x)| x.entity().is_some_and(|x| p.contains(&x))).map(|(i, _)| i).collect();
        v.sort_unstable();
        return v;
    }
    if !ed.doc.owner_kv(o).is_some_and(|kv| kv.iter().any(|(k, _)| k == "rh_cut")) {
        return vec![id];
    }
    let mut v: Vec<u64> = ed.doc.solids().filter(|(_, x)| x.entity() == Some(e)).map(|(i, _)| i).collect();
    v.sort_unstable();
    v
}

/// A brush that a stale record's missing brush most likely became: same sides and materials, nearest.
fn candidate(b: &Brushes, m: &Miss, taken: &HashSet<u64>) -> Option<u64> {
    if m.sides == 0 {
        return None;
    }
    let mut mats = m.mats.clone();
    mats.sort();
    b.info
        .iter()
        .filter(|(id, i)| !taken.contains(id) && !i.geo.disp && i.key.sides == m.sides && i.key.mats == mats)
        .map(|(id, i)| (*id, (0..3).map(|k| (i.key.center[k] - m.center[k]).powi(2)).sum::<f64>().sqrt()))
        .filter(|(_, d)| *d <= 128.0)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(id, _)| id)
}

fn solid_from_sides(sides: &Value, sid: u64, side_ids: &[u64], nl: &str) -> Option<String> {
    let arr = sides.get("sides")?.as_array()?;
    let mut t = format!("\tsolid{nl}\t{{{nl}\t\t\"id\" \"{sid}\"{nl}");
    for (side, i) in arr.iter().zip(side_ids) {
        t.push_str(&format!("\t\tside{nl}\t\t{{{nl}\t\t\t\"id\" \"{i}\"{nl}"));
        for (k, v) in side.as_object()? {
            // a side's terrain comes as a block record
            if v.is_object() {
                crate::disp_stale::render(k, v, 3, nl, &mut t)?;
            } else {
                t.push_str(&format!("\t\t\t\"{k}\" \"{}\"{nl}", v.as_str()?));
            }
        }
        t.push_str(&format!("\t\t}}{nl}"));
    }
    t.push_str(&format!("\t}}{nl}"));
    Some(t)
}

pub fn op(world: &mut World, r: BrushReq) -> ActionResult {
    if !world.contains_resource::<Brushes>() {
        return Err("the map is not loaded".into());
    }
    match r.op.as_str() {
        "select" => {
            let id = match (r.brush, r.ray, r.at) {
                (Some(id), _, _) => Some(id),
                (_, Some(v), _) => world.resource::<Brushes>().pick_ray([v[0] as f64, v[1] as f64, v[2] as f64], [v[3] as f64, v[4] as f64, v[5] as f64]).map(|h| h.0),
                (_, _, Some(p)) => {
                    let b = world.resource::<Brushes>();
                    b.info
                        .iter()
                        .filter(|(id, i)| b.pickable(**id) && src_box_dist(i.geo.lo, i.geo.hi, p) < 1e-6)
                        .min_by(|x, y| {
                            let v = |i: &Info| (0..3).map(|k| i.geo.hi[k] - i.geo.lo[k]).product::<f64>();
                            v(x.1).total_cmp(&v(y.1))
                        })
                        .map(|(id, _)| *id)
                }
                _ => None,
            };
            if let Some(ids) = r.ids {
                let expanded = if r.exact {
                    ids
                } else {
                    let mut v = world.get_resource::<crate::tools::Groups>().map_or_else(|| ids.clone(), |g| g.expand(&ids));
                    let doc = &world.resource::<Editor>().doc;
                    for id in v.clone() {
                        if let Some(mid) = crate::modeldoor::model_of_solid(doc, id) {
                            if !v.contains(&mid) {
                                v.push(mid);
                            }
                        }
                    }
                    v
                };
                let (pts, sols) = crate::tools::split_members(&world.resource::<Editor>().doc, &expanded);
                if r.remove {
                    deselect(world, &sols);
                    if !pts.is_empty() {
                        let mut sel = world.resource_mut::<Selection>();
                        for id in &pts {
                            sel.ids.remove(id);
                        }
                    }
                    return info(world);
                }
                if !r.toggle {
                    crate::modes::follow(world, &pts, &sols);
                }
                if r.toggle {
                    let all_on = sols.iter().all(|id| world.resource::<BrushSel>().ids.contains(id))
                        && pts.iter().all(|id| world.resource::<Selection>().ids.contains(id));
                    if all_on {
                        deselect(world, &sols);
                        let mut sel = world.resource_mut::<Selection>();
                        for id in &pts {
                            sel.ids.remove(id);
                        }
                    } else {
                        select(world, sols, true, None, None);
                        world.resource_mut::<Selection>().ids.extend(pts);
                    }
                } else {
                    select(world, sols, r.add, None, None);
                    if !pts.is_empty() {
                        world.resource_mut::<Selection>().ids.extend(pts);
                    }
                }
                return info(world);
            }
            let Some(id) = id else { return Err("no brush there".into()) };
            match world.resource::<Brushes>().info.get(&id) {
                None => return Err(format!("{id}: no such brush")),
                Some(i) if i.geo.disp => return Err(format!("{id}: not an editable brush (displacements are read-only)")),
                Some(_) => {}
            }
            if !r.remove && !r.toggle {
                crate::modes::follow(world, &[], &[id]);
            }
            let (base_ids, reach) = if r.structure {
                let mut reach = r.reach.unwrap_or(REACH_DEFAULT).min(REACH.len() - 1);
                let mut ids = world.resource_mut::<Brushes>().structure(id, REACH[reach], &HashSet::new());
                // a built part (a roof cut round its openings, a room's floor) is one thing however many pieces it has
                let things = |world: &World, ids: &[u64]| {
                    let ed = world.resource::<Editor>();
                    ids.iter()
                        .map(|b| match ed.doc.solid_owner(*b) {
                            Some(o) if ed.doc.owner_kv(o).is_some_and(|kv| kv.iter().any(|(k, _)| k == crate::build::parts::KEY)) => o.entity().map_or((false, *b), |e| (true, e)),
                            _ => (false, *b),
                        })
                        .collect::<HashSet<_>>()
                        .len()
                };
                while r.reach.is_none() && things(world, &ids) > FIRST_PICK_MAX && reach > 1 {
                    reach -= 1;
                    ids = world.resource_mut::<Brushes>().structure(id, REACH[reach], &HashSet::new());
                }
                // a work mode takes only its own kind out of the touching blocks: a door beside a wall stays out
                ids.retain(|b| crate::modes::brush_ok(world, *b));
                (ids, Some(reach))
            } else {
                (cut_group(world, id), None)
            };
            let expanded = if r.exact {
                base_ids
            } else {
                let mut v = world.get_resource::<crate::tools::Groups>().map_or_else(|| base_ids.clone(), |g| g.expand(&base_ids));
                let doc = &world.resource::<Editor>().doc;
                for id in v.clone() {
                    if let Some(mid) = crate::modeldoor::model_of_solid(doc, id) {
                        if !v.contains(&mid) {
                            v.push(mid);
                        }
                    }
                }
                v
            };
            let (pts, sols) = crate::tools::split_members(&world.resource::<Editor>().doc, &expanded);
            if r.remove {
                deselect(world, &sols);
                let mut sel = world.resource_mut::<Selection>();
                for p in &pts {
                    sel.ids.remove(p);
                }
            } else if r.toggle {
                let all_on = !sols.is_empty()
                    && sols.iter().all(|s| world.resource::<BrushSel>().ids.contains(s))
                    && pts.iter().all(|p| world.resource::<Selection>().ids.contains(p));
                if all_on {
                    deselect(world, &sols);
                    let mut sel = world.resource_mut::<Selection>();
                    for p in &pts {
                        sel.ids.remove(p);
                    }
                } else {
                    select(world, sols, true, Some(id), reach);
                    world.resource_mut::<Selection>().ids.extend(pts);
                    if !r.structure {
                        world.resource_mut::<BrushSel>().cutter = Some(id);
                    }
                }
            } else {
                select(world, sols, r.add, Some(id), reach);
                if !pts.is_empty() {
                    world.resource_mut::<Selection>().ids.extend(pts);
                }
                if !r.structure {
                    world.resource_mut::<BrushSel>().cutter = Some(id);
                }
            }
            info(world)
        }
        "shape_cut" => {
            let id = r.brush.or_else(|| world.resource::<BrushSel>().ids.iter().next().copied()).ok_or("shape_cut: give brush")?;
            if let Some(w) = crate::shape::by_points(world.resource::<Editor>(), [id]) {
                return Err(w.into());
            }
            let (Some(n), Some(pts)) = (r.normal, r.from.clone()) else { return Err("shape_cut: give brush, normal (the face's outward normal) and from (the outline's corners on that face)".into()) };
            let outcome = crate::shapecut::Outcome::from_code(r.shape.as_deref().unwrap_or("hole")).ok_or("shape_cut: shape is hole or keep")?;
            let (text, owner, new_owner) = {
                let mut ed = world.resource_mut::<Editor>();
                let (Some(t), Some(o)) = (ed.doc.solid(id).map(|t| t.to_string()), ed.doc.solid_owner(id).cloned()) else { return Err(format!("{id}: no such brush")) };
                let kv = ed.doc.owner_kv(&o);
                let has = |k: &str| kv.as_ref().is_some_and(|kv| kv.iter().any(|(kk, _)| kk == k));
                let detail = kv.as_ref().is_some_and(|kv| kv.iter().any(|(k, v)| k == "classname" && v.eq_ignore_ascii_case("func_detail")));
                let alone = o.entity().is_some_and(|e| ed.doc.solids().filter(|(_, x)| x.entity() == Some(e)).count() == 1);
                // the pieces of a lone detail block become one entity of their own, which a click takes whole;
                // a world brush stays world (it may seal the map), any other entity keeps its pieces
                let new_owner = if detail && alone && !has(crate::build::parts::KEY) && !has("rh_cut") {
                    let mut kv: Vec<(String, String)> = kv.clone().unwrap_or_default().into_iter().filter(|(k, _)| k != "id").collect();
                    kv.push(("rh_cut".into(), "1".into()));
                    let conn = ed.doc.owner_conn(&o);
                    SolidOwner::New { id: ed.doc.alloc_id(), kv, conn }
                } else {
                    o.clone()
                };
                (t, o, new_owner)
            };
            let (pl, _) = crate::shapecut::face_of(&text, n).ok_or("Выберите грань обычного блока (не рельефа)")?;
            let outline = crate::shapecut::drawn(&pts.iter().map(|p| pl.uv(*p)).collect::<Vec<_>>())?;
            let mut temp = 1_000_000_000u64;
            let mut fresh = || {
                temp += 1;
                temp
            };
            // dist: «Отверстие» to that depth (0 or none: right through)
            let cut = match r.dist.filter(|d| *d > 0.0) {
                Some(depth) if outcome == crate::shapecut::Outcome::Hole => crate::shapecut::cut_to_depth(&text, pl.n, &outline, depth, &mut fresh)?,
                _ => crate::shapecut::cut(&text, pl.n, &outline, outcome, &mut fresh)?,
            };
            let (changes, made) = {
                let mut ed = world.resource_mut::<Editor>();
                let mut changes: Vec<SolidChange> = vec![(id, None, owner)];
                let mut made = Vec::new();
                for t in &cut.pieces {
                    let nid = ed.doc.alloc_id();
                    changes.push((nid, Some(crate::reshape::with_new_ids(t, nid, || ed.doc.alloc_id())), new_owner.clone()));
                    made.push(nid);
                }
                (changes, made)
            };
            let label = match (outcome, r.dist) {
                (crate::shapecut::Outcome::Hole, Some(_)) => "Отверстие",
                (crate::shapecut::Outcome::Hole, None) => "Вырезать дыру",
                _ => "Оставить только форму",
            };
            let (made, parts) = apply_hand_edit(world, label, changes, &made)?;
            select(world, made.clone(), false, made.first().copied(), None);
            let mut v = info(world)?;
            v["pieces"] = json!(made);
            Ok(with_release(v, parts))
        }
        "cutter_swap" => {
            // the next selected brush becomes the one cut out
            let next = {
                let s = world.resource::<BrushSel>();
                let cur = s.cutter(world.resource::<Brushes>());
                let ids: Vec<u64> = s.ids.iter().copied().collect();
                r.brush.filter(|b| s.ids.contains(b)).or_else(|| cur.and_then(|c| ids.iter().position(|i| *i == c)).map(|k| ids[(k + 1) % ids.len()]))
            };
            let Some(next) = next else { return Err("Вычесть: выберите два блока".into()) };
            world.resource_mut::<BrushSel>().cutter = Some(next);
            world.resource_mut::<Brushes>().rev += 1;
            info(world)
        }
        "clear" => {
            select(world, vec![], false, None, None);
            info(world)
        }
        "grow" | "shrink" => {
            let (seed, reach) = {
                let s = world.resource::<BrushSel>();
                (s.seed, s.reach.unwrap_or(0))
            };
            let Some(seed) = seed else { return Err("select a brush first".into()) };
            let reach = if r.op == "grow" { (reach + 1).min(REACH.len() - 1) } else { reach.saturating_sub(1) };
            let ids = world.resource_mut::<Brushes>().structure(seed, REACH[reach], &HashSet::new());
            select(world, ids, false, Some(seed), Some(reach));
            info(world)
        }
        "split_mode" => {
            world.resource_mut::<BrushSel>().split_next = r.on.unwrap_or(true);
            world.resource_mut::<Brushes>().rev += 1;
            info(world)
        }
        "split" => {
            // the structure loses the clicked brush and everything that only hangs on through it
            let Some(cut) = r.brush else { return Err("brush: the brush to split at".into()) };
            let (ids, seed) = {
                let s = world.resource::<BrushSel>();
                (s.ids.clone(), s.seed)
            };
            if !ids.contains(&cut) {
                return Err(format!("{cut} is not in the selection"));
            }
            let mut b = world.resource_mut::<Brushes>();
            let adj = b.adjacency().clone();
            let start = seed.filter(|s| *s != cut).or_else(|| ids.iter().copied().find(|i| *i != cut));
            let Some(start) = start else { return Err("nothing left after the split".into()) };
            let mut keep = BTreeSet::from([start]);
            let mut todo = vec![start];
            while let Some(a) = todo.pop() {
                for n in adj.get(&a).into_iter().flatten() {
                    if *n != cut && ids.contains(n) && keep.insert(*n) {
                        todo.push(*n);
                    }
                }
            }
            b.rev += 1;
            drop(b);
            let n_out = ids.len() - keep.len();
            let reach = world.resource::<BrushSel>().reach;
            select(world, keep.into_iter().collect(), false, Some(start), reach);
            let mut v = info(world)?;
            v["split_off"] = json!(n_out);
            Ok(v)
        }
        "take_along" => {
            let on = r.on.unwrap_or(true);
            world.resource_mut::<BrushSel>().take_along = on;
            world.resource_mut::<crate::settings::Settings>().take_along = on;
            world.resource_mut::<Brushes>().rev += 1;
            info(world)
        }
        "name" => {
            let Some(name) = r.name.filter(|n| !n.trim().is_empty()) else { return Err("name".into()) };
            let hashes: Vec<String> = {
                let b = world.resource::<Brushes>();
                world.resource::<BrushSel>().ids.iter().filter_map(|id| b.info.get(id)).map(|i| i.key.hash.clone()).collect()
            };
            if hashes.is_empty() {
                return Err("no brushes selected".into());
            }
            let mut cat = world.get_resource_mut::<crate::catalog::Catalog>().ok_or("no catalogue")?;
            cat.structures.insert(name.trim().to_string(), hashes);
            cat.save_prefs();
            world.resource_mut::<BrushSel>().name = Some(name.trim().to_string());
            world.resource_mut::<Brushes>().rev += 1;
            info(world)
        }
        "select_named" => {
            let Some(name) = r.name else { return Err("name".into()) };
            let list = world.get_resource::<crate::catalog::Catalog>().and_then(|c| c.structures.get(&name).cloned()).ok_or_else(|| format!("no structure named {name}"))?;
            let set: HashSet<&str> = list.iter().map(|s| s.as_str()).collect();
            let ids: Vec<u64> = world.resource::<Brushes>().info.iter().filter(|(_, i)| set.contains(i.key.hash.as_str())).map(|(id, _)| *id).collect();
            let found = ids.len();
            let seed = ids.first().copied();
            crate::modes::follow(world, &[], &ids);
            select(world, ids, false, seed, None);
            world.resource_mut::<BrushSel>().name = Some(name);
            let mut v = info(world)?;
            v["found"] = json!(found);
            v["total"] = json!(list.len());
            Ok(v)
        }
        "forget_name" => {
            let Some(name) = r.name else { return Err("name".into()) };
            if let Some(mut cat) = world.get_resource_mut::<crate::catalog::Catalog>() {
                cat.structures.remove(&name);
                cat.save_prefs();
            }
            world.resource_mut::<Brushes>().rev += 1;
            info(world)
        }
        "move" => {
            still_selected(world, &r)?;
            let d = r.delta.ok_or("delta")?;
            let mut m = Rigid::translate(d);
            m.lock = r.lock.unwrap_or(true);
            commit(world, "Сдвинуть блоки", &m)
        }
        "rotate" => {
            still_selected(world, &r)?;
            let deg = r.deg.ok_or("deg")?;
            let pivot = r.pivot.or_else(|| turn_pivot(world)).ok_or("no brushes selected")?;
            let mut m = Rigid::rot_z(deg, pivot);
            m.lock = r.lock.unwrap_or(true);
            let v = commit(world, "Повернуть блоки", &m)?;
            remember_turn(world, pivot);
            Ok(v)
        }
        "transform" => {
            let m = Rigid { r: r.r.ok_or("r")?, t: r.t.unwrap_or([0.0; 3]), lock: r.lock.unwrap_or(true) };
            let turn = m.r != Rigid::translate([0.0; 3]).r;
            let v = commit(world, if turn { "Повернуть блоки" } else { "Переместить блоки" }, &m)?;
            if let Some(p) = r.pivot.filter(|_| turn) {
                remember_turn(world, p);
            }
            Ok(v)
        }
        "turn_step" => {
            let deg = r.deg.filter(|d| *d >= 1.0 && *d <= 90.0).ok_or("turn_step: deg 1..90")?;
            world.resource_mut::<crate::settings::Settings>().block_turn = deg as f32;
            info(world)
        }
        "box" => {
            let (Some(a), Some(b)) = (r.lo, r.hi) else { return Err("box: give lo and hi".into()) };
            if (0..3).any(|k| (a[k] - b[k]).abs() < BOX_MIN) {
                return Err(format!("box: every side needs at least {BOX_MIN} unit"));
            }
            let mat = r.material.filter(|m| !m.trim().is_empty()).unwrap_or_else(|| BOX_MATERIAL.to_string());
            // a material no brush of the map had yet is not loaded: without this the block has no faces
            if !ensure_material(world, &mat) {
                return Err(format!("box: no material {mat}"));
            }
            let (sid, text, owner) = {
                let mut ed = world.resource_mut::<Editor>();
                let shape = r.shape.as_deref().unwrap_or("block");
                let text = if shape == "block" {
                    brushedit::box_solid(a, b, &mat, || ed.doc.alloc_id())
                } else {
                    let lo = [a[0].min(b[0]), a[1].min(b[1]), a[2].min(b[2])];
                    let hi = [a[0].max(b[0]), a[1].max(b[1]), a[2].max(b[2])];
                    let pts = crate::reshape::shape_points(shape, lo, hi, r.sides.unwrap_or(8)).ok_or_else(|| format!("box: shape is one of {}", crate::reshape::SHAPES.map(|s| s.0).join(", ")))?;
                    let t = crate::reshape::solid_from_points(&pts, &mat, || ed.doc.alloc_id()).ok_or("Фигура не вышла: основание слишком мало для стольких сторон")?;
                    if shape == "cylinder" { crate::reshape::smooth_round(&t) } else { t }
                };
                let sid = brushedit::key_id(&text).ok_or("box: no id")?;
                let owner = if r.detail.unwrap_or(true) {
                    SolidOwner::New { id: ed.doc.alloc_id(), kv: vec![("classname".into(), "func_detail".into())], conn: String::new() }
                } else {
                    SolidOwner::World
                };
                (sid, text, owner)
            };
            let label = match r.shape.as_deref() {
                Some(s) if s != "block" => format!("Новый блок: {}", crate::reshape::SHAPES.iter().find(|x| s.starts_with(x.0)).map_or(s, |x| x.1).to_lowercase()),
                _ => "Новый блок".to_string(),
            };
            editor::apply_mixed(world, &label, Vec::new(), vec![(sid, Some(text), owner)])?;
            select(world, vec![sid], false, Some(sid), None);
            let mut v = info(world)?;
            v["created"] = json!(sid);
            Ok(v)
        }
        "outline" => {
            let pts = r.from.filter(|p| p.len() >= 3).ok_or("outline: give from (three corners or more)")?;
            let height = r.dist.ok_or("outline: give dist (the height, or the thickness off a wall)")?;
            let mat = r.material.filter(|m| !m.trim().is_empty()).unwrap_or_else(|| BOX_MATERIAL.to_string());
            if !ensure_material(world, &mat) {
                return Err(format!("outline: no material {mat}"));
            }
            // normal: the corners lie on a face facing that way (a wall, a slope), the block grows out of it
            let frame = r.normal.filter(|n| {
                let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
                l > 1e-6 && n[2] / l < 0.999
            }).map(|n| {
                let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
                let n = [n[0] / l, n[1] / l, n[2] / l];
                crate::polyblock::Frame::on_face(n, n[0] * pts[0][0] + n[1] * pts[0][1] + n[2] * pts[0][2])
            });
            let recipe = match frame {
                Some(f) => {
                    let flat: Vec<crate::build::geom::V2> = pts.iter().map(|p| { let l = f.local(*p); [l[0], l[1]] }).collect();
                    crate::polyblock::Recipe { pts: crate::polyblock::clean(&flat).map_err(String::from)?, z0: 0.0, z1: height, frame: Some(f) }
                }
                None => {
                    // on uneven ground the block stands from the lowest corner, so that no corner floats
                    let z = pts.iter().map(|p| p[2]).fold(f64::INFINITY, f64::min);
                    let flat: Vec<crate::build::geom::V2> = pts.iter().map(|p| [p[0], p[1]]).collect();
                    crate::polyblock::Recipe { pts: crate::polyblock::clean(&flat).map_err(String::from)?, z0: z, z1: z + height, frame: None }
                }
            };
            let (texts, eid) = {
                let mut ed = world.resource_mut::<Editor>();
                let t = recipe.solids(&mat, || ed.doc.alloc_id())?;
                (t, ed.doc.alloc_id())
            };
            let mut ids = Vec::new();
            let mut solids = Vec::new();
            for t in texts {
                let sid = brushedit::key_id(&t).ok_or("outline: no id")?;
                ids.push(sid);
                // `rh_cut`: a click takes all pieces of the outline, as it does the pieces of a cut shape
                let kv = vec![("classname".into(), "func_detail".into()), ("rh_cut".into(), "1".into()), (crate::polyblock::KEY.into(), crate::polyblock::format(&recipe))];
                solids.push((sid, Some(t), SolidOwner::New { id: eid, kv, conn: String::new() }));
            }
            editor::apply_mixed(world, "Новый блок: по точкам", Vec::new(), solids)?;
            select(world, ids.clone(), false, ids.first().copied(), None);
            let mut v = info(world)?;
            v["created"] = json!(ids);
            Ok(v)
        }
        "round" => {
            let (Some(a), Some(b)) = (r.lo, r.hi) else { return Err("round: give lo and hi".into()) };
            let kind = r.shape.as_deref().and_then(crate::roundblock::Kind::of).ok_or("round: shape is pipe or dome")?;
            let mat = r.material.filter(|m| !m.trim().is_empty()).unwrap_or_else(|| BOX_MATERIAL.to_string());
            if !ensure_material(world, &mat) {
                return Err(format!("round: no material {mat}"));
            }
            let pipe = kind == crate::roundblock::Kind::Pipe;
            let sides = r.sides.unwrap_or(crate::roundblock::DEFAULT_SIDES);
            let rings = r.rings.unwrap_or(crate::roundblock::DEFAULT_RINGS);
            let wall = r.wall.unwrap_or(if pipe { 16.0 } else { 0.0 }).round();
            let mut recipe = crate::roundblock::Round::new(kind, a, b, 0.0, sides, rings, wall, r.arc.unwrap_or(360));
            // a pipe takes the height of the box; a dome is as high as half its width unless told otherwise
            recipe.h = r.dist.or_else(|| pipe.then(|| (a[2] - b[2]).abs())).unwrap_or(recipe.r[0]).round();
            let (texts, eid) = {
                let mut ed = world.resource_mut::<Editor>();
                let t = recipe.solids(&mat, || ed.doc.alloc_id())?;
                (t, ed.doc.alloc_id())
            };
            let mut ids = Vec::new();
            let mut solids = Vec::new();
            for t in texts {
                let sid = brushedit::key_id(&t).ok_or("round: no id")?;
                ids.push(sid);
                let kv = vec![("classname".into(), "func_detail".into()), ("rh_cut".into(), "1".into()), (crate::roundblock::KEY.into(), crate::roundblock::format(&recipe))];
                solids.push((sid, Some(t), SolidOwner::New { id: eid, kv, conn: String::new() }));
            }
            editor::apply_mixed(world, &format!("Новый блок: {}", kind.name().to_lowercase()), Vec::new(), solids)?;
            select(world, ids.clone(), false, ids.first().copied(), None);
            let mut v = info(world)?;
            v["created"] = json!(ids);
            Ok(v)
        }
        "figure" => {
            let f = r.fig.as_deref().and_then(crate::figure::parse).ok_or("figure: give fig (fig1 …)")?;
            let mat = r.material.filter(|m| !m.trim().is_empty()).unwrap_or_else(|| BOX_MATERIAL.to_string());
            if !ensure_material(world, &mat) {
                return Err(format!("figure: no material {mat}"));
            }
            let built = f.build()?;
            let (texts, eid) = {
                let mut ed = world.resource_mut::<Editor>();
                let t = f.solids(&mat, || ed.doc.alloc_id())?;
                (t, ed.doc.alloc_id())
            };
            let mut kv: Vec<(String, String)> = vec![("classname".into(), "func_detail".into()), ("rh_cut".into(), "1".into())];
            kv.push(match &built {
                crate::figure::Built::Outline(o) => (crate::polyblock::KEY.into(), crate::polyblock::format(o)),
                crate::figure::Built::Round(o) => (crate::roundblock::KEY.into(), crate::roundblock::format(o)),
            });
            kv.push((crate::figure::KEY.into(), crate::figure::format(&f)));
            let mut ids = Vec::new();
            let mut solids = Vec::new();
            for t in texts {
                let sid = brushedit::key_id(&t).ok_or("figure: no id")?;
                ids.push(sid);
                solids.push((sid, Some(t), SolidOwner::New { id: eid, kv: kv.clone(), conn: String::new() }));
            }
            editor::apply_mixed(world, &format!("Новый блок: {}", f.kind.name().to_lowercase()), Vec::new(), solids)?;
            select(world, ids.clone(), false, ids.first().copied(), None);
            let mut v = info(world)?;
            v["created"] = json!(ids);
            Ok(v)
        }
        "lettering" => {
            let mut t = r.txt.as_deref().and_then(crate::textblock::parse_new).ok_or("lettering: give txt (text1 …)")?;
            let host = if t.mode == crate::textblock::Mode::Cut {
                let id = r.brush.ok_or_else(|| crate::cmds::fill("Вырезать можно только в блоке — {mouse:left} по его грани"))?;
                let (text, owner) = {
                    let ed = world.resource::<Editor>();
                    (ed.doc.solid(id).map(String::from).ok_or_else(|| format!("{id}: no such brush"))?, ed.doc.solid_owner(id).cloned().ok_or("no owner")?)
                };
                crate::textblock::on_host(&mut t, &text)?;
                if built_in(world, &owner) && t.host.as_ref().is_some_and(|h| t.d >= h.t) {
                    return Err(THROUGH_OWNED.into());
                }
                Some((id, text, owner))
            } else {
                None
            };
            text_paints(world, &mut t)?;
            if let Some(w) = t.why_not() {
                return Err(w);
            }
            let (made, eid, wall) = {
                let mut ed = world.resource_mut::<Editor>();
                let old: Vec<&str> = host.iter().map(|h| h.1.as_str()).collect();
                let made = crate::textblock::solids(&t, &old, || ed.doc.alloc_id())?;
                let wall = match (&host, &made.wall) {
                    (Some(h), Some(w)) => Some(crate::reshape::with_new_ids(w, h.0, || ed.doc.alloc_id())),
                    _ => None,
                };
                (made.pieces, ed.doc.alloc_id(), wall)
            };
            text_fits(world, made.len() as isize + wall.is_some() as isize - host.is_some() as isize)?;
            let kv: Vec<(String, String)> = vec![("classname".into(), "func_detail".into()), ("rh_cut".into(), "1".into()), (crate::textblock::KEY.into(), crate::textblock::format(&t))];
            let mut ids = Vec::new();
            let mut solids: Vec<SolidChange> = Vec::new();
            for s in made {
                let sid = brushedit::key_id(&s).ok_or("lettering: no id")?;
                ids.push(sid);
                solids.push((sid, Some(s), SolidOwner::New { id: eid, kv: kv.clone(), conn: String::new() }));
            }
            // cut text: the block keeps its back wall in its place, or goes when the letters run through it
            if let Some((hid, _, owner)) = host {
                solids.push((hid, wall, owner));
            }
            editor::apply_mixed(world, &format!("Надпись {}", text_label(&t.s)), Vec::new(), solids)?;
            select(world, ids.clone(), false, ids.first().copied(), None);
            let mut v = info(world)?;
            v["created"] = json!(ids);
            Ok(v)
        }
        "lettering_edit" => {
            let id = r.brush.or_else(|| world.resource::<BrushSel>().ids.iter().next().copied()).ok_or("Сначала выберите надпись")?;
            let (owner, kv, olds) = {
                let ed = world.resource::<Editor>();
                let o = ed.doc.solid_owner(id).cloned().ok_or_else(|| format!("{id}: no such brush"))?;
                let e = o.entity().ok_or(TEXT_PLAIN)?;
                let kv = ed.doc.owner_kv(&o).unwrap_or_default();
                let olds: Vec<(u64, String)> = ed.doc.solids().filter(|(_, so)| so.entity() == Some(e)).map(|(s, _)| s).collect::<Vec<_>>().into_iter().filter_map(|s| ed.doc.solid(s).map(|t| (s, t.to_string()))).collect();
                (o, kv, olds)
            };
            let e = owner.entity().unwrap_or_default();
            let texts: Vec<&str> = olds.iter().map(|o| o.1.as_str()).collect();
            let cur = crate::textblock::live(&kv, &texts).ok_or(TEXT_PLAIN)?;
            let mut t = r.txt.as_deref().and_then(crate::textblock::parse_new).ok_or("lettering_edit: give txt (text1 …)")?;
            if (t.mode == crate::textblock::Mode::Cut) != (cur.mode == crate::textblock::Mode::Cut) {
                return Err("Вырезанную надпись не сделать выпуклой и наоборот: удалите её (Delete вернёт грань) и поставьте заново".into());
            }
            // the block and the place stay what they are; only the words and the numbers change
            t.host = cur.host.clone();
            t.frame = cur.frame;
            text_paints(world, &mut t)?;
            if t == cur {
                return info(world);
            }
            if let Some(w) = t.why_not() {
                return Err(w);
            }
            let wall = if cur.host.is_some() { text_wall(world, &cur, e) } else { None };
            let owned = wall.and_then(|w| world.resource::<Editor>().doc.solid_owner(w).cloned()).is_some_and(|o| built_in(world, &o));
            if owned && t.host.as_ref().is_some_and(|h| t.d >= h.t) {
                return Err(THROUGH_OWNED.into());
            }
            let through = |x: &crate::textblock::Text| x.host.as_ref().is_some_and(|h| x.d >= h.t);
            if cur.host.is_some() && wall.is_none() && !through(&cur) {
                return Err("Блок, в котором вырезана надпись, поменяли — надпись больше не правится".into());
            }
            let (wall_text, wall_owner) = {
                let ed = world.resource::<Editor>();
                (wall.and_then(|w| ed.doc.solid(w).map(String::from)), wall.and_then(|w| ed.doc.solid_owner(w).cloned()))
            };
            let solids = {
                let mut ed = world.resource_mut::<Editor>();
                let look: Vec<&str> = texts.iter().copied().chain(wall_text.as_deref()).collect();
                let made = crate::textblock::solids(&t, &look, || ed.doc.alloc_id())?;
                let mut solids: Vec<SolidChange> = Vec::new();
                for (k, s) in made.pieces.into_iter().enumerate() {
                    let sid = olds.get(k).map_or_else(|| ed.doc.alloc_id(), |o| o.0);
                    let s = crate::reshape::with_new_ids(&s, sid, || ed.doc.alloc_id());
                    solids.push((sid, Some(s), owner.clone()));
                }
                for (oid, _) in olds.iter().skip(solids.len()) {
                    solids.push((*oid, None, owner.clone()));
                }
                match (wall, made.wall) {
                    (Some(w), nw) => solids.push((w, nw.map(|s| crate::reshape::with_new_ids(&s, w, || ed.doc.alloc_id())), wall_owner.unwrap_or(SolidOwner::World))),
                    (None, Some(nw)) => {
                        let w = ed.doc.alloc_id();
                        solids.push((w, Some(crate::reshape::with_new_ids(&nw, w, || ed.doc.alloc_id())), SolidOwner::World));
                    }
                    (None, None) => {}
                }
                solids
            };
            let ids: Vec<u64> = solids.iter().filter(|s| s.1.is_some() && s.2.entity() == Some(e)).map(|s| s.0).collect();
            {
                let ed = world.resource::<Editor>();
                let more: isize = solids.iter().map(|s| (s.1.is_some() as isize) - (ed.doc.solid(s.0).is_some() as isize)).sum();
                text_fits(world, more)?;
            }
            editor::apply_mixed(world, &format!("Надпись {}: поправить", text_label(&t.s)), Vec::new(), solids)?;
            if let Some(before) = world.resource::<Editor>().doc.head(e) {
                let mut h = before.clone();
                h.set(crate::textblock::KEY, crate::textblock::format(&t));
                editor::join_heads(world, vec![(e, before, h)])?;
            }
            select(world, ids.clone(), false, ids.first().copied(), None);
            let mut v = info(world)?;
            v["pieces"] = json!(ids);
            Ok(v)
        }
        "figure_edit" => {
            // fig: the shape with its new numbers, or another shape in the same place
            let id = r.brush.or_else(|| world.resource::<BrushSel>().ids.iter().next().copied()).ok_or("Сначала выберите фигуру")?;
            let (owner, kv, olds) = {
                let ed = world.resource::<Editor>();
                let o = ed.doc.solid_owner(id).cloned().ok_or_else(|| format!("{id}: no such brush"))?;
                let e = o.entity().ok_or(FIGURE_PLAIN)?;
                let kv = ed.doc.owner_kv(&o).unwrap_or_default();
                let olds: Vec<(u64, String)> = ed.doc.solids().filter(|(_, so)| so.entity() == Some(e)).map(|(s, _)| s).collect::<Vec<_>>().into_iter().filter_map(|s| ed.doc.solid(s).map(|t| (s, t.to_string()))).collect();
                (o, kv, olds)
            };
            let texts: Vec<&str> = olds.iter().map(|o| o.1.as_str()).collect();
            let cur = crate::figure::live(&kv, &texts).ok_or(FIGURE_PLAIN)?;
            let f = r.fig.as_deref().and_then(crate::figure::parse).ok_or("figure_edit: give fig (fig1 …)")?;
            if f == cur {
                return info(world);
            }
            let built = f.build()?;
            let mat = crate::polyblock::main_material(&texts).unwrap_or_else(|| BOX_MATERIAL.to_string());
            let solids = {
                let mut ed = world.resource_mut::<Editor>();
                let made = f.solids(&mat, || ed.doc.alloc_id())?;
                let made: Vec<String> = made.iter().map(|t| crate::roundblock::repaint(t, &texts)).collect();
                // the old pieces' ids go to the new ones as far as they reach, so the entity is never left empty
                let mut solids: Vec<SolidChange> = Vec::new();
                for (k, t) in made.into_iter().enumerate() {
                    let sid = olds.get(k).map_or_else(|| ed.doc.alloc_id(), |o| o.0);
                    let t = crate::reshape::with_new_ids(&t, sid, || ed.doc.alloc_id());
                    solids.push((sid, Some(t), owner.clone()));
                }
                for (oid, _) in olds.iter().skip(solids.len()) {
                    solids.push((*oid, None, owner.clone()));
                }
                solids
            };
            let ids: Vec<u64> = solids.iter().filter(|s| s.1.is_some()).map(|s| s.0).collect();
            let label = if f.kind != cur.kind { format!("Сменить фигуру: {}", f.kind.name().to_lowercase()) } else { format!("{}: другие числа", f.kind.name()) };
            editor::apply_mixed(world, &label, Vec::new(), solids)?;
            let e = owner.entity().unwrap_or_default();
            if let Some(before) = world.resource::<Editor>().doc.head(e) {
                let mut h = before.clone();
                match &built {
                    crate::figure::Built::Outline(o) => {
                        h.remove(crate::roundblock::KEY);
                        h.set(crate::polyblock::KEY, crate::polyblock::format(o));
                    }
                    crate::figure::Built::Round(o) => {
                        h.remove(crate::polyblock::KEY);
                        h.set(crate::roundblock::KEY, crate::roundblock::format(o));
                    }
                }
                h.set(crate::figure::KEY, crate::figure::format(&f));
                editor::join_heads(world, vec![(e, before, h)])?;
            }
            select(world, ids.clone(), false, ids.first().copied(), None);
            let mut v = info(world)?;
            v["pieces"] = json!(ids);
            Ok(v)
        }
        "round_edit" => {
            let id = r.brush.or_else(|| world.resource::<BrushSel>().ids.iter().next().copied()).ok_or("Сначала выберите трубу или купол")?;
            let (owner, kv, olds) = {
                let ed = world.resource::<Editor>();
                let o = ed.doc.solid_owner(id).cloned().ok_or_else(|| format!("{id}: no such brush"))?;
                let e = o.entity().ok_or(ROUND_PLAIN)?;
                let kv = ed.doc.owner_kv(&o).unwrap_or_default();
                let olds: Vec<(u64, String)> = ed.doc.solids().filter(|(_, so)| so.entity() == Some(e)).map(|(s, _)| s).collect::<Vec<_>>().into_iter().filter_map(|s| ed.doc.solid(s).map(|t| (s, t.to_string()))).collect();
                (o, kv, olds)
            };
            let rec = crate::roundblock::recipe_of(&kv).ok_or(ROUND_PLAIN)?;
            let texts: Vec<&str> = olds.iter().map(|o| o.1.as_str()).collect();
            if !crate::roundblock::fits(&rec, &texts) {
                return Err(ROUND_PLAIN.into());
            }
            let mut recipe = rec.clone();
            if let Some(h) = r.dist {
                recipe.h = h.round();
            }
            if let Some(n) = r.sides {
                recipe.sides = n;
            }
            if let Some(m) = r.rings {
                recipe.rings = m;
            }
            if let Some(w) = r.wall {
                recipe.wall = w.round().max(0.0);
            }
            if let Some(a) = r.arc {
                recipe.arc = a;
            }
            if recipe == rec {
                return info(world);
            }
            let ids = round_rebuild(world, &owner, &olds, &recipe, &format!("{}: другие числа", rec.kind.name()))?;
            select(world, ids.clone(), false, ids.first().copied(), None);
            let mut v = info(world)?;
            v["pieces"] = json!(ids);
            Ok(v)
        }
        "outline_edit" => {
            // from: the new corners (their height is not used), dist: the new height; either kept when not given
            let id = r.brush.or_else(|| world.resource::<BrushSel>().ids.iter().next().copied()).ok_or("Править углы: сначала выберите блок по контуру")?;
            let (owner, kv, olds) = {
                let ed = world.resource::<Editor>();
                let o = ed.doc.solid_owner(id).cloned().ok_or_else(|| format!("{id}: no such brush"))?;
                let e = o.entity().ok_or(crate::polyblock::NOT_OUTLINE)?;
                let kv = ed.doc.owner_kv(&o).unwrap_or_default();
                let olds: Vec<(u64, String)> = ed.doc.solids().filter(|(_, so)| so.entity() == Some(e)).map(|(s, _)| s).collect::<Vec<_>>().into_iter().filter_map(|s| ed.doc.solid(s).map(|t| (s, t.to_string()))).collect();
                (o, kv, olds)
            };
            let rec = crate::polyblock::recipe_of(&kv).ok_or(crate::polyblock::NOT_OUTLINE)?;
            let texts: Vec<&str> = olds.iter().map(|o| o.1.as_str()).collect();
            if !crate::polyblock::fits(&rec, &texts) {
                return Err(crate::polyblock::NOT_OUTLINE.into());
            }
            let pts: Vec<crate::build::geom::V2> = match &r.from {
                Some(p) => p.iter().map(|q| [q[0], q[1]]).collect(),
                None => rec.pts.clone(),
            };
            let height = r.dist.map(f64::round).unwrap_or(rec.z1 - rec.z0);
            let pts = crate::polyblock::clean(&pts).map_err(String::from)?;
            let recipe = crate::polyblock::Recipe { pts, z0: rec.z0, z1: rec.z0 + height, frame: rec.frame };
            if recipe == rec {
                return info(world);
            }
            let mat = crate::polyblock::main_material(&texts).unwrap_or_else(|| BOX_MATERIAL.to_string());
            let solids = {
                let mut ed = world.resource_mut::<Editor>();
                let made = recipe.solids(&mat, || ed.doc.alloc_id())?;
                let made: Vec<String> = made.iter().map(|t| crate::polyblock::repaint(t, &texts)).collect();
                // the old pieces' ids go to the new ones as far as they reach, so the entity is never left empty
                let mut solids: Vec<SolidChange> = Vec::new();
                for (k, t) in made.into_iter().enumerate() {
                    match olds.get(k) {
                        Some((oid, _)) => {
                            let t = crate::reshape::with_new_ids(&t, *oid, || ed.doc.alloc_id());
                            solids.push((*oid, Some(t), owner.clone()));
                        }
                        None => {
                            let sid = ed.doc.alloc_id();
                            let t = crate::reshape::with_new_ids(&t, sid, || ed.doc.alloc_id());
                            solids.push((sid, Some(t), owner.clone()));
                        }
                    }
                }
                for (oid, _) in olds.iter().skip(solids.len()) {
                    solids.push((*oid, None, owner.clone()));
                }
                solids
            };
            let ids: Vec<u64> = solids.iter().filter(|s| s.1.is_some()).map(|s| s.0).collect();
            let label = if r.from.is_some() { "Править углы блока" } else if rec.frame.is_some() { "Толщина блока" } else { "Высота блока" };
            let shape = crate::figure::live(&kv, &texts);
            editor::apply_mixed(world, label, Vec::new(), solids)?;
            let e = owner.entity().unwrap_or_default();
            if let Some(before) = world.resource::<Editor>().doc.head(e) {
                let mut h = before.clone();
                h.set(crate::polyblock::KEY, crate::polyblock::format(&recipe));
                // moved corners leave a shape a free outline for good; a new height is one of its numbers
                match shape {
                    Some(f) if r.from.is_none() => h.set(crate::figure::KEY, crate::figure::format(&crate::figure::Fig { h: recipe.z1 - recipe.z0, ..f })),
                    _ if h.get(crate::figure::KEY).is_some() => h.remove(crate::figure::KEY),
                    _ => {}
                }
                editor::join_heads(world, vec![(e, before, h)])?;
            }
            select(world, ids.clone(), false, ids.first().copied(), None);
            let mut v = info(world)?;
            v["pieces"] = json!(ids);
            v["outline"] = json!(recipe.pts);
            Ok(v)
        }
        "text" => {
            let Some(id) = r.brush else { return Err("text: give brush".into()) };
            let ed = world.resource::<Editor>();
            let text = ed.doc.solid(id).ok_or_else(|| format!("{id}: no such brush"))?;
            Ok(json!({"text": text, "owner": ed.doc.solid_owner(id).and_then(|o| o.entity())}))
        }
        "corners" => {
            let Some(id) = r.brush else { return Err("corners: give brush".into()) };
            let ed = world.resource::<Editor>();
            let Some(text) = ed.doc.solid(id) else { return Err(format!("{id}: no such brush")) };
            Ok(json!({"corners": crate::reshape::corners(text), "edges": crate::reshape::edges(text)}))
        }
        "clip" => {
            // lo and hi are the two ends of the cut line on a face facing `normal` (default up: an upright
            // cut seen from above); `deg` tilts the plane about the line
            let (Some(a), Some(b)) = (r.lo, r.hi) else { return Err("clip: give lo and hi, the ends of the line".into()) };
            let keep = r.keep.as_deref().unwrap_or("both");
            if !matches!(keep, "both" | "left" | "right") {
                return Err("clip: keep is both, left or right".into());
            }
            let pl = crate::freecut::line_plane(a, b, r.normal.unwrap_or([0.0, 0.0, 1.0]), r.deg.unwrap_or(0.0)).ok_or("Резать: линия короче единицы")?;
            let ids: Vec<u64> = match r.ids.clone() {
                Some(ids) => ids,
                None => world.resource::<BrushSel>().ids.iter().copied().collect(),
            };
            if ids.is_empty() {
                return Err("Резать: сначала выберите блок".into());
            }
            if let Some(w) = crate::shape::by_points(world.resource::<Editor>(), ids.iter().copied()) {
                return Err(w.into());
            }
            let (solids, pieces, cut) = clip_solids(world, &ids, &pl, keep)?;
            let label = if keep == "both" { "Разрезать блок" } else { "Отрезать часть блока" };
            let (pieces, parts) = apply_hand_edit(world, label, solids, &pieces)?;
            select(world, pieces.clone(), false, None, None);
            let mut v = info(world)?;
            v["pieces"] = json!(pieces);
            v["cut"] = json!(cut);
            Ok(with_release(v, parts))
        }
        "bevel" => {
            // from: the two ends of the edge; dist: how far back along both faces; sides: 1 flat, more rounded
            let id = r.brush.or_else(|| world.resource::<BrushSel>().ids.iter().next().copied()).ok_or("Срезать угол: сначала выберите блок")?;
            if let Some(w) = crate::shape::by_points(world.resource::<Editor>(), [id]) {
                return Err(w.into());
            }
            let Some(e) = r.from.clone().filter(|e| e.len() == 2) else { return Err("bevel: give from, the two ends of the edge".into()) };
            let size = r.dist.ok_or("bevel: give dist")?;
            let segs = r.sides.unwrap_or(1);
            let (text, owner) = {
                let ed = world.resource::<Editor>();
                let (Some(t), Some(o)) = (ed.doc.solid(id).map(str::to_string), ed.doc.solid_owner(id).cloned()) else { return Err(format!("{id}: no such brush")) };
                (t, o)
            };
            let out = {
                let mut ed = world.resource_mut::<Editor>();
                crate::freecut::bevel(&text, e[0], e[1], size, segs, &mut || ed.doc.alloc_id()).map_err(|w| format!("Не срезано: {w}"))?
            };
            let label = if segs > 1 { "Скруглить угол" } else { "Срезать угол" };
            let (ids, parts) = apply_hand_edit(world, label, vec![(id, Some(out), owner)], &[id])?;
            select(world, ids.clone(), false, ids.first().copied(), None);
            let mut v = info(world)?;
            v["pieces"] = json!(ids);
            Ok(with_release(v, parts))
        }
        "hollow" => {
            let t = r.dist.unwrap_or(HOLLOW_DEFAULT);
            let ids: Vec<u64> = r.ids.clone().unwrap_or_else(|| world.resource::<BrushSel>().ids.iter().copied().collect());
            if ids.is_empty() {
                return Err("Сделать полым: сначала выберите блок".into());
            }
            let mut solids = Vec::new();
            let mut all = Vec::new();
            let mut why = None;
            {
                let mut ed = world.resource_mut::<Editor>();
                for id in &ids {
                    let (Some(text), Some(owner)) = (ed.doc.solid(*id).map(str::to_string), ed.doc.solid_owner(*id).cloned()) else { continue };
                    match crate::reshape::hollow(&text, t, || ed.doc.alloc_id()) {
                        Ok(walls) => {
                            for w in walls {
                                let wid = brushedit::key_id(&w).unwrap_or(*id);
                                all.push(wid);
                                solids.push((wid, Some(w), owner.clone()));
                            }
                        }
                        Err(e) => why = Some(e),
                    }
                }
            }
            if solids.is_empty() {
                return Err(format!("Не сделано полым: {}", why.map_or("нет блока", |e| e.text())));
            }
            let cavities: Vec<([f64; 3], [f64; 3])> = {
                let b = world.resource::<Brushes>();
                ids.iter().filter_map(|id| b.info.get(id)).map(|i| (i.geo.lo.map(|c| c + t), i.geo.hi.map(|c| c - t))).filter(|(lo, hi)| (0..3).all(|k| hi[k] > lo[k])).collect()
            };
            let (all, parts) = apply_hand_edit(world, "Сделать полым", solids, &all)?;
            select(world, all.clone(), false, None, None);
            world.resource_mut::<BrushSel>().hollowed = Some((all.iter().copied().collect(), t));
            world.insert_resource(HollowFlash { at: Instant::now(), boxes: cavities });
            world.resource_mut::<Brushes>().rev += 1;
            let mut v = info(world)?;
            v["walls"] = json!(all);
            Ok(with_release(v, parts))
        }
        "merge" => {
            let ids: Vec<u64> = r.ids.clone().unwrap_or_else(|| world.resource::<BrushSel>().ids.iter().copied().collect());
            if ids.len() < 2 {
                return Err(crate::cmds::fill("Слить: выберите два блока или больше (Shift + {mouse:left})"));
            }
            let (texts, owners) = {
                let ed = world.resource::<Editor>();
                let mut texts = Vec::new();
                let mut owners: Vec<SolidOwner> = Vec::new();
                // each drawn block is a func_detail of its own: entities with the same keys count as one
                let keys = |o: &SolidOwner| ed.doc.owner_kv(o).map(|kv| kv.into_iter().filter(|(k, _)| k != "id").collect::<Vec<_>>());
                for id in &ids {
                    let (Some(t), Some(o)) = (ed.doc.solid(*id), ed.doc.solid_owner(*id)) else { return Err(format!("{id}: no such brush")) };
                    if owners.first().is_some_and(|x| x != o && keys(x) != keys(o)) {
                        return Err("блоки разного вида (мир, func_detail…) — сначала «В мир» или «В сущность» для всех".into());
                    }
                    owners.push(o.clone());
                    texts.push(t.to_string());
                }
                (texts, owners)
            };
            let out = {
                let mut ed = world.resource_mut::<Editor>();
                crate::reshape::merge(&texts, || ed.doc.alloc_id())
            };
            let out = out.map_err(|e| e.text().to_string())?;
            let mut solids = vec![(ids[0], Some(out), owners[0].clone())];
            solids.extend(ids[1..].iter().zip(&owners[1..]).map(|(id, o)| (*id, None, o.clone())));
            let (kept, parts) = apply_hand_edit(world, "Слить блоки", solids, &ids[..1])?;
            select(world, kept.clone(), false, Some(kept[0]), None);
            let mut v = info(world)?;
            v["merged"] = json!(ids.len());
            Ok(with_release(v, parts))
        }
        "subtract" => {
            let sel: Vec<u64> = r.ids.clone().unwrap_or_else(|| world.resource::<BrushSel>().ids.iter().copied().collect());
            let chosen = world.resource::<BrushSel>().cutter(world.resource::<Brushes>());
            let Some(cutter) = r.brush.or(chosen).filter(|c| sel.contains(c)) else {
                return Err("Вычесть: выберите блок, из которого вырезать, потом с Shift тот, что вычесть".into());
            };
            let mut targets: Vec<u64> = sel.iter().copied().filter(|id| *id != cutter).collect();
            if targets.is_empty() {
                return Err("Вычесть: выберите блок, из которого вырезать, потом с Shift тот, что вычесть".into());
            }
            // a wall cut once is several pieces, and a click takes one of them: the cut goes through the
            // pieces of the same wall the cutter reaches, not only the clicked one. Only that wall's pieces:
            // a floor or another wall in the same entity stays as it is
            {
                let (b, ed) = (world.resource::<Brushes>(), world.resource::<Editor>());
                for id in targets.clone() {
                    let Some(w) = crate::openings::wall_of(b, ed, id) else { continue };
                    for p in w.ids {
                        if p != cutter && !targets.contains(&p) {
                            targets.push(p);
                        }
                    }
                }
            }
            let mut solids: Vec<SolidChange> = Vec::new();
            let mut kept: Vec<u64> = Vec::new();
            {
                let mut ed = world.resource_mut::<Editor>();
                let (Some(c), Some(co)) = (ed.doc.solid(cutter).map(str::to_string), ed.doc.solid_owner(cutter).cloned()) else { return Err(format!("{cutter}: no such brush")) };
                for id in &targets {
                    let (Some(t), Some(o)) = (ed.doc.solid(*id).map(str::to_string), ed.doc.solid_owner(*id).cloned()) else { continue };
                    let pieces = crate::reshape::subtract(&t, &c, || ed.doc.alloc_id()).map_err(|e| e.text().to_string())?;
                    let Some(pieces) = pieces else { continue };
                    let mut pieces = pieces.into_iter();
                    match pieces.next() {
                        Some(first) => {
                            solids.push((*id, Some(first), o.clone()));
                            kept.push(*id);
                        }
                        None => solids.push((*id, None, o.clone())),
                    }
                    for p in pieces {
                        let nid = ed.doc.alloc_id();
                        let p = crate::reshape::with_new_ids(&p, nid, || ed.doc.alloc_id());
                        solids.push((nid, Some(p), o.clone()));
                        kept.push(nid);
                    }
                }
                if solids.is_empty() {
                    return Err("вычитаемый блок не заходит в остальные выбранные".into());
                }
                solids.push((cutter, None, co));
            }
            let (kept, parts) = apply_hand_edit(world, "Вычесть блок", solids, &kept)?;
            select(world, kept.clone(), false, None, None);
            let mut v = info(world)?;
            v["pieces"] = json!(kept);
            Ok(with_release(v, parts))
        }
        "join" | "reach" => {
            let (p, label) = if r.op == "join" { (crate::join::plan(world, &r)?, "Состыковать") } else { (crate::join::plan_reach(world, &r)?, "Дотянуть") };
            let (ids, parts) = apply_hand_edit_ents(world, label, p.solids, &p.ids, p.ents)?;
            // the former road stays one thing for a click
            let heads: Vec<(u64, crate::doc::Head, crate::doc::Head)> = {
                let ed = world.resource::<Editor>();
                p.whole.iter().filter_map(|e| ed.doc.head(*e).map(|h| (*e, h))).filter(|(_, h)| h.get("rh_cut").is_none()).map(|(e, h)| {
                    let mut n = h.clone();
                    n.set("rh_cut", "1");
                    (e, h, n)
                }).collect()
            };
            editor::join_heads(world, heads)?;
            select(world, ids.clone(), false, None, None);
            let mut v = info(world)?;
            v["joined"] = json!({"made": p.made, "gone": p.gone, "thin": p.thin});
            if let Some(n) = &p.notice {
                v["notice"] = json!(n);
                crate::ui::modebar::say(world, n.clone(), None);
            }
            Ok(with_release(v, parts))
        }
        "strip_mat" => {
            world.resource_mut::<BrushSel>().strip_mat = r.material.clone().map(|m| m.trim().to_uppercase()).filter(|m| !m.is_empty());
            world.resource_mut::<Brushes>().rev += 1;
            info(world)
        }
        "edge_strip" => {
            // side: the edge's number as the card lists them; size: width, height, how far its top is over the edge
            let sel: Vec<u64> = r.ids.clone().unwrap_or_else(|| world.resource::<BrushSel>().ids.iter().copied().collect());
            if sel.is_empty() {
                return Err("Полоса вдоль края: сначала выберите блок".into());
            }
            if crate::shape::by_points(world.resource::<Editor>(), sel.iter().copied()).is_some() {
                return Err("У дороги полоса вдоль края ставится в её карточке: «+ слева» или «+ справа»".into());
            }
            let texts: Vec<String> = {
                let ed = world.resource::<Editor>();
                sel.iter().filter_map(|i| ed.doc.solid(*i)).map(str::to_string).collect()
            };
            let edges = crate::edgestrip::edges(&texts);
            let k = r.side.unwrap_or(0);
            let e = edges.get(k).ok_or("Полоса вдоль края: у выбранного нет такого края")?;
            let [w, h, sh] = r.size.unwrap_or([64.0, e.depth.max(1.0), 0.0]);
            let w = w.clamp(*crate::edgestrip::WIDTH.start(), *crate::edgestrip::WIDTH.end());
            let h = h.clamp(*crate::edgestrip::HEIGHT.start(), *crate::edgestrip::HEIGHT.end());
            let sh = sh.clamp(*crate::edgestrip::SHIFT.start(), *crate::edgestrip::SHIFT.end());
            let mat = r.material.clone().map(|m| m.trim().to_uppercase()).filter(|m| !m.is_empty()).or_else(|| crate::polyblock::main_material(&texts.iter().map(String::as_str).collect::<Vec<_>>())).unwrap_or_else(|| BOX_MATERIAL.to_string());
            ensure_material(world, &mat);
            let pieces = crate::edgestrip::pieces(e, w, h, sh, crate::road::intern(&mat));
            if pieces.is_empty() {
                return Err("Полоса вдоль края: этот край слишком короткий".into());
            }
            if pieces.len() > crate::edgestrip::MAX_PIECES {
                return Err(format!("Полоса вдоль края вышла бы из {} кусков — больше {}. Выберите край короче", pieces.len(), crate::edgestrip::MAX_PIECES));
            }
            let limit = crate::limits::DEFS.iter().find(|d| d.id == "brushes").and_then(|d| d.limit).unwrap_or(21_845) as usize;
            let now = world.resource::<Brushes>().info.len();
            if now + pieces.len() > limit {
                return Err(format!("На карте можно не больше {} блоков, а с полосой их стало бы {}", crate::limits::fmt_n(limit as f64), crate::limits::fmt_n((now + pieces.len()) as f64)));
            }
            let (solids, made) = {
                let mut ed = world.resource_mut::<Editor>();
                let nl = ed.doc.line_break().to_string();
                // the strip is a thing of its own: a click takes all of it
                let owner = SolidOwner::New { id: ed.doc.alloc_id(), kv: vec![("classname".into(), "func_detail".into()), ("rh_cut".into(), "1".into())], conn: String::new() };
                let mut solids: Vec<SolidChange> = Vec::new();
                let mut made = Vec::new();
                for p in &pieces {
                    let sid = ed.doc.alloc_id();
                    let side_ids: Vec<u64> = (0..p.p.len() + 2).map(|_| ed.doc.alloc_id()).collect();
                    solids.push((sid, Some(crate::road::tri_text(sid, &side_ids, p, &nl)), owner.clone()));
                    made.push(sid);
                }
                (solids, made)
            };
            let (made, parts) = apply_hand_edit(world, "Полоса вдоль края", solids, &made)?;
            select(world, made.clone(), false, None, None);
            let mut v = info(world)?;
            v["strip"] = json!({"pieces": made.len(), "length": e.length(), "edges": edges.len()});
            Ok(with_release(v, parts))
        }
        "join_swap" => {
            let next = r.brush.filter(|b| world.resource::<BrushSel>().ids.contains(b)).or_else(|| crate::join::next_giver(world));
            let Some(next) = next else { return Err(crate::cmds::fill(crate::join::PICK_TWO)) };
            world.resource_mut::<BrushSel>().cutter = Some(next);
            world.resource_mut::<Brushes>().rev += 1;
            info(world)
        }
        "to_world" | "tie" => {
            let ids: Vec<u64> = r.ids.clone().unwrap_or_else(|| world.resource::<BrushSel>().ids.iter().copied().collect());
            if ids.is_empty() {
                return Err("сначала выберите блок".into());
            }
            let class = r.class.clone().filter(|c| !c.trim().is_empty()).unwrap_or_else(|| "func_detail".into());
            // any block class of the game's descriptions; the three plain ones work without them
            let game_class = crate::fgd::current().and_then(|f| f.class(&class).map(|c| c.solid));
            if r.op == "tie" && !TIE_CLASSES.contains(&class.as_str()) && game_class != Some(true) {
                return Err(match game_class {
                    Some(false) => format!("{class} — точка, а не объект из блоков: её ставят в «Объектах»"),
                    None => format!("tie: class is one of {} or a block class of the game", TIE_CLASSES.join(", ")),
                    Some(true) => unreachable!(),
                });
            }
            let mut tie_kv = vec![("classname".to_string(), class.clone())];
            if !TIE_CLASSES.contains(&class.as_str()) {
                tie_kv.extend(crate::gameobj::fgd_defaults(&class));
            }
            // the game never draws a trigger; its tool texture is how a map shows it as a zone
            let zone = r.op == "tie" && class.starts_with("trigger_") && ensure_material(world, crate::mech::TRIGGER_MATERIAL);
            // a brush changes entity by leaving its old place and coming back under a new id in the new one
            let mut solids = Vec::new();
            let mut moved = Vec::new();
            let mut olds = HashSet::new();
            let new_owner;
            {
                let mut ed = world.resource_mut::<Editor>();
                let owner = if r.op == "tie" {
                    SolidOwner::New { id: ed.doc.alloc_id(), kv: tie_kv.clone(), conn: String::new() }
                } else {
                    SolidOwner::World
                };
                new_owner = owner.entity();
                for id in &ids {
                    let (Some(text), Some(old)) = (ed.doc.solid(*id).map(str::to_string), ed.doc.solid_owner(*id).cloned()) else { continue };
                    if brushedit::has_disp(&text) || (r.op == "to_world" && old == SolidOwner::World) {
                        continue;
                    }
                    let nid = ed.doc.alloc_id();
                    let text = crate::reshape::with_new_ids(&text, nid, || ed.doc.alloc_id());
                    let text = if zone { all_sides(&text, crate::mech::TRIGGER_MATERIAL) } else { text };
                    olds.extend(old.entity());
                    solids.push((*id, None, old));
                    solids.push((nid, Some(text), owner.clone()));
                    moved.push(nid);
                }
            }
            if moved.is_empty() {
                return Err(if r.op == "tie" { "нечего привязывать".into() } else { "выбранное уже в мире".into() });
            }
            let label = if r.op == "tie" { format!("Блоки в {class}") } else { "Блоки в мир".to_string() };
            let (moved, parts) = apply_hand_edit(world, &label, solids, &moved)?;
            crate::rope::rehang(world, &olds, new_owner);
            crate::mechcount::tidy(world)?;
            select(world, moved.clone(), false, None, None);
            let mut v = info(world)?;
            v["moved"] = json!(moved);
            Ok(with_release(v, parts))
        }
        "hole_move" | "hole_fill" => {
            // side: which opening, as the card lists them; t: the move
            let (Some(id), Some(k)) = (r.brush.or_else(|| world.resource::<BrushSel>().ids.iter().next().copied()), r.side) else { return Err(format!("{}: give brush and side (the opening's number)", r.op)) };
            let w = crate::openings::wall_of(world.resource::<Brushes>(), world.resource::<Editor>(), id).ok_or("У этой стены нет проёмов")?;
            let mut holes = w.holes.clone();
            if k >= holes.len() {
                return Err(format!("{}: no opening {k}", r.op));
            }
            if r.op == "hole_fill" {
                holes.remove(k);
            } else {
                let t = r.t.unwrap_or([0.0; 3]);
                for a in 0..3 {
                    holes[k].0[a] += t[a];
                    holes[k].1[a] += t[a];
                }
            }
            let (changes, made) = {
                let mut ed = world.resource_mut::<Editor>();
                crate::openings::rebuild(&mut ed, &w, &holes)?
            };
            let label = if r.op == "hole_fill" { "Заделать проём" } else { "Сдвинуть проём" };
            let (made, parts) = apply_hand_edit(world, label, changes, &made)?;
            select(world, made.clone(), false, None, None);
            Ok(with_release(info(world)?, parts))
        }
        "hole_size" => {
            let (Some(id), Some(k), Some(sz)) = (r.brush.or_else(|| world.resource::<BrushSel>().ids.iter().next().copied()), r.side, r.size) else { return Err("hole_size: give brush, side (the opening's number) and size [width, height, above the bottom]".into()) };
            let w = crate::openings::wall_of(world.resource::<Brushes>(), world.resource::<Editor>(), id).ok_or("У этой стены нет проёмов")?;
            let mut holes = w.holes.clone();
            let h = holes.get_mut(k).ok_or(format!("hole_size: no opening {k}"))?;
            let a = w.axis;
            let mid = ((h.0[a] + h.1[a]) / 2.0).round();
            let width = sz[0].round().max(crate::cutout::MIN_SIZE);
            h.0[a] = mid - (width / 2.0).floor();
            h.1[a] = h.0[a] + width;
            h.0[2] = (w.lo[2] + sz[2]).round();
            h.1[2] = h.0[2] + sz[1].round().max(crate::cutout::MIN_SIZE);
            let (changes, made) = {
                let mut ed = world.resource_mut::<Editor>();
                crate::openings::rebuild(&mut ed, &w, &holes)?
            };
            let (made, parts) = apply_hand_edit(world, "Размер проёма", changes, &made)?;
            select(world, made.clone(), false, None, None);
            Ok(with_release(info(world)?, parts))
        }
        "model_cut" => {
            // the opening under a model standing in a wall: `ids` [the model], else the one selected
            let id = r.ids.as_ref().and_then(|v| v.first().copied()).or_else(|| world.resource::<crate::editor::Selection>().ids.iter().next().copied()).ok_or("model_cut: give ids [the model]")?;
            crate::modelcut::cut_existing(world, id)
        }
        "model_hole" => {
            // where the opening of a model would go and whether it has its hole: for the checks
            let id = r.ids.as_ref().and_then(|v| v.first().copied()).ok_or("model_hole: give ids [the model]")?;
            crate::modelcut::report(world, id)
        }
        "cut_add" | "cut_move" | "cut_fill" | "cut_size" => {
            let plan = {
                let (b, ed) = (world.resource::<Brushes>(), world.resource::<Editor>());
                let id = r.brush.or_else(|| world.resource::<BrushSel>().ids.iter().next().copied()).ok_or(format!("{}: give brush", r.op))?;
                if r.op == "cut_add" {
                    let (Some(n), Some(lo), Some(hi)) = (r.normal, r.lo, r.hi) else { return Err("cut_add: give brush, normal (the face's outward normal), lo and hi (two corners of the opening's box on that face)".into()) };
                    let shape = crate::cutout::Shape::from_code(r.shape.as_deref().unwrap_or("rect")).ok_or("cut_add: shape is rect, arch, circle or oval")?;
                    crate::cutout::plan_add(b, ed, id, n, lo, hi, shape, r.sides.unwrap_or(0))?
                } else {
                    let k = r.side.ok_or(format!("{}: give side (the opening's number)", r.op))?;
                    let edit = match r.op.as_str() {
                        "cut_move" => {
                            let d = r.delta.ok_or("cut_move: give delta [along, up, 0]")?;
                            crate::cutout::Edit::Move([d[0], d[1]])
                        }
                        "cut_fill" => crate::cutout::Edit::Fill,
                        _ => crate::cutout::Edit::Size(r.size.ok_or("cut_size: give size [width, height, above the bottom]")?, r.sides.unwrap_or(0)),
                    };
                    crate::cutout::plan_edit(b, ed, id, k, edit)?
                }
            };
            let (changes, mut keep) = {
                let mut ed = world.resource_mut::<Editor>();
                let mut changes: Vec<SolidChange> = plan.remove.iter().map(|(id, o)| (*id, None, o.clone())).collect();
                let mut made = plan.keep.clone();
                for (t, o) in &plan.add {
                    let nid = ed.doc.alloc_id();
                    changes.push((nid, Some(crate::reshape::with_new_ids(t, nid, || ed.doc.alloc_id())), o.clone()));
                    made.push(nid);
                }
                (changes, made)
            };
            keep.sort_unstable();
            let (made, parts) = apply_hand_edit(world, plan.label, changes, &keep)?;
            select(world, made.clone(), false, None, None);
            let mut v = info(world)?;
            v["pieces"] = json!(made);
            Ok(with_release(v, parts))
        }
        "tunnel" | "tunnel_move" => {
            // the sides round the hole: the material new blocks get
            let mat = r.material.clone().filter(|m| !m.trim().is_empty()).or_else(|| world.get_resource::<crate::ui::UiState>().map(|u| u.block_material.clone())).unwrap_or_else(|| BOX_MATERIAL.to_string());
            ensure_material(world, &mat);
            let vfs = world.get_resource::<Lib>().map(|l| l.vfs.clone());
            // a request from outside the tool meets the same refusals as the pointer
            if let (Some(id), Some(n), Some(at)) = (r.brush.filter(|_| r.op == "tunnel"), r.normal, r.t) {
                let face = world.resource::<Editor>().doc.solid(id).and_then(|t| crate::tunnel::face_facing(t, n, at));
                if let Some(why) = face.and_then(|f| crate::build::plain::refusal(world, id, &f)) {
                    return Err(why);
                }
            }
            let plan = {
                let (b, ed) = (world.resource::<Brushes>(), world.resource::<Editor>());
                let id = r.brush.ok_or(format!("{}: give brush", r.op))?;
                if r.op == "tunnel" {
                    let (Some(n), Some(at)) = (r.normal, r.t) else { return Err("tunnel: give brush, normal (the face's outward normal), t (a point on that face), class (door, window, arch, gate, hatch, roof), size [width, height, sill]".into()) };
                    let kind = crate::tunnel::Kind::of(r.class.as_deref().unwrap_or("door")).ok_or("tunnel: class is door, window, arch, gate, hatch or roof")?;
                    let sz = r.size.unwrap_or([56.0, 112.0, 0.0]);
                    let req = crate::tunnel::Req { sid: id, n, at, kind, w: sz[0], h: sz[1], z0: sz[2], arch: r.shape.as_deref() == Some("arch"), leaf: r.on.unwrap_or(false) };
                    crate::tunnel::plan(b, ed, vfs.as_deref(), &mat, &req)?
                } else {
                    let k = r.side.ok_or("tunnel_move: give side (the hole's number)")?;
                    let d = r.delta.ok_or("tunnel_move: give delta [along, up, 0]")?;
                    crate::tunnel::plan_move(b, ed, &mat, id, k, d[0], d[1])?
                }
            };
            let (changes, made, ents) = {
                let mut ed = world.resource_mut::<Editor>();
                let mut changes: Vec<SolidChange> = plan.remove.iter().map(|(id, o)| (*id, None, o.clone())).collect();
                let mut made = Vec::new();
                for (t, o) in &plan.add {
                    let nid = ed.doc.alloc_id();
                    changes.push((nid, Some(crate::reshape::with_new_ids(t, nid, || ed.doc.alloc_id())), o.clone()));
                    made.push(nid);
                }
                let ents: Vec<(u64, Option<Ent>)> = plan.leaf.iter().map(|(id, e)| (id.unwrap_or_else(|| ed.doc.alloc_id()), Some(e.clone()))).collect();
                (changes, made, ents)
            };
            let leaf = ents.first().map(|e| e.0);
            let (made, parts) = apply_hand_edit_ents(world, plan.label, changes, &made, ents)?;
            let v = json!({"pieces": made, "leaf": leaf, "removed": plan.remove.iter().map(|x| x.0).collect::<Vec<_>>()});
            Ok(with_release(v, parts))
        }
        "stretch" => {
            let (Some(side), Some(dist)) = (r.side, r.dist) else { return Err("stretch: give side (0..5: −x +x −y +y −z +z) and dist".into()) };
            let ids: Vec<u64> = r.ids.clone().unwrap_or_else(|| world.resource::<BrushSel>().ids.iter().copied().collect());
            let (solids, last) = stretch_plan(world, &ids, side, dist)?;
            if solids.is_empty() {
                return info(world);
            }
            world.resource_mut::<Editor>().doc.reserve_to(last);
            let (kept, parts) = apply_hand_edit(world, "Растянуть", solids, &ids)?;
            select(world, kept, false, None, None);
            Ok(with_release(info(world)?, parts))
        }
        "height" => {
            // the whole shape stretched up or down from its bottom: a roof, a wedge or a sloped top keeps its form
            let (Some(id), Some(h)) = (r.brush, r.dist) else { return Err("height: give brush and dist (the new height)".into()) };
            let (text, owner) = {
                let ed = world.resource::<Editor>();
                let (Some(t), Some(o)) = (ed.doc.solid(id), ed.doc.solid_owner(id)) else { return Err(format!("{id}: no such brush")) };
                (t.to_string(), o.clone())
            };
            let from = crate::reshape::corners(&text);
            let (z0, z1) = from.iter().fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p[2]), b.max(p[2])));
            if from.is_empty() || z1 - z0 < 1.0 || h < 1.0 {
                return Err("Высота: у этого блока нет высоты, которую можно поменять".into());
            }
            let k = h / (z1 - z0);
            let to: Vec<[f64; 3]> = from.iter().map(|p| [p[0], p[1], (z0 + (p[2] - z0) * k).round()]).collect();
            let out = {
                let mut ed = world.resource_mut::<Editor>();
                crate::reshape::move_corners(&text, &from, &to, || ed.doc.alloc_id())
            };
            let out = out.map_err(|e| format!("Высоту так не поменять: {}", e.text()))?;
            let (ids, parts) = apply_hand_edit(world, "Высота блока", vec![(id, Some(out), owner)], &[id])?;
            select(world, ids.clone(), false, Some(ids[0]), None);
            Ok(with_release(info(world)?, parts))
        }
        "resize" => {
            // width, depth and height along the block's own turn; the middle and the bottom stay
            let (Some(id), Some(size)) = (r.brush, r.size) else { return Err("resize: give brush and size [width, depth, height]".into()) };
            let (text, owner) = {
                let ed = world.resource::<Editor>();
                let (Some(t), Some(o)) = (ed.doc.solid(id), ed.doc.solid_owner(id)) else { return Err(format!("{id}: no such brush")) };
                (t.to_string(), o.clone())
            };
            if brushedit::has_disp(&text) {
                return Err("Рельеф меняют кистью «Рельеф», не размерами".into());
            }
            let (from, to) = crate::reshape::resized(&text, size).ok_or("Размер: каждая сторона — хотя бы 1 ед.")?;
            let out = {
                let mut ed = world.resource_mut::<Editor>();
                crate::reshape::move_corners(&text, &from, &to, || ed.doc.alloc_id())
            };
            let out = out.map_err(|e| format!("Размер так не поменять: {}", e.text()))?;
            let (ids, parts) = apply_hand_edit(world, "Размер блока", vec![(id, Some(out), owner)], &[id])?;
            select(world, ids.clone(), false, Some(ids[0]), None);
            Ok(with_release(info(world)?, parts))
        }
        "resize_all" => {
            // several blocks as one, along the map's axes: the middle and the bottom of their box stay
            let size = r.size.ok_or("resize_all: give size [width, depth, height]")?.map(f64::round);
            let ids: Vec<u64> = r.ids.clone().unwrap_or_else(|| world.resource::<BrushSel>().ids.iter().copied().collect());
            if ids.is_empty() {
                return Err("Сначала выберите блоки".into());
            }
            let olds: Vec<(u64, String, SolidOwner)> = {
                let ed = world.resource::<Editor>();
                ids.iter()
                    .map(|id| match (ed.doc.solid(*id), ed.doc.solid_owner(*id)) {
                        (Some(t), Some(o)) => Ok((*id, t.to_string(), o.clone())),
                        _ => Err(format!("{id}: no such brush")),
                    })
                    .collect::<Result<_, String>>()?
            };
            if olds.iter().any(|o| brushedit::has_disp(&o.1)) {
                return Err("Рельеф меняют кистью «Рельеф», не размерами".into());
            }
            let all: Vec<[f64; 3]> = olds.iter().flat_map(|o| crate::reshape::corners(&o.1)).collect();
            let lo = [0, 1, 2].map(|k| all.iter().fold(f64::MAX, |a, p| a.min(p[k])));
            let hi = [0, 1, 2].map(|k| all.iter().fold(f64::MIN, |a, p| a.max(p[k])));
            let cur = [0, 1, 2].map(|k| hi[k] - lo[k]);
            if all.is_empty() || (0..3).any(|k| cur[k] < 0.01 || size[k] < 1.0) {
                return Err("Размер: каждая сторона — хотя бы 1 ед.".into());
            }
            if (0..3).all(|k| (size[k] - cur[k]).abs() < 0.5) {
                return info(world);
            }
            // as «resize» does for one block: whole sides, the new low edge rounded once
            let lo2 = [((lo[0] + hi[0]) / 2.0 - size[0] / 2.0).round(), ((lo[1] + hi[1]) / 2.0 - size[1] / 2.0).round(), lo[2]];
            let k = [0, 1, 2].map(|i| size[i] / cur[i]);
            let map = |p: [f64; 3]| [0, 1, 2].map(|i| ((lo2[i] + (p[i] - lo[i]) * k[i]) * 1000.0).round() / 1000.0);
            // all the pieces of one outline or round block: its keys can say the new size
            let whole: Option<Vec<(String, String)>> = {
                let ed = world.resource::<Editor>();
                let e = olds[0].2.entity().filter(|e| olds.iter().all(|o| o.2.entity() == Some(*e)));
                e.filter(|e| {
                    let mine: BTreeSet<u64> = ed.doc.solids().filter(|(_, so)| so.entity() == Some(*e)).map(|(s, _)| s).collect();
                    mine == ids.iter().copied().collect::<BTreeSet<u64>>()
                })
                .map(|_| ed.doc.owner_kv(&olds[0].2).unwrap_or_default())
                .filter(|kv| crate::roundblock::shaped(kv))
            };
            let texts: Vec<&str> = olds.iter().map(|o| o.1.as_str()).collect();
            if let Some(kv) = &whole {
                if let Some(rec) = crate::polyblock::recipe_of(kv).filter(|rec| rec.frame.is_none() && crate::polyblock::fits(rec, &texts)) {
                    let from: Vec<[f64; 3]> = rec.pts.iter().map(|q| map([q[0], q[1], rec.z0])).collect();
                    let h = ((rec.z1 - rec.z0) * k[2]).round();
                    let mut v = op(world, BrushReq { op: "outline_edit".into(), brush: Some(ids[0]), from: Some(from), dist: Some(h), ..Default::default() })?;
                    v["kept"] = json!("outline");
                    return Ok(v);
                }
                if let Some(rec) = crate::roundblock::recipe_of(kv).filter(|rec| crate::roundblock::fits(rec, &texts)) {
                    let f = &rec.frame;
                    let upright = f.n[2] > 0.999;
                    let swap = f.u[1].abs() > 0.999;
                    let (kx, ky) = if swap { (k[1], k[0]) } else { (k[0], k[1]) };
                    let mut n = rec.clone();
                    n.r = [rec.r[0] * kx, rec.r[1] * ky];
                    n.h = (rec.h * k[2]).round();
                    let o = map(f.o);
                    n.frame.o = if rec.kind == crate::roundblock::Kind::Pipe { o.map(|x| x.round() + 0.0) } else { o };
                    let round_ok = rec.kind == crate::roundblock::Kind::Pipe || (n.r[0] - n.r[1]).abs() < 0.5;
                    if upright && (swap || f.u[0].abs() > 0.999) && round_ok && n.solids("X", || 0).is_ok() {
                        let olds2: Vec<(u64, String)> = olds.iter().map(|o| (o.0, o.1.clone())).collect();
                        let done = round_rebuild(world, &olds[0].2, &olds2, &n, "Размер блока")?;
                        select(world, done.clone(), false, done.first().copied(), None);
                        let mut v = info(world)?;
                        v["pieces"] = json!(done);
                        v["kept"] = json!("round");
                        return Ok(v);
                    }
                }
            }
            // the planes themselves scaled: a face stays flat under it, where moved corners rounded apart
            // could bend one (a dome's tiles); the textures keep their axes
            let m = brushedit::Rigid { r: [[k[0], 0.0, 0.0], [0.0, k[1], 0.0], [0.0, 0.0, k[2]]], t: [0, 1, 2].map(|i| lo2[i] - lo[i] * k[i]), lock: false };
            let solids: Vec<SolidChange> = olds.iter().map(|(id, t, o)| (*id, Some(brushedit::transform(t, &m)), o.clone())).collect();
            if solids.iter().any(|s| s.1.as_deref().is_none_or(|t| brushedit::face_count(t) < 4)) {
                return Err("Размер так не поменять: один из кусков стал бы плоским".into());
            }
            let (kept, parts) = apply_hand_edit(world, "Размер блоков", solids, &ids)?;
            select(world, kept, false, None, None);
            let mut v = with_release(info(world)?, parts);
            if whole.is_some() && parts == 0 {
                v["notice"] = json!("Такой размер числами формы не записать: она стала обычными блоками");
            }
            v["kept"] = json!("plain");
            Ok(v)
        }
        "corners_move" => {
            let (Some(id), Some(from), Some(to)) = (r.brush, r.from, r.to) else { return Err("corners_move: give brush, from and to".into()) };
            if from.len() != to.len() || from.is_empty() {
                return Err("corners_move: from and to differ in length".into());
            }
            let (text, owner) = {
                let ed = world.resource::<Editor>();
                let (Some(t), Some(o)) = (ed.doc.solid(id), ed.doc.solid_owner(id)) else { return Err(format!("{id}: no such brush")) };
                (t.to_string(), o.clone())
            };
            let out = {
                let mut ed = world.resource_mut::<Editor>();
                crate::reshape::move_corners(&text, &from, &to, || ed.doc.alloc_id())
            };
            let out = out.map_err(|e| crate::refusal::corner(&e))?;
            let (ids, parts) = apply_hand_edit(world, "Вершины блока", vec![(id, Some(out), owner)], &[id])?;
            select(world, ids.clone(), false, Some(ids[0]), None);
            Ok(with_release(info(world)?, parts))
        }
        "close_gap" => {
            let Some(id) = r.brush else { return Err("close_gap: give brush".into()) };
            let gaps = crate::gaps::current(world);
            let Some(g) = crate::gaps::widest(&gaps, id).cloned() else { return Err("У этой плиты щели нет: она уже стоит вплотную".into()) };
            let (text, owner) = {
                let ed = world.resource::<Editor>();
                let (Some(t), Some(o)) = (ed.doc.solid(id), ed.doc.solid_owner(id)) else { return Err(format!("{id}: no such brush")) };
                (t.to_string(), o.clone())
            };
            // an edge made of several near-parallel sides (a floor cut from an outline) goes out whole
            if brushedit::facing(&text, g.normal()).len() > 1 {
                let Some(out) = brushedit::push_out(&text, g.normal(), g.width) else { return Err(crate::refusal::LOST_SIDE.into()) };
                let (ids, parts) = apply_hand_edit(world, "Грань блока", vec![(id, Some(out), owner)], &[id])?;
                select(world, ids.clone(), false, Some(ids[0]), None);
                return Ok(with_release(info(world)?, parts));
            }
            op(world, BrushReq { op: "face_move".into(), brush: Some(id), normal: Some(g.normal()), dist: Some(g.width), ..Default::default() })
        }
        "face_move" | "face_toward" => {
            let (Some(id), Some(dist)) = (r.brush, r.dist) else { return Err(format!("{}: give brush and dist", r.op)) };
            let side = match (r.side, r.normal) {
                (Some(s), _) => s,
                (None, Some(n)) => {
                    let ed = world.resource::<Editor>();
                    let solid = ed.doc.solid(id).and_then(brushedit::parse).ok_or_else(|| format!("{id}: no such brush"))?;
                    let (faces, _) = crate::brush::solid_faces(&solid);
                    let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt().max(1e-9);
                    faces
                        .iter()
                        .find(|f| (f.normal[0] * n[0] + f.normal[1] * n[1] + f.normal[2] * n[2]) / l > 0.999)
                        .map(|f| f.side_index)
                        .ok_or("С этой стороны у блока нет прямой грани: косую грань двигают в 3D, ручкой на ней")?
                }
                _ => return Err("face_move: give side or normal".into()),
            };
            if dist.abs() < 1e-6 {
                return info(world);
            }
            let (text, owner) = {
                let ed = world.resource::<Editor>();
                let (Some(t), Some(o)) = (ed.doc.solid(id), ed.doc.solid_owner(id)) else { return Err(format!("{id}: no such brush")) };
                (t.to_string(), o.clone())
            };
            if brushedit::has_disp(&text) {
                return Err(format!("{id}: ground patches are shaped with «Рельеф»"));
            }
            // a wall's top, faces and free ends are its measurements: the recipe takes them and the part stays
            if let Some((ent, set)) = crate::build::edit::face_set(world, id, side, dist) {
                let v = crate::build::op(world, crate::build::HouseReq { op: "edit".into(), ent: Some(ent), set: Some(set), ..Default::default() })?;
                let new = v.get("ent").and_then(|x| x.as_u64()).unwrap_or(ent);
                let ids: Vec<u64> = world.resource::<crate::build::BuiltCache>().parts.iter().find(|f| f.ent == new).map(|f| f.solids.clone()).unwrap_or_default();
                if !ids.is_empty() {
                    select(world, ids.clone(), false, Some(ids[0]), None);
                }
                let mut v = info(world)?;
                v["part"] = json!(new);
                return Ok(v);
            }
            if let Some(why) = crate::refusal::face(&text, side, dist) {
                return Err(why.into());
            }
            let Some(out) = brushedit::move_face(&text, side, dist) else { return Err(crate::refusal::LOST_SIDE.into()) };
            let thin = crate::refusal::thin_after(&text, side, dist);
            let (ids, parts) = apply_hand_edit(world, "Грань блока", vec![(id, Some(out), owner)], &[id])?;
            select(world, ids.clone(), false, Some(ids[0]), None);
            let mut v = with_release(info(world)?, parts);
            if let Some(w) = thin.filter(|_| v.get("notice").is_none() && crate::refusal::first_thin_warning()) {
                v["notice"] = json!(w);
            }
            Ok(v)
        }
        "duplicate" => {
            let whole = with_pairs(world, world.resource::<BrushSel>().ids.iter().copied());
            world.resource_mut::<BrushSel>().ids.extend(whole);
            let d = match r.delta {
                Some(d) => d,
                None => {
                    let (lo, hi) = {
                        let v = world.resource::<BrushView>();
                        (v.lo, v.hi)
                    };
                    let (a, b) = (Vec3::from_array(crate::scene::to_bevy32([lo[0] as f32, lo[1] as f32, lo[2] as f32])), Vec3::from_array(crate::scene::to_bevy32([hi[0] as f32, hi[1] as f32, hi[2] as f32])));
                    let (mut lo, mut hi) = (a.min(b), a.max(b));
                    if let (Some(sel), Some(ents)) = (world.get_resource::<Selection>(), world.get_resource::<Ents>()) {
                        for id in &sel.ids {
                            if let Some(p) = ents.pick.get(id) {
                                lo = lo.min(p.lo);
                                hi = hi.max(p.hi);
                            }
                        }
                    }
                    crate::actions::beside_offset(world, lo, hi).map(|x| x as f64)
                }
            };
            // «Ещё так же» and the ring copy by a turn as well
            let m = match r.r {
                Some(rr) => Rigid { r: rr, t: r.t.unwrap_or([0.0; 3]), lock: true },
                None => Rigid::translate(d),
            };
            let (mut solids, mut ents) = moved_states(world, &m);
            {
                let doc = &world.resource::<Editor>().doc;
                let have: HashSet<u64> = ents.iter().map(|e| e.0).collect();
                let partial: HashSet<u64> = crate::rope::ropes(doc).into_iter().filter(|r| !r.ids.iter().all(|i| have.contains(i))).flat_map(|r| r.ids).collect();
                ents.retain(|e| !partial.contains(&e.0));
            }
            let counted = {
                let ed = world.resource::<Editor>();
                let ix = crate::mech::index(&ed.doc, 0);
                solids.iter().filter_map(|s| s.2.entity()).chain(ents.iter().map(|e| e.0)).any(|id| !crate::mechcount::counts_for(&ix, id).is_empty())
            };
            let picked: BTreeSet<u64> = world.resource::<BrushSel>().ids.clone();
            let picked_ents: BTreeSet<u64> = world.get_resource::<Selection>().map(|s| s.ids.clone()).unwrap_or_default();
            let mut new_sel_ents: Vec<u64> = Vec::new();
            let olds: Vec<u64> = solids.iter().map(|s| s.0).collect();
            let mut new_ids = Vec::new();
            let mut new_owner: HashMap<u64, SolidOwner> = HashMap::new();
            let mut names = crate::mech::Names::of(&world.resource::<Editor>().doc);
            // things sharing a name keep sharing one in the copy: a button driving four lamps drives all four copies
            let mut shared: HashMap<String, (String, Option<String>)> = HashMap::new();
            let mut rename = |names: &mut crate::mech::Names, h: &mut crate::doc::Head| {
                let Some(old) = h.get("targetname").filter(|n| !n.is_empty()).map(str::to_ascii_lowercase) else { return };
                if let Some((t, plain)) = shared.get(&old) {
                    h.set("targetname", t.clone());
                    if let Some(p) = plain {
                        h.set(crate::mech::NAME_KEY, p.clone());
                    }
                    return;
                }
                names.fresh_copy(h);
                shared.insert(old, (h.get("targetname").unwrap_or("").to_string(), h.get(crate::mech::NAME_KEY).map(str::to_string)));
            };
            let mut linked = false;
            let mut tilted = false;
            let mut aimed = false;
            {
                let mut ed = world.resource_mut::<Editor>();
                for (_, t, o) in solids.iter_mut() {
                    let Some(text) = t.take() else { continue };
                    let (fresh, first) = brushedit::renumber(&text, || ed.doc.alloc_id());
                    *t = Some(fresh);
                    new_ids.push(first);
                    *o = match o.clone() {
                        SolidOwner::World => SolidOwner::World,
                        own => {
                            let src = own.entity().unwrap();
                            if !new_owner.contains_key(&src) {
                                let id = ed.doc.alloc_id();
                                let copy = match ed.doc.copy_owner(&own, id) {
                                    SolidOwner::New { id, kv, conn } => {
                                        // the copy is a thing of its own: its keys stand where it does, under a name
                                        // of its own; what it does stays (a second button for the same door)
                                        let mut h = crate::doc::Head { kv, conn };
                                        if !crate::modeldoor::is_controller(&h) {
                                            tilted |= crate::mech::carry_keys(&mut h, &m);
                                        }
                                        rename(&mut names, &mut h);
                                        linked |= !h.conn.is_empty();
                                        SolidOwner::New { id, kv: h.kv, conn: h.conn }
                                    }
                                    other => other,
                                };
                                new_owner.insert(src, copy);
                            }
                            new_owner[&src].clone()
                        }
                    };
                }
                // named things copied along get names of their own; ladders and their step-offs name theirs
                // themselves (ladder::follow)
                let mut point_heads: Vec<(u64, crate::doc::Head)> = Vec::new();
                for (src, e) in ents.iter_mut() {
                    let Some(x) = e.as_mut() else { continue };
                    let c = x.class().to_ascii_lowercase();
                    if c == "func_useableladder" || c == "info_ladder_dismount" || crate::rope::is_node(x) || x.get("targetname").is_none_or(|n| n.is_empty()) {
                        continue;
                    }
                    let mut h = crate::doc::Head { kv: std::mem::take(&mut x.kv), conn: x.conn() };
                    rename(&mut names, &mut h);
                    x.kv = h.kv.clone();
                    point_heads.push((*src, h));
                }
                // a button copied with its door opens the copied door
                let mut heads: Vec<(u64, crate::doc::Head)> = new_owner.iter().filter_map(|(src, o)| match o {
                    SolidOwner::New { kv, conn, .. } => Some((*src, crate::doc::Head { kv: kv.clone(), conn: conn.clone() })),
                    _ => None,
                }).collect();
                heads.extend(point_heads);
                let map = crate::mech::copied_names(&ed.doc, &heads.iter().map(|(s, h)| (*s, h)).collect::<Vec<_>>());
                if !map.is_empty() {
                    let (nl, sep) = (ed.doc.line_break(), ed.doc.output_sep());
                    for o in new_owner.values_mut() {
                        if let SolidOwner::New { conn, kv, .. } = o {
                            let now = crate::mech::retarget(conn, &map, nl, sep);
                            aimed |= now != *conn;
                            *conn = now;
                            crate::mech::retarget_keys(kv, &map);
                        }
                    }
                    for (_, _, o) in solids.iter_mut() {
                        if let Some(src) = new_owner.iter().find(|(_, n)| matches!((n, &*o), (SolidOwner::New { id: a, .. }, SolidOwner::New { id: b, .. }) if a == b)).map(|(s, _)| *s) {
                            *o = new_owner[&src].clone();
                        }
                    }
                    for (_, e) in ents.iter_mut() {
                        let Some(x) = e.as_mut().filter(|x| !crate::rope::is_node(x)) else { continue };
                        let conn = x.conn();
                        if !conn.is_empty() {
                            let now = crate::mech::retarget(&conn, &map, nl, sep);
                            aimed |= now != conn;
                            x.set_conn(&now);
                        }
                        crate::mech::retarget_keys(&mut x.kv, &map);
                    }
                }
                let mut things: HashMap<u64, crate::rope::Copied> = HashMap::new();
                for (src, o) in &new_owner {
                    if let SolidOwner::New { id, kv, .. } = o {
                        let was = ed.doc.head(*src).and_then(|h| h.get("targetname").map(str::to_string));
                        let name = kv.iter().find(|(k, _)| k.eq_ignore_ascii_case("targetname")).map(|(_, v)| v.clone());
                        things.insert(*src, crate::rope::Copied { id: *id, was, name });
                    }
                }
                for (id, e) in ents.iter_mut() {
                    let src = *id;
                    *id = ed.doc.alloc_id();
                    if picked_ents.contains(&src) {
                        new_sel_ents.push(*id);
                    }
                    *e = e.take().map(|x| editor::clone_for_copy(&x));
                    if let Some(x) = e.as_ref().filter(|x| !crate::rope::is_node(x)) {
                        let was = ed.doc.get(src).and_then(|o| o.get("targetname").map(str::to_string));
                        things.insert(src, crate::rope::Copied { id: *id, was, name: x.get("targetname").map(str::to_string) });
                    }
                }
                crate::rope::copied(&ed.doc, &mut ents, &things);
            }
            let solids: Vec<(u64, Option<String>, SolidOwner)> = solids.into_iter().zip(new_ids.iter()).map(|((_, t, o), id)| (*id, t, o)).collect();
            // an overlay copied along lies on the copied faces; one with none of its faces copied is not copied
            let ents: Vec<(u64, Option<Ent>)> = {
                let ed = world.resource::<Editor>();
                let pairs: Vec<(u64, &str)> = olds.iter().zip(&solids).filter_map(|(o, (_, t, _))| t.as_deref().map(|t| (*o, t))).collect();
                let map = side_map(ed, &pairs);
                ents.into_iter().filter_map(|(id, e)| match e {
                    Some(mut x) if crate::carry::is_overlay(&x) => crate::carry::remap_overlay(&mut x, &map).then_some((id, Some(x))),
                    other => Some((id, other)),
                }).collect()
            };
            let copied_blocks = solids.len();
            {
                let doc = &world.resource::<Editor>().doc;
                crate::objhist::copied(olds.iter().zip(&solids).map(|(o, (n, _, _))| (crate::objhist::Key::S(*n), crate::objhist::thing_name(doc, crate::objhist::Key::S(*o)))).collect::<Vec<_>>());
            }
            let (solids, ents, _, _) = crate::build::follow::follow(world, Some(&m), solids, ents);
            editor::apply_mixed(world, "Копия блоков", ents.clone(), solids)?;
            // the copy of the selection is selected; the copies of the blocks carried along are carried by it
            let (sel_new, carried_new): (Vec<u64>, Vec<u64>) = {
                let mut a = Vec::new();
                let mut c = Vec::new();
                for (old, new) in olds.iter().zip(&new_ids).take(copied_blocks) {
                    if picked.contains(old) { a.push(*new) } else { c.push(*new) }
                }
                (a, c)
            };
            select(world, sel_new.clone(), false, sel_new.first().copied(), None);
            if !new_sel_ents.is_empty() {
                world.resource_mut::<Selection>().ids = new_sel_ents.iter().copied().collect();
            }
            if let Some((lo, hi)) = world.resource::<Brushes>().bounds(&sel_new.iter().copied().collect()) {
                crate::repeat::copied_brushes(&sel_new, m, [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, (lo[2] + hi[2]) / 2.0]);
            }
            let (rev, world_mark) = {
                let ed = world.resource::<Editor>();
                (ed.revision, ed.doc.peek_id())
            };
            {
                // the copy carries the copies of the things, not the originals it now stands on
                let mut s = world.resource_mut::<BrushSel>();
                s.carried = ents.iter().filter(|(_, e)| !e.as_ref().is_some_and(crate::rope::is_node)).map(|(id, _)| *id).collect();
                s.carried_solids = carried_new;
                s.carried_key = Some((s.ids.iter().copied().collect(), s.take_along));
                s.carried_rev = rev;
                s.carried_mark = world_mark;
                s.doubtful.clear();
            }
            let mut v = info(world)?;
            v["copies"] = json!(sel_new.len());
            v["carried_copies"] = json!(ents.len());
            v["carried_block_copies"] = json!(new_ids.len() - sel_new.len());
            if counted {
                v["notice"] = json!(crate::mechcount::COPY_NOTE);
            } else if tilted {
                v["notice"] = json!(crate::mech::TILT_NOTICE);
            } else if aimed {
                v["notice"] = json!("Копии связаны между собой, как оригиналы: скопированная кнопка открывает скопированную дверь, а не старую. У копий свои имена");
            } else if linked {
                v["notice"] = json!("Копия делает то же, что и оригинал; у неё своё имя, и то, что было направлено на оригинал, её не касается");
            }
            Ok(v)
        }
        "delete" => {
            if world.resource::<BrushSel>().ids.is_empty() {
                return Err("no brushes selected".into());
            }
            // a piece of a road or a river goes with the whole of it and its record
            let owners = crate::shape::owners(world.resource::<Editor>(), &world.resource::<BrushSel>().ids);
            if !owners.is_empty() {
                let mut s = world.resource_mut::<BrushSel>();
                for (_, own) in &owners {
                    s.ids.extend(own.iter().copied());
                }
            }
            let ids = world.resource::<BrushSel>().ids.clone();
            // from the interface, nothing beyond the selected blocks goes before the person is told how much
            if r.on.is_none() && r.ask == Some(true) {
                let all = delete_plan(world, true);
                let only = delete_plan(world, false);
                // the plinth under a wall is the wall's own, not something more to ask about
                let own: HashSet<u64> = ids.iter().copied().chain(plinths_of_sel(world)).collect();
                let sel_ents: HashSet<u64> = world.get_resource::<Selection>().map(|s| s.ids.iter().copied().collect()).unwrap_or_default();
                let ed = world.resource::<Editor>();
                let door_models: HashSet<u64> = ids.iter().filter_map(|sid| crate::modeldoor::model_of_solid(&ed.doc, *sid)).collect();
                // only what is removed counts: a built wall written again round a deleted part stays
                let extra = |p: &DeletePlan| p.1.iter().filter(|e| e.1.is_none() && !sel_ents.contains(&e.0) && !door_models.contains(&e.0) && !owners.iter().any(|o| o.0 == e.0)).count() + things_of(ed, &p.0.iter().filter(|s| s.1.is_none() && !own.contains(&s.0)).map(|s| s.0).collect::<Vec<_>>());
                let (a, o) = (extra(&all), extra(&only));
                if a > 0 || o > 0 {
                    world.resource_mut::<BrushSel>().ask_delete = Some((ids.len(), a, o));
                    world.resource_mut::<Brushes>().rev += 1;
                    let mut v = info(world)?;
                    v["asked"] = json!(true);
                    return Ok(v);
                }
            }
            world.resource_mut::<BrushSel>().ask_delete = None;
            let (mut solids, mut ents) = delete_plan(world, r.on != Some(false));
            // cut text taken away gives its block the face back, in the same step
            let gone: Vec<u64> = solids.iter().filter(|s| s.1.is_none()).map(|s| s.0).collect();
            for c in text_restores(world, &gone) {
                solids.retain(|s| s.0 != c.0);
                solids.push(c);
            }
            let n = ids.len();
            let blocks = solids.len();
            // an outline block that loses some of its pieces is no longer the block its outline makes
            let outlines: BTreeSet<u64> = {
                let ed = world.resource::<Editor>();
                solids
                    .iter()
                    .filter(|s| s.1.is_none())
                    .filter_map(|s| ed.doc.solid_owner(s.0))
                    .filter_map(|o| o.entity().filter(|_| ed.doc.owner_kv(o).is_some_and(|kv| crate::roundblock::shaped(&kv))))
                    .collect()
            };
            for (rid, _) in &owners {
                if !ents.iter().any(|e| e.0 == *rid) {
                    ents.push((*rid, None));
                }
            }
            editor::apply_mixed(world, "Удалить блоки", ents.clone(), solids)?;
            let heads: Vec<_> = {
                let ed = world.resource::<Editor>();
                outlines
                    .iter()
                    .filter(|e| ed.doc.solids().any(|(_, o)| o.entity() == Some(**e)))
                    .filter_map(|e| {
                        let before = ed.doc.head(*e)?;
                        let mut h = before.clone();
                        crate::roundblock::make_plain(&mut h);
                        Some((*e, before, h))
                    })
                    .collect()
            };
            if !heads.is_empty() {
                editor::join_heads(world, heads)?;
            }
            crate::mechcount::tidy(world)?;
            select(world, vec![], false, None, None);
            Ok(json!({"deleted": n, "carried_deleted": ents.len(), "carried_blocks_deleted": blocks.saturating_sub(n)}))
        }
        "ask_cancel" => {
            world.resource_mut::<BrushSel>().ask_delete = None;
            world.resource_mut::<Brushes>().rev += 1;
            info(world)
        }
        "hide" => {
            let ids: Vec<u64> = match &r.ids {
                Some(v) => v.iter().copied().filter(|id| world.resource::<Brushes>().info.contains_key(id)).collect(),
                None => world.resource::<BrushSel>().ids.iter().copied().collect(),
            };
            {
                let mut b = world.resource_mut::<Brushes>();
                b.hidden.extend(ids.iter().copied());
                bvh_touch(&mut b, ids.iter().copied());
                b.rev += 1;
            }
            unchunk(&mut world.resource_mut::<Brushes>(), &ids);
            for id in &ids {
                respawn(world, *id);
            }
            if r.ids.is_none() {
                let extra_ents: Vec<u64> = world.get_resource::<Selection>().map(|s| s.ids.iter().copied().collect()).unwrap_or_default();
                for id in &extra_ents {
                    world.resource_mut::<ViewState>().hidden.insert(*id);
                    if let Some(root) = world.resource::<Ents>().roots.get(id).copied() {
                        world.entity_mut(root).insert(Visibility::Hidden);
                    }
                    world.resource_mut::<Selection>().ids.remove(id);
                }
            }
            select(world, vec![], false, None, None);
            refresh_boxes(world);
            Ok(json!({"hidden": world.resource::<Brushes>().hidden.len()}))
        }
        "show" => {
            let want = r.ids.clone().unwrap_or_default();
            let ids: Vec<u64> = {
                let mut b = world.resource_mut::<Brushes>();
                let ids: Vec<u64> = want.into_iter().filter(|id| b.hidden.remove(id)).collect();
                bvh_touch(&mut b, ids.iter().copied());
                b.rev += 1;
                ids
            };
            for id in &ids {
                respawn(world, *id);
            }
            refresh_boxes(world);
            Ok(json!({"shown": ids.len()}))
        }
        "show_all" => {
            let ids: Vec<u64> = world.resource_mut::<Brushes>().hidden.drain().collect();
            {
                let mut b = world.resource_mut::<Brushes>();
                bvh_touch(&mut b, ids.iter().copied());
                b.rev += 1;
            }
            for id in &ids {
                respawn(world, *id);
            }
            refresh_boxes(world);
            Ok(json!({"shown": ids.len()}))
        }
        "ground" => {
            if let Some(ids) = r.ids {
                select(world, ids, false, None, None);
            }
            let ids: BTreeSet<u64> = world.resource::<BrushSel>().ids.clone();
            let (bottom, ground) = {
                let b = world.resource::<Brushes>();
                let (lo, hi) = b.bounds(&ids).ok_or("no brushes selected")?;
                let skip: HashSet<u64> = ids.iter().copied().collect();
                let (from, reach) = Brushes::probe_from(lo, hi);
                let mut g = f64::MIN;
                for id in &ids {
                    let i = &b.info[id];
                    if i.geo.lo[2] > lo[2] + 8.0 || i.geo.tools {
                        continue;
                    }
                    for fx in [0.1, 0.5, 0.9] {
                        for fy in [0.1, 0.5, 0.9] {
                            let x = i.geo.lo[0] + (i.geo.hi[0] - i.geo.lo[0]) * fx;
                            let y = i.geo.lo[1] + (i.geo.hi[1] - i.geo.lo[1]) * fy;
                            if let Some(z) = b.ground_z(x, y, from, reach, &skip) {
                                g = g.max(z);
                            }
                        }
                    }
                }
                if g == f64::MIN {
                    return Err("no ground under the brushes".into());
                }
                (lo[2], g)
            };
            let dz = (ground - bottom).round();
            let mut v = commit(world, "Поставить постройку на землю", &Rigid::translate([0.0, 0.0, dz]))?;
            v["dz"] = json!(dz);
            Ok(v)
        }
        "stale_forget" => {
            let rec = r.rec.ok_or("rec")?;
            let st = world.resource::<Brushes>().stale.iter().find(|s| s.id == rec).cloned().ok_or_else(|| format!("{rec}: not a stale record"))?;
            let keys = if keyed(&st.op) { st.missing.iter().map(|m| format!("{rec}:{}", m.hash)).collect() } else { vec![rec.clone()] };
            editor::queue_forget(world, "Забыть правку блока", keys, false);
            world.resource_mut::<Brushes>().rev += 1;
            info(world)
        }
        "stale_apply" => {
            let rec = r.rec.ok_or("rec")?;
            let st = world.resource::<Brushes>().stale.iter().find(|s| s.id == rec).cloned().ok_or_else(|| format!("{rec}: not a stale record"))?;
            let mut solids: Vec<(u64, Option<String>, SolidOwner)> = Vec::new();
            let mut forget = Vec::new();
            match st.op.as_str() {
                "disp_edit" => {
                    let (id, t, o) = crate::disp_stale::apply(world, &st)?;
                    solids.push((id, Some(t), o));
                    // a record no side of which lay on is replaced by the one this save makes from the new shape;
                    // a partly laid one is kept and rebased side by side
                    if !st.partial {
                        forget.push(rec.clone());
                    }
                }
                "replace_solid" | "add_solid" => {
                    let sides = st.solid.as_ref().ok_or("the record has no brush to put back")?;
                    let n = sides.get("sides").and_then(|s| s.as_array()).map(|a| a.len()).unwrap_or(0);
                    let mut ed = world.resource_mut::<Editor>();
                    let sid = ed.doc.alloc_id();
                    let side_ids: Vec<u64> = (0..n).map(|_| ed.doc.alloc_id()).collect();
                    let nl = ed.doc.line_break();
                    let t = solid_from_sides(sides, sid, &side_ids, nl).ok_or("bad brush in the record")?;
                    solids.push((sid, Some(t), SolidOwner::World));
                    forget.push(rec.clone());
                }
                _ => {
                    let b = world.resource::<Brushes>();
                    let ed = world.resource::<Editor>();
                    let mut taken = HashSet::new();
                    let m = st.transform.map(|t| t.rigid());
                    for miss in &st.missing {
                        let Some(c) = candidate(b, miss, &taken) else { continue };
                        taken.insert(c);
                        let (Some(t), Some(o)) = (ed.doc.solid(c), ed.doc.solid_owner(c)) else { continue };
                        let new = match &m {
                            Some(m) => Some(brushedit::transform(t, m)),
                            None => None,
                        };
                        solids.push((c, new, o.clone()));
                        forget.push(if keyed(&st.op) { format!("{rec}:{}", miss.hash) } else { rec.clone() });
                    }
                }
            }
            if solids.is_empty() {
                return Err("nothing like the missing brushes is near their last place".into());
            }
            let n = solids.len();
            let label = if st.op == "disp_edit" { "Наложить рельеф из правки" } else { "Применить правку блока" };
            // as any hand edit: a piece of an outline or round block moved this way leaves its recipe behind
            let ids: Vec<u64> = solids.iter().filter(|s| s.1.is_some()).map(|s| s.0).collect();
            apply_hand_edit(world, label, solids, &ids)?;
            // one step: undoing the move also takes back dropping the old record
            editor::queue_forget(world, label, forget, true);
            world.resource_mut::<Brushes>().rev += 1;
            let mut v = info(world)?;
            v["applied"] = json!(n);
            Ok(v)
        }
        "info" => info(world),
        other => Err(format!("unknown brush op {other}")),
    }
}

/// The brush selection and problems, as the control port reports them.
pub fn info(world: &mut World) -> ActionResult {
    refresh_view(world);
    let v = world.resource::<BrushView>().clone();
    let s = world.resource::<BrushSel>();
    let b = world.resource::<Brushes>();
    let ids: Vec<u64> = s.ids.iter().copied().collect();
    let rest = v.count.saturating_sub(v.whole.iter().map(|w| w.1).sum::<usize>());
    Ok(json!({
        "selected": v.count,
        "whole": v.whole.iter().map(|(n, k)| json!({"what": n, "pieces": k})).collect::<Vec<_>>(),
        "whole_title": (!v.whole.is_empty()).then(|| whole_title(&v.whole, rest)),
        "ids": if ids.len() <= 256 { json!(ids) } else { json!(ids[..256]) },
        "structure": v.structure,
        "reach": v.reach.map(|r| if REACH[r].is_finite() { json!(REACH[r]) } else { json!("all") }),
        "take_along": v.take_along,
        "carried": v.carried,
        "carried_ids": s.carried.iter().take(64).collect::<Vec<_>>(),
        "name": v.name,
        "bounds": [v.lo, v.hi],
        "materials": v.mats.iter().take(6).map(|(m, n)| json!([m, n])).collect::<Vec<_>>(),
        "owners": v.owners,
        "height": v.height.map(|h| json!({"min": h.min, "max": h.max, "text": h.text()})),
        "gaps": v.gaps.iter().map(|g| json!({"plate": g.plate, "other": g.other, "side": g.side, "width": g.width, "at": g.at, "text": gap_text(g)})).collect::<Vec<_>>(),
        "names": v.names.iter().map(|(n, f, t)| json!({"name": n, "found": f, "total": t})).collect::<Vec<_>>(),
        "problems": v.problems.iter().map(|p| json!({"kind": format!("{:?}", p.kind), "key": p.key, "text": p.text, "at": p.at, "can_apply": p.can_apply, "ids": p.ids.len()})).collect::<Vec<_>>(),
        "hidden": v.hidden,
        "forget": world.resource::<Editor>().forget,
        "detached": b.detached.len(),
        "brushes": b.info.len(),
        "split_next": v.split_next,
        "built": v.built,
        "released": v.released,
        "cutter": v.cutter,
        "join": v.join.as_ref().map(|j| json!({"giver": j.giver, "overlap": j.overlap, "edges": j.edges.len(), "reach": j.reach.len()})),
        "strip_edges": v.edges.iter().map(|e| json!({"length": e.length(), "depth": e.depth, "pts": e.pts.len(), "a": e.pts.first(), "b": e.pts.last()})).collect::<Vec<_>>(),
        "holes": v.holes,
        "hole_kinds": v.holes.iter().map(|h| v.hole_kind(&h.0)).collect::<Vec<_>>(),
        "cuts": v.cuts,
        "hollowed": v.hollowed,
        "hollow_flash": world.get_resource::<HollowFlash>().filter(|f| f.live()).map(|f| f.boxes.len()),
        "turn_step": world.get_resource::<crate::settings::Settings>().map(|s| s.block_turn),
        "turn_pivot": turn_pivot(world),
        "off_turn": v.off_turn,
        "own": v.own.map(|(yaw, size)| json!({"turn": yaw, "size": size})),
        "carried_solids": v.carried_solids,
        "carried_solid_ids": s.carried_solids.iter().take(64).collect::<Vec<_>>(),
        "doubtful_ids": s.doubtful.iter().take(64).collect::<Vec<_>>(),
        "carried_ms": s.carried_ms,
        "ask_delete": v.ask_delete,
    }))
}

/// Records to drop, passed to `edits.py save`; cleared once the save went through.
/// Puts back a forget list whose save did not go through.
pub fn restore_forget(world: &mut World, f: Vec<String>) {
    if f.is_empty() {
        return;
    }
    if let Some(mut ed) = world.get_resource_mut::<Editor>() {
        for x in f {
            if !ed.forget.contains(&x) {
                ed.forget.push(x);
            }
        }
    }
    if let Some(mut b) = world.get_resource_mut::<Brushes>() {
        b.rev += 1;
    }
}

pub fn take_forget(world: &mut World) -> Vec<String> {
    let Some(f) = world.get_resource_mut::<Editor>().map(|mut ed| std::mem::take(&mut ed.forget)) else { return vec![] };
    let Some(mut b) = world.get_resource_mut::<Brushes>() else { return f };
    for st in b.stale.iter_mut() {
        st.missing.retain(|m| !f.iter().any(|x| *x == st.id || *x == format!("{}:{}", st.id, m.hash)));
    }
    b.stale.retain(|st| !st.missing.is_empty() && !f.contains(&st.id));
    b.rev += 1;
    f
}

// ------------------------------------------------------------------------------------------ mouse

/// A click that found no point entity: the brush under it. Double click or Ctrl selects its structure.
pub fn click(world: &mut World, o: Vec3, d: Vec3, shift: bool, ctrl: bool) -> bool {
    if !world.contains_resource::<Brushes>() {
        return false;
    }
    let os = to_source(o);
    let ds = to_source(d);
    let hit = world.resource::<Brushes>().pick_ray([os[0] as f64, os[1] as f64, os[2] as f64], [ds[0] as f64, ds[1] as f64, ds[2] as f64]);
    // a displacement or other ground in front of the brush wins
    let ground = world.resource::<Editor>().world_bvh.ray(o, d, 1e7).map(|h| h.t as f64);
    let Some((id, t)) = hit else { return false };
    if ground.is_some_and(|g| g + 1.0 < t) {
        return false;
    }
    // a work mode without blocks does not pick them
    if !crate::modes::brush_ok(world, id) {
        return false;
    }
    let split = world.resource::<BrushSel>().split_next;
    // water is taken as the whole body it belongs to
    if !split && !shift && !ctrl {
        // a thing drawn by points first: its pieces move by its points
        if let Some(ids) = crate::shape::body(world.resource::<Editor>(), id).or_else(|| crate::water::body(world.resource::<Brushes>(), id)) {
            let _ = op(world, BrushReq { op: "select".into(), ids: Some(ids), ..Default::default() });
            return true;
        }
    }
    if split {
        let _ = op(world, BrushReq { op: "split".into(), brush: Some(id), ..Default::default() });
        return true;
    }
    let now = Instant::now();
    let double = world.resource::<BrushSel>().last_click.is_some_and(|(at, last)| last == id && now.duration_since(at).as_secs_f32() < 0.5);
    world.resource_mut::<BrushSel>().last_click = Some((now, id));
    let _ = op(world, BrushReq { op: "select".into(), brush: Some(id), toggle: shift, structure: double || ctrl, ..Default::default() });
    true
}

// ------------------------------------------------------------------------------------------ handles

/// Where the move handles stand for the brush (or mixed brush + entity) selection.
pub fn handle_pivot(world: &World) -> Option<Vec3> {
    let s = world.get_resource::<BrushSel>()?;
    if s.ids.is_empty() {
        return None;
    }
    let v = world.resource::<BrushView>();
    let sel_ents: Vec<u64> = world.get_resource::<Selection>().map(|sel| sel.ids.iter().copied().collect()).unwrap_or_default();
    if !sel_ents.is_empty() {
        let a = Vec3::from_array(to_bevy32([v.lo[0] as f32, v.lo[1] as f32, v.lo[2] as f32]));
        let b = Vec3::from_array(to_bevy32([v.hi[0] as f32, v.hi[1] as f32, v.hi[2] as f32]));
        let (mut lo, mut hi) = (a.min(b), a.max(b));
        if let (Some(ents), Some(view)) = (world.get_resource::<Ents>(), world.get_resource::<ViewState>()) {
            for id in &sel_ents {
                if !view.hidden.contains(id) {
                    if let Some(p) = ents.pick.get(id) {
                        lo = lo.min(p.lo);
                        hi = hi.max(p.hi);
                    }
                }
            }
        }
        return Some(Vec3::new((lo.x + hi.x) * 0.5, lo.y, (lo.z + hi.z) * 0.5));
    }
    // the rings stand on the pivot the turn will really use
    let c = turn_pivot(world).unwrap_or([(v.lo[0] + v.hi[0]) / 2.0, (v.lo[1] + v.hi[1]) / 2.0, v.lo[2]]);
    Some(Vec3::from_array(to_bevy32([c[0] as f32, c[1] as f32, c[2] as f32])))
}

pub fn drag_begin(world: &mut World) {
    let ids = selected_and_carried(world);
    let ents = {
        let roots = &world.resource::<Ents>().roots;
        ids.iter().filter_map(|id| {
            let root = *roots.get(id)?;
            Some((*id, *world.get::<Transform>(root)?))
        }).collect()
    };
    world.resource_mut::<BrushSel>().drag = Some((Transform::IDENTITY, ents));
}

/// The brushes and what they carry shown turned by `rot` about `pivot`, then moved by `t`.
pub fn drag_apply(world: &mut World, pivot: Vec3, rot: Quat, t: Vec3) {
    let Some((_, ents)) = world.resource::<BrushSel>().drag.clone() else { return };
    let delta = Transform { translation: pivot + t - rot * pivot, rotation: rot, scale: Vec3::ONE };
    if let Some(d) = world.resource_mut::<BrushSel>().drag.as_mut() {
        d.0 = delta;
    }
    let roots: Vec<Entity> = {
        let b = world.resource::<Brushes>();
        let s = world.resource::<BrushSel>();
        s.ids.iter().chain(&s.carried_solids).filter_map(|id| b.live.get(id).copied()).collect()
    };
    for e in roots {
        world.entity_mut(e).insert(delta);
    }
    for (id, t0) in ents {
        let Some(&root) = world.resource::<Ents>().roots.get(&id) else { continue };
        if let Some(mut tf) = world.get_mut::<Transform>(root) {
            *tf = delta * t0;
        }
    }
}

/// Puts the preview back; with `commit` the move becomes one edit.
pub fn drag_end(world: &mut World, pivot: Vec3, rot: Quat, t: Vec3, commit: bool) {
    let exact = crate::stick::take_move();
    let Some((_, ents)) = world.resource_mut::<BrushSel>().drag.take() else { return };
    let roots: Vec<Entity> = world.resource::<Brushes>().live.values().copied().collect();
    for e in roots {
        world.entity_mut(e).insert(Transform::IDENTITY);
    }
    for (id, _) in ents {
        let Some(&root) = world.resource::<Ents>().roots.get(&id) else { continue };
        let Some(ent) = world.resource::<Editor>().doc.get(id) else { continue };
        let pose = editor::ent_transform(ent);
        if let Some(mut tf) = world.get_mut::<Transform>(root) {
            *tf = pose;
        }
    }
    if !commit {
        return;
    }
    let view = world.resource::<ViewState>();
    let (snap, grid) = (view.snap, view.block_grid() as f64);
    // turns about the vertical keep the specialized exact f64 angle math so f32 quaternion noise
    // does not tilt them off level; other axes convert through the full 3D matrix
    let (axis, angle) = rot.to_axis_angle();
    let r = if angle.abs() < 1e-6 {
        bevy_quat_to_src_m3(Quat::IDENTITY)
    } else if axis.y.abs() > 0.9999 {
        let deg = ((angle.to_degrees() * axis.y.signum()) as f64 * 1000.0).round() / 1000.0;
        Rigid::rot_z(deg, [0.0; 3]).r
    } else {
        bevy_quat_to_src_m3(rot)
    };
    let pivot = turn_pivot(world).unwrap_or_else(|| {
        let p = to_source(pivot);
        let st = if snap { grid } else { 1.0 };
        [(p[0] as f64 / st).round() * st, (p[1] as f64 / st).round() * st, (p[2] as f64).round()]
    });
    // the drag already went by its step; whole units keep corners that were on them where they were, and
    // corners off them keep their own offset, as the move is relative
    let mv = to_source(t);
    // a move laid on a neighbour's face is taken as it is: the face may be off whole units
    let mv = exact.unwrap_or([mv[0] as f64, mv[1] as f64, mv[2] as f64].map(f64::round));
    let rp = [
        r[0][0] * pivot[0] + r[0][1] * pivot[1] + r[0][2] * pivot[2],
        r[1][0] * pivot[0] + r[1][1] * pivot[1] + r[1][2] * pivot[2],
        r[2][0] * pivot[0] + r[2][1] * pivot[1] + r[2][2] * pivot[2],
    ];
    let m = Rigid { r, t: [pivot[0] - rp[0] + mv[0], pivot[1] - rp[1] + mv[1], pivot[2] - rp[2] + mv[2]], lock: true };
    if !m.is_identity() {
        world.resource_mut::<crate::actions::Actions>().push(Action::Brush(BrushReq { op: "transform".into(), r: Some(m.r), t: Some(m.t), pivot: Some(pivot), ..Default::default() }));
    }
}

// ------------------------------------------------------------------------------------------ interface

use crate::icons::{self, Icon, IconSet};
use crate::ui::theme;
use bevy_egui::egui;

/// Units as metres, a round number when it is within half a unit: a typed «1 м» lands on 52 units and would read
/// back as 0.99.
fn nice_metres(u: f64) -> f64 {
    let upm = crate::tools::UNITS_PER_M as f64;
    let nice = ((u / upm) / 0.05).round() * 0.05;
    (if (nice * upm - u).abs() < 0.5 { nice } else { u / upm }) + 0.0
}

/// A number typed in metres, with the engine's units quiet beside. The typed or dragged value is held until it
/// is let go; then the new value in units comes back once, as one undo step.
#[allow(clippy::too_many_arguments)]
fn metre_field(ui: &mut egui::Ui, actions: &mut crate::actions::Actions, owner: Option<u64>, key: &str, label: &str, tip: &str, cur: f64, range: std::ops::RangeInclusive<f64>, write: impl Fn(f64) -> Option<Action> + Clone + Send + 'static) {
    let upm = crate::tools::UNITS_PER_M as f64;
    ui.label(theme::dim(label));
    let shown = nice_metres(cur);
    let (lo, hi) = (*range.start(), *range.end());
    let r = card_num(ui, actions, owner, key, shown, lo / upm..=hi / upm, 0.02, 2, " м", move |x| {
        let u = (x * upm).clamp(lo, hi);
        ((x - shown).abs() > 1e-9 && (u - cur).abs() >= 0.5).then_some(u).and_then(&write)
    });
    let r = r.on_hover_text(tip);
    theme::mark(ui.ctx(), format!("brush:{key}"), r.rect);
    let x: f64 = ui.data(|d| d.get_temp(egui::Id::new(("card_num", key, owner)))).unwrap_or(shown);
    ui.label(theme::faint(format!("{:.0} ед.", (x * upm).round() + 0.0)));
    ui.end_row();
}

/// A number of the block card: dragged, or typed into the editor's own text (see `ui::typing`) and written
/// whatever comes next. `write` makes the action from the value, None when nothing would change.
#[allow(clippy::too_many_arguments)]
fn card_num(ui: &mut egui::Ui, actions: &mut crate::actions::Actions, owner: Option<u64>, key: &str, start: f64, range: std::ops::RangeInclusive<f64>, speed: f64, decimals: usize, suffix: &'static str, write: impl Fn(f64) -> Option<Action> + Clone + Send + 'static) -> egui::Response {
    use crate::ui::typing;
    // a drag is held until it is let go, then written once
    let hid = egui::Id::new(("card_num", key, owner));
    let mut x: f64 = ui.data_mut(|d| d.get_temp(hid)).unwrap_or(start);
    let dv = egui::DragValue::new(&mut x).range(range.clone()).speed(speed).max_decimals(decimals).suffix(suffix);
    let (lo, hi) = (*range.start(), *range.end());
    let t = match owner {
        Some(o) => {
            let w = write.clone();
            typing::num(ui, typing::Owner::Brush(o), hid.with("typed"), dv, move || typing::comma(start, decimals, suffix), typing::parse_comma(suffix), move |v| w(v.clamp(lo, hi)))
        }
        None => typing::Typed { resp: ui.add(dv), typing: false },
    };
    if t.typing {
        return t.resp;
    }
    if t.resp.drag_stopped() {
        ui.data_mut(|d| d.remove::<f64>(hid));
        if let Some(a) = write(x) {
            actions.push(a);
        }
    } else if t.resp.dragged() {
        ui.data_mut(|d| d.insert_temp(hid, x));
    }
    t.resp
}

fn text_json(t: &crate::textblock::Text) -> serde_json::Value {
    let sh = crate::textblock::shape(t);
    serde_json::json!({"s": t.s, "mode": t.mode.code(), "font": t.font.code(), "h": t.h, "d": t.d, "gap": t.gap, "align": t.align.code(), "turn": t.turn, "q": t.q,
        "origin": t.frame.o, "u": t.frame.u, "v": t.frame.v, "normal": t.frame.n, "mat": t.mat, "back": t.back, "pad": t.plate_pad(), "plate": t.plate_depth(), "host": t.host.as_ref().map(|h| serde_json::json!({"t": h.t, "mat": h.mat, "pts": h.pts})),
        "pieces": sh.as_ref().ok().map(|s| s.count()), "letters_area": crate::textblock::letters_area(t), "missing": sh.as_ref().ok().map(|s| s.missing.iter().map(|c| c.to_string()).collect::<Vec<_>>()), "txt": crate::textblock::format(t)})
}

/// A number field of the text's card in its own unit, written once typed or let go.
#[allow(clippy::too_many_arguments)]
fn plain_field(ui: &mut egui::Ui, actions: &mut crate::actions::Actions, owner: Option<u64>, key: &str, label: &str, tip: &str, cur: f64, range: std::ops::RangeInclusive<f64>, suffix: &'static str, write: impl Fn(f64) -> Option<Action> + Clone + Send + 'static) {
    ui.label(theme::dim(label));
    let r = card_num(ui, actions, owner, key, cur, range, 1.0, 1, suffix, write).on_hover_text(tip);
    theme::mark(ui.ctx(), format!("brush:{key}"), r.rect);
    ui.label("");
    ui.end_row();
}

/// A row of paint swatches; `none` is the first choice when given. Returns the choice clicked.
pub fn paint_row(ui: &mut egui::Ui, prefix: &str, cur: Option<&str>, none: Option<&str>) -> Option<Option<String>> {
    let mut out = None;
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(3.0, 3.0);
        if let Some(n) = none {
            let b = ui.selectable_label(cur.is_none(), n);
            theme::mark(ui.ctx(), format!("{prefix}:none"), b.rect);
            if b.clicked() {
                out = Some(None);
            }
        }
        for p in crate::content::colors::PAINTS {
            let on = cur.and_then(crate::content::colors::of).is_some_and(|c| c.file == p.file);
            let (r, resp) = ui.allocate_exact_size(egui::vec2(20.0, 20.0), egui::Sense::click());
            let col = egui::Color32::from_rgb(p.rgb[0], p.rgb[1], p.rgb[2]);
            ui.painter().rect(r.shrink(2.0), 3, col, egui::Stroke::new(if on { 2.0 } else { 1.0 }, if on { theme::ACCENT } else { theme::LINE }), egui::StrokeKind::Outside);
            theme::mark(ui.ctx(), format!("{prefix}:{}", p.file), r);
            if resp.on_hover_text(p.title).clicked() {
                out = Some(Some(format!("paint:{}", p.file)));
            }
        }
        // a colour of one's own: picked, then taken with the button, so dragging in the picker makes no steps
        let own = cur.and_then(crate::content::colors::rgb_of).filter(|_| cur.and_then(crate::content::colors::of).is_none());
        let open_id = egui::Id::new(("paint_own_open", prefix));
        let mut open: bool = ui.data_mut(|d| d.get_temp(open_id)).unwrap_or(false);
        let b = ui.selectable_label(open || own.is_some(), "свой…").on_hover_text("Любой цвет: выберите его и нажмите «Взять»");
        theme::mark(ui.ctx(), format!("{prefix}:own"), b.rect);
        if b.clicked() {
            open = !open;
            ui.data_mut(|d| d.insert_temp(open_id, open));
        }
        if open {
            ui.end_row();
            let col_id = egui::Id::new(("paint_own_col", prefix));
            let rgb = own.unwrap_or([200, 120, 60]);
            let mut c: egui::Color32 = ui.data_mut(|d| d.get_temp(col_id)).unwrap_or(egui::Color32::from_rgb(rgb[0], rgb[1], rgb[2]));
            ui.vertical(|ui| {
                let r = ui.scope(|ui| egui::widgets::color_picker::color_picker_color32(ui, &mut c, egui::widgets::color_picker::Alpha::Opaque)).response;
                theme::mark(ui.ctx(), format!("{prefix}:picker"), r.rect);
                ui.data_mut(|d| d.insert_temp(col_id, c));
                let take = ui.button("Взять этот цвет");
                theme::mark(ui.ctx(), format!("{prefix}:take"), take.rect);
                if take.clicked() {
                    out = Some(Some(format!("paint:#{:02x}{:02x}{:02x}", c.r(), c.g(), c.b())));
                    ui.data_mut(|d| d.insert_temp(open_id, false));
                }
            });
        }
    });
    out
}

/// How many blocks the text is, its warnings, and «Проще» when it is many.
pub fn text_count(ui: &mut egui::Ui, mark: &str, t: &crate::textblock::Text) -> bool {
    let key = egui::Id::new(("text_count", crate::textblock::format(t)));
    let got: Option<(Result<usize, String>, Vec<char>)> = ui.data_mut(|d| d.get_temp(key));
    let (n, missing) = got.unwrap_or_else(|| {
        let sh = crate::textblock::shape(t);
        let v = (sh.as_ref().map(|s| s.count()).map_err(|e| e.clone()), sh.map(|s| s.missing).unwrap_or_default());
        ui.data_mut(|d| d.insert_temp(key, v.clone()));
        v
    });
    let limit = crate::limits::DEFS.iter().find(|d| d.id == "brushes").and_then(|d| d.limit).unwrap_or(21_845);
    let mut simpler = false;
    match n {
        Ok(n) => {
            let l = ui.label(theme::dim(format!("Из {} (на всю карту можно {})", crate::names::count(n, "блока", "блоков", "блоков"), crate::limits::fmt_n(limit as f64))));
            theme::mark(ui.ctx(), mark, l.rect);
            if n > crate::textblock::MANY {
                let w = ui.label(egui::RichText::new(format!("Много блоков: эта надпись — {:.0} % того, что держит карта. Сделайте её проще или короче.", n as f64 * 100.0 / limit as f64)).color(theme::WARN));
                theme::mark(ui.ctx(), &format!("{mark}_many"), w.rect);
            }
            if n > crate::textblock::MANY / 4 && t.q < 2 {
                let b = ui.button("Проще — меньше блоков").on_hover_text("Изгибы букв станут грубее, а блоков меньше");
                theme::mark(ui.ctx(), &format!("{mark}_simpler"), b.rect);
                simpler = b.clicked();
            }
        }
        Err(e) => {
            let l = ui.label(egui::RichText::new(e).color(theme::WARN));
            theme::mark(ui.ctx(), mark, l.rect);
        }
    }
    if !missing.is_empty() {
        let s: Vec<String> = missing.iter().map(|c| format!("«{c}»")).collect();
        let l = ui.label(egui::RichText::new(format!("В шрифте нет {} — вместо них квадратики", s.join(", "))).color(theme::WARN));
        theme::mark(ui.ctx(), &format!("{mark}_missing"), l.rect);
    }
    simpler
}

/// The card of a «Надпись»: its words and how it is made; every change rebuilds it in one step.
fn text_fields(ui: &mut egui::Ui, set: &IconSet, actions: &mut crate::actions::Actions, first: Option<u64>, t: &crate::textblock::Text) {
    use crate::textblock::{self as tb, Mode};
    let _ = set;
    let edit = move |g: tb::Text| Action::Brush(BrushReq { op: "lettering_edit".into(), brush: first, txt: Some(tb::format(&g)), ..Default::default() });
    theme::section(ui, "Надпись");
    let r = {
        let was = t.clone();
        let owner = crate::ui::typing::Owner::Brush(first.unwrap_or(0));
        crate::ui::typing::text(ui, owner, egui::Id::new(("text_s", first)), &t.s, |te| te.desired_width(f32::INFINITY).char_limit(tb::MAX_CHARS), move |s| {
            (s != was.s && !s.trim().is_empty()).then(|| edit(tb::Text { s: s.to_string(), ..was.clone() }))
        })
        .resp
    };
    let r = r.on_hover_text("Напишите текст и нажмите Enter — буквы переделаются");
    theme::mark(ui.ctx(), "brush:text", r.rect);
    egui::Grid::new("text_nums").num_columns(3).spacing([6.0, 4.0]).show(ui, |ui| {
        {
            let t = t.clone();
            metre_field(ui, actions, first, "text_h", "Высота букв", "Высота заглавной буквы", t.h, tb::MIN_H..=tb::MAX_H, move |h| {
            Some(edit(tb::Text { h: h.round(), ..t.clone() }))
            });
        }
        let (name, tip) = match t.mode {
            Mode::Raised => ("Выступ", "Насколько буквы выступают из грани"),
            Mode::Cut => ("Глубина", "Насколько буквы вырезаны в блоке; на всю его толщину — насквозь, как трафарет"),
            Mode::Apart => ("Толщина", "Толщина стоящих букв"),
        };
        {
            let t = t.clone();
            metre_field(ui, actions, first, "text_d", name, tip, t.d, tb::MIN_D..=tb::MAX_D, move |d| {
            let d = t.host.as_ref().map_or(d, |h| d.min(h.t));
            Some(edit(tb::Text { d: d.round().max(1.0), ..t.clone() }))
            });
        }
        {
            let w = t.clone();
            plain_field(ui, actions, first, "text_gap", "Между буквами", "Сколько места добавить между буквами, в долях высоты букв", t.gap, 0.0..=200.0, " %", move |g| {
                (g.round() != w.gap).then(|| edit(tb::Text { gap: g.round(), ..w.clone() }))
            });
        }
        {
            let w = t.clone();
            plain_field(ui, actions, first, "text_turn", "Поворот", "Наклон строки в грани, против часовой стрелки", t.turn, -360.0..=360.0, "°", move |a| {
                let a = (a * 10.0).round() / 10.0;
                (a != w.turn).then(|| edit(tb::Text { turn: a, ..w.clone() }))
            });
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.label(theme::dim("Ровнять"));
        for a in tb::Align::ALL {
            let b = ui.selectable_label(t.align == a, a.name());
            theme::mark(ui.ctx(), format!("brush:text_align:{}", a.code()), b.rect);
            if b.clicked() && t.align != a {
                actions.push(edit(tb::Text { align: a, ..t.clone() }));
            }
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.label(theme::dim("Шрифт"));
        for f in tb::Font::ALL {
            let b = ui.selectable_label(t.font == f, f.name());
            theme::mark(ui.ctx(), format!("brush:text_font:{}", f.code()), b.rect);
            if b.clicked() && t.font != f {
                actions.push(edit(tb::Text { font: f, ..t.clone() }));
            }
        }
    });
    if t.mode != Mode::Cut {
        ui.horizontal_wrapped(|ui| {
            ui.label(theme::dim("Буквы"));
            for m in [Mode::Raised, Mode::Apart] {
                let b = ui.selectable_label(t.mode == m, m.name()).on_hover_text(m.tip());
                theme::mark(ui.ctx(), format!("brush:text_mode:{}", m.code()), b.rect);
                if b.clicked() && t.mode != m {
                    actions.push(edit(tb::Text { mode: m, ..t.clone() }));
                }
            }
        });
    }
    ui.label(theme::dim(if t.mode == Mode::Cut { "Цвет внутри букв" } else { "Цвет букв" }));
    if let Some(Some(m)) = paint_row(ui, "brush:text_mat", Some(&t.mat), None) {
        actions.push(edit(tb::Text { mat: m, ..t.clone() }));
    }
    if t.mode != Mode::Apart {
        ui.label(theme::dim(if t.mode == Mode::Cut { "Фон — грань вокруг букв" } else { "Фон — табличка под буквами" }));
        let none = if t.mode == Mode::Cut { "как у блока" } else { "без таблички" };
        if let Some(b) = paint_row(ui, "brush:text_back", t.back.as_deref(), Some(none)) {
            actions.push(edit(tb::Text { back: b, ..t.clone() }));
        }
        if t.mode == Mode::Raised && t.back.is_some() {
            egui::Grid::new("text_plate").num_columns(3).spacing([6.0, 4.0]).show(ui, |ui| {
                let w = t.clone();
                metre_field(ui, actions, first, "text_pad", "Поля таблички", "Насколько табличка шире букв с каждой стороны", t.plate_pad(), 0.0..=tb::MAX_PAD, move |m| {
                    Some(edit(tb::Text { pad: Some(m.round()), ..w.clone() }))
                });
                let w = t.clone();
                metre_field(ui, actions, first, "text_plate", "Толщина таблички", "Насколько табличка выступает из грани; буквы стоят на ней", t.plate_depth(), 1.0..=tb::MAX_PLATE, move |z| {
                    Some(edit(tb::Text { plate: Some(z.round().max(1.0)), ..w.clone() }))
                });
            });
        }
    }
    if text_count(ui, "brush:text_pieces", t) {
        actions.push(edit(tb::Text { q: t.q + 1, ..t.clone() }));
    }
    let l = ui.label(theme::faint("Delete уберёт надпись целиком; у вырезанной вернётся грань блока."));
    theme::mark(ui.ctx(), "brush:text_note", l.rect);
}

/// Said when a shape was cut, reshaped or had its corners moved and its numbers no longer rebuild it.
const FIGURE_PLAIN: &str = "Числа этой фигуры больше не меняют её: её резали, двигали углы или меняли по-другому — теперь это обычный блок";

/// Said when a pipe or dome was cut or reshaped and its numbers no longer rebuild it.
const ROUND_PLAIN: &str = "Числа этой постройки больше не меняют её: её резали или меняли по-другому — теперь это обычная постройка";

/// The numbers of a pipe or dome on its card; each change rebuilds it in one step.
fn round_fields(ui: &mut egui::Ui, actions: &mut crate::actions::Actions, first: Option<u64>, sel: &[u64], rd: &crate::roundblock::Round, mid: [f64; 3]) {
    use crate::roundblock::{Kind, ARCS, RINGS, SIDES};
    let edit = |f: &dyn Fn(&mut BrushReq)| {
        let mut q = BrushReq { op: "round_edit".into(), brush: first, ..Default::default() };
        f(&mut q);
        Action::Brush(q)
    };
    let tip = if rd.kind == Kind::Pipe { "Труба станет такой высоты: низ остаётся на месте" } else { "Купол станет такой высоты: низ остаётся на месте; сначала он высотой в половину ширины" };
    let round = move |f: fn(&mut BrushReq, f64)| {
        move |x: f64| {
            let mut q = BrushReq { op: "round_edit".into(), brush: first, ..Default::default() };
            f(&mut q, x);
            Some(Action::Brush(q))
        }
    };
    metre_field(ui, actions, first, "height", "Высота", tip, rd.h, 1.0..=16384.0, round(|q, h| q.dist = Some(h.round())));
    let wall_tip = if rd.kind == Kind::Pipe { "Толщина стенки трубы; снаружи труба остаётся той же ширины" } else { "Толщина стенки купола; 0 — купол сплошной" };
    let lo = if rd.kind == Kind::Pipe { 2.0 } else { 0.0 };
    metre_field(ui, actions, first, "wall", "Толщина стенки", wall_tip, rd.wall, lo..=4096.0, round(|q, w| q.wall = Some(w.round())));
    ui.label(theme::dim("Сторон")).on_hover_text("Сколько ровных граней по кругу: больше — круглее, но тяжелее для карты");
    ui.horizontal(|ui| {
        for n in SIDES {
            let b = ui.selectable_label(rd.sides == n, n.to_string());
            theme::mark(ui.ctx(), format!("brush:round_sides:{n}"), b.rect);
            if b.clicked() && rd.sides != n {
                actions.push(edit(&|q| q.sides = Some(n)));
            }
        }
    });
    ui.label("");
    ui.end_row();
    match rd.kind {
        Kind::Pipe => {
            ui.label(theme::dim("Отрезок")).on_hover_text("Целая труба, её половина (полукруглая стена) или четверть (скруглённый угол)");
            ui.horizontal(|ui| {
                for (a, word) in ARCS {
                    let b = ui.selectable_label(rd.arc == a, word);
                    theme::mark(ui.ctx(), format!("brush:round_arc:{a}"), b.rect);
                    if b.clicked() && rd.arc != a {
                        actions.push(edit(&|q| q.arc = Some(a)));
                    }
                }
            });
            ui.label("");
            ui.end_row();
        }
        Kind::Dome => {
            ui.label(theme::dim("Колец")).on_hover_text("Сколько поясов от низа до верха: больше — круглее, но тяжелее для карты");
            let now = rd.rings;
            let r = card_num(ui, actions, first, "round_rings", now as f64, *RINGS.start() as f64..=*RINGS.end() as f64, 0.1, 0, "", move |x| {
                let n = x.round() as u32;
                (n != now).then(|| Action::Brush(BrushReq { op: "round_edit".into(), brush: first, rings: Some(n), ..Default::default() }))
            });
            theme::mark(ui.ctx(), "brush:round_rings", r.rect);
            ui.label("");
            ui.end_row();
        }
    Kind::Cone | Kind::Ball => {}
    }
    turn_field(ui, actions, first, sel, "round_turn", 0.0, mid, "Повернуть весь блок вокруг его середины на столько градусов, против часовой стрелки при взгляде сверху");
}

/// «Повернуть» (from 0) or «Поворот» (from the block's own turn): the selection turned about `mid` by what is
/// set less `from`.
#[allow(clippy::too_many_arguments)]
fn turn_field(ui: &mut egui::Ui, actions: &mut crate::actions::Actions, first: Option<u64>, sel: &[u64], key: &str, from: f64, mid: [f64; 3], tip: &str) {
    ui.label(theme::dim(if key == "brush_turn" { "Поворот" } else { "Повернуть" }));
    let ids = sel.to_vec();
    let r = card_num(ui, actions, first, key, from, -360.0..=360.0, 1.0, 1, "°", move |x| {
        let deg = ((x - from) * 10.0).round() / 10.0;
        (deg.abs() >= 0.05).then(|| Action::Brush(BrushReq { op: "rotate".into(), ids: Some(ids.clone()), deg: Some(deg), pivot: Some(mid), ..Default::default() }))
    });
    theme::mark(ui.ctx(), "brush:turn", r.on_hover_text(tip).rect);
    ui.label("");
    ui.end_row();
}

/// The numbers of a shape of «Фигуры» on its card: its size, its own numbers and a turn; each change
/// rebuilds it in one step, the middle of its footprint staying where it is.
fn figure_fields(ui: &mut egui::Ui, actions: &mut crate::actions::Actions, first: Option<u64>, f: &crate::figure::Fig, mid: [f64; 3]) {
    let edit = move |g: crate::figure::Fig| Action::Brush(BrushReq { op: "figure_edit".into(), brush: first, fig: Some(crate::figure::format(&g)), ..Default::default() });
    let wall = !f.up && f.frame.n[2] < 0.999;
    let (dl, hl) = if f.up { ("Высота", "Толщина") } else if wall { ("Высота", "Толщина") } else { ("Глубина", "Высота") };
    {
        let f = f.clone();
        metre_field(ui, actions, first, "fig_w", "Ширина", "Ширина фигуры; её середина остаётся на месте", f.w, crate::figure::MIN_SIDE..=32768.0, move |w| {
        let mut g = f.clone();
        g.w = w.round();
        g.frame.o = [0, 1, 2].map(|k| f.frame.o[k] + f.frame.u[k] * (f.w - g.w) / 2.0);
        Some(edit(g))
        });
    }
    let tip = if f.up { "Высота арки; низ остаётся на месте" } else { "Её середина остаётся на месте" };
    {
        let f = f.clone();
        metre_field(ui, actions, first, "fig_d", dl, tip, f.d, crate::figure::MIN_SIDE..=32768.0, move |d| {
        let mut g = f.clone();
        g.d = d.round();
        if !f.up {
            g.frame.o = [0, 1, 2].map(|k| f.frame.o[k] + f.frame.v[k] * (f.d - g.d) / 2.0);
        }
        Some(edit(g))
        });
    }
    let tip = if wall { "Насколько фигура выходит из стены" } else if f.up { "Толщина арки; её середина остаётся на месте" } else { "Высота фигуры; низ остаётся на месте" };
    {
        let f = f.clone();
        metre_field(ui, actions, first, "fig_h", hl, tip, f.h, 1.0..=16384.0, move |h| {
        let mut g = f.clone();
        g.h = h.round();
        if f.up {
            g.frame.o = [0, 1, 2].map(|k| f.frame.o[k] + f.frame.n[k] * (f.h - g.h) / 2.0);
        }
        Some(edit(g))
        });
    }
    for x in f.kind.nums() {
        ui.label(theme::dim(x.label)).on_hover_text(x.tip);
        let cur = f.get(x.key);
        let (g0, k) = (f.clone(), x.key);
        let r = card_num(ui, actions, first, &format!("fig_{}", x.key), cur, x.lo..=x.hi, if x.key == 'n' { 0.1 } else { 0.5 }, 0, x.unit, move |v| {
            let v = v.round();
            ((v - cur).abs() >= 0.5).then(|| {
                let mut g = g0.clone();
                g.set(k, v);
                edit(g)
            })
        })
        .on_hover_text(x.tip);
        theme::mark(ui.ctx(), format!("brush:fig_{}", x.key), r.rect);
        ui.label("");
        ui.end_row();
    }
    ui.label(theme::dim("Повернуть"));
    let r = card_num(ui, actions, first, "fig_turn", 0.0, -360.0..=360.0, 1.0, 1, "°", move |x| {
        (x.abs() >= 0.05).then(|| Action::Brush(BrushReq { op: "rotate".into(), deg: Some((x * 10.0).round() / 10.0), pivot: Some(mid), ..Default::default() }))
    })
    .on_hover_text("Повернуть всю фигуру вокруг её середины на столько градусов, против часовой стрелки при взгляде сверху");
    theme::mark(ui.ctx(), "brush:turn", r.rect);
    ui.label("");
    ui.end_row();
}

/// Width, depth, height and turn of one block; height above the ground and the place of any selection.
fn size_and_place(ui: &mut egui::Ui, actions: &mut crate::actions::Actions, v: &BrushView) {
    let one = match (v.ids.as_slice(), v.count) {
        ([id], 1) => Some(*id),
        _ => None,
    };
    let mid = [(v.lo[0] + v.hi[0]) / 2.0, (v.lo[1] + v.hi[1]) / 2.0, (v.lo[2] + v.hi[2]) / 2.0];
    egui::Grid::new("brush_size_place").num_columns(3).spacing([6.0, 4.0]).show(ui, |ui| {
        if let Some(f) = &v.figure {
            figure_fields(ui, actions, v.ids.first().copied(), f, mid);
        } else if let Some(rd) = v.round.as_ref().and_then(|r| r.live()) {
            round_fields(ui, actions, v.ids.first().copied(), &v.ids, rd, mid);
        }
        if let Some(o) = v.outline.as_ref().filter(|o| o.editable && v.figure.is_none()) {
            let first = v.ids.first().copied();
            let (name, tip) = if o.frame.is_some_and(|f| f.n[2] < 0.999) {
                ("Толщина", "Блок станет такой толщины: сторона у стены остаётся на месте, все его куски вместе")
            } else {
                ("Высота", "Блок станет такой высоты: низ остаётся на месте, все его куски вместе")
            };
            metre_field(ui, actions, first, "height", name, tip, o.z1 - o.z0, 1.0..=16384.0, move |h| Some(Action::Brush(BrushReq { op: "outline_edit".into(), brush: first, dist: Some(h.round()), ..Default::default() })));
            turn_field(ui, actions, first, &v.ids, "outline_turn", 0.0, mid, "Повернуть весь блок вокруг его середины на столько градусов, против часовой стрелки при взгляде сверху");
        }
        if let (Some(id), Some((yaw, size)), None, None) = (one, v.own, v.figure, &v.text) {
            let along = if yaw == 0.0 { "" } else { " (вдоль его поворота)" };
            metre_field(ui, actions, Some(id), "width", "Ширина", &format!("Ширина блока{along}; середина остаётся на месте"), size[0], 1.0..=32768.0, move |w| Some(Action::Brush(BrushReq { op: "resize".into(), brush: Some(id), size: Some([w, size[1], size[2]]), ..Default::default() })));
            metre_field(ui, actions, Some(id), "depth", "Глубина", &format!("Глубина блока{along}; середина остаётся на месте"), size[1], 1.0..=32768.0, move |d| Some(Action::Brush(BrushReq { op: "resize".into(), brush: Some(id), size: Some([size[0], d, size[2]]), ..Default::default() })));
            let cur = v.hi[2] - v.lo[2];
            let flat = v.flat_top;
            metre_field(ui, actions, Some(id), "height", "Высота", "Верх блока встанет на эту высоту от низа; то же делает квадратик на верхней грани", cur, 1.0..=16384.0, move |h| {
                // a level top moves as a face (a built wall keeps its recipe); any other shape stretches
                let req = if flat { BrushReq { op: "face_toward".into(), brush: Some(id), normal: Some([0.0, 0.0, 1.0]), dist: Some(h.round() - cur), ..Default::default() } } else { BrushReq { op: "height".into(), brush: Some(id), dist: Some(h.round()), ..Default::default() } };
                Some(Action::Brush(req))
            });
            turn_field(ui, actions, Some(id), &v.ids, "brush_turn", yaw, mid, "Поворот блока вокруг его середины, против часовой стрелки при взгляде сверху");
        } else if one.is_none() && v.count > 1 && v.water.is_none() && v.road.is_none() {
            let size = [0, 1, 2].map(|k| v.hi[k] - v.lo[k]);
            let first = v.ids.first().copied();
            // a typed number is written after the pick may have moved on: it names its blocks
            let ids = v.ids.clone();
            let all = move |s: [f64; 3]| Some(Action::Brush(BrushReq { op: "resize_all".into(), ids: Some(ids.clone()), size: Some(s), ..Default::default() }));
            let a = all.clone();
            metre_field(ui, actions, first, "width", "Ширина", "Ширина всего выбранного вместе, все куски сразу; середина остаётся на месте", size[0], 1.0..=32768.0, move |w| a([w, size[1], size[2]]));
            let a = all.clone();
            metre_field(ui, actions, first, "depth", "Глубина", "Глубина всего выбранного вместе, все куски сразу; середина остаётся на месте", size[1], 1.0..=32768.0, move |d| a([size[0], d, size[2]]));
            // a pipe, a dome and an outline block have their own height above
            let own_height = v.round.as_ref().and_then(|r| r.live()).is_some() || v.outline.as_ref().is_some_and(|o| o.editable);
            if !own_height {
                metre_field(ui, actions, first, "height", "Высота", "Высота всего выбранного вместе, все куски сразу; низ остаётся на месте", size[2], 1.0..=16384.0, move |h| all([size[0], size[1], h]));
            }
        }
        let first = v.ids.first().copied();
        let ids = v.ids.clone();
        let lift = move |dz: f64| Some(Action::Brush(BrushReq { op: "move".into(), ids: Some(ids.clone()), delta: Some([0.0, 0.0, dz.round()]), ..Default::default() }));
        match v.height {
            Some(h) => {
                let from = h.min.round();
                let lift = lift.clone();
                metre_field(ui, actions, first, "above", "Над землёй", "Низ встанет на эту высоту над землёй под ним; 0 — стоит на земле", from, -16384.0..=16384.0, move |z| lift(z - from));
            }
            None => {
                let from = v.lo[2];
                let lift = lift.clone();
                metre_field(ui, actions, first, "bottom", "Низ на", "Высота низа над серединой карты: земли под ним нет", from, -16384.0..=16384.0, move |z| lift(z - from));
            }
        }
        for (k, (key, label)) in [("place_x", "Место X"), ("place_y", "Место Y")].into_iter().enumerate() {
            let (from, ids) = (mid[k], v.ids.clone());
            metre_field(ui, actions, first, key, label, "Где середина выбранного на карте; сдвигает всё выбранное вместе с вещами на нём", from, -32768.0..=32768.0, move |c| {
                let mut d = [0.0; 3];
                d[k] = (c - from).round();
                Some(Action::Brush(BrushReq { op: "move".into(), ids: Some(ids.clone()), delta: Some(d), ..Default::default() }))
            });
        }
    });
}

/// What a brush entity class is, in plain words for the simple mode, and what it means for the map.
/// A block's size in metres: «2,44 × 0,15 × 1,83 м».
fn size_m(size: [f64; 3]) -> String {
    let m = |u: f64| format!("{:.2}", u / crate::tools::UNITS_PER_M as f64).replace('.', ",");
    format!("{} × {} × {} м", m(size[0]), m(size[1]), m(size[2]))
}

fn plain_kind(class: &str) -> (&str, &'static str) {
    match class {
        "мир" => ("основа", "основа карты: делит её на комнаты и держит закрытой"),
        "func_detail" => ("деталь", "деталь: не делит карту на комнаты, на скорость игры не влияет"),
        "func_door" | "func_door_rotating" => ("дверь", "открывается в игре"),
        "func_brush" | "func_wall" => ("отдельный кусок", "можно включать и выключать в игре"),
        "func_illusionary" => ("сквозной", "виден, но сквозь него проходят"),
        "func_breakable" => ("ломается", "разбивается в игре"),
        "func_physbox" => ("падает", "подчиняется физике в игре"),
        "func_ladder" => ("лестница", "по нему лезут вверх"),
        "func_button" => ("кнопка", "игрок нажимает её в игре"),
        "func_movelinear" => ("подвижная часть", "едет по сигналу в игре"),
        "trigger_multiple" | "trigger_once" => ("зона", "невидима в игре, срабатывает, когда в неё входят"),
        "trigger_hurt" => ("зона: урон", "невидима в игре, отнимает здоровье у того, кто в ней"),
        "trigger_push" => ("зона: выталкивает", "невидима в игре, толкает вошедшего"),
        "trigger_teleport" => ("зона: переносит", "невидима в игре, переносит вошедшего к точке прибытия"),
        "func_rot_button" => ("рычаг", "игрок поворачивает его в игре"),
        "func_wall_toggle" => ("отдельный кусок", "можно включать и выключать в игре"),
        "func_rotating" => ("крутится", "вращается в игре"),
        "func_reflective_glass" => ("зеркало", "отражает в игре"),
        "func_monitor" => ("экран", "показывает камеру в игре"),
        "поворачивается" => ("поворачивается", "поворачивается на угол в игре"),
        _ => (class, ""),
    }
}

/// The card of a brush selection. In the simple mode it speaks of blocks and of what they are, not of
/// brushes and entity classes.
/// «Дорога целиком + 1 блок»: the roads and rivers a selection holds whole, and how many other blocks.
pub fn whole_title(whole: &[(&str, usize)], rest: usize) -> String {
    let names: Vec<String> = whole.iter().map(|(n, _)| format!("{n} целиком")).collect();
    let mut t = names.join(", ");
    if rest > 0 {
        t.push_str(&format!(" + {}", crate::names::count(rest, "блок", "блока", "блоков")));
    }
    t
}

pub fn card(ui: &mut egui::Ui, set: &IconSet, actions: &mut crate::actions::Actions, v: &BrushView, simple: bool) -> serde_json::Value {
    if crate::water::card(ui, set, actions, v.water.as_ref()) || crate::mirror::card(ui, set, actions, v.mirror.as_ref()) || crate::screen::card(ui, set, actions, v.screen.as_ref()) {
        return serde_json::Value::Null;
    }
    if let Some(r) = &v.road {
        crate::shape::road_card(ui, set, actions, r);
        return serde_json::Value::Null;
    }
    let mut report = serde_json::Value::Null;
    let req = |op: &str| Action::Brush(BrushReq { op: op.into(), ..Default::default() });
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(egui::vec2(40.0, 40.0), egui::Sense::hover());
        let head = match v.round.as_ref().and_then(|x| x.live()).map(|x| x.kind) {
            _ if v.figure.is_some() => Icon::BlockFigure,
            _ if v.text.is_some() => Icon::BlockText,
            Some(crate::roundblock::Kind::Pipe) => Icon::BlockPipe,
            Some(crate::roundblock::Kind::Dome) => Icon::BlockDome,
            _ => Icon::Brush,
        };
        if !icons::paint(ui.painter(), r, head, theme::ACCENT, set) {
            icons::paint(ui.painter(), r, Icon::Select, theme::ACCENT, set);
        }
        ui.vertical(|ui| {
            let (one, many, w) = if simple { ("Блок", "Блоки", ["блок", "блока", "блоков"]) } else { ("Блок", "Блоки", ["блок", "блока", "блоков"]) };
            let rest = v.count.saturating_sub(v.whole.iter().map(|w| w.1).sum::<usize>());
            let title = match (&v.name, v.structure, v.count) {
                _ if !v.whole.is_empty() => whole_title(&v.whole, rest),
                (Some(n), _, _) => n.clone(),
                (None, _, _) if v.figure.is_some() => v.figure.map_or("", |f| f.kind.name()).into(),
                (None, _, _) if v.text.is_some() => v.text.as_ref().map_or_else(String::new, |t| format!("Надпись {}", text_label(&t.s))),
                (None, _, _) if v.outline.as_ref().is_some_and(|o| o.editable) => "Блок по контуру".into(),
                (None, _, _) if v.round.as_ref().and_then(|r| r.live()).is_some() => v.round.as_ref().and_then(|r| r.live()).map_or("", |r| r.kind.name()).into(),
                (None, true, _) => "Постройка".into(),
                (None, false, 1) => one.into(),
                _ => many.into(),
            };
            let r = ui.label(egui::RichText::new(&title).size(17.0).strong());
            theme::mark(ui.ctx(), "brush:title", r.rect);
            report = serde_json::json!({"text": v.text.as_ref().map(text_json), "figure": v.figure.map(|f| serde_json::json!({"kind": f.kind.code(), "n": f.n, "a": f.a, "b": f.b, "w": f.w, "d": f.d, "h": f.h, "up": f.up, "origin": f.frame.o, "u": f.frame.u, "v": f.frame.v, "normal": f.frame.n, "pieces": f.pieces(), "volume": f.true_volume(), "fig": crate::figure::format(&f)})), "title": title, "kinds": v.kinds.iter().map(|(k, _)| if simple { plain_kind(k).0 } else { k.as_str() }).collect::<Vec<_>>(), "hollowed": v.hollowed, "outline": v.outline.as_ref().map(|o| serde_json::json!({"editable": o.editable, "points": o.pts, "z": [o.z0, o.z1], "normal": o.frame.map(|f| f.n)})),
                "round": v.round.as_ref().map(|r| serde_json::json!({"editable": r.editable, "recipe": r.recipe.as_ref().map(|x| serde_json::json!({"kind": x.kind.code(), "r": x.r, "h": x.h, "sides": x.sides, "rings": x.rings, "wall": x.wall, "arc": x.arc, "centre": x.frame.o, "up": x.frame.n, "along": x.frame.u, "pieces": x.count(), "volume": x.true_volume(), "heavy": x.heavy()}))}))});
            let size = [v.hi[0] - v.lo[0], v.hi[1] - v.lo[1], v.hi[2] - v.lo[2]];
            let count = crate::names::count(v.count, w[0], w[1], w[2]);
            if let Some(t) = &v.text {
                let r = ui.label(theme::dim(format!("{} · буквы {} м · {}", t.mode.name(), crate::names::num(nice_metres(t.h), 2), crate::names::count(v.count, "блок", "блока", "блоков"))));
                theme::mark(ui.ctx(), "brush:kind", r.rect);
            } else if let Some(f) = &v.figure {
                let m = |u: f64| crate::names::num(u / crate::tools::UNITS_PER_M as f64, 2);
                let mat = v.mats.iter().find(|(x, _)| !x.to_ascii_uppercase().starts_with("TOOLS/")).map(|(x, _)| if simple { crate::paint::name_of(x) } else { x.rsplit('/').next().unwrap_or(x).to_string() }).unwrap_or_default();
                let wall = !f.up && f.frame.n[2] < 0.999;
                let size = if f.up { format!("{} м шириной, {} м высотой, толщина {} м", m(f.w), m(f.d), m(f.h)) } else if wall { format!("{} × {} м, толщина {} м", m(f.w), m(f.d), m(f.h)) } else { format!("{} × {} м, высота {} м", m(f.w), m(f.d), m(f.h)) };
                let r = ui.label(theme::dim(format!("{size} · {mat}")));
                theme::mark(ui.ctx(), "brush:kind", r.rect);
                r.on_hover_text(crate::names::count(v.count, "блок", "блока", "блоков"));
            } else if let Some(rd) = v.round.as_ref().and_then(|r| r.live()) {
                let m = |u: f64| crate::names::num(u / crate::tools::UNITS_PER_M as f64, 2);
                let mat = v.mats.iter().find(|(x, _)| !x.to_ascii_uppercase().starts_with("TOOLS/")).map(|(x, _)| if simple { crate::paint::name_of(x) } else { x.rsplit('/').next().unwrap_or(x).to_string() }).unwrap_or_default();
                let wide = if (rd.r[0] - rd.r[1]).abs() < 0.5 { format!("Ø {} м", m(rd.r[0] * 2.0)) } else { format!("{} × {} м", m(rd.r[0] * 2.0), m(rd.r[1] * 2.0)) };
                let wall = if rd.wall > 0.0 { format!(", стенка {} м", m(rd.wall)) } else { ", сплошной".into() };
                let r = ui.label(theme::dim(format!("{wide}, высота {} м{wall} · {mat}", m(rd.h))));
                theme::mark(ui.ctx(), "brush:kind", r.rect);
                r.on_hover_text(format!("{} кусков, {} сторон", rd.count(), rd.side_count()));
            } else if v.outline.as_ref().is_some_and(|o| o.editable) {
                let m = |u: f64| crate::names::num(u / crate::tools::UNITS_PER_M as f64, 2);
                let mat = v.mats.first().map(|(x, _)| if simple { crate::paint::name_of(x) } else { x.rsplit('/').next().unwrap_or(x).to_string() }).unwrap_or_default();
                let o = v.outline.as_ref().expect("checked above");
                // the outline's own width and depth in its plane, and how far the block stands off it
                let (lo, hi) = o.pts.iter().fold(([f64::MAX; 2], [f64::MIN; 2]), |(l, h), p| ([l[0].min(p[0]), l[1].min(p[1])], [h[0].max(p[0]), h[1].max(p[1])]));
                let (w, d, t) = (hi[0] - lo[0], hi[1] - lo[1], o.z1 - o.z0);
                let thick = if o.frame.is_some_and(|f| f.n[2] < 0.999) { "толщина" } else { "высота" };
                let r = ui.label(theme::dim(format!("{} × {} м, {thick} {} м · {mat}", m(w), m(d), m(t))));
                theme::mark(ui.ctx(), "brush:kind", r.rect);
                r.on_hover_text(format!("{w:.0} × {d:.0} ед., {thick} {t:.0} ед.; углов {}", o.pts.len()));
            } else if simple {
                let kinds: Vec<String> = v.kinds.iter().map(|(k, n)| if *n > 1 && v.kinds.len() > 1 { format!("{} ×{n}", plain_kind(k).0) } else { plain_kind(k).0.to_string() }).collect();
                let tip: Vec<&str> = v.kinds.iter().map(|(k, _)| plain_kind(k).1).filter(|t| !t.is_empty()).collect();
                let r = ui.label(theme::dim(format!("{count} · {} · {}", size_m(size), kinds.join(", ")))).on_hover_text(format!("{:.0}×{:.0}×{:.0} ед. движка", size[0], size[1], size[2]));
                theme::mark(ui.ctx(), "brush:kind", r.rect);
                if !tip.is_empty() {
                    r.on_hover_text(tip.join("\n"));
                }
            } else {
                let r = ui.label(theme::dim(format!("{count} · {} · {}", size_m(size), v.owners))).on_hover_text(format!("{:.0}×{:.0}×{:.0} ед. движка", size[0], size[1], size[2]));
                theme::mark(ui.ctx(), "brush:kind", r.rect);
            }
        });
    });
    if !v.mats.is_empty() && !v.outline.as_ref().is_some_and(|o| o.editable) && !v.round.as_ref().is_some_and(|r| r.editable) {
        let short = |m: &str| if simple { crate::paint::name_of(m) } else { m.rsplit('/').next().unwrap_or(m).to_string() };
        let r = ui.label(theme::faint(v.mats.iter().take(3).map(|(m, n)| format!("{} ×{n}", short(m))).collect::<Vec<_>>().join(" · ")));
        if simple {
            r.on_hover_text(v.mats.iter().take(3).map(|(m, _)| m.as_str()).collect::<Vec<_>>().join("\n"));
        }
    }
    if let Some(t) = v.hollowed {
        let r = ui.label(egui::RichText::new(format!("Внутри пусто: стены по {t:.0} ед. Снаружи блок выглядит как прежде; голубой контур сквозь стены показал пустоту внутри.")).color(egui::Color32::from_rgb(115, 215, 255)));
        theme::mark(ui.ctx(), "brush:hollowed", r.rect);
    }
    if let Some(t) = &v.text {
        text_fields(ui, set, actions, v.ids.first().copied(), t);
    }
    if let Some(f) = &v.figure {
        let l = ui.label(theme::dim("Сменить фигуру — место и размер останутся"));
        theme::mark(ui.ctx(), "brush:fig_switch", l.rect);
        if let Some(k) = crate::ui::figdraw::gallery(ui, "brush:fig", Some(f.kind), &crate::ui::figdraw::sample) {
            if k != f.kind {
                actions.push(Action::Brush(BrushReq { op: "figure_edit".into(), brush: v.ids.first().copied(), fig: Some(crate::figure::format(&f.switched(k))), ..Default::default() }));
            }
        }
    }
    match &v.outline {
        Some(o) if o.editable => {
            let tip = if v.figure.is_some() {
                "Углы можно будет тянуть, но с первой же правкой фигура станет обычным блоком по контуру: её числа на карточке уйдут насовсем"
            } else {
                "Тяните угол; потяните сторону — появится новый угол; Backspace или Delete — убрать угол под мышью, Esc — готово"
            };
            let b = theme::chip(ui, set, Some(Icon::BlockOutline), "Править углы", None, false).on_hover_text(tip);
            theme::mark(ui.ctx(), "brush:outline_edit", b.rect);
            if b.clicked() {
                actions.tool_req = Some(crate::actions::ToolReq::OutlineEdit);
            }
        }
        Some(_) => {
            let text = if v.outline_plain { "Блок стал обычной постройкой: его разрезали или поменяли форму, углы и числа больше не правятся. {key:edit.undo} вернёт его." } else { "Это обычная постройка из блоков: раньше её поставили по точкам, но потом резали или меняли, и углы больше не правятся." };
            let r = ui.label(egui::RichText::new(crate::cmds::fill(text)).color(theme::WARN));
            theme::mark(ui.ctx(), "brush:outline_plain", r.rect);
        }
        None => {}
    }
    match &v.round {
        Some(r) if r.editable => {
            if let Some(w) = r.live().and_then(|x| x.heavy()) {
                let l = ui.label(egui::RichText::new(w).color(theme::WARN));
                theme::mark(ui.ctx(), "brush:round_heavy", l.rect);
            }
        }
        Some(r) => {
            let what = r.recipe.as_ref().map_or("труба или купол", |x| if x.kind == crate::roundblock::Kind::Pipe { "труба" } else { "купол" });
            let text = if v.outline_plain { format!("Это больше не {what}, а обычная постройка: её разрезали или поменяли форму, числа на карточке её больше не меняют. {{key:edit.undo}} вернёт как было.") } else { format!("Это обычная постройка из блоков: раньше это была {what}, но её резали или меняли, и числа на карточке её больше не меняют.") };
            let l = ui.label(egui::RichText::new(crate::cmds::fill(&text)).color(theme::WARN));
            theme::mark(ui.ctx(), "brush:outline_plain", l.rect);
        }
        None => {}
    }
    if v.off_turn > 0 {
        let r = ui.label(theme::faint("Повёрнут не на прямой угол: углы блока не на сетке. Так можно; соседние блоки ставьте вплотную к его граням, а не по сетке. ⟲ 90° сохраняет углы на сетке."));
        theme::mark(ui.ctx(), "brush:off_turn", r.rect);
    }
    if v.released > 0 {
        let r = ui.label(egui::RichText::new(format!("Постройка стала простыми блоками ({}): «Строить» её больше не правит. {} вернёт её.", v.released, crate::cmds::kt(crate::cmds::Cmd::Undo))).color(theme::WARN));
        theme::mark(ui.ctx(), "brush:released", r.rect);
    } else if v.built > 0 {
        let r = ui.label(theme::faint("Это постройка «Строить». Верх, лицо и свободный конец стены двигаются вместе с её размерами; вершины, разрез, полость и всё прочее сделают её простыми блоками."));
        theme::mark(ui.ctx(), "brush:built", r.rect);
    }
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
        let b = theme::chip(ui, set, Some(Icon::ToolFaces), "Материал и текстура…", None, false).on_hover_text(crate::cmds::fill("Инструмент «Грани» ({key:tool.faces}): материал всем выбранным блокам или по одной грани"));
        theme::mark(ui.ctx(), "brush:faces", b.rect);
        if b.clicked() {
            actions.tool_req = Some(crate::actions::ToolReq::Faces);
        }
        let b = theme::chip(ui, set, Some(Icon::ToolClip), "Отрезать по линии", None, false)
            .on_hover_text(crate::cmds::fill("Поставьте линию: {mouse:left} дважды по любой грани блока; блок режется по ней прямо вглубь или с наклоном. Потом оставьте обе части или нажмите {mouse:left} по ненужной"));
        theme::mark(ui.ctx(), "brush:clip", b.rect);
        if crate::ui::cutout::taken(&b) {
            actions.tool_req = Some(crate::actions::ToolReq::Clip);
        }
        let b = theme::chip(ui, set, Some(Icon::Hole), "Отверстие…", None, false)
            .on_hover_text(crate::cmds::fill("Круглое, квадратное или арка — насквозь или на глубину. Зажмите {mouse:left} в середине на грани и тяните — размер"));
        theme::mark(ui.ctx(), "brush:hole", b.rect);
        if crate::ui::cutout::taken(&b) {
            actions.tool_req = Some(crate::actions::ToolReq::Hole);
        }
        let b = theme::chip(ui, set, Some(Icon::ToolBevel), "Срезать угол", None, false)
            .on_hover_text("Нажмите на ребро блока и тяните поперёк грани: угол срежется ровно или скруглится");
        theme::mark(ui.ctx(), "brush:bevel", b.rect);
        if crate::ui::cutout::taken(&b) {
            actions.tool_req = Some(crate::actions::ToolReq::Bevel);
        }
        let b = theme::chip(ui, set, Some(Icon::Cutout), "Проём…", None, false)
            .on_hover_text(crate::cmds::fill("Дыра насквозь через стену или любой блок: прямоугольник, арка, круг или овал. Выберите форму, зажмите {mouse:left} на грани и тяните — так задаются место и размер.
Своей формой: поставьте блок там, где нужна дыра, выберите его вместе с тем, что резать, и нажмите «Вычесть»."));
        theme::mark(ui.ctx(), "brush:cut", b.rect);
        if crate::ui::cutout::taken(&b) {
            actions.tool_req = Some(crate::actions::ToolReq::Cutout);
        }
        let b = theme::chip(ui, set, Some(Icon::ShapeCut), "Вырезать форму…", None, false)
            .on_hover_text("Круг, прямоугольник, арка, многоугольник или своя форма по точкам — на любой грани блока. Потом: дыра насквозь или оставить от блока только эту форму.");
        theme::mark(ui.ctx(), "brush:shapecut", b.rect);
        if crate::ui::cutout::taken(&b) {
            actions.tool_req = Some(crate::actions::ToolReq::ShapeCut);
        }
    });
    if let Some(j) = &v.join {
        ui.horizontal(|ui| {
            let b = theme::chip(ui, set, Some(Icon::Join), "Состыковать", None, false)
                .on_hover_text(crate::cmds::fill("Последний выбранный обрежется по другому и встанет к нему встык: жёлтое уйдёт. Оба блока останутся. {key:edit.undo} вернёт как было"));
            theme::mark(ui.ctx(), "brush:join", b.rect);
            if b.clicked() {
                actions.push(req("join"));
            }
            let b = ui.button("Поменять").on_hover_text("Уступит другой блок");
            theme::mark(ui.ctx(), "brush:join_swap", b.rect);
            if b.clicked() {
                actions.push(req("join_swap"));
            }
        });
        if !j.overlap && !j.reach.is_empty() {
            let b = theme::chip(ui, set, Some(Icon::Reach), "Дотянуть", None, false)
                .on_hover_text(crate::cmds::fill("Последний выбранный вытянется гранью до другого по жёлтым линиям и встанет к нему встык; меняется только тот конец. {key:edit.undo} вернёт как было"));
            theme::mark(ui.ctx(), "brush:reach", b.rect);
            if b.clicked() {
                actions.push(req("reach"));
            }
        }
        let note = match (j.overlap, j.reach.is_empty()) {
            (true, _) => "жёлтое срежется: последний выбранный встанет встык к другому",
            (false, false) => "блоки не касаются: «Дотянуть» вытянет последний выбранный до другого по жёлтым линиям",
            (false, true) => "блоки не заходят друг в друга — срезать нечего",
        };
        let r = ui.label(egui::RichText::new(note).color(egui::Color32::from_rgb(235, 200, 40)));
        theme::mark(ui.ctx(), "brush:join_note", r.rect);
    }
    if !v.cuts.is_empty() {
        ui.add_space(6.0);
        theme::section(ui, "Проёмы");
        // along the wall and up or down, a grid cell at a press
        const STEP: f64 = 16.0;
        let m = |u: f64| format!("{:.2}", u / crate::tools::UNITS_PER_M as f64).replace('.', ",");
        for (k, c) in v.cuts.iter().enumerate() {
            let (mv, fill, size) = if c.boxed { ("hole_move", "hole_fill", "hole_size") } else { ("cut_move", "cut_fill", "cut_size") };
            let r = ui.label(egui::RichText::new(format!("{} · {} × {} м", c.name, m(c.w), m(c.h))).color(theme::TEXT)).on_hover_text(format!("{:.0} × {:.0} ед., низ на {:.0} ед. выше низа блока", c.w, c.h, c.z0));
            theme::mark(ui.ctx(), format!("hole:{k}"), r.rect);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                let along = |s: f64| [c.along[0] * s, c.along[1] * s, 0.0];
                for (code, text, tip, t, d) in [
                    ("left", "◀", "Сдвинуть вдоль", along(-STEP), [-STEP, 0.0, 0.0]),
                    ("right", "▶", "Сдвинуть вдоль", along(STEP), [STEP, 0.0, 0.0]),
                    ("down", "ниже", "Опустить", [0.0, 0.0, -STEP], [0.0, -STEP, 0.0]),
                    ("up", "выше", "Поднять", [0.0, 0.0, STEP], [0.0, STEP, 0.0]),
                ] {
                    let b = ui.small_button(text).on_hover_text(tip);
                    theme::mark(ui.ctx(), format!("hole:{k}:{code}"), b.rect);
                    if b.clicked() {
                        let req = if c.boxed { BrushReq { op: mv.into(), side: Some(k), t: Some(t), ..Default::default() } } else { BrushReq { op: mv.into(), side: Some(k), delta: Some(d), ..Default::default() } };
                        actions.push(Action::Brush(req));
                    }
                }
                let b = ui.small_button("Заделать").on_hover_text("Проём закроется, блок станет целым");
                theme::mark(ui.ctx(), format!("hole:{k}:fill"), b.rect);
                if b.clicked() {
                    actions.push(Action::Brush(BrushReq { op: fill.into(), side: Some(k), ..Default::default() }));
                }
            });
            // a typed or dragged number is held until it is let go, then the opening changes once
            let sz = [c.w, c.h, c.z0];
            let mut sides = c.sides;
            let mut changed = false;
            egui::Grid::new(("hole_size", k)).num_columns(4).spacing([6.0, 4.0]).show(ui, |ui| {
                for (j, (name, tip)) in [("ширина", "Ширина проёма; середина остаётся на месте"), ("высота", "Высота проёма; низ остаётся на месте"), ("от пола", "Низ проёма над низом стены; 0 — проём до самого низа, как дверь")].into_iter().enumerate() {
                    ui.label(theme::dim(name));
                    let lo = if j == 2 { 0.0 } else { crate::cutout::MIN_SIZE };
                    let (was, brush, op) = ([c.w, c.h, c.z0], v.ids.first().copied(), size);
                    let key = format!("hole_size:{k}:{j}");
                    let r = card_num(ui, actions, brush, &key, was[j], lo..=4096.0, 1.0, 0, " ед.", move |x| {
                        let mut sz = was;
                        sz[j] = x.round();
                        ((x - was[j]).abs() >= 0.5).then(|| Action::Brush(BrushReq { op: op.into(), brush, side: Some(k), size: Some(sz), ..Default::default() }))
                    });
                    theme::mark(ui.ctx(), format!("hole:{k}:size{j}"), r.on_hover_text(tip).rect);
                    if j == 1 {
                        ui.end_row();
                    }
                }
            });
            if c.sides > 0 {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(4.0, 4.0);
                    ui.label(theme::dim("сторон")).on_hover_text("На сколько ровных граней разбита кривая. Больше — круглее, но больше блоков");
                    for n in [8u32, 12, 16, 24] {
                        let r = ui.selectable_label(c.sides == n, n.to_string());
                        theme::mark(ui.ctx(), format!("hole:{k}:sides:{n}"), r.rect);
                        if r.clicked() && c.sides != n {
                            sides = n;
                            changed = true;
                        }
                    }
                });
            }
            if changed {
                actions.push(Action::Brush(BrushReq { op: size.into(), side: Some(k), size: Some(sz), sides: (sides != c.sides).then_some(sides), ..Default::default() }));
            }
            ui.add_space(4.0);
        }
    }
    ui.add_space(6.0);
    theme::section(ui, "Охват");
    ui.horizontal(|ui| {
        let reach = v.reach.map(|r| if REACH[r].is_finite() { format!("до {:.0} ед. от места выбора", REACH[r]) } else { "вся связка".into() }).unwrap_or_else(|| if simple { "отдельные блоки" } else { "отдельные блоки" }.into());
        if ui.button("−").on_hover_text("Меньше ( [ )").clicked() {
            actions.push(req("shrink"));
        }
        if ui.button("+").on_hover_text("Больше ( ] )").clicked() {
            actions.push(req("grow"));
        }
        ui.label(theme::dim(reach));
    });
    ui.horizontal(|ui| {
        let txt = if v.split_next { crate::cmds::fill("Нажмите {mouse:left} по блоку, где отделить…") } else { "Отделить отсюда".to_string() };
        if ui.selectable_label(v.split_next, txt).on_hover_text(crate::cmds::fill("Следующее нажатие {mouse:left} по блоку постройки отрезает его и всё, что держится только через него")).clicked() {
            actions.push(Action::Brush(BrushReq { op: "split_mode".into(), on: Some(!v.split_next), ..Default::default() }));
        }
    });
    let mut take = v.take_along;
    let r = ui.checkbox(&mut take, format!("вместе с вещами внутри ({})", v.carried_things())).on_hover_text(CARRY_TIP);
    theme::mark(ui.ctx(), "brush:take_along", r.rect);
    if r.hovered() {
        show_carry();
    }
    if r.changed() {
        actions.push(Action::Brush(BrushReq { op: "take_along".into(), on: Some(take), ..Default::default() }));
    }
    ui.add_space(6.0);
    theme::section(ui, "Действия");
    ui.horizontal_wrapped(|ui| {
        let b = ui.button("⟲ 90°").on_hover_text("Повернуть на 90° влево");
        theme::mark(ui.ctx(), "brush:rot_l", b.rect);
        if b.clicked() {
            actions.push(Action::Brush(BrushReq { op: "rotate".into(), deg: Some(90.0), ..Default::default() }));
        }
        let b = ui.button("⟳ 90°").on_hover_text("Повернуть на 90° вправо");
        theme::mark(ui.ctx(), "brush:rot_r", b.rect);
        if b.clicked() {
            actions.push(Action::Brush(BrushReq { op: "rotate".into(), deg: Some(-90.0), ..Default::default() }));
        }
        // the same commands the keys run on selected blocks, each with its key
        let b = |ui: &mut egui::Ui, icon: Icon, tip: &str, c: crate::cmds::Cmd, mark: &str| {
            // a square button as before, the cap in its corner when short enough
            let key = crate::ui::keycap::cmd(c);
            let (r, capped) = theme::icon_button_key(ui, set, icon, tip, false, true, 28.0, key.as_deref());
            theme::mark(ui.ctx(), mark.to_string(), r.rect);
            if let Some(k) = key.as_deref().filter(|_| capped) {
                crate::ui::keycap::note(ui.ctx(), mark.to_string(), k);
            }
            r.clicked()
        };
        if b(ui, Icon::Copy, &crate::cmds::fill("Копия рядом ({key:sel.duplicate})"), crate::cmds::Cmd::Duplicate, "brush:duplicate") {
            actions.push(req("duplicate"));
        }
        if b(ui, Icon::Ground, "Поставить на землю по нижней грани", crate::cmds::Cmd::Ground, "brush:ground") {
            actions.push(req("ground"));
        }
        if b(ui, Icon::Hide, &crate::ui::hidden_tip(), crate::cmds::Cmd::Hide, "brush:hide") {
            actions.push(req("hide"));
        }
        if b(ui, Icon::Delete, "Удалить", crate::cmds::Cmd::Delete, "brush:delete") {
            actions.push(Action::Brush(BrushReq { op: "delete".into(), ask: Some(true), ..Default::default() }));
        }
    });
    let r = theme::chip(ui, set, Some(Icon::PrefabSave), "Сохранить как заготовку", None, false).on_hover_text("Такие же блоки потом ставятся из каталога («Мои заготовки») в любом месте и на другой карте");
    theme::mark(ui.ctx(), "brush:prefab", r.rect);
    if r.clicked() {
        crate::prefab::ASK.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    if let Some(h) = v.height {
        ui.label(if h.bad() { egui::RichText::new(h.text()).color(theme::WARN) } else { theme::dim(h.text()) });
    }
    let mut plates: Vec<u64> = v.gaps.iter().map(|g| g.plate).collect();
    plates.dedup();
    for plate in plates {
        let Some(g) = crate::gaps::widest(&v.gaps, plate) else { continue };
        let r = ui.add(egui::Label::new(egui::RichText::new(gap_text(g)).color(theme::WARN)).wrap());
        theme::mark(ui.ctx(), format!("gap:text:{plate}"), r.rect);
        if close_gap_button(ui, set, format!("gap:close:{plate}")) {
            actions.push(Action::Brush(BrushReq { op: "close_gap".into(), brush: Some(plate), ..Default::default() }));
        }
    }
    crate::repeat::card_ui(ui, set, actions);
    ui.add_space(6.0);
    theme::section(ui, "Размер и место");
    size_and_place(ui, actions, v);
    ui.add_space(6.0);
    theme::section(ui, "Форма");
    if v.count == 1 {
        let b = ui.button("Скат").on_hover_text(crate::cmds::fill("Верхние рёбра и углы: зажмите {mouse:left} на одном из них и тяните вверх или вниз — верх станет скатом"));
        theme::mark(ui.ctx(), "brush:slope", b.rect);
        if b.clicked() {
            actions.tool_req = Some(crate::actions::ToolReq::Slope);
        }
    }
    let tid = egui::Id::new("brush_hollow_t");
    let mut t: f64 = ui.data_mut(|d| d.get_temp(tid)).unwrap_or(HOLLOW_DEFAULT);
    // a pipe or dome has its own wall on the card above
    let round = v.round.as_ref().is_some_and(|r| r.editable);
    if !round {
    ui.horizontal(|ui| {
        let b = ui.button("Сделать полым").on_hover_text("Каждая грань станет стеной такой толщины, внутри будет пусто");
        theme::mark(ui.ctx(), "brush:hollow", b.rect);
        if b.clicked() {
            actions.push(Action::Brush(BrushReq { op: "hollow".into(), dist: Some(t), ..Default::default() }));
        }
        let r = ui.add(egui::DragValue::new(&mut t).range(1.0..=512.0).speed(1.0).suffix(" ед.")).on_hover_text("Толщина стен");
        theme::mark(ui.ctx(), "brush:hollow_t", r.rect);
    });
    }
    ui.data_mut(|d| d.insert_temp(tid, t));
    let cid = egui::Id::new("brush_tie_class");
    let mut class: String = ui.data_mut(|d| d.get_temp(cid)).unwrap_or_else(|| TIE_CLASSES[0].to_string());
    let in_world = v.owners == "мир" || v.owners.starts_with("мир ×");
    if simple {
        ui.horizontal(|ui| {
            let w = ui.add_enabled(!in_world, egui::Button::new("Сделать основой")).on_hover_text(plain_kind("мир").1);
            theme::mark(ui.ctx(), "brush:to_world", w.rect);
            if w.clicked() {
                actions.push(req("to_world"));
            }
            let detail = v.kinds.len() == 1 && v.kinds[0].0 == "func_detail";
            let b = ui.add_enabled(!detail, egui::Button::new("Сделать деталью")).on_hover_text(plain_kind("func_detail").1);
            theme::mark(ui.ctx(), "brush:tie", b.rect);
            if b.clicked() {
                actions.push(Action::Brush(BrushReq { op: "tie".into(), class: Some("func_detail".into()), ..Default::default() }));
            }
        });
    }
    ui.horizontal(|ui| {
        if simple {
            return;
        }
        let w = ui.add_enabled(!in_world, egui::Button::new("В мир")).on_hover_text("Блоки станут частью мира: режут видимость и держат карту закрытой");
        theme::mark(ui.ctx(), "brush:to_world", w.rect);
        if w.clicked() {
            actions.push(req("to_world"));
        }
        let b = ui.button("В сущность").on_hover_text("Блоки станут одной новой сущностью этого класса; func_detail не режет видимость");
        theme::mark(ui.ctx(), "brush:tie", b.rect);
        if b.clicked() {
            actions.push(Action::Brush(BrushReq { op: "tie".into(), class: Some(class.clone()), ..Default::default() }));
        }
        egui::ComboBox::from_id_salt("brush_tie_combo").selected_text(class.clone()).width(110.0).show_ui(ui, |ui| {
            for c in TIE_CLASSES {
                ui.selectable_value(&mut class, c.to_string(), c);
            }
        });
    });
    ui.data_mut(|d| d.insert_temp(cid, class));
    if v.count >= 2 && v.outline.is_none() && v.round.is_none() {
        let b = ui.button("Слить в один").on_hover_text("Блоки, которые вместе дают ровный выпуклый объём, станут одним блоком");
        theme::mark(ui.ctx(), "brush:merge", b.rect);
        if b.clicked() {
            actions.push(req("merge"));
        }
    }
    if !v.edges.is_empty() && v.outline.is_none() && v.round.is_none() && v.text.is_none() {
        edge_strip_rows(ui, set, actions, v);
    }
    if v.count >= 2 && v.cutter.is_some() {
        ui.horizontal(|ui| {
            let b = ui.button("Вычесть").on_hover_text("Красный блок вырезается из остальных выбранных и пропадает; остальные распадаются на ровные куски вокруг выреза");
            theme::mark(ui.ctx(), "brush:subtract", b.rect);
            if b.clicked() {
                actions.push(req("subtract"));
            }
            let b = ui.button("Поменять").on_hover_text("Вырезать другой из выбранных блоков");
            theme::mark(ui.ctx(), "brush:cutter_swap", b.rect);
            if b.clicked() {
                actions.push(req("cutter_swap"));
            }
        });
        let r = ui.label(egui::RichText::new("красный вырежется из остальных").color(egui::Color32::from_rgb(232, 90, 70)));
        theme::mark(ui.ctx(), "brush:cutter_note", r.rect);
    }
    ui.add_space(6.0);
    theme::section(ui, "Своё имя");
    // the typed name belongs to this selection; another brush starts from its own name
    let id = egui::Id::new(("brush_name", v.count, v.lo.map(f64::to_bits), v.hi.map(f64::to_bits)));
    let mut name: String = ui.data_mut(|d| d.get_temp::<String>(id)).unwrap_or_else(|| v.name.clone().unwrap_or_default());
    ui.horizontal(|ui| {
        let r = ui.add(egui::TextEdit::singleline(&mut name).hint_text("Хижина у дороги").desired_width(170.0));
        theme::mark(ui.ctx(), "brush:name", r.rect);
        if ui.add_enabled(!name.trim().is_empty(), egui::Button::new("Запомнить")).on_hover_text("Только имя: по нему эти блоки потом выбираются в списке ниже, и после пересборки карты").clicked() || (r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) && !name.trim().is_empty()) {
            actions.push(Action::Brush(BrushReq { op: "name".into(), name: Some(name.clone()), ..Default::default() }));
        }
    });
    ui.data_mut(|d| d.insert_temp(id, name));
    ui.label(theme::faint("Имя — чтобы потом найти и выбрать эти блоки. Чтобы ставить такие же в другом месте — «Сохранить как заготовку» выше."));
    names_list(ui, actions, v);
    ui.add_space(8.0);
    ui.label(theme::faint(crate::cmds::fill(if simple { "{mouse:double} или Ctrl + {mouse:left} — вся постройка; [ и ] — охват меньше и больше. Землю здесь не выбрать: она правится в «Земля»." } else { "{mouse:double} или Ctrl + {mouse:left} — вся постройка; [ и ] — охват меньше и больше. Земля (дисплейсменты) только для чтения." })));
    report
}

/// «Полоса вдоль края» on the card of plain blocks: the strip's width, height and shift, its material, and a
/// row per outer edge; the pointer over a row lights that edge in the view.
fn edge_strip_rows(ui: &mut egui::Ui, set: &IconSet, actions: &mut crate::actions::Actions, v: &BrushView) {
    ui.add_space(4.0);
    theme::section(ui, "Полоса вдоль края");
    let id = |k: &str| egui::Id::new(("edge_strip", k));
    let deep = v.edges[0].depth.round().max(1.0);
    let mut w: f64 = ui.data(|d| d.get_temp(id("w"))).unwrap_or(64.0);
    // the height starts as the block's own under the edge, so it is kept per block height
    let hid = egui::Id::new(("edge_strip", "h", deep as i64));
    let mut h: f64 = ui.data(|d| d.get_temp(hid)).unwrap_or(deep);
    let mut sh: f64 = ui.data(|d| d.get_temp(id("s"))).unwrap_or(0.0);
    ui.horizontal(|ui| {
        ui.label("ширина");
        let r = ui.add(crate::water::in_metres(egui::DragValue::new(&mut w).range(crate::edgestrip::WIDTH).speed(2.0))).on_hover_text("Насколько полоса выходит от края наружу");
        theme::mark(ui.ctx(), "brush:strip:width", r.rect);
        ui.label("высота");
        let r = ui.add(crate::water::in_metres(egui::DragValue::new(&mut h).range(crate::edgestrip::HEIGHT).speed(1.0))).on_hover_text("Толщина полосы сверху вниз; сразу — как у блока под краем");
        theme::mark(ui.ctx(), "brush:strip:height", r.rect);
    });
    ui.horizontal(|ui| {
        ui.label("выше края");
        let r = ui.add(egui::DragValue::new(&mut sh).range(crate::edgestrip::SHIFT).speed(1.0).suffix(" ед.")).on_hover_text("0 — вровень с краем; больше — полоса выше (бордюр, ограждение), меньше — ниже");
        theme::mark(ui.ctx(), "brush:strip:shift", r.rect);
    });
    ui.data_mut(|d| {
        d.insert_temp(id("w"), w.round());
        d.insert_temp(hid, h.round());
        d.insert_temp(id("s"), sh.round());
    });
    let main = v.mats.first().map(|m| m.0.to_uppercase()).unwrap_or_else(|| BOX_MATERIAL.to_string());
    let cur = v.strip_mat.clone().unwrap_or(main);
    fn pick(name: String) -> Action {
        Action::Brush(BrushReq { op: "strip_mat".into(), material: Some(name), ..Default::default() })
    }
    let tip = "Материал новой полосы";
    if let Some(k) = crate::ui::matrow::row(ui, "материал", "brush:strip:mat", &crate::road::EDGE_MATS, &cur, tip, pick) {
        actions.push(pick(crate::road::EDGE_MATS[k].1.to_string()));
    }
    for (k, e) in v.edges.iter().enumerate() {
        let row = ui.horizontal(|ui| {
            ui.label(format!("край {} · {}", k + 1, crate::water::metres(e.length())));
            let b = theme::chip(ui, set, Some(Icon::EdgeStrip), "Построить", None, false).on_hover_text(crate::cmds::fill("Полоса пойдёт вдоль подсвеченного края, повторяя его изгиб. {key:edit.undo} уберёт её"));
            theme::mark(ui.ctx(), format!("brush:strip:{k}"), b.rect);
            if b.clicked() {
                actions.push(Action::Brush(BrushReq { op: "edge_strip".into(), side: Some(k), size: Some([w.round(), h.round(), sh.round()]), material: Some(cur.clone()), ..Default::default() }));
            }
        });
        theme::mark(ui.ctx(), format!("brush:strip_row:{k}"), row.response.rect);
        if row.response.contains_pointer() {
            *EDGE_HOVER.lock().unwrap_or_else(|e| e.into_inner()) = Some((k, Instant::now()));
            ui.ctx().request_repaint();
        }
    }
    ui.label(theme::faint("Наведите на строку — край подсветится. Полоса строится один раз по нынешнему краю: если блок потом менять, она за ним не пойдёт."));
}

fn names_list(ui: &mut egui::Ui, actions: &mut crate::actions::Actions, v: &BrushView) {
    for (n, found, total) in &v.names {
        ui.horizontal(|ui| {
            let t = if found == total { format!("{n} · {total}") } else { format!("{n} · найдено {found} из {total}") };
            if ui.link(t).clicked() {
                actions.push(Action::Brush(BrushReq { op: "select_named".into(), name: Some(n.clone()), ..Default::default() }));
            }
            if ui.small_button("×").on_hover_text("Забыть имя").clicked() {
                actions.push(Action::Brush(BrushReq { op: "forget_name".into(), name: Some(n.clone()), ..Default::default() }));
            }
        });
    }
}

/// «Прижать»: the plate's side moves out onto the block it falls short of. True when clicked.
fn close_gap_button(ui: &mut egui::Ui, set: &IconSet, mark: String) -> bool {
    let r = theme::chip(ui, set, Some(Icon::CloseGap), "Прижать", None, false).on_hover_text("Край плиты дойдёт до стены или ляжет на неё — щель закроется, и свет по шву не пройдёт");
    theme::mark(ui.ctx(), mark, r.rect);
    r.clicked()
}

/// Brush rows of the problems window.
pub fn problems_section(ui: &mut egui::Ui, set: &IconSet, actions: &mut crate::actions::Actions, v: &BrushView) {
    if v.problems.is_empty() && v.forget == 0 {
        return;
    }
    ui.separator();
    ui.label(egui::RichText::new("Блоки").strong());
    for p in &v.problems {
        ui.horizontal(|ui| {
            let icon = match p.kind {
                BKind::Stale => Icon::WarnStale,
                BKind::Height => Icon::WarnHeight,
                BKind::Gap => Icon::WarnGap,
            };
            let (r, _) = ui.allocate_exact_size(egui::vec2(18.0, 18.0), egui::Sense::hover());
            if !icons::paint(ui.painter(), r, icon, theme::WARN, set) {
                icons::paint(ui.painter(), r, Icon::WarnFloating, theme::WARN, set);
            }
            ui.label(&p.text);
            let pos = [p.at[0] as f32, p.at[1] as f32, p.at[2] as f32 + 160.0];
            if theme::icon_button_sized(ui, set, Icon::Focus, "Показать место", false, true, 20.0).clicked() {
                actions.push(Action::Camera { pos: Some([pos[0] - 300.0, pos[1] - 300.0, pos[2] + 200.0]), ang: Some([30.0, 45.0]) });
                if !p.ids.is_empty() {
                    actions.push(Action::Brush(BrushReq { op: "select".into(), ids: Some(p.ids.clone()), ..Default::default() }));
                }
            }
            match p.kind {
                BKind::Stale => {
                    let r = ui.add_enabled(p.can_apply, egui::Button::new("применить всё равно сюда")).on_hover_text("Правка ляжет на похожий блок у старого места (или блок из правки встанет туда)");
                    theme::mark(ui.ctx(), format!("stale:apply:{}", p.key), r.rect);
                    if r.clicked() {
                        if p.confirm {
                            crate::disp_stale::ask(ui.ctx(), &p.key);
                        } else {
                            actions.push(Action::Brush(BrushReq { op: "stale_apply".into(), rec: Some(p.key.clone()), ..Default::default() }));
                        }
                    }
                    let r = ui.button("забыть").on_hover_text("Убрать эту правку из файла правок при сохранении; отменяется как любая правка");
                    theme::mark(ui.ctx(), format!("stale:forget:{}", p.key), r.rect);
                    if r.clicked() {
                        actions.push(Action::Brush(BrushReq { op: "stale_forget".into(), rec: Some(p.key.clone()), ..Default::default() }));
                    }
                }
                BKind::Height => {
                    if ui.button("поставить на землю по нижней грани").clicked() {
                        actions.push(Action::Brush(BrushReq { op: "ground".into(), ids: Some(p.ids.clone()), ..Default::default() }));
                    }
                }
                BKind::Gap => {
                    if close_gap_button(ui, set, format!("problems:gap:{}", p.key)) {
                        actions.push(Action::Brush(BrushReq { op: "close_gap".into(), brush: p.key.parse().ok(), ..Default::default() }));
                    }
                }
            }
        });
    }
    if v.forget > 0 {
        ui.label(theme::faint(format!("забыть при сохранении: {}", v.forget)));
    }
    if !v.ghosts.is_empty() {
        ui.label(theme::faint("Призрачная рамка в 3D-виде — последнее место блока, которого нет в этой сборке карты."));
    }
}
