//! Building tools: walls drawn by dragging on the ground, with joints, ghosts and one undo step per
//! operation. Every built part is a func_detail brush entity whose `rh_part` key says what it is
//! (parts.rs); its brushes are always regenerated from that, so an edit replaces the entity.

pub mod geom;
pub mod handbuilt;
pub mod plain;
pub mod edit;
pub mod follow;
pub mod house;
pub mod leaf;
pub mod plinth;
pub mod attic;
pub mod heal;
pub mod parts;
pub mod hatch;
pub mod roof;
pub mod roofhole;
pub mod skeleton;
pub mod site;
pub mod room;
pub mod tower;

use std::collections::{HashMap, HashSet};

use bevy::prelude::*;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::actions::{Action, ActionResult, Actions};
use crate::doc::SolidOwner;
use crate::editor::{self, Editor, ViewState};
use crate::render::{self, WfMaterial};
use crate::scene::{to_bevy, to_source};
use geom::{Mats, SideSpec, V2, Wall, add2, dot2, len2, mul2, seg_dist, sub2, unit2};
use parts::{Built, Part};

pub const UNITS_PER_M: f64 = 52.4934;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum Kind {
    #[default]
    Wall,
    Room,
    Floor,
    Ceiling,
    Opening,
    Roof,
    Stairs,
    Fence,
    Found,
    Tower,
    Ramp,
    Arch,
    /// A whole house at once, from ready sizes.
    House,
    /// Picks a built part and changes it.
    Edit,
}

impl Kind {
    pub const ALL: [Kind; 14] = [Kind::House, Kind::Wall, Kind::Room, Kind::Floor, Kind::Ceiling, Kind::Opening, Kind::Roof, Kind::Stairs, Kind::Fence, Kind::Found, Kind::Tower, Kind::Ramp, Kind::Arch, Kind::Edit];

    pub fn name(&self) -> &'static str {
        match self {
            Kind::Wall => "Стена",
            Kind::Room => "Комната",
            Kind::Floor => "Пол",
            Kind::Ceiling => "Потолок",
            Kind::Opening => "Проём",
            Kind::Roof => "Крыша",
            Kind::Stairs => "Лестница",
            Kind::Fence => "Ограда",
            Kind::Found => "Фундамент",
            Kind::Tower => "Башня",
            Kind::Ramp => "Клин",
            Kind::Arch => "Арка",
            Kind::House => "Дом целиком",
            Kind::Edit => "Править",
        }
    }

    /// Stable name for the control port and the tool rows.
    pub fn code(&self) -> &'static str {
        match self {
            Kind::Wall => "wall",
            Kind::Room => "room",
            Kind::Floor => "floor",
            Kind::Ceiling => "ceiling",
            Kind::Opening => "opening",
            Kind::Roof => "roof",
            Kind::Stairs => "stairs",
            Kind::Fence => "fence",
            Kind::Found => "found",
            Kind::Tower => "tower",
            Kind::Ramp => "ramp",
            Kind::Arch => "arch",
            Kind::House => "house",
            Kind::Edit => "edit",
        }
    }

    pub fn from_code(c: &str) -> Option<Kind> {
        Kind::ALL.iter().copied().find(|k| k.code() == c)
    }
}

/// Which material slot of the card the browser is choosing for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Slot {
    Out,
    In,
    Edge,
    Floor,
    Ceil,
    Roof,
    Under,
    Stone,
    StoneTop,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SnapKind {
    /// An end or corner of a built wall, or the chain's first point.
    End,
    /// On the line of a built wall.
    OnWall,
    /// Along 0/45/90° from the chain's last point.
    Angle,
    Grid,
    Free,
}

#[derive(Clone, Copy, Debug)]
pub struct Snap {
    pub p: V2,
    pub kind: SnapKind,
    /// Base and top of the wall snapped to, so a new wall carries on at its level.
    pub level: Option<(f64, f64)>,
}

/// A chain of walls being drawn.
#[derive(Clone, Debug)]
pub struct Draw {
    pub start: V2,
    pub first: V2,
    pub base: f64,
    pub top: f64,
    /// Window position of the left press, while the button is held, and the point it snapped to.
    pub press: Option<Vec2>,
    pub press_at: Option<(V2, f64, f64)>,
    pub segs: usize,
    /// Stands on a storey below, not on the ground: no foot into the ground.
    pub upper: bool,
}

/// A room wall being dragged by its arrow.
#[derive(Clone, Debug)]
pub struct Grab {
    pub ent: u64,
    pub n: V2,
    /// Height of the plane the cursor slides on, and where on it the drag began.
    pub z: f64,
    pub from: V2,
    pub by: f64,
}

/// The outline last found among walls put up by hand, while the blocks and the wish stay the same.
struct HandCache {
    key: String,
    at: V2,
    hit: ([f64; 3], V2),
    found: Result<(handbuilt::Outline, V2), String>,
}

#[derive(Resource)]
pub struct BuildUi {
    pub kind: Kind,
    /// «Приставная лестница» was pressed on the card: the window switches to that tool.
    pub want_ladder: bool,
    pub height: f64,
    pub thick: f64,
    pub sink: f64,
    pub mats: Mats,
    /// Floor top (also the top of a ceiling) and ceiling underside.
    pub fm: String,
    pub cm: String,
    /// A room comes with a floor and a ceiling.
    pub room_floor: bool,
    pub room_ceiling: bool,
    pub grab: Option<Grab>,
    /// Room wall arrows in the window, for the checks.
    pub handles: Vec<(u64, Option<[f32; 2]>)>,
    /// The floor or ceiling tool would fill the room around this point on a click.
    pub fill_ok: Option<V2>,
    fill_at: Option<V2>,
    /// Walls put up by hand: blocks Shift+click added to the outline or took out of it.
    pub felt_add: Vec<u64>,
    pub felt_skip: Vec<u64>,
    /// The blocks of the outline last shown.
    felt_shown: Vec<u64>,
    /// The room last aimed at among walls put up by hand: its point and the height it was traced at.
    hand_at: Option<(V2, f64)>,
    hand_cache: Option<HandCache>,
    /// What the person should know about the part shown, in a sentence.
    pub hand_note: Option<String>,
    /// The footprint last aimed at stands on a slope: it and the fall of the ground under it.
    pub steep: Option<(Vec<V2>, f64)>,
    /// Walls of an older version found when the map was opened: what the offer to rebuild them says.
    pub heal_offer: Option<String>,
    /// The map the older walls were last looked for in, so the offer comes once per opening.
    pub heal_seen: Option<u64>,
    /// «Выровнять все» was pressed on the offer.
    pub heal_now: bool,
    /// «Не сейчас»: the offer stays in «Проблемы» only.
    pub heal_later: bool,
    /// «Выровнять площадку» was pressed on the card.
    pub level_site: bool,
    /// The opening card: which ready opening, and its size.
    pub op_kind: usize,
    pub op_w: f64,
    pub op_h: f64,
    pub op_z0: f64,
    pub op_arch: bool,
    pub slide: Option<Slide>,
    pub hover_op: Option<(u64, usize)>,
    /// Ready dormer, index into roofhole::DORMERS.
    pub dormer: usize,
    /// An opening in a roof being dragged: roof, opening, and the cursor's offset from its middle in plan.
    pub roof_slide: Option<(u64, usize, V2)>,
    /// A ceiling hatch being dragged: ceiling, hole, and the cursor's offset from its middle.
    pub hatch_slide: Option<(u64, usize, V2)>,
    pub hover_roof: Option<(u64, usize)>,
    /// A hatch in a floor or ceiling is under the cursor in «Проём».
    pub hover_hatch: bool,
    /// Alt is held over the wall or room tool: the wall's height follows the mouse.
    pub alt_hold: Option<AltHold>,
    /// Esc gave the height back during an Alt hold: Alt does nothing more until it is let go.
    pub alt_off: bool,
    /// New doors, windows and gates get a leaf model.
    pub op_leaf: bool,
    /// Expected t-junction indices in use (see `seam_budget`), refreshed each frame the tool is on.
    pub seams: Option<f64>,
    /// The room whose wall arrows are shown.
    pub active_room: Option<String>,
    place: Option<HouseReq>,
    /// The roof card: shape (index into roof::SHAPES), pitch in degrees, overhang, gables filled, the
    /// ridge turned by R, and the cover and underside materials.
    pub roof_shape: usize,
    pub pitch: f64,
    pub over: f64,
    pub gables: bool,
    pub roof_turn: usize,
    /// What goes under the roof, index into attic::ATTICS.
    pub attic: usize,
    pub mr: String,
    pub mu: String,
    /// Stairs: rise to the next floor and width. Fence: kind (index into site::FENCES) and height.
    /// Foundation: height above the highest ground under it, and its stone.
    pub rise: f64,
    pub stair_w: f64,
    pub fence_kind: usize,
    pub fence_h: f64,
    pub found_h: f64,
    /// Battlements on new walls, rooms and towers, and their height.
    pub crenel: bool,
    pub crenel_h: f64,
    /// Tower: shape (index into tower::TOWERS), floor and deck inside. `tower_r` is the radius the card
    /// shows for a picked tower.
    pub tower_shape: usize,
    pub tower_r: f64,
    pub tower_floor: bool,
    pub tower_deck: bool,
    /// Wedge: rise and width.
    pub ramp_rise: f64,
    pub ramp_w: f64,
    /// Free-standing arch: width of the piers beside its opening.
    pub arch_pier: f64,
    /// Fence: a click on a built fence puts a gate in it.
    pub fence_gate: bool,
    /// «Дом целиком»: size (index into house::SIZES), rooms, quarter turns, door and window leaves.
    pub house_size: usize,
    pub house_rooms: usize,
    pub house_turn: usize,
    pub house_leaf: bool,
    /// A copy of a whole house following the cursor: its parts and quarter turns.
    pub copy: Option<(Vec<u64>, usize)>,
    /// Rooms and walls on bare ground stand on a plinth this high over the ground, flush with the walls or
    /// standing out past them.
    pub plinth: bool,
    pub plinth_h: f64,
    pub plinth_out: bool,
    /// The plinth takes `stone` and `stone_top`; else the walls' outer side.
    pub plinth_own: bool,
    pub stone: String,
    pub stone_top: String,
    /// Working level: walls stand on this height instead of the ground.
    pub level: Option<f64>,
    pub draw: Option<Draw>,
    pub snap: Option<Snap>,
    /// Shown next to the cursor: what to do, and the length being drawn.
    pub hint: String,
    pub readout: Option<String>,
    pub cursor_px: Option<Vec2>,
    /// The card asked the material browser for this slot.
    pub picking: Option<Slot>,
    pub error: Option<String>,
    /// Base and top of the last wall put down, for «Этаж выше».
    pub last_base: Option<f64>,
    pub last_top: Option<f64>,
    /// «Править»: the picked part, a handle being dragged, the handles in the window (for the checks),
    /// and where a click began.
    pub sel: Option<edit::Sel>,
    pub egrab: Option<edit::EGrab>,
    pub ehandles: Vec<(String, Option<[f32; 2]>)>,
    /// «Проём» over a block that is no part of «Строить»: what the pointer is on, and a hole being slid.
    pub plain: plain::State,
    /// The map the card's materials were last set for.
    pub preset_for: Option<std::path::PathBuf>,
    /// The picked line part's ends in map units, for the exact fields of «Полный».
    pub ends: Option<[V2; 2]>,
    /// «Полный» mode: the card shows exact numbers.
    pub expert: bool,
    sel_press: Option<Vec2>,
    rmb_spent: bool,
    ghost_key: String,
    last_release: Option<(std::time::Instant, Vec2)>,
    /// Each kind with walls keeps its own numbers: a thick tower does not make the next wall thick.
    shapes: HashMap<Kind, Shape>,
    /// What the card held before «Править» loaded a picked part's values into it; back on leaving it.
    before_edit: Option<Params>,
}

/// The numbers a wall-like kind keeps for itself.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub height: f64,
    pub thick: f64,
    pub sink: f64,
    pub crenel: bool,
    pub crenel_h: f64,
    pub plinth: bool,
    pub plinth_h: f64,
    pub plinth_out: bool,
}

impl Default for Shape {
    fn default() -> Self {
        Self { height: 144.0, thick: 12.0, sink: 16.0, crenel: false, crenel_h: 24.0, plinth: true, plinth_h: 16.0, plinth_out: false }
    }
}

/// Kinds that keep their own wall numbers.
pub fn has_shape(k: Kind) -> bool {
    matches!(k, Kind::Wall | Kind::Room | Kind::Tower | Kind::Arch | Kind::Ceiling | Kind::House)
}

/// A whole house is built of rooms: it keeps the numbers of «Комната».
fn shape_of(k: Kind) -> Kind {
    if k == Kind::House { Kind::Room } else { k }
}

/// Everything `edit::select` writes into the card.
#[derive(Clone)]
struct Params {
    shape: Shape,
    mats: Mats,
    fm: String,
    cm: String,
    mr: String,
    mu: String,
    stone: String,
    stone_top: String,
    tower_r: f64,
    tower_shape: usize,
    found_h: f64,
    roof_shape: usize,
    pitch: f64,
    over: f64,
    gables: bool,
    stair_w: f64,
    rise: f64,
    fence_kind: usize,
    fence_h: f64,
    ramp_w: f64,
    ramp_rise: f64,
}

impl Default for BuildUi {
    fn default() -> Self {
        Self {
            kind: Kind::Wall,
            want_ladder: false,
            height: 144.0,
            thick: 12.0,
            sink: 16.0,
            mats: Mats { out: "CS_ITALY/STONEWALL02".into(), inn: "CS_ITALY/MARKETWALL03B".into(), edge: "WOOD/MILBEAMS002".into() },
            fm: "WOOD/WOODFLOOR005A".into(),
            cm: "WOOD/MILBEAMS002".into(),
            room_floor: true,
            room_ceiling: true,
            grab: None,
            handles: Vec::new(),
            fill_ok: None,
            felt_add: Vec::new(),
            felt_skip: Vec::new(),
            felt_shown: Vec::new(),
            hand_at: None,
            hand_cache: None,
            hand_note: None,
            steep: None,
            heal_offer: None,
            heal_seen: None,
            heal_now: false,
            heal_later: false,
            level_site: false,
            fill_at: None,
            op_kind: 0,
            op_w: OPENINGS[0].2,
            op_h: OPENINGS[0].3,
            op_z0: OPENINGS[0].4,
            op_arch: OPENINGS[0].5,
            slide: None,
            hover_op: None,
            dormer: 1,
            roof_slide: None,
            hatch_slide: None,
            hover_roof: None,
            alt_hold: None,
            alt_off: false,
            hover_hatch: false,
            op_leaf: false,
            seams: None,
            active_room: None,
            place: None,
            roof_shape: 0,
            pitch: 40.0,
            over: 16.0,
            gables: true,
            roof_turn: 0,
            attic: 0,
            mr: "WOOD/SHINGLES004".into(),
            mu: "WOOD/MILBEAMS002".into(),
            rise: 144.0,
            stair_w: 48.0,
            fence_kind: 0,
            fence_h: 48.0,
            found_h: 16.0,
            crenel: false,
            crenel_h: 24.0,
            tower_shape: 0,
            tower_r: 96.0,
            tower_floor: true,
            tower_deck: true,
            ramp_rise: 48.0,
            ramp_w: 64.0,
            arch_pier: 24.0,
            fence_gate: false,
            house_size: 1,
            house_rooms: 2,
            house_turn: 0,
            house_leaf: false,
            copy: None,
            plinth: true,
            plinth_h: 16.0,
            plinth_out: false,
            plinth_own: false,
            stone: "STONE/STONEWALL013".into(),
            stone_top: "CONCRETE/CONCRETEFLOOR001A".into(),
            preset_for: None,
            level: None,
            draw: None,
            snap: None,
            hint: String::new(),
            readout: None,
            cursor_px: None,
            picking: None,
            error: None,
            last_base: None,
            last_top: None,
            sel: None,
            egrab: None,
            ehandles: Vec::new(),
            plain: plain::State::default(),
            ends: None,
            expert: false,
            sel_press: None,
            rmb_spent: false,
            ghost_key: String::new(),
            last_release: None,
            shapes: HashMap::new(),
            before_edit: None,
        }
    }
}

impl BuildUi {
    /// A drag under the left button: a wall or an area being pulled, a wall top or a part being moved.
    pub fn held(&self) -> bool {
        self.draw.as_ref().is_some_and(|d| d.press.is_some()) || self.grab.is_some() || self.egrab.is_some() || self.slide.is_some() || self.roof_slide.is_some() || self.hatch_slide.is_some() || self.plain.slide.is_some()
    }

    /// Esc: drops the chain being drawn. False when there was nothing to drop.
    pub fn back(&mut self) -> bool {
        if let Some(h) = self.alt_hold.take() {
            self.height = h.was;
            if let Some(d) = self.draw.as_mut() {
                d.top = d.base + h.base as f64;
                if let Some(p) = d.press_at.as_mut() {
                    p.2 = p.1 + h.base as f64;
                }
            }
            self.alt_off = true;
            return true;
        }
        if !self.felt_add.is_empty() || !self.felt_skip.is_empty() {
            self.felt_add.clear();
            self.felt_skip.clear();
            self.ghost_key.clear();
            return true;
        }
        if self.picking.take().is_some() || self.grab.take().is_some() || self.slide.take().is_some() || self.roof_slide.take().is_some() || self.hatch_slide.take().is_some() || self.egrab.take().is_some() || self.copy.take().is_some() {
            self.ghost_key.clear();
            return true;
        }
        self.draw.take().is_some() || self.sel.take().is_some() || self.plain.slide.take().is_some()
    }

    /// Battlement height for new walls, 0 when off.
    pub fn crenel_now(&self) -> f64 {
        if self.crenel { self.crenel_h } else { 0.0 }
    }

    pub fn shape(&self) -> Shape {
        Shape { height: self.height, thick: self.thick, sink: self.sink, crenel: self.crenel, crenel_h: self.crenel_h, plinth: self.plinth, plinth_h: self.plinth_h, plinth_out: self.plinth_out }
    }

    /// The plinth new walls on the ground get: none, or its ledge with its top and side materials.
    /// `on` and `out` stand in for the card's; `wall_out` is the outer side of the walls going on it.
    pub fn plinth_spec(&self, on: Option<bool>, out: Option<bool>, wall_out: &str) -> Option<(f64, String, String)> {
        if !on.unwrap_or(self.plinth) {
            return None;
        }
        let ledge = if out.unwrap_or(self.plinth_out) { plinth::LEDGE } else { 0.0 };
        Some(if self.plinth_own { (ledge, self.stone_top.clone(), self.stone.clone()) } else { (ledge, wall_out.to_string(), wall_out.to_string()) })
    }

    fn set_shape(&mut self, s: Shape) {
        (self.height, self.thick, self.sink, self.crenel, self.crenel_h, self.plinth, self.plinth_h, self.plinth_out) = (s.height, s.thick, s.sink, s.crenel, s.crenel_h, s.plinth, s.plinth_h, s.plinth_out);
    }

    fn params(&self) -> Params {
        Params {
            shape: self.shape(),
            mats: self.mats.clone(),
            fm: self.fm.clone(),
            cm: self.cm.clone(),
            mr: self.mr.clone(),
            mu: self.mu.clone(),
            stone: self.stone.clone(),
            stone_top: self.stone_top.clone(),
            tower_r: self.tower_r,
            tower_shape: self.tower_shape,
            found_h: self.found_h,
            roof_shape: self.roof_shape,
            pitch: self.pitch,
            over: self.over,
            gables: self.gables,
            stair_w: self.stair_w,
            rise: self.rise,
            fence_kind: self.fence_kind,
            fence_h: self.fence_h,
            ramp_w: self.ramp_w,
            ramp_rise: self.ramp_rise,
        }
    }

    fn put_params(&mut self, p: Params) {
        self.set_shape(p.shape);
        self.mats = p.mats;
        (self.fm, self.cm, self.mr, self.mu, self.stone, self.stone_top) = (p.fm, p.cm, p.mr, p.mu, p.stone, p.stone_top);
        (self.tower_r, self.tower_shape, self.found_h) = (p.tower_r, p.tower_shape, p.found_h);
        (self.roof_shape, self.pitch, self.over, self.gables) = (p.roof_shape, p.pitch, p.over, p.gables);
        (self.stair_w, self.rise, self.fence_kind, self.fence_h, self.ramp_w, self.ramp_rise) = (p.stair_w, p.rise, p.fence_kind, p.fence_h, p.ramp_w, p.ramp_rise);
    }

    /// Another kind in hand: whatever was being drawn or picked goes, the kind's own numbers come back,
    /// and the values «Править» loaded from a picked part stay with that part.
    pub fn set_kind(&mut self, k: Kind) {
        if self.kind == k {
            return;
        }
        let old = self.kind;
        if old == Kind::Edit {
            if let Some(p) = self.before_edit.take() {
                self.put_params(p);
            }
        } else if has_shape(old) {
            let s = self.shape();
            self.shapes.insert(shape_of(old), s);
        }
        if k == Kind::Edit {
            self.before_edit = Some(self.params());
        } else if has_shape(k) {
            let s = self.shapes.get(&shape_of(k)).copied().unwrap_or_default();
            self.set_shape(s);
        }
        self.kind = k;
        self.draw = None;
        self.grab = None;
        self.slide = None;
        self.roof_slide = None;
        self.hatch_slide = None;
        self.sel = None;
        self.egrab = None;
        self.plain = plain::State::default();
        self.copy = None;
    }

    /// One storey for stairs and wedges «на этаж»: the height of a wall, whatever kind the card showed
    /// before (a tower's 256 is not a floor).
    pub fn floor_h(&self) -> f64 {
        if self.kind == Kind::Wall { self.height } else { self.shapes.get(&Kind::Wall).copied().unwrap_or_default().height }
    }

    /// What the card shows: the picked part's kind in «Править».
    pub fn view_kind(&self) -> Kind {
        match (&self.kind, &self.sel) {
            (Kind::Edit, Some(s)) => s.view,
            (k, _) => *k,
        }
    }
}

/// A built part found in the map.
#[derive(Clone, Debug)]
pub struct Found {
    pub ent: u64,
    pub solids: Vec<u64>,
    pub built: Built,
}

/// A ring of this many walls and more is drawn smooth, like a round tower.
const ROUND_WALLS: usize = 10;

/// Groups among `add` whose walls close a ring of `ROUND_WALLS` or more equal walls.
fn round_groups(world: &World, add: &[(Built, Vec<Vec<SideSpec>>)]) -> HashSet<String> {
    let mut walls: HashMap<&str, Vec<&Wall>> = HashMap::new();
    for (b, _) in add {
        if let (Part::Wall(w), Some(g)) = (&b.part, &b.group) {
            walls.entry(g.as_str()).or_default().push(w);
        }
    }
    let cache = world.get_resource::<BuiltCache>();
    walls
        .into_iter()
        .filter(|(g, ws)| {
            // the walls being made close a ring themselves, or one wall of a ring already standing is remade
            let l = ws[0].len();
            let mids: Vec<V2> = ws.iter().map(|w| mul2(add2(w.a, w.b), 0.5)).collect();
            let c = mul2(mids.iter().fold([0.0, 0.0], |s, m| add2(s, *m)), 1.0 / mids.len() as f64);
            let r = len2(sub2(mids[0], c));
            let ring = ws.len() >= ROUND_WALLS && ws.iter().all(|w| (w.len() - l).abs() <= 0.5) && mids.iter().all(|m| (len2(sub2(*m, c)) - r).abs() <= 1.0);
            ring || cache.and_then(|c| tower::ring_of(&c.parts, g)).is_some_and(|rg| rg.n >= ROUND_WALLS)
        })
        .map(|(g, _)| g.to_string())
        .collect()
}

#[derive(Resource, Default)]
pub struct BuiltCache {
    rev: u64,
    pub parts: Vec<Found>,
}

/// The built parts found on the old map: revisions start again at 0 on the next one, so a cache kept by
/// revision alone could pass for the new map's.
pub fn map_replaced(world: &mut World) {
    if let Some(mut c) = world.get_resource_mut::<BuiltCache>() {
        *c = BuiltCache::default();
    }
}

#[derive(Component)]
struct GhostMesh;

#[derive(Resource, Default)]
struct GhostLines {
    lines: Vec<(Vec3, Vec3)>,
    marker: Option<(Vec3, SnapKind)>,
    /// From the marker down to the ground under it, when the part would start above the ground.
    drop: Option<(Vec3, Vec3)>,
    /// Arrows on room walls: where, which way, under the cursor.
    handles: Vec<(Vec3, Vec3, bool)>,
    /// A wall's foot and top while Alt sets its height.
    lift: Option<(Vec3, Vec3)>,
    /// Where a part would go but is refused, drawn red.
    bad: Vec<(Vec3, Vec3)>,
    /// Walls put up by hand a part is fitted to, and its outline.
    felt: Vec<(Vec3, Vec3)>,
}

#[derive(Default, Reflect, GizmoConfigGroup)]
struct GhostGizmos;

pub fn add(app: &mut App) {
    app.insert_gizmo_config(GhostGizmos, GizmoConfig { depth_bias: -0.5, line: GizmoLineConfig { width: 2.0, ..default() }, ..default() });
    app.init_resource::<BuildUi>().init_resource::<BuiltCache>().init_resource::<GhostLines>().add_systems(Update, (draw_lines, tidy, look_for_old_walls));
}

/// Another tool took over: the ghost and the chain go.
fn tidy(world: &mut World) {
    let on = world.get_resource::<crate::ui::UiState>().is_some_and(|u| u.tool == crate::ui::Tool::Build);
    if on {
        let s = seam_budget(world);
        if world.resource::<BuildUi>().seams != s {
            world.resource_mut::<BuildUi>().seams = s;
        }
        return;
    }
    let any = world.query_filtered::<Entity, With<GhostMesh>>().iter(world).next().is_some() || !world.resource::<GhostLines>().lines.is_empty() || !world.resource::<GhostLines>().felt.is_empty();
    if any {
        clear_ghost(world);
    }
    if !world.resource::<GhostLines>().handles.is_empty() {
        world.resource_mut::<GhostLines>().handles.clear();
    }
    let mut u = world.resource_mut::<BuildUi>();
    if u.draw.is_some() || u.grab.is_some() || !u.ghost_key.is_empty() || u.sel.is_some() || u.egrab.is_some() {
        u.draw = None;
        u.grab = None;
        u.sel = None;
        u.egrab = None;
        u.ghost_key.clear();
    }
    u.plain = plain::State::default();
    if !u.felt_add.is_empty() || !u.felt_skip.is_empty() {
        u.felt_add.clear();
        u.felt_skip.clear();
    }
}

fn draw_lines(mut g: Gizmos<GhostGizmos>, l: Res<GhostLines>, u: Option<Res<crate::ui::UiState>>) {
    if !u.is_some_and(|u| u.tool == crate::ui::Tool::Build) {
        return;
    }
    let c = Color::srgb(0.95, 0.78, 0.35);
    for (a, b) in &l.lines {
        g.line(*a, *b, c);
    }
    for (a, b) in &l.bad {
        g.line(*a, *b, Color::srgb(1.0, 0.3, 0.25));
    }
    for (a, b) in &l.felt {
        g.line(*a, *b, Color::srgb(0.35, 0.9, 1.0));
    }
    if let Some((p, k)) = l.marker {
        let col = match k {
            SnapKind::End => Color::srgb(0.35, 0.95, 0.55),
            SnapKind::OnWall => Color::srgb(0.4, 0.8, 1.0),
            _ => c,
        };
        let iso = Isometry3d::new(p + Vec3::Y * 0.5, Quat::from_rotation_x(std::f32::consts::FRAC_PI_2));
        g.circle(iso, 10.0, col);
        g.line(p, p + Vec3::Y * 48.0, col);
    }
    if let Some((top, ground)) = l.drop {
        // dashed down to the ground, with a ring where it lands
        let red = Color::srgb(1.0, 0.45, 0.35);
        let len = top.distance(ground);
        let n = (len / 16.0).ceil().max(1.0) as usize;
        for i in (0..n).step_by(2) {
            let a = top.lerp(ground, i as f32 / n as f32);
            let b = top.lerp(ground, ((i + 1) as f32 / n as f32).min(1.0));
            g.line(a, b, red);
        }
        g.circle(Isometry3d::new(ground + Vec3::Y * 0.5, Quat::from_rotation_x(std::f32::consts::FRAC_PI_2)), 6.0, red);
    }
    if let Some((a, b)) = l.lift {
        crate::ui::lift::mark(a, b, &mut g);
    }
    for (p, n, hot) in &l.handles {
        let col = if *hot { Color::srgb(1.0, 0.92, 0.55) } else { Color::srgb(0.85, 0.62, 0.28) };
        let s = if *hot { 1.4 } else { 1.0 };
        // an upright arrow takes its barbs from the side
        let side = n.cross(Vec3::Y).try_normalize().unwrap_or(Vec3::X);
        for k in [1.0f32, -1.0] {
            let tip = *p + *n * 16.0 * s * k;
            g.line(*p, tip, col);
            g.line(tip, tip - *n * 6.0 * s * k + side * 5.0 * s, col);
            g.line(tip, tip - *n * 6.0 * s * k - side * 5.0 * s, col);
        }
        let iso = Isometry3d::new(*p, Quat::from_rotation_x(std::f32::consts::FRAC_PI_2));
        g.circle(iso, 4.0 * s, col);
    }
}

// ------------------------------------------------------------------------------------------ the map

/// Built parts of the document, read again when it changed.
pub fn refresh(world: &mut World) {
    let rev = world.resource::<Editor>().revision;
    if world.resource::<BuiltCache>().rev == rev && rev != 0 {
        return;
    }
    let parts = {
        let ed = world.resource::<Editor>();
        let mut by: HashMap<u64, (Vec<u64>, Option<Built>)> = HashMap::new();
        let mut kvs: HashMap<u64, Option<Built>> = HashMap::new();
        for (sid, owner) in ed.doc.solids() {
            let Some(e) = owner.entity() else { continue };
            let b = kvs
                .entry(e)
                .or_insert_with(|| ed.doc.owner_kv(owner).and_then(|kv| kv.iter().find(|(k, _)| k == parts::KEY).and_then(|(_, v)| parts::parse(v))))
                .clone();
            if b.is_none() {
                continue;
            }
            let x = by.entry(e).or_insert_with(|| (Vec::new(), b));
            x.0.push(sid);
        }
        let mut v: Vec<Found> = by.into_iter().filter_map(|(ent, (mut solids, b))| {
            solids.sort();
            Some(Found { ent, solids, built: b? })
        }).collect();
        v.sort_by_key(|f| f.ent);
        v
    };
    let mut c = world.resource_mut::<BuiltCache>();
    c.parts = parts;
    c.rev = rev;
}

/// Once per opened map, whatever tool is on: walls an older version wrote, offered to be rebuilt flush.
fn look_for_old_walls(world: &mut World) {
    if !world.contains_resource::<crate::brushes::Brushes>() {
        return;
    }
    if std::mem::take(&mut world.resource_mut::<BuildUi>().heal_now) {
        refresh(world);
        let (old, _) = heal::stale(world);
        let done = heal::heal_plan(world, &old).and_then(|p| commit(world, "Выровнять старые стены", p).map(|_| ()));
        let mut u = world.resource_mut::<BuildUi>();
        u.heal_offer = None;
        if let Err(e) = done {
            u.error = Some(e);
        }
        return;
    }
    // per load of the document, not per path: the same file reopened after a change is looked at again
    let opened = world.resource::<Editor>().doc.opened;
    if world.resource::<BuildUi>().heal_seen == Some(opened) {
        return;
    }
    refresh(world);
    let (old, hand) = heal::stale(world);
    let mut u = world.resource_mut::<BuildUi>();
    u.heal_offer = heal::offer_text(old.len(), hand.len());
    u.heal_seen = Some(opened);
    u.heal_later = false;
}

/// A stair whose top end comes within reach of a door: the door's threshold height and the top end
/// moved onto the wall's face, so the last step is the doorstep and nothing pokes into the opening.
fn door_sill(walls: &[Wall], a: V2, b: V2) -> Option<(f64, V2)> {
    const REACH: f64 = 72.0;
    walls
        .iter()
        .flat_map(|w| w.openings.iter().map(move |o| (w, o)))
        // doors, gates and arches; not windows
        .filter(|(_, o)| o.z0 <= 48.0 && o.h >= 64.0)
        .filter_map(|(w, o)| {
            let d = w.dir();
            let off = |p: V2| geom::cross2(d, sub2(p, w.a));
            let u = dot2(sub2(b, w.a), d);
            let (oa, ob) = (off(a), off(b));
            let face = oa.signum() * w.t / 2.0;
            // a stair running along the wall never meets its face, whatever door it ends beside
            if oa.abs() <= w.t / 2.0 || (ob - oa).abs() < 1.0 || u < o.u0() - 24.0 || u > o.u1() + 24.0 || (ob - face) * oa.signum() > REACH {
                return None;
            }
            // where a → b meets the face on the stair's side
            let t = (face - oa) / (ob - oa);
            let top = if (ob - oa).abs() > 1e-9 && t > 0.0 { add2(a, mul2(sub2(b, a), t)) } else { b };
            Some(((ob - face).abs(), (w.base + o.z0, top)))
        })
        .min_by(|x, y| x.0.total_cmp(&y.0))
        .map(|x| x.1)
}

/// A stair pulled along a wall: both ends snap onto the wall's line, and the stair would stand half inside it.
/// It is moved across to stand against the face on the pointer's side; a stair that only meets a wall end on is
/// left as it is.
fn stair_off_wall(walls: &[Wall], a: V2, b: V2, half_w: f64, pointer: V2) -> (V2, V2) {
    if len2(sub2(b, a)) < 1.0 {
        return (a, b);
    }
    let run = unit2(sub2(b, a));
    // a parallel wall whose body the stair a–b overlaps
    let hits = |a: V2, b: V2, w: &Wall| -> bool {
        let (d, n) = (w.dir(), w.normal());
        if geom::cross2(run, d).abs() > 0.01 {
            return false;
        }
        let (oa, ob) = (dot2(sub2(a, w.a), n), dot2(sub2(b, w.a), n));
        let reach = w.t / 2.0 + half_w - 0.5;
        let (ua, ub) = (dot2(sub2(a, w.a), d), dot2(sub2(b, w.a), d));
        oa.abs() <= reach && ob.abs() <= reach && ua.max(ub) > 1.0 && ua.min(ub) < w.len() - 1.0
    };
    let walls: Vec<&Wall> = walls.iter().filter(|w| w.len() >= 1.0 && w.t.is_finite() && w.t > 0.0).collect();
    let Some(w) = walls.iter().find(|w| hits(a, b, w)) else { return (a, b) };
    let n = w.normal();
    let oa = dot2(sub2(a, w.a), n);
    let side = if dot2(sub2(pointer, w.a), n) < 0.0 { -1.0 } else { 1.0 };
    let shift = mul2(n, side * (w.t / 2.0 + half_w) - oa);
    let (a2, b2) = (add2(a, shift), add2(b, shift));
    // a corridor narrower than the stair, or a thicker wall further along the same line: no face it fits against,
    // so it is left where it was put
    if walls.iter().any(|w| hits(a2, b2, w)) {
        return (a, b);
    }
    (a2, b2)
}

/// The ground along a fence at its stations; empty where it is level, or not ground all the way.
pub(crate) fn fence_ground(world: &World, a: V2, b: V2) -> Vec<f64> {
    let l = len2(sub2(b, a));
    let n = (l / site::FENCE_STATION).ceil().max(1.0) as usize;
    let d = unit2(sub2(b, a));
    let g: Option<Vec<f64>> = (0..=n).map(|i| ground(world, add2(a, mul2(d, l * i as f64 / n as f64)), 1e5)).collect();
    match g {
        Some(g) if g.iter().any(|z| (z - g[0]).abs() > 0.5) => g,
        _ => Vec::new(),
    }
}

fn walls_of(parts: &[Found]) -> Vec<(u64, Wall)> {
    parts
        .iter()
        .filter_map(|f| match &f.built.part {
            Part::Wall(w) => Some((f.ent, w.clone())),
            _ => None,
        })
        .collect()
}

/// What an operation does: entities to drop and parts to write, with their brush sides.
pub struct Plan {
    pub remove: Vec<u64>,
    pub add: Vec<(Built, Vec<Vec<SideSpec>>)>,
    /// How many of `add` are neighbours redrawn for their joints.
    pub neighbours: usize,
    /// Plain brushes the plan replaces («Считать стеной»).
    pub drop_solids: Vec<u64>,
    /// Per part of `add`, the removed part it is known to be, written again (a neighbour redrawn for its
    /// joints, a part an operation carries over one for one). The rest are paired by place.
    pub from: Vec<Option<u64>>,
    /// Walls put up by hand the part was fitted to: their outline, and lines that show it.
    pub felt: Option<(handbuilt::Outline, Vec<([f64; 3], [f64; 3])>)>,
    /// What the person should know before the click, in a sentence.
    pub note: Option<String>,
}

fn touches(w: &Wall, o: &Wall) -> bool {
    if w.bottom >= o.top || o.bottom >= w.top {
        return false;
    }
    for p in [w.a, w.b] {
        for q in [o.a, o.b] {
            if len2(sub2(p, q)) < geom::JOIN_EPS {
                return true;
            }
        }
        if seg_dist(p, o.a, o.b).0 < geom::JOIN_EPS {
            return true;
        }
    }
    false
}

/// Two edges on one line running opposite ways and overlapping: the same wall seen from the rooms on
/// either side of it.
fn shared_edge(a: (V2, V2), b: (V2, V2)) -> bool {
    let d = sub2(a.1, a.0);
    let l = len2(d);
    if l < 1.0 {
        return false;
    }
    let u = mul2(d, 1.0 / l);
    let off = |p: V2| geom::cross2(u, sub2(p, a.0)).abs();
    if off(b.0) > 0.5 || off(b.1) > 0.5 || geom::dot2(u, sub2(b.1, b.0)) > 0.0 {
        return false;
    }
    let (s0, s1) = (geom::dot2(u, sub2(b.0, a.0)), geom::dot2(u, sub2(b.1, a.0)));
    s0.max(s1).min(l) - s0.min(s1).max(0.0) > 1.0
}

/// Joints of the walls after the change decide the brushes of every wall that changed and of the
/// walls touching them.
pub fn plan(parts: &[Found], remove: &[u64], add: Vec<Built>) -> Result<Plan, String> {
    let gone: HashSet<u64> = remove.iter().copied().collect();
    let existing = walls_of(parts);
    let changed: Vec<Wall> = existing
        .iter()
        .filter(|(e, _)| gone.contains(e))
        .map(|(_, w)| w.clone())
        .chain(add.iter().filter_map(|b| match &b.part {
            Part::Wall(w) => Some(w.clone()),
            _ => None,
        }))
        .collect();
    let mut remove: Vec<u64> = remove.to_vec();
    let mut add = add;
    let n_new = add.len();
    let mut from = vec![None; n_new];
    for f in parts {
        if gone.contains(&f.ent) {
            continue;
        }
        if let Part::Wall(w) = &f.built.part {
            if changed.iter().any(|c| touches(w, c) || touches(c, w)) {
                remove.push(f.ent);
                add.push(f.built.clone());
                from.push(Some(f.ent));
            }
        }
    }
    let regen: HashSet<u64> = remove.iter().copied().collect();
    // every wall standing after the change, the ones written now first
    let mut all: Vec<Wall> = add.iter().filter_map(|b| if let Part::Wall(w) = &b.part { Some(w.clone()) } else { None }).collect();
    let n_written = all.len();
    all.extend(existing.into_iter().filter(|(e, _)| !regen.contains(e)).map(|(_, w)| w));
    for i in 0..n_written {
        for j in 0..all.len() {
            if i != j && (j >= n_written || j > i) && geom::lies_along(&all[i], &all[j]) {
                return Err("стена ложится на другую стену".into());
            }
        }
    }
    let cuts = geom::joints(&all);
    let offs = geom::tex_offsets(&all);
    let mut out = Vec::with_capacity(add.len());
    let mut wi = 0;
    for b in add {
        let sides = match &b.part {
            Part::Wall(w) => {
                let k = wi;
                wi += 1;
                debug_assert!(k < n_written);
                geom::wall_sides(w, &cuts[k], offs[k])?
            }
            Part::Slab(s) => {
                if !geom::is_convex_ccw(&s.poly) || !s.holes.iter().all(|h| geom::is_convex_ccw(h)) {
                    return Err("пол или потолок должен быть выпуклым".into());
                }
                let pieces = geom::slab_pieces(&s.poly, &s.holes);
                if pieces.is_empty() {
                    return Err("проём во весь пол".into());
                }
                pieces.iter().map(|p| geom::slab_sides(p, s.z0, s.z1, &s.top, &s.bottom, &s.rim)).chain(s.ladders.iter().flat_map(|l| hatch::brushes(s, l))).collect()
            }
            Part::Roof(r) => roof::roof_brushes(r)?,
            Part::Stair(s) => site::stair_brushes(s)?,
            Part::Fence(f) => site::fence_brushes(f)?,
            Part::Ramp(r) => site::ramp_brushes(r)?,
        };
        out.push((b, sides));
    }
    let neighbours = out.len() - n_new;
    Ok(Plan { remove, add: out, neighbours, drop_solids: Vec::new(), from, felt: None, note: None })
}

/// How far over the ceiling a light cover reaches in from a wall's inner face.
const COVER_IN: f64 = 4.0;

/// Light covers for the build: a ceiling between walls that rise just past it gets, along each such wall, a strip
/// of TOOLS/TOOLSBLOCKLIGHT on the wall top, from its outer face to a little over the ceiling. vrad with -fast
/// lights the walls' inner faces a luxel past their top edge, in the open sliver over the ceiling, and that
/// row blends into the wall under it: a bright band, and its bounce lights the whole room. Covered from above it
/// stays dark. A small map with the editor's roofs is lit without -fast (plainbuild `args`: under a roof no cover
/// can help); every other quick build keeps -fast and these covers. Blocklight is not drawn and not solid, so nothing
/// changes in the game but the light. Added only to the text the compilers get, so it follows every wall and ceiling as they are at build time, old maps too.
pub fn light_covers(built: &[Built]) -> Vec<Vec<SideSpec>> {
    let walls: Vec<&Wall> = built.iter().filter_map(|b| if let Part::Wall(w) = &b.part { Some(w) } else { None }).collect();
    let roofs: Vec<&roof::Roof> = built.iter().filter_map(|b| if let Part::Roof(r) = &b.part { Some(r) } else { None }).collect();
    let mut out = Vec::new();
    for b in built {
        let Part::Slab(s) = &b.part else { continue };
        if s.kind != "ceiling" {
            continue;
        }
        let top = s.z1 + 2.0 * geom::RECESS;
        let n = s.poly.len();
        if n < 3 {
            continue;
        }
        let mid = mul2(s.poly.iter().fold([0.0, 0.0], |a, p| add2(a, *p)), 1.0 / n as f64);
        // a roof on these walls keeps the sky off already, and its attic may have lamps the strip would shade
        if roofs.iter().any(|r| (r.zb - top).abs() < 1.0 && room::inside(&r.rect, mid)) {
            continue;
        }
        for w in walls.iter().filter(|w| (w.top - top).abs() < 0.6 && w.len() >= 1.0) {
            let (d, nrm, l, t) = (w.dir(), w.normal(), w.len(), w.t);
            // the stretch of the wall a ceiling edge runs along, on either face of it
            let mut span: Option<(f64, f64, f64)> = None;
            for i in 0..n {
                let (p, q) = (s.poly[i], s.poly[(i + 1) % n]);
                let e = sub2(q, p);
                if len2(e) < 2.0 * geom::RECESS || geom::cross2(unit2(e), d).abs() > 0.01 {
                    continue;
                }
                let (op, oq) = (dot2(sub2(p, w.a), nrm), dot2(sub2(q, w.a), nrm));
                if (op.abs() - t / 2.0).abs() > 1.0 || (oq - op).abs() > 0.5 {
                    continue;
                }
                let (a0, a1) = {
                    let (x, y) = (dot2(sub2(p, w.a), d), dot2(sub2(q, w.a), d));
                    (x.min(y).max(0.0) - t, x.max(y).min(l) + t)
                };
                if a1 - a0 > 2.0 * t + 1.0 {
                    let side = op.signum();
                    span = Some(span.map_or((a0, a1, side), |(b0, b1, sd)| (b0.min(a0), b1.max(a1), sd)));
                }
            }
            let Some((a0, a1, side)) = span else { continue };
            let at = |a: f64, c: f64| add2(add2(w.a, mul2(d, a)), mul2(nrm, side * c));
            let (c0, c1) = (-t / 2.0, t / 2.0 + COVER_IN);
            let mut strip = vec![at(a0, c0), at(a1, c0), at(a1, c1), at(a0, c1)];
            if !geom::is_convex_ccw(&strip) {
                strip.reverse();
            }
            // a stairwell by the wall stays open to the storey above: no strip there rather than slivers round it
            if s.holes.iter().any(|h| geom::overlap_area(&strip, h) > 0.0) {
                continue;
            }
            out.push(geom::slab_sides(&strip, top, top + 1.0, geom::BLOCKLIGHT, geom::BLOCKLIGHT, geom::BLOCKLIGHT));
        }
    }
    out
}

/// The map text with `light_covers` added to the world, for the compilers.
pub fn with_light_covers(path: &std::path::Path, text: String) -> Result<String, String> {
    if !text.contains("slab1 k=ceiling") {
        return Ok(text);
    }
    let mut d = crate::doc::Doc::from_text(path.to_path_buf(), text)?;
    let built: Vec<Built> = d.heads().into_iter().filter_map(|(_, h)| h.get(parts::KEY).and_then(parts::parse)).collect();
    let nl = d.line_break();
    for sides in light_covers(&built) {
        let (sid, t) = geom::solid_text(&sides, nl, &mut || d.alloc_id());
        d.add_solid(sid, t, SolidOwner::World)?;
    }
    Ok(d.render())
}

/// For each part a plan adds, the entity of a part it removes that it takes over, if any.
fn reused_entities(world: &World, p: &Plan) -> Vec<Option<u64>> {
    let cache = world.resource::<BuiltCache>();
    let known = |i: usize| p.from.get(i).copied().flatten().filter(|e| p.remove.contains(e));
    let claimed: HashSet<u64> = (0..p.add.len()).filter_map(known).collect();
    let gone: Vec<(u64, &Built)> = p.remove.iter().filter(|e| !claimed.contains(e)).filter_map(|e| cache.parts.iter().find(|f| f.ent == *e).map(|f| (*e, &f.built))).collect();
    let open: Vec<usize> = (0..p.add.len()).filter(|i| known(*i).is_none()).collect();
    let paired = pair_entities(&gone, &open.iter().map(|i| &p.add[*i].0).collect::<Vec<_>>());
    let mut out: Vec<Option<u64>> = (0..p.add.len()).map(known).collect();
    for (k, i) in open.into_iter().enumerate() {
        out[i] = paired[k];
    }
    out
}

/// Plan and height box of a part from its recipe: lo x, lo y, lo z, hi x, hi y, hi z.
fn part_box(b: &Built) -> [f64; 6] {
    let mut bx = [f64::MAX, f64::MAX, f64::MAX, f64::MIN, f64::MIN, f64::MIN];
    let mut take = |q: V2, r: f64, z0: f64, z1: f64| {
        bx = [bx[0].min(q[0] - r), bx[1].min(q[1] - r), bx[2].min(z0), bx[3].max(q[0] + r), bx[4].max(q[1] + r), bx[5].max(z1)];
    };
    match &b.part {
        Part::Wall(w) => [w.a, w.b].iter().for_each(|q| take(*q, w.t / 2.0, w.bottom, w.top)),
        Part::Slab(s) => s.poly.iter().for_each(|q| take(*q, 0.0, s.z0, s.z1)),
        Part::Roof(r) => r.rect.iter().for_each(|q| take(*q, r.over, r.zb, r.zb + r.thick + 1.0)),
        Part::Stair(s) => [s.a, s.b].iter().for_each(|q| take(*q, s.w / 2.0, s.bottom, s.z1)),
        Part::Fence(f) => [f.a, f.b].iter().for_each(|q| take(*q, 2.0, f.bottom, f.base + f.h)),
        Part::Ramp(r) => [r.a, r.b].iter().for_each(|q| take(*q, r.w / 2.0, r.bottom, r.z1)),
    }
    bx
}

/// How much two part boxes share, as a share of both together (0 apart, 1 the same). A side thinner than a
/// unit counts as one, so flat boxes still overlap.
fn box_overlap(a: &[f64; 6], b: &[f64; 6]) -> f64 {
    let ext = |x: &[f64; 6], k: usize| (x[k + 3] - x[k]).max(1.0);
    let mut inter = 1.0;
    for k in 0..3 {
        let lo = a[k].max(b[k]);
        let hi = a[k + 3].min(b[k + 3]);
        if hi < lo {
            return 0.0;
        }
        inter *= (hi - lo).max(1.0).min(ext(a, k)).min(ext(b, k));
    }
    let vol = |x: &[f64; 6]| (0..3).map(|k| ext(x, k)).product::<f64>();
    inter / (vol(a) + vol(b) - inter).max(1e-9)
}

/// Which removed part's entity each added part takes over. Only within one kind and one room or house; the
/// pair whose boxes share the most goes first; a part split in two or two made one keeps the entity with
/// the piece sharing the most. Parts that pair as well crosswise get entities of their own. The one part of
/// its kind and room left on both sides is the same part moved off its old place. An entity keeps its name, outputs and editor data, so a wrong match would hand them to
/// another part.
fn pair_entities(gone: &[(u64, &Built)], add: &[&Built]) -> Vec<Option<u64>> {
    let key = |b: &Built| (std::mem::discriminant(&b.part), b.group.clone());
    let gb: Vec<[f64; 6]> = gone.iter().map(|(_, b)| part_box(b)).collect();
    let ab: Vec<[f64; 6]> = add.iter().map(|b| part_box(b)).collect();
    let mut pairs: Vec<(f64, usize, usize)> = Vec::new();
    for (i, b) in add.iter().enumerate() {
        for (j, (_, o)) in gone.iter().enumerate() {
            if key(b) == key(o) {
                let v = box_overlap(&ab[i], &gb[j]);
                if v > 0.0 {
                    pairs.push((v, i, j));
                }
            }
        }
    }
    pairs.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
    let mut out = vec![None; add.len()];
    let mut taken = vec![false; gone.len()];
    let mut unsure = vec![false; add.len()];
    let close = |a: f64, b: f64| (a - b).abs() <= 0.02 * a.max(b);
    for &(v, i, j) in &pairs {
        if out[i].is_some() || taken[j] || unsure[i] {
            continue;
        }
        // two new parts and two old ones that pair as well crosswise: no telling which is which
        let at = |a: usize, b: usize| pairs.iter().find(|x| x.1 == a && x.2 == b).map_or(0.0, |x| x.0);
        let swap = (0..add.len()).find(|&i2| i2 != i && out[i2].is_none() && close(at(i2, j), v) && (0..gone.len()).any(|j2| j2 != j && !taken[j2] && close(at(i, j2), v) && close(at(i2, j2), v)));
        if let Some(i2) = swap {
            unsure[i] = true;
            unsure[i2] = true;
            continue;
        }
        out[i] = Some(gone[j].0);
        taken[j] = true;
    }
    for i in 0..add.len() {
        if out[i].is_some() || unsure[i] {
            continue;
        }
        let k = key(add[i]);
        let free_add: Vec<usize> = (0..add.len()).filter(|&x| out[x].is_none() && key(add[x]) == k).collect();
        let free_gone: Vec<usize> = (0..gone.len()).filter(|&y| !taken[y] && key(gone[y].1) == k).collect();
        if let ([a], [g]) = (free_add.as_slice(), free_gone.as_slice()) {
            if !unsure[*a] {
                out[*a] = Some(gone[*g].0);
                taken[*g] = true;
            }
        }
    }
    out
}

/// Keys of a part's entity the builder writes itself; the rest (a name, a visgroup's mark) are the user's.
fn own_key(k: &str) -> bool {
    ["id", "classname", parts::KEY].iter().any(|x| k.eq_ignore_ascii_case(x))
}

/// What the entities of removed parts that no added part takes over carried of the user's (keys, outputs),
/// handed to the added part of the same kind sharing the most with each (two walls made one). Per added part.
fn carried_heads(world: &World, p: &Plan, reuse: &[Option<u64>]) -> (Vec<Option<crate::doc::Head>>, usize) {
    let cache = world.resource::<BuiltCache>();
    let ed = world.resource::<Editor>();
    let mut out: Vec<Option<crate::doc::Head>> = vec![None; p.add.len()];
    let mut unsure = 0;
    let ab: Vec<[f64; 6]> = p.add.iter().map(|(b, _)| part_box(b)).collect();
    for e in &p.remove {
        if reuse.contains(&Some(*e)) {
            continue;
        }
        let (Some(f), Some(h)) = (cache.parts.iter().find(|f| f.ent == *e), ed.doc.head(*e)) else { continue };
        if h.conn.trim().is_empty() && h.kv.iter().all(|(k, _)| own_key(k)) {
            continue;
        }
        let gb = part_box(&f.built);
        let mut near: Vec<(f64, usize)> = (0..p.add.len())
            .filter(|i| std::mem::discriminant(&p.add[*i].0.part) == std::mem::discriminant(&f.built.part))
            .map(|i| (box_overlap(&ab[i], &gb), i))
            .filter(|x| x.0 > 0.0)
            .collect();
        near.sort_by(|a, b| b.0.total_cmp(&a.0));
        // two parts that take as much of it: handing its name to either could be the wrong one
        if near.len() > 1 && near[0].0 - near[1].0 <= 0.02 * near[0].0 {
            unsure += 1;
            continue;
        }
        if let Some(&(_, i)) = near.first() {
            let c = out[i].get_or_insert_with(crate::doc::Head::default);
            for (k, v) in h.kv.iter().filter(|(k, _)| !own_key(k)) {
                if c.get(k).is_none() {
                    c.set(k, v.clone());
                }
            }
            c.conn = merged_conn(&c.conn, &h.conn, ed.doc.line_break());
        }
    }
    (out, unsure)
}

/// One connections block from two: the outputs of `extra` after those of `base`.
fn merged_conn(base: &str, extra: &str, nl: &str) -> String {
    if extra.trim().is_empty() {
        return base.to_string();
    }
    let rows = |c: &str| -> Vec<String> {
        let mut v = Vec::new();
        let mut depth = 0i32;
        for l in c.lines() {
            let t = l.trim();
            if depth >= 1 && t.starts_with('"') {
                v.push(t.to_string());
            }
            depth += t.matches('{').count() as i32 - t.matches('}').count() as i32;
        }
        v
    };
    let mut all = rows(base);
    for r in rows(extra) {
        if !all.contains(&r) {
            all.push(r);
        }
    }
    let mut out = format!("\tconnections{nl}\t{{{nl}");
    for r in all {
        out.push_str(&format!("\t\t{r}{nl}"));
    }
    out.push_str(&format!("\t}}{nl}"));
    out
}

/// Writes a plan as one undo step. Returns the entity ids of the parts it adds.
pub fn commit(world: &mut World, label: &str, p: Plan) -> Result<Vec<u64>, String> {
    seam_check(world, &p)?;
    let mut solids: Vec<(u64, Option<String>, SolidOwner)> = Vec::new();
    {
        let cache = world.resource::<BuiltCache>();
        let ed = world.resource::<Editor>();
        for e in &p.remove {
            if let Some(f) = cache.parts.iter().find(|f| f.ent == *e) {
                for s in &f.solids {
                    if let Some(o) = ed.doc.solid_owner(*s) {
                        solids.push((*s, None, o.clone()));
                    }
                }
            }
        }
    }
    // A part built anew keeps the entity of the part it replaces: the file
    // keeps its block, only the recipe and the brushes change, and undo after a save finds it again.
    let reuse = reused_entities(world, &p);
    let (carried, unsure) = carried_heads(world, &p, &reuse);
    let mut ents = Vec::new();
    let round = round_groups(world, &p.add);
    let mut heads = Vec::new();
    {
        let mut ed = world.resource_mut::<Editor>();
        let nl = ed.doc.line_break();
        for (((b, sides), old), extra) in p.add.iter().zip(&reuse).zip(&carried) {
            let recipe = parts::format(b);
            let eid = old.unwrap_or_else(|| ed.doc.alloc_id());
            ents.push(eid);
            let with = |h: &mut crate::doc::Head| {
                h.set(parts::KEY, recipe.clone());
                if let Some(x) = extra {
                    for (k, v) in &x.kv {
                        if h.get(k).is_none() {
                            h.set(k, v.clone());
                        }
                    }
                    h.conn = merged_conn(&h.conn, &x.conn, nl);
                }
            };
            let owner = match old.and_then(|e| ed.doc.head(e).map(|h| (e, h))) {
                // a part of the file keeps its block: only the recipe (and what a merged part brings) changes
                Some((e, before)) if ed.doc.has_slot(e) => {
                    let mut after = before.clone();
                    with(&mut after);
                    heads.push((eid, before, after));
                    SolidOwner::Entity(eid)
                }
                // one not saved yet: written anew with all it had
                Some((_, mut h)) => {
                    with(&mut h);
                    SolidOwner::New { id: eid, kv: h.kv.into_iter().filter(|(k, _)| k != "id").collect(), conn: h.conn }
                }
                None => {
                    let mut h = crate::doc::Head { kv: vec![("classname".to_string(), "func_detail".to_string())], conn: String::new() };
                    with(&mut h);
                    SolidOwner::New { id: eid, kv: h.kv, conn: h.conn }
                }
            };
            // the long faces of a round tower's walls shade as one curve; ends, reveals and caps stay sharp
            let along = match (&b.part, &b.group) {
                (Part::Wall(w), Some(g)) if round.contains(g) => Some(unit2(sub2(w.b, w.a))),
                _ => None,
            };
            for s in sides {
                let (sid, text) = geom::solid_text(s, nl, &mut || ed.doc.alloc_id());
                let text = match along {
                    Some(d) => crate::reshape::smooth_sides(&text, 1, |n| n[2].abs() < 0.01 && (n[0] * d[0] + n[1] * d[1]).abs() < 0.05),
                    None => text,
                };
                solids.push((sid, Some(text), owner.clone()));
            }
        }
    }
    let mut leaves = leaf_changes(world, &p);
    leaves.extend(hatch_changes(world, &p));
    editor::apply_mixed(world, label, leaves, solids)?;
    editor::join_heads(world, heads)?;
    refresh(world);
    if unsure > 0 {
        let msg = crate::cmds::fill("Имя и выходы убранной части не перенесены: две новые части стоят на её месте одинаково. Задайте их на нужной части заново ({key:edit.undo} вернёт как было)");
        crate::ui::modebar::say(world, msg, None);
    }
    // the slope note was for a place still to be built on; once something stands there it would level under it
    world.resource_mut::<BuildUi>().steep = None;
    Ok(ents)
}

/// Expected t-junction indices (BSP lump 39) a part adds on Widows Field, measured with h_cost.py. The
/// pieces of a wall, battlements and openings included, meet corner to corner and are kept from merging in
/// vbsp (geom::stagger), and slabs keep their corners off the walls' edges (geom::RECESS), so what is left
/// comes from roofs, from walls meeting in a straight line and from floors on a wall's foot.
pub fn seam_cost(p: &Part) -> usize {
    match p {
        Part::Wall(w) => SEAM_WALL + SEAM_OPENING * w.openings.len() + if w.bottom < w.base - 0.5 { SEAM_GROUND } else { 0 },
        Part::Slab(s) if s.kind == "found" => 0,
        Part::Slab(_) => SEAM_WALL,
        Part::Roof(_) => SEAM_ROOF,
        Part::Stair(_) | Part::Fence(_) | Part::Ramp(_) => 0,
    }
}

pub const SEAM_WALL: usize = 6;
pub const SEAM_OPENING: usize = 1;
pub const SEAM_ROOF: usize = 40;
/// A wall standing in bare ground: its foot cuts the ground brushes' faces (`h_cost.py --nofound --noplinth`).
pub const SEAM_GROUND: usize = 30;
/// Four walls, a floor and a ceiling.
pub const SEAM_ROOM: usize = 6 * SEAM_WALL;
pub const SEAM_LIMIT: f64 = 65_536.0;

/// The t-junction budget for the card: expected use now (last build plus the parts' cost since), or
/// None before the first build.
/// Refuses a change that would take the map's t-junction patches over the engine's limit: past it
/// vbsp stops patching and the game shows cracks. Removing parts is always allowed.
fn seam_check(world: &World, p: &Plan) -> Result<(), String> {
    let Some(used) = seam_budget(world) else { return Ok(()) };
    let cache = world.resource::<BuiltCache>();
    let gone: usize = p.remove.iter().filter_map(|e| cache.parts.iter().find(|f| f.ent == *e)).map(|f| seam_cost(&f.built.part)).sum();
    let added: usize = p.add.iter().map(|(b, _)| seam_cost(&b.part)).sum();
    if added <= gone || used + (added - gone) as f64 <= SEAM_LIMIT {
        return Ok(());
    }
    Err(format!(
        "не хватит места швов карты: нужно около {}, осталось {} из 65 536 — в игре были бы щели. Уберите крышу или комнату или пересоберите карту, чтобы уточнить запас",
        added - gone,
        (SEAM_LIMIT - used).max(0.0) as usize
    ))
}

pub fn seam_budget(world: &World) -> Option<f64> {
    let st = world.get_resource::<crate::limits::LimitsState>()?;
    let rows = crate::limits::rows(st.last.as_deref(), st.scan.as_ref().map(|s| &s.counts), st.base());
    let r = rows.into_iter().find(|r| r.def.id == "primindices")?;
    let last = r.last?;
    // the parts on the map right now, not the scan, which runs a moment behind the edits
    let Some(base) = st.base() else { return r.est.or(Some(last)) };
    let now: usize = world.get_resource::<BuiltCache>().map_or(0, |c| c.parts.iter().map(|f| seam_cost(&f.built.part)).sum());
    Some(last + now as f64 - base.seams as f64)
}

/// Built parts on the map by kind, for the statistics: label, parts, brushes.
pub fn built_summary(world: &World) -> Vec<(String, usize, usize)> {
    let Some(cache) = world.get_resource::<BuiltCache>() else { return vec![] };
    let mut by: Vec<(String, usize, usize)> = Vec::new();
    for f in &cache.parts {
        let k = match &f.built.part {
            Part::Wall(_) => "Стены",
            Part::Slab(s) if s.kind == "found" => "Фундаменты",
            Part::Slab(s) if s.kind == "ceiling" => "Потолки",
            Part::Slab(_) => "Полы",
            Part::Roof(_) => "Крыши",
            Part::Stair(_) => "Лестницы",
            Part::Fence(_) => "Ограды",
            Part::Ramp(_) => "Клинья",
        };
        match by.iter_mut().find(|x| x.0 == k) {
            Some(x) => {
                x.1 += 1;
                x.2 += f.solids.len();
            }
            None => by.push((k.to_string(), 1, f.solids.len())),
        }
    }
    by.sort_by(|a, b| b.1.cmp(&a.1));
    by
}

/// Leaf props after the plan: those of walls written again are matched by their key, so an unchanged
/// leaf is not touched.
fn leaf_changes(world: &mut World, p: &Plan) -> Vec<(u64, Option<crate::doc::Ent>)> {
    let Some(vfs) = world.get_resource::<crate::assets::Lib>().map(|l| l.vfs.clone()) else { return vec![] };
    let mut want: HashMap<String, crate::doc::Ent> = HashMap::new();
    for (b, _) in &p.add {
        if let Part::Wall(w) = &b.part {
            for o in w.openings.iter().filter(|o| o.leaf) {
                if let Some(e) = leaf::leaf_ent(&vfs, w, o) {
                    want.insert(leaf::tag(w, o), e);
                }
            }
        }
    }
    let mut old: HashSet<String> = HashSet::new();
    {
        let cache = world.resource::<BuiltCache>();
        for e in &p.remove {
            if let Some(Part::Wall(w)) = cache.parts.iter().find(|f| f.ent == *e).map(|f| &f.built.part) {
                old.extend(w.openings.iter().filter(|o| o.leaf).flat_map(|o| [leaf::tag(w, o), leaf::legacy_tag(w, o)]));
            }
        }
    }
    let mut out = Vec::new();
    let mut ed = world.resource_mut::<Editor>();
    let have: Vec<(u64, String, crate::doc::Ent)> =
        ed.doc.points().filter_map(|(id, e)| e.get(leaf::KEY).map(|t| (id, t.to_string(), e.clone()))).filter(|(_, t, _)| old.contains(t) || want.contains_key(t)).collect();
    for (id, t, e) in have {
        match want.remove(&t) {
            Some(n) if n.get("origin") == e.get("origin") && n.get("angles") == e.get("angles") && n.get("model") == e.get("model") => {}
            Some(n) => out.push((id, Some(leaf::carry(&e, n)))),
            None => out.push((id, None)),
        }
    }
    for (_, e) in want {
        let id = ed.doc.alloc_id();
        out.push((id, Some(e)));
    }
    out
}

/// Climbing entities of the hatch ladders after the plan, matched by their key like the leaves.
fn hatch_changes(world: &mut World, p: &Plan) -> Vec<(u64, Option<crate::doc::Ent>)> {
    let mut want: HashMap<String, crate::doc::Ent> = HashMap::new();
    for (b, _) in &p.add {
        if let Part::Slab(s) = &b.part {
            for l in &s.ladders {
                want.extend(hatch::entities(s, l));
            }
        }
    }
    let mut old: HashSet<String> = HashSet::new();
    {
        let cache = world.resource::<BuiltCache>();
        for e in &p.remove {
            if let Some(Part::Slab(s)) = cache.parts.iter().find(|f| f.ent == *e).map(|f| &f.built.part) {
                for l in &s.ladders {
                    old.extend(hatch::entities(s, l).into_iter().map(|x| x.0));
                }
            }
        }
    }
    let mut out = Vec::new();
    let mut ed = world.resource_mut::<Editor>();
    let have: Vec<(u64, String, crate::doc::Ent)> =
        ed.doc.points().filter_map(|(id, e)| e.get(hatch::KEY).map(|t| (id, t.to_string(), e.clone()))).filter(|(_, t, _)| old.contains(t) || want.contains_key(t)).collect();
    for (id, t, e) in have {
        match want.remove(&t) {
            Some(n) if n.kv == e.kv => {}
            Some(n) => out.push((id, Some(n))),
            None => out.push((id, None)),
        }
    }
    let mut want: Vec<(String, crate::doc::Ent)> = want.into_iter().collect();
    want.sort_by(|a, b| a.0.cmp(&b.0));
    for (_, e) in want {
        let id = ed.doc.alloc_id();
        out.push((id, Some(e)));
    }
    out
}

/// Top of the highest built floor or foundation under `p` below height `z`.
fn floor_below(parts: &[Found], p: V2, z: f64) -> Option<f64> {
    parts
        .iter()
        .filter_map(|f| match &f.built.part {
            Part::Slab(s) if s.kind != "ceiling" && s.z1 < z - 1.0 && room::inside(&s.poly, p) && !s.holes.iter().any(|h| room::inside(h, p)) => Some(s.z1),
            _ => None,
        })
        .fold(None, |m: Option<f64>, z| Some(m.map_or(z, |m| m.max(z))))
}

/// The ground under a plan point: displacements and brushes that are not built parts.
fn ground(world: &World, p: V2, from: f64) -> Option<f64> {
    let b = world.get_resource::<crate::brushes::Brushes>()?;
    let skip: HashSet<u64> = world.resource::<BuiltCache>().parts.iter().flat_map(|f| f.solids.iter().copied()).collect();
    b.ground_z(p[0], p[1], from, 0.0, &skip)
}

/// Something to stand on at height `z` at or near `p`: the top of a built part, a floor, or the ground itself.
fn holds(world: &World, p: V2, z: f64) -> bool {
    let Some(b) = world.get_resource::<crate::brushes::Brushes>() else { return false };
    let none = HashSet::new();
    // a cursor a little off a 12-unit wall top still counts as on it
    let r = 24.0;
    let d = std::f64::consts::FRAC_1_SQRT_2 * r;
    [[0.0, 0.0], [r, 0.0], [-r, 0.0], [0.0, r], [0.0, -r], [d, d], [d, -d], [-d, d], [-d, -d]]
        .iter()
        .any(|o| b.ground_z(p[0] + o[0], p[1] + o[1], z + 2.0, 0.0, &none).is_some_and(|g| g >= z - 2.0))
}

/// The working level where it has something under it at `p`; elsewhere parts go back to the ground.
fn level_at_point(world: &World, p: V2) -> Option<f64> {
    let z = world.resource::<BuildUi>().level?;
    holds(world, p, z).then_some(z)
}

/// Fall of the ground under a building past which it is refused: the plinth on the low side would be a
/// stone face taller than a man, with the door out of reach.
const STEEP_DROP: f64 = 96.0;
/// From this fall on the card offers to level the site: the low side already needs steps up to the door.
const SLOPE_WARN: f64 = 32.0;
/// Level ground kept around the footprint, and the shortest run back into the slope.
const SITE_PAD: f64 = 32.0;
const SITE_EASE: f64 = 128.0;

/// The ground a building on rectangle a–b (wall centrelines) covers, plinth ledge included.
fn site_poly(a: V2, b: V2) -> Vec<V2> {
    let m = 16.0;
    room::rect([a[0].min(b[0]) - m, a[1].min(b[1]) - m], [a[0].max(b[0]) + m, a[1].max(b[1]) + m])
}

fn site_drop(world: &World, poly: &[V2]) -> f64 {
    plinth::ground_span(world, poly).map_or(0.0, |(lo, hi)| hi - lo)
}

fn too_steep(world: &World, poly: &[V2], what: &str) -> Result<(), String> {
    let d = site_drop(world, poly);
    if d > STEEP_DROP {
        let m = format!("{:.1}", d / UNITS_PER_M).replace('.', ",");
        return Err(format!("крутой склон: под {what} перепад {m} м · «Выровнять площадку» на панели справа"));
    }
    Ok(())
}

/// Remembers the footprint aimed at for «Выровнять площадку» while the ground under it falls noticeably.
fn note_slope(world: &mut World, poly: Option<Vec<V2>>) {
    let s = poly.and_then(|p| {
        let d = site_drop(world, &p);
        (d > SLOPE_WARN).then_some((p, d))
    });
    world.resource_mut::<BuildUi>().steep = s;
}

/// Brings the ground under `poly` and `SITE_PAD` around it to one height, the middle of what was there:
/// the high side is cut, the low side filled, and the ground eases back into the slope around it.
/// One undo step. Returns the new height.
fn level_site(world: &mut World, poly: &[V2]) -> Result<f64, String> {
    let (lo, hi) = plinth::ground_span(world, poly).ok_or("под площадкой нет земли")?;
    let z = ((lo + hi) / 2.0).round();
    let xs = poly.iter().map(|p| p[0]);
    let ys = poly.iter().map(|p| p[1]);
    let r = [
        xs.clone().fold(f64::MAX, f64::min) - SITE_PAD,
        ys.clone().fold(f64::MAX, f64::min) - SITE_PAD,
        xs.fold(f64::MIN, f64::max) + SITE_PAD,
        ys.fold(f64::MIN, f64::max) + SITE_PAD,
    ];
    // a slope run steeper than the one taken away would only move the step outside the site
    let ease = SITE_EASE.max(2.0 * (hi - lo));
    let c = [(r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0];
    let under = world
        .get_resource::<crate::terrain::Terrain>()
        .and_then(|t| crate::sculpt::floor_at(t, c[0], c[1], z))
        .map(|x| x.0)
        .ok_or("земля здесь не из рельефа: выровнять её нельзя")?;
    let reach = (r[2] - r[0]).hypot(r[3] - r[1]) / 2.0 + ease + 1.0;
    let band = (hi - lo) + 2.0 * ease + 128.0;
    let moved = crate::shapes::reshape(world, under, [c[0], c[1], z], reach, band, "Выровнять площадку", |v| {
        let dx = (r[0] - v[0]).max(v[0] - r[2]).max(0.0);
        let dy = (r[1] - v[1]).max(v[1] - r[3]).max(0.0);
        let t = dx.hypot(dy) / ease;
        if t >= 1.0 {
            return None;
        }
        let w = 1.0 - t * t * (3.0 - 2.0 * t);
        let goal = z * w + v[2] * (1.0 - w);
        ((goal - v[2]).abs() > 0.01).then_some(goal)
    });
    if moved == 0 {
        return Err("площадка уже ровная".into());
    }
    Ok(z)
}

/// Bottom of a wall a–b: the lowest ground under it, less `sink`, never above base − sink.
fn bottom_for(world: &World, a: V2, b: V2, t: f64, base: f64, top: f64, sink: f64) -> f64 {
    let d = unit2(sub2(b, a));
    let n = geom::left(d);
    let l = len2(sub2(b, a));
    let steps = (l / 16.0).ceil().max(1.0) as usize;
    let mut low = base;
    for i in 0..=steps {
        let c = add2(a, mul2(d, l * i as f64 / steps as f64));
        for s in [-0.5, 0.0, 0.5] {
            if let Some(z) = ground(world, add2(c, mul2(n, s * t)), top + 64.0) {
                low = low.min(z);
            }
        }
    }
    (low - sink).floor()
}

// ------------------------------------------------------------------------------------------ requests

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct HouseReq {
    pub op: String,
    #[serde(default)]
    pub a: Option<[f64; 2]>,
    #[serde(default)]
    pub b: Option<[f64; 2]>,
    #[serde(default)]
    pub base: Option<f64>,
    #[serde(default)]
    pub top: Option<f64>,
    #[serde(default)]
    pub height: Option<f64>,
    #[serde(default)]
    pub thick: Option<f64>,
    #[serde(default)]
    pub sink: Option<f64>,
    #[serde(default)]
    pub out: Option<String>,
    #[serde(default)]
    pub inn: Option<String>,
    #[serde(default)]
    pub edge: Option<String>,
    #[serde(default)]
    pub level: Option<f64>,
    #[serde(default)]
    pub clear_level: bool,
    #[serde(default)]
    pub plinth: Option<bool>,
    #[serde(default)]
    pub plinth_h: Option<f64>,
    /// The plinth stands out past the walls instead of flush with them.
    #[serde(default)]
    pub plinth_out: Option<bool>,
    /// The plinth takes the card's own stone instead of the walls' outer side (op settings).
    #[serde(default)]
    pub plinth_own: Option<bool>,
    #[serde(default)]
    pub ent: Option<u64>,
    /// For checks: compute only, change nothing.
    #[serde(default)]
    pub dry: bool,
    /// Source points to find in the window (op screen).
    #[serde(default)]
    pub pts: Option<Vec<[f64; 3]>>,
    /// floor or ceiling (op slab), or the card's tool kind (op settings).
    #[serde(default)]
    pub kind: Option<String>,
    /// A point inside a room to fill (op slab).
    #[serde(default)]
    pub at: Option<[f64; 2]>,
    /// How far to move a wall along its left normal (op move_wall).
    #[serde(default)]
    pub by: Option<f64>,
    #[serde(default)]
    pub floor: Option<bool>,
    #[serde(default)]
    pub ceiling: Option<bool>,
    /// Stands on a storey: no foot into the ground.
    #[serde(default)]
    pub upper: Option<bool>,
    /// Which opening of the wall (move_opening, remove_opening).
    #[serde(default)]
    pub idx: Option<usize>,
    /// Centre of an opening along its wall from a.
    #[serde(default)]
    pub u: Option<f64>,
    #[serde(default)]
    pub w: Option<f64>,
    #[serde(default)]
    pub h: Option<f64>,
    #[serde(default)]
    pub z0: Option<f64>,
    #[serde(default)]
    pub arch: Option<bool>,
    #[serde(default)]
    pub leaf: Option<bool>,
    /// The whole room of the part (edit, select, delete).
    #[serde(default)]
    pub room: Option<bool>,
    /// What to change (edit).
    #[serde(default)]
    pub set: Option<edit::EditSet>,
    #[serde(default)]
    pub crenel: Option<f64>,
    /// «Дом целиком»: size code, rooms, quarter turns (also for copy_house).
    #[serde(default)]
    pub size: Option<String>,
    #[serde(default)]
    pub rooms: Option<usize>,
    #[serde(default)]
    pub turn: Option<usize>,
    /// Walls put up by hand (op slab, roof): the outline leans on these blocks only, on these too, not on these.
    #[serde(default)]
    pub blocks: Option<Vec<u64>>,
    #[serde(default)]
    pub add: Option<Vec<u64>>,
    #[serde(default)]
    pub skip: Option<Vec<u64>>,
    /// Height the hand-built outline round `at` is traced at.
    #[serde(default)]
    pub z: Option<f64>,
}

fn part_json(f: &Found) -> Value {
    let mut v = part_json_of(f);
    v["solids"] = json!(f.solids);
    v
}

fn part_json_of(f: &Found) -> Value {
    match &f.built.part {
        Part::Wall(w) => json!({"ent": f.ent, "kind": "wall", "a": w.a, "b": w.b, "bottom": w.bottom, "base": w.base, "top": w.top, "t": w.t,
            "brushes": f.solids.len(), "openings": w.openings.len(), "ops": w.openings.iter().map(|o| json!({"kind": o.kind, "at": o.at, "w": o.w, "z0": o.z0, "h": o.h, "arch": o.arch, "leaf": o.leaf, "flip": o.flip})).collect::<Vec<_>>(), "solids": f.solids, "group": f.built.group, "mats": [w.mats.out, w.mats.inn, w.mats.edge], "crenel": w.crenel}),
        Part::Slab(s) => json!({"ent": f.ent, "kind": s.kind, "poly": s.poly, "z": [s.z0, s.z1], "holes": s.holes, "ladders": s.ladders.iter().map(|l| json!({"hole": l.hole, "edge": l.edge, "z0": l.z0})).collect::<Vec<_>>(), "mats": [s.top, s.bottom], "rim": s.rim, "brushes": f.solids.len(), "group": f.built.group}),
        Part::Stair(s) => json!({"ent": f.ent, "kind": "stair", "a": s.a, "b": s.b, "w": s.w, "z": [s.bottom, s.z0, s.z1], "steps": s.steps(), "brushes": f.solids.len(), "group": f.built.group}),
        Part::Fence(x) => json!({"ent": f.ent, "kind": "fence", "fence": x.kind, "a": x.a, "b": x.b, "z": [x.bottom, x.base], "h": x.h, "gates": x.gates, "posts": x.posts().iter().map(|(u, lo, hi)| { let d = unit2(sub2(x.b, x.a)); let p = add2(x.a, mul2(d, *u)); [p[0], p[1], *lo, *hi] }).collect::<Vec<_>>(), "brushes": f.solids.len(), "group": f.built.group}),
        Part::Ramp(x) => json!({"ent": f.ent, "kind": "ramp", "a": x.a, "b": x.b, "w": x.w, "z": [x.bottom, x.z0, x.z1], "brushes": f.solids.len(), "group": f.built.group}),
        Part::Roof(r) => json!({"ent": f.ent, "kind": "roof", "shape": r.shape, "poly": r.rect, "side": r.side, "z": r.zb, "pitch": r.pitch, "over": r.over, "thick": r.thick, "mats": [&r.roof, &r.under, &r.edge, &r.out, &r.inn], "fill": r.fill, "stop": r.stop, "attic": r.attic,
            "holes": r.holes.iter().zip(roof::layout(r)).map(|(h, p)| json!({"kind": h.kind, "w": h.w, "l": h.l, "want": r.hole_at(h),
                "placed": p.as_ref().map(|p| json!({"slope": p.slope, "c": p.c, "z": p.top.at(p.c), "top": [p.top.c, p.top.g[0], p.top.g[1]], "hole": p.hole, "foot": p.foot, "stand": p.stand}))})).collect::<Vec<_>>(),
            "brushes": f.solids.len(), "group": f.built.group}),
    }
}

fn sides_count(p: &Plan) -> (usize, usize) {
    let b: usize = p.add.iter().map(|x| x.1.len()).sum();
    let s: usize = p.add.iter().flat_map(|x| x.1.iter()).map(|v| v.len()).sum();
    (b, s)
}

/// The card's materials follow the open map; the first frame of the tool or the first request sets them.
fn presets(world: &mut World) {
    let path = world.get_resource::<crate::editor::Editor>().map(|e| e.doc.path.clone());
    if path != world.resource::<BuildUi>().preset_for {
        let mut u = world.resource_mut::<BuildUi>();
        u.preset_for = path;
        default_materials(&mut u);
        // heights of another map mean nothing here
        u.level = None;
        u.last_top = None;
        u.last_base = None;
        u.draw = None;
    }
}

pub fn op(world: &mut World, r: HouseReq) -> ActionResult {
    if !world.contains_resource::<crate::brushes::Brushes>() {
        return Err("the map is not loaded".into());
    }
    // a request may build before the tool was ever opened: brushes whose materials are not loaded are not drawn
    if !matches!(r.op.as_str(), "info" | "screen") {
        presets(world);
        ensure_mats(world);
    }
    refresh(world);
    match r.op.as_str() {
        "info" => {
            let c = world.resource::<BuiltCache>();
            let u = world.resource::<BuildUi>();
            let card = json!({"height": u.height, "thick": u.thick, "pitch": u.pitch, "over": u.over, "roof_shape": u.roof_shape, "stair_w": u.stair_w, "rise": u.rise, "fence_h": u.fence_h, "found_h": u.found_h, "ends": u.ends, "expert": u.expert,
                "crenel": u.crenel_now(), "tower_shape": u.tower_shape, "tower_r": u.tower_r, "ramp_rise": u.ramp_rise, "ramp_w": u.ramp_w, "arch_pier": u.arch_pier, "fence_gate": u.fence_gate,
                "house_size": u.house_size, "house_rooms": u.house_rooms, "house_turn": u.house_turn, "copy": u.copy.as_ref().map(|c| json!({"parts": c.0.len(), "turn": c.1}))});
            let mut v = json!({
                "parts": c.parts.iter().map(part_json).collect::<Vec<_>>(),
                "kind": format!("{:?}", u.kind), "height": u.height, "thick": u.thick, "sink": u.sink, "plinth": u.plinth, "plinth_h": u.plinth_h,
                "mats": [u.mats.out, u.mats.inn, u.mats.edge], "level": u.level,
                "drawing": u.draw.as_ref().map(|d| json!({"start": d.start, "first": d.first, "base": d.base, "top": d.top, "segs": d.segs, "held": d.press.is_some()})),
                "snap": u.snap.map(|s| json!({"p": s.p, "kind": format!("{:?}", s.kind)})),
                "hint": u.hint, "readout": u.readout, "error": u.error,
                "grab": u.grab.as_ref().map(|g| json!({"ent": g.ent, "by": g.by})),
                "handles": u.handles.iter().map(|(e, p)| json!({"ent": e, "px": p})).collect::<Vec<_>>(),
                "slide": u.slide.as_ref().map(|s| json!({"ent": s.ent, "idx": s.idx, "at": s.at})), "hover_op": u.hover_op,
                "op_leaf": u.op_leaf, "op_kind": u.op_kind, "op_w": u.op_w, "op_h": u.op_h, "dormer": u.dormer,
                "roof_slide": u.roof_slide.map(|s| json!({"ent": s.0, "idx": s.1})), "hover_roof": u.hover_roof,
                "seams": u.seams, "seams_line": crate::ui::build::card_seams(u).map(|l| l.0),
                "leaves": world.resource::<Editor>().doc.points().filter_map(|(id, e)| e.get(leaf::KEY).map(|t| json!({"id": id, "tag": t, "model": e.get("model"), "origin": e.get("origin"), "angles": e.get("angles")}))).collect::<Vec<_>>(),
                "fill": u.fill_ok, "steep": u.steep.as_ref().map(|s| json!({"poly": s.0, "drop": s.1})), "floor_mat": u.fm, "ceil_mat": u.cm, "room_floor": u.room_floor, "room_ceiling": u.room_ceiling, "attic": u.attic,
                "sel": u.sel.as_ref().map(|s| json!({"ent": s.ent, "room": s.room, "view": s.view.code(), "label": s.label})),
                "ehandles": u.ehandles.iter().map(|(h, p)| json!({"h": h, "px": p})).collect::<Vec<_>>(),
                "egrab": u.egrab.as_ref().map(|g| format!("{:?}", g.h)),
                "card": card,
            });
            v["alt"] = json!(u.alt_hold.is_some());
            v["plinth_out"] = json!(u.plinth_out);
            v["plinth_own"] = json!(u.plinth_own);
            v["stone"] = json!([u.stone, u.stone_top]);
            v["plain"] = plain::info(&u.plain);
            v["hatch_slide"] = json!(u.hatch_slide.map(|s| json!({"ent": s.0, "idx": s.1})));
            v["lift"] = json!(world.resource::<GhostLines>().lift.map(|(a, b)| [to_source(a), to_source(b)]));
            v["bad"] = json!(world.resource::<GhostLines>().bad.len());
            v["felt"] = json!(u.hand_cache.as_ref().map(|c| match &c.found {
                Ok((o, at)) => json!({"inner": o.inner, "outer": o.outer, "taken": o.taken, "open": o.open, "doors": o.doors, "foot": o.foot, "top": o.top, "low": o.low, "level": o.level, "at": at,
                    "tops": o.sides.iter().map(|s| s.top).collect::<Vec<_>>(), "guessed": o.sides.iter().map(|s| s.guessed).collect::<Vec<_>>()}),
                Err(e) => json!({"error": e}),
            }));
            v["felt_add"] = json!(u.felt_add);
            v["felt_skip"] = json!(u.felt_skip);
            v["note"] = json!(u.hand_note);
            v["felt_lines"] = json!(world.resource::<GhostLines>().felt.len());
            Ok(v)
        }
        "level_site" => {
            let poly = match (r.a, r.b) {
                (Some(a), Some(b)) => site_poly(a, b),
                _ => world.resource::<BuildUi>().steep.as_ref().map(|s| s.0.clone()).ok_or("сначала наведите на место для дома")?,
            };
            let z = level_site(world, &poly).inspect_err(|e| world.resource_mut::<BuildUi>().error = Some(e.clone()))?;
            let drop = site_drop(world, &poly);
            let mut u = world.resource_mut::<BuildUi>();
            u.steep = None;
            u.error = None;
            u.ghost_key.clear();
            Ok(json!({"z": z, "drop": drop}))
        }
        "settings" => {
            let mut u = world.resource_mut::<BuildUi>();
            // the kind first: its own numbers come in, and the values of this request go onto them
            if let Some(k) = r.kind.as_deref() {
                let k = Kind::from_code(k).ok_or_else(|| format!("{k}: no such kind"))?;
                u.set_kind(k);
            }
            if let Some(v) = r.height {
                u.height = v.clamp(8.0, 2048.0);
            }
            if let Some(v) = r.thick {
                u.thick = v.clamp(2.0, 256.0);
            }
            if let Some(v) = r.sink {
                u.sink = v.clamp(0.0, 512.0);
            }
            if let Some(m) = r.out {
                u.mats.out = m;
            }
            if let Some(m) = r.inn {
                u.mats.inn = m;
            }
            if let Some(m) = r.edge {
                u.mats.edge = m;
            }
            if r.clear_level {
                u.level = None;
            }
            if let Some(l) = r.level {
                u.level = Some(l);
            }
            if let Some(v) = r.floor {
                u.room_floor = v;
            }
            if let Some(v) = r.ceiling {
                u.room_ceiling = v;
            }
            if let Some(v) = r.plinth {
                u.plinth = v;
            }
            if let Some(v) = r.plinth_h {
                u.plinth_h = v.clamp(4.0, 64.0);
            }
            if let Some(v) = r.plinth_out {
                u.plinth_out = v;
            }
            if let Some(v) = r.plinth_own {
                u.plinth_own = v;
            }
            Ok(json!({"kind": u.kind.code(), "height": u.height, "thick": u.thick, "sink": u.sink, "level": u.level, "plinth": u.plinth, "plinth_h": u.plinth_h, "plinth_out": u.plinth_out, "plinth_own": u.plinth_own}))
        }
        "wall" | "arch" => {
            let p = wall_plan(world, &r)?;
            let (bottom, base, top) = p.add.iter().find_map(|(x, _)| match &x.part {
                Part::Wall(w) => Some((w.bottom, w.base, w.top)),
                _ => None,
            }).unwrap_or_default();
            let (nb, ns) = sides_count(&p);
            let neighbours = p.neighbours;
            if r.dry {
                return Ok(json!({"brushes": nb, "sides": ns, "neighbours": neighbours, "bottom": bottom, "base": base, "top": top}));
            }
            let ents = commit(world, if r.op == "arch" { "Арка" } else { "Стена" }, p)?;
            {
                let mut u = world.resource_mut::<BuildUi>();
                u.last_base = Some(base);
                u.last_top = Some(top);
            }
            Ok(json!({"ent": ents.first(), "brushes": nb, "sides": ns, "neighbours": neighbours, "bottom": bottom, "base": base, "top": top}))
        }
        "room" | "slab" | "move_wall" | "opening" | "move_opening" | "remove_opening" | "roof" | "stair" | "fence" | "hole" | "remove_hole" | "move_hole" | "ladder_hatch" | "roof_hole" | "move_roof_hole" | "remove_roof_hole" | "drop_roof_holes" | "tower" | "ramp" | "gate" | "remove_gate" | "copy_house" => {
            let p = op_plan(world, &r)?;
            let (nb, ns) = sides_count(&p);
            let (parts, neighbours) = (p.add.len() - p.neighbours, p.neighbours);
            if r.dry {
                return Ok(json!({"brushes": nb, "sides": ns, "parts": parts, "neighbours": neighbours}));
            }
            let label = match (r.op.as_str(), r.kind.as_deref()) {
                ("room", _) => "Комната",
                ("opening", _) => "Проём",
                ("roof", _) => "Крыша",
                ("stair", _) => "Лестница",
                ("fence", _) => "Ограда",
                ("tower", _) => "Башня",
                ("ramp", _) => "Клин",
                ("gate", _) => "Калитка",
                ("remove_gate", _) => "Заделать калитку",
                ("copy_house", _) => "Копия дома",
                (_, Some("found")) => "Фундамент",
                ("move_opening", _) => "Сдвинуть проём",
                ("remove_opening", _) => "Заделать проём",
                ("hole", _) => "Люк",
                ("remove_hole", _) => "Заделать люк",
                ("move_hole", _) => "Сдвинуть люк",
                ("ladder_hatch", _) => "Люк с лестницей",
                ("roof_hole", Some("dormer")) => "Слуховое окно",
                ("roof_hole", Some("hatch")) => "Люк в крыше",
                ("roof_hole", _) => "Окно в крыше",
                ("move_roof_hole", _) => "Сдвинуть окно в крыше",
                ("remove_roof_hole", _) => "Заделать окно в крыше",
                ("drop_roof_holes", _) => "Убрать непоместившиеся окна",
                ("move_wall", _) => "Сдвинуть стену",
                (_, Some("ceiling")) => "Потолок",
                _ => "Пол",
            };
            // what is built next stands on a foundation; a room's own plinth does not move the level
            let found_top = if r.op == "slab" {
                p.add.iter().find_map(|(b, _)| match &b.part {
                    Part::Slab(s) if s.kind == "found" => Some(s.z1),
                    _ => None,
                })
            } else {
                None
            };
            let room_top = p.add[..p.add.len() - p.neighbours].iter().filter_map(|(b, _)| match &b.part {
                Part::Wall(w) => Some(w.top),
                _ => None,
            }).fold(None, |m: Option<f64>, z| Some(m.map_or(z, |m| m.max(z))));
            let ents = commit(world, label, p)?;
            if let Some(z) = found_top {
                world.resource_mut::<BuildUi>().level = Some(z);
            }
            if r.op == "room" || r.op == "tower" {
                let mut u = world.resource_mut::<BuildUi>();
                u.last_top = room_top.or(r.top).or(u.last_top);
            }
            Ok(json!({"ents": ents, "brushes": nb, "sides": ns, "parts": parts, "neighbours": neighbours}))
        }
        "house" => {
            let spec = {
                let u = world.resource::<BuildUi>();
                house::Spec {
                    c: r.a.ok_or("a")?,
                    size: r.size.as_deref().and_then(|s| house::SIZES.iter().position(|x| x.0 == s)).unwrap_or(u.house_size),
                    rooms: r.rooms.unwrap_or(u.house_rooms),
                    turn: r.turn.unwrap_or(u.house_turn),
                    leaf: r.leaf.unwrap_or(u.house_leaf),
                    roof: r.kind.clone().unwrap_or_else(|| roof::SHAPES[u.roof_shape.min(roof::SHAPES.len() - 1)].0.to_string()),
                }
            };
            let p = house::starter_plan(world, &spec)?;
            let (nb, ns) = sides_count(&p);
            if r.dry {
                return Ok(json!({"brushes": nb, "sides": ns, "parts": p.add.len()}));
            }
            let top = p.add.iter().filter_map(|(b, _)| if let Part::Wall(w) = &b.part { Some((w.base, w.top)) } else { None }).next();
            let ents = commit(world, "Дом целиком", p)?;
            if let Some((b, t)) = top {
                let mut u = world.resource_mut::<BuildUi>();
                u.last_base = Some(b);
                u.last_top = Some(t);
            }
            Ok(json!({"ents": ents, "brushes": nb, "sides": ns, "parts": ents.len()}))
        }
        "delete" => {
            let e = r.ent.ok_or("ent")?;
            let (p, label) = {
                let c = world.resource::<BuiltCache>();
                let f = c.parts.iter().find(|f| f.ent == e).ok_or_else(|| format!("{e}: not a built part"))?;
                let gone: Vec<u64> = match (&f.built.group, r.room.unwrap_or(false)) {
                    (Some(g), true) => c.parts.iter().filter(|x| x.built.group.as_ref() == Some(g)).map(|x| x.ent).collect(),
                    _ => vec![e],
                };
                let room_gone = gone.len() > 1;
                // a wall of the removed room that the next room leans on is written again in that room, so the plinth
                // under it still carries a wall that stays
                let shared = room::kept_shared(&c.parts, &gone);
                let held: Vec<u64> = gone.iter().copied().filter(|e| !shared.iter().any(|x| x.0 == *e)).collect();
                let mut gone = plinth::deleted(&c.parts, &held);
                // the plinth picked itself goes although walls stand on it: they reach down to where it reached
                let mut lowered = Vec::new();
                if let Part::Slab(s) = &f.built.part {
                    if s.kind == "found" && !room_gone && !gone.contains(&e) {
                        gone.push(e);
                        for w in plinth::riders(&c.parts, e) {
                            let Some(x) = c.parts.iter().find(|x| x.ent == w) else { continue };
                            let Part::Wall(mut wall) = x.built.part.clone() else { continue };
                            wall.bottom = wall.bottom.min(s.z0);
                            lowered.push((w, Built { part: Part::Wall(wall), group: x.built.group.clone() }));
                        }
                    }
                }
                let plinth_gone = gone.contains(&e) && matches!(&f.built.part, Part::Slab(s) if s.kind == "found") && !room_gone;
                gone.extend(shared.iter().map(|x| x.0));
                let walls_gone = gone.clone();
                let alone: HashMap<u64, Built> = plinth::kept_alone(&c.parts, &gone).into_iter().collect();
                // per part written: the part it is, when it is one already on the map
                let mut add = Vec::new();
                let mut same: Vec<Option<u64>> = Vec::new();
                for f in c.parts.iter().filter(|f| !walls_gone.contains(&f.ent)) {
                    match (plinth::fitted_after(&c.parts, f.ent, &walls_gone, &shared), &f.built.part) {
                        // a plinth that carried the removed walls too is cut back to the rooms left on it
                        (Some(pieces), Part::Slab(s)) => {
                            gone.push(f.ent);
                            for (k, (poly, group)) in pieces.into_iter().enumerate() {
                                add.push(Built { part: Part::Slab(parts::Slab { poly, ..s.clone() }), group });
                                same.push((k == 0).then_some(f.ent));
                            }
                        }
                        _ => {
                            if let Some(b) = alone.get(&f.ent) {
                                gone.push(f.ent);
                                add.push(b.clone());
                                same.push(Some(f.ent));
                            }
                        }
                    }
                }
                // a piece left under a kept wall alone joins the plinth of the room it now closes, when the two
                // make one block
                let mut i = 0;
                while i < add.len() {
                    let joined = match &add[i].part {
                        Part::Slab(s) if s.kind == "found" => c.parts.iter().filter(|f| !gone.contains(&f.ent) && f.built.group == add[i].group).find_map(|f| match &f.built.part {
                            Part::Slab(o) if o.kind == "found" && (o.z0 - s.z0).abs() < 0.5 && (o.z1 - s.z1).abs() < 0.5 => plinth::joined(&s.poly, &o.poly).map(|u| (f.ent, Built { part: Part::Slab(parts::Slab { poly: u, ..o.clone() }), group: f.built.group.clone() })),
                            _ => None,
                        }),
                        _ => None,
                    };
                    match joined {
                        Some((e, b)) => {
                            gone.push(e);
                            add[i] = b;
                            same[i] = Some(e);
                        }
                        None => i += 1,
                    }
                }
                same.extend(shared.iter().map(|x| Some(x.0)));
                add.extend(shared.into_iter().map(|x| x.1));
                for (w, b) in lowered {
                    gone.push(w);
                    add.push(b);
                    same.push(Some(w));
                }
                let label = if room_gone { "Убрать комнату" } else if plinth_gone { "Убрать цоколь" } else { "Убрать постройку" };
                let mut p = plan(&c.parts, &gone, add)?;
                for (i, e) in same.into_iter().enumerate() {
                    p.from[i] = e;
                }
                (p, label)
            };
            let n = p.neighbours;
            commit(world, label, p)?;
            Ok(json!({"removed": e, "neighbours": n}))
        }
        "stale" => {
            let (old, hand, why) = heal::stale_why(world);
            Ok(json!({"old": old, "hand": hand, "why": why, "offer": heal::offer_text(old.len(), hand.len())}))
        }
        "heal" => {
            let (old, hand) = heal::stale(world);
            let p = heal::heal_plan(world, &old)?;
            commit(world, "Выровнять старые стены", p)?;
            world.resource_mut::<BuildUi>().heal_offer = None;
            Ok(json!({"healed": old.len(), "hand": hand.len()}))
        }
        "unplinth" => {
            // the plinth under a wall or a room becomes a foundation of its own: a group with nothing else in it
            let e = r.ent.ok_or("ent")?;
            let room = r.room.unwrap_or(false);
            let p = {
                let parts = &world.resource::<BuiltCache>().parts;
                let f = parts.iter().find(|f| f.ent == e).ok_or_else(|| format!("{e}: not a built part"))?;
                let ents = match (&f.built.group, room) {
                    (Some(g), true) => plinth::of_group(parts, g),
                    _ => plinth::of_wall(parts, e).into_iter().collect(),
                };
                if ents.is_empty() {
                    return Err("у этой постройки нет цоколя".into());
                }
                let mut n = room::next_group(parts)[1..].parse::<u64>().unwrap_or(1);
                let add: Vec<Built> = ents
                    .iter()
                    .filter_map(|x| parts.iter().find(|f| f.ent == *x))
                    .map(|f| {
                        let g = format!("r{n}");
                        n += 1;
                        Built { part: f.built.part.clone(), group: Some(g) }
                    })
                    .collect();
                plan(parts, &ents, add)?
            };
            let ents = commit(world, "Отвязать цоколь", p)?;
            if world.resource::<BuildUi>().sel.as_ref().is_some_and(|s| s.ent == e) {
                let _ = edit::select(world, e, room);
            }
            Ok(json!({"ents": ents}))
        }
        "select" => {
            match r.ent {
                Some(e) => edit::select(world, e, r.room.unwrap_or(false))?,
                None => world.resource_mut::<BuildUi>().sel = None,
            }
            let u = world.resource::<BuildUi>();
            Ok(json!({"sel": u.sel.as_ref().map(|s| json!({"ent": s.ent, "room": s.room, "view": s.view.code()}))}))
        }
        "edit" => {
            let e = r.ent.ok_or("ent")?;
            let room = r.room.unwrap_or(false);
            let set = r.set.clone().unwrap_or_default();
            let sink = r.sink.unwrap_or(world.resource::<BuildUi>().sink);
            let res = edit::edit_plan(world, e, room, &set, sink).and_then(|(p, idx)| {
                let (nb, ns) = sides_count(&p);
                if r.dry {
                    return Ok((json!({"brushes": nb, "sides": ns}), e));
                }
                let ents = commit(world, "Править", p)?;
                let new = idx.and_then(|i| ents.get(i).copied()).unwrap_or(e);
                Ok((json!({"ent": new, "brushes": nb, "sides": ns}), new))
            });
            // the card goes back to what the part now is, also after a refusal
            let picked = world.resource::<BuildUi>().sel.as_ref().filter(|s| s.ent == e).map(|s| s.room);
            let new = res.as_ref().map(|x| x.1).unwrap_or(e);
            if let Some(room) = picked {
                let _ = edit::select(world, new, room);
            }
            match res {
                Ok((v, _)) => Ok(v),
                Err(err) => {
                    if picked.is_some() && err != edit::NOTHING {
                        world.resource_mut::<BuildUi>().error = Some(err.clone());
                    }
                    Err(err)
                }
            }
        }
        "rebuild_preview" => {
            // the brushes the next build edit would write for every part, from the recipes as they stand, as
            // three plane points per side; nothing is changed
            let parts = world.resource::<BuiltCache>().parts.clone();
            let ents: Vec<u64> = parts.iter().map(|f| f.ent).collect();
            let p = plan(&parts, &ents, parts.iter().map(|f| f.built.clone()).collect())?;
            let out: Vec<Value> = parts
                .iter()
                .zip(&p.add)
                .map(|(f, (_, brushes))| json!({"ent": f.ent, "brushes": brushes.iter().map(|b| b.iter().map(|s| s.pts).collect::<Vec<_>>()).collect::<Vec<_>>()}))
                .collect();
            Ok(json!({"parts": out}))
        }
        "screen" => {
            // window positions (logical pixels) of Source points, for the checks to aim the mouse
            let pts = r.pts.unwrap_or_default();
            let mut q = world.query_filtered::<(&Camera, &GlobalTransform), With<crate::MainCam>>();
            let (cam, gt) = q.single(world).map_err(|_| "no camera")?;
            let v: Vec<Value> = pts.iter().map(|p| cam.world_to_viewport(gt, Vec3::from_array(to_bevy(*p))).ok().map(|s| json!([s.x, s.y])).unwrap_or(Value::Null)).collect();
            Ok(json!({"px": v}))
        }
        "ray_at" => {
            // what the build tools take as the ground under window positions
            let pts = r.pts.unwrap_or_default();
            let rays: Vec<Option<Ray3d>> = {
                let mut q = world.query_filtered::<(&Camera, &GlobalTransform), With<crate::MainCam>>();
                let (cam, gt) = q.single(world).map_err(|_| "no camera")?;
                pts.iter().map(|p| cam.viewport_to_world(gt, Vec2::new(p[0] as f32, p[1] as f32)).ok()).collect()
            };
            let level = world.resource::<BuildUi>().level;
            Ok(json!({"hits": rays.iter().map(|r| r.and_then(|r| raw_point(world, &r, level)).map(|(p, z)| json!([p[0], p[1], z]))).collect::<Vec<_>>()}))
        }
        "gap" => {
            // air under part `ent` at Source points on its bottom: what it stands on, its own brushes left out
            let ent = r.ent.ok_or("ent")?;
            let own: HashSet<u64> = world.resource::<BuiltCache>().parts.iter().filter(|f| f.ent == ent).flat_map(|f| f.solids.iter().copied()).collect();
            let b = world.get_resource::<crate::brushes::Brushes>().ok_or("no brushes")?;
            let pts = r.pts.unwrap_or_default();
            Ok(json!({"gap": pts.iter().map(|p| b.ground_z(p[0], p[1], p[2] + 0.5, 4096.0, &own).map(|g| p[2] - g)).collect::<Vec<_>>()}))
        }
        "ground_z" => {
            // the ground under Source points as the build tools see it, built parts left out
            let pts = r.pts.unwrap_or_default();
            Ok(json!({"z": pts.iter().map(|p| ground(world, [p[0], p[1]], 1e5)).collect::<Vec<_>>()}))
        }
        "cancel" => {
            let had = world.resource_mut::<BuildUi>().back();
            Ok(json!({"dropped": had}))
        }
        other => Err(format!("unknown house op {other}")),
    }
}

/// A wall, or a free-standing arch, from `r` and the card: on a plinth when it is on, else dug into the
/// ground.
fn wall_plan(world: &World, r: &HouseReq) -> Result<Plan, String> {
    let a = r.a.ok_or("a")?;
    let b = r.b.ok_or("b")?;
    if len2(sub2(b, a)) < 8.0 {
        return Err("стена короче 8 единиц".into());
    }
    let (height, thick, sink, mut mats, crenel) = {
        let u = world.resource::<BuildUi>();
        (r.height.unwrap_or(u.height), r.thick.unwrap_or(u.thick), r.sink.unwrap_or(u.sink), u.mats.clone(), r.crenel.unwrap_or(u.crenel_now()))
    };
    let pier = r.w.unwrap_or(world.resource::<BuildUi>().arch_pier);
    if let Some(m) = r.out.clone() {
        mats.out = m;
    }
    if let Some(m) = r.inn.clone() {
        mats.inn = m;
    }
    if let Some(m) = r.edge.clone() {
        mats.edge = m;
    }
    let base = match r.base {
        Some(z) => z,
        None => ground(world, a, 1e5).ok_or("no ground at a")?.round(),
    };
    let top = r.top.unwrap_or(base + height);
    let upper = r.upper.unwrap_or(level_at_point(world, a).is_some());
    let plinth = {
        let u = world.resource::<BuildUi>();
        u.plinth_spec(r.plinth, r.plinth_out, &mats.out).filter(|_| !upper).map(|(ledge, st, ss)| (ledge, r.plinth_h.unwrap_or(u.plinth_h), st, ss))
    };
    match plinth {
        Some((ledge, ph, st, ss)) => {
            let c = world.resource::<BuiltCache>();
            let pl = plinth::under_wall(world, &c.parts, a, b, thick, ledge, ph, sink, &st, &ss)?;
            let top = pl.top + (top - base);
            let mut w = Wall { a, b, bottom: pl.top, base: pl.top, top, t: thick, mats, openings: vec![], crenel };
            if r.op == "arch" {
                put_arch(&mut w, pier)?;
            }
            let mut add = pl.add;
            add.push(Built { part: Part::Wall(w), group: None });
            plan(&c.parts, &pl.remove, add)
        }
        None => {
            let bottom = if upper { base } else { bottom_for(world, a, b, thick, base, top, sink) };
            let mut w = Wall { a, b, bottom, base, top, t: thick, mats, openings: vec![], crenel };
            if r.op == "arch" {
                put_arch(&mut w, pier)?;
            }
            let c = world.resource::<BuiltCache>();
            plan(&c.parts, &[], vec![Built { part: Part::Wall(w), group: None }])
        }
    }
}

/// A fence along several points, one run per segment with the card's kind and height, written as one undo
/// step. Returns the new parts.
pub fn fence_line(world: &mut World, pts: &[V2]) -> Result<Vec<u64>, String> {
    if pts.len() < 2 {
        return Err("для ограды нужно хотя бы две точки".into());
    }
    if !world.contains_resource::<crate::brushes::Brushes>() {
        return Err("the map is not loaded".into());
    }
    presets(world);
    ensure_mats(world);
    refresh(world);
    let mut all = Plan { remove: Vec::new(), add: Vec::new(), neighbours: 0, drop_solids: Vec::new(), from: Vec::new(), felt: None, note: None };
    for w in pts.windows(2) {
        if len2(sub2(w[1], w[0])) < 16.0 {
            continue;
        }
        let p = op_plan(world, &HouseReq { op: "fence".into(), a: Some(w[0]), b: Some(w[1]), ..Default::default() })?;
        all.add.extend(p.add);
    }
    if all.add.is_empty() {
        return Err("точки ограды слишком близко друг к другу".into());
    }
    commit(world, "Ограда", all)
}

/// A floor or ceiling over a room whose walls were put up by hand (any blocks).
fn hand_slab(world: &World, r: &HouseReq, kind: &str) -> Result<Plan, String> {
    let u = world.resource::<BuildUi>();
    let parts = &world.resource::<BuiltCache>().parts;
    let (blocks, o) = handbuilt::of_request(world, r)?;
    let pieces = handbuilt::slab_pieces(&o)?;
    let at = r.at.ok_or("at")?;
    let (base, top, upper) = if kind == "ceiling" {
        if handbuilt::covered(&blocks, &o, o.low) {
            return Err("над комнатой под верхом стен уже лежит потолок".into());
        }
        (o.foot, o.low, true)
    } else {
        let (z, board) = handbuilt::floor_level(world, &o, at);
        (z, z + 1.0, board)
    };
    let z = if kind == "ceiling" { (top - room::CEIL_T, top) } else { (if upper { base } else { base - room::FLOOR_DOWN }, base + room::FLOOR_UP) };
    for f in parts {
        if let Part::Slab(s) = &f.built.part {
            if s.kind == kind && s.z0 < z.1 - 0.5 && s.z1 > z.0 + 0.5 && pieces.iter().any(|p| room::inside(&s.poly, room::inner_point(p))) {
                return Err(if kind == "ceiling" { "здесь уже есть потолок".into() } else { "здесь уже есть пол".into() });
            }
        }
    }
    let group = room::next_group(parts);
    let bs = pieces.into_iter().map(|p| room::slab(kind, p, base, top, upper, &u.fm, &u.mats.edge, &u.cm, &group)).collect();
    let mut pl = plan(parts, &[], bs)?;
    let floor = if kind == "ceiling" { top } else { base + room::FLOOR_UP };
    pl.note = handbuilt::words(&o);
    pl.felt = Some((o.clone(), handbuilt::lines(&blocks, &o, floor, o.top)));
    Ok(pl)
}

/// A roof over a room whose walls were put up by hand: on the walls' centre line, at the top of the
/// highest of them; the lower ones are carried up to it.
fn hand_roof(world: &World, r: &HouseReq) -> Result<Plan, String> {
    let u = world.resource::<BuildUi>();
    let parts = &world.resource::<BuiltCache>().parts;
    let (blocks, o) = handbuilt::of_request(world, r)?;
    let at = r.at.ok_or("at")?;
    let (mut rect, mut tops, wt) = handbuilt::roof_outline(&o);
    let n = rect.len();
    if !roof::fits_any(&rect) {
        return Err("не вышло обвести стены для крыши: выделите блоки стен и наведите ещё раз".into());
    }
    // from the lowest corner, so a stored side means the same edge every time
    let first = (0..n).min_by(|&i, &j| (rect[i][1], rect[i][0]).partial_cmp(&(rect[j][1], rect[j][0])).unwrap_or(std::cmp::Ordering::Equal)).unwrap_or(0);
    rect.rotate_left(first);
    tops.rotate_left(first);
    let zb = tops.iter().copied().fold(f64::MIN, f64::max);
    if tops.iter().all(|t| (t - zb).abs() < 0.5) {
        tops.clear();
    }
    let shape_i = r.kind.as_deref().and_then(|k| roof::SHAPES.iter().position(|s| s.0 == k)).unwrap_or(u.roof_shape);
    let asked = roof::SHAPES[shape_i.min(roof::SHAPES.len() - 1)].0;
    let shape = roof::kind_for(&rect, asked).to_string();
    let changed = shape != asked;
    let side = match r.idx {
        Some(s) => s,
        None if shape == "shed" => (0..n).min_by(|&i, &j| seg_dist(at, rect[i], rect[(i + 1) % n]).0.total_cmp(&seg_dist(at, rect[j], rect[(j + 1) % n]).0)).unwrap_or(0) + u.roof_turn,
        None if shape == "gable" && !roof::ridged_exact(&rect) => u.roof_turn,
        None if n == 4 => (if len2(sub2(rect[1], rect[0])) >= len2(sub2(rect[2], rect[1])) { 0 } else { 1 }) + u.roof_turn,
        None => u.roof_turn,
    } % n.max(1);
    if parts.iter().any(|f| matches!(&f.built.part, Part::Roof(x) if (x.zb - zb).abs() < 1.0 && (room::inside(&rect, room::inner_point(&x.rect)) || room::inside(&x.rect, room::inner_point(&rect))))) {
        return Err("здесь уже есть крыша".into());
    }
    let wall_mat = handbuilt::wall_material(world, &o.taken);
    let group = room::next_group(parts);
    let mut roof = roof::Roof {
        shape,
        rect,
        side,
        zb,
        pitch: r.by.unwrap_or(u.pitch),
        over: r.w.unwrap_or(u.over),
        thick: 8.0,
        wt,
        fill: r.floor.unwrap_or(u.gables),
        stop: Vec::new(),
        roof: u.mr.clone(),
        under: u.mu.clone(),
        edge: u.mats.edge.clone(),
        out: wall_mat.clone().unwrap_or_else(|| u.mats.out.clone()),
        inn: wall_mat.unwrap_or_else(|| u.mats.inn.clone()),
        attic: "open".into(),
        holes: Vec::new(),
        glass: String::new(),
        frame: String::new(),
        tops,
    };
    // with a ceiling of the tool under it the card's choice holds; over a room open to the top the gables
    // close the ends
    if !attic::ceilings(parts, &roof).is_empty() {
        roof.attic = attic::ATTICS[u.attic.min(attic::ATTICS.len() - 1)].0.to_string();
    }
    if attic::needs_gables(&roof.attic) {
        roof.fill = true;
    }
    roof::roof_brushes(&roof)?;
    let (gone, add) = attic::ceiling_change(parts, &[], &roof, &group, (&u.fm, &u.mats.edge, &u.cm))?;
    let mut all = vec![Built { part: Part::Roof(roof), group: Some(group) }];
    all.extend(add);
    let mut pl = plan(parts, &gone, all)?;
    let mut note: Vec<String> = handbuilt::words(&o).into_iter().collect();
    if changed {
        note.push("Здесь двускатная не встаёт: у дома нет торца под фронтон, поставлены скаты на все стороны".into());
    }
    pl.note = (!note.is_empty()).then(|| note.join(". "));
    pl.felt = Some((o.clone(), handbuilt::lines(&blocks, &o, o.foot, zb)));
    Ok(pl)
}

/// The plan of a room, floor, ceiling or wall move asked for by `r`, from the card's settings where the
/// request leaves them out.
fn op_plan(world: &World, r: &HouseReq) -> Result<Plan, String> {
    let u = world.resource::<BuildUi>();
    let parts = &world.resource::<BuiltCache>().parts;
    let walls: Vec<Wall> = walls_of(parts).into_iter().map(|x| x.1).collect();
    let level_at = |p: V2| -> Result<f64, String> {
        match (r.base, level_at_point(world, p)) {
            (Some(z), _) | (None, Some(z)) => Ok(z),
            _ => Ok(ground(world, p, 1e5).ok_or("под точкой нет земли")?.round()),
        }
    };
    match r.op.as_str() {
        "wall" | "arch" => wall_plan(world, r),
        "room" => {
            let a = r.a.ok_or("a")?;
            let b = r.b.ok_or("b")?;
            let base = level_at(a)?;
            let top = r.top.unwrap_or(base + r.height.unwrap_or(u.height));
            let upper = r.upper.unwrap_or(level_at_point(world, a).is_some());
            if !upper {
                too_steep(world, &site_poly(a, b), "комнатой")?;
            }
            let t = r.thick.unwrap_or(u.thick);
            let group = room::next_group(parts);
            let pl = match u.plinth_spec(r.plinth, r.plinth_out, &u.mats.out).filter(|_| !upper) {
                Some((ledge, st, ss)) => Some(plinth::under_room(world, parts, a, b, t, ledge, r.plinth_h.unwrap_or(u.plinth_h), r.sink.unwrap_or(u.sink), &st, &ss, &group)?),
                None => None,
            };
            // without a plinth the floor goes by the highest ground under the room, never into the slope,
            // unless it joins a house already standing at this level
            let joins = walls.iter().any(|w| (w.base - base).abs() < 0.5);
            let (base, top) = match (&pl, upper) {
                (None, false) if !joins => {
                    let hi = plinth::ground_span(world, &room::rect(a, b)).map_or(base, |(_, hi)| hi.round().max(base));
                    (hi, top + (hi - base))
                }
                _ => (base, top),
            };
            // on a plinth the room stands on its top, as on an upper storey
            let (base, top, upper) = match &pl {
                Some(p) => (p.top, p.top + (top - base), true),
                None => (base, top, upper),
            };
            let spec = room::RoomSpec {
                a,
                b,
                base,
                top,
                t,
                mats: u.mats.clone(),
                fm: u.fm.clone(),
                cm: u.cm.clone(),
                floor: r.floor.unwrap_or(u.room_floor),
                ceiling: r.ceiling.unwrap_or(u.room_ceiling),
                upper,
                crenel: r.crenel.unwrap_or(u.crenel_now()),
            };
            let mut bs = room::room(&spec, &walls, &group)?;
            let sink = r.sink.unwrap_or(u.sink);
            for x in &mut bs {
                if let Part::Wall(w) = &mut x.part {
                    w.bottom = if upper { base } else { bottom_for(world, w.a, w.b, t, base, top, sink) };
                }
            }
            match pl {
                Some(p) => {
                    let mut add = p.add;
                    add.extend(bs);
                    plan(parts, &p.remove, add)
                }
                None => plan(parts, &[], bs),
            }
        }
        "slab" if r.kind.as_deref() == Some("found") => {
            let (a, b) = (r.a.ok_or("a")?, r.b.ok_or("b")?);
            let poly = room::rect(a, b);
            let (dx, dy) = ((b[0] - a[0]).abs(), (b[1] - a[1]).abs());
            if dx < 16.0 || dy < 16.0 {
                return Err("фундамент меньше 16 единиц".into());
            }
            let h = r.h.unwrap_or(u.found_h);
            let (z0, z1) = match level_at_point(world, mul2(add2(a, b), 0.5)) {
                Some(l) => (l, l + h),
                None => {
                    let mut lo = f64::MAX;
                    let mut hi = f64::MIN;
                    let (nx, ny) = ((dx / 32.0).ceil() as usize, (dy / 32.0).ceil() as usize);
                    for i in 0..=nx {
                        for j in 0..=ny {
                            let p = [a[0] + (b[0] - a[0]) * i as f64 / nx as f64, a[1] + (b[1] - a[1]) * j as f64 / ny as f64];
                            if let Some(z) = ground(world, p, 1e5) {
                                lo = lo.min(z);
                                hi = hi.max(z);
                            }
                        }
                    }
                    if lo > hi {
                        return Err("под фундаментом нет земли".into());
                    }
                    ((lo - u.sink).floor(), (hi + h).round())
                }
            };
            for f in parts {
                if let Part::Slab(s) = &f.built.part {
                    if s.kind == "found" && s.z0 < z1 && s.z1 > z0 && (room::inside(&s.poly, mul2(add2(a, b), 0.5)) || room::inside(&poly, mul2(s.poly.iter().fold([0.0, 0.0], |x, q| add2(x, *q)), 1.0 / s.poly.len() as f64))) {
                        return Err("здесь уже есть фундамент".into());
                    }
                }
            }
            let s = parts::Slab { kind: "found".into(), poly, z0, z1, top: u.stone_top.clone(), bottom: geom::NODRAW.into(), rim: u.stone.clone(), holes: vec![], ladders: vec![] };
            plan(parts, &[], vec![Built { part: Part::Slab(s), group: Some(room::next_group(parts)) }])
        }
        "stair" => {
            let (a, mut b) = (r.a.ok_or("a")?, r.b.ok_or("b")?);
            let base = level_at(a)?;
            // a stair started on a floor or foundation starts on its top
            let on = parts.iter().filter_map(|f| match &f.built.part {
                Part::Slab(s) if s.kind != "ceiling" && room::inside(&s.poly, a) && s.z1 >= base - 1.0 && s.z1 <= base + 24.0 => Some(s.z1),
                _ => None,
            }).fold(None, |m: Option<f64>, z| Some(m.map_or(z, |m| m.max(z))));
            let z0 = on.unwrap_or(base);
            let w = r.w.unwrap_or(u.stair_w);
            let sill = if r.h.is_none() { door_sill(&walls, a, b).filter(|s| s.0 > z0 + 4.0) } else { None };
            if let Some((_, top)) = sill {
                b = top;
            }
            let z1 = sill.map_or(z0 + r.h.unwrap_or(u.rise), |s| s.0);
            let bottom = if on.is_some() || level_at_point(world, a).is_some() { z0 } else { bottom_for(world, a, b, w, z0, z1, 8.0) };
            let s = site::Stair { a, b, w, bottom, z0, z1, tread: u.fm.clone(), side: u.mats.edge.clone() };
            // the ceilings and floors it rises through get a stairwell
            let mut remove = Vec::new();
            let mut add = vec![Built { part: Part::Stair(s.clone()), group: None }];
            for f in parts {
                if let Part::Slab(sl) = &f.built.part {
                    if let Some(h) = site::stair_hole(&s, sl) {
                        let mut n = sl.clone();
                        n.holes.push(h);
                        remove.push(f.ent);
                        add.push(Built { part: Part::Slab(n), group: f.built.group.clone() });
                    }
                }
            }
            plan(parts, &remove, add)
        }
        "fence" => {
            let (a, b) = (r.a.ok_or("a")?, r.b.ok_or("b")?);
            let base = level_at(a)?;
            let h = r.h.unwrap_or(u.fence_h);
            let kind = r.kind.clone().unwrap_or_else(|| site::FENCES[u.fence_kind.min(site::FENCES.len() - 1)].0.to_string());
            let bottom = if level_at_point(world, a).is_some() { base } else { bottom_for(world, a, b, 8.0, base, base + h, u.sink) };
            let ground = if level_at_point(world, a).is_some() { Vec::new() } else { fence_ground(world, a, b) };
            let f = site::Fence { kind, a, b, bottom, base, h, mat: u.mats.edge.clone(), gates: vec![], ground, turn: false };
            plan(parts, &[], vec![Built { part: Part::Fence(f), group: None }])
        }
        "slab" => {
            let kind = r.kind.clone().unwrap_or_else(|| "floor".into());
            if kind != "floor" && kind != "ceiling" {
                return Err(format!("{kind}: floor or ceiling"));
            }
            let (pieces, base, top, upper, group) = if let (Some(a), Some(b)) = (r.a, r.b) {
                let base = level_at(a)?;
                let top = r.top.unwrap_or(base + r.height.unwrap_or(u.height));
                (vec![room::rect(a, b)], base, top, r.upper.unwrap_or(level_at_point(world, a).is_some()), room::next_group(parts))
            } else if room::loops_at(&walls, r.at.ok_or("a и b, или at")?).is_empty() {
                return hand_slab(world, r, &kind);
            } else {
                let at = r.at.ok_or("a и b, или at")?;
                let loops = room::loops_at(&walls, at);
                let (lp, ws) = loops.first().ok_or("вокруг точки нет замкнутых стен")?;
                let wl: Vec<&Wall> = ws.iter().map(|i| &walls[*i]).collect();
                let pieces = room::fill(lp, &wl)?;
                let base = wl.iter().map(|w| w.base).fold(f64::MIN, f64::max);
                let top = wl.iter().map(|w| w.top).fold(f64::MAX, f64::min);
                let upper = wl.iter().all(|w| w.bottom >= w.base - 0.5);
                // a room drawn as one keeps its floor in its group, so moving a wall carries it along
                let all = walls_of(parts);
                let groups: HashSet<Option<String>> = ws
                    .iter()
                    .map(|i| all.get(*i).and_then(|(e, _)| parts.iter().find(|f| f.ent == *e)).and_then(|f| f.built.group.clone()))
                    .collect();
                let group = match groups.into_iter().collect::<Vec<_>>().as_slice() {
                    [Some(g)] => g.clone(),
                    _ => room::next_group(parts),
                };
                (pieces, base, top, upper, group)
            };
            let z = if kind == "ceiling" { (top - room::CEIL_T, top) } else { (if upper { base } else { base - room::FLOOR_DOWN }, base + room::FLOOR_UP) };
            // one floor and one ceiling per place
            for f in parts {
                if let Part::Slab(s) = &f.built.part {
                    if s.kind == kind && s.z0 < z.1 - 0.5 && s.z1 > z.0 + 0.5 && pieces.iter().any(|p| {
                        let c = mul2(p.iter().fold([0.0, 0.0], |acc, q| add2(acc, *q)), 1.0 / p.len() as f64);
                        room::inside(&s.poly, c)
                    }) {
                        return Err(if kind == "ceiling" { "здесь уже есть потолок".into() } else { "здесь уже есть пол".into() });
                    }
                }
            }
            let bs = pieces.into_iter().map(|p| room::slab(&kind, p, base, top, upper, &u.fm, &u.mats.edge, &u.cm, &group)).collect();
            plan(parts, &[], bs)
        }
        "move_wall" => {
            let e = r.ent.ok_or("ent")?;
            let by = r.by.ok_or("by")?;
            let (mut remove, mut add) = room::move_wall(parts, e, by)?;
            let sink = r.sink.unwrap_or(u.sink);
            for x in &mut add {
                if let Part::Wall(w) = &mut x.part {
                    if w.bottom < w.base - 0.5 {
                        w.bottom = bottom_for(world, w.a, w.b, w.t, w.base, w.top, sink);
                    }
                }
            }
            let low = |poly: &[V2]| plinth::ground_span(world, poly).map(|(lo, _)| (lo - sink).floor());
            for (pe, b) in plinth::refit(parts, &remove, &add, &low) {
                remove.push(pe);
                add.push(b);
            }
            plan(parts, &remove, add)
        }
        "hole" | "remove_hole" => {
            let e = r.ent.ok_or("ent")?;
            let f = parts.iter().find(|f| f.ent == e).ok_or("нет такого пола")?;
            let Part::Slab(sl) = &f.built.part else { return Err("это не пол и не потолок".into()) };
            let mut sl = sl.clone();
            if r.op == "hole" {
                let h = hatch(&sl, r.at.ok_or("at")?, r.w.unwrap_or(u.op_w), r.h.unwrap_or(u.op_h));
                hole_fits(&sl, &h)?;
                sl.holes.push(h);
            } else {
                let i = r.idx.ok_or("idx")?;
                if i >= sl.holes.len() {
                    return Err("нет такого проёма".into());
                }
                sl.holes.remove(i);
                sl.ladders.retain(|l| l.hole != i);
                for l in sl.ladders.iter_mut().filter(|l| l.hole > i) {
                    l.hole -= 1;
                }
            }
            plan(parts, &[e], vec![Built { part: Part::Slab(sl), group: f.built.group.clone() }])
        }
        "move_hole" => {
            let e = r.ent.ok_or("ent")?;
            let f = parts.iter().find(|f| f.ent == e).ok_or("нет такого пола")?;
            let Part::Slab(sl) = &f.built.part else { return Err("это не пол и не потолок".into()) };
            let mut sl = sl.clone();
            let i = r.idx.ok_or("idx")?;
            let old = sl.holes.get(i).ok_or("нет такого проёма")?.clone();
            let by = sub2(r.at.ok_or("at")?, hole_mid(&old));
            let h: Vec<V2> = old.iter().map(|p| add2(*p, by)).collect();
            hole_fits_but(&sl, &h, Some(i))?;
            sl.holes[i] = h;
            // a ladder goes with its hatch and stands on whatever floor is under it there
            for k in 0..sl.ladders.len() {
                if sl.ladders[k].hole != i {
                    continue;
                }
                let l = sl.ladders[k].clone();
                let foot = hatch::climb(&sl, &l).map(|c| [c.0[0], c.0[1]]).unwrap_or(r.at.unwrap_or_default());
                let z0 = floor_below(parts, foot, sl.z0).or_else(|| ground(world, foot, sl.z0 - 1.0)).ok_or("под люком нет пола")?;
                sl.ladders[k].z0 = z0;
                hatch::fits(&sl, &sl.ladders[k])?;
            }
            plan(parts, &[e], vec![Built { part: Part::Slab(sl), group: f.built.group.clone() }])
        }
        "ladder_hatch" => {
            let e = r.ent.ok_or("ent")?;
            let f = parts.iter().find(|f| f.ent == e).ok_or("нет такого потолка")?;
            let Part::Slab(sl) = &f.built.part else { return Err("это не потолок".into()) };
            if sl.kind != "ceiling" {
                return Err("люк с лестницей ставится в потолок".into());
            }
            // a shut attic is not drawn inside: the hatch would look into nothing
            let shut = parts.iter().any(|g| matches!(&g.built.part, Part::Roof(rf) if rf.attic == "shut" && attic::ceilings(parts, rf).iter().any(|c| c.ent == e)));
            if shut {
                return Err("чердак закрыт: у крыши выберите «Под крышей — чердак», тогда в него можно залезть".into());
            }
            let mut sl = sl.clone();
            let at = r.at.ok_or("at")?;
            let h = hatch(&sl, at, r.w.unwrap_or(u.op_w), r.h.unwrap_or(u.op_h));
            hole_fits(&sl, &h)?;
            sl.holes.push(h);
            let mut l = parts::HatchLadder { hole: sl.holes.len() - 1, edge: 1, z0: 0.0 };
            let foot = hatch::climb(&sl, &l).map(|c| [c.0[0], c.0[1]]).unwrap_or(at);
            l.z0 = match r.z0 {
                Some(z) => z,
                None => floor_below(parts, foot, sl.z0).or_else(|| ground(world, foot, sl.z0 - 1.0)).ok_or("под люком нет пола")?,
            };
            hatch::fits(&sl, &l)?;
            sl.ladders.push(l);
            plan(parts, &[e], vec![Built { part: Part::Slab(sl), group: f.built.group.clone() }])
        }
        "roof_hole" | "move_roof_hole" | "remove_roof_hole" | "drop_roof_holes" => {
            let e = r.ent.ok_or("ent")?;
            let f = parts.iter().find(|f| f.ent == e).ok_or("нет такой крыши")?;
            let Part::Roof(rf) = &f.built.part else { return Err("это не крыша".into()) };
            let mut rf = rf.clone();
            let before = roof::layout(&rf);
            let i = match r.op.as_str() {
                "roof_hole" => {
                    let kind = r.kind.clone().unwrap_or_else(|| "window".into());
                    if !roofhole::KINDS.iter().any(|k| k.0 == kind) {
                        return Err(format!("{kind}: нет такого окна в крыше"));
                    }
                    let (w, l) = roof_hole_size(&kind, r.w, r.h, u);
                    rf.holes.push(roof::RoofHole { kind, fx: 0.0, fy: 0.0, w, l });
                    let i = rf.holes.len() - 1;
                    rf.put_hole(i, r.at.ok_or("at")?);
                    Some(i)
                }
                "move_roof_hole" => {
                    let i = r.idx.ok_or("idx")?;
                    if i >= rf.holes.len() {
                        return Err("нет такого окна".into());
                    }
                    rf.put_hole(i, r.at.ok_or("at")?);
                    Some(i)
                }
                "drop_roof_holes" => {
                    let mut k = before.iter().map(|p| p.is_some());
                    rf.holes.retain(|_| k.next().unwrap_or(true));
                    if rf.holes.len() == before.len() {
                        return Err("все окна в крыше стоят на месте".into());
                    }
                    None
                }
                _ => {
                    let i = r.idx.ok_or("idx")?;
                    if i >= rf.holes.len() {
                        return Err("нет такого окна".into());
                    }
                    rf.holes.remove(i);
                    None
                }
            };
            if let Some(i) = i {
                roof::hole_check(&rf, i, &before)?;
            }
            plan(parts, &[e], vec![Built { part: Part::Roof(rf), group: f.built.group.clone() }])
        }
        "opening" | "move_opening" | "remove_opening" => {
            let e = r.ent.ok_or("ent")?;
            let f = parts.iter().find(|f| f.ent == e).ok_or("нет такой стены")?;
            let Part::Wall(w) = &f.built.part else { return Err("это не стена".into()) };
            let mut w = w.clone();
            match r.op.as_str() {
                "opening" => {
                    let id = r.kind.clone().unwrap_or_else(|| "door".into());
                    let p = OPENINGS.iter().find(|p| p.0 == id).copied().unwrap_or(OPENINGS[0]);
                    let mut o = geom::Opening { kind: id, at: r.u.ok_or("u")?, w: r.w.unwrap_or(p.2), z0: r.z0.unwrap_or(p.4), h: r.h.unwrap_or(p.3), arch: r.arch.unwrap_or(p.5), leaf: false, flip: false };
                    // a leaf brings its own size: the opening is cut to the model
                    if r.leaf.unwrap_or(u.op_leaf) {
                        if let Some(m) = leaf::model_for(&o.kind) {
                            let vfs = world.get_resource::<crate::assets::Lib>().map(|l| l.vfs.clone()).ok_or("модели не загружены")?;
                            let b = leaf::model_box(&vfs, m).ok_or_else(|| format!("нет модели створки {m}{}", if vfs.exists(m) { " (файл есть, не читается)" } else { "" }))?;
                            let (lw, lh) = leaf::leaf_size(&b);
                            (o.w, o.h, o.arch, o.leaf) = (lw.round(), lh.round(), false, true);
                        }
                    }
                    w.openings.push(o);
                }
                "move_opening" => {
                    let i = r.idx.ok_or("idx")?;
                    w.openings.get_mut(i).ok_or("нет такого проёма")?.at = r.u.ok_or("u")?;
                }
                _ => {
                    let i = r.idx.ok_or("idx")?;
                    if i >= w.openings.len() {
                        return Err("нет такого проёма".into());
                    }
                    w.openings.remove(i);
                }
            }
            w.openings.sort_by(|a, b| a.at.total_cmp(&b.at));
            plan(parts, &[e], vec![Built { part: Part::Wall(w), group: f.built.group.clone() }])
        }
        "roof" => {
            let at = r.at.ok_or("at")?;
            let loops = room::loops_at(&walls, at);
            if loops.is_empty() {
                return hand_roof(world, r);
            }
            let (lp, ws) = loops.first().ok_or("вокруг точки нет замкнутых стен")?;
            let mut rect = room::simplify(lp);
            let mut ws: Vec<usize> = ws.clone();
            let roof_over = |poly: &[V2], z: f64| {
                parts.iter().find(|f| matches!(&f.built.part, Part::Roof(o) if (o.zb - z).abs() < 1.0 && (room::inside(poly, room::inner_point(&o.rect)) || room::inside(&o.rect, room::inner_point(poly)))))
            };
            let roofed = |poly: &[V2], z: f64| roof_over(poly, z).is_some();
            // the next room's roof, when it grows over this room too
            let mut grown: Option<&Found> = None;
            if rect.len() == 4 {
                // two rooms of the same height making an L or a T get one roof over both; one already on
                // the other room is carried over both when it is a plain roof over just that room
                let top = |ws: &[usize]| ws.iter().map(|i| walls[*i].top).fold(f64::MAX, f64::min);
                let same = |a: &[V2], b: &[V2]| a.len() == b.len() && a.iter().all(|p| b.iter().any(|q| len2(sub2(*p, *q)) < 0.5));
                let z0 = top(&ws);
                let reach = ws.iter().map(|i| walls[*i].t).fold(8.0, f64::max);
                'find: for i in 0..4 {
                    let (a, b) = (rect[i], rect[(i + 1) % 4]);
                    let d = sub2(b, a);
                    let out = unit2([d[1], -d[0]]);
                    for t in [0.1, 0.3, 0.5, 0.7, 0.9] {
                        let q = add2(add2(a, mul2(d, t)), mul2(out, reach));
                        let Some((lp2, ws2)) = room::loops_at(&walls, q).into_iter().next() else { continue };
                        let r2 = room::simplify(&lp2);
                        if r2.len() != 4 || (top(&ws2) - z0).abs() >= 1.0 || roofed(&rect, z0) {
                            continue;
                        }
                        let old = roof_over(&r2, z0);
                        if old.is_some_and(|f| !matches!(&f.built.part, Part::Roof(o) if o.stop.is_empty() && matches!(o.shape.as_str(), "gable" | "flat") && same(&o.rect, &r2))) {
                            continue;
                        }
                        if let Some(l) = room::joined(&rect, &r2).filter(|l| roof::fits(l)) {
                            rect = l;
                            grown = old;
                            for k in ws2 {
                                if !ws.contains(&k) {
                                    ws.push(k);
                                }
                            }
                            break 'find;
                        }
                    }
                }
            }
            if !roof::fits(&rect) {
                return Err(roof::NOT_RECT.into());
            }
            let n = rect.len();
            // from the lowest corner, so a stored side means the same edge every time
            let first = (0..n).min_by(|&i, &j| (rect[i][1], rect[i][0]).partial_cmp(&(rect[j][1], rect[j][0])).unwrap_or(std::cmp::Ordering::Equal)).unwrap_or(0);
            rect.rotate_left(first);
            let wl: Vec<&Wall> = ws.iter().map(|i| &walls[*i]).collect();
            let zb = wl.iter().map(|w| w.top).fold(f64::MAX, f64::min);
            let wt = wl.iter().map(|w| w.t).fold(0.0, f64::max);
            let shape_i = r.kind.as_deref().and_then(|k| roof::SHAPES.iter().position(|s| s.0 == k)).unwrap_or(u.roof_shape);
            let shape = roof::SHAPES[shape_i.min(roof::SHAPES.len() - 1)].0.to_string();
            let side = match r.idx {
                Some(s) => s,
                // an L with equal wings: which one runs through
                None if n != 4 => u.roof_turn,
                None if shape == "shed" => {
                    // the low eave on the side nearest the cursor
                    (0..4).min_by(|&i, &j| seg_dist(at, rect[i], rect[(i + 1) % 4]).0.total_cmp(&seg_dist(at, rect[j], rect[(j + 1) % 4]).0)).unwrap_or(0) + u.roof_turn
                }
                None => {
                    let long = if len2(sub2(rect[1], rect[0])) >= len2(sub2(rect[2], rect[1])) { 0 } else { 1 };
                    long + u.roof_turn
                }
            } % 4;
            if parts.iter().any(|f| grown.is_none_or(|g| g.ent != f.ent) && matches!(&f.built.part, Part::Roof(o) if (o.zb - zb).abs() < 1.0 && (room::inside(&rect, room::inner_point(&o.rect)) || room::inside(&o.rect, room::inner_point(&rect))))) {
                return Err("здесь уже есть крыша".into());
            }
            let all = walls_of(parts);
            // a room next to another shares a wall of that room's group: the roof goes with the most walls
            let mut count: HashMap<String, usize> = HashMap::new();
            for g in ws.iter().filter_map(|i| all.get(*i).and_then(|(e, _)| parts.iter().find(|f| f.ent == *e)).and_then(|f| f.built.group.clone())) {
                *count.entry(g).or_default() += 1;
            }
            let mut ranked: Vec<(String, usize)> = count.into_iter().collect();
            ranked.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
            let group = match ranked.as_slice() {
                [(g, n), rest @ ..] if rest.first().is_none_or(|x| x.1 < *n) => g.clone(),
                _ => room::next_group(parts),
            };
            // a roof already on the next room over a shared wall: neither overhangs the other
            let mut stop = Vec::new();
            let mut nb: Vec<(u64, Built)> = Vec::new();
            for f in parts {
                if let Part::Roof(o) = &f.built.part {
                    if (o.zb - zb).abs() >= 1.0 || o.rect.len() != 4 || n != 4 {
                        continue;
                    }
                    let mut o2 = o.clone();
                    for i in 0..4 {
                        for j in 0..4 {
                            if shared_edge((rect[i], rect[(i + 1) % 4]), (o.rect[j], o.rect[(j + 1) % 4])) {
                                if !stop.contains(&i) {
                                    stop.push(i);
                                }
                                if !o2.stop.contains(&j) {
                                    o2.stop.push(j);
                                }
                            }
                        }
                    }
                    if o2.stop != o.stop {
                        o2.stop.sort();
                        nb.push((f.ent, Built { part: Part::Roof(o2), group: f.built.group.clone() }));
                    }
                }
            }
            stop.sort();
            let mut roof = roof::Roof {
                shape,
                rect,
                side,
                zb,
                pitch: r.by.unwrap_or(u.pitch),
                over: r.w.unwrap_or(u.over),
                thick: 8.0,
                wt,
                fill: r.floor.unwrap_or(u.gables),
                stop,
                roof: u.mr.clone(),
                under: u.mu.clone(),
                edge: u.mats.edge.clone(),
                out: wl[0].mats.out.clone(),
                inn: wl[0].mats.inn.clone(),
                attic: attic::ATTICS[u.attic.min(attic::ATTICS.len() - 1)].0.to_string(),
                holes: Vec::new(), glass: String::new(), frame: String::new(), tops: Vec::new(),
            };
            if attic::needs_gables(&roof.attic) {
                roof.fill = true;
            }
            let mut gone: Vec<u64> = nb.iter().map(|(e, _)| *e).collect();
            let mut group = Some(group);
            if let Some(g) = grown {
                // the house keeps the look of the roof it had
                if let Part::Roof(o) = &g.built.part {
                    roof = roof::Roof { rect: roof.rect, side: roof.side, zb: roof.zb, wt: roof.wt, stop: Vec::new(), ..o.clone() };
                    // its windows stay where they are over the room they were on
                    for (i, h) in o.holes.iter().enumerate() {
                        roof.put_hole(i, o.hole_at(h));
                    }
                }
                gone.push(g.ent);
                group = g.built.group.clone().or(group);
            }
            // an attic keeps the room as it was built, with or without its ceiling
            let (cg, ca) = if roof.attic.is_empty() {
                (Vec::new(), Vec::new())
            } else {
                attic::ceiling_change(parts, &walls, &roof, group.as_deref().unwrap_or_default(), (&u.fm, &u.mats.edge, &u.cm))?
            };
            gone.extend(cg);
            let mut add = vec![Built { part: Part::Roof(roof), group }];
            add.extend(nb.into_iter().map(|(_, b)| b));
            add.extend(ca);
            plan(parts, &gone, add)
        }
        "tower" => {
            let c = r.a.ok_or("a")?;
            let rr = r.w.ok_or("w")?;
            let shape = r.kind.clone().unwrap_or_else(|| tower::TOWERS[u.tower_shape.min(tower::TOWERS.len() - 1)].0.to_string());
            let n = tower::sides_of(&shape).ok_or_else(|| format!("{shape}: round, oct или square"))?;
            let t = r.thick.unwrap_or(u.thick);
            tower::check(rr, t)?;
            let base = level_at(c)?;
            let top = r.top.unwrap_or(base + r.height.unwrap_or(u.height));
            let upper = r.upper.unwrap_or(level_at_point(world, c).is_some());
            let half = rr - t / 2.0;
            if !upper {
                too_steep(world, &site_poly(sub2(c, [half, half]), add2(c, [half, half])), "башней")?;
            }
            let group = room::next_group(parts);
            let sink = r.sink.unwrap_or(u.sink);
            let pl = match u.plinth_spec(r.plinth, r.plinth_out, &u.mats.out).filter(|_| !upper) {
                Some((ledge, st, ss)) => Some(plinth::under_room(world, parts, sub2(c, [half, half]), add2(c, [half, half]), t, ledge, r.plinth_h.unwrap_or(u.plinth_h), sink, &st, &ss, &group)?),
                None => None,
            };
            let (base, top) = match (&pl, upper) {
                (None, false) if !walls.iter().any(|w| (w.base - base).abs() < 0.5) => {
                    let hi = plinth::ground_span(world, &room::rect(sub2(c, [rr, rr]), add2(c, [rr, rr]))).map_or(base, |(_, hi)| hi.round().max(base));
                    (hi, top + (hi - base))
                }
                _ => (base, top),
            };
            let (base, top, upper) = match &pl {
                Some(p) => (p.top, p.top + (top - base), true),
                None => (base, top, upper),
            };
            let verts = tower::ring(c, rr, t, n, -std::f64::consts::FRAC_PI_2);
            let crenel = r.crenel.unwrap_or(u.crenel_now());
            let mut add: Vec<Built> = Vec::new();
            for k in 0..n {
                let (a, b) = (verts[k], verts[(k + 1) % n]);
                let bottom = if upper { base } else { bottom_for(world, a, b, t, base, top, sink) };
                add.push(Built { part: Part::Wall(Wall { a, b, bottom, base, top, t, mats: u.mats.clone(), openings: vec![], crenel }), group: Some(group.clone()) });
            }
            let inner = tower::inside(&verts, t)?;
            if r.floor.unwrap_or(u.tower_floor) {
                add.push(room::slab("floor", inner.clone(), base, top, upper, &u.fm, &u.mats.edge, &u.cm, &group));
            }
            if r.ceiling.unwrap_or(u.tower_deck) {
                add.push(room::slab("ceiling", inner, base, top, upper, &u.fm, &u.mats.edge, &u.cm, &group));
            }
            match pl {
                Some(p) => {
                    let mut all = p.add;
                    all.extend(add);
                    plan(parts, &p.remove, all)
                }
                None => plan(parts, &[], add),
            }
        }
        "ramp" => {
            let (a, b) = (r.a.ok_or("a")?, r.b.ok_or("b")?);
            let base = level_at(a)?;
            // like a stair: one started on a floor or foundation starts on its top
            let on = parts.iter().filter_map(|f| match &f.built.part {
                Part::Slab(s) if s.kind != "ceiling" && room::inside(&s.poly, a) && s.z1 >= base - 1.0 && s.z1 <= base + 24.0 => Some(s.z1),
                _ => None,
            }).fold(None, |m: Option<f64>, z| Some(m.map_or(z, |m| m.max(z))));
            let z0 = on.unwrap_or(base);
            let w = r.w.unwrap_or(u.ramp_w);
            let z1 = z0 + r.h.unwrap_or(u.ramp_rise);
            let bottom = if on.is_some() || level_at_point(world, a).is_some() { z0 } else { bottom_for(world, a, b, w, z0, z1, 8.0) };
            let rp = site::Ramp { a, b, w, bottom, z0, z1, top: u.fm.clone(), side: u.mats.edge.clone() };
            plan(parts, &[], vec![Built { part: Part::Ramp(rp), group: None }])
        }
        "gate" | "remove_gate" => {
            let e = r.ent.ok_or("ent")?;
            let f = parts.iter().find(|f| f.ent == e).ok_or("нет такой ограды")?;
            let Part::Fence(fe) = &f.built.part else { return Err("это не ограда".into()) };
            let mut fe = fe.clone();
            if r.op == "gate" {
                fe.gates.push((r.u.ok_or("u")?, r.w.unwrap_or(site::GATE_W)));
            } else {
                let i = r.idx.ok_or("idx")?;
                if i >= fe.gates.len() {
                    return Err("нет такой калитки".into());
                }
                fe.gates.remove(i);
            }
            fe.gates.sort_by(|a, b| a.0.total_cmp(&b.0));
            fe.check_gates()?;
            plan(parts, &[e], vec![Built { part: Part::Fence(fe), group: f.built.group.clone() }])
        }
        "copy_house" => {
            let e = r.ent.ok_or("ent")?;
            let ents = house::house_of(parts, e);
            house::copy_plan(world, &ents, r.a.ok_or("a")?, r.turn.unwrap_or(0))
        }
        other => Err(format!("no plan for {other}")),
    }
}

// ------------------------------------------------------------------------------------------ viewport

fn ray_src(r: &Ray3d) -> ([f64; 3], [f64; 3]) {
    let o = to_source(r.origin);
    let d = to_source(*r.direction);
    ([o[0] as f64, o[1] as f64, o[2] as f64], [d[0] as f64, d[1] as f64, d[2] as f64])
}

fn plane_hit(o: [f64; 3], d: [f64; 3], z: f64) -> Option<V2> {
    if d[2].abs() < 1e-6 {
        return None;
    }
    let t = (z - o[2]) / d[2];
    (t > 0.0).then(|| [o[0] + d[0] * t, o[1] + d[1] * t])
}

/// Where the cursor points in plan, and the ground height there.
fn raw_point(world: &World, ray: &Ray3d, level: Option<f64>) -> Option<(V2, f64)> {
    let (o, d) = ray_src(ray);
    // the working level only over what it stands on: elsewhere the plane runs through the air, and
    // above the camera through the sky
    if let Some(p) = level.filter(|z| o[2] > *z).and_then(|z| plane_hit(o, d, z).filter(|p| holds(world, *p, z)).map(|p| (p, z))) {
        return Some(p);
    }
    // the ground through built walls: a wall in front must not stop the line being drawn behind it
    let b = world.get_resource::<crate::brushes::Brushes>()?;
    let skip: HashSet<u64> = world.resource::<BuiltCache>().parts.iter().flat_map(|f| f.solids.iter().copied()).collect();
    let mut t = b.ray(o, d, &skip, false).map(|h| h.1);
    if let Some(tr) = b.terrain() {
        if let Some(h) = tr.ray(ray.origin, *ray.direction, 1e6) {
            let th = h.t as f64 * (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            t = Some(t.map_or(th, |x: f64| x.min(th)));
        }
    }
    let t = t?;
    let n = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(1e-9);
    let p = [o[0] + d[0] / n * t, o[1] + d[1] / n * t, o[2] + d[2] / n * t];
    Some(([p[0], p[1]], p[2]))
}

/// A stepped corner `at` moved, along each ground axis on its own, onto a block face's line within a few
/// pixels of the pointer's point `raw` (Source); left as it is along an axis that catches nothing.
fn stick_corner(world: &World, ctrl: bool, at: V2, raw: [f64; 3]) -> V2 {
    let Some(reach) = crate::stick::on(world, ctrl).then(|| crate::stick::reach_in(world, Vec3::from_array(to_bevy(raw)))).flatten() else {
        crate::stick::clear();
        return at;
    };
    let planes = crate::stick::around(world.resource::<crate::brushes::Brushes>(), raw, raw, &HashSet::new());
    let (by, caught) = crate::stick::snap(&planes, raw, raw, [[true; 2], [true; 2], [false; 2]], reach, None);
    let p = [0, 1].map(|k| if caught.iter().any(|c| c.axis == k) { raw[k] + by[k] } else { at[k] });
    crate::stick::show(caught, [p[0], p[1], raw[2]], [p[0], p[1], raw[2]]);
    p
}

fn snap(walls: &[Wall], raw: V2, free: bool, draw: Option<&Draw>, grid: f64, reach: f64) -> Snap {
    if free {
        return Snap { p: [raw[0].round(), raw[1].round()], kind: SnapKind::Free, level: None };
    }
    // ends and corners of built walls, and the chain's own first point
    let mut best: Option<(f64, V2, Option<(f64, f64)>)> = None;
    for w in walls {
        for p in [w.a, w.b] {
            let d = len2(sub2(p, raw));
            if d < reach && best.is_none_or(|b| d < b.0) {
                best = Some((d, p, Some((w.base, w.top))));
            }
        }
    }
    if let Some(dr) = draw {
        let d = len2(sub2(dr.first, raw));
        if dr.segs > 0 && d < reach && best.is_none_or(|b| d < b.0) {
            best = Some((d, dr.first, None));
        }
    }
    if let Some((_, p, level)) = best {
        return Snap { p, kind: SnapKind::End, level };
    }
    let g = grid.max(1.0);
    let on_grid = |v: f64| (v / g).round() * g;
    // along 0/45/90° from the last point
    if let Some(dr) = draw {
        let v = sub2(raw, dr.start);
        let l = len2(v);
        if l > 1.0 {
            let ang = v[1].atan2(v[0]);
            let step = std::f64::consts::FRAC_PI_4;
            let k = (ang / step).round();
            if (ang - k * step).abs() < 8f64.to_radians() {
                let dir = [(k * step).cos().round_ties_even(), (k * step).sin().round_ties_even()];
                let diag = dir[0] != 0.0 && dir[1] != 0.0;
                let unit = if diag { g * std::f64::consts::SQRT_2 } else { g };
                let s = (l / unit).round().max(1.0) * g;
                let p = [dr.start[0] + dir[0] * s, dr.start[1] + dir[1] * s];
                // a built wall's line crossed on the way still wins when it is right there
                for w in walls {
                    let (dd, t) = seg_dist(raw, w.a, w.b);
                    if dd < reach * 0.5 && t > 0.0 && t < 1.0 {
                        let q = add2(w.a, mul2(sub2(w.b, w.a), t));
                        return Snap { p: [q[0].round(), q[1].round()], kind: SnapKind::OnWall, level: Some((w.base, w.top)) };
                    }
                }
                return Snap { p, kind: SnapKind::Angle, level: None };
            }
        }
    }
    for w in walls {
        let (dd, t) = seg_dist(raw, w.a, w.b);
        if dd < reach && t > 0.0 && t < 1.0 {
            // on the wall's line, on the grid along it
            let dir = unit2(sub2(w.b, w.a));
            let along = dot2(sub2(raw, w.a), dir);
            let s = (along / g).round() * g;
            let q = add2(w.a, mul2(dir, s.clamp(0.0, w.len())));
            return Snap { p: [(q[0] * 1000.0).round() / 1000.0, (q[1] * 1000.0).round() / 1000.0], kind: SnapKind::OnWall, level: Some((w.base, w.top)) };
        }
    }
    Snap { p: [on_grid(raw[0]), on_grid(raw[1])], kind: SnapKind::Grid, level: None }
}

fn fmt_len(l: f64) -> String {
    format!("{} м · {:.0} ед.", format!("{:.2}", l / UNITS_PER_M).replace('.', ","), l)
}

fn clear_ghost(world: &mut World) {
    let es: Vec<Entity> = world.query_filtered::<Entity, With<GhostMesh>>().iter(world).collect();
    for e in es {
        world.despawn(e);
    }
    let mut l = world.resource_mut::<GhostLines>();
    l.lines.clear();
    l.bad.clear();
    l.felt.clear();
}

/// Ghost of a plan: the brushes as they will look, with their edges outlined.
fn show_ghost(world: &mut World, p: &Plan) {
    clear_ghost(world);
    let mut texts = Vec::new();
    let mut lines = Vec::new();
    let mut n = 0u64;
    for (_, pieces) in &p.add {
        for s in pieces {
            let (_, t) = geom::solid_text(s, "\n", &mut || {
                n += 1;
                n
            });
            if let Some(solid) = crate::brushedit::parse(&t) {
                let (faces, _) = crate::brush::solid_faces(&solid);
                for f in faces {
                    for i in 0..f.verts.len() {
                        let a = f.verts[i];
                        let b = f.verts[(i + 1) % f.verts.len()];
                        lines.push((Vec3::from_array(to_bevy(a)), Vec3::from_array(to_bevy(b))));
                    }
                }
            }
            texts.push(t);
        }
    }
    let meshes = crate::brushes::mesh_preview(world, &texts);
    for (mat, acc) in meshes {
        let Some(m) = world.resource::<crate::assets::Lib>().mats.get(&mat).cloned() else { continue };
        let (mesh, aabb) = render::make_world_mesh(acc.into_mesh(false));
        let h = world.resource_mut::<Assets<Mesh>>().add(mesh);
        world.spawn((Mesh3d(h), MeshMaterial3d::<WfMaterial>(m), Transform::IDENTITY, aabb, GhostMesh));
    }
    world.resource_mut::<BuildUi>().felt_shown = p.felt.as_ref().map(|f| f.0.taken.clone()).unwrap_or_default();
    let mut g = world.resource_mut::<GhostLines>();
    g.lines = lines;
    g.felt = p.felt.as_ref().map(|f| f.1.iter().map(|(a, b)| (Vec3::from_array(to_bevy(*a)), Vec3::from_array(to_bevy(*b)))).collect()).unwrap_or_default();
}

fn ensure_mats(world: &mut World) {
    let (m, fm, cm, mr, mu, st, stt) = {
        let u = world.resource::<BuildUi>();
        (u.mats.clone(), u.fm.clone(), u.cm.clone(), u.mr.clone(), u.mu.clone(), u.stone.clone(), u.stone_top.clone())
    };
    for x in [&m.out, &m.inn, &m.edge, &fm, &cm, &mr, &mu, &st, &stt] {
        crate::brushes::ensure_material(world, x);
    }
}

/// The grid round the point the tool snaps to: on the level the part starts at, its lines through where the
/// snap counts from. A rectangle being drawn is measured along its sides; walls, towers and the rest already
/// say their lengths by the pointer.
pub(crate) fn guide(world: &World, lk: &crate::ui::workgrid::Look) -> Option<crate::ui::workgrid::Guide> {
    use crate::ui::workgrid::{Frame3, Guide, Sizes};
    if world.get_resource::<crate::ui::UiState>()?.tool != crate::ui::Tool::Build {
        return None;
    }
    let u = world.get_resource::<BuildUi>()?;
    let (at, kind) = world.get_resource::<GhostLines>()?.marker?;
    let view = world.resource::<ViewState>();
    let grid = view.block_grid() as f64;
    let p = to_source(at).map(|x| x as f64);
    if let Some(g) = &u.grab {
        // a room wall goes by whole steps from where it was taken
        let f = Frame3::level(g.z, 0.0, [g.from[0], g.from[1], g.z]);
        let to = add2(g.from, mul2(g.n, g.by));
        let mut gd = Guide::new(f, vec![[g.from[0], g.from[1], g.z]], grid);
        gd.free = lk.ctrl || !view.snap;
        gd.mark = Some([to[0], to[1], g.z]);
        return Some(gd);
    }
    if u.copy.is_none() && matches!(u.kind, Kind::Opening | Kind::Roof | Kind::Edit) || u.kind == Kind::Fence && u.fence_gate {
        return None;
    }
    let draw = u.draw.as_ref();
    let origin = match (kind, draw) {
        (SnapKind::Angle, Some(d)) => [d.start[0], d.start[1], p[2]],
        // a corner or a wall's line is a place of its own, not a node of the world's grid
        (SnapKind::End | SnapKind::OnWall, _) => p,
        _ => [0.0; 3],
    };
    let mut g = Guide::level_at(p, origin, grid, kind == SnapKind::Free);
    if let Some(d) = draw {
        g.pts.push([d.start[0], d.start[1], d.base]);
        let s = u.snap.map_or([p[0], p[1]], |s| s.p);
        if matches!(u.kind, Kind::Room | Kind::Floor | Kind::Ceiling | Kind::Found) && u.copy.is_none() {
            let (lo, hi) = ([d.start[0].min(s[0]), d.start[1].min(s[1])], [d.start[0].max(s[0]), d.start[1].max(s[1])]);
            let h = if matches!(u.kind, Kind::Room) { (d.top - d.base).max(0.0) } else { 0.0 };
            g.sizes = (hi[0] - lo[0] >= 1.0 && hi[1] - lo[1] >= 1.0).then(|| Sizes::of_box([lo[0], lo[1], d.base], [hi[0], hi[1], d.base + h], false));
        }
    }
    Some(g)
}

/// What every frame of the tool works out first, for the wall and the area tools.
struct Frame {
    ray: Option<(Vec2, Ray3d)>,
    over_ui: bool,
    left_down: bool,
    left_up: bool,
    level: Option<f64>,
    sn: Option<Snap>,
    raw: Option<V2>,
    ground_z: Option<f64>,
    grid: f64,
    free: bool,
}

/// One frame of the build tool in the 3D view.
pub fn viewport(world: &mut World, ray: Option<(Vec2, Ray3d)>, over_ui: bool, typing: bool) {
    if !world.contains_resource::<crate::brushes::Brushes>() {
        return;
    }
    presets(world);
    refresh(world);
    let buttons = world.resource::<ButtonInput<MouseButton>>().clone();
    let keys = world.resource::<ButtonInput<KeyCode>>().clone();
    let ctrl = keys.pressed(KeyCode::ControlLeft) || keys.pressed(KeyCode::ControlRight);
    if !typing && keys.just_pressed(KeyCode::Escape) {
        if !world.resource_mut::<BuildUi>().back() {
            world.resource_mut::<crate::ui::UiState>().tool = crate::ui::Tool::Select;
            clear_ghost(world);
            return;
        }
    }
    if !typing && (keys.just_pressed(KeyCode::Enter) || keys.just_pressed(KeyCode::NumpadEnter)) {
        world.resource_mut::<BuildUi>().draw = None;
    }
    // undo and redo end the chain: its last point may be gone
    if ctrl && (keys.just_pressed(KeyCode::KeyZ) || keys.just_pressed(KeyCode::KeyY)) {
        let mut u = world.resource_mut::<BuildUi>();
        u.draw = None;
        u.grab = None;
        u.slide = None;
        u.roof_slide = None;
        u.hatch_slide = None;
    }
    // Right button held and moved turns the view and leaves the chain and the drag as they are. A plain click
    // steps back like Esc; with nothing to step back from it leaves the tool. With «Двигаться, пока ставишь»
    // off a press drops a drag at once, as it used to.
    // Slides have their own right-button cancel; a click that dropped a drag is spent and steps back no further.
    if buttons.just_pressed(MouseButton::Right) {
        world.resource_mut::<BuildUi>().rmb_spent = false;
    }
    let drop_held = world.resource::<BuildUi>().held() && !crate::ui::flyhold::on(world) && buttons.just_pressed(MouseButton::Right);
    let click = !drop_held && !typing && crate::ui::flyhold::clicked() && !over_ui && !std::mem::take(&mut world.resource_mut::<BuildUi>().rmb_spent);
    if drop_held || (click && world.resource::<BuildUi>().held()) {
        let mut u = world.resource_mut::<BuildUi>();
        u.draw = None;
        u.grab = None;
        if u.egrab.take().is_some() {
            u.ghost_key.clear();
            u.error = None;
        }
        u.rmb_spent = drop_held;
    } else if click {
        let mut u = world.resource_mut::<BuildUi>();
        u.error = None;
        if !u.back() {
            world.resource_mut::<crate::ui::UiState>().tool = crate::ui::Tool::Select;
            clear_ghost(world);
            return;
        }
    }
    ensure_mats(world);
    if std::mem::take(&mut world.resource_mut::<BuildUi>().level_site) {
        world.resource_mut::<Actions>().push(Action::House(HouseReq { op: "level_site".into(), ..Default::default() }));
    }
    let (level, draw, kind) = {
        let u = world.resource::<BuildUi>();
        (u.level, u.draw.clone(), u.kind)
    };
    let walls: Vec<Wall> = walls_of(&world.resource::<BuiltCache>().parts).into_iter().map(|x| x.1).collect();
    let grid = world.resource::<ViewState>().block_grid() as f64;
    let use_grid = world.resource::<ViewState>().snap;
    let hit = match (ray, over_ui) {
        (Some((_, r)), false) => raw_point(world, &r, level),
        _ => None,
    };
    let reach = ray.map(|(_, r)| {
        let o = to_source(r.origin);
        hit.map(|(p, z)| len2(sub2(p, [o[0] as f64, o[1] as f64])).hypot(z - o[2] as f64) * 0.02).unwrap_or(12.0).clamp(10.0, 64.0)
    }).unwrap_or(12.0);
    // a drag that starts away from the chain's end is a wall of its own
    let mut draw = draw;
    if let (Some(d), Some((px, _))) = (draw.as_mut(), ray) {
        if let (Some(p0), Some((at, base, top))) = (d.press, d.press_at) {
            if kind == Kind::Wall && p0.distance(px) >= 5.0 && len2(sub2(at, d.start)) > geom::JOIN_EPS {
                d.start = at;
                d.first = at;
                d.base = base;
                d.top = top;
                d.segs = 0;
                d.press_at = None;
                world.resource_mut::<BuildUi>().draw = Some(d.clone());
            }
        }
    }
    let chain = if matches!(kind, Kind::Wall | Kind::Stairs | Kind::Fence | Kind::Ramp | Kind::Arch) { draw.as_ref() } else { None };
    let sn = hit.map(|(p, _)| snap(&walls, p, ctrl || !use_grid, chain, grid, reach));
    // a corner off the built walls lines up with the faces of the blocks around it
    let sn = match (sn, hit) {
        (Some(s), Some((p, z))) if s.kind == SnapKind::Grid && matches!(kind, Kind::Wall | Kind::Room) => Some(Snap { p: stick_corner(world, ctrl, s.p, [p[0], p[1], z]), ..s }),
        _ => {
            crate::stick::clear();
            sn
        }
    };
    let (sn, hit) = alt_height(world, kind, ray, over_ui, sn, hit, ctrl || !use_grid, grid);
    if world.resource::<BuildUi>().alt_hold.is_some() {
        draw = world.resource::<BuildUi>().draw.clone();
    }
    {
        let mut u = world.resource_mut::<BuildUi>();
        u.snap = sn;
        u.cursor_px = ray.map(|r| r.0);
    }
    let ground_z = hit.map(|h| h.1);
    // where the part would start, and how high that is over the ground under it
    let mut above = None;
    {
        let at = sn.map(|s| {
            let z = match (&draw, level) {
                (Some(d), _) => d.base,
                (None, Some(l)) if holds(world, s.p, l) => l,
                _ => s.level.map(|l| l.0).or(ground_z).unwrap_or(0.0),
            };
            (s, z)
        });
        let mut drop = None;
        if let Some((s, z)) = at {
            if let Some(g) = ground(world, s.p, z + 1.0) {
                if z - g >= 1.0 {
                    above = Some(z - g);
                    drop = Some((Vec3::from_array(to_bevy([s.p[0], s.p[1], z])), Vec3::from_array(to_bevy([s.p[0], s.p[1], g]))));
                }
            }
        }
        let mut gl = world.resource_mut::<GhostLines>();
        gl.marker = at.map(|(s, z)| (Vec3::from_array(to_bevy([s.p[0], s.p[1], z])), s.kind));
        gl.drop = drop;
    }
    let on_ground = world.resource::<BuildUi>().copy.is_some() || (!matches!(kind, Kind::Opening | Kind::Roof | Kind::Edit) && !(kind == Kind::Fence && world.resource::<BuildUi>().fence_gate));
    if !on_ground {
        above = None;
        world.resource_mut::<GhostLines>().drop = None;
    }
    let f = Frame {
        ray,
        over_ui,
        left_down: buttons.just_pressed(MouseButton::Left) && !over_ui,
        left_up: buttons.just_released(MouseButton::Left),
        level,
        sn,
        raw: hit.map(|h| h.0),
        ground_z,
        grid,
        free: ctrl || !use_grid,
    };
    if world.resource::<BuildUi>().copy.is_some() {
        world.resource_mut::<GhostLines>().handles.clear();
        copy_frame(world, f, typing);
    } else if kind == Kind::Wall {
        world.resource_mut::<GhostLines>().handles.clear();
        wall_frame(world, f, draw);
    } else if kind == Kind::Opening {
        opening_frame(world, f);
    } else if kind == Kind::Roof {
        roof_frame(world, f, typing);
    } else if kind == Kind::House {
        world.resource_mut::<GhostLines>().handles.clear();
        house_frame(world, f, typing);
    } else if kind == Kind::Tower {
        world.resource_mut::<GhostLines>().handles.clear();
        tower_frame(world, f, draw);
    } else if kind == Kind::Fence && world.resource::<BuildUi>().fence_gate {
        world.resource_mut::<GhostLines>().handles.clear();
        gate_frame(world, f);
    } else if matches!(kind, Kind::Stairs | Kind::Fence | Kind::Ramp | Kind::Arch) {
        world.resource_mut::<GhostLines>().handles.clear();
        line_frame(world, f, kind, draw);
    } else if kind == Kind::Edit {
        edit::frame(world, f, typing);
    } else {
        area_frame(world, f, kind, draw);
    }
    // Delete belongs to the tool here: an opening under the cursor, or the part picked in «Править»
    let del = {
        let u = world.resource::<BuildUi>();
        (kind == Kind::Opening && (u.hover_op.is_some() || u.hover_roof.is_some() || u.hover_hatch)) || (kind == Kind::Edit && u.sel.is_some())
    };
    world.resource_mut::<crate::ui::UiState>().build_delete = del;
    if on_ground && !over_ui && ray.is_some() {
        let mut u = world.resource_mut::<BuildUi>();
        if hit.is_none() {
            // over the sky or past the map's edge: nothing to stand on, so a press does nothing
            u.hint = "наведите на землю · Esc — выйти".into();
            u.readout = None;
        } else if let Some(h) = above {
            u.hint = format!("{} · над землёй {}", u.hint, fmt_len(h));
        }
    }
}

// ------------------------------------------------------------------------------------------ openings

/// Ready openings: (id kept in rh_part, card name, width, height, sill, arch).
pub const OPENINGS: [(&str, &str, f64, f64, f64, bool); 4] = [
    ("door", "Дверь", 56.0, 112.0, 0.0, false),
    ("window", "Окно", 40.0, 48.0, 48.0, false),
    ("arch", "Арка", 64.0, 120.0, 0.0, true),
    ("gate", "Ворота", 128.0, 128.0, 0.0, true),
];

/// Stone over the crown of a free-standing arch.
pub const ARCH_KEY: f64 = 16.0;

/// A free-standing arch: the wall becomes two piers `pier` wide with a round-topped opening between.
fn put_arch(w: &mut Wall, pier: f64) -> Result<(), String> {
    let l = w.len();
    let span = l - 2.0 * pier;
    if span < 32.0 {
        return Err("арка узкая: между опорами меньше 32 единиц — тяните шире".into());
    }
    let h = w.top - w.base - ARCH_KEY;
    if h < 24.0 {
        return Err("арке нужна высота хотя бы 40 единиц".into());
    }
    w.openings = vec![geom::Opening { kind: "arch".into(), at: l / 2.0, w: span, z0: 0.0, h, arch: true, leaf: false, flip: false }];
    Ok(())
}

/// The built wall under the cursor: the nearest wall whose centre plane the ray crosses inside the wall,
/// openings included, as (entity, wall, distance along it from a, height). A wall with all its brushes
/// hidden is passed over, and none is found when another visible brush stands in front of it.
fn wall_under(world: &World, ray: &Ray3d) -> Option<(u64, Wall, f64, f64)> {
    let (o, d) = ray_src(ray);
    let brushes = world.get_resource::<crate::brushes::Brushes>();
    let mut best: Option<(f64, u64, Wall, f64, f64)> = None;
    let mut own: HashMap<u64, Vec<u64>> = HashMap::new();
    for f in &world.resource::<BuiltCache>().parts {
        let Part::Wall(w) = &f.built.part else { continue };
        if brushes.is_some_and(|b| f.solids.iter().all(|s| b.hidden.contains(s))) {
            continue;
        }
        own.insert(f.ent, f.solids.clone());
        let (e, w) = (f.ent, w.clone());
        let n = w.normal();
        let den = d[0] * n[0] + d[1] * n[1];
        if den.abs() < 1e-9 {
            continue;
        }
        let t = ((w.a[0] - o[0]) * n[0] + (w.a[1] - o[1]) * n[1]) / den;
        if t <= 0.0 || best.as_ref().is_some_and(|b| t >= b.0) {
            continue;
        }
        let p = [o[0] + d[0] * t, o[1] + d[1] * t];
        let z = o[2] + d[2] * t;
        let u = dot2(sub2(p, w.a), w.dir());
        if u >= 0.0 && u <= w.len() && z >= w.base && z <= w.top {
            best = Some((t, e, w, u, z));
        }
    }
    let best = best?;
    if let Some((id, t)) = brushes.and_then(|b| b.pick_ray(o, d)) {
        // the near face of the wall along the ray
        let face = best.0 - best.2.t / 2.0 / dot2([d[0], d[1]], best.2.normal()).abs().max(0.05);
        if t < face - 1.0 && !own.get(&best.1).is_some_and(|s| s.contains(&id)) {
            return None;
        }
    }
    Some((best.1, best.2, best.3, best.4))
}

/// A hatch `w` across and `l` along, centred on `at`, square to the slab's longest edge (its corners
/// are bevelled, so the first edge may be a bevel).
fn hatch(s: &parts::Slab, at: V2, w: f64, l: f64) -> Vec<V2> {
    let n = s.poly.len();
    let e = (0..n).map(|i| sub2(s.poly[(i + 1) % n], s.poly[i])).max_by(|a, b| len2(*a).total_cmp(&len2(*b))).map(unit2).unwrap_or([1.0, 0.0]);
    let n = geom::left(e);
    let (hu, hv) = (l / 2.0, w / 2.0);
    [(-hu, -hv), (hu, -hv), (hu, hv), (-hu, hv)].iter().map(|(u, v)| add2(at, add2(mul2(e, *u), mul2(n, *v)))).collect()
}

/// The middle of a hatch: the mean of its corners, which for its rectangle is the centre.
fn hole_mid(h: &[V2]) -> V2 {
    mul2(h.iter().fold([0.0, 0.0], |s, p| add2(s, *p)), 1.0 / h.len().max(1) as f64)
}

/// A hatch must lie inside its slab, clear of its rim, and off the other holes.
fn hole_fits(s: &parts::Slab, h: &[V2]) -> Result<(), String> {
    hole_fits_but(s, h, None)
}

fn hole_fits_but(s: &parts::Slab, h: &[V2], skip: Option<usize>) -> Result<(), String> {
    let a = geom::overlap_area(h, h);
    let inner = geom::inset(&s.poly, 2.0).ok_or("пол слишком мал")?;
    if (geom::overlap_area(&inner, h) - a).abs() > 1.0 {
        return Err("люк выходит за край".into());
    }
    if s.holes.iter().enumerate().any(|(i, o)| Some(i) != skip && geom::overlap_area(o, h) > 0.5) {
        return Err("здесь уже есть проём".into());
    }
    Ok(())
}

/// The built floor, ceiling or plinth under the cursor, with the point where the ray meets its face (its top
/// seen from above, its underside from below). Holes count as the slab, so one can be picked.
fn slab_under(world: &World, ray: &Ray3d) -> Option<(u64, parts::Slab, V2, f64)> {
    let (o, d) = ray_src(ray);
    if d[2].abs() < 1e-9 {
        return None;
    }
    let brushes = world.get_resource::<crate::brushes::Brushes>();
    let mut best: Option<(f64, &Found, &parts::Slab, V2)> = None;
    for f in &world.resource::<BuiltCache>().parts {
        let Part::Slab(s) = &f.built.part else { continue };
        if brushes.is_some_and(|b| f.solids.iter().all(|x| b.hidden.contains(x))) {
            continue;
        }
        let t = ((if d[2] < 0.0 { s.z1 } else { s.z0 }) - o[2]) / d[2];
        if t <= 0.0 || best.as_ref().is_some_and(|b| t >= b.0) {
            continue;
        }
        let p = [o[0] + d[0] * t, o[1] + d[1] * t];
        if room::inside(&s.poly, p) {
            best = Some((t, f, s, p));
        }
    }
    let (t, f, s, p) = best?;
    if let Some((id, tb)) = brushes.and_then(|b| b.pick_ray(o, d)) {
        if tb < t - 1.0 && !f.solids.contains(&id) {
            return None;
        }
    }
    Some((f.ent, s.clone(), p, t))
}

/// The opening of `w` at (u, z), by index.
fn opening_at(w: &Wall, u: f64, z: f64) -> Option<usize> {
    w.openings.iter().position(|o| u >= o.u0() && u <= o.u1() && z >= w.base + o.z0 && z <= w.base + o.z0 + o.h)
}

fn snap_along(u: f64, grid: f64, free: bool) -> f64 {
    let g = (grid / 2.0).max(1.0);
    if free { u.round() } else { (u / g).round() * g }
}

/// An opening slid along its wall by the cursor.
#[derive(Clone, Debug)]
pub struct Slide {
    pub ent: u64,
    pub idx: usize,
    /// Cursor offset from the opening's centre when it was taken.
    pub du: f64,
    pub at: f64,
}

/// Alt held over the wall or room tool, as over «Блок»: the mouse up or down makes the wall taller or lower by
/// grid steps (whole units with Ctrl), its foot stays where it was when Alt went down, and the height stays
/// for the next walls when Alt is let go.
#[derive(Clone, Copy, Debug)]
pub struct AltHold {
    px0: f32,
    base: f32,
    /// The card's height when Alt went down, given back by Esc.
    was: f64,
    /// World units per window point of mouse travel, taken once so a moving camera does not change the feel.
    unit: f32,
    sn: Option<Snap>,
    hit: Option<(V2, f64)>,
}

/// Tallest wall the card takes.
const WALL_MAX: f64 = 2048.0;

/// One frame of the Alt hold; returns the cursor's snap and ground point, pinned while Alt is down.
#[allow(clippy::too_many_arguments)]
fn alt_height(world: &mut World, kind: Kind, ray: Option<(Vec2, Ray3d)>, over_ui: bool, sn: Option<Snap>, hit: Option<(V2, f64)>, free: bool, grid: f64) -> (Option<Snap>, Option<(V2, f64)>) {
    let keys = world.resource::<ButtonInput<KeyCode>>();
    let alt = keys.pressed(KeyCode::AltLeft) || keys.pressed(KeyCode::AltRight);
    let on = matches!(kind, Kind::Wall | Kind::Room) && world.resource::<BuildUi>().copy.is_none() && world.resource::<BuildUi>().grab.is_none();
    let held = world.resource::<BuildUi>().alt_hold;
    let px = ray.map(|r| r.0);
    if !alt {
        world.resource_mut::<BuildUi>().alt_off = false;
    }
    if !on || !alt || px.is_none() || world.resource::<BuildUi>().alt_off {
        if held.is_some() {
            world.resource_mut::<BuildUi>().alt_hold = None;
        }
        world.resource_mut::<GhostLines>().lift = None;
        return (sn, hit);
    }
    let draw = world.resource::<BuildUi>().draw.clone();
    let foot_z = |s: &Snap, hit: Option<(V2, f64)>| draw.as_ref().map(|d| d.base).or(s.level.map(|l| l.0)).or(hit.map(|h| h.1)).unwrap_or(0.0);
    let h = match held {
        Some(h) => h,
        None => {
            let Some(s) = sn.filter(|_| !over_ui) else { return (sn, hit) };
            let now = draw.as_ref().map_or(world.resource::<BuildUi>().height, |d| d.top - d.base);
            let at = Vec3::from_array(to_bevy([s.p[0], s.p[1], foot_z(&s, hit) + now]));
            let unit = crate::ui::lift::unit_at(world, at);
            AltHold { px0: px.unwrap_or_default().y, base: now as f32, was: world.resource::<BuildUi>().height, unit, sn, hit }
        }
    };
    let step = (!free).then_some(grid.max(1.0) as f32);
    let height = (crate::ui::lift::height_for(h.base, h.px0 - px.unwrap_or_default().y, h.unit, step) as f64).min(WALL_MAX);
    {
        let mut u = world.resource_mut::<BuildUi>();
        u.alt_hold = Some(h);
        u.height = height;
        if let Some(d) = u.draw.as_mut() {
            d.top = d.base + height;
            if let Some(p) = d.press_at.as_mut() {
                p.2 = p.1 + height;
            }
        }
    }
    let line = h.sn.map(|s| {
        let z = foot_z(&s, h.hit);
        (Vec3::from_array(to_bevy([s.p[0], s.p[1], z])), Vec3::from_array(to_bevy([s.p[0], s.p[1], z + height])))
    });
    world.resource_mut::<GhostLines>().lift = line;
    (h.sn, h.hit)
}

/// The cursor's words while Alt sets a wall's height, as «Блок» says them for a block.
fn alt_words(u: &mut BuildUi) -> bool {
    if u.alt_hold.is_none() {
        return false;
    }
    u.readout = Some(format!("Высота стены {}", crate::ui::lift::words(u.height as f32)));
    u.hint = "ведите мышь вверх — выше, вниз — ниже · низ стоит на месте · с Ctrl — без шага · отпустите Alt — высота останется · Esc — как было".into();
    true
}

/// «Проём» card cells after the wall openings: three kinds in a roof, then a hatch with a ladder.
pub const OP_ROOF: usize = OPENINGS.len();
pub const OP_LADDER: usize = OP_ROOF + roofhole::KINDS.len();

/// Size of a new opening in a roof: what was asked, else the card's for its kind.
fn roof_hole_size(kind: &str, w: Option<f64>, l: Option<f64>, u: &BuildUi) -> (f64, f64) {
    let (dw, dl) = match kind {
        "dormer" => {
            let d = roofhole::DORMERS[u.dormer.min(roofhole::DORMERS.len() - 1)];
            (d.1, d.2)
        }
        _ if (OP_ROOF..OP_LADDER).contains(&u.op_kind) && roofhole::KINDS[u.op_kind - OP_ROOF].0 == kind => (u.op_w, u.op_h),
        "hatch" => (40.0, 40.0),
        _ => (40.0, 48.0),
    };
    (w.unwrap_or(dw), l.unwrap_or(dl))
}

/// The built roof under the cursor and where the ray meets the top of its slopes; none when another
/// brush stands nearer.
fn roof_under(world: &World, ray: &Ray3d) -> Option<(u64, roof::Roof, V2)> {
    let (o, d) = ray_src(ray);
    let brushes = world.get_resource::<crate::brushes::Brushes>();
    let mut best: Option<(f64, &Found, &roof::Roof, V2)> = None;
    for f in &world.resource::<BuiltCache>().parts {
        let Part::Roof(r) = &f.built.part else { continue };
        if brushes.is_some_and(|b| f.solids.iter().all(|x| b.hidden.contains(x))) {
            continue;
        }
        if let Some((t, p)) = roof::top_hit(r, o, d) {
            if best.as_ref().is_none_or(|b| t < b.0) {
                best = Some((t, f, r, p));
            }
        }
    }
    let (t, f, r, p) = best?;
    if let Some((id, tb)) = brushes.and_then(|b| b.pick_ray(o, d)) {
        if tb < t - 1.0 && !f.solids.contains(&id) {
            return None;
        }
    }
    Some((f.ent, r.clone(), p))
}

/// «Проём» with a roof kind picked: a click on a slope puts it there; an opening already in the roof is
/// dragged along the roof, and Delete fills it in.
/// The red outline of a refused opening: its own place on the slope when it would go there alone, or a cross
/// where the cursor meets the roof.
fn refused_hole(rf: &roof::Roof, req: &HouseReq, p: V2, ray: Option<Ray3d>) -> Vec<(Vec3, Vec3)> {
    let lift = 0.8;
    let at = req.at.unwrap_or(p);
    let h = match req.idx.and_then(|i| rf.holes.get(i)) {
        Some(h) => h.clone(),
        None => roof::RoofHole { kind: req.kind.clone().unwrap_or_else(|| "window".into()), fx: 0.0, fy: 0.0, w: req.w.unwrap_or(32.0), l: req.h.unwrap_or(32.0) },
    };
    let mut alone = roof::Roof { holes: vec![h], ..rf.clone() };
    alone.put_hole(0, at);
    let v = |q: V2, z: f64| Vec3::from_array(to_bevy([q[0], q[1], z]));
    if let Some(Some(pl)) = roof::layout(&alone).first() {
        let n = pl.foot.len();
        return (0..n).map(|k| (v(pl.foot[k], pl.top.at(pl.foot[k]) + lift), v(pl.foot[(k + 1) % n], pl.top.at(pl.foot[(k + 1) % n]) + lift))).collect();
    }
    let Some(ray) = ray else { return Vec::new() };
    let (o, d) = ray_src(&ray);
    let Some((t, _)) = roof::top_hit(rf, o, d) else { return Vec::new() };
    let c = [o[0] + d[0] * t, o[1] + d[1] * t, o[2] + d[2] * t + lift];
    let s = 12.0;
    vec![(v([c[0] - s, c[1] - s], c[2]), v([c[0] + s, c[1] + s], c[2])), (v([c[0] - s, c[1] + s], c[2]), v([c[0] + s, c[1] - s], c[2]))]
}

fn roof_hole_frame(world: &mut World, f: &Frame) {
    let keys = world.resource::<ButtonInput<KeyCode>>().clone();
    let hit = f.ray.filter(|_| !f.over_ui).and_then(|(_, r)| roof_under(world, &r));
    if hit.is_none() && world.resource::<BuildUi>().roof_slide.is_none() {
        let k = world.resource::<BuildUi>().op_kind;
        let code = roofhole::KINDS[(k - OP_ROOF).min(roofhole::KINDS.len() - 1)].0;
        if plain::frame(world, f, plain::Want::Roof(code)) {
            return;
        }
    }
    let (kind, ow, oh) = {
        let u = world.resource::<BuildUi>();
        let k = roofhole::KINDS[(u.op_kind - OP_ROOF).min(roofhole::KINDS.len() - 1)];
        let (w, h) = roof_hole_size(k.0, None, None, u);
        ((k.0.to_string(), k.1.to_string()), w, h)
    };
    let slide = world.resource::<BuildUi>().roof_slide;
    let snap = |p: V2| [snap_along(p[0], f.grid, f.free), snap_along(p[1], f.grid, f.free)];
    let mut hover = None;
    let req = match (slide, &hit) {
        (Some((e, i, off)), Some((he, r, p))) if *he == e => {
            let at = snap(sub2(*p, off));
            let now = r.holes.get(i).map(|h| r.hole_at(h));
            now.is_some_and(|q| len2(sub2(q, at)) >= 0.5).then(|| HouseReq { op: "move_roof_hole".into(), ent: Some(e), idx: Some(i), at: Some(at), ..Default::default() })
        }
        (Some(_), _) => None,
        (None, Some((e, r, p))) => {
            let places = roof::layout(r);
            match places.iter().position(|pl| pl.as_ref().is_some_and(|pl| room::inside(&pl.foot, *p))) {
                Some(i) => {
                    hover = Some((*e, i));
                    None
                }
                None => Some(HouseReq { op: "roof_hole".into(), ent: Some(*e), at: Some(snap(*p)), kind: Some(kind.0.clone()), w: Some(ow), h: Some(oh), ..Default::default() }),
            }
        }
        (None, None) => None,
    };
    let key = format!("roofhole|{req:?}|{hover:?}|{}", world.resource::<BuiltCache>().rev);
    if key != world.resource::<BuildUi>().ghost_key {
        world.resource_mut::<BuildUi>().ghost_key = key;
        let mut error = None;
        match &req {
            Some(r) => match op_plan(world, r) {
                Ok(p) => show_ghost_lines(world, &p),
                Err(e) => {
                    clear_ghost(world);
                    error = Some(e);
                    if let Some((_, rf, p)) = &hit {
                        let bad = refused_hole(rf, r, *p, f.ray.map(|(_, ray)| ray));
                        world.resource_mut::<GhostLines>().bad = bad;
                    }
                }
            },
            None => {
                clear_ghost(world);
                if let (Some((_, i)), Some((_, r, _))) = (hover, &hit) {
                    if let Some(Some(pl)) = roof::layout(r).get(i) {
                        let lift = 0.8;
                        let line = |a: V2, b: V2| (Vec3::from_array(to_bevy([a[0], a[1], pl.top.at(a) + lift])), Vec3::from_array(to_bevy([b[0], b[1], pl.top.at(b) + lift])));
                        let n = pl.foot.len();
                        world.resource_mut::<GhostLines>().lines = (0..n).map(|k| line(pl.foot[k], pl.foot[(k + 1) % n])).collect();
                    }
                }
            }
        }
        world.resource_mut::<BuildUi>().error = error;
    }
    {
        let mut u = world.resource_mut::<BuildUi>();
        u.hover_op = None;
        u.hover_roof = hover;
        u.readout = req.as_ref().filter(|r| r.op == "roof_hole").map(|_| match kind.0.as_str() {
            "dormer" => format!("{} {} × {}", kind.1.to_lowercase(), fmt_len(ow), fmt_len(oh)),
            _ => format!("{} {} × {} по скату", kind.1.to_lowercase(), fmt_len(ow), fmt_len(oh)),
        });
        u.hint = if slide.is_some() {
            "отпустите — проём встанет здесь · {mouse:right} — отмена".into()
        } else if hover.is_some() {
            "{mouse:drag} по проёму — сдвинуть его по крыше · Delete — заделать".into()
        } else if hit.is_some() {
            format!("{{mouse:left}} по скату — {} здесь · Ctrl — без привязки", kind.1.to_lowercase())
        } else {
            "наведите на скат крыши или наклонную грань блока · Esc — выйти".into()
        };
    }
    if keys.just_pressed(KeyCode::Delete) && slide.is_none() {
        if let Some((e, i)) = hover {
            world.resource_mut::<Actions>().push(Action::House(HouseReq { op: "remove_roof_hole".into(), ent: Some(e), idx: Some(i), ..Default::default() }));
        }
    }
    if f.left_down {
        if let (Some((e, i)), Some((_, r, p))) = (hover, &hit) {
            let at = r.hole_at(&r.holes[i]);
            world.resource_mut::<BuildUi>().roof_slide = Some((e, i, sub2(*p, at)));
            return;
        }
        let ok = world.resource::<BuildUi>().error.is_none();
        world.resource_mut::<BuildUi>().place = req.clone().filter(|r| r.op == "roof_hole" && ok);
    }
    if f.left_up {
        let blocked = world.resource::<BuildUi>().error.is_some();
        if world.resource_mut::<BuildUi>().roof_slide.take().is_some() {
            if let Some(r) = req.filter(|r| r.op == "move_roof_hole" && !blocked) {
                world.resource_mut::<Actions>().push(Action::House(r));
            }
            return;
        }
        if let Some(r) = world.resource_mut::<BuildUi>().place.take() {
            world.resource_mut::<Actions>().push(Action::House(r));
        }
    }
}

fn opening_frame(world: &mut World, f: Frame) {
    world.resource_mut::<BuildUi>().hover_hatch = false;
    world.resource_mut::<GhostLines>().handles.clear();
    world.resource_mut::<GhostLines>().marker = None;
    world.resource_mut::<GhostLines>().drop = None;
    let k = world.resource::<BuildUi>().op_kind;
    if (OP_ROOF..OP_LADDER).contains(&k) {
        roof_hole_frame(world, &f);
        return;
    }
    if k == OP_LADDER {
        ladder_hatch_frame(world, &f);
        return;
    }
    let keys = world.resource::<ButtonInput<KeyCode>>().clone();
    let hit = match (f.ray, f.over_ui) {
        (Some((_, r)), false) => wall_under(world, &r),
        _ => None,
    };
    let slide = world.resource::<BuildUi>().slide.clone();
    // a floor or ceiling nearer than any wall: a hatch (also when looking through a hole at a wall)
    let slab_first = slide.is_none()
        && match (f.ray.filter(|_| !f.over_ui).and_then(|(_, r)| slab_under(world, &r).map(|x| (x.3, ray_src(&r)))), &hit) {
            (Some((ts, (o, d))), Some((_, w, u, z))) => {
                let q = add2(w.a, mul2(w.dir(), *u));
                let tw = ((q[0] - o[0]) * d[0] + (q[1] - o[1]) * d[1] + (z - o[2]) * d[2]) / (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]);
                ts < tw
            }
            (Some(_), None) => true,
            _ => false,
        };
    if slab_first && hatch_frame(world, &f) {
        return;
    }
    // over a block that is no part of «Строить», or a hole in one being slid: the hole goes through the block
    if (world.resource::<BuildUi>().plain.slide.is_some() || (slide.is_none() && hit.is_none())) && plain::frame(world, &f, plain::Want::Wall) {
        return;
    }
    let (ow, oh, oz, oarch, oleaf, okind) = {
        let u = world.resource::<BuildUi>();
        let p = OPENINGS[u.op_kind.min(OPENINGS.len() - 1)];
        (u.op_w, u.op_h, u.op_z0, u.op_arch, u.op_leaf, (p.0.to_string(), p.1.to_string()))
    };
    // what a release or click would do
    let mut hover: Option<(u64, usize)> = None;
    let req: Option<HouseReq> = match (&slide, &hit) {
        (Some(s), Some((e, w, u, _))) if *e == s.ent => {
            let at = snap_along(u - s.du, f.grid, f.free).clamp(0.0, w.len());
            let mut s2 = s.clone();
            s2.at = at;
            world.resource_mut::<BuildUi>().slide = Some(s2);
            let moved = w.openings.get(s.idx).is_some_and(|o| (o.at - at).abs() >= 0.5);
            moved.then(|| HouseReq { op: "move_opening".into(), ent: Some(s.ent), idx: Some(s.idx), u: Some(at), ..Default::default() })
        }
        (Some(_), _) => None,
        (None, Some((e, w, u, z))) => match opening_at(w, *u, *z) {
            Some(i) => {
                hover = Some((*e, i));
                None
            }
            None => {
                let lim = w.t + geom::MIN_PIECE + ow / 2.0;
                let at = snap_along(*u, f.grid, f.free);
                let at = if w.len() > 2.0 * lim { at.clamp(lim, w.len() - lim) } else { w.len() / 2.0 };
                Some(HouseReq { op: "opening".into(), ent: Some(*e), u: Some(at), kind: Some(okind.0.clone()), w: Some(ow), h: Some(oh), z0: Some(oz), arch: Some(oarch), leaf: Some(oleaf), ..Default::default() })
            }
        },
        (None, None) => None,
    };
    let key = format!("open|{req:?}|{hover:?}|{}", world.resource::<BuiltCache>().rev);
    if key != world.resource::<BuildUi>().ghost_key {
        world.resource_mut::<BuildUi>().ghost_key = key;
        let mut error = None;
        match &req {
            Some(r) => match op_plan(world, r) {
                Ok(p) => show_ghost_lines(world, &p),
                Err(e) => {
                    clear_ghost(world);
                    error = Some(e);
                }
            },
            None => {
                clear_ghost(world);
                // the hovered opening outlined
                if let Some((e, i)) = hover {
                    if let Some((_, w)) = walls_of(&world.resource::<BuiltCache>().parts).into_iter().find(|x| x.0 == e) {
                        world.resource_mut::<GhostLines>().lines = opening_outline(&w, i);
                    }
                }
            }
        }
        world.resource_mut::<BuildUi>().error = error;
    }
    {
        let mut u = world.resource_mut::<BuildUi>();
        u.readout = match (&req, &hit) {
            (Some(r), Some((_, w, _, _))) => r.u.map(|at| {
                let o_w = if r.op == "move_opening" { w.openings.get(r.idx.unwrap_or(0)).map(|o| o.w).unwrap_or(ow) } else { ow };
                let left = at - o_w / 2.0;
                let right = w.len() - at - o_w / 2.0;
                format!("слева {} · справа {}", fmt_len(left.max(0.0)), fmt_len(right.max(0.0)))
            }),
            _ => None,
        };
        u.hover_op = hover;
        u.hint = if slide.is_some() {
            "отпустите — поставить проём здесь · {mouse:right} — отмена".into()
        } else if hover.is_some() {
            "{mouse:drag} — сдвинуть проём вдоль стены · Delete — заделать".into()
        } else if hit.is_some() {
            format!("{{mouse:left}} — {} здесь · Ctrl — без привязки", okind.1.to_lowercase())
        } else {
            "наведите на стену или блок · Esc — выйти".into()
        };
    }
    if keys.just_pressed(KeyCode::Delete) && slide.is_none() {
        if let Some((e, i)) = hover {
            world.resource_mut::<Actions>().push(Action::House(HouseReq { op: "remove_opening".into(), ent: Some(e), idx: Some(i), ..Default::default() }));
        }
    }
    if f.left_down {
        if let (Some((e, i)), Some((_, w, u, _))) = (hover, &hit) {
            let at = w.openings[i].at;
            world.resource_mut::<BuildUi>().slide = Some(Slide { ent: e, idx: i, du: u - at, at });
            return;
        }
        world.resource_mut::<BuildUi>().place = req.clone().filter(|r| r.op == "opening");
    }
    if f.left_up {
        let blocked = world.resource::<BuildUi>().error.is_some();
        if world.resource_mut::<BuildUi>().slide.take().is_some() {
            if let Some(r) = req.filter(|r| r.op == "move_opening" && !blocked) {
                world.resource_mut::<Actions>().push(Action::House(r));
            }
            return;
        }
        let placed = world.resource_mut::<BuildUi>().place.take();
        if let (Some(r), false) = (placed, blocked) {
            world.resource_mut::<Actions>().push(Action::House(r));
        }
    }
}

/// «Проём» over a floor or ceiling: a hatch of the card's width (across) and height (along) where the
/// cursor is; over a hole already there, Delete fills it in. False when no slab is under the cursor.
fn hatch_frame(world: &mut World, f: &Frame) -> bool {
    let Some((_, ray)) = f.ray.filter(|_| !f.over_ui) else { return false };
    let Some((e, s, p, _)) = slab_under(world, &ray) else { return false };
    let (ow, oh) = {
        let u = world.resource::<BuildUi>();
        (u.op_w, u.op_h)
    };
    let hole = s.holes.iter().position(|h| room::inside(h, p));
    let at = [snap_along(p[0], f.grid, f.free), snap_along(p[1], f.grid, f.free)];
    let req = hole.is_none().then(|| HouseReq { op: "hole".into(), ent: Some(e), at: Some(at), w: Some(ow), h: Some(oh), ..Default::default() });
    let key = format!("hatch|{req:?}|{hole:?}|{e}|{}", world.resource::<BuiltCache>().rev);
    if key != world.resource::<BuildUi>().ghost_key {
        world.resource_mut::<BuildUi>().ghost_key = key;
        let mut error = None;
        match &req {
            Some(r) => match op_plan(world, r) {
                Ok(pl) => show_ghost_lines(world, &pl),
                Err(err) => {
                    clear_ghost(world);
                    error = Some(err);
                }
            },
            None => {
                clear_ghost(world);
                if let Some(h) = hole.and_then(|i| s.holes.get(i)) {
                    let mut lines = Vec::new();
                    for z in [s.z0 - 0.6, s.z1 + 0.6] {
                        for k in 0..h.len() {
                            let (a, b) = (h[k], h[(k + 1) % h.len()]);
                            lines.push((Vec3::from_array(to_bevy([a[0], a[1], z])), Vec3::from_array(to_bevy([b[0], b[1], z]))));
                        }
                    }
                    world.resource_mut::<GhostLines>().lines = lines;
                }
            }
        }
        world.resource_mut::<BuildUi>().error = error;
    }
    {
        let mut u = world.resource_mut::<BuildUi>();
        u.hover_op = None;
        u.hover_hatch = hole.is_some();
        u.readout = req.as_ref().map(|_| format!("люк {} × {}", fmt_len(ow), fmt_len(oh)));
        u.hint = if hole.is_some() { "Delete — заделать люк".into() } else { "{mouse:left} — люк здесь: «Ширина» поперёк, «Высота» вдоль · Esc — выйти".into() };
    }
    let keys = world.resource::<ButtonInput<KeyCode>>().clone();
    if keys.just_pressed(KeyCode::Delete) {
        if let Some(i) = hole {
            world.resource_mut::<Actions>().push(Action::House(HouseReq { op: "remove_hole".into(), ent: Some(e), idx: Some(i), ..Default::default() }));
        }
    }
    if f.left_down {
        let ok = world.resource::<BuildUi>().error.is_none();
        world.resource_mut::<BuildUi>().place = req.filter(|_| ok);
    }
    if f.left_up {
        if let Some(r) = world.resource_mut::<BuildUi>().place.take() {
            world.resource_mut::<Actions>().push(Action::House(r));
        }
    }
    true
}

/// «Люк с лестницей»: aimed at a ceiling from below, or at a floor under one, a click cuts the hatch and
/// stands the ladder up to it; over a hatch already there, Delete fills it in and takes the ladder away.
fn ladder_hatch_frame(world: &mut World, f: &Frame) {
    let hit = f.ray.filter(|_| !f.over_ui).and_then(|(_, r)| slab_under(world, &r));
    // a floor: the ceiling right over the point
    let target = hit.and_then(|(e, s, p, _)| {
        if s.kind == "ceiling" {
            return Some((e, s, p));
        }
        world
            .resource::<BuiltCache>()
            .parts
            .iter()
            .filter_map(|f| match &f.built.part {
                Part::Slab(c) if c.kind == "ceiling" && c.z0 > s.z1 + 1.0 && room::inside(&c.poly, p) => Some((f.ent, c.clone(), p)),
                _ => None,
            })
            .min_by(|a, b| a.1.z0.total_cmp(&b.1.z0))
    });
    let (ow, oh) = {
        let u = world.resource::<BuildUi>();
        (u.op_w, u.op_h)
    };
    let slide = world.resource::<BuildUi>().hatch_slide;
    let hole = target.as_ref().and_then(|(_, s, p)| s.holes.iter().position(|h| room::inside(h, *p))).filter(|_| slide.is_none());
    let snap = |p: V2| [snap_along(p[0], f.grid, f.free), snap_along(p[1], f.grid, f.free)];
    let req = match (slide, &target, hole) {
        (Some((e, i, off)), Some((te, s, p)), _) if *te == e => {
            let at = snap(sub2(*p, off));
            let now = s.holes.get(i).map(|h| hole_mid(h));
            now.is_some_and(|q| len2(sub2(q, at)) >= 0.5).then(|| HouseReq { op: "move_hole".into(), ent: Some(e), idx: Some(i), at: Some(at), ..Default::default() })
        }
        (Some(_), _, _) => None,
        (None, Some((e, _, p)), None) => Some(HouseReq { op: "ladder_hatch".into(), ent: Some(*e), at: Some(snap(*p)), w: Some(ow), h: Some(oh), ..Default::default() }),
        _ => None,
    };
    let key = format!("ladderhatch|{req:?}|{hole:?}|{:?}|{}", target.as_ref().map(|t| t.0), world.resource::<BuiltCache>().rev);
    if key != world.resource::<BuildUi>().ghost_key {
        world.resource_mut::<BuildUi>().ghost_key = key;
        let mut error = None;
        match &req {
            Some(r) => match op_plan(world, r) {
                Ok(pl) => show_ghost_lines(world, &pl),
                Err(err) => {
                    clear_ghost(world);
                    error = Some(err);
                }
            },
            None => {
                clear_ghost(world);
                if let (Some((_, s, _)), Some(i)) = (&target, hole) {
                    let h = &s.holes[i];
                    let mut lines = Vec::new();
                    for z in [s.z0 - 0.6, s.z1 + 0.6] {
                        for k in 0..h.len() {
                            let (a, b) = (h[k], h[(k + 1) % h.len()]);
                            lines.push((Vec3::from_array(to_bevy([a[0], a[1], z])), Vec3::from_array(to_bevy([b[0], b[1], z]))));
                        }
                    }
                    world.resource_mut::<GhostLines>().lines = lines;
                }
            }
        }
        world.resource_mut::<BuildUi>().error = error;
    }
    {
        let mut u = world.resource_mut::<BuildUi>();
        u.hover_op = None;
        u.hover_hatch = hole.is_some();
        u.readout = req.as_ref().filter(|r| r.op == "ladder_hatch").map(|_| format!("люк {} × {}, лестница у дальнего края", fmt_len(ow), fmt_len(oh)));
        u.hint = if slide.is_some() {
            "отпустите — люк встанет здесь, лестница с ним · {mouse:right} — отмена".into()
        } else if hole.is_some() {
            "{mouse:drag} по люку — сдвинуть люк · Delete — заделать люк и убрать лестницу".into()
        } else if target.is_some() {
            "{mouse:left} по потолку — люк и лестница к нему от пола · Ctrl — без привязки".into()
        } else {
            "наведите мышь на потолок снизу или на пол под потолком · Esc — выйти".into()
        };
    }
    let keys = world.resource::<ButtonInput<KeyCode>>().clone();
    if keys.just_pressed(KeyCode::Delete) && slide.is_none() {
        if let (Some((e, _, _)), Some(i)) = (&target, hole) {
            world.resource_mut::<Actions>().push(Action::House(HouseReq { op: "remove_hole".into(), ent: Some(*e), idx: Some(i), ..Default::default() }));
        }
    }
    if f.left_down {
        if let (Some((e, s, p)), Some(i)) = (&target, hole) {
            let off = sub2(*p, hole_mid(&s.holes[i]));
            world.resource_mut::<BuildUi>().hatch_slide = Some((*e, i, off));
            return;
        }
        let ok = world.resource::<BuildUi>().error.is_none();
        world.resource_mut::<BuildUi>().place = req.clone().filter(|r| ok && r.op == "ladder_hatch");
    }
    if f.left_up {
        let blocked = world.resource::<BuildUi>().error.is_some();
        if world.resource_mut::<BuildUi>().hatch_slide.take().is_some() {
            if let Some(r) = req.filter(|r| r.op == "move_hole" && !blocked) {
                world.resource_mut::<Actions>().push(Action::House(r));
            }
            return;
        }
        if let Some(r) = world.resource_mut::<BuildUi>().place.take() {
            world.resource_mut::<Actions>().push(Action::House(r));
        }
    }
}

/// Edges of an opening on both faces of its wall.
fn opening_outline(w: &Wall, i: usize) -> Vec<(Vec3, Vec3)> {
    let Some(o) = w.openings.get(i) else { return vec![] };
    let d = w.dir();
    let n = w.normal();
    let mut out = Vec::new();
    for s in [-0.5, 0.5] {
        let off = mul2(n, s * w.t + s * 0.6);
        let p = |u: f64, z: f64| {
            let q = add2(add2(w.a, mul2(d, u)), off);
            Vec3::from_array(to_bevy([q[0], q[1], z]))
        };
        let (z0, z1) = (w.base + o.z0, w.base + o.z0 + o.h);
        let c = [p(o.u0(), z0), p(o.u1(), z0), p(o.u1(), z1), p(o.u0(), z1)];
        for k in 0..4 {
            out.push((c[k], c[(k + 1) % 4]));
        }
    }
    out
}

/// Ghost of a plan as outlines of the parts it writes (not of the neighbours redrawn for joints): the
/// wall it changes is still drawn, so a mesh over it would flicker.
fn show_ghost_lines(world: &mut World, p: &Plan) {
    clear_ghost(world);
    let mut lines = Vec::new();
    let mut n = 0u64;
    for (_, pieces) in &p.add[..p.add.len() - p.neighbours] {
        for s in pieces {
            let (_, t) = geom::solid_text(s, "
", &mut || {
                n += 1;
                n
            });
            if let Some(solid) = crate::brushedit::parse(&t) {
                for f in crate::brush::solid_faces(&solid).0 {
                    for i in 0..f.verts.len() {
                        lines.push((Vec3::from_array(to_bevy(f.verts[i])), Vec3::from_array(to_bevy(f.verts[(i + 1) % f.verts.len()]))));
                    }
                }
            }
        }
    }
    world.resource_mut::<GhostLines>().lines = lines;
}

/// The roof tool: the room under the cursor gets the card's roof on a click; R turns the ridge.
/// The card's materials for a new map: from the game's own archives (hl2_misc, garrysmod), which every
/// install has.
fn default_materials(u: &mut BuildUi) {
    let m = ["STONE/STONEWALL006A", "PLASTER/PLASTERWALL003A", "WOOD/WOODBEAM001A", "WOOD/WOODFLOOR005A", "WOOD/MILBEAMS001", "WOOD/WOODWALL003A", "WOOD/MILBEAMS001", "CONCRETE/CONCRETEWALL001A", "CONCRETE/CONCRETEFLOOR001A"];
    let [out, inn, edge, fm, cm, mr, mu, stone, stone_top] = m.map(String::from);
    u.mats = Mats { out, inn, edge };
    (u.fm, u.cm, u.mr, u.mu, u.stone, u.stone_top) = (fm, cm, mr, mu, stone, stone_top);
}

/// The blocks the outline of a hand-built room may lean on, as the person narrowed them: a selection of two
/// or more blocks, and the blocks Shift+click took in or left out.
fn felt_want(world: &World) -> handbuilt::Want {
    let u = world.resource::<BuildUi>();
    let sel: Vec<u64> = world.get_resource::<crate::brushes::BrushSel>().map(|s| s.ids.iter().copied().collect()).unwrap_or_default();
    handbuilt::Want { only: if sel.len() >= 2 { sel } else { Vec::new() }, add: u.felt_add.clone(), skip: u.felt_skip.clone() }
}

/// The first block the pointer's ray hits (the ground where it hits none), and which way it looks.
fn hand_hit(world: &World, f: &Frame) -> Option<([f64; 3], V2)> {
    let (_, ray) = f.ray.filter(|_| !f.over_ui)?;
    let (o, d) = ray_src(&ray);
    let n = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(1e-9);
    let b = world.get_resource::<crate::brushes::Brushes>()?;
    match b.ray(o, d, &HashSet::new(), false) {
        Some((_, t)) => Some(([o[0] + d[0] / n * t, o[1] + d[1] / n * t, o[2] + d[2] / n * t], [d[0], d[1]])),
        None => Some(([f.raw?[0], f.raw?[1], f.ground_z?], [d[0], d[1]])),
    }
}

/// The room among walls put up by hand the pointer is in; looked for again only when the pointer leaves it,
/// the map changes or the person narrows the blocks. With Shift held the pointer goes to a wall to pick it:
/// the room stays the one it was aimed at.
fn hand_room(world: &mut World, f: &Frame, hold: bool) -> Option<Result<(handbuilt::Outline, V2), String>> {
    let held = world.resource::<BuildUi>().hand_cache.as_ref().filter(|_| hold).map(|c| c.hit);
    let (hit, toward) = match held {
        Some(h) => h,
        None => hand_hit(world, f)?,
    };
    let want = felt_want(world);
    let key = format!("{want:?}|{}|{}", world.resource::<Editor>().revision, (hit[2] / 16.0).round());
    let p = [hit[0], hit[1]];
    if let Some(c) = &world.resource::<BuildUi>().hand_cache {
        let same = c.key == key
            && match &c.found {
                Ok((o, _)) => held.is_some() || room::inside(&o.outer, p),
                Err(_) => len2(sub2(c.at, p)) < 24.0,
            };
        if same {
            return Some(c.found.clone());
        }
    }
    // The search rasters the walls round the point several times over: it waits for the pointer to rest and
    // then leaves the frames alone for a few times as long as it took.
    static PACE: std::sync::Mutex<Option<(V2, std::time::Instant, std::time::Instant)>> = std::sync::Mutex::new(None);
    let now = std::time::Instant::now();
    let go = {
        let mut pace = PACE.lock().unwrap_or_else(|e| e.into_inner());
        let (at, since, free) = pace.get_or_insert((p, now, now));
        if len2(sub2(*at, p)) > 4.0 {
            *at = p;
            *since = now;
        }
        now.duration_since(*since).as_secs_f64() >= 0.12 && now >= *free
    };
    if !go {
        let stale = world.resource::<BuildUi>().hand_cache.as_ref().filter(|c| c.key == key).map(|c| c.found.clone());
        return Some(stale.unwrap_or_else(|| Err(handbuilt::NONE.to_string())));
    }
    let blocks = handbuilt::blocks_near(world, p, 3200.0);
    let found = handbuilt::around(&blocks, p, hit[2], Some(toward), &want);
    let took = now.elapsed();
    if let Some(pace) = PACE.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        pace.2 = std::time::Instant::now() + took * 4;
    }
    world.resource_mut::<BuildUi>().hand_cache = Some(HandCache { key, at: p, hit: (hit, toward), found: found.clone() });
    Some(found)
}

/// A request at the hand-built room last aimed at carries the height it was found at and the blocks asked for.
fn hand_req(world: &World, mut r: HouseReq) -> HouseReq {
    if let Some((_, z)) = world.resource::<BuildUi>().hand_at.filter(|h| r.at == Some(h.0)) {
        let w = felt_want(world);
        r.z = Some(z);
        r.blocks = (!w.only.is_empty()).then_some(w.only);
        r.add = (!w.add.is_empty()).then_some(w.add);
        r.skip = (!w.skip.is_empty()).then_some(w.skip);
    }
    r
}

/// Shift+click on a block: one in the outline is left out of it, any other is taken in; again, as it was.
fn felt_toggle(world: &mut World, f: &Frame) {
    let Some((_, ray)) = f.ray.filter(|_| !f.over_ui) else { return };
    let (o, d) = ray_src(&ray);
    let Some((id, _)) = world.get_resource::<crate::brushes::Brushes>().and_then(|b| b.pick_any(o, d)) else { return };
    let mut u = world.resource_mut::<BuildUi>();
    let taken = u.felt_shown.clone();
    if let Some(i) = u.felt_skip.iter().position(|x| *x == id) {
        u.felt_skip.remove(i);
    } else if let Some(i) = u.felt_add.iter().position(|x| *x == id) {
        u.felt_add.remove(i);
    } else if taken.contains(&id) {
        u.felt_skip.push(id);
    } else {
        u.felt_add.push(id);
    }
    u.ghost_key.clear();
}

/// The hand-built room as a key for the ghost: it is drawn again only when the outline changes.
fn hand_key(h: &Option<Result<(handbuilt::Outline, V2), String>>) -> String {
    match h {
        Some(Ok((o, _))) => format!("hand {:?} {:?}", o.inner.iter().map(|p| [p[0].round() as i64, p[1].round() as i64]).collect::<Vec<_>>(), o.taken),
        Some(Err(e)) => format!("hand! {e}"),
        None => String::new(),
    }
}

const SHIFT_HINT: &str = "Shift+{mouse:left} по блоку — взять его в стены или убрать";

/// Where the roof tool points: the first room the ray enters below the top of its walls. The ground
/// point (`Frame::raw`) looks through built walls and would find the room behind the one under the
/// cursor; roofs are passed through, so one can aim over a roofed room at the next.
fn roof_point(world: &World, f: &Frame) -> Option<V2> {
    let (_, ray) = f.ray.filter(|_| !f.over_ui)?;
    let (o, d) = ray_src(&ray);
    let cache = world.resource::<BuiltCache>();
    let walls: Vec<Wall> = walls_of(&cache.parts).into_iter().map(|x| x.1).collect();
    if walls.is_empty() {
        return None;
    }
    let zlo = walls.iter().map(|w| w.bottom).fold(f64::MAX, f64::min);
    let zhi = walls.iter().map(|w| w.top).fold(f64::MIN, f64::max);
    let dl = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    let end = f.raw.map_or(20000.0, |p| len2(sub2(p, [o[0], o[1]])) / (d[0].hypot(d[1]) / dl).max(1e-6) + 64.0);
    let mut s = 0.0;
    while s < end.min(20000.0) {
        let q = [o[0] + d[0] / dl * s, o[1] + d[1] / dl * s, o[2] + d[2] / dl * s];
        s += 4.0;
        if q[2] < zlo || q[2] > zhi + 1.0 {
            continue;
        }
        let Some((_, ws)) = room::loops_at(&walls, [q[0], q[1]]).into_iter().next() else { continue };
        let zb = ws.iter().map(|i| walls[*i].top).fold(f64::MAX, f64::min);
        if q[2] > zb + 1.0 {
            continue;
        }
        return Some([q[0], q[1]]);
    }
    None
}

fn roof_frame(world: &mut World, f: Frame, typing: bool) {
    world.resource_mut::<GhostLines>().handles.clear();
    let keys = world.resource::<ButtonInput<KeyCode>>().clone();
    if !typing && keys.just_pressed(KeyCode::KeyR) && !keys.pressed(KeyCode::ControlLeft) {
        let mut u = world.resource_mut::<BuildUi>();
        u.roof_turn = (u.roof_turn + 1) % 4;
    }
    let shift = keys.pressed(KeyCode::ShiftLeft) || keys.pressed(KeyCode::ShiftRight);
    if shift && f.left_down {
        return;
    }
    if shift && f.left_up {
        felt_toggle(world, &f);
        return;
    }
    // walls of the house tool first; any other blocks round the pointer when it is in no such room
    let built_at = roof_point(world, &f);
    let hand = if built_at.is_none() { hand_room(world, &f, shift) } else { None };
    let hand_ok = hand.as_ref().and_then(|h| h.as_ref().ok()).map(|(o, q)| (*q, o.level));
    world.resource_mut::<BuildUi>().hand_at = hand_ok;
    let hand_err = hand.as_ref().and_then(|h| h.as_ref().err()).filter(|e| e.as_str() != handbuilt::NONE).cloned();
    let at = match &hand {
        Some(Err(_)) => None,
        _ => built_at.or(hand_ok.map(|h| h.0)).or(f.raw),
    };
    let req = at.map(|p| hand_req(world, HouseReq { op: "roof".into(), at: Some(p), ..Default::default() }));
    let walls: Vec<Wall> = walls_of(&world.resource::<BuiltCache>().parts).into_iter().map(|x| x.1).collect();
    let room_key = (at.map(|p| room::loops_at(&walls, p).first().map(|l| l.0.clone())), hand_key(&hand));
    // a single-pitch roof also depends on the side the cursor is nearest
    let side_key = at.map(|p| (p[0] / 64.0).round() as i64 * 1000 + (p[1] / 64.0).round() as i64);
    let key = {
        let u = world.resource::<BuildUi>();
        format!("roof|{room_key:?}|{}|{}|{}|{}|{}|{}|{}|{:?}|{}|{}", u.roof_shape, u.pitch, u.over, u.gables, u.roof_turn * 8 + u.attic, u.mr, u.mu, u.mats, if u.roof_shape == 2 { side_key.unwrap_or(0) } else { 0 }, world.resource::<BuiltCache>().rev)
    };
    let mut ok = world.resource::<BuildUi>().fill_ok.is_some();
    if key != world.resource::<BuildUi>().ghost_key {
        world.resource_mut::<BuildUi>().ghost_key = key;
        let mut error = None;
        ok = false;
        let mut note = None;
        match &req {
            Some(r) => match op_plan(world, r) {
                Ok(p) => {
                    show_ghost(world, &p);
                    note = p.note.clone();
                    ok = true;
                }
                Err(e) => {
                    clear_ghost(world);
                    if !e.starts_with("вокруг") {
                        error = Some(e);
                    }
                }
            },
            None => {
                clear_ghost(world);
                error = hand_err;
            }
        }
        let mut u = world.resource_mut::<BuildUi>();
        u.error = error;
        u.fill_ok = if ok { at } else { None };
        u.hand_note = note;
    }
    {
        let by_hand = hand.is_some();
        let mut u = world.resource_mut::<BuildUi>();
        u.readout = ok.then(|| format!("уклон {:.0}° · свес {}", u.pitch, fmt_len(u.over)));
        let shift = if by_hand { format!(" · {SHIFT_HINT}") } else { String::new() };
        let note = u.hand_note.as_ref().filter(|_| ok).map(|n| format!("{n} · ")).unwrap_or_default();
        u.hint = if ok {
            format!("{note}{{mouse:left}} — крыша на эту комнату · R — повернуть конёк{shift} · Esc — выйти")
        } else {
            format!("наведите на комнату, обнесённую стенами{shift} · Esc — выйти")
        };
    }
    if f.left_down {
        world.resource_mut::<BuildUi>().fill_at = if ok { at } else { None };
    }
    if f.left_up {
        let at = world.resource_mut::<BuildUi>().fill_at.take();
        if let (Some(_), true) = (at, ok) {
            if let Some(r) = req {
                world.resource_mut::<Actions>().push(Action::House(r));
            }
        }
    }
}

/// Stairs, fences, wedges and arches: press and drag, or two clicks, from one end to the other. A fence
/// carries on from where the last one ended, so a yard is a chain of clicks closed on its first post.
fn line_frame(world: &mut World, f: Frame, kind: Kind, draw: Option<Draw>) {
    let sn = f.sn;
    let op = match kind {
        Kind::Stairs => "stair",
        Kind::Ramp => "ramp",
        Kind::Arch => "arch",
        _ => "fence",
    };
    let pending = match (&draw, sn) {
        (Some(d), Some(s)) if len2(sub2(s.p, d.start)) >= 8.0 => {
            // a fence round a yard follows the ground from post to post
            let base = (op != "fence").then_some(d.base);
            let (a, b) = if kind == Kind::Stairs {
                let walls: Vec<Wall> = walls_of(&world.resource::<BuiltCache>().parts).into_iter().map(|x| x.1).collect();
                // the pointer where its ray crosses the stair's foot: the ground hit lies under a room's floor and,
                // seen at a slant, past the wall the stair runs along
                let at_base = f.ray.and_then(|(_, r)| {
                    let (o, e) = (to_source(r.origin), to_source(r.origin + *r.direction));
                    let dz = (e[2] - o[2]) as f64;
                    let t = (d.base - o[2] as f64) / dz;
                    (dz.abs() > 1e-6 && t > 0.0).then(|| [o[0] as f64 + (e[0] - o[0]) as f64 * t, o[1] as f64 + (e[1] - o[1]) as f64 * t])
                });
                stair_off_wall(&walls, d.start, s.p, world.resource::<BuildUi>().stair_w / 2.0, at_base.or(f.raw).unwrap_or(s.p))
            } else {
                (d.start, s.p)
            };
            Some(HouseReq { op: op.into(), a: Some(a), b: Some(b), base, top: (op == "arch").then_some(d.top), upper: (op == "arch").then_some(d.upper), ..Default::default() })
        }
        _ => None,
    };
    let key = {
        let u = world.resource::<BuildUi>();
        format!(
            "{op}|{:?}|{:?}|{}|{}|{}|{}|{}|{}|{:?}|{}|{}|{}|{}|{}|{}|{}",
            pending.as_ref().map(|p| (p.a, p.b, p.base, p.top)),
            u.level,
            u.rise,
            u.stair_w,
            u.fence_kind,
            u.fence_h,
            u.sink,
            u.fm,
            u.mats,
            u.ramp_rise,
            u.ramp_w,
            u.arch_pier,
            u.thick,
            u.crenel_now(),
            format!("{}{}{}", u.plinth, u.plinth_out, u.plinth_own),
            world.resource::<BuiltCache>().rev
        )
    };
    if key != world.resource::<BuildUi>().ghost_key {
        world.resource_mut::<BuildUi>().ghost_key = key;
        let mut error = None;
        match &pending {
            Some(r) => match op_plan(world, r) {
                Ok(p) => show_ghost(world, &p),
                Err(e) => {
                    clear_ghost(world);
                    error = Some(e);
                }
            },
            None => clear_ghost(world),
        }
        world.resource_mut::<BuildUi>().error = error;
    }
    // a stair ending at a door rises to its threshold
    let sill = match (&pending, kind) {
        (Some(p), Kind::Stairs) => {
            let walls: Vec<Wall> = walls_of(&world.resource::<BuiltCache>().parts).into_iter().map(|x| x.1).collect();
            p.a.zip(p.b).and_then(|(a, b)| door_sill(&walls, a, b)).map(|(z, top)| (z - p.base.unwrap_or(0.0), top, p.a.unwrap_or(top))).filter(|s| s.0 > 4.0)
        }
        _ => None,
    };
    {
        let mut u = world.resource_mut::<BuildUi>();
        u.readout = pending.as_ref().and_then(|p| {
            let l = len2(sub2(p.b?, p.a?));
            Some(match kind {
                Kind::Stairs => {
                    let (rise, l, to) = match sill {
                        Some((r, top, a)) => (r, len2(sub2(top, a)), " · до порога двери"),
                        None => (u.rise, l, ""),
                    };
                    let n = ((rise / site::RISER).ceil() as usize).max(1);
                    format!("{n} ступ. по {} · проступь {} · длина {}{to}", fmt_len(rise / n as f64), fmt_len(l / n as f64), fmt_len(l))
                }
                Kind::Ramp => {
                    let deg = u.ramp_rise.atan2(l).to_degrees();
                    let warn = if deg > site::WALK_SLOPE_DEG { " — круче 45°, игрок съедет" } else { "" };
                    format!("длина {} · подъём {} · уклон {deg:.0}°{warn}", fmt_len(l), fmt_len(u.ramp_rise))
                }
                Kind::Arch => format!("ширина {} · проход {}", fmt_len(l), fmt_len((l - 2.0 * u.arch_pier).max(0.0))),
                _ => {
                    let (a, b) = (p.a?, p.b?);
                    let g = crate::ui::linelabel::angles([a[0], a[1], 0.0], [b[0], b[1], 0.0], None);
                    format!("длина {} · {}", fmt_len(l), crate::ui::linelabel::plan_words(&g))
                }
            })
        });
        u.hint = match &draw {
            Some(d) if d.press.is_some() => "отпустите — поставить · {mouse:right} — отмена".into(),
            Some(d) if kind == Kind::Fence && d.segs > 0 => "{mouse:left} — следующий столб · {mouse:left} по первому — замкнуть · Enter или Esc — хватит".into(),
            Some(_) => "{mouse:left} — второй конец · Esc — отмена".into(),
            None => match kind {
                Kind::Stairs => format!(
                    "{{mouse:drag}} от низа к верху — лестница на {}, к двери — до порога · ступень до {:.0}, игрок шагает на {:.0} без прыжка · Esc — выйти",
                    fmt_len(u.rise),
                    site::RISER,
                    site::ENGINE_STEP
                ),
                Kind::Ramp => "{mouse:drag} от низа к верху — клин: пандус, откос, подпорка · Esc — выйти".into(),
                Kind::Arch => "{mouse:drag} поперёк прохода — арка на двух опорах · Esc — выйти".into(),
                _ => "{mouse:drag} по земле — ограда; {mouse:left} по точкам — ограда вокруг двора · Esc — выйти".into(),
            },
        };
    }
    if f.left_down {
        if let (Some(s), Some((px, _))) = (sn, f.ray) {
            let (base, top, upper) = start_level(world, &f, &s);
            let mut u = world.resource_mut::<BuildUi>();
            match u.draw.as_mut() {
                Some(d) => d.press = Some(px),
                None => u.draw = Some(Draw { start: s.p, first: s.p, base, top, upper, press: Some(px), press_at: None, segs: 0 }),
            }
        }
    }
    if f.left_up {
        let Some(mut d) = world.resource::<BuildUi>().draw.clone() else { return };
        let Some(press) = d.press.take() else { return };
        let moved = f.ray.is_some_and(|r| r.0.distance(press) >= 5.0);
        let blocked = world.resource::<BuildUi>().error.is_some();
        match pending {
            Some(p) if !blocked && (moved || d.segs >= 1) => {
                let end = p.b;
                world.resource_mut::<Actions>().push(Action::House(p));
                // a fence goes on from its end until it closes on its first post
                let next = match (kind, end) {
                    (Kind::Fence, Some(b)) if len2(sub2(b, d.first)) >= geom::JOIN_EPS => Some(Draw { start: b, segs: d.segs.max(1) + 1, press: None, ..d }),
                    _ => None,
                };
                world.resource_mut::<BuildUi>().draw = next;
            }
            _ => {
                if !moved {
                    d.segs = d.segs.max(1);
                }
                world.resource_mut::<BuildUi>().draw = Some(d);
            }
        }
    }
}

/// «Калитка» on the fence card: a click on a built fence puts a gate there, a click on a gate fills it.
fn gate_frame(world: &mut World, f: Frame) {
    // the cursor ray at the fence's mid height: the ground behind a fence seen from above lies well past it
    let ray = f.ray.map(|(_, r)| {
        let o = to_source(r.origin);
        let e = to_source(r.origin + *r.direction);
        ([o[0] as f64, o[1] as f64, o[2] as f64], [(e[0] - o[0]) as f64, (e[1] - o[1]) as f64, (e[2] - o[2]) as f64])
    });
    let at_z = |z: f64| -> Option<V2> {
        let (o, d) = ray?;
        let t = (z - o[2]) / d[2];
        (d[2].abs() > 1e-6 && t > 0.0).then(|| [o[0] + d[0] * t, o[1] + d[1] * t])
    };
    let hit: Option<(u64, site::Fence, f64)> = {
        world
            .resource::<BuiltCache>()
            .parts
            .iter()
            .filter_map(|x| match &x.built.part {
                Part::Fence(fe) => {
                    let p = at_z(fe.base + fe.h / 2.0).or(f.raw)?;
                    let (dd, t) = seg_dist(p, fe.a, fe.b);
                    (dd < 24.0).then(|| (dd, x.ent, fe.clone(), t * len2(sub2(fe.b, fe.a))))
                }
                _ => None,
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|x| (x.1, x.2, x.3))
    };
    let grid = if f.free { 1.0 } else { (f.grid / 2.0).max(1.0) };
    let req = hit.as_ref().map(|(e, fe, u)| match fe.gates.iter().position(|(at, w)| (u - at).abs() <= w / 2.0) {
        Some(i) => HouseReq { op: "remove_gate".into(), ent: Some(*e), idx: Some(i), ..Default::default() },
        None => HouseReq { op: "gate".into(), ent: Some(*e), u: Some((u / grid).round() * grid), ..Default::default() },
    });
    let key = format!("gate|{:?}|{}", req.as_ref().map(|r| (r.op.clone(), r.ent, r.u, r.idx)), world.resource::<BuiltCache>().rev);
    if key != world.resource::<BuildUi>().ghost_key {
        world.resource_mut::<BuildUi>().ghost_key = key;
        let mut error = None;
        match &req {
            Some(r) => match op_plan(world, r) {
                Ok(p) => show_ghost_lines(world, &p),
                Err(e) => {
                    clear_ghost(world);
                    error = Some(e);
                }
            },
            None => clear_ghost(world),
        }
        world.resource_mut::<BuildUi>().error = error;
    }
    {
        let mut u = world.resource_mut::<BuildUi>();
        u.readout = None;
        u.hint = match &req {
            Some(r) if r.op == "gate" => "{mouse:left} — калитка здесь · Ctrl — без сетки".into(),
            Some(_) => "{mouse:left} — заделать калитку".into(),
            None => "наведите на ограду — калитка в ней · выключите «Калитку», чтобы ставить ограду".into(),
        };
    }
    if f.left_up && !f.over_ui && world.resource::<BuildUi>().error.is_none() {
        if let Some(r) = req {
            world.resource_mut::<Actions>().push(Action::House(r));
        }
    }
}

/// «Башня»: press on the centre and drag out the radius, or two clicks.
fn tower_frame(world: &mut World, f: Frame, draw: Option<Draw>) {
    let sn = f.sn;
    let pending = match (&draw, sn) {
        (Some(d), Some(s)) => {
            let raw = len2(sub2(s.p, d.start));
            let step = if f.free { 1.0 } else { f.grid.max(1.0) };
            let r = (raw / step).round() * step;
            (r >= 16.0).then(|| HouseReq { op: "tower".into(), a: Some(d.start), w: Some(r), base: Some(d.base), upper: Some(d.upper), ..Default::default() })
        }
        _ => None,
    };
    let key = {
        let u = world.resource::<BuildUi>();
        format!(
            "tower|{:?}|{}|{}|{}|{}|{}|{}|{:?}|{}|{}|{}",
            pending.as_ref().map(|p| (p.a, p.w, p.base)),
            u.tower_shape,
            u.height,
            u.thick,
            u.crenel_now(),
            u.tower_floor,
            u.tower_deck,
            u.mats,
            format!("{}{}{}", u.plinth, u.plinth_out, u.plinth_own),
            u.sink,
            world.resource::<BuiltCache>().rev
        )
    };
    if key != world.resource::<BuildUi>().ghost_key {
        world.resource_mut::<BuildUi>().ghost_key = key;
        let mut error = None;
        if let Some(r) = &pending {
            let (c, w) = (r.a.unwrap_or_default(), r.w.unwrap_or(0.0));
            note_slope(world, (r.upper != Some(true)).then(|| site_poly(sub2(c, [w, w]), add2(c, [w, w]))));
        }
        match &pending {
            Some(r) => match op_plan(world, r) {
                Ok(p) => show_ghost(world, &p),
                Err(e) => {
                    clear_ghost(world);
                    error = Some(e);
                }
            },
            None => clear_ghost(world),
        }
        world.resource_mut::<BuildUi>().error = error;
    }
    {
        let mut u = world.resource_mut::<BuildUi>();
        u.readout = pending.as_ref().and_then(|p| p.w).map(|r| format!("радиус {} · поперёк {}", fmt_len(r), fmt_len(2.0 * r)));
        u.hint = match &draw {
            Some(d) if d.press.is_some() => "отпустите — поставить · {mouse:right} — отмена".into(),
            Some(_) => "{mouse:left} — край башни · Esc — отмена".into(),
            None => "{mouse:drag} от середины к краю — башня · Esc — выйти".into(),
        };
    }
    if f.left_down {
        if let (Some(s), Some((px, _))) = (sn, f.ray) {
            let (base, top, upper) = start_level(world, &f, &s);
            let mut u = world.resource_mut::<BuildUi>();
            match u.draw.as_mut() {
                Some(d) => d.press = Some(px),
                None => u.draw = Some(Draw { start: s.p, first: s.p, base, top, upper, press: Some(px), press_at: None, segs: 0 }),
            }
        }
    }
    if f.left_up {
        let Some(mut d) = world.resource::<BuildUi>().draw.clone() else { return };
        let Some(press) = d.press.take() else { return };
        let moved = f.ray.is_some_and(|r| r.0.distance(press) >= 5.0);
        let blocked = world.resource::<BuildUi>().error.is_some();
        match pending {
            Some(p) if !blocked && (moved || d.segs == 1) => {
                world.resource_mut::<Actions>().push(Action::House(p));
                let mut u = world.resource_mut::<BuildUi>();
                u.last_base = Some(d.base);
                u.last_top = Some(d.top);
                u.draw = None;
            }
            _ => {
                if !moved {
                    d.segs = 1;
                }
                world.resource_mut::<BuildUi>().draw = Some(d);
            }
        }
    }
}

/// Where a house put down by the cursor stands: its middle on the grid.
fn house_spot(f: &Frame) -> Option<V2> {
    let s = f.sn?;
    let g = if f.free { 1.0 } else { f.grid.max(1.0) };
    Some([(s.p[0] / g).round() * g, (s.p[1] / g).round() * g])
}

/// «Дом целиком»: the house follows the cursor as a ghost, R turns it, a click puts it down.
fn house_frame(world: &mut World, f: Frame, typing: bool) {
    let keys = world.resource::<ButtonInput<KeyCode>>().clone();
    if !typing && keys.just_pressed(KeyCode::KeyR) {
        let mut u = world.resource_mut::<BuildUi>();
        u.house_turn = (u.house_turn + 1) % 4;
    }
    let at = house_spot(&f);
    let req = at.map(|c| HouseReq { op: "house".into(), a: Some(c), ..Default::default() });
    let key = {
        let u = world.resource::<BuildUi>();
        format!(
            "house|{at:?}|{}|{}|{}|{}|{}|{}|{}|{:?}|{}|{}|{}|{:?}|{}",
            u.house_size,
            u.house_rooms,
            u.house_turn,
            u.house_leaf,
            u.roof_shape,
            u.height,
            u.thick,
            u.mats,
            format!("{}{}{}", u.plinth, u.plinth_out, u.plinth_own),
            u.pitch,
            u.over,
            u.level,
            world.resource::<BuiltCache>().rev
        )
    };
    if key != world.resource::<BuildUi>().ghost_key {
        world.resource_mut::<BuildUi>().ghost_key = key;
        let spec = req.as_ref().map(|r| {
            let u = world.resource::<BuildUi>();
            house::Spec { c: r.a.unwrap_or_default(), size: u.house_size, rooms: u.house_rooms, turn: u.house_turn, leaf: u.house_leaf, roof: roof::SHAPES[u.roof_shape.min(roof::SHAPES.len() - 1)].0.to_string() }
        });
        let mut error = None;
        // only on the ground: a house on a storey has nothing to level
        let on_ground = spec.as_ref().filter(|s| level_at_point(world, s.c).is_none()).map(|s| {
            let (a, b, _) = house::footprint(s);
            site_poly(a, b)
        });
        if spec.is_some() {
            note_slope(world, on_ground);
        }
        match spec {
            Some(s) => match house::starter_plan(world, &s) {
                Ok(p) => show_ghost(world, &p),
                Err(e) => {
                    clear_ghost(world);
                    error = Some(e);
                }
            },
            None => clear_ghost(world),
        }
        world.resource_mut::<BuildUi>().error = error;
    }
    {
        let mut u = world.resource_mut::<BuildUi>();
        let (_, name, l, d) = house::SIZES[u.house_size.min(house::SIZES.len() - 1)];
        u.readout = at.map(|_| format!("{name} · {} × {} м", format!("{:.1}", l / UNITS_PER_M).replace('.', ","), format!("{:.1}", d / UNITS_PER_M).replace('.', ",")));
        u.hint = "{mouse:left} — поставить дом · R — повернуть дверью в другую сторону · Esc — выйти".into();
    }
    if f.left_up && !f.over_ui && world.resource::<BuildUi>().error.is_none() {
        if let Some(r) = req {
            world.resource_mut::<Actions>().push(Action::House(r));
        }
    }
}

/// A copy of a whole house follows the cursor; R turns it by a quarter, a click puts it down.
fn copy_frame(world: &mut World, f: Frame, typing: bool) {
    let keys = world.resource::<ButtonInput<KeyCode>>().clone();
    if !typing && keys.just_pressed(KeyCode::KeyR) {
        if let Some(c) = world.resource_mut::<BuildUi>().copy.as_mut() {
            c.1 = (c.1 + 1) % 4;
        }
    }
    let Some((ents, turn)) = world.resource::<BuildUi>().copy.clone() else { return };
    let src = ents.first().copied();
    let at = house_spot(&f);
    let key = format!("copy|{ents:?}|{turn}|{at:?}|{}", world.resource::<BuiltCache>().rev);
    if key != world.resource::<BuildUi>().ghost_key {
        world.resource_mut::<BuildUi>().ghost_key = key;
        let mut error = None;
        match at {
            Some(c) => match house::copy_plan(world, &ents, c, turn) {
                Ok(p) => show_ghost(world, &p),
                Err(e) => {
                    clear_ghost(world);
                    error = Some(e);
                }
            },
            None => clear_ghost(world),
        }
        world.resource_mut::<BuildUi>().error = error;
    }
    {
        let mut u = world.resource_mut::<BuildUi>();
        u.readout = Some(format!("копия дома · поворот {}°", turn * 90));
        u.hint = "{mouse:left} — поставить копию · R — повернуть на 90° · Esc — отмена".into();
    }
    if f.left_up && !f.over_ui && world.resource::<BuildUi>().error.is_none() {
        if let (Some(c), Some(e)) = (at, src) {
            world.resource_mut::<Actions>().push(Action::House(HouseReq { op: "copy_house".into(), ent: Some(e), a: Some(c), turn: Some(turn), ..Default::default() }));
            let mut u = world.resource_mut::<BuildUi>();
            u.copy = None;
            u.ghost_key.clear();
        }
    }
}
/// Base and top of what a press starts: the working level, the wall snapped to, or the ground.
fn start_level(world: &World, f: &Frame, s: &Snap) -> (f64, f64, bool) {
    let height = world.resource::<BuildUi>().height;
    match (s.level, f.level.filter(|l| holds(world, s.p, *l))) {
        (_, Some(l)) => (l, l + height, true),
        (Some(l), None) => {
            // walls standing on walls or a floor are an upper storey; walls on a plinth are on the ground,
            // and what joins them gets its own stretch of plinth at the same top
            let parts = &world.resource::<BuiltCache>().parts;
            let plinth_top = parts.iter().any(|p| matches!(&p.built.part, Part::Slab(s) if s.kind == "found" && (s.z1 - l.0).abs() < 0.5));
            let upper = !plinth_top && parts.iter().any(|p| matches!(&p.built.part, Part::Wall(w) if w.base == l.0 && w.bottom >= w.base - 0.5));
            (l.0, l.1, upper)
        }
        (None, None) => {
            let z = f.ground_z.unwrap_or(0.0).round();
            (z, z + height, false)
        }
    }
}

fn wall_frame(world: &mut World, f: Frame, draw: Option<Draw>) {
    let sn = f.sn;
    // the wall that a release would put down
    let pending = match (&draw, sn) {
        (Some(d), Some(s)) if len2(sub2(s.p, d.start)) >= 8.0 => Some((d.start, s.p, d.base, d.top, d.upper)),
        _ => None,
    };
    let (thick, sink, mats, crenel) = {
        let u = world.resource::<BuildUi>();
        (u.thick, u.sink, u.mats.clone(), u.crenel_now())
    };
    let key = format!("{pending:?}|{thick}|{sink}|{mats:?}|{crenel}|{}", world.resource::<BuiltCache>().rev);
    if key != world.resource::<BuildUi>().ghost_key {
        world.resource_mut::<BuildUi>().ghost_key = key;
        let mut error = None;
        match pending {
            Some((a, b, base, top, upper)) => {
                let bottom = if upper { base } else { bottom_for(world, a, b, thick, base, top, sink) };
                let w = Wall { a, b, bottom, base, top, t: thick, mats: mats.clone(), openings: vec![], crenel };
                match plan(&world.resource::<BuiltCache>().parts, &[], vec![Built { part: Part::Wall(w), group: None }]) {
                    Ok(p) => show_ghost(world, &p),
                    Err(e) => {
                        clear_ghost(world);
                        error = Some(e);
                    }
                }
            }
            None => clear_ghost(world),
        }
        world.resource_mut::<BuildUi>().error = error;
    }
    {
        let mut u = world.resource_mut::<BuildUi>();
        u.readout = match (&draw, sn) {
            (Some(d), Some(s)) => {
                let v = sub2(s.p, d.start);
                let l = len2(v);
                (l >= 1.0).then(|| {
                    let g = crate::ui::linelabel::angles([d.start[0], d.start[1], 0.0], [s.p[0], s.p[1], 0.0], None);
                    format!("{} · {}", fmt_len(l), crate::ui::linelabel::plan_words(&g))
                })
            }
            _ => None,
        };
        let tall = crate::ui::lift::words(u.height as f32);
        u.hint = match &draw {
            None => format!("{{mouse:drag}} по земле — стена · {{mouse:left}} — начать цепочку · зажмите Alt и ведите мышь вверх-вниз — высота стены ({tall}) · Esc — выйти"),
            Some(d) if d.press.is_some() => "отпустите — поставить · {mouse:right} — отмена · Ctrl — без привязки · зажмите Alt и ведите мышь — высота".into(),
            Some(_) => "{mouse:left} — следующий угол · {mouse:double} или Enter — хватит · {mouse:rdrag} — оглядеться, цепочка останется · зажмите Alt и ведите мышь — высота · Esc — отмена".into(),
        };
        alt_words(&mut u);
    }
    if f.left_down {
        if let (Some(s), Some((px, _))) = (sn, f.ray) {
            let (base, top, upper) = start_level(world, &f, &s);
            let mut u = world.resource_mut::<BuildUi>();
            match u.draw.as_mut() {
                Some(d) => {
                    d.press = Some(px);
                    d.press_at = Some((s.p, base, top));
                }
                None => {
                    u.draw = Some(Draw { start: s.p, first: s.p, base, top, upper, press: Some(px), press_at: None, segs: 0 });
                }
            }
        }
    }
    if f.left_up {
        let Some(mut d) = world.resource::<BuildUi>().draw.clone() else { return };
        let Some(press) = d.press.take() else { return };
        d.press_at = None;
        let px = f.ray.map(|r| r.0).unwrap_or(press);
        let now = std::time::Instant::now();
        let double = world.resource::<BuildUi>().last_release.is_some_and(|(t, p)| now.duration_since(t).as_millis() < 400 && p.distance(px) < 6.0);
        world.resource_mut::<BuildUi>().last_release = Some((now, px));
        let blocked = world.resource::<BuildUi>().error.is_some();
        match pending {
            Some(_) if blocked => {
                // the ghost said why not; the chain stays where it was
                world.resource_mut::<BuildUi>().draw = Some(d);
            }
            Some((a, b, base, top, upper)) => {
                let req = HouseReq { op: "wall".into(), a: Some(a), b: Some(b), base: Some(base), top: Some(top), upper: Some(upper), ..Default::default() };
                world.resource_mut::<Actions>().push(Action::House(req));
                {
                    let mut u = world.resource_mut::<BuildUi>();
                    u.last_base = Some(base);
                    u.last_top = Some(top);
                }
                let closed = d.segs > 0 && len2(sub2(b, d.first)) < geom::JOIN_EPS;
                d.start = b;
                d.segs += 1;
                world.resource_mut::<BuildUi>().draw = if closed { None } else { Some(d) };
            }
            None => {
                // a click on the start point: begins a chain, or ends it on a double click
                world.resource_mut::<BuildUi>().draw = if double && d.segs > 0 { None } else { Some(d) };
            }
        }
    }
}

/// What a release in the room, floor or ceiling tool would do.
#[derive(Clone, Debug, PartialEq)]
enum Pending {
    Room { a: V2, b: V2, base: f64, top: f64, upper: bool },
    Rect { a: V2, b: V2, base: f64, top: f64, upper: bool },
    Fill(V2),
    Move(u64, f64),
}

fn pending_req(kind: Kind, p: &Pending) -> HouseReq {
    let slab_kind = Some(match kind {
        Kind::Ceiling => "ceiling",
        Kind::Found => "found",
        _ => "floor",
    }
    .to_string());
    match p {
        Pending::Room { a, b, base, top, upper } => HouseReq { op: "room".into(), a: Some(*a), b: Some(*b), base: Some(*base), top: Some(*top), upper: Some(*upper), ..Default::default() },
        Pending::Rect { a, b, base, top, upper } => HouseReq { op: "slab".into(), kind: slab_kind, a: Some(*a), b: Some(*b), base: Some(*base), top: Some(*top), upper: Some(*upper), ..Default::default() },
        Pending::Fill(p) => HouseReq { op: "slab".into(), kind: slab_kind, at: Some(*p), ..Default::default() },
        Pending::Move(e, by) => HouseReq { op: "move_wall".into(), ent: Some(*e), by: Some(*by), ..Default::default() },
    }
}

/// Grab arrows on the middle of the walls of the room under the cursor (or of the room whose wall the
/// cursor is next to), and the arrow under the cursor.
fn handles(world: &mut World, cursor: Option<Vec2>, at: Option<V2>, live: bool) -> Option<(u64, V2, f64)> {
    let all: Vec<(u64, Wall, Option<String>)> = world.resource::<BuiltCache>().parts.iter().filter_map(|f| match &f.built.part {
        Part::Wall(w) => Some((f.ent, w.clone(), f.built.group.clone())),
        _ => None,
    }).collect();
    let keep = world.resource::<BuildUi>().grab.as_ref().map(|g| g.ent);
    let found: Option<String> = at.and_then(|p| {
        let walls: Vec<Wall> = all.iter().map(|x| x.1.clone()).collect();
        let inside = room::loops_at(&walls, p).into_iter().next().and_then(|(_, ws)| ws.iter().find_map(|i| all[*i].2.clone()));
        inside.or_else(|| {
            all.iter()
                .filter(|x| x.2.is_some())
                .map(|x| (seg_dist(p, x.1.a, x.1.b).0, x.2.clone()))
                .filter(|x| x.0 < 48.0)
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .and_then(|x| x.1)
        })
    });
    let mut q = world.query_filtered::<(&Camera, &GlobalTransform), With<crate::MainCam>>();
    let Ok((cam, gt)) = q.single(world) else { return None };
    let (cam, gt) = (cam.clone(), *gt);
    let (cam, gt) = (&cam, &gt);
    let handle_px = |w: &Wall| {
        let m = mul2(add2(w.a, w.b), 0.5);
        cam.world_to_viewport(gt, Vec3::from_array(to_bevy([m[0], m[1], w.top + 10.0]))).ok()
    };
    // the room stays active while the cursor is on one of its arrows, which stand over the ground
    // outside it
    let prev = world.resource::<BuildUi>().active_room.clone();
    let on_prev = prev.is_some() && cursor.is_some_and(|c| all.iter().any(|x| x.2 == prev && handle_px(&x.1).is_some_and(|h| h.distance(c) < 16.0)));
    let active = if on_prev { prev } else { found };
    world.resource_mut::<BuildUi>().active_room = active.clone();
    let ws: Vec<(u64, Wall)> = all
        .iter()
        .filter(|x| x.2.is_some() && (x.2 == active || Some(x.0) == keep))
        .map(|x| (x.0, x.1.clone()))
        .collect();
    let mut shown = Vec::new();
    let mut best: Option<(f32, u64, V2, f64)> = None;
    for (e, w) in &ws {
        let m = mul2(add2(w.a, w.b), 0.5);
        let p = Vec3::from_array(to_bevy([m[0], m[1], w.top + 10.0]));
        let px = cam.world_to_viewport(gt, p).ok();
        if let (Some(px), Some(c), true) = (px, cursor, live) {
            let d = px.distance(c);
            if d < 16.0 && best.is_none_or(|b| d < b.0) {
                best = Some((d, *e, w.normal(), w.top));
            }
        }
        let n = w.normal();
        shown.push((*e, p, Vec3::from_array(to_bevy([n[0], n[1], 0.0])), px.map(|v| [v.x, v.y])));
    }
    let hot = best.map(|b| b.1);
    world.resource_mut::<GhostLines>().handles = shown.iter().map(|(e, p, n, _)| (*p, *n, Some(*e) == hot)).collect();
    world.resource_mut::<BuildUi>().handles = shown.iter().map(|(e, _, _, px)| (*e, *px)).collect();
    best.map(|b| (b.1, b.2, b.3))
}

fn area_frame(world: &mut World, f: Frame, kind: Kind, draw: Option<Draw>) {
    let sn = f.sn;
    let grab = world.resource::<BuildUi>().grab.clone();
    let hot = if kind == Kind::Room {
        // a corner under the cursor is a precise target: it wins over an arrow drawn over it
        let corner = sn.is_some_and(|s| s.kind == SnapKind::End);
        let live = draw.is_none() && grab.is_none() && !f.over_ui && !corner;
        handles(world, f.ray.map(|r| r.0), f.raw, live)
    } else {
        world.resource_mut::<GhostLines>().handles.clear();
        None
    };
    let mut grab = grab;
    if let (Some(g), Some((_, r))) = (grab.as_mut(), f.ray) {
        let (o, d) = ray_src(&r);
        if let Some(p) = plane_hit(o, d, g.z) {
            let raw = dot2(sub2(p, g.from), g.n);
            let step = f.grid.max(1.0);
            g.by = if f.free { raw.round() } else { (raw / step).round() * step };
        }
        world.resource_mut::<BuildUi>().grab = Some(g.clone());
    }
    let pending = if let Some(g) = &grab {
        (g.by.abs() >= 1.0).then_some(Pending::Move(g.ent, g.by))
    } else if let (Some(d), Some(s)) = (&draw, sn) {
        let (dx, dy) = ((s.p[0] - d.start[0]).abs(), (s.p[1] - d.start[1]).abs());
        let big = if kind == Kind::Room { dx >= 16.0 && dy >= 16.0 } else { dx >= 8.0 && dy >= 8.0 };
        big.then(|| {
            let (a, b, base, top, upper) = (d.start, s.p, d.base, d.top, d.upper);
            if kind == Kind::Room { Pending::Room { a, b, base, top, upper } } else { Pending::Rect { a, b, base, top, upper } }
        })
    } else if !matches!(kind, Kind::Room | Kind::Found) && hot.is_none() {
        f.raw.map(Pending::Fill)
    } else {
        None
    };
    // outside every room of the house tool, the room round the pointer among any blocks
    let shift = world.resource::<ButtonInput<KeyCode>>().pressed(KeyCode::ShiftLeft) || world.resource::<ButtonInput<KeyCode>>().pressed(KeyCode::ShiftRight);
    let walls: Vec<Wall> = walls_of(&world.resource::<BuiltCache>().parts).into_iter().map(|x| x.1).collect();
    let hand = match &pending {
        Some(Pending::Fill(p)) if draw.is_none() && room::loops_at(&walls, *p).is_empty() => hand_room(world, &f, shift),
        _ => None,
    };
    let hand_ok = hand.as_ref().and_then(|h| h.as_ref().ok()).map(|(o, q)| (*q, o.level));
    world.resource_mut::<BuildUi>().hand_at = hand_ok;
    let hand_err = hand.as_ref().and_then(|h| h.as_ref().err()).filter(|e| e.as_str() != handbuilt::NONE).cloned();
    let pending = match (&hand, pending) {
        (Some(Ok((_, q))), Some(Pending::Fill(_))) => Some(Pending::Fill(*q)),
        (Some(Err(_)), Some(Pending::Fill(_))) => None,
        (_, p) => p,
    };
    if shift && draw.is_none() && grab.is_none() && !matches!(kind, Kind::Room | Kind::Found) && (f.left_down || f.left_up) {
        if f.left_up {
            felt_toggle(world, &f);
        }
        return;
    }
    // a fill ghost changes only when the cursor goes into another room
    let key_p = match &pending {
        Some(Pending::Fill(p)) => format!("fill {:?} {}", room::loops_at(&walls, *p).first().map(|l| l.0.clone()), hand_key(&hand)),
        None if hand.is_some() => hand_key(&hand),
        other => format!("{other:?}"),
    };
    let key = {
        let u = world.resource::<BuildUi>();
        format!("{kind:?}|{key_p}|{}|{}|{}|{:?}|{}|{}|{}|{}|{}|{}", u.height, u.thick, u.sink, u.mats, u.fm, u.cm, u.room_floor, u.room_ceiling, u.crenel_now(), world.resource::<BuiltCache>().rev)
    };
    if key != world.resource::<BuildUi>().ghost_key {
        world.resource_mut::<BuildUi>().ghost_key = key;
        let mut error = None;
        let mut fill = None;
        if let Some(Pending::Room { a, b, upper, .. }) = &pending {
            note_slope(world, (!upper).then(|| site_poly(*a, *b)));
        }
        let mut note = None;
        match &pending {
            Some(p) => match op_plan(world, &hand_req(world, pending_req(kind, p))) {
                Ok(pl) => {
                    show_ghost(world, &pl);
                    note = pl.note.clone();
                    if let Pending::Fill(at) = p {
                        fill = Some(*at);
                    }
                }
                Err(e) => {
                    clear_ghost(world);
                    // outside any room the fill is just not offered
                    if !matches!(p, Pending::Fill(_)) || !e.starts_with("вокруг") {
                        error = Some(e);
                    }
                }
            },
            None => {
                clear_ghost(world);
                error = hand_err;
            }
        }
        let mut u = world.resource_mut::<BuildUi>();
        u.error = error;
        u.fill_ok = fill;
        u.hand_note = note;
    } else if let Some(Pending::Fill(p)) = &pending {
        let mut u = world.resource_mut::<BuildUi>();
        if u.fill_ok.is_some() {
            u.fill_ok = Some(*p);
        }
    }
    {
        let sizes_on = world.get_resource::<crate::settings::Settings>().is_some_and(|s| s.block_sizes);
        let mut u = world.resource_mut::<BuildUi>();
        u.readout = match &pending {
            // with sizes along its sides (workgrid) the rectangle is not measured twice
            Some(Pending::Room { .. } | Pending::Rect { .. }) if sizes_on => None,
            Some(Pending::Room { a, b, .. } | Pending::Rect { a, b, .. }) => {
                let (w, h) = ((b[0] - a[0]).abs(), (b[1] - a[1]).abs());
                let m = |v: f64| format!("{:.2}", v / UNITS_PER_M).replace('.', ",");
                Some(format!("{} × {} м · {:.0} × {:.0} ед.", m(w), m(h), w, h))
            }
            Some(Pending::Move(_, by)) => Some(format!("сдвиг {}", fmt_len(by.abs()))),
            _ => None,
        };
        let what = match kind {
            Kind::Floor => "пол",
            Kind::Found => "фундамент",
            _ => "потолок",
        };
        u.hint = if grab.is_some() {
            "отпустите — сдвинуть стену · {mouse:right} — отмена · Ctrl — без сетки".into()
        } else if hot.is_some() {
            "{mouse:drag} по стрелке — сдвинуть стену вместе с комнатой".into()
        } else if let Some(d) = &draw {
            if d.press.is_some() { "отпустите — поставить · {mouse:right} — отмена".into() } else { "{mouse:left} — второй угол · {mouse:rdrag} — оглядеться, угол останется · Esc — отмена".into() }
        } else if kind == Kind::Room {
            format!("{{mouse:drag}} по земле — комната · стрелки на стенах — сдвинуть стену · зажмите Alt и ведите мышь вверх-вниз — высота стен ({}) · Esc — выйти", crate::ui::lift::words(u.height as f32))
        } else if kind == Kind::Found {
            "{mouse:drag} по земле — фундамент; стены потом встанут на него · Esc — выйти".into()
        } else if u.fill_ok.is_some() {
            let note = u.hand_note.as_ref().map(|n| format!("{n} · ")).unwrap_or_default();
            let shift = if hand.is_some() { format!(" · {SHIFT_HINT}") } else { String::new() };
            format!("{note}{{mouse:left}} — {what} на всю комнату · {{mouse:drag}} — прямоугольник{shift}")
        } else {
            let shift = if hand.is_some() { format!(" · {SHIFT_HINT}") } else { String::new() };
            format!("{{mouse:drag}} — прямоугольник: {what} · {{mouse:left}} внутри комнаты — на всю комнату{shift}")
        };
        if kind == Kind::Room {
            alt_words(&mut u);
        }
    }
    if f.left_down {
        if let (Some((wall, n, top)), Some((_, r))) = (hot, f.ray) {
            let (o, d) = ray_src(&r);
            if let Some(from) = plane_hit(o, d, top + 10.0) {
                world.resource_mut::<BuildUi>().grab = Some(Grab { ent: wall, n, z: top + 10.0, from, by: 0.0 });
            }
            return;
        }
        if let (Some(s), Some((px, _))) = (sn, f.ray) {
            let (base, top, upper) = start_level(world, &f, &s);
            let fill_at = world.resource::<BuildUi>().fill_ok;
            let mut u = world.resource_mut::<BuildUi>();
            u.fill_at = if u.draw.is_none() { fill_at } else { None };
            match u.draw.as_mut() {
                Some(d) => d.press = Some(px),
                None => u.draw = Some(Draw { start: s.p, first: s.p, base, top, upper, press: Some(px), press_at: None, segs: 0 }),
            }
        }
    }
    if f.left_up {
        if let Some(g) = world.resource_mut::<BuildUi>().grab.take() {
            let blocked = world.resource::<BuildUi>().error.is_some();
            if g.by.abs() >= 1.0 && !blocked {
                world.resource_mut::<Actions>().push(Action::House(pending_req(kind, &Pending::Move(g.ent, g.by))));
            }
            return;
        }
        let Some(mut d) = world.resource::<BuildUi>().draw.clone() else { return };
        let Some(press) = d.press.take() else { return };
        let moved = f.ray.is_some_and(|r| r.0.distance(press) >= 5.0);
        let blocked = world.resource::<BuildUi>().error.is_some();
        let fill_at = world.resource_mut::<BuildUi>().fill_at.take();
        match &pending {
            Some(p @ (Pending::Room { top, .. } | Pending::Rect { top, .. })) if !blocked => {
                world.resource_mut::<Actions>().push(Action::House(pending_req(kind, p)));
                let mut u = world.resource_mut::<BuildUi>();
                u.last_base = Some(d.base);
                u.last_top = Some(*top);
                u.draw = None;
            }
            _ if !moved && d.segs == 0 && fill_at.is_some() => {
                let at = fill_at.unwrap_or_default();
                let r = hand_req(world, pending_req(kind, &Pending::Fill(at)));
                world.resource_mut::<Actions>().push(Action::House(r));
                world.resource_mut::<BuildUi>().draw = None;
            }
            _ => {
                // a click: the first corner is set, the second comes with the next click
                d.segs = 1;
                world.resource_mut::<BuildUi>().draw = Some(d);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_map_does_not_take_the_old_maps_built_parts() {
        let mut w = World::new();
        w.insert_resource(BuiltCache { rev: 1, parts: Vec::new() });
        map_replaced(&mut w);
        // revision 1 on the next map must not count as already found
        assert_eq!(w.resource::<BuiltCache>().rev, 0);
    }

    fn wall(a: &str, b: &str) -> Built {
        parts::parse(&format!("wall1 a={a} b={b} z=16,16,160 t=12 mo=STONE/STONEWALL006A mi=PLASTER/PLASTERWALL003A me=WOOD/WOODBEAM001A g=r1")).unwrap()
    }

    #[test]
    fn a_stair_along_a_wall_stands_against_its_face() {
        let Part::Wall(w) = wall("0,0", "400,0").part else { panic!() };
        let walls = [w];
        // both ends snapped onto the wall's line, the pointer inside the room (+y): against the inner face
        let (a, b) = stair_off_wall(&walls, [40.0, 0.0], [280.0, 0.0], 24.0, [100.0, 30.0]);
        // half the wall (6) and half the stair (24) off its line
        assert!((a[1] - 30.0).abs() < 1e-6 && (b[1] - 30.0).abs() < 1e-6 && (a[0] - 40.0).abs() < 1e-6 && (b[0] - 280.0).abs() < 1e-6, "{a:?} {b:?}");
        // the pointer outside: against the outer face
        let (a, _) = stair_off_wall(&walls, [40.0, 0.0], [280.0, 0.0], 24.0, [100.0, -30.0]);
        assert!((a[1] + 30.0).abs() < 1e-6, "{a:?}");
        // already clear of the wall: left alone
        assert_eq!(stair_off_wall(&walls, [40.0, 40.0], [280.0, 40.0], 24.0, [100.0, 40.0]), ([40.0, 40.0], [280.0, 40.0]));
        // up to a wall end on, or past its end: left alone
        assert_eq!(stair_off_wall(&walls, [100.0, -200.0], [100.0, 0.0], 24.0, [100.0, -100.0]), ([100.0, -200.0], [100.0, 0.0]));
        assert_eq!(stair_off_wall(&walls, [420.0, 0.0], [600.0, 0.0], 24.0, [500.0, 10.0]), ([420.0, 0.0], [600.0, 0.0]));
        // a corridor narrower than the stair: no face it fits against, left where it was put
        let Part::Wall(w2) = wall("0,40", "400,40").part else { panic!() };
        let corridor = [walls[0].clone(), w2];
        assert_eq!(stair_off_wall(&corridor, [40.0, 0.0], [280.0, 0.0], 24.0, [100.0, 20.0]), ([40.0, 0.0], [280.0, 0.0]));
    }

    #[test]
    fn a_stair_along_a_wall_is_no_door_approach() {
        let Part::Wall(mut w) = wall("0,0", "400,0").part else { panic!() };
        w.openings.push(geom::Opening { kind: "door".into(), at: 300.0, w: 48.0, z0: 32.0, h: 96.0, arch: false, leaf: false, flip: false });
        // along the face, ending beside the door: no sill
        assert!(door_sill(&[w.clone()], [40.0, 30.0], [300.0, 30.0]).is_none());
        // towards the door: its sill
        assert!(door_sill(&[w], [300.0, 100.0], [300.0, 10.0]).is_some());
    }

    #[test]
    fn the_plinth_choice_on_the_card() {
        let mut u = BuildUi::default();
        // fresh: flush with the walls, in their outer material
        assert_eq!(u.plinth_spec(None, None, "BRICK/W"), Some((0.0, "BRICK/W".into(), "BRICK/W".into())));
        // «выступает»
        u.plinth_out = true;
        assert_eq!(u.plinth_spec(None, None, "BRICK/W"), Some((plinth::LEDGE, "BRICK/W".into(), "BRICK/W".into())));
        // its own stone, picked apart from the walls
        u.plinth_own = true;
        assert_eq!(u.plinth_spec(None, None, "BRICK/W"), Some((plinth::LEDGE, u.stone_top.clone(), u.stone.clone())));
        // «нет», and a request standing in for the card
        u.plinth = false;
        assert_eq!(u.plinth_spec(None, None, "BRICK/W"), None);
        assert_eq!(u.plinth_spec(Some(true), Some(false), "BRICK/W").map(|p| p.0), Some(0.0));
        // each kind keeps its own choice
        u.plinth = true;
        u.set_kind(Kind::Room);
        assert!(!u.plinth_out, "a room starts flush");
        u.plinth_out = true;
        u.set_kind(Kind::Wall);
        u.set_kind(Kind::Room);
        assert!(u.plinth_out, "and keeps «выступает» once chosen");
        // a whole house is built of rooms and goes with their choice both ways
        u.set_kind(Kind::House);
        assert!(u.plinth_out);
        u.plinth_out = false;
        u.set_kind(Kind::Wall);
        u.set_kind(Kind::Room);
        assert!(!u.plinth_out);
    }

    #[test]
    fn rebuilt_parts_keep_their_entities() {
        let (n, e, w) = (wall("-256,384", "192,384"), wall("192,384", "192,32"), wall("-256,32", "-256,384"));
        let floor = parts::parse("slab1 k=floor p=-250,38;186,38;186,378;-250,378 z=16,20 mt=WOOD/WOODFLOOR005A mb=WOOD/MILBEAMS001 mr=WOOD/WOODBEAM001A g=r1").unwrap();
        // the north wall goes; its neighbours are drawn again, the east one a little shorter
        let e2 = wall("192,372", "192,32");
        let got = pair_entities(&[(75, &n), (83, &e), (91, &w), (107, &floor)], &[&w, &e2, &floor]);
        assert_eq!(got, vec![Some(91), Some(83), Some(107)]);
        // a part of a kind nothing removed gets an entity of its own
        let ceiling = parts::parse("slab1 k=ceiling p=0,0;8,0;8,8 z=160,164 mt=A mb=B mr=C g=r1").unwrap();
        assert_eq!(pair_entities(&[(75, &n)], &[&ceiling]), vec![None]);
    }

    #[test]
    fn a_ceiling_on_its_walls_is_covered_from_the_sky() {
        let ws = [("-320,-160", "64,-160"), ("64,-160", "64,160"), ("64,160", "-320,160"), ("-320,160", "-320,-160")].map(|(a, b)| wall(a, b));
        let rect = vec![[-320.0, -160.0], [64.0, -160.0], [64.0, 160.0], [-320.0, 160.0]];
        let poly = geom::clear_corners(&geom::inset(&rect, 6.0).unwrap());
        let slab = |kind: &str, z0: f64, z1: f64| Built {
            part: Part::Slab(parts::Slab { kind: kind.into(), poly: poly.clone(), z0, z1, top: "A".into(), bottom: "B".into(), rim: "C".into(), holes: vec![], ladders: vec![] }),
            group: Some("r1".into()),
        };
        let covers = |b: Built| light_covers(&ws.iter().cloned().chain([b]).collect::<Vec<_>>());
        let c = covers(slab("ceiling", 151.0, 159.0));
        assert_eq!(c.len(), 4, "a strip along each wall");
        assert!(c.iter().flatten().all(|x| x.mat == geom::BLOCKLIGHT));
        let pts: Vec<[f64; 3]> = c.iter().flatten().flat_map(|s| s.pts).collect();
        let span = |k: usize| (pts.iter().map(|p| p[k].round()).fold(f64::MAX, f64::min), pts.iter().map(|p| p[k].round()).fold(f64::MIN, f64::max));
        // on the wall tops out to their outer faces
        assert_eq!((span(0), span(1), span(2)), ((-326.0, 70.0), (-166.0, 166.0), (160.0, 161.0)));
        // the middle of the ceiling stays open
        let east: Vec<f64> = c.iter().filter(|b| b.iter().flat_map(|s| s.pts).all(|p| p[0] > 0.0)).flat_map(|b| b.iter().flat_map(|s| s.pts).map(|p| p[0].round())).collect();
        assert_eq!(east.iter().cloned().fold(f64::MAX, f64::min), 58.0 - COVER_IN);
        // a floor, and a ceiling that does not reach the wall tops, get none
        assert!(covers(slab("floor", 16.0, 20.0)).is_empty());
        assert!(covers(slab("ceiling", 100.0, 108.0)).is_empty());
        // a stairwell by a wall is left open
        let mut s = slab("ceiling", 151.0, 159.0);
        if let Part::Slab(x) = &mut s.part {
            x.holes = vec![vec![[0.0, 100.0], [58.0, 100.0], [58.0, 154.0], [0.0, 154.0]]];
        }
        assert_eq!(covers(s).len(), 2, "the walls by the stairwell get no strip");
        // under a roof on the same walls the sky is off already
        let roof = parts::parse("roof1 k=gable p=-320,-160;64,-160;64,160;-320,160 s=0 z=160 a=30 ov=16 th=8 wt=12 f=1 mr=A mu=B me=C mo=D mi=E g=r1").unwrap();
        assert!(light_covers(&ws.iter().cloned().chain([slab("ceiling", 151.0, 159.0), roof]).collect::<Vec<_>>()).is_empty());
        // a ceiling drawn the other way round is covered the same
        let mut cw = slab("ceiling", 151.0, 159.0);
        if let Part::Slab(x) = &mut cw.part {
            x.poly.reverse();
        }
        let flipped: Vec<[f64; 3]> = covers(cw).iter().flatten().flat_map(|s| s.pts).collect();
        assert_eq!(flipped.iter().map(|p| p[0].round()).fold(f64::MAX, f64::min), -326.0);
        assert_eq!(flipped.iter().map(|p| p[1].round()).fold(f64::MIN, f64::max), 166.0);
    }

    #[test]
    fn light_covers_go_into_the_build_text_only() {
        let room = ["wall1 a=-320,-160 b=64,-160 z=16,16,160 t=12 mo=A mi=B me=C g=r1", "slab1 k=ceiling p=-314,-154;58,-154;58,154;-314,154 z=151,159 mt=A mb=B mr=C g=r1"];
        let mut text = String::from("versioninfo\n{\n\"editorversion\" \"400\"\n}\nworld\n{\n\"id\" \"1\"\n\"classname\" \"worldspawn\"\n}\n");
        for (i, r) in room.iter().enumerate() {
            text.push_str(&format!("entity\n{{\n\"id\" \"{}\"\n\"classname\" \"func_detail\"\n\"rh_part\" \"{r}\"\n}}\n", 10 + i));
        }
        let out = with_light_covers(std::path::Path::new("m.vmf"), text.clone()).unwrap();
        assert_eq!(out.matches("TOOLS/TOOLSBLOCKLIGHT").count(), 6, "one strip, six sides");
        // a map with no ceiling goes through as it is
        let bare = text.replace("slab1 k=ceiling", "slab1 k=floor");
        assert_eq!(with_light_covers(std::path::Path::new("m.vmf"), bare.clone()).unwrap(), bare);
    }

    fn wall_in(a: &str, b: &str, g: &str) -> Built {
        parts::parse(&format!("wall1 a={a} b={b} z=16,16,160 t=12 mo=A mi=B me=C g={g}")).unwrap()
    }

    #[test]
    fn similar_parts_keep_their_own_entities() {
        // the east and west walls of one room, both made longer by a move of the north one; listed the other
        // way round, each still takes its own
        let (e, w) = (wall("192,32", "192,384"), wall("-256,32", "-256,384"));
        let (e2, w2) = (wall("192,32", "192,448"), wall("-256,32", "-256,448"));
        assert_eq!(pair_entities(&[(10, &e), (11, &w)], &[&w2, &e2]), vec![Some(11), Some(10)]);
        // the same walls of two houses next to each other, both drawn again in one step
        let (a, b) = (wall_in("0,0", "0,256", "r1"), wall_in("400,0", "400,256", "r2"));
        let (a2, b2) = (wall_in("0,0", "0,256", "r1"), wall_in("400,0", "400,256", "r2"));
        assert_eq!(pair_entities(&[(20, &b), (21, &a)], &[&a2, &b2]), vec![Some(21), Some(20)]);
        // a house's wall never takes the entity of the other house's wall, even one in the same place
        assert_eq!(pair_entities(&[(30, &wall_in("0,0", "0,256", "r2"))], &[&a2]), vec![None]);
        // a wall split in two: the longer piece keeps it
        let whole = wall_in("0,0", "0,300", "r1");
        let (p1, p2) = (wall_in("0,0", "0,100", "r1"), wall_in("0,100", "0,300", "r1"));
        assert_eq!(pair_entities(&[(40, &whole)], &[&p1, &p2]), vec![None, Some(40)]);
        // two the same in one place, crosswise as good: neither is guessed
        let d = wall_in("0,0", "0,100", "r1");
        assert_eq!(pair_entities(&[(50, &d), (51, &d)], &[&d, &d]), vec![None, None]);
    }

    #[test]
    fn a_neighbour_drawn_again_is_known_by_its_entity() {
        // the north wall moved: the east and west walls touching it are written again as themselves
        let f = |ent: u64, b: Built| Found { ent, solids: vec![], built: b };
        let parts = vec![f(1, wall("-256,384", "192,384")), f(2, wall("192,384", "192,32")), f(3, wall("-256,32", "-256,384"))];
        let p = plan(&parts, &[1], vec![wall("-256,448", "192,448")]).unwrap();
        assert_eq!(p.from.len(), p.add.len());
        assert_eq!(p.from[0], None);
        let known: Vec<u64> = p.from[1..].iter().map(|x| x.unwrap()).collect();
        assert_eq!(known.len(), 2);
        for (i, e) in known.iter().enumerate() {
            let at = parts.iter().find(|x| x.ent == *e).unwrap();
            assert_eq!(parts::format(&p.add[i + 1].0), parts::format(&at.built));
        }
    }

    #[test]
    fn merged_outputs_keep_both() {
        let a = "\tconnections\n\t{\n\t\t\"OnPressed\" \"door1,Open,,0,-1\"\n\t}\n";
        let b = "\tconnections\n\t{\n\t\t\"OnPressed\" \"door2,Open,,0,-1\"\n\t\t\"OnPressed\" \"door1,Open,,0,-1\"\n\t}\n";
        assert_eq!(merged_conn(a, b, "\n"), "\tconnections\n\t{\n\t\t\"OnPressed\" \"door1,Open,,0,-1\"\n\t\t\"OnPressed\" \"door2,Open,,0,-1\"\n\t}\n");
        assert_eq!(merged_conn(a, "", "\n"), a);
        assert!(merged_conn("", b, "\n").contains("door2"));
    }
}
