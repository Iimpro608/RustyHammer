//! Things placed by points ([`crate::points`]): water (a river along an open line, a lake inside a closed
//! outline) and a level patch of ground inside an outline.
//!
//! Water: the bed is dug into the terrain along the shape, the banks get the bank texture, and the surface is
//! made of convex water brushes (water on top, nodraw elsewhere) that follow the shape and reach `margin`
//! under the banks, so their edge never shows. One level per body. The shape is kept on an `info_null`
//! (vbsp drops it) with the ids of the brushes it made: selecting the water shows its points again, and moving
//! one rebuilds the body as one undo step.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};
use serde::Deserialize;
use serde_json::json;

use crate::actions::{Action, ActionResult};
use crate::brush::V3;
use crate::brushes::{BrushReq, BrushSel, Brushes};
use crate::doc::{Ent, SolidOwner};
use crate::editor::{self, Editor, ViewState};
use crate::paint::{Palette, Plan};
use crate::points::{self, Event, Points};
use crate::scene::{to_bevy32, to_source};
use crate::terrain::Terrain;
use crate::ui::theme;

pub const KEY: &str = "rh_shape";
const PTS_KEY: &str = "rh_pts";
const IDS_KEY: &str = "rh_ids";
/// The thing's own materials by part (`road=…;edge=…`): only written when it has any.
const MATS_KEY: &str = "rh_mats";
/// A road's strips along its edges: only written when it has any.
const BANDS_KEY: &str = "rh_bands";
/// A road's sizes, separate sides and texture layout ([`crate::road::more_text`]): only written when any differs
/// from how roads were always laid, so an editor that does not know it reads the same road without them.
const ROAD_KEY: &str = "rh_road";
/// vbsp refuses longer values; longer lists go on in `<key>_2`, `<key>_3`…
const VALUE_MAX: usize = 900;

pub const WIDTH: std::ops::RangeInclusive<f64> = 64.0..=2048.0;
pub const DEPTH: std::ops::RangeInclusive<f64> = 24.0..=1024.0;
/// Spacing of the samples along the curve.
const STEP: f64 = 16.0;
/// Length of one water piece along a river.
const PIECE: f64 = 128.0;
/// The water's level when taken from the ground sits this far under the lowest point of the line.
const SINK: f64 = 4.0;
/// The ground at the edge of the water brushes stands this far over the water.
const LIFT: f64 = 12.0;
/// Ground further than this from the level in height is another layer (a cave, a cliff top) and is not touched.
const BAND: f64 = 4096.0;
const MAX_POINTS: usize = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    #[default]
    Water,
    Flat,
    Fence,
    /// An outline handed to «Заселить» (plants inside it).
    Plants,
    Road,
}

impl What {
    pub fn code(self) -> &'static str {
        match self {
            What::Water => "water",
            What::Flat => "flat",
            What::Fence => "fence",
            What::Plants => "plants",
            What::Road => "road",
        }
    }

    fn label(self, closed: bool) -> &'static str {
        match (self, closed) {
            (What::Water, false) => "Река",
            (What::Water, true) => "Озеро",
            (What::Flat, _) => "Ровная площадка",
            (What::Fence, _) => "Ограда",
            (What::Plants, _) => "Растения",
            (What::Road, _) => "Дорога",
        }
    }
}

/// Bank steepness: how far from the water's edge the bed reaches its full depth, in depths.
pub const BANKS: [(&str, f64); 3] = [("пологий", 4.0), ("обычный", 2.0), ("крутой", 1.0)];

/// Everything that makes one thing: what is made of which points, and its settings.
#[derive(Clone, Debug, PartialEq)]
pub struct Spec {
    pub what: What,
    pub pts: Vec<V3>,
    pub widths: Vec<f64>,
    pub closed: bool,
    pub depth: f64,
    pub bank: usize,
    /// None: from the ground (water: under the lowest point of the line; level patch: the mean height).
    pub level: Option<f64>,
    /// A road's surface ([`crate::road::SURFACES`]) and edge ([`crate::road::EDGES`]).
    pub mat: usize,
    pub edge: usize,
    /// Own materials by part, over the ready ones: a road's `road` (its surface) and `edge`.
    pub mats: BTreeMap<String, String>,
    /// A road's strips along its outer edges ([`crate::road::Band`]).
    pub bands: Vec<crate::road::Band>,
    /// A road's sizes, sides and textures past the above.
    pub more: crate::road::More,
}

impl Spec {
    pub fn own(&self) -> crate::road::Own<'_> {
        let m = |k: &str| self.mats.get(k).map(String::as_str);
        crate::road::Own { road: m("road"), edge: m("edge"), edge_r: m("edge_r") }
    }

    pub fn road(&self) -> crate::road::Cfg<'_> {
        crate::road::Cfg { surface: self.mat, edge: self.edge, own: self.own(), more: &self.more, bands: &self.bands }
    }
}

/// Sets or clears (an empty name) a part's own material; the names stay plain so the record splits cleanly.
fn set_part(m: &mut BTreeMap<String, String>, part: &str, mat: &str) -> Result<(), String> {
    if !matches!(part, "road" | "edge" | "edge_r" | "bank") {
        return Err(format!("нет такой части «{part}»"));
    }
    let mat = mat.trim();
    if mat.contains('"') {
        return Err("в имени материала не может быть кавычек".into());
    }
    if mat.is_empty() {
        m.remove(part);
    } else if part == "bank" {
        // a ground paint is named as the palette names it
        m.insert(part.to_string(), mat.to_string());
    } else {
        let name = crate::vfs::normalize(mat).to_uppercase();
        if !crate::road::SURFACES.iter().any(|s| s.mat.eq_ignore_ascii_case(&name)) && !crate::road::EDGE_MATS.iter().any(|e| e.1.eq_ignore_ascii_case(&name)) {
            crate::road::remember(&name);
        }
        m.insert(part.to_string(), name);
    }
    Ok(())
}

#[derive(Resource)]
pub struct ShapeDraw {
    pub armed: bool,
    pub what: What,
    pub pts: Points,
    pub width: f64,
    pub road_width: f64,
    pub depth: f64,
    pub bank: usize,
    pub level: Option<f64>,
    pub mat: usize,
    pub edge: usize,
    pub mats: BTreeMap<String, String>,
    pub cur: Option<V3>,
    /// The selected thing made by points: its info_null, its spec and its brushes; `edit` are its points.
    pub sel: Option<(u64, Spec, Vec<u64>)>,
    pub edit: Points,
    /// (first selected id, document revision, how many selected) the selection was last read at.
    sel_key: Option<(u64, u64, usize)>,
    /// Ground under the shape before the thing was first made, per record: a rebuild puts it back first.
    /// Kept for the session only; after reopening, a rebuild fills the old bed back up to the height the old level was
    /// taken from.
    originals: HashMap<u64, Orig>,
    /// The cross-sections each road was last laid on in this session, by record: a change of textures only lays
    /// the same pieces again without touching the ground.
    laid: HashMap<u64, (String, Vec<crate::road::Station>)>,
    pub warn: Vec<String>,
    pub last: Option<String>,
    pub report: serde_json::Value,
    /// Segment lengths on screen (egui points) for the overlay.
    pub labels: Vec<([f32; 2], String)>,
    /// How level each segment is and how it turns, the line under its length.
    pub tilts: Vec<String>,
    /// What the shape will make, for the preview: lines in Source units.
    ghost: Vec<Vec<V3>>,
    drape: Vec<Vec<V3>>,
    pts_px: Vec<Option<[f32; 2]>>,
    ghost_key: Option<(Points, u64)>,
    clock: Option<std::time::Instant>,
}

impl Default for ShapeDraw {
    fn default() -> Self {
        Self {
            armed: false,
            what: What::Water,
            pts: Points::new(false),
            width: 320.0,
            road_width: crate::road::DEFAULT_WIDTH,
            depth: 96.0,
            bank: 1,
            level: None,
            mat: 0,
            edge: 0,
            mats: BTreeMap::new(),
            cur: None,
            sel: None,
            edit: Points::default(),
            sel_key: None,
            originals: HashMap::new(),
            laid: HashMap::new(),
            warn: Vec::new(),
            last: None,
            report: serde_json::Value::Null,
            labels: Vec::new(),
            tilts: Vec::new(),
            ghost: Vec::new(),
            drape: Vec::new(),
            pts_px: Vec::new(),
            ghost_key: None,
            clock: None,
        }
    }
}

impl ShapeDraw {
    /// A road, path or river being clicked out, the selected one's points and the ground kept under the old
    /// map's ones go: they are that map's places and ids. Widths, kinds and materials stay.
    pub fn drop_held(&mut self) {
        self.armed = false;
        self.pts = Points::default();
        self.cur = None;
        self.sel = None;
        self.edit = Points::default();
        self.sel_key = None;
        self.originals.clear();
        self.laid.clear();
        self.warn.clear();
    }
    fn now(&mut self) -> f64 {
        self.clock.get_or_insert_with(std::time::Instant::now).elapsed().as_secs_f64()
    }

    fn spec(&self) -> Spec {
        Spec {
            what: self.what,
            pts: self.pts.pts.clone(),
            widths: self.pts.widths.clone(),
            closed: self.pts.closed && self.what != What::Road,
            depth: self.depth,
            bank: self.bank,
            level: if self.what == What::Road { None } else { self.level },
            mat: self.mat,
            edge: self.edge,
            mats: match self.what {
                What::Road => self.mats.iter().filter(|(k, _)| *k != "bank").map(|(k, v)| (k.clone(), v.clone())).collect(),
                What::Water => self.mats.iter().filter(|(k, _)| *k == "bank").map(|(k, v)| (k.clone(), v.clone())).collect(),
                _ => BTreeMap::new(),
            },
            bands: Vec::new(),
            more: Default::default(),
        }
    }

    /// A road is a line: a click on its first point is a point there, not a closed ring.
    fn closes(&self) -> bool {
        self.what != What::Road
    }

    /// The width a new point gets.
    fn new_width(&self) -> f64 {
        if self.what == What::Road { self.road_width } else { self.width }
    }
}

#[derive(Deserialize, Default, Clone, Debug)]
pub struct ShapeReq {
    pub op: String,
    #[serde(default)]
    pub what: Option<What>,
    /// make: the points (Source), each optionally with its width as a fourth number.
    #[serde(default)]
    pub pts: Option<Vec<Vec<f64>>>,
    #[serde(default)]
    pub closed: Option<bool>,
    #[serde(default)]
    pub width: Option<f64>,
    #[serde(default)]
    pub depth: Option<f64>,
    #[serde(default)]
    pub bank: Option<usize>,
    #[serde(default)]
    pub level: Option<f64>,
    /// A road's surface and edge, by their place in [`crate::road::SURFACES`] and [`crate::road::EDGES`].
    #[serde(default)]
    pub mat: Option<usize>,
    #[serde(default)]
    pub edge: Option<usize>,
    /// A part's own material (`road`, `edge`); an empty `material` gives the part back its ready one.
    #[serde(default)]
    pub part: Option<String>,
    #[serde(default)]
    pub material: Option<String>,
    /// probe: points (x, y) whose ground, water and inside-ness are wanted.
    #[serde(default)]
    pub at: Option<Vec<[f64; 2]>>,
    /// set: the record the change was made for; refused when another body is selected by then.
    #[serde(default)]
    pub rec: Option<u64>,
    /// band_add: on which side; band_set, band_del: which band, by its place in the road's list; band_set
    /// also takes `width`, `rise` and `material`.
    #[serde(default)]
    pub left: Option<bool>,
    #[serde(default)]
    pub band: Option<usize>,
    /// band_set, band_del: which band, by the id it keeps while others come and go; over `band`.
    #[serde(default)]
    pub band_id: Option<u32>,
    #[serde(default)]
    pub rise: Option<f64>,
    /// set, a road: its top over the ground; how far the ground eases out beside it (0: as the ground's grid
    /// gives); both sides alike (`same`) or each its own.
    #[serde(default)]
    pub lift: Option<f64>,
    #[serde(default)]
    pub ease: Option<f64>,
    #[serde(default)]
    pub same: Option<bool>,
    /// set, a road: the side `edge`, `edge_width` and `edge_height` go to: `left`, `right` or `both` (the default);
    /// asked for one side, sides set alike are set apart first. The height is a kerb's over the road, or how far
    /// a shoulder's outer edge drops.
    #[serde(default)]
    pub side: Option<String>,
    #[serde(default)]
    pub edge_width: Option<f64>,
    #[serde(default)]
    pub edge_height: Option<f64>,
    /// band_set: free ground between the band and what is before it.
    #[serde(default)]
    pub gap: Option<f64>,
    /// set (for `part`: `road`, `edge`, `edge_r`) or band_set: how the texture lies; only what is given changes.
    #[serde(default)]
    pub lay: Option<LayReq>,
}

/// A change to how a road part's texture lies ([`crate::road::Lay`]): sizes, shifts in units, the turn in
/// degrees; `fit` and `along` true, false or `"auto"` (the part's own way); `reset` starts from the defaults.
#[derive(Deserialize, Default, Clone, Debug)]
pub struct LayReq {
    #[serde(default)]
    pub reset: Option<bool>,
    #[serde(default)]
    pub size_along: Option<f64>,
    #[serde(default)]
    pub size_across: Option<f64>,
    #[serde(default)]
    pub turn: Option<f64>,
    #[serde(default)]
    pub shift_along: Option<f64>,
    #[serde(default)]
    pub shift_across: Option<f64>,
    #[serde(default)]
    pub fit: Option<serde_json::Value>,
    #[serde(default)]
    pub along: Option<serde_json::Value>,
}

impl LayReq {
    fn apply(&self, mut l: crate::road::Lay) -> Result<crate::road::Lay, String> {
        if self.reset == Some(true) {
            l = Default::default();
        }
        let tri = |v: &serde_json::Value| match v {
            serde_json::Value::Bool(b) => Ok(Some(*b)),
            serde_json::Value::String(s) if s == "auto" => Ok(None),
            _ => Err("fit и along: true, false или \"auto\"".to_string()),
        };
        let fin = |x: f64| if x.is_finite() { Ok(x) } else { Err("число не годится".to_string()) };
        if let Some(x) = self.size_along {
            l.size[0] = fin(x)?;
        }
        if let Some(x) = self.size_across {
            l.size[1] = fin(x)?;
        }
        if let Some(x) = self.turn {
            l.turn = fin(x)?;
        }
        if let Some(x) = self.shift_along {
            l.shift[0] = fin(x)?;
        }
        if let Some(x) = self.shift_across {
            l.shift[1] = fin(x)?;
        }
        if let Some(v) = &self.fit {
            l.fit = tri(v)?;
        }
        if let Some(v) = &self.along {
            l.along = tri(v)?;
        }
        Ok(l.clamped())
    }
}

/// The right side becomes its own, starting as a copy of the left one.
fn sides_apart(s: &mut Spec) {
    if s.more.right.is_some() {
        return;
    }
    s.more.right = Some(s.edge);
    s.more.rim[1] = s.more.rim[0];
    if let Some(m) = s.mats.get("edge").cloned() {
        s.mats.insert("edge_r".into(), m);
    }
    let l = s.more.lay("edge");
    s.more.set_lay("edge_r", l);
}

/// A road's settings from a `make` or `set` request, all but its points and width: surface, sides, sizes,
/// materials and textures. What a road does not have is refused.
fn set_road(s: &mut Spec, r: &ShapeReq) -> Result<(), String> {
    use crate::road::{EASE, EDGES, KERB_RISE, LIFT_RANGE, RIM_WIDTH, SHOULDER_DROP};
    if r.depth.is_some() || r.bank.is_some() || r.level.is_some() || r.closed == Some(true) {
        return Err("у дороги нет глубины, берега, уровня и замкнутого контура".into());
    }
    if r.band.is_some() || r.band_id.is_some() || r.gap.is_some() || r.rise.is_some() || r.left.is_some() {
        return Err("настройки полосы меняет band_set".into());
    }
    if let Some(m) = r.mat {
        s.mat = m.min(crate::road::SURFACES.len() - 1);
        s.mats.remove("road");
    }
    if let Some(x) = r.lift.filter(|x| x.is_finite()) {
        s.more.lift = x.clamp(*LIFT_RANGE.start(), *LIFT_RANGE.end());
    }
    if let Some(x) = r.ease.filter(|x| x.is_finite()) {
        s.more.ease = (x > 0.0).then(|| x.clamp(*EASE.start(), *EASE.end()));
    }
    match r.same {
        Some(true) => {
            s.more.right = None;
            s.mats.remove("edge_r");
            s.more.rim[1] = Default::default();
            s.more.lay.remove("edge_r");
        }
        Some(false) => sides_apart(s),
        None => {}
    }
    let side = r.side.as_deref().unwrap_or("both");
    if !matches!(side, "left" | "right" | "both") {
        return Err("side: left, right или both".into());
    }
    if side != "both" && (r.edge.is_some() || r.edge_width.is_some() || r.edge_height.is_some()) {
        sides_apart(s);
    }
    let apart = s.more.right.is_some();
    // the sides a size or kind goes to: 0 left (or both alike), 1 right
    let to: &[usize] = match side {
        "left" => &[0],
        "right" => &[1],
        _ if apart => &[0, 1],
        _ => &[0],
    };
    for &k in to {
        let kind = if k == 1 { s.more.right.unwrap_or(s.edge) } else { s.edge };
        if let Some(e) = r.edge {
            let e = e.min(EDGES.len() - 1);
            if e != kind {
                // a kerb's height and a shoulder's drop are different things, and their widths differ too
                s.more.rim[k] = Default::default();
            }
            if k == 1 {
                s.more.right = Some(e);
            } else {
                s.edge = e;
            }
        }
        let kind = if k == 1 { s.more.right.unwrap_or(s.edge) } else { s.edge };
        if let Some(w) = r.edge_width.filter(|x| x.is_finite()) {
            s.more.rim[k].width = Some(w.clamp(*RIM_WIDTH.start(), *RIM_WIDTH.end()).round());
        }
        if let Some(h) = r.edge_height.filter(|x| x.is_finite()) {
            let range = if EDGES[kind].rise > 0.0 { KERB_RISE } else { SHOULDER_DROP };
            s.more.rim[k].height = Some(h.clamp(*range.start(), *range.end()).round());
        }
    }
    if let Some(part) = r.part.as_deref() {
        if !matches!(part, "road" | "edge" | "edge_r") {
            return Err(format!("нет такой части «{part}»"));
        }
        if r.material.is_none() && r.lay.is_none() {
            return Err("для части нужен material или lay".into());
        }
        if part == "edge_r" {
            sides_apart(s);
        }
        if let Some(m) = &r.material {
            set_part(&mut s.mats, part, m)?;
        }
    } else if r.material.is_some() {
        return Err("material без part: road, edge или edge_r".into());
    }
    if let Some(l) = &r.lay {
        let part = r.part.as_deref().unwrap_or("road");
        let new = l.apply(s.more.lay(part))?;
        s.more.set_lay(part, new);
    }
    Ok(())
}

/// A band's settings from a `band_add` or `band_set` request; what a band does not have is refused.
fn set_band(b: &mut crate::road::Band, r: &ShapeReq) -> Result<(), String> {
    use crate::road::{BAND_GAP, BAND_RISE, BAND_WIDTH};
    if r.edge.is_some() || r.mat.is_some() || r.lift.is_some() || r.ease.is_some() || r.same.is_some() || r.side.is_some() || r.edge_width.is_some() || r.edge_height.is_some() || r.part.is_some() || r.depth.is_some() || r.bank.is_some() || r.level.is_some() {
        return Err("у полосы есть только left, width, rise, gap, material и lay".into());
    }
    let fin = |x: Option<f64>| x.filter(|x| x.is_finite());
    if let Some(w) = fin(r.width) {
        b.width = w.clamp(*BAND_WIDTH.start(), *BAND_WIDTH.end()).round();
    }
    if let Some(x) = fin(r.rise) {
        b.rise = x.clamp(*BAND_RISE.start(), *BAND_RISE.end()).round();
    }
    if let Some(l) = r.left {
        b.left = l;
    }
    if let Some(g) = fin(r.gap) {
        b.gap = g.clamp(*BAND_GAP.start(), *BAND_GAP.end()).round();
    }
    if let Some(l) = &r.lay {
        b.lay = l.apply(b.lay)?;
    }
    if let Some(m) = &r.material {
        let m = m.trim();
        if m.contains('"') {
            return Err("в имени материала не может быть кавычек".into());
        }
        b.mat = (!m.is_empty()).then(|| crate::vfs::normalize(m).to_uppercase());
        if let Some(m) = b.mat.as_deref().filter(|m| !crate::road::EDGE_MATS.iter().any(|e| e.1.eq_ignore_ascii_case(m))) {
            crate::road::remember(m);
        }
    }
    Ok(())
}

/// The selected road or water as the map has it now, not as the selection read it: two changes in one frame each
/// start from what the one before left.
fn selected_now(world: &World, r: &ShapeReq) -> Result<(u64, Spec), String> {
    let rec = world.resource::<ShapeDraw>().sel.as_ref().map(|x| x.0).ok_or("ничего не выбрано")?;
    if r.rec.is_some_and(|x| x != rec) {
        return Err("выбрана другая дорога или вода".into());
    }
    let s = world.resource::<Editor>().doc.get(rec).and_then(parse).ok_or("этой вещи уже нет в карте")?.0;
    Ok((rec, s))
}

/// A lay for the control port: what was set, and the sizes it comes to on the part.
fn lay_json(l: &crate::road::Lay) -> serde_json::Value {
    json!({"size_along": l.size[0], "size_across": l.size[1], "turn": l.turn, "shift_along": l.shift[0], "shift_across": l.shift[1], "fit": l.fit, "along": l.along})
}

/// A road's settings for the control port, the effective ones of every part included.
pub fn road_json(s: &Spec) -> serde_json::Value {
    let c = s.road();
    let side = |right: bool| {
        c.side(right).map(|x| json!({"kind": x.kind, "width": x.width, "rise": x.rise, "mat": c.side_mat(&x), "own": x.mat, "part": x.part, "lay": lay_json(&x.lay)}))
    };
    let (mat, fit, along) = c.surface_look();
    json!({
        "lift": s.more.lift, "ease": s.more.ease, "same": c.same(), "edge": s.edge, "right": s.more.right.unwrap_or(s.edge),
        "surface": {"mat": mat, "fit": fit, "along": along, "lay": lay_json(&s.more.lay("road"))},
        "left": side(false), "right_side": side(true),
        "bands": s.bands.iter().map(|b| json!({"id": b.id, "left": b.left, "width": b.width, "rise": b.rise, "gap": b.gap, "mat": b.mat, "lay": lay_json(&b.lay)})).collect::<Vec<_>>(),
        "stale": s.more.stale, "tight": s.more.tight.iter().map(|p| format!("{p:?}")).collect::<Vec<_>>(),
        "parts": s.more.parts.iter().map(|(p, n)| json!([format!("{p:?}"), n])).collect::<Vec<_>>(),
    })
}

#[derive(Default, Reflect, GizmoConfigGroup)]
struct ShapeLines;

pub fn add(app: &mut App) {
    app.insert_gizmo_config(ShapeLines, GizmoConfig { depth_bias: -0.002, line: GizmoLineConfig { width: 2.5, ..default() }, ..default() });
    app.init_resource::<ShapeDraw>().add_systems(Update, (selected, (ghost_plan, labels, draw).chain()));
}

// ---------------------------------------------------------------------------------------------------------------
// the shape in plan

/// The water or patch outline in plan: a band along a line, or a polygon.
pub enum Outline {
    /// `knot`: the sample is one of the clicked points.
    Strip { s: Vec<V3>, half: Vec<f64>, knot: Vec<bool> },
    Area { poly: Vec<[f64; 2]> },
}

impl Outline {
    pub fn of(spec: &Spec) -> Option<Outline> {
        if spec.closed {
            if spec.pts.len() < 3 {
                return None;
            }
            let c = points::curve(&spec.pts, &[], true, STEP * 4.0);
            let mut poly: Vec<[f64; 2]> = c.iter().map(|(p, _)| [p[0], p[1]]).collect();
            if points::area(&poly) < 0.0 {
                poly.reverse();
            }
            (points::area(&poly) > 256.0).then_some(Outline::Area { poly })
        } else {
            if spec.pts.len() < 2 {
                return None;
            }
            let c = points::curve(&spec.pts, &spec.widths, false, STEP);
            let s: Vec<V3> = c.iter().map(|x| x.0).collect();
            // a road's outline takes in its kerbs or shoulders: the ground is levelled under them too
            let edge = if spec.what == What::Road { spec.road().reach() } else { 0.0 };
            let half: Vec<f64> = c.iter().map(|x| x.1.max(16.0) / 2.0 + edge).collect();
            let knot = s.iter().map(|p| spec.pts.iter().any(|q| (q[0] - p[0]).abs() < 1e-6 && (q[1] - p[1]).abs() < 1e-6)).collect();
            Some(Outline::Strip { s, half, knot })
        }
    }

    /// Distance from the outline's edge, positive inside. A river's ends are cut square.
    pub fn signed(&self, x: f64, y: f64) -> f64 {
        match self {
            Outline::Area { poly } => points::signed_poly(poly, x, y),
            Outline::Strip { s, half, .. } => {
                let (d, i) = crate::trail::nearest(s, x, y);
                let mut v = half[i] - d;
                let n = s.len();
                if n >= 2 {
                    let along = |a: V3, b: V3| {
                        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                        let l = (dx * dx + dy * dy).sqrt().max(1e-9);
                        (x - a[0]) * dx / l + (y - a[1]) * dy / l
                    };
                    v = v.min(along(s[0], s[1])).min(along(s[n - 1], s[n - 2]));
                }
                v
            }
        }
    }

    pub fn bbox(&self) -> [f64; 4] {
        let mut b = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        let mut add = |x: f64, y: f64, r: f64| {
            b[0] = b[0].min(x - r);
            b[1] = b[1].min(y - r);
            b[2] = b[2].max(x + r);
            b[3] = b[3].max(y + r);
        };
        match self {
            Outline::Area { poly } => poly.iter().for_each(|p| add(p[0], p[1], 0.0)),
            Outline::Strip { s, half, .. } => s.iter().zip(half).for_each(|(p, h)| add(p[0], p[1], *h)),
        }
        b
    }

    /// Plan area inside the outline.
    pub fn area(&self) -> f64 {
        match self {
            Outline::Area { poly } => points::area(poly).abs(),
            // cells of a 16-unit grid under the band's pieces, each once: a river that comes back closer than
            // its width, or folds on a bend's inside, covers that water once
            Outline::Strip { s, half, .. } => {
                let g = 16.0;
                let n = s.len();
                let side = |i: usize, k: f64| {
                    let (a, b) = (s[i.saturating_sub(1)], s[(i + 1).min(n - 1)]);
                    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                    let l = dx.hypot(dy).max(1e-9);
                    [s[i][0] - dy / l * half[i] * k, s[i][1] + dx / l * half[i] * k]
                };
                let mut cells: std::collections::HashSet<(i64, i64)> = std::collections::HashSet::new();
                for i in 0..n.saturating_sub(1) {
                    let q = [side(i, 1.0), side(i + 1, 1.0), side(i + 1, -1.0), side(i, -1.0)];
                    let lo = |c: usize| q.iter().map(|v| v[c]).fold(f64::MAX, f64::min);
                    let hi = |c: usize| q.iter().map(|v| v[c]).fold(f64::MIN, f64::max);
                    for cy in (lo(1) / g).floor() as i64..=(hi(1) / g).floor() as i64 {
                        for cx in (lo(0) / g).floor() as i64..=(hi(0) / g).floor() as i64 {
                            let (x, y) = ((cx as f64 + 0.5) * g, (cy as f64 + 0.5) * g);
                            let mut inside = false;
                            for k in 0..4 {
                                let (a, b) = (q[k], q[(k + 1) % 4]);
                                if (a[1] > y) != (b[1] > y) && x < a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0]) {
                                    inside = !inside;
                                }
                            }
                            if inside {
                                cells.insert((cx, cy));
                            }
                        }
                    }
                }
                cells.len() as f64 * g * g
            }
        }
    }

    /// Where the ground is probed for the water's level: a river's middle line, a lake's shore.
    fn probes(&self) -> Vec<[f64; 2]> {
        match self {
            Outline::Area { poly } => poly.clone(),
            Outline::Strip { s, .. } => s.iter().map(|p| [p[0], p[1]]).collect(),
        }
    }

    /// The edge `grow` units outside the outline, for the preview.
    fn edges(&self, grow: f64) -> Vec<Vec<[f64; 2]>> {
        match self {
            Outline::Area { poly } => {
                let mut p = grown(poly, grow);
                p.push(p[0]);
                vec![p]
            }
            Outline::Strip { s, half, .. } => {
                let (l, r) = sides(s, half, grow);
                let mut ring = l.clone();
                ring.extend(r.iter().rev());
                ring.push(l[0]);
                vec![ring]
            }
        }
    }

    /// Convex pieces covering the outline grown by `grow`, corners on whole units.
    pub fn pieces(&self, grow: f64) -> Vec<Vec<[f64; 2]>> {
        let r = |p: [f64; 2]| [p[0].round(), p[1].round()];
        match self {
            Outline::Area { poly } => {
                let g: Vec<[f64; 2]> = grown(poly, grow).into_iter().map(r).collect();
                points::convex_pieces(&g)
            }
            Outline::Strip { s, half, knot } => {
                // a piece every PIECE along, and one ends at every clicked point: moving a point then leaves
                // the pieces of the far stretches as they were
                let mut keep = vec![0usize];
                let mut run = 0.0;
                for i in 1..s.len() {
                    run += ((s[i][0] - s[i - 1][0]).powi(2) + (s[i][1] - s[i - 1][1]).powi(2)).sqrt();
                    if run >= PIECE || knot[i] || i + 1 == s.len() {
                        keep.push(i);
                        run = 0.0;
                    }
                }
                let (l, rr) = sides(s, half, grow);
                let mut out = Vec::new();
                for w in keep.windows(2) {
                    let (a, b) = (w[0], w[1]);
                    let quad = vec![r(rr[a]), r(rr[b]), r(l[b]), r(l[a])];
                    if points::convex(&quad) {
                        out.push(quad);
                        continue;
                    }
                    // a tight bend folds the inner side: the quad goes in as triangles of both diagonals, so the
                    // water still covers it (overlapping water brushes are fine for the compiler)
                    for t in [vec![quad[0], quad[1], quad[2]], vec![quad[0], quad[2], quad[3]], vec![quad[0], quad[1], quad[3]], vec![quad[1], quad[2], quad[3]]] {
                        if points::convex(&t) && points::area(&t).abs() > 64.0 && out.len() < 4096 && !out.iter().any(|o: &Vec<[f64; 2]>| o == &t) {
                            out.push(t);
                        }
                    }
                }
                out
            }
        }
    }
}

/// The two edges of a band `grow` units wider than its half widths; the ends pushed out by `grow` too.
fn sides(s: &[V3], half: &[f64], grow: f64) -> (Vec<[f64; 2]>, Vec<[f64; 2]>) {
    let n = s.len();
    let (mut l, mut r) = (Vec::with_capacity(n), Vec::with_capacity(n));
    for i in 0..n {
        let (a, b) = (s[i.saturating_sub(1)], s[(i + 1).min(n - 1)]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len = (dx * dx + dy * dy).sqrt().max(1e-9);
        let (tx, ty) = (dx / len, dy / len);
        let h = half[i] + grow;
        let mut p = [s[i][0], s[i][1]];
        if i == 0 {
            p = [p[0] - tx * grow, p[1] - ty * grow];
        } else if i + 1 == n {
            p = [p[0] + tx * grow, p[1] + ty * grow];
        }
        l.push([p[0] - ty * h, p[1] + tx * h]);
        r.push([p[0] + ty * h, p[1] - tx * h]);
    }
    (l, r)
}

/// A counter-clockwise polygon pushed out by `d` along its corners' bisectors; the polygon itself when that
/// folds it.
fn grown(poly: &[[f64; 2]], d: f64) -> Vec<[f64; 2]> {
    let n = poly.len();
    if d <= 0.0 || n < 3 {
        return poly.to_vec();
    }
    let out: Vec<[f64; 2]> = (0..n)
        .map(|i| {
            let (a, b, c) = (poly[(i + n - 1) % n], poly[i], poly[(i + 1) % n]);
            let e = |p: [f64; 2], q: [f64; 2]| {
                let (dx, dy) = (q[0] - p[0], q[1] - p[1]);
                let l = (dx * dx + dy * dy).sqrt().max(1e-9);
                [dy / l, -dx / l]
            };
            let (n1, n2) = (e(a, b), e(b, c));
            let m = [n1[0] + n2[0], n1[1] + n2[1]];
            let ml = (m[0] * m[0] + m[1] * m[1]).sqrt().max(1e-9);
            let cos = ((m[0] * n1[0] + m[1] * n1[1]) / ml).max(0.5);
            [b[0] + m[0] / ml * d / cos, b[1] + m[1] / ml * d / cos]
        })
        .collect();
    // pushed out, a simple polygon only grows: a smaller one has folded somewhere
    if points::area(&out) > points::area(poly) && simple(&out) { out } else { poly.to_vec() }
}

fn simple(p: &[[f64; 2]]) -> bool {
    let n = p.len();
    let x = |a: [f64; 2], b: [f64; 2], c: [f64; 2]| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    for i in 0..n {
        for j in i + 2..n {
            if i == 0 && j == n - 1 {
                continue;
            }
            let (a, b, c, d) = (p[i], p[(i + 1) % n], p[j], p[(j + 1) % n]);
            if x(a, b, c) * x(a, b, d) < 0.0 && x(c, d, a) * x(c, d, b) < 0.0 {
                return false;
            }
        }
    }
    true
}

fn smooth(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

// ---------------------------------------------------------------------------------------------------------------
// the record on the info_null

fn put_long(e: &mut Ent, key: &str, v: &str) {
    let mut k = 1;
    let mut rest = v;
    loop {
        let cut = if rest.len() <= VALUE_MAX { rest.len() } else { rest[..VALUE_MAX].rfind(';').map_or(VALUE_MAX, |c| c + 1) };
        let name = if k == 1 { key.to_string() } else { format!("{key}_{k}") };
        e.set(&name, &rest[..cut]);
        rest = &rest[cut..];
        k += 1;
        if rest.is_empty() {
            break;
        }
    }
    // a shorter list leaves no tail from a longer one
    while e.get(&format!("{key}_{k}")).is_some() {
        e.remove(&format!("{key}_{k}"));
        k += 1;
    }
}

fn get_long(e: &Ent, key: &str) -> String {
    let mut v = e.get(key).unwrap_or("").to_string();
    let mut k = 2;
    while let Some(x) = e.get(&format!("{key}_{k}")) {
        v.push_str(x);
        k += 1;
    }
    v
}

fn fmt(v: f64) -> String {
    crate::doc::fmt_num((v * 10.0).round() as f32 / 10.0)
}

pub fn record(spec: &Spec, ids: &[u64], level: f64, margin: f64, origin: V3) -> Ent {
    let mut e = Ent { kv: vec![("classname".into(), "info_null".into())], subs: String::new() };
    e.set("origin", format!("{} {} {}", fmt(origin[0]), fmt(origin[1]), fmt(origin[2])));
    let mut head = format!(
        "{} closed={} depth={} bank={} level={} auto={} margin={}",
        spec.what.code(),
        spec.closed as u8,
        fmt(spec.depth),
        spec.bank,
        fmt(level),
        spec.level.is_none() as u8,
        fmt(margin)
    );
    if spec.what == What::Road {
        head.push_str(&format!(" mat={} edge={}", spec.mat, spec.edge));
    }
    e.set(KEY, head);
    let pts: Vec<String> = spec.pts.iter().zip(&spec.widths).map(|(p, w)| format!("{} {} {} {};", fmt(p[0]), fmt(p[1]), fmt(p[2]), fmt(*w))).collect();
    put_long(&mut e, PTS_KEY, &pts.concat());
    let ids = ids.iter().map(|i| format!("{i};")).collect::<String>();
    put_long(&mut e, IDS_KEY, &ids);
    if !spec.mats.is_empty() {
        e.set(MATS_KEY, mats_text(&spec.mats));
    }
    if !spec.bands.is_empty() {
        e.set(BANDS_KEY, crate::road::bands_text(&spec.bands));
    }
    if spec.what == What::Road {
        let more = crate::road::more_text(&spec.more, &spec.bands, &ids);
        if !more.is_empty() {
            put_long(&mut e, ROAD_KEY, &more);
        }
    }
    e
}

/// The pieces a record of road or water lists.
fn ids_of(e: &Ent) -> Vec<u64> {
    get_long(e, IDS_KEY).split(';').filter_map(|x| x.trim().parse().ok()).collect()
}

/// Whether `e` is the record of a road or water.
pub fn is_record(e: &Ent) -> bool {
    e.get(KEY).is_some()
}

/// The records all of whose pieces are among `brushes`, and so go with them when they are copied.
pub fn records_within(doc: &crate::doc::Doc, brushes: &HashSet<u64>) -> Vec<u64> {
    doc.points()
        .filter(|(_, e)| is_record(e))
        .filter_map(|(rid, e)| {
            let ids = ids_of(e);
            (!ids.is_empty() && ids.iter().all(|i| brushes.contains(i))).then_some(rid)
        })
        .collect()
}

/// A record moved with its pieces: its points, and the water's level, go where the pieces went.
pub fn carry_record(e: &mut Ent, m: &crate::brushedit::Rigid) {
    if !is_record(e) {
        return;
    }
    let pts: String = get_long(e, PTS_KEY)
        .split(';')
        .filter(|s| !s.trim().is_empty())
        .map(|p| {
            let v: Vec<f64> = p.split_whitespace().filter_map(|x| x.parse().ok()).collect();
            if v.len() < 3 {
                return format!("{p};");
            }
            let q = m.point([v[0], v[1], v[2]]);
            format!("{} {} {} {};", fmt(q[0]), fmt(q[1]), fmt(q[2]), fmt(v.get(3).copied().unwrap_or(0.0)))
        })
        .collect();
    put_long(e, PTS_KEY, &pts);
    if let Some(head) = e.get(KEY).map(str::to_string) {
        let head: Vec<String> = head
            .split_whitespace()
            .map(|t| match t.strip_prefix("level=").and_then(|v| v.parse::<f64>().ok()) {
                Some(z) => format!("level={}", fmt(m.point([0.0, 0.0, z])[2])),
                None => t.to_string(),
            })
            .collect();
        e.set(KEY, head.join(" "));
    }
}

/// A copied record pointed at the copies of its pieces (`map`: piece → its copy). False when some piece was not
/// copied: the copy is then plain blocks and the record is not wanted.
pub fn renumber_record(e: &mut Ent, map: &HashMap<u64, u64>) -> bool {
    if !is_record(e) {
        return true;
    }
    let Some(new) = ids_of(e).iter().map(|i| map.get(i).copied()).collect::<Option<Vec<u64>>>().filter(|v| !v.is_empty()) else {
        return false;
    };
    let text: String = new.iter().map(|i| format!("{i};")).collect();
    put_long(e, IDS_KEY, &text);
    let more = get_long(e, ROAD_KEY);
    if !more.is_empty() {
        let fixed: String = more
            .split(';')
            .filter(|x| !x.trim().is_empty())
            .map(|x| if x.trim().starts_with("ids=") { format!("ids={};", crate::road::ids_mark(&text)) } else { format!("{x};") })
            .collect();
        put_long(e, ROAD_KEY, &fixed);
    }
    true
}

fn mats_text(m: &BTreeMap<String, String>) -> String {
    m.iter().map(|(k, v)| format!("{k}={}", crate::road::enc(v))).collect::<Vec<_>>().join(";")
}

/// Farther than this from the map's middle a point is no place in a map.
const COORD_MAX: f64 = 32768.0;
/// Longer than every point across the whole map and back: no road or water of a real map is.
const LINE_MAX: f64 = 3_000_000.0;

/// The points and widths make a thing that fits in a map: asked before it is laid, not when a map's record is read.
pub fn sane(s: &Spec) -> Result<(), String> {
    if s.pts.iter().flatten().any(|x| !x.is_finite() || x.abs() > COORD_MAX) {
        return Err("Точка лежит далеко за пределами карты".into());
    }
    if s.widths.iter().any(|w| !w.is_finite() || *w < 0.0 || *w > 8192.0) {
        return Err("Ширина не годится".into());
    }
    let n = s.pts.len();
    let ring = if s.closed && n > 2 { 1 } else { 0 };
    let length: f64 = (0..n.saturating_sub(1) + ring).map(|i| {
        let (a, b) = (s.pts[i], s.pts[(i + 1) % n]);
        ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt()
    }).sum();
    if length > LINE_MAX {
        return Err(format!("Линия слишком длинная: {} м, больше {} м не бывает", (length / crate::tools::UNITS_PER_M as f64).round(), (LINE_MAX / crate::tools::UNITS_PER_M as f64).round()));
    }
    Ok(())
}

/// A rebuilt record takes the fresh one's own materials, or loses the key when there are none.
fn keep_mats(keep: &mut Ent, fresh: &Ent) {
    for k in [MATS_KEY, BANDS_KEY] {
        match fresh.get(k) {
            Some(v) => keep.set(k, v),
            None => keep.remove(k),
        }
    }
    let more = get_long(fresh, ROAD_KEY);
    if more.is_empty() {
        keep.remove(ROAD_KEY);
        let mut k = 2;
        while keep.get(&format!("{ROAD_KEY}_{k}")).is_some() {
            keep.remove(&format!("{ROAD_KEY}_{k}"));
            k += 1;
        }
    } else {
        put_long(keep, ROAD_KEY, &more);
    }
}

/// (spec, ids, level the thing was made at, margin) from a record.
pub fn parse(e: &Ent) -> Option<(Spec, Vec<u64>, f64, f64)> {
    let head = e.get(KEY)?;
    let mut it = head.split_whitespace();
    let what = match it.next()? {
        "water" => What::Water,
        "flat" => What::Flat,
        "road" => What::Road,
        _ => return None,
    };
    let kv: HashMap<&str, f64> = it.filter_map(|t| t.split_once('=')).filter_map(|(k, v)| Some((k, v.parse().ok()?))).collect();
    let mut pts = Vec::new();
    let mut widths = Vec::new();
    for p in get_long(e, PTS_KEY).split(';').filter(|s| !s.trim().is_empty()) {
        let v: Vec<f64> = p.split_whitespace().filter_map(|x| x.parse().ok()).collect();
        if v.len() < 3 {
            return None;
        }
        pts.push([v[0], v[1], v[2]]);
        widths.push(v.get(3).copied().unwrap_or(0.0));
    }
    let ids: Vec<u64> = get_long(e, IDS_KEY).split(';').filter_map(|x| x.trim().parse().ok()).collect();
    let level = *kv.get("level")?;
    let spec = Spec {
        what,
        pts,
        widths,
        closed: kv.get("closed").copied().unwrap_or(0.0) > 0.5,
        depth: kv.get("depth").copied().unwrap_or(96.0),
        bank: kv.get("bank").copied().unwrap_or(1.0) as usize,
        level: (kv.get("auto").copied().unwrap_or(1.0) < 0.5).then_some(level),
        mat: (kv.get("mat").copied().unwrap_or(0.0) as usize).min(crate::road::SURFACES.len() - 1),
        edge: (kv.get("edge").copied().unwrap_or(0.0) as usize).min(crate::road::EDGES.len() - 1),
        mats: e
            .get(MATS_KEY)
            .unwrap_or_default()
            .split(';')
            .filter_map(|x| x.split_once('='))
            .filter(|(k, v)| matches!(*k, "road" | "edge" | "edge_r" | "bank") && !v.trim().is_empty())
            .map(|(k, v)| (k.to_string(), crate::road::dec(v.trim())))
            .collect(),
        bands: Vec::new(),
        more: Default::default(),
    };
    let mut spec = spec;
    if spec.pts.iter().flatten().chain(spec.widths.iter()).any(|x| !x.is_finite()) {
        return None;
    }
    if what == What::Road {
        spec.bands = crate::road::parse_bands(e.get(BANDS_KEY).unwrap_or_default());
        spec.more = crate::road::parse_more(&get_long(e, ROAD_KEY), &mut spec.bands, &get_long(e, IDS_KEY));
        // an editor that knew no right side wrote its material away with the settings
        if spec.more.stale {
            spec.mats.remove("edge_r");
        }
    }
    Some((spec, ids, level, kv.get("margin").copied().unwrap_or(64.0)))
}

/// The map text for the compilers: the records are the editor's own and stay out of the game.
pub fn strip_records(text: &str) -> String {
    if !text.contains(KEY) {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut block = String::new();
    let mut inside = false;
    let mut depth = 0i32;
    for line in text.split_inclusive('\n') {
        let bare = line.trim_end_matches(['\r', '\n']);
        if !inside && bare == "entity" {
            inside = true;
            depth = 0;
            block.clear();
        }
        if inside {
            block.push_str(line);
            match bare.trim() {
                "{" => depth += 1,
                "}" => depth -= 1,
                _ => {}
            }
            if bare.trim() == "}" && depth == 0 {
                inside = false;
                if !block.contains(&format!("\"{KEY}\"")) {
                    out.push_str(&block);
                }
            }
        } else {
            out.push_str(line);
        }
    }
    if inside {
        out.push_str(&block);
    }
    out
}

/// A body of water made by points, as the water card shows it.
#[derive(Clone, Debug, PartialEq)]
pub struct CardInfo {
    /// The body's record in the map.
    pub rec: u64,
    pub closed: bool,
    pub points: usize,
    /// Along the line for a river, round the shore for a lake.
    pub length: f64,
    pub width: f64,
    pub depth: f64,
    pub bank: usize,
    pub level: f64,
    /// The ground paint of its bank and bed when it was given one.
    pub paint: Option<String>,
}

pub fn card_info(ed: &Editor, id: u64) -> Option<CardInfo> {
    let (rid, s, _) = record_of(ed, id)?;
    let level = ed.doc.get(rid).and_then(parse).map(|(_, _, l, _)| l)?;
    if s.what != What::Water {
        return None;
    }
    let c = points::curve(&s.pts, &s.widths, s.closed, 32.0);
    let mut length: f64 = c.windows(2).map(|w| ((w[1].0[0] - w[0].0[0]).powi(2) + (w[1].0[1] - w[0].0[1]).powi(2)).sqrt()).sum();
    if s.closed && c.len() > 2 {
        let (a, b) = (c[c.len() - 1].0, c[0].0);
        length += ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
    }
    let width = s.widths.iter().sum::<f64>() / s.widths.len().max(1) as f64;
    Some(CardInfo { rec: rid, closed: s.closed, points: s.pts.len(), length, width, depth: s.depth, bank: s.bank, level, paint: s.mats.get("bank").cloned() })
}

/// The record whose thing includes brush `id` or which is `id` itself.
pub fn record_of(ed: &Editor, id: u64) -> Option<(u64, Spec, Vec<u64>)> {
    if let Some(e) = ed.doc.get(id).filter(|e| e.get(KEY).is_some()) {
        return parse(e).map(|(s, ids, _, _)| (id, s, ids));
    }
    let key = format!("{id};");
    ed.doc.points().filter(|(_, e)| e.get(KEY).is_some()).find(|(_, e)| {
        let v = get_long(e, IDS_KEY);
        v.starts_with(&key) || v.contains(&format!(";{key}"))
    }).and_then(|(rid, e)| parse(e).map(|(s, ids, _, _)| (rid, s, ids)))
}

// ---------------------------------------------------------------------------------------------------------------
// making it

/// Horizontal distance between neighbouring vertices of a face.
fn spacing(p: &crate::terrain::Patch) -> f64 {
    let n = p.n.max(2);
    let (a, b) = (p.pos[0], p.pos[n - 1]);
    ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt() / (n - 1) as f64
}

/// The level the water takes from the ground: under the lowest ground along the probes.
fn ground_level(t: &Terrain, o: &Outline, near: f64) -> Option<f64> {
    o.probes().iter().filter_map(|p| t.height_at(p[0], p[1], near)).fold(None, |m: Option<f64>, z| Some(m.map_or(z, |m| m.min(z)))).map(|z| (z - SINK).round())
}

/// The mean ground height inside an outline (a level patch's default).
fn mean_level(t: &Terrain, o: &Outline, near: f64) -> Option<f64> {
    let b = o.bbox();
    let g = ((b[2] - b[0]).max(b[3] - b[1]) / 24.0).max(16.0);
    let (mut s, mut n) = (0.0, 0usize);
    let mut y = b[1] + g / 2.0;
    while y < b[3] {
        let mut x = b[0] + g / 2.0;
        while x < b[2] {
            if o.signed(x, y) > 0.0 {
                if let Some(z) = t.height_at(x, y, near) {
                    s += z;
                    n += 1;
                }
            }
            x += g;
        }
        y += g;
    }
    (n > 0).then(|| (s / n as f64).round())
}

/// Things standing where the water or the levelled patch goes: they are left as they are and named. Blocks in
/// `skip` and those whose top is no higher than `floor` (what a road lies on) do not count.
fn crossing(world: &World, o: &Outline, reach: f64, z0: f64, z1: f64, skip: &[u64], floor: f64) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let b = o.bbox();
    let near = |x: f64, y: f64| x > b[0] - reach && x < b[2] + reach && y > b[1] - reach && y < b[3] + reach && o.signed(x, y) > -reach;
    let ed = world.resource::<Editor>();
    for (_, e) in ed.doc.points() {
        let c = e.class();
        if e.get(KEY).is_some() || c.starts_with("light") || c == "info_null" || c.starts_with("env_") || c.starts_with("info_") {
            continue;
        }
        let Some(o) = e.get("origin").map(|s| s.split_whitespace().filter_map(|v| v.parse::<f64>().ok()).collect::<Vec<_>>()).filter(|v| v.len() == 3) else { continue };
        if o[2] > z0 - 64.0 && o[2] < z1 + 256.0 && near(o[0], o[1]) {
            let n = e.get("model").map_or(c.to_string(), |m| m.rsplit('/').next().unwrap_or(m).trim_end_matches(".mdl").to_string());
            names.push(n);
        }
    }
    let br = world.resource::<Brushes>();
    let mut blocks = 0;
    for (id, i) in &br.info {
        let g = &i.geo;
        if g.water || g.disp || g.tools || br.hidden.contains(id) || g.hi[2] < z0 - 64.0 || g.lo[2] > z1 + 256.0 || g.hi[2] <= floor || skip.contains(id) {
            continue;
        }
        let c = [(g.lo[0] + g.hi[0]) / 2.0, (g.lo[1] + g.hi[1]) / 2.0];
        if [c, [g.lo[0], g.lo[1]], [g.hi[0], g.hi[1]], [g.lo[0], g.hi[1]], [g.hi[0], g.lo[1]]].iter().any(|p| near(p[0], p[1])) {
            blocks += 1;
        }
    }
    if blocks > 0 {
        names.push(crate::names::count(blocks, "блок", "блока", "блоков"));
    }
    names
}

fn crossing_words(what: &str, names: &[String]) -> Option<String> {
    if names.is_empty() {
        return None;
    }
    let mut uniq: Vec<&String> = names.iter().collect();
    uniq.sort();
    uniq.dedup();
    let list: Vec<&str> = uniq.iter().take(4).map(|s| s.as_str()).collect();
    Some(format!(
        "{what} проходит через {}: {}{}. Они остались на месте — передвиньте их или уберите сами.",
        crate::names::count(names.len(), "вещь", "вещи", "вещей"),
        list.join(", "),
        if uniq.len() > 4 { "…" } else { "" }
    ))
}

/// A convex prism from `z0` to `z1` over a counter-clockwise polygon: `top` on top, nodraw on the rest.
pub fn prism_text(sid: u64, side_ids: &[u64], poly: &[[f64; 2]], z0: f64, z1: f64, top: &str, nl: &str) -> String {
    let f = |v: f64| crate::doc::fmt_num(v as f32);
    let n = poly.len();
    let mut sides: Vec<(String, &str, &str, &str)> = Vec::new();
    // the plane's normal is (p3 − p1) × (p2 − p1): the top's points go clockwise seen from above
    let (a, b, c) = (poly[0], poly[1], poly[2]);
    sides.push((format!("({} {} {}) ({} {} {}) ({} {} {})", f(a[0]), f(a[1]), f(z1), f(c[0]), f(c[1]), f(z1), f(b[0]), f(b[1]), f(z1)), top, "[1 0 0 0] 0.25", "[0 -1 0 0] 0.25"));
    sides.push((format!("({} {} {}) ({} {} {}) ({} {} {})", f(a[0]), f(a[1]), f(z0), f(b[0]), f(b[1]), f(z0), f(c[0]), f(c[1]), f(z0)), "TOOLS/TOOLSNODRAW", "[1 0 0 0] 0.25", "[0 -1 0 0] 0.25"));
    for i in 0..n {
        let (p, q) = (poly[i], poly[(i + 1) % n]);
        let along_x = (q[0] - p[0]).abs() >= (q[1] - p[1]).abs();
        sides.push((
            format!("({} {} {}) ({} {} {}) ({} {} {})", f(p[0]), f(p[1]), f(z1), f(q[0]), f(q[1]), f(z1), f(q[0]), f(q[1]), f(z0)),
            "TOOLS/TOOLSNODRAW",
            if along_x { "[1 0 0 0] 0.25" } else { "[0 1 0 0] 0.25" },
            "[0 0 -1 0] 0.25",
        ));
    }
    let mut t = format!("\tsolid{nl}\t{{{nl}\t\t\"id\" \"{sid}\"{nl}");
    for ((plane, mat, u, v), id) in sides.iter().zip(side_ids) {
        t.push_str(&format!(
            "\t\tside{nl}\t\t{{{nl}\t\t\t\"id\" \"{id}\"{nl}\t\t\t\"plane\" \"{plane}\"{nl}\t\t\t\"material\" \"{mat}\"{nl}\t\t\t\"uaxis\" \"{u}\"{nl}\t\t\t\"vaxis\" \"{v}\"{nl}\t\t\t\"rotation\" \"0\"{nl}\t\t\t\"lightmapscale\" \"16\"{nl}\t\t\t\"smoothing_groups\" \"0\"{nl}\t\t}}{nl}"
        ));
    }
    t.push_str(&format!("\t}}{nl}"));
    t
}

/// The bank texture: the least green the ground's blends offer (mud, sand, gravel), the darkest on a tie.
fn bank_swatch(pal: &Palette) -> Option<String> {
    let green = |s: &crate::paint::Swatch| s.rgb[1] - (s.rgb[0] + s.rgb[2]) / 2.0;
    let dark = |s: &crate::paint::Swatch| s.rgb.iter().sum::<f32>();
    pal.paired().min_by(|a, b| green(a).total_cmp(&green(b)).then(dark(a).total_cmp(&dark(b)))).map(|s| s.tex.clone())
}

#[derive(Default)]
struct Ground {
    moved: usize,
    painted: usize,
    bottom: Option<f64>,
    level: f64,
    margin: f64,
    note: Option<String>,
    /// Heights the ground had before this build moved it, by (brush, side, vertex): the record keeps the
    /// earliest of them, so a rebuild can put the ground back.
    origin: Orig,
    /// Milliseconds from the start at each stage, for the report.
    times: Vec<(&'static str, u64)>,
    /// A road: the ground's height under each sample of its middle line once levelled, and whether that
    /// ground is terrain.
    profile: Vec<Option<f64>>,
    soft: Vec<bool>,
    /// A road on terrain: the cross-sections the ground was levelled to.
    stations: Vec<crate::road::Station>,
    /// The ground squares' brushes as this build shaped them, written with the thing in one step; the terrain
    /// already has them, so a build that fails reads them back from the map (`squares`).
    solids: Vec<(u64, Option<String>, SolidOwner)>,
    squares: Vec<u64>,
    /// Square vertices before the change, for things standing on the ground to follow it once it is written.
    before: HashMap<usize, Vec<V3>>,
}

impl Ground {
    /// The terrain as the map has it again: the build did not go through.
    fn undo(&self, world: &mut World) {
        if !self.squares.is_empty() {
            crate::terrain::changed(world, &self.squares);
        }
    }

    /// Written: what stood on the ground follows it, in the same step.
    fn follow(&self, world: &mut World, id: u64, label: &str) {
        if !self.before.is_empty() && world.resource::<crate::ui::UiState>().terrain.follow {
            crate::sculpt::follow_ground(world, &self.before, Some(id), label);
        }
    }
}

/// A terrain vertex: (brush, side, power, index).
type Vkey = (u64, usize, u32, usize);

/// The ground a record found before it was first built: heights per vertex, material and blend per patch.
#[derive(Default, Clone)]
pub struct Orig {
    z: HashMap<Vkey, f64>,
    paint: HashMap<(u64, usize, u32), (String, Vec<f64>)>,
    /// Material and blend each build left on the patches it painted (undo can bring back any of them): a patch
    /// showing none of them, nor its original, was repainted by hand, and a rebuild leaves it as it is.
    wrote: HashMap<(u64, usize, u32), Vec<(String, Vec<f64>)>>,
    /// Patches repainted by hand after a build: from then on the thing neither paints nor restores them.
    theirs: BTreeSet<(u64, usize, u32)>,
}

/// Shapes (and for water paints) the ground for `spec` at `level`, first putting back what the record's last
/// build changed (`restore`, or for a reopened map the old bed filled to the old bank). The terrain is changed here;
/// the map gets it with the thing, from `Ground::solids`.
/// A road levels the terrain across its width along its middle line; `blocks` is the top of the blocks under
/// each sample of that line (the road lies on them where they stand over the terrain).
#[allow(clippy::too_many_arguments)]
/// The segment of the sampled line `s` nearest (x, y) and how far along it.
fn along(s: &[V3], x: f64, y: f64) -> (usize, f64) {
    let mut best = (f64::MAX, 0, 0.0);
    for i in 0..s.len().saturating_sub(1) {
        let (a, b) = (s[i], s[i + 1]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let f = (((x - a[0]) * dx + (y - a[1]) * dy) / (dx * dx + dy * dy).max(1e-9)).clamp(0.0, 1.0);
        let d = (a[0] + dx * f - x).powi(2) + (a[1] + dy * f - y).powi(2);
        if d < best.0 {
            best = (d, i, f);
        }
    }
    (best.1, best.2)
}

fn shape_ground(world: &mut World, spec: &Spec, o: &Outline, level: Option<f64>, near: f64, restore: Option<(u64, Option<(Outline, f64, f64)>)>, blocks: &[Option<f64>]) -> Ground {
    let water = spec.what == What::Water;
    let road = spec.what == What::Road;
    let mut profile: Vec<Option<f64>> = Vec::new();
    let mut soft: Vec<bool> = Vec::new();
    let mut stations: Vec<crate::road::Station> = Vec::new();
    // a road paints nothing, and the first palette of a session reads every blend material
    if !road {
        crate::paint::build(world);
    }
    let pairs = world.resource::<Palette>().pairs.clone();
    // the bank the thing was given, while the ground still has that paint; otherwise the editor's pick
    let swatch = if water {
        let pal = world.resource::<Palette>();
        spec.mats.get("bank").and_then(|m| pal.swatches.iter().find(|s| s.tex.eq_ignore_ascii_case(m)).map(|s| s.tex.clone())).or_else(|| bank_swatch(pal))
    } else {
        None
    };
    let run = spec.depth * BANKS[spec.bank.min(2)].1;
    let b = o.bbox();
    let known = restore.as_ref().and_then(|(rid, _)| world.resource::<ShapeDraw>().originals.get(rid).cloned());
    let mut before: HashMap<usize, Vec<V3>> = HashMap::new();
    let mut origin = Orig { theirs: known.as_ref().map(|m| m.theirs.clone()).unwrap_or_default(), ..Default::default() };
    // after reopening, the filled old bed stands for the ground that was there
    let mut filled: HashMap<Vkey, f64> = HashMap::new();
    let mut pre_paint: HashMap<usize, (String, Vec<f64>)> = HashMap::new();
    let (mut moved, mut painted) = (0usize, 0usize);
    let mut note = None;
    let mut bottom: Option<f64> = None;
    let mut margin = 32.0;
    let mut found_level = 0.0;
    let clock = std::time::Instant::now();
    let mut times: Vec<(&'static str, u64)> = Vec::new();
    // a level patch's sloped rim is seen from the nearest point of its outline, so it does not run on behind a wall
    let rim_walls = match (spec.what, o) {
        (What::Flat, Outline::Area { poly }) => crate::blockwall::near(world, [b[0] - 1024.0, b[1] - 1024.0], [b[2] + 1024.0, b[3] + 1024.0]).filter(|w| !w.is_empty()).map(|w| (w, poly)),
        _ => None,
    };
    let touched = world.resource_scope(|_, mut t: Mut<Terrain>| {
        let (mut shaped, mut tinted) = (BTreeSet::new(), BTreeSet::new());
        // the ground the last build changed goes back first
        if let Some((_, old)) = &restore {
            match &known {
                Some(map) => {
                    // only patches the old build could have reached
                    let ob = old.as_ref().map(|(oo, _, om)| {
                        let b = oo.bbox();
                        let r = om * 2.0 + 512.0;
                        [b[0] - r, b[1] - r, b[2] + r, b[3] + r]
                    });
                    for (pi, p) in t.patches.iter_mut().enumerate() {
                        if ob.is_some_and(|b| p.hi[0] < b[0] || p.lo[0] > b[2] || p.hi[1] < b[1] || p.lo[1] > b[3]) {
                            continue;
                        }
                        let key = (p.solid, p.side, p.power);
                        if origin.theirs.contains(&key) {
                        } else if repainted(&p.material, &p.alpha, map.paint.get(&key), map.wrote.get(&key)) {
                            origin.theirs.insert(key);
                        } else if let Some((m, a)) = map.paint.get(&key) {
                            if p.material != *m || p.alpha != *a {
                                pre_paint.entry(pi).or_insert_with(|| (p.material.clone(), p.alpha.clone()));
                                origin.paint.insert((p.solid, p.side, p.power), (m.clone(), a.clone()));
                                p.material = m.clone();
                                p.alpha = a.clone();
                                tinted.insert(pi);
                            }
                        }
                        for k in 0..p.pos.len() {
                            if let Some(z) = map.z.get(&(p.solid, p.side, p.power, k)) {
                                if (p.pos[k][2] - z).abs() > 1e-6 {
                                    before.entry(pi).or_insert_with(|| p.pos.clone());
                                    p.set_z(k, *z);
                                    shaped.insert(pi);
                                }
                            }
                        }
                    }
                }
                // a road's old ground is not known after reopening: what it levelled stays level
                None if road => {}
                None => {
                    if let Some((oo, ol, om)) = old {
                        let ob = oo.bbox();
                        for (pi, p) in t.patches.iter_mut().enumerate() {
                            if !p.floor() || p.hi[0] < ob[0] - om || p.lo[0] > ob[2] + om || p.hi[1] < ob[1] - om || p.lo[1] > ob[3] + om {
                                continue;
                            }
                            for k in 0..p.pos.len() {
                                let v = p.pos[k];
                                if (v[2] - ol).abs() < BAND && v[2] < ol + SINK && oo.signed(v[0], v[1]) > -om {
                                    before.entry(pi).or_insert_with(|| p.pos.clone());
                                    p.set_z(k, ol + SINK);
                                    filled.insert((p.solid, p.side, p.power, k), ol + SINK);
                                    shaped.insert(pi);
                                }
                            }
                        }
                    }
                }
            }
        }
        let level = level.or_else(|| match spec.what {
            What::Water => ground_level(&t, o, near),
            What::Flat => mean_level(&t, o, near),
            What::Fence | What::Plants | What::Road => None,
        })
        .or(restore.as_ref().and_then(|r| r.1.as_ref().map(|x| x.1)))
        .unwrap_or(near.round());
        found_level = level;
        let sp = t.patches.iter().filter(|p| p.floor() && p.hi[0] > b[0] && p.lo[0] < b[2] && p.hi[1] > b[1] && p.lo[1] < b[3]).map(spacing).fold(0.0, f64::max);
        margin = (2.0 * sp).clamp(32.0, 256.0);
        let levee = margin.max(64.0);
        let blend = (2.0 * sp).max(64.0);
        let reach = if water { margin + levee } else { blend };
        if road {
            if let Outline::Strip { s, half, knot } = o {
                let n = s.len();
                let width = spec.widths.iter().sum::<f64>() / spec.widths.len().max(1) as f64;
                let terr: Vec<Option<f64>> = s.iter().map(|p| t.height_at(p[0], p[1], p[2])).collect();
                // where blocks stand over the terrain (a bridge, a floor), the road lies on them
                soft = (0..n).map(|i| match (terr[i], blocks.get(i).copied().flatten()) {
                    (Some(h), Some(b)) => b <= h + 8.0,
                    (Some(_), None) => true,
                    _ => false,
                }).collect();
                let raw: Vec<Option<f64>> = (0..n).map(|i| if soft[i] { terr[i] } else { blocks.get(i).copied().flatten() }).collect();
                let filled = fill_gaps(&raw).unwrap_or_else(|| vec![near; n]);
                let even = crate::trail::even(&filled, width);
                // the smoothed ground cut into the road's straight pieces, and the pieces laid: the ground is then
                // levelled to them, so it lies flush under every piece however long, and tilted where a piece on
                // a slope in a bend tilts
                let fine: Vec<V3> = (0..n).map(|i| [s[i][0], s[i][1], if soft[i] { even[i] } else { filled[i] }]).collect();
                let edge_w = spec.road().reach();
                let road_half: Vec<f64> = half.iter().map(|h| h - edge_w).collect();
                let cuts = crate::road::keep(&fine, &road_half, knot, &soft);
                let goal = crate::road::profile_of(&fine, &cuts);
                let laid: Vec<V3> = (0..n).map(|i| [s[i][0], s[i][1], goal[i]]).collect();
                stations = crate::road::stations_at(&laid, &road_half, &soft, &cuts);
                // the ground goes under the surface and its kerbs or shoulders; the bands stand on it as it is
                let pieces = crate::road::build(&stations, &crate::road::Cfg { bands: &[], ..spec.road() }, &|_| [512.0, 512.0]).0;
                let under = crate::road::Under::new(&pieces);
                profile = (0..n).map(|i| raw[i].map(|b| if soft[i] { goal[i] } else { b })).collect();
                // flat across the road and one ground square beyond it, so no square that reaches under the
                // road leans; then eased into the slope
                let flat = sp;
                let ease = spec.more.ease.unwrap_or((2.0 * sp).max(128.0));
                let r = flat + ease;
                for (pi, p) in t.patches.iter_mut().enumerate() {
                    if !p.floor() || p.hi[0] < b[0] - r || p.lo[0] > b[2] + r || p.hi[1] < b[1] - r || p.lo[1] > b[3] + r {
                        continue;
                    }
                    let old = before.get(&pi).cloned().unwrap_or_else(|| p.pos.clone());
                    for k in 0..p.pos.len() {
                        let v = p.pos[k];
                        let sg = o.signed(v[0], v[1]);
                        if sg < -r {
                            continue;
                        }
                        let (i, f) = along(s, v[0], v[1]);
                        let j = (i + 1).min(n - 1);
                        let gz = under.z(v[0], v[1], flat + 1.0).unwrap_or(goal[i] + (goal[j] - goal[i]) * f);
                        // a cliff top or a cave floor far over or under the road is another layer
                        if !soft[i] || !soft[j] || (v[2] - gz).abs() > 1024.0 {
                            continue;
                        }
                        let w = if sg >= -flat { 1.0 } else { smooth(-r, -flat, sg) };
                        let nz = v[2] + (gz - v[2]) * w;
                        if (nz - v[2]).abs() > 1e-6 {
                            before.entry(pi).or_insert_with(|| old.clone());
                            p.set_z(k, nz);
                            moved += 1;
                            shaped.insert(pi);
                        }
                    }
                }
            }
        }
        for (pi, p) in t.patches.iter_mut().enumerate().filter(|_| !road) {
            if !p.floor() || p.hi[0] < b[0] - reach || p.lo[0] > b[2] + reach || p.hi[1] < b[1] - reach || p.lo[1] > b[3] + reach {
                continue;
            }
            let old = before.get(&pi).cloned().unwrap_or_else(|| p.pos.clone());
            let mut weights: Vec<(usize, f64)> = Vec::new();
            for k in 0..p.pos.len() {
                let v = p.pos[k];
                if (v[2] - level).abs() > BAND {
                    continue;
                }
                let s = o.signed(v[0], v[1]);
                if s < -reach {
                    continue;
                }
                let z = v[2];
                let nz = if water {
                    // the shore is the outline: the ground crosses the level at s = 0
                    if s >= 0.0 {
                        z.min(level - 1.0 - (spec.depth - 1.0) * smooth(0.0, run.max(1.0), s))
                    } else if s >= -margin {
                        level + LIFT * (-s / margin)
                    } else {
                        z + (level + LIFT - z).max(0.0) * smooth(-margin - levee, -margin, s)
                    }
                } else if s >= 0.0 {
                    level
                } else if rim_walls.as_ref().is_some_and(|(w, poly)| {
                    let e = crate::blockwall::on_ring(poly, v[0], v[1]);
                    !w.open([e[0], e[1], level], v)
                }) {
                    z
                } else {
                    z + (level - z) * smooth(-blend, 0.0, s)
                };
                if (nz - z).abs() > 1e-6 {
                    before.entry(pi).or_insert_with(|| old.clone());
                    p.set_z(k, nz);
                    moved += 1;
                    shaped.insert(pi);
                }
                if water && s > -margin {
                    bottom = Some(bottom.map_or(nz, |m: f64| m.min(nz)));
                }
                if water {
                    weights.push((k, smooth(-margin - levee, -margin, s)));
                }
            }
            // a patch repainted by hand since the last build keeps that paint
            let theirs = origin.theirs.contains(&(p.solid, p.side, p.power));
            if let Some(sw) = swatch.as_deref().filter(|_| !theirs && weights.iter().any(|w| w.1 > 0.0)) {
                origin.paint.entry((p.solid, p.side, p.power)).or_insert_with(|| (p.material.clone(), p.alpha.clone()));
                pre_paint.entry(pi).or_insert_with(|| (p.material.clone(), p.alpha.clone()));
                let to = match crate::paint::plan(&pairs, &p.material, &p.alpha, sw, &[]) {
                    Plan::Alpha(to) => Some(to),
                    Plan::Swap { mat, flip, to } => {
                        p.material = mat;
                        if flip {
                            p.alpha.iter_mut().for_each(|a| *a = 255.0 - *a);
                        }
                        tinted.insert(pi);
                        Some(to)
                    }
                    Plan::Ask { .. } => None,
                    Plan::No(why) => {
                        note.get_or_insert(why);
                        None
                    }
                };
                if let Some(to) = to {
                    for (k, w) in weights {
                        let a = p.alpha[k];
                        let na = a + (to - a) * w;
                        if (na - a).abs() > 1e-6 {
                            p.alpha[k] = na;
                            painted += 1;
                            tinted.insert(pi);
                        }
                    }
                }
            }
        }
        // what the ground was before this thing ever touched it
        for (pi, old) in &before {
            let p = &t.patches[*pi];
            for (k, v) in old.iter().enumerate() {
                let key = (p.solid, p.side, p.power, k);
                origin.z.insert(key, filled.get(&key).copied().unwrap_or(v[2]));
            }
        }
        // a rebuild puts the old ground back and carves it again: only what ends up different is written
        shaped.retain(|pi| before.get(pi).is_none_or(|b| b.iter().zip(&t.patches[*pi].pos).any(|(a, c)| (a[2] - c[2]).abs() > 1e-6)));
        tinted.retain(|pi| pre_paint.get(pi).is_none_or(|(m, a)| *m != t.patches[*pi].material || *a != t.patches[*pi].alpha));
        before.retain(|pi, _| shaped.contains(pi));
        times.push(("shape", clock.elapsed().as_millis() as u64));
        let mut all = if shaped.is_empty() { BTreeSet::new() } else { t.close_seams(&shaped) };
        if !tinted.is_empty() {
            let of = |m: &str| crate::paint::pair_of(&pairs, m).map(|q| (q.a.clone(), q.b.clone()));
            all.extend(t.weld_alpha(&tinted, &of));
        }
        all.extend(tinted.iter().copied());
        // what this build leaves on the patches it painted or put back, seams welded
        for p in &t.patches {
            let key = (p.solid, p.side, p.power);
            if origin.paint.contains_key(&key) || known.as_ref().is_some_and(|m| m.paint.contains_key(&key) && !origin.theirs.contains(&key)) {
                origin.wrote.insert(key, vec![(p.material.clone(), p.alpha.clone())]);
            }
        }
        all
    });
    times.push(("seams", clock.elapsed().as_millis() as u64));
    let (solids, squares) = if touched.is_empty() {
        (Vec::new(), Vec::new())
    } else {
        let t = world.resource::<Terrain>();
        let squares: BTreeSet<u64> = touched.iter().map(|pi| t.patches[*pi].solid).collect();
        (crate::sculpt::terrain_solids(world, &touched), squares.into_iter().collect())
    };
    times.push(("texts", clock.elapsed().as_millis() as u64));
    Ground { moved, painted, bottom, margin, note, origin, level: found_level, times, profile, soft, stations, solids, squares, before }
}

/// Whether a patch showing `mat`/`alpha` was painted by hand after a build: the build painted it (`wrote`)
/// and it shows neither what any build left there nor what was there before (`orig`, which undo brings back).
fn repainted(mat: &str, alpha: &[f64], orig: Option<&(String, Vec<f64>)>, wrote: Option<&Vec<(String, Vec<f64>)>>) -> bool {
    let Some(wrote) = wrote else { return false };
    // the map reads its materials back in its own case: a build writes the palette's spelling
    let shows = |s: &(String, Vec<f64>)| s.0.eq_ignore_ascii_case(mat) && same_blend(&s.1, alpha);
    !(orig.is_some_and(shows) || wrote.iter().any(shows))
}

/// Two blends alike within what a save and the seam welding leave of them.
fn same_blend(a: &[f64], b: &[f64]) -> bool {
    a.len() == b.len() && a.iter().zip(b).all(|(x, y)| (x - y).abs() < 0.5)
}

/// Heights with the missing ones taken from their neighbours (straight between, flat past the ends); None
/// when none is known.
fn fill_gaps(h: &[Option<f64>]) -> Option<Vec<f64>> {
    let known: Vec<usize> = (0..h.len()).filter(|&i| h[i].is_some()).collect();
    let (&first, &last) = (known.first()?, known.last()?);
    let mut out = vec![0.0; h.len()];
    for i in 0..h.len() {
        out[i] = match h[i] {
            Some(z) => z,
            None if i < first => h[first].unwrap(),
            None if i > last => h[last].unwrap(),
            None => {
                let a = known[known.partition_point(|&k| k < i) - 1];
                let b = known[known.partition_point(|&k| k < i)];
                let f = (i - a) as f64 / (b - a) as f64;
                h[a].unwrap() + (h[b].unwrap() - h[a].unwrap()) * f
            }
        };
    }
    Some(out)
}

/// Makes `spec` as one undo step, or rebuilds the thing of record `rec` with it. Returns the record's id.
pub fn make(world: &mut World, spec: Spec, rec: Option<u64>) -> Result<u64, String> {
    let t0 = std::time::Instant::now();
    if !matches!(spec.what, What::Fence | What::Plants | What::Road) && (!world.contains_resource::<Terrain>() || world.resource::<Terrain>().patches.is_empty()) {
        return Err("на этой карте нет рельефа: копать и ровнять нечего".into());
    }
    if spec.pts.len() > MAX_POINTS {
        return Err(format!("не больше {MAX_POINTS} точек"));
    }
    sane(&spec)?;
    if spec.what == What::Plants {
        if spec.pts.len() < 3 {
            return Err("для контура нужно три точки".into());
        }
        let poly: Vec<[f32; 2]> = spec.pts.iter().map(|p| [p[0] as f32, p[1] as f32]).collect();
        let mut u = world.resource_mut::<crate::ui::UiState>();
        let p = u.populate.as_mut().ok_or("откройте «Заселить» в карточке растений")?;
        p.area = crate::populate::AreaKind::Outline;
        p.poly = Some(poly);
        let mut d = world.resource_mut::<ShapeDraw>();
        d.warn.clear();
        d.report = json!({"what": "plants", "made": 0});
        return Ok(0);
    }
    if spec.what == What::Fence {
        let mut line: Vec<[f64; 2]> = spec.pts.iter().map(|p| [p[0], p[1]]).collect();
        if spec.closed {
            line.push(line[0]);
        }
        let ents = crate::build::fence_line(world, &line)?;
        let mut d = world.resource_mut::<ShapeDraw>();
        d.warn.clear();
        d.report = json!({"what": "fence", "parts": ents, "made": ents.len()});
        return ents.first().copied().ok_or_else(|| "ограда не построилась".to_string());
    }
    if spec.what == What::Road {
        return make_road(world, spec, rec);
    }
    let o = Outline::of(&spec).ok_or("мало точек: для линии нужно две, для контура — три")?;
    let near = spec.pts.iter().map(|p| p[2]).sum::<f64>() / spec.pts.len() as f64;
    // a rebuild measures the ground once the old bed is back, inside shape_ground
    let level = match (spec.level, rec) {
        (Some(l), _) => Some(l),
        (None, Some(_)) => None,
        (None, None) => {
            let t = world.resource::<Terrain>();
            Some(
                match spec.what {
                    What::Water => ground_level(t, &o, near),
                    What::Flat => mean_level(t, &o, near),
                    What::Fence | What::Plants | What::Road => None,
                }
                .ok_or("под точками не нашлось земли")?,
            )
        }
    };
    let label = spec.what.label(spec.closed);
    // the record's earlier build: its brushes go, its ground comes back
    let old = rec.and_then(|r| world.resource::<Editor>().doc.get(r).and_then(parse));
    let restore = rec.map(|r| (r, old.as_ref().and_then(|(os, _, ol, om)| Outline::of(os).map(|oo| (oo, *ol, *om)))));
    let id = crate::tools::seed_now();
    let t_ground = t0.elapsed().as_millis() as u64;
    let mut g = shape_ground(world, &spec, &o, level, near, restore, &[]);
    let t_shaped = t0.elapsed().as_millis() as u64;
    let ground = std::mem::take(&mut g.solids);
    let (squares, before) = (std::mem::take(&mut g.squares), std::mem::take(&mut g.before));
    let res = (|| -> Result<u64, String> {
    let level = g.level;
    if spec.what == What::Flat && g.moved == 0 && rec.is_none() {
        return Err("земля здесь уже ровная на этой высоте — менять нечего".into());
    }
    let things = crossing(world, &o, if spec.what == What::Water { g.margin } else { 0.0 }, level - spec.depth, level, &[], f64::MIN);
    let t_cross = t0.elapsed().as_millis() as u64;
    let mut warn: Vec<String> = crossing_words(label, &things).into_iter().collect();
    if let Some(n) = g.note.clone() {
        warn.push(n);
    }
    let mut ents: Vec<(u64, Option<Ent>)> = Vec::new();
    let mut solids: Vec<(u64, Option<String>, SolidOwner)> = Vec::new();
    // the old build's pieces by their corners: a piece the change did not reach stays as it is
    let mut reuse: HashMap<Vec<[i64; 2]>, u64> = HashMap::new();
    let corners = |p: &Vec<[f64; 2]>| p.iter().map(|v| [v[0].round() as i64, v[1].round() as i64]).collect::<Vec<_>>();
    if let Some((os, ids, ol, om)) = &old {
        if spec.what == What::Water && *ol == level {
            if let Some(oo) = Outline::of(os) {
                let op = oo.pieces(*om);
                if op.len() == ids.len() {
                    reuse = op.iter().map(corners).zip(ids.iter().copied()).collect();
                }
            }
        }
    }
    let mut made: Vec<u64> = Vec::new();
    let mut kept: BTreeSet<u64> = BTreeSet::new();
    if spec.what == What::Water {
        let pieces = o.pieces(g.margin);
        if pieces.is_empty() {
            return Err("из этих точек вода не складывается".into());
        }
        let bottom = (g.bottom.unwrap_or(level - spec.depth).min(level - spec.depth) - 16.0).floor();
        let mat = crate::water::water_material(world);
        crate::brushes::ensure_material(world, &mat);
        // a kept piece must also have the same bottom
        let low: HashMap<u64, f64> = world.get_resource::<Brushes>().map(|b| reuse.values().filter_map(|id| b.info.get(id).map(|i| (*id, i.geo.lo[2]))).collect()).unwrap_or_default();
        let mut ed = world.resource_mut::<Editor>();
        let nl = ed.doc.line_break();
        for poly in &pieces {
            // same corners, bottom, top (the level checked above) and water material
            if let Some(&sid) = reuse.get(&corners(poly)).filter(|id| !kept.contains(*id) && low.get(*id).is_some_and(|z| (z - bottom).abs() < 0.5) && ed.doc.solid(**id).is_some_and(|s| s.contains(mat.as_str()))) {
                kept.insert(sid);
                made.push(sid);
                continue;
            }
            let sid = ed.doc.alloc_id();
            let side_ids: Vec<u64> = (0..poly.len() + 2).map(|_| ed.doc.alloc_id()).collect();
            solids.push((sid, Some(prism_text(sid, &side_ids, poly, bottom, level, &mat, nl)), SolidOwner::World));
            made.push(sid);
        }
        let deep = (g.bottom.unwrap_or(level) - level).abs();
        if deep > spec.depth * 2.5 {
            warn.push(format!(
                "Вода стоит на одном уровне, а земля вдоль неё поднимается: русло местами прорезано на {:.0} м. Разбейте реку на две или задайте уровень выше.",
                deep / crate::populate::METRE as f64
            ));
        }
    }
    if let Some((_, ids, _, _)) = &old {
        let ed = world.resource::<Editor>();
        for sid in ids.iter().filter(|id| !kept.contains(*id)) {
            if let Some(owner) = ed.doc.solid_owner(*sid).cloned() {
                solids.push((*sid, None, owner));
            }
        }
    }
    let t_pieces = t0.elapsed().as_millis() as u64;
    let first = spec.pts[0];
    let rid = rec.unwrap_or_else(|| world.resource_mut::<Editor>().doc.alloc_id());
    let fresh = record(&spec, &made, level, g.margin, [first[0], first[1], first[2] + 16.0]);
    // a rebuilt record keeps whatever else was set on it (a name, a group)
    let e = match rec.and_then(|r| world.resource::<Editor>().doc.get(r).cloned()) {
        Some(mut kept) => {
            for k in ["origin", KEY] {
                kept.set(k, fresh.get(k).unwrap_or_default());
            }
            put_long(&mut kept, PTS_KEY, &get_long(&fresh, PTS_KEY));
            put_long(&mut kept, IDS_KEY, &get_long(&fresh, IDS_KEY));
            keep_mats(&mut kept, &fresh);
            kept
        }
        None => fresh,
    };
    if spec.what == What::Water || rec.is_some() {
        ents.push((rid, Some(e)));
    }
    // the ground first: a brush that takes its place in the same step finds it already written
    let solids: Vec<_> = ground.into_iter().chain(solids).collect();
    if !ents.is_empty() || !solids.is_empty() {
        editor::apply_mixed_stroke(world, label, ents, solids, Some(id))?;
    }
    let t_apply = t0.elapsed().as_millis() as u64;
    {
        let mut d = world.resource_mut::<ShapeDraw>();
        let keep = d.originals.entry(rid).or_default();
        for (k, z) in g.origin.z {
            keep.z.entry(k).or_insert(z);
        }
        // a patch painted by hand since: its paint is the user's now, not this river's to put back
        for k in &g.origin.theirs {
            keep.paint.remove(k);
            keep.wrote.remove(k);
            keep.theirs.insert(*k);
        }
        for (k, v) in g.origin.paint {
            keep.paint.entry(k).or_insert(v);
        }
        for (k, v) in g.origin.wrote {
            let w = keep.wrote.entry(k).or_default();
            w.extend(v);
            if w.len() > 16 {
                w.remove(0);
            }
        }
        let t_keep = t0.elapsed().as_millis() as u64;
        d.warn = warn.clone();
        d.report = json!({
            "made": made.len(), "kept": kept.len(), "record": rid, "level": level, "margin": g.margin, "moved": g.moved, "painted": g.painted,
            "area": o.area(), "bottom": g.bottom, "warn": warn, "what": spec.what.code(), "closed": spec.closed,
            "ms": t0.elapsed().as_millis() as u64,
            "ms_parts": {"before_ground": t_ground, "ground": t_shaped, "inside_ground": g.times, "crossing": t_cross, "pieces": t_pieces, "apply": t_apply, "keep": t_keep},
        });
        d.sel_key = None;
    }
    if spec.what == What::Water {
        let _ = crate::brushes::op(world, BrushReq { op: "select".into(), ids: Some(made.clone()), ..Default::default() });
    }
    Ok(rid)
    })();
    let done = Ground { squares, before, ..Default::default() };
    match &res {
        Ok(_) => done.follow(world, id, label),
        Err(_) => done.undo(world),
    }
    res
}

/// Lays the road of `spec`, or rebuilds the one of record `rec`, as one undo step: the terrain levelled under
/// it, its pieces in one func_detail, its record. Returns the record's id.
fn make_road(world: &mut World, mut spec: Spec, rec: Option<u64>) -> Result<u64, String> {
    let t0 = std::time::Instant::now();
    if spec.pts.len() < 2 {
        return Err("для дороги нужно две точки".into());
    }
    spec.closed = false;
    spec.level = None;
    spec.mat = spec.mat.min(crate::road::SURFACES.len() - 1);
    spec.edge = spec.edge.min(crate::road::EDGES.len() - 1);
    // an own material that is the part's ready one is the ready choice: its chip lights and can be left
    let (sm, em) = (crate::road::SURFACES[spec.mat].mat, crate::road::edge_default(spec.mat, spec.edge));
    let er = crate::road::edge_default(spec.mat, spec.more.right.unwrap_or(spec.edge));
    let apart = spec.more.right.is_some();
    spec.mats.retain(|k, v| !(k == "road" && v.eq_ignore_ascii_case(sm) || k == "edge" && v.eq_ignore_ascii_case(em) || k == "edge_r" && (!apart || v.eq_ignore_ascii_case(er))));
    if !apart {
        spec.more.rim[1] = Default::default();
        spec.more.lay.remove("edge_r");
    }
    // a band new to the road gets an id none of the others has
    let mut next = spec.bands.iter().map(|b| b.id).max().unwrap_or(0) + 1;
    for b in spec.bands.iter_mut().filter(|b| b.id == 0) {
        b.id = next;
        next += 1;
    }
    spec.more.stale = false;
    let old = rec.and_then(|r| world.resource::<Editor>().doc.get(r).and_then(parse));
    let old_ids: Vec<u64> = old.as_ref().map(|x| x.1.clone()).unwrap_or_default();
    if let Some(who) = crate::collab::client::peer_holding(world, old_ids.iter().copied().chain(rec)) {
        return Err(format!("Эту дорогу сейчас правит {who} — подождите, пока он закончит"));
    }
    let label = What::Road.label(false);
    let id = crate::tools::seed_now();
    // the materials are loaded first: a tile set in metres needs the texture's size
    let sizes = road_textures(world, &spec);
    let tex = |m: &str| sizes.get(m).copied().unwrap_or([512.0, 512.0]);
    let shape = laid_key(&spec);
    // only textures changed: the same cross-sections give the same pieces, and only their faces are written again
    let cached = rec.and_then(|r| world.resource::<ShapeDraw>().laid.get(&r).filter(|(k, _)| *k == shape).map(|(_, st)| st.clone()));
    if let (Some(r), Some(st)) = (rec, cached) {
        let (tris, tight) = crate::road::build(&st, &spec.road(), &tex);
        if let Some(solids) = retextured(world, &tris, &old_ids) {
            spec.more.parts = crate::road::runs(&tris);
            spec.more.tight = tight;
            let fresh = record(&spec, &old_ids, 0.0, 0.0, [spec.pts[0][0], spec.pts[0][1], spec.pts[0][2] + 16.0]);
            let e = rebuilt_record(world, r, &fresh);
            editor::apply_mixed_stroke(world, label, vec![(r, Some(e))], solids, Some(id))?;
            let mut d = world.resource_mut::<ShapeDraw>();
            d.report = json!({"what": "road", "made": old_ids.len(), "kept": old_ids.len(), "record": r, "stations": st.len(), "retextured": true, "warn": d.warn, "ms": t0.elapsed().as_millis() as u64});
            d.sel_key = None;
            let _ = crate::brushes::op(world, BrushReq { op: "select".into(), ids: Some(old_ids), ..Default::default() });
            return Ok(r);
        }
    }
    let o = Outline::of(&spec).ok_or("для дороги нужно две точки")?;
    let Outline::Strip { s, half, knot } = &o else { return Err("для дороги нужно две точки".into()) };
    let near = spec.pts.iter().map(|p| p[2]).sum::<f64>() / spec.pts.len() as f64;
    // the top of the blocks under the line; the road's own old pieces and water are not ground
    let blocks: Vec<Option<f64>> = match world.get_resource::<Brushes>() {
        None => vec![None; s.len()],
        Some(b) => {
            let mut skip: std::collections::HashSet<u64> = old_ids.iter().copied().collect();
            skip.extend(b.info.iter().filter(|(_, i)| i.geo.water).map(|(id, _)| *id));
            // another road is not a floor: a road drawn onto one would climb its kerb and stand a kerb higher
            // where the two are to meet; it lies on the ground beside it, at its height, and «Состыковать»
            // takes the overlap away
            let ed = world.resource::<Editor>();
            for (_, e) in ed.doc.points().filter(|(_, e)| e.get(KEY).is_some()) {
                if let Some((_, ids, _, _)) = parse(e).filter(|p| p.0.what == What::Road) {
                    skip.extend(ids);
                }
            }
            s.iter().map(|p| b.cast([p[0], p[1], p[2] + 256.0], [0.0, 0.0, -1.0], &skip, false, false).map(|(_, t)| p[2] + 256.0 - t).filter(|z| *z > p[2] - 1024.0)).collect()
        }
    };
    // the ground put back first reaches as far as the old build eased it: a road's record keeps no margin, half
    // its ease stands in for one
    let restore = rec.map(|r| (r, old.as_ref().and_then(|(os, _, ol, om)| Outline::of(os).map(|oo| (oo, *ol, om.max(os.more.ease.unwrap_or(0.0) / 2.0))))));
    let known = rec.is_some_and(|r| world.resource::<ShapeDraw>().originals.contains_key(&r));
    let t_blocks = t0.elapsed().as_millis() as u64;
    let mut g = if world.contains_resource::<Terrain>() {
        shape_ground(world, &spec, &o, Some(near.round()), near, restore, &blocks)
    } else {
        Ground { profile: blocks.clone(), soft: vec![false; s.len()], ..Default::default() }
    };
    let t_ground = t0.elapsed().as_millis() as u64;
    let ground = std::mem::take(&mut g.solids);
    let done = Ground { squares: std::mem::take(&mut g.squares), before: std::mem::take(&mut g.before), ..Default::default() };
    let res = (|| -> Result<u64, String> {
        let prof = fill_gaps(&g.profile).ok_or("под точками дороги нет ни земли, ни пола")?;
        let fine: Vec<V3> = s.iter().zip(&prof).map(|(p, z)| [p[0], p[1], *z]).collect();
        let edge_w = spec.road().reach();
        let road_half: Vec<f64> = half.iter().map(|h| h - edge_w).collect();
        let soft = if g.soft.len() == fine.len() { g.soft.clone() } else { vec![false; fine.len()] };
        // on terrain the ground was levelled to these very pieces
        let st = if g.stations.is_empty() { crate::road::stations(&fine, &road_half, knot, &soft) } else { g.stations.clone() };
        let (tris, tight) = crate::road::build(&st, &spec.road(), &tex);
        if tris.is_empty() {
            return Err("из этих точек дорога не складывается".into());
        }
        if !crate::road::surface_whole(&st, &tris) {
            return Err("Дорога слишком широкая для такого поворота — раздвиньте точки или сделайте её уже".into());
        }
        let mats: BTreeSet<&'static str> = tris.iter().map(|t| t.mat).collect();
        let floor = if soft.iter().all(|x| *x) { f64::MIN } else { blocks.iter().flatten().fold(f64::MAX, |a, b| a.min(*b)) + 8.0 };
        let (zlo, zhi) = prof.iter().fold((f64::MAX, f64::MIN), |(a, b), z| (a.min(*z), b.max(*z)));
        let things = crossing(world, &o, 0.0, zlo, zhi, &old_ids, floor);
        let mut warn: Vec<String> = crossing_words(label, &things).into_iter().collect();
        if !tight.is_empty() {
            warn.push(tight_words(&tight, &spec.bands));
        }
        // after reopening the ground under the old road is not known: what a wider build levelled stays level
        if !known && old.as_ref().is_some_and(|(os, ..)| narrower(os, &spec)) {
            warn.push("Земля за новой шириной дороги и спуска осталась выровненной, как была: её прежний вид после открытия карты неизвестен. Поправьте её кистью «Земля».".into());
        }
        let (solids, made, kept) = pieces_for(world, &tris, &old_ids);
        let t_pieces = t0.elapsed().as_millis() as u64;
        if let Some(n) = g.note.clone() {
            warn.push(n);
        }
        spec.more.parts = crate::road::runs(&tris);
        spec.more.tight = tight;
        let first = spec.pts[0];
        let rid = rec.unwrap_or_else(|| world.resource_mut::<Editor>().doc.alloc_id());
        let fresh = record(&spec, &made, 0.0, 0.0, [first[0], first[1], first[2] + 16.0]);
        let e = match rec {
            Some(r) => rebuilt_record(world, r, &fresh),
            None => fresh,
        };
        // the ground first: a piece laid on it in the same step finds it written
        let solids: Vec<_> = ground.into_iter().chain(solids).collect();
        editor::apply_mixed_stroke(world, label, vec![(rid, Some(e))], solids, Some(id))?;
        let t_apply = t0.elapsed().as_millis() as u64;
        let length = st.last().map_or(0.0, |x| x.s);
        {
            let mut d = world.resource_mut::<ShapeDraw>();
            let keep = d.originals.entry(rid).or_default();
            for (k, z) in std::mem::take(&mut g.origin.z) {
                keep.z.entry(k).or_insert(z);
            }
            d.laid.insert(rid, (shape.clone(), st.clone()));
            d.warn = warn.clone();
            d.report = json!({
                "what": "road", "made": made.len(), "kept": kept, "record": rid, "moved": g.moved, "stations": st.len(),
                "length": length, "mats": mats.iter().collect::<Vec<_>>(), "on_blocks": soft.iter().filter(|x| !**x).count(), "samples": soft.len(),
                "warn": warn, "ms": t0.elapsed().as_millis() as u64,
                "ms_parts": {"blocks": t_blocks, "ground": t_ground, "inside_ground": g.times, "pieces": t_pieces, "apply": t_apply},
            });
            d.sel_key = None;
        }
        let _ = crate::brushes::op(world, BrushReq { op: "select".into(), ids: Some(made), ..Default::default() });
        Ok(rid)
    })();
    match &res {
        Ok(_) => done.follow(world, id, label),
        Err(_) => done.undo(world),
    }
    res
}

/// Texture sizes in texels of every material the road is laid with, loaded first.
fn road_textures(world: &mut World, spec: &Spec) -> HashMap<&'static str, [f64; 2]> {
    let cfg = spec.road();
    let mut wanted: BTreeSet<&'static str> = BTreeSet::new();
    wanted.insert(cfg.surface_look().0);
    for right in [false, true] {
        if let Some(s) = cfg.side(right) {
            wanted.insert(cfg.side_mat(&s));
        }
    }
    for b in &spec.bands {
        wanted.insert(b.mat.as_deref().map_or_else(|| crate::road::band_default(b.rise), crate::road::intern));
    }
    for m in &wanted {
        crate::brushes::ensure_material(world, m);
    }
    wanted
        .iter()
        .map(|m| {
            let (w, h) = crate::brushes::tex_size(world, m);
            (*m, [w.max(1) as f64, h.max(1) as f64])
        })
        .collect()
}

/// Everything a road's pieces stand on and how wide they are, but not their materials and textures: two specs with
/// the same key lay the same pieces from the same cross-sections.
fn laid_key(s: &Spec) -> String {
    let c = s.road();
    let sides: Vec<_> = [false, true].iter().map(|r| c.side(*r).map(|x| (x.kind, x.width, x.rise))).collect();
    let bands: Vec<_> = s.bands.iter().map(|b| (b.left, b.width, b.rise, b.gap)).collect();
    format!("{:?}", (&s.pts, &s.widths, sides, bands, s.more.lift, s.more.ease))
}

/// The pieces as solids: one the old build already has stays as it is, one in an old piece's place takes over that
/// piece's brush with new textures (its ids and the rest of its text stay), the rest are new; old ones left over go.
/// Also the pieces' ids in order and how many were kept.
fn pieces_for(world: &mut World, tris: &[crate::road::Piece], old_ids: &[u64]) -> (Vec<(u64, Option<String>, SolidOwner)>, Vec<u64>, usize) {
    let mut ed = world.resource_mut::<Editor>();
    let nl = ed.doc.line_break();
    let mut same: HashMap<String, Vec<u64>> = HashMap::new();
    let mut place: HashMap<String, Vec<u64>> = HashMap::new();
    for oid in old_ids.iter().rev() {
        if let Some(t) = ed.doc.solid(*oid) {
            same.entry(crate::road::shape_of(t)).or_default().push(*oid);
            place.entry(crate::road::geo_of(t)).or_default().push(*oid);
        }
    }
    let owner = old_ids.iter().find_map(|i| ed.doc.solid_owner(*i).cloned()).unwrap_or_else(|| {
        let eid = ed.doc.alloc_id();
        SolidOwner::New { id: eid, kv: vec![("classname".into(), "func_detail".into())], conn: String::new() }
    });
    let mut solids: Vec<(u64, Option<String>, SolidOwner)> = Vec::new();
    let mut made: Vec<u64> = Vec::with_capacity(tris.len());
    let mut used: BTreeSet<u64> = BTreeSet::new();
    let mut kept = 0;
    let take = |m: &mut HashMap<String, Vec<u64>>, k: &str, used: &BTreeSet<u64>| -> Option<u64> {
        let v = m.get_mut(k)?;
        while let Some(x) = v.pop() {
            if !used.contains(&x) {
                return Some(x);
            }
        }
        None
    };
    for t in tris {
        let probe = crate::road::tri_text(0, &vec![0; t.p.len() + 2], t, nl);
        if let Some(sid) = take(&mut same, &crate::road::shape_of(&probe), &used) {
            used.insert(sid);
            made.push(sid);
            kept += 1;
            continue;
        }
        if let Some(sid) = take(&mut place, &crate::road::geo_of(&probe), &used) {
            if let Some(text) = ed.doc.solid(sid).and_then(|old| crate::road::retexture(old, &probe)) {
                let ow = ed.doc.solid_owner(sid).cloned().unwrap_or_else(|| owner.clone());
                used.insert(sid);
                solids.push((sid, Some(text), ow));
                made.push(sid);
                continue;
            }
        }
        let sid = ed.doc.alloc_id();
        let side_ids: Vec<u64> = (0..t.p.len() + 2).map(|_| ed.doc.alloc_id()).collect();
        solids.push((sid, Some(crate::road::tri_text(sid, &side_ids, t, nl)), owner.clone()));
        made.push(sid);
    }
    // new pieces go in before the old leave, so their entity is never empty
    for oid in old_ids.iter().filter(|i| !used.contains(*i)) {
        if let Some(ow) = ed.doc.solid_owner(*oid).cloned() {
            solids.push((*oid, None, ow));
        }
    }
    (solids, made, kept)
}

/// The pieces laid again with other textures, when every one of them stands where one of `old_ids` stands, in the
/// same order: only their faces change. None when anything else changed.
fn retextured(world: &mut World, tris: &[crate::road::Piece], old_ids: &[u64]) -> Option<Vec<(u64, Option<String>, SolidOwner)>> {
    if tris.len() != old_ids.len() {
        return None;
    }
    let ed = world.resource::<Editor>();
    let nl = ed.doc.line_break();
    let mut out = Vec::new();
    for (t, oid) in tris.iter().zip(old_ids) {
        let old = ed.doc.solid(*oid)?;
        let probe = crate::road::tri_text(0, &vec![0; t.p.len() + 2], t, nl);
        if crate::road::geo_of(old) != crate::road::geo_of(&probe) {
            return None;
        }
        if crate::road::shape_of(old) != crate::road::shape_of(&probe) {
            out.push((*oid, Some(crate::road::retexture(old, &probe)?), ed.doc.solid_owner(*oid)?.clone()));
        }
    }
    Some(out)
}

/// The record `rec` as the map has it, with the road's own keys from `fresh`: a name or group set on it stays.
fn rebuilt_record(world: &World, rec: u64, fresh: &Ent) -> Ent {
    match world.resource::<Editor>().doc.get(rec).cloned() {
        Some(mut keep) => {
            for k in ["origin", KEY] {
                keep.set(k, fresh.get(k).unwrap_or_default());
            }
            put_long(&mut keep, PTS_KEY, &get_long(fresh, PTS_KEY));
            put_long(&mut keep, IDS_KEY, &get_long(fresh, IDS_KEY));
            keep_mats(&mut keep, fresh);
            keep
        }
        None => fresh.clone(),
    }
}

/// The levelled ground of `new` is narrower somewhere than that of `old`: the road, its edges or its ease.
fn narrower(old: &Spec, new: &Spec) -> bool {
    let reach = |s: &Spec| s.widths.iter().cloned().fold(0.0, f64::max) / 2.0 + s.road().reach();
    let ease = |s: &Spec| s.more.ease.unwrap_or(128.0);
    reach(new) + ease(new) < reach(old) + ease(old) - 1.0
}

/// The parts drawn in on a bend too tight for them, in words.
fn tight_words(parts: &[crate::road::Part], bands: &[crate::road::Band]) -> String {
    use crate::road::Part;
    // the road first, then the edge, then the bands in their order
    let mut names: Vec<(usize, String)> = parts
        .iter()
        .map(|p| match p {
            Part::Road => (0, "полотно".to_string()),
            Part::Edge | Part::EdgeR => (1, "край".to_string()),
            Part::Band(id) => {
                let k = bands.iter().position(|b| b.id == *id).map_or(0, |k| k + 1);
                (1 + k, format!("полоса {k}"))
            }
        })
        .collect();
    names.sort();
    names.dedup();
    let list: Vec<String> = names.into_iter().map(|x| x.1).collect();
    if list.len() == 1 {
        format!("Поворот слишком крутой для такой ширины: {} на внутренней стороне поворота сужается. Уменьшите ширину или сделайте поворот плавнее.", list[0])
    } else {
        format!("Поворот слишком крутой для такой ширины: {} на внутренней стороне поворота сужаются. Уменьшите ширину или сделайте поворот плавнее.", list.join(", "))
    }
}

/// The road whose piece is `id`: what its card shows.
#[derive(Clone, Debug, PartialEq)]
pub struct RoadCard {
    /// The road's record in the map.
    pub rec: u64,
    pub points: usize,
    pub length: f64,
    pub width: f64,
    pub mat: usize,
    pub edge: usize,
    pub mats: BTreeMap<String, String>,
    /// Its brushes in the map.
    pub pieces: usize,
    pub bands: Vec<crate::road::Band>,
    pub more: crate::road::More,
    /// Texture sizes in texels of the materials it is laid with, filled in where the world is at hand.
    pub tex: BTreeMap<String, [f64; 2]>,
    /// The map's epoch: a value held for record `rec` belongs to this map only.
    pub epoch: u64,
}

impl RoadCard {
    /// Every material its parts are laid with.
    pub fn materials(&self) -> Vec<String> {
        let c = self.cfg();
        let mut v = vec![c.surface_look().0.to_string()];
        for right in [false, true] {
            if let Some(s) = c.side(right) {
                v.push(c.side_mat(&s).to_string());
            }
        }
        for b in &self.bands {
            v.push(b.mat.clone().unwrap_or_else(|| crate::road::band_default(b.rise).to_string()));
        }
        v.sort();
        v.dedup();
        v
    }

    /// A material's texture size in texels; 512 square for one not read.
    pub fn tex_of(&self, m: &str) -> [f64; 2] {
        self.tex.get(m).or_else(|| self.tex.iter().find(|(k, _)| k.eq_ignore_ascii_case(m)).map(|x| x.1)).copied().unwrap_or([512.0, 512.0])
    }

    pub fn cfg(&self) -> crate::road::Cfg<'_> {
        let m = |k: &str| self.mats.get(k).map(String::as_str);
        crate::road::Cfg { surface: self.mat, edge: self.edge, own: crate::road::Own { road: m("road"), edge: m("edge"), edge_r: m("edge_r") }, more: &self.more, bands: &self.bands }
    }
}

pub fn road_info(ed: &Editor, id: u64) -> Option<RoadCard> {
    let (rec, s, ids) = record_of(ed, id)?;
    if s.what != What::Road {
        return None;
    }
    let c = points::curve(&s.pts, &s.widths, false, 32.0);
    let length: f64 = c.windows(2).map(|w| ((w[1].0[0] - w[0].0[0]).powi(2) + (w[1].0[1] - w[0].0[1]).powi(2)).sqrt()).sum();
    let width = s.widths.iter().sum::<f64>() / s.widths.len().max(1) as f64;
    let pieces = ids.iter().filter(|i| ed.doc.solid(**i).is_some()).count();
    Some(RoadCard { rec, points: s.pts.len(), length, width, mat: s.mat, edge: s.edge, mats: s.mats.clone(), pieces, bands: s.bands.clone(), more: s.more.clone(), tex: BTreeMap::new(), epoch: ed.doc.epoch })
}

/// The part of its road that brush `id` is: its record, and `road` (the surface), `edge` (both sides, or the left
/// one when the sides are set apart), `edge_r` or `band`. From the record's list of parts; for a road laid without
/// one, by place: a surface piece's farthest corner lies within the road's half width, an edge piece's beyond it, a
/// band's further.
pub fn road_part(ed: &Editor, id: u64) -> Option<(u64, &'static str)> {
    let (rec, s, ids) = record_of(ed, id)?;
    if s.what != What::Road {
        return None;
    }
    // the record says which part each piece was laid as
    if s.more.parts.iter().map(|x| x.1).sum::<usize>() == ids.len() {
        let k = ids.iter().position(|x| *x == id)?;
        let mut at = 0;
        for (p, n) in &s.more.parts {
            at += n;
            if k < at {
                return Some((rec, match p {
                    crate::road::Part::Road => "road",
                    crate::road::Part::Edge => "edge",
                    crate::road::Part::EdgeR => "edge_r",
                    crate::road::Part::Band(_) => "band",
                }));
            }
        }
    }
    // laid by an editor that kept no list: told by place
    let cfg = s.road();
    let edge_w = cfg.reach();
    if edge_w <= 0.0 && s.bands.is_empty() {
        return Some((rec, "road"));
    }
    let top = crate::reshape::corners(ed.doc.solid(id)?);
    let zmax = top.iter().map(|p| p[2]).fold(f64::MIN, f64::max);
    let up: Vec<_> = top.iter().filter(|p| p[2] > zmax - 0.5).collect();
    let c = points::curve(&s.pts, &s.widths, false, 16.0);
    // how far the top's farthest corner lies past the half width there, and on which side: a surface piece
    // reaches the half width, an edge piece the edge's width beyond, a band further. The farthest corner and not
    // the middle: a long piece along a bend has its middle well inside the bend
    let past = |p: &V3| {
        let mut best = (f64::MAX, 0.0, false);
        for w in c.windows(2) {
            let (a, b) = (w[0].0, w[1].0);
            let d = [b[0] - a[0], b[1] - a[1]];
            let l2 = (d[0] * d[0] + d[1] * d[1]).max(1e-9);
            let t = (((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / l2).clamp(0.0, 1.0);
            let q = [a[0] + d[0] * t, a[1] + d[1] * t];
            let dist = ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2)).sqrt();
            if dist < best.0 {
                let left = d[0] * (p[1] - a[1]) - d[1] * (p[0] - a[0]) > 0.0;
                best = (dist, w[0].1 + (w[1].1 - w[0].1) * t, left);
            }
        }
        (best.0 - best.1 / 2.0, best.2)
    };
    let (far, left) = up.iter().map(|p| past(p)).fold((f64::MIN, true), |a, b| if b.0 > a.0 { b } else { a });
    let side = cfg.side(!left);
    let w = side.as_ref().map_or(0.0, |s| s.width);
    // a band is 8 wide at least: half of that past the edge tells it from the edge
    Some((rec, if far >= w + 4.0 { "band" } else if w > 0.0 && far > w / 2.0 { side.map_or("edge", |s| s.part) } else { "road" }))
}

/// A road part in words, for the menu and the hint: what a repaint will change.
pub fn part_words(ed: &Editor, rec: u64, part: &str) -> String {
    let Some((s, ..)) = ed.doc.get(rec).and_then(parse) else { return "полотно дороги".into() };
    let cfg = s.road();
    let kerb = |right: bool| cfg.side(right).is_some_and(|x| crate::road::EDGES[x.kind].rise > 0.0);
    match part {
        "edge_r" if kerb(true) => "бордюр дороги справа".into(),
        "edge_r" => "обочина дороги справа".into(),
        "edge" if !cfg.same() && kerb(false) => "бордюр дороги слева".into(),
        "edge" if !cfg.same() => "обочина дороги слева".into(),
        "edge" if kerb(false) => "бордюр дороги".into(),
        "edge" => "обочина дороги".into(),
        _ => "полотно дороги".into(),
    }
}

/// Every brush of the thing made by points that brush `id` belongs to: a click on a road or a river takes all of
/// it, and only it, even where its water touches another body.
pub fn body(ed: &Editor, id: u64) -> Option<Vec<u64>> {
    let (_, s, mut ids) = record_of(ed, id)?;
    ids.retain(|i| ed.doc.solid(*i).is_some());
    matches!(s.what, What::Road | What::Water).then_some(ids).filter(|v| !v.is_empty())
}

/// The by-points things that own any of `ids`: each record's id and its pieces still in the map. Deleting one piece
/// of a road or a river takes the whole thing with it: a part left alone has no points to rebuild from.
pub fn owners(ed: &Editor, ids: &BTreeSet<u64>) -> Vec<(u64, Vec<u64>)> {
    ed.doc
        .points()
        .filter(|(_, e)| e.get(KEY).is_some())
        .filter_map(|(rid, e)| {
            let own: Vec<u64> = get_long(e, IDS_KEY).split(';').filter_map(|x| x.parse().ok()).collect();
            own.iter().any(|i| ids.contains(i)).then(|| (rid, own.into_iter().filter(|i| ed.doc.solid(*i).is_some()).collect()))
        })
        .collect()
}

/// The roads and rivers drawn by points that own any of `ids`: name, and every piece of each still in the map. A
/// selection that catches one piece takes the whole thing, so what is highlighted is what a key acts on.
pub fn wholes(ed: &Editor, ids: &BTreeSet<u64>) -> Vec<(&'static str, Vec<u64>)> {
    if ids.is_empty() {
        return Vec::new();
    }
    ed.doc
        .points()
        .filter_map(|(_, e)| {
            let (s, own, ..) = parse(e)?;
            (matches!(s.what, What::Road | What::Water) && own.iter().any(|i| ids.contains(i))).then(|| (s.what.label(s.closed), own.into_iter().filter(|i| ed.doc.solid(*i).is_some()).collect()))
        })
        .collect()
}

/// Why `ids` cannot be cut by hand: one of them is a piece of a road or river drawn by points, and its pieces are
/// built again from the points, so a hand cut would be lost or leave the record out of step.
pub fn by_points(ed: &Editor, ids: impl IntoIterator<Item = u64>) -> Option<&'static str> {
    let ids: BTreeSet<u64> = ids.into_iter().collect();
    wholes(ed, &ids).first().map(|(label, _)| match *label {
        "Река" => "Реку меняют её точками — выберите её и нажмите «Править точки»",
        "Озеро" => "Озеро меняют его точками — выберите его и нажмите «Править точки»",
        _ => "Дорогу меняют её точками — выберите её и нажмите «Править точки»",
    })
}

// ---------------------------------------------------------------------------------------------------------------
// requests

fn info(world: &mut World) -> ActionResult {
    let d = world.resource::<ShapeDraw>();
    Ok(json!({
        "armed": d.armed, "what": d.what.code(), "pts": d.pts.pts, "widths": d.pts.widths, "closed": d.pts.closed, "finished": d.pts.finished,
        "width": d.width, "road_width": d.road_width, "depth": d.depth, "bank": d.bank, "level": d.level, "mat": d.mat, "edge": d.edge, "last": d.last, "warn": d.warn, "report": d.report,
        "sel": d.sel.as_ref().map(|(r, s, ids)| json!({"record": r, "what": s.what.code(), "pts": s.pts, "widths": s.widths, "closed": s.closed, "depth": s.depth, "bank": s.bank, "mat": s.mat, "edge": s.edge, "mats": s.mats, "ids": ids, "bands": crate::road::bands_text(&s.bands), "road": (s.what == What::Road).then(|| road_json(s))})),
        "mats": d.mats,
        "pts_px": d.pts_px,
        "edit": d.edit.pts, "labels": d.labels, "tilts": d.tilts, "cur": d.cur, "lengths": d.pts.lengths().iter().map(|x| x.1).collect::<Vec<_>>(),
    }))
}

pub fn op(world: &mut World, r: ShapeReq) -> ActionResult {
    match r.op.as_str() {
        "arm" => {
            let mut d = world.resource_mut::<ShapeDraw>();
            d.armed = true;
            d.what = r.what.unwrap_or(d.what);
            let closed = matches!(d.what, What::Flat | What::Plants);
            d.pts = Points::new(closed);
            d.last = None;
            d.warn.clear();
            if let Some(w) = r.width {
                if d.what == What::Road {
                    d.road_width = w.clamp(*crate::road::WIDTH.start(), *crate::road::WIDTH.end());
                } else {
                    d.width = w.clamp(*WIDTH.start(), *WIDTH.end());
                }
            }
            if let Some(m) = r.mat {
                d.mat = m.min(crate::road::SURFACES.len() - 1);
            }
            if let Some(e) = r.edge {
                d.edge = e.min(crate::road::EDGES.len() - 1);
            }
            if let (Some(p), Some(m)) = (&r.part, &r.material) {
                set_part(&mut d.mats, p, m)?;
            }
            if let Some(x) = r.depth {
                d.depth = x.clamp(*DEPTH.start(), *DEPTH.end());
            }
            if let Some(b) = r.bank {
                d.bank = b.min(2);
            }
            info(world)
        }
        "set" => {
            // the selected body's own settings, rebuilt as one undo step
            let (rec, mut s) = selected_now(world, &r)?;
            if let Some(w) = r.width.filter(|x| x.is_finite()) {
                let range = if s.what == What::Road { crate::road::WIDTH } else { WIDTH };
                let w = w.clamp(*range.start(), *range.end());
                s.widths.iter_mut().for_each(|x| *x = w);
            }
            if s.what == What::Road {
                set_road(&mut s, &r)?;
            } else {
                if let Some(e) = r.edge {
                    s.edge = e.min(crate::road::EDGES.len() - 1);
                }
                if let (Some(p), Some(m)) = (&r.part, &r.material) {
                    set_part(&mut s.mats, p, m)?;
                }
                if let Some(x) = r.depth {
                    s.depth = x.clamp(*DEPTH.start(), *DEPTH.end());
                }
                if let Some(b) = r.bank {
                    s.bank = b.min(2);
                }
                if r.level.is_some() {
                    s.level = r.level;
                }
            }
            make(world, s, Some(rec))?;
            let mut d = world.resource_mut::<ShapeDraw>();
            d.sel_key = None;
            Ok(d.report.clone())
        }
        "band_add" | "band_set" | "band_del" => {
            // a strip along the selected road's edge: part of its record, rebuilt with it
            let (rec, mut s) = selected_now(world, &r)?;
            if s.what != What::Road {
                return Err("полоса вдоль края бывает только у дороги".into());
            }
            if r.op == "band_add" {
                if s.bands.len() >= crate::road::BANDS_MAX {
                    return Err(format!("У дороги уже {} полос вдоль края — больше нельзя", crate::road::BANDS_MAX));
                }
                if r.band.is_some() || r.band_id.is_some() {
                    return Err("новой полосе номер не нужен".into());
                }
                let mut b = crate::road::Band::new(true, 64.0, 6.0);
                b.id = s.bands.iter().map(|b| b.id).max().unwrap_or(0) + 1;
                set_band(&mut b, &r)?;
                s.bands.push(b);
            } else {
                let k = match r.band_id {
                    Some(id) => s.bands.iter().position(|b| b.id == id),
                    None => r.band.filter(|k| *k < s.bands.len()),
                }
                .ok_or("нет такой полосы")?;
                if r.op == "band_del" {
                    s.bands.remove(k);
                } else {
                    set_band(&mut s.bands[k], &r)?;
                }
            }
            make(world, s, Some(rec))?;
            let mut d = world.resource_mut::<ShapeDraw>();
            d.sel_key = None;
            Ok(d.report.clone())
        }
        "draw_mat" => {
            // the road being drawn: a part's material, ready (`mat`) or own
            let mut d = world.resource_mut::<ShapeDraw>();
            if let Some(m) = r.mat {
                d.mat = m.min(crate::road::SURFACES.len() - 1);
                d.mats.remove("road");
            }
            if let (Some(p), Some(m)) = (&r.part, &r.material) {
                set_part(&mut d.mats, p, m)?;
            }
            info(world)
        }
        "look" => {
            // from above over the whole body, so every point is in reach
            let s = world.resource::<ShapeDraw>().sel.clone().ok_or("ничего не выбрано")?.1;
            let o = Outline::of(&s).ok_or("мало точек")?;
            let b = o.bbox();
            let z = s.pts.iter().map(|p| p[2]).fold(f64::MIN, f64::max);
            let span = (b[2] - b[0]).max((b[3] - b[1]) * 1.6);
            let pos = [((b[0] + b[2]) / 2.0) as f32, ((b[1] + b[3]) / 2.0) as f32, (z + span * 0.9 + 400.0) as f32];
            world.resource_mut::<crate::actions::Actions>().push(Action::Camera { pos: Some(pos), ang: Some([89.9, 90.0]) });
            Ok(json!({"pos": pos}))
        }
        "cancel" => {
            let mut d = world.resource_mut::<ShapeDraw>();
            d.armed = false;
            d.pts = Points::default();
            info(world)
        }
        "make" => {
            let (spec, rec) = {
                let d = world.resource::<ShapeDraw>();
                let mut s = d.spec();
                if let Some(w) = r.what {
                    s.what = w;
                }
                if let Some(p) = &r.pts {
                    let w = r.width.unwrap_or(if s.what == What::Road { d.road_width } else { d.width });
                    s.pts = p.iter().filter(|v| v.len() >= 3).map(|v| [v[0], v[1], v[2]]).collect();
                    s.widths = p.iter().filter(|v| v.len() >= 3).map(|v| v.get(3).copied().unwrap_or(w)).collect();
                }
                if s.what == What::Road {
                    // the sides, materials and textures as `set` takes them
                    set_road(&mut s, &r)?;
                } else {
                    if let Some(m) = r.mat {
                        s.mat = m;
                    }
                    if let Some(e) = r.edge {
                        s.edge = e;
                    }
                    if let (Some(p), Some(m)) = (&r.part, &r.material) {
                        set_part(&mut s.mats, p, m)?;
                    }
                    if let Some(c) = r.closed {
                        s.closed = c;
                    }
                    if s.what == What::Flat {
                        s.closed = true;
                    }
                    if let Some(x) = r.depth {
                        s.depth = x;
                    }
                    if let Some(b) = r.bank {
                        s.bank = b.min(2);
                    }
                    if r.level.is_some() {
                        s.level = r.level;
                    }
                }
                (s, None)
            };
            let rid = make(world, spec, rec)?;
            {
                let mut d = world.resource_mut::<ShapeDraw>();
                d.armed = false;
                d.pts = Points::default();
            }
            let mut v = info(world)?;
            v["record"] = json!(rid);
            Ok(v)
        }
        "enter" | "pop" => {
            keys(world, r.op == "enter", r.op == "pop", false);
            info(world)
        }
        "info" => info(world),
        "delete" => {
            // the selected thing's pieces and its record go as one step; the ground stays as it was shaped
            let (rec, ids, what) = {
                let d = world.resource::<ShapeDraw>();
                let (r, s, ids) = d.sel.clone().ok_or("ничего не выбрано")?;
                (r, ids, s.what)
            };
            let solids: Vec<(u64, Option<String>, SolidOwner)> = {
                let ed = world.resource::<Editor>();
                ids.iter().filter_map(|i| ed.doc.solid_owner(*i).cloned().map(|o| (*i, None, o))).collect()
            };
            editor::apply_mixed(world, &format!("Удалить: {}", what.label(false).to_lowercase()), vec![(rec, None)], solids)?;
            let _ = crate::brushes::op(world, BrushReq { op: "select".into(), ids: Some(Vec::new()), ..Default::default() });
            let mut d = world.resource_mut::<ShapeDraw>();
            d.sel = None;
            d.sel_key = None;
            // the ground it found stays known: an undo brings the record back, and its next rebuild puts that
            // ground back first
            Ok(json!({"deleted": ids.len()}))
        }
        "probe" => {
            // per point: ground height, inside the selected thing's outline (signed), water top over it
            let at = r.at.ok_or("at")?;
            let sel = world.resource::<ShapeDraw>().sel.clone();
            let o = sel.as_ref().and_then(|(_, s, _)| Outline::of(s));
            let t = world.resource::<Terrain>();
            let br = world.resource::<Brushes>();
            let out: Vec<serde_json::Value> = at
                .iter()
                .map(|p| {
                    let g = t.height_at(p[0], p[1], 0.0).or_else(|| crate::shapes::ground_at(world, p[0], p[1]).map(|x| x.1[2]));
                    let w = br.info.values().filter(|i| i.geo.water && !i.geo.disp && p[0] >= i.geo.lo[0] && p[0] <= i.geo.hi[0] && p[1] >= i.geo.lo[1] && p[1] <= i.geo.hi[1] && i.geo.planes.iter().all(|(n, d)| n[0] * p[0] + n[1] * p[1] + n[2] * ((i.geo.lo[2] + i.geo.hi[2]) / 2.0) <= d + 0.5)).map(|i| i.geo.hi[2]).fold(None, |m: Option<f64>, z| Some(m.map_or(z, |m| m.max(z))));
                    // the top of the selected thing's own pieces over the point (a road's surface)
                    let own = sel.as_ref().map(|(_, _, ids)| ids.as_slice()).unwrap_or(&[]);
                    let top = own.iter().filter_map(|id| br.info.get(id)).filter(|i| p[0] >= i.geo.lo[0] - 0.5 && p[0] <= i.geo.hi[0] + 0.5 && p[1] >= i.geo.lo[1] - 0.5 && p[1] <= i.geo.hi[1] + 0.5).filter_map(|i| {
                        let walls = i.geo.planes.iter().filter(|(n, _)| n[2].abs() < 1e-3).all(|(n, d)| n[0] * p[0] + n[1] * p[1] <= d + 0.25);
                        let z = i.geo.planes.iter().filter(|(n, _)| n[2] > 1e-3).map(|(n, d)| (d - n[0] * p[0] - n[1] * p[1]) / n[2]).fold(f64::MAX, f64::min);
                        (walls && z < f64::MAX).then_some(z)
                    }).fold(None, |m: Option<f64>, z| Some(m.map_or(z, |m| m.max(z))));
                    json!({"ground": g, "water": w, "top": top, "s": o.as_ref().map(|o| o.signed(p[0], p[1]))})
                })
                .collect();
            Ok(json!({"at": out, "area": o.as_ref().map(|o| o.area()), "bbox": o.as_ref().map(|o| o.bbox())}))
        }
        other => Err(format!("unknown shape op {other}")),
    }
}

// ---------------------------------------------------------------------------------------------------------------
// input

fn grab_radius(ray: &Ray3d, hit: Vec3) -> f64 {
    ((ray.origin - hit).length() as f64 * 0.03).clamp(24.0, 400.0)
}

fn snap_step(world: &World) -> f64 {
    let v = world.resource::<ViewState>();
    if v.snap { (v.block_grid() as f64).min(64.0) } else { 1.0 }
}

/// The grid round the next point of a road, river or fence being drawn, or round a point being dragged: level
/// at the ground there, on the world's grid of the step points snap to. The line still to be put down is measured
/// by its middle; the ones put down have their own lengths.
pub(crate) fn guide(world: &World, _: &crate::ui::workgrid::Look) -> Option<crate::ui::workgrid::Guide> {
    use crate::ui::workgrid::{Guide, Note, len_text};
    let d = world.get_resource::<ShapeDraw>()?;
    let drawing = d.armed && !d.pts.finished;
    let dragging = !d.armed && d.sel.is_some() && d.edit.drag.is_some() && matches!(world.resource::<crate::ui::UiState>().tool, crate::ui::Tool::Select | crate::ui::Tool::Move);
    if !drawing && !dragging {
        return None;
    }
    let at = d.cur?;
    let step = snap_step(world);
    let mut g = Guide::level_at(at, [0.0; 3], step, step <= 1.0);
    if drawing && d.pts.drag.is_none() {
        if let Some(last) = d.pts.pts.last().copied() {
            g.pts.push(last);
            let run = (at[0] - last[0]).hypot(at[1] - last[1]).round();
            if run >= 1.0 {
                g.notes.push(Note { a: last, b: at, text: len_text(run), line: false });
            }
        }
    }
    Some(g)
}

/// Input while drawing by points, or on the points of a selected thing; true when it took the input.
pub fn viewport(world: &mut World, ray: Option<Ray3d>, over_ui: bool, pressed: bool, just_pressed: bool) -> bool {
    let armed = world.resource::<ShapeDraw>().armed;
    let editing = !armed && world.resource::<ShapeDraw>().sel.is_some() && matches!(world.resource::<crate::ui::UiState>().tool, crate::ui::Tool::Select | crate::ui::Tool::Move);
    if !armed && !editing {
        return false;
    }
    let hit = match (ray, over_ui) {
        (Some(r), false) => world.resource::<Editor>().world_bvh.ray(r.origin, *r.direction, 1e7).map(|h| r.origin + *r.direction * h.t),
        _ => None,
    };
    let step = snap_step(world);
    let at = hit.map(|p| {
        let s = to_source(p);
        points::snap([s[0] as f64, s[1] as f64, s[2] as f64], step)
    });
    let grab = match (ray, hit) {
        (Some(r), Some(h)) => grab_radius(&r, h),
        _ => 48.0,
    };
    // the snapped point's height comes from the ground there
    let at = at.map(|p| {
        let z = world.get_resource::<Terrain>().and_then(|t| t.height_at(p[0], p[1], p[2])).unwrap_or(p[2]);
        [p[0], p[1], z.round()]
    });
    let viewer = crate::collab::client::viewer(world);
    let mut d = world.resource_mut::<ShapeDraw>();
    d.cur = at;
    let now = d.now();
    if viewer {
        let hit = just_pressed && at.is_some_and(|p| {
            let mut points = d.edit.clone();
            armed || points.press(p, grab, now, 0.0, false) != Event::None || points.drag.is_some()
        });
        if hit {
            crate::collab::client::viewer_refusal(world);
        }
        return hit;
    }
    if armed {
        let (w, close) = (d.new_width(), d.closes());
        if just_pressed {
            if let Some(p) = at {
                if d.pts.press(p, grab, now, w, close) == Event::Finished {
                    drop(d);
                    finish(world);
                }
            }
            return true;
        }
        if pressed {
            if let Some(p) = at {
                d.pts.drag_to(p);
            }
        } else {
            d.pts.release();
        }
        return true;
    }
    // a selected thing: only presses on its points and lines are taken, the rest selects as usual
    if just_pressed {
        let Some(p) = at else { return false };
        let ev = d.edit.press(p, grab, now, 0.0, false);
        if d.edit.drag.is_none() && ev == Event::None {
            return false;
        }
        if let Some(i) = d.edit.drag {
            // a new point takes its neighbours' width
            if d.edit.widths.get(i).is_some_and(|w| *w <= 0.0) {
                let n = d.edit.widths.len();
                let w = d.edit.widths[(i + n - 1) % n];
                d.edit.widths[i] = w;
            }
        }
        return true;
    }
    if d.edit.drag.is_none() {
        return false;
    }
    if pressed {
        if let Some(p) = at {
            d.edit.drag_to(p);
        }
        return true;
    }
    if d.edit.release() {
        let (rec, mut spec) = {
            let (r, s, _) = d.sel.clone().unwrap();
            (r, s)
        };
        spec.pts = d.edit.pts.clone();
        spec.widths = d.edit.widths.clone();
        drop(d);
        rebuild(world, rec, spec);
    }
    true
}

fn rebuild(world: &mut World, rec: u64, spec: Spec) {
    let r = make(world, spec, Some(rec));
    let mut d = world.resource_mut::<ShapeDraw>();
    d.sel_key = None;
    if let Err(e) = r {
        d.last = Some(e);
    }
}

/// The drawing finished: the thing is made, or the card says why not.
fn finish(world: &mut World) {
    let spec = world.resource::<ShapeDraw>().spec();
    match make(world, spec, None) {
        Ok(_) => {
            let mut d = world.resource_mut::<ShapeDraw>();
            d.armed = false;
            d.pts = Points::default();
            d.last = None;
        }
        Err(e) => {
            let mut d = world.resource_mut::<ShapeDraw>();
            d.pts.finished = false;
            d.last = Some(e);
        }
    }
}

/// Keys while drawing: Enter finishes, Backspace takes the last point back, Esc stops. True when taken.
pub fn keys(world: &mut World, enter: bool, back: bool, esc: bool) -> bool {
    let (armed, what) = {
        let d = world.resource::<ShapeDraw>();
        (d.armed, d.what)
    };
    if !armed {
        return false;
    }
    if esc {
        let mut d = world.resource_mut::<ShapeDraw>();
        d.armed = false;
        d.pts = Points::default();
        return true;
    }
    if back {
        world.resource_mut::<ShapeDraw>().pts.pop();
        return true;
    }
    if enter {
        let ev = world.resource_mut::<ShapeDraw>().pts.enter(what == What::Flat);
        if ev == Event::Finished {
            finish(world);
        }
        return true;
    }
    false
}

/// Which thing made by points is selected, and its points for editing.
fn selected(world: &mut World) {
    let (Some(ed), Some(bs), Some(sel)) = (world.get_resource::<Editor>(), world.get_resource::<BrushSel>(), world.get_resource::<editor::Selection>()) else { return };
    let first = bs.ids.iter().next().copied().or_else(|| sel.ids.iter().next().copied());
    let n = bs.ids.len() + sel.ids.len();
    let key = first.map(|f| (f, ed.revision, n));
    {
        let d = world.resource::<ShapeDraw>();
        if d.sel_key == key && key.is_some() {
            return;
        }
        // the same thing still selected and it is not a by-points body: an edit (a sculpt dab) cannot make it one
        if d.sel.is_none() && d.sel_key.map(|k| (k.0, k.2)) == first.map(|f| (f, n)) {
            return;
        }
    }
    if world.resource::<ShapeDraw>().edit.drag.is_some() {
        return;
    }
    // only a selection of one such thing alone edits by points; mixed with other blocks or things it is an
    // ordinary selection and keeps the ordinary tools
    let found = first.and_then(|f| record_of(ed, f)).filter(|(rid, _, ids)| {
        let own: HashSet<u64> = ids.iter().copied().collect();
        bs.ids.iter().all(|i| own.contains(i)) && sel.ids.iter().all(|i| i == rid)
    });
    let mut d = world.resource_mut::<ShapeDraw>();
    d.sel_key = key;
    d.edit = match &found {
        Some((_, s, _)) => Points::from(s.pts.clone(), s.widths.clone(), s.closed),
        None => Points::default(),
    };
    d.sel = found;
}

// ---------------------------------------------------------------------------------------------------------------
// preview

fn ghost_plan(mut d: ResMut<ShapeDraw>, t: Option<Res<Terrain>>) {
    let Some(t) = t else {
        // no terrain (a fence on blocks): the line as clicked
        let src = if d.armed { d.pts.clone() } else { d.edit.clone() };
        let n = src.pts.len();
        let segs = if src.closed && src.finished { n } else { n.saturating_sub(1) };
        d.drape = (0..segs).map(|i| vec![src.pts[i], src.pts[(i + 1) % n]]).collect();
        d.ghost.clear();
        return;
    };
    let src = if d.armed { d.pts.clone() } else if d.sel.is_some() { d.edit.clone() } else {
        d.ghost.clear();
        d.drape.clear();
        d.ghost_key = None;
        return;
    };
    let key = (src.clone(), (d.width * 7.0 + d.road_width * 3.0 + d.depth * 13.0 + d.bank as f64 + d.edge as f64 * 17.0) as u64 ^ d.armed as u64);
    if d.ghost_key.as_ref() == Some(&key) {
        return;
    }
    d.ghost_key = Some(key);
    // the clicked line laid on the ground, worked out here once: a height lookup walks every patch
    let n = src.pts.len();
    let segs = if src.closed && src.finished { n } else { n.saturating_sub(1) };
    d.drape = (0..segs)
        .map(|i| {
            let (a, b) = (src.pts[i], src.pts[(i + 1) % n]);
            let k = ((((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt() / 32.0).ceil() as usize).clamp(1, 256);
            (0..=k)
                .map(|j| {
                    let f = j as f64 / k as f64;
                    let (x, y, z) = (a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f, a[2] + (b[2] - a[2]) * f);
                    [x, y, t.height_at(x, y, z).unwrap_or(z)]
                })
                .collect()
        })
        .collect();
    let mut spec = if d.armed { d.spec() } else { d.sel.as_ref().unwrap().1.clone() };
    if spec.what == What::Fence {
        d.ghost.clear();
        return;
    }
    spec.pts = src.pts.clone();
    spec.widths = src.widths.clone();
    // while drawing, the line shows as a band; an outline as one once it closes
    spec.closed = src.closed && (src.finished || !d.armed);
    let mut lines = Vec::new();
    if let Some(o) = Outline::of(&spec) {
        let near = spec.pts.iter().map(|p| p[2]).sum::<f64>() / spec.pts.len().max(1) as f64;
        let level = spec.level.or_else(|| match spec.what {
            What::Water => ground_level(&t, &o, near),
            What::Flat => mean_level(&t, &o, near),
            What::Fence | What::Plants | What::Road => None,
        });
        if spec.what == What::Road {
            // the road's edges laid on the ground, kerbs or shoulders included
            for ring in o.edges(0.0) {
                lines.push(ring.iter().map(|p| [p[0], p[1], t.height_at(p[0], p[1], near).unwrap_or(near)]).collect());
            }
        } else if let Some(z) = level {
            for ring in o.edges(0.0) {
                lines.push(ring.iter().map(|p| [p[0], p[1], z]).collect());
            }
        }
    }
    d.ghost = lines;
}

fn labels(mut d: ResMut<ShapeDraw>, ui: Option<Res<crate::ui::UiState>>, cams: Query<(&Camera, &GlobalTransform), With<crate::MainCam>>) {
    let (Ok((cam, gt)), Some(ui)) = (cams.single(), ui) else { return };
    let src = if d.armed { d.pts.lengths() } else if d.sel.is_some() { d.edit.lengths() } else {
        d.labels.clear();
        d.tilts.clear();
        return;
    };
    let zoom = ui.zoom.max(0.1);
    let pts = if d.armed { d.pts.pts.clone() } else { d.edit.pts.clone() };
    // where each point is on screen, for the control port's checks
    d.pts_px = pts
        .iter()
        .map(|p| cam.world_to_viewport(gt, Vec3::from_array(to_bevy32([p[0] as f32, p[1] as f32, p[2] as f32]))).ok().map(|px| [px.x, px.y]))
        .collect();
    let n = pts.len();
    let closed = if d.armed { d.pts.closed && d.pts.finished } else { d.edit.closed && d.edit.finished };
    let tilt = |i: usize| {
        if n < 2 {
            return String::new();
        }
        let prev = if i > 0 { Some(pts[i - 1]) } else if closed && n > 2 { Some(pts[n - 1]) } else { None };
        let g = crate::ui::linelabel::angles(pts[i % n], pts[(i + 1) % n], prev);
        [crate::ui::linelabel::slope_words(&g), crate::ui::linelabel::plan_words(&g)].into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ")
    };
    // a segment whose middle is behind the camera has no label: its words go with it, not to the next one
    let (labels, tilts): (Vec<_>, Vec<_>) = src
        .iter()
        .enumerate()
        .filter_map(|(i, (m, len))| {
            let px = cam.world_to_viewport(gt, Vec3::from_array(to_bevy32([m[0] as f32, m[1] as f32, m[2] as f32 + 24.0]))).ok()?;
            Some((([px.x / zoom, px.y / zoom], format!("{:.1} м", len / crate::populate::METRE as f64)), tilt(i)))
        })
        .unzip();
    d.labels = labels;
    d.tilts = tilts;
}

fn draw(d: Res<ShapeDraw>, mut g: Gizmos<ShapeLines>) {
    let pts = if d.armed { &d.pts } else if d.sel.is_some() { &d.edit } else { return };
    let v = |x: f64, y: f64, z: f64| Vec3::from_array(to_bevy32([x as f32, y as f32, z as f32]));
    let col = if d.what == What::Water || d.sel.as_ref().is_some_and(|s| s.1.what == What::Water) { Color::srgb(0.45, 0.72, 0.95) } else { Color::srgb(1.0, 0.82, 0.35) };
    for line in &d.ghost {
        g.linestrip(line.iter().map(|p| v(p[0], p[1], p[2] + 2.0)), col);
    }
    for seg in &d.drape {
        g.linestrip(seg.iter().map(|p| v(p[0], p[1], p[2] + 4.0)), Color::WHITE.with_alpha(0.8));
    }
    // to the cursor while drawing
    if let (true, false, Some(c), Some(l)) = (d.armed, pts.finished, d.cur, pts.pts.last()) {
        g.line(v(l[0], l[1], l[2] + 4.0), v(c[0], c[1], c[2] + 4.0), Color::WHITE.with_alpha(0.4));
    }
    for (i, p) in pts.pts.iter().enumerate() {
        let hot = pts.drag == Some(i) || d.cur.is_some_and(|c| ((p[0] - c[0]).powi(2) + (p[1] - c[1]).powi(2)).sqrt() < 40.0);
        let r = if hot { 30.0 } else if i == 0 { 24.0 } else { 18.0 };
        let ring: Vec<Vec3> = (0..=24).map(|k| {
            let a = k as f64 / 24.0 * std::f64::consts::TAU;
            v(p[0] + r * a.cos(), p[1] + r * a.sin(), p[2] + 6.0)
        }).collect();
        g.linestrip(ring, if hot { Color::WHITE } else { col });
    }
}

// ---------------------------------------------------------------------------------------------------------------
// card

/// The floating card while drawing by points, and the segment lengths over the view.
/// What the drawing panel offers for water: the map's water material and the ground's paints.
#[derive(Default)]
pub struct DrawLook {
    pub water: String,
    pub paints: Vec<(String, String)>,
}

pub fn overlay(ctx: &egui::Context, d: &mut ShapeDraw, actions: &mut crate::actions::Actions, view: Option<egui::Rect>, look: &DrawLook) {
    let shown = d.armed || d.sel.is_some();
    if !shown {
        return;
    }
    let cursor = ctx.pointer_hover_pos();
    for (k, (p, s)) in d.labels.iter().enumerate() {
        if view.is_some_and(|v| !v.shrink(8.0).contains(egui::pos2(p[0], p[1]))) {
            continue;
        }
        let s = match d.tilts.get(k).filter(|t| !t.is_empty()) {
            Some(t) => format!("{s}\n{t}"),
            None => s.clone(),
        };
        let r = crate::ui::linelabel::paint(ctx, "shape_lengths", egui::pos2(p[0], p[1]), s, egui::Color32::WHITE, cursor);
        theme::mark(ctx, format!("shape:len:{k}"), r);
    }
    if !d.armed {
        return;
    }
    let (pos, w) = theme::over_view(view, 460.0);
    // opened in full on a short view the card covers most of it, and the points go on the ground below it
    let open_id = egui::Id::new("shape_draw_open");
    let roomy = view.is_none_or(|v| v.height() >= 620.0);
    let mut open = ctx.data(|m| m.get_temp::<bool>(open_id)).unwrap_or(roomy) || crate::lessons::points_into(ctx, "shape:");
    let card = egui::Area::new(egui::Id::new("shape_draw")).fixed_pos(pos).order(egui::Order::Foreground).show(ctx, |ui| {
        egui::Frame::new().fill(theme::OVER_VIEW).stroke(egui::Stroke::new(1.0, theme::LINE)).corner_radius(8).inner_margin(10).show(ui, |ui| {
            ui.set_width(w);
            let water = d.what == What::Water;
            let fence = d.what == What::Fence;
            let road = d.what == What::Road;
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(match d.what {
                    What::Water => "Вода по точкам",
                    What::Flat => "Ровная площадка по точкам",
                    What::Fence => "Ограда по точкам",
                    What::Plants => "Растения внутри контура",
                    What::Road => "Дорога по точкам",
                }).strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let f = ui.small_button(if open { "Свернуть" } else { "Настройки" });
                    theme::mark(ui.ctx(), "shape:fold", f.rect);
                    if f.clicked() {
                        open = !open;
                        ui.ctx().data_mut(|m| m.insert_temp(open_id, open));
                    }
                });
            });
            if !open {
                ui.label(theme::dim(crate::cmds::fill("{mouse:left} по земле — точка · Enter — готово · Esc — отмена")));
            }
            if open {
                ui.label(theme::dim(crate::cmds::fill(match d.what {
                    What::Water => "Ставьте точки вдоль будущей реки: {mouse:left} по земле. Enter или {mouse:double} — река; {mouse:left} по первой точке — замкнуть и сделать озеро. Русло выкопается само.",
                    What::Flat => "Ставьте углы площадки: {mouse:left} по земле. {mouse:left} по первой точке или Enter — земля внутри станет ровной.",
                    What::Fence => "Ставьте точки, где пойдёт ограда: {mouse:left} по земле; углы сойдутся сами. Enter или {mouse:double} — построить, {mouse:left} по первой точке — замкнуть. Вид и высота — как в «Строить → Ограда».",
                    What::Plants => "Ставьте углы места, где расти растениям: {mouse:left} по земле. {mouse:left} по первой точке или Enter — контур уйдёт в «Заселить», там видно точки до «Применить».",
                    What::Road => "Ставьте точки, где пойдёт дорога: {mouse:left} по земле; повороты скруглятся сами. Enter или {mouse:double} — проложить. Земля под дорогой выровняется поперёк, края плавно сойдут к склону.",
                })));
                ui.label(theme::faint(crate::cmds::fill("{mouse:drag} за точку — сдвинуть · {mouse:left} по линии — новая точка · Backspace — убрать последнюю · Esc — отмена")));
                if road {
                    ui.horizontal(|ui| {
                        ui.label("Ширина");
                        let r = ui.add(crate::water::in_metres(egui::DragValue::new(&mut d.road_width).range(crate::road::WIDTH).speed(4.0)));
                        theme::mark(ui.ctx(), "shape:width", r.rect);
                        if r.changed() {
                            let w = d.road_width;
                            d.pts.widths.iter_mut().for_each(|x| *x = w);
                        }
                    });
                    let mut q = None;
                    road_mat_rows(ui, d.mat, d.edge, &d.mats, "shape", |m| q = Some(m), |part, name| {
                        Action::Shape(ShapeReq { op: "draw_mat".into(), part: Some(part.into()), material: Some(name), ..Default::default() })
                    });
                    if let Some(m) = q {
                        actions.push(Action::Shape(ShapeReq { op: "draw_mat".into(), ..m }));
                    }
                    edge_row(ui, d.edge, "shape:edge", |k| d.edge = k);
                }
                if water {
                    ui.horizontal(|ui| {
                        ui.label("Ширина");
                        let r = ui.add(crate::water::in_metres(egui::DragValue::new(&mut d.width).range(WIDTH).speed(4.0)));
                        theme::mark(ui.ctx(), "shape:width", r.rect);
                        if r.changed() {
                            let w = d.width;
                            d.pts.widths.iter_mut().for_each(|x| *x = w);
                        }
                        ui.label("Глубина");
                        let r = ui.add(crate::water::in_metres(egui::DragValue::new(&mut d.depth).range(DEPTH).speed(2.0)));
                        theme::mark(ui.ctx(), "shape:depth", r.rect);
                    });
                    if let Some(i) = d.pts.active.filter(|&i| i < d.pts.widths.len()) {
                        ui.horizontal(|ui| {
                            ui.label(format!("Ширина у точки {}", i + 1));
                            let r = ui.add(crate::water::in_metres(egui::DragValue::new(&mut d.pts.widths[i]).range(WIDTH).speed(4.0)));
                            theme::mark(ui.ctx(), "shape:point_width", r.rect);
                        });
                    }
                    ui.horizontal(|ui| {
                        ui.label("Берег");
                        for (k, (name, _)) in BANKS.iter().enumerate() {
                            let b = ui.selectable_label(d.bank == k, *name);
                            theme::mark(ui.ctx(), format!("shape:bank:{k}"), b.rect);
                            if b.clicked() {
                                d.bank = k;
                            }
                        }
                        if !look.paints.is_empty() {
                            if let Some(m) = crate::water::bank_combo(ui, &look.paints, d.mats.get("bank").map(String::as_str)) {
                                actions.push(Action::Shape(ShapeReq { op: "draw_mat".into(), part: Some("bank".into()), material: Some(m), ..Default::default() }));
                            }
                        }
                    });
                    if !look.water.is_empty() {
                        crate::water::look_row(ui, actions, &look.water);
                    }
                }
                if !fence && !road { ui.horizontal(|ui| {
                    ui.label("Уровень");
                    let mut auto = d.level.is_none();
                    let c = ui.checkbox(&mut auto, if water { "по самой низкой точке" } else { "средний по земле" });
                    theme::mark(ui.ctx(), "shape:level_auto", c.rect);
                    if c.changed() {
                        d.level = if auto { None } else { Some(d.pts.pts.iter().map(|p| p[2]).fold(f64::MAX, f64::min).min(1e6).round()) };
                    }
                    if let Some(l) = d.level.as_mut() {
                        ui.add(crate::water::in_metres(egui::DragValue::new(l).speed(2.0)));
                    }
                }); }
            }
            if let Some(e) = &d.last {
                ui.label(egui::RichText::new(e).color(theme::WARN));
            }
            ui.horizontal(|ui| {
                let n = d.pts.pts.len();
                let ok = ui.add_enabled(n >= if d.what == What::Flat { 3 } else { 2 }, egui::Button::new("Готово (Enter)"));
                theme::mark(ui.ctx(), "shape:done", ok.rect);
                if ok.clicked() {
                    actions.push(Action::Shape(ShapeReq { op: "enter".into(), ..Default::default() }));
                }
                let b = ui.add_enabled(n > 0, egui::Button::new("Убрать точку"));
                theme::mark(ui.ctx(), "shape:pop", b.rect);
                if b.clicked() {
                    d.pts.pop();
                }
                let c = ui.button("Отмена (Esc)");
                theme::mark(ui.ctx(), "shape:cancel", c.rect);
                if c.clicked() {
                    actions.push(Action::Shape(ShapeReq { op: "cancel".into(), ..Default::default() }));
                }
            });
        });
    });
    theme::mark(ctx, "shape:card", card.response.rect);
}

/// The road's material rows: the surface, and the edge when it has one. A ready choice comes back through
/// `pick` as a request; an own one is chosen in the material window and sent as `own(part, name)`.
fn road_mat_rows(ui: &mut egui::Ui, mat: usize, edge: usize, mats: &BTreeMap<String, String>, mark: &str, mut pick: impl FnMut(ShapeReq), own: impl Fn(&'static str, String) -> Action + Clone + Send + Sync + 'static) {
    let ready: Vec<(&str, &str)> = crate::road::SURFACES.iter().map(|s| (s.name, s.mat)).collect();
    let cur = mats.get("road").map_or(crate::road::SURFACES[mat.min(crate::road::SURFACES.len() - 1)].mat, String::as_str);
    let o = own.clone();
    let tip = crate::cmds::fill("Материал полотна дороги; края не меняются. {key:edit.undo} — назад");
    if let Some(k) = crate::ui::matrow::row(ui, "Покрытие", &format!("{mark}:mat"), &ready, cur, &tip, move |n| o("road", n)) {
        pick(ShapeReq { mat: Some(k), ..Default::default() });
    }
    if crate::road::edge_width(edge) > 0.0 {
        let kerb = crate::road::EDGES[edge].rise > 0.0;
        let cur = mats.get("edge").map_or(crate::road::edge_default(mat, edge), String::as_str);
        let tip = crate::cmds::fill(&format!("Материал {}; полотно не меняется. {{key:edit.undo}} — назад", if kerb { "бордюра" } else { "обочины" }));
        if let Some(k) = crate::ui::matrow::row(ui, if kerb { "Бордюр" } else { "Обочина" }, &format!("{mark}:edge_mat"), &crate::road::EDGE_MATS, cur, &tip, move |n| own("edge", n)) {
            let m = crate::road::EDGE_MATS[k].1;
            // the ready one the road would take anyway leaves no own material behind
            let name = if m == crate::road::edge_default(mat, edge) { String::new() } else { m.to_string() };
            pick(ShapeReq { part: Some("edge".into()), material: Some(name), ..Default::default() });
        }
    }
}

fn edge_row(ui: &mut egui::Ui, cur: usize, mark: &str, mut pick: impl FnMut(usize)) {
    ui.horizontal(|ui| {
        ui.label("Края");
        for (k, e) in crate::road::EDGES.iter().enumerate() {
            let b = ui.selectable_label(cur == k, e.name).on_hover_text(e.hint);
            theme::mark(ui.ctx(), format!("{mark}:{k}"), b.rect);
            if b.clicked() && cur != k {
                pick(k);
            }
        }
    });
}

/// A road is told it is heavy from this share of the map's brush limit on: a twentieth, so an ordinary road
/// with kerbs (a few hundred pieces) is not.
const HEAVY_SHARE: usize = 20;

/// Pieces from which a road's card says how much of `limit` it takes.
pub fn heavy_from(limit: usize) -> usize {
    limit.div_ceil(HEAVY_SHARE)
}

/// What a selected thing made by points says over the view: how to change it, and its warnings.
fn sel_panel(ctx: &egui::Context, d: &ShapeDraw, view: Option<egui::Rect>) {
    let Some((_, s, _)) = &d.sel else { return };
    let (pos, w) = theme::over_view(view, 460.0);
    egui::Area::new(egui::Id::new("shape_sel")).fixed_pos(pos).order(egui::Order::Foreground).interactable(false).show(ctx, |ui| {
        egui::Frame::new().fill(theme::OVER_VIEW).stroke(egui::Stroke::new(1.0, theme::LINE)).corner_radius(8).inner_margin(8).show(ui, |ui| {
            ui.set_max_width(w);
            let (title, what) = match (s.what, s.closed) {
                (What::Road, _) => ("Дорога по точкам", "дорога и земля под ней"),
                (_, true) => ("Озеро по точкам", "русло и вода"),
                _ => ("Река по точкам", "русло и вода"),
            };
            ui.label(egui::RichText::new(title).strong());
            ui.label(theme::dim(format!(
                "{}: тащите их — {what} пересоберутся; {}.",
                crate::names::count(s.pts.len(), "точка", "точки", "точек"),
                crate::cmds::fill("{mouse:left} по линии — новая точка. {key:edit.undo} — назад")
            )));
            for w in &d.warn {
                ui.label(egui::RichText::new(format!("⚠ {w}")).color(theme::WARN));
            }
            if let Some(e) = &d.last {
                ui.label(egui::RichText::new(e).color(theme::WARN));
            }
        });
    });
}

#[allow(clippy::too_many_arguments)]
pub fn overlay_system(mut contexts: EguiContexts, mut d: ResMut<ShapeDraw>, mut actions: ResMut<crate::actions::Actions>, u: Option<Res<crate::ui::UiState>>, b: Option<Res<crate::brushes::Brushes>>, ed: Option<Res<Editor>>, pal: Option<Res<Palette>>, wd: Option<Res<crate::water::WaterDraw>>, mut look: Local<(Option<(u64, Option<String>)>, DrawLook)>) -> Result {
    if !d.armed && d.sel.is_none() {
        return Ok(());
    }
    // read again only when the map changed: the water material is a walk over every brush
    if d.armed && d.what == What::Water {
        if let (Some(b), Some(ed)) = (b.as_ref(), ed.as_ref()) {
            let first = wd.as_ref().and_then(|w| w.look.clone());
            let key = Some((ed.revision, first.clone()));
            if look.0 != key {
                look.0 = key;
                look.1.water = crate::water::material_of(b, ed, first.as_deref());
            }
        }
        look.1.paints = pal.as_ref().map_or_else(Vec::new, |p| p.paired().map(|s| (s.tex.clone(), s.name.clone())).collect());
    }
    let ctx = contexts.ctx_mut()?.clone();
    let vr = u.as_ref().and_then(|u| u.view_rect.map(|v| egui::Rect::from_min_max((v.min.to_vec2() / u.zoom).to_pos2(), (v.max.to_vec2() / u.zoom).to_pos2())));
    overlay(&ctx, &mut d, &mut actions, vr, &look.1);
    if !d.armed {
        sel_panel(&ctx, &d, vr);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(pts: Vec<V3>, closed: bool) -> Spec {
        let n = pts.len();
        Spec { what: What::Water, pts, widths: vec![200.0; n], closed, depth: 96.0, bank: 1, level: None, mat: 0, edge: 0, mats: BTreeMap::new(), bands: Vec::new(), more: Default::default() }
    }

    #[test]
    fn a_road_record_reads_back() {
        let mut s = spec(vec![[0.0, 0.0, 10.0], [500.0, 200.0, 40.0], [900.0, 0.0, 12.0]], false);
        s.what = What::Road;
        s.mat = 2;
        s.edge = 1;
        let e = record(&s, &[7, 8, 9], 0.0, 0.0, [0.0, 0.0, 26.0]);
        let (b, ids, _, _) = parse(&e).unwrap();
        assert_eq!((b.what, b.mat, b.edge, b.closed, ids), (What::Road, 2, 1, false, vec![7, 8, 9]));
        // a river's record has no road keys and reads back as before
        let w = record(&spec(vec![[0.0; 3], [100.0, 0.0, 0.0]], false), &[1], 4.0, 64.0, [0.0; 3]);
        assert!(!w.get(KEY).unwrap().contains("mat="));
        assert_eq!(parse(&w).unwrap().0.what, What::Water);
        // the road's outline takes in its kerbs
        let o = Outline::of(&b).unwrap();
        assert!((o.signed(500.0, 200.0) - (100.0 + crate::road::edge_width(1))).abs() < 20.0);
        // an old record has no road settings key and reads back with the defaults
        assert!(e.get(ROAD_KEY).is_none() && b.more == crate::road::More::default());
    }

    #[test]
    fn a_road_set_apart_and_laid_reads_back() {
        let mut s = spec(vec![[0.0, 0.0, 10.0], [500.0, 200.0, 40.0], [900.0, 0.0, 12.0]], false);
        s.what = What::Road;
        s.edge = 1;
        s.mats.insert("edge".into(), "MINE/KERB".into());
        s.bands = vec![crate::road::Band { id: 1, ..crate::road::Band::new(true, 64.0, 6.0) }];
        let lay = LayReq { turn: Some(45.0), size_along: Some(200.0), along: Some(json!(true)), ..Default::default() };
        set_road(&mut s, &ShapeReq { side: Some("right".into()), edge: Some(2), edge_width: Some(80.0), edge_height: Some(6.0), lift: Some(9.0), ..Default::default() }).unwrap();
        set_road(&mut s, &ShapeReq { part: Some("edge_r".into()), lay: Some(lay), ..Default::default() }).unwrap();
        // the right side started as a copy of the left one, then changed alone
        assert_eq!((s.edge, s.more.right, s.mats.get("edge_r").map(String::as_str)), (1, Some(2), Some("MINE/KERB")));
        let c = s.road();
        let (l, r) = (c.side(false).unwrap(), c.side(true).unwrap());
        assert_eq!((l.width, l.rise), (16.0, [6.0, 6.0]));
        assert_eq!((r.width, r.rise, r.lay.turn), (80.0, [-1.0, -7.0], 45.0));
        assert_eq!(c.reach(), 80.0);
        let e = record(&s, &[1], 0.0, 0.0, [0.0; 3]);
        let (b, ..) = parse(&e).unwrap();
        assert_eq!((b.more.clone(), b.mats.clone(), b.bands.clone()), (s.more.clone(), s.mats.clone(), s.bands.clone()));
        // alike again: the right side's own settings go
        set_road(&mut s, &ShapeReq { same: Some(true), ..Default::default() }).unwrap();
        assert!(s.more.right.is_none() && !s.mats.contains_key("edge_r") && !s.more.lay.contains_key("edge_r"));
    }

    #[test]
    fn a_request_goes_where_it_says() {
        let mut s = spec(vec![[0.0; 3], [500.0, 0.0, 0.0]], false);
        s.what = What::Road;
        s.edge = 1;
        // a right side of its own, from one request: the left stays
        set_road(&mut s, &ShapeReq { side: Some("right".into()), edge: Some(2), ..Default::default() }).unwrap();
        assert_eq!((s.edge, s.more.right), (1, Some(2)));
        // a material for the right side alone sets the sides apart and stays
        let mut t = spec(vec![[0.0; 3], [500.0, 0.0, 0.0]], false);
        t.what = What::Road;
        t.edge = 1;
        set_road(&mut t, &ShapeReq { part: Some("edge_r".into()), material: Some("my/k;erb=1".into()), ..Default::default() }).unwrap();
        assert_eq!((t.more.right, t.mats.get("edge_r").map(String::as_str)), (Some(1), Some("MY/K;ERB=1")));
        let (back, ..) = parse(&record(&t, &[1], 0.0, 0.0, [0.0; 3])).unwrap();
        assert_eq!(back.mats, t.mats, "a name with ; and = reads back");
        // what a road has not got is refused, not dropped
        assert!(set_road(&mut s, &ShapeReq { depth: Some(64.0), ..Default::default() }).is_err());
        assert!(set_road(&mut s, &ShapeReq { gap: Some(8.0), ..Default::default() }).is_err());
        assert!(set_road(&mut s, &ShapeReq { material: Some("X".into()), ..Default::default() }).is_err());
        // a band takes its material and texture when it is added, and nothing that is not a band's
        let mut b = crate::road::Band::new(true, 64.0, 6.0);
        set_band(&mut b, &ShapeReq { material: Some("mine/walk".into()), gap: Some(20.0), lay: Some(LayReq { turn: Some(90.0), ..Default::default() }), width: Some(f64::NAN), ..Default::default() }).unwrap();
        assert_eq!((b.mat.as_deref(), b.gap, b.lay.turn, b.width), (Some("MINE/WALK"), 20.0, 90.0, 64.0));
        assert!(set_band(&mut b, &ShapeReq { edge: Some(1), ..Default::default() }).is_err());
    }

    #[test]
    fn points_far_outside_any_map_are_refused() {
        let far = spec(vec![[0.0; 3], [1.0e7, 0.0, 0.0]], false);
        assert!(sane(&far).is_err());
        // inside the map but wound round and round far longer than any road
        // as long as a map can hold: allowed, and sampled no finer than the editor can lay in time
        let pts: Vec<V3> = (0..64).map(|k| [if k % 2 == 0 { -16000.0 } else { 16000.0 }, k as f64 * 100.0, 0.0]).collect();
        assert!(sane(&spec(pts.clone(), false)).is_ok());
        assert!(points::curve(&pts, &[], false, 16.0).len() <= points::CURVE_SAMPLES as usize + 64);
        assert!(sane(&spec(vec![[0.0; 3], [f64::NAN, 0.0, 0.0]], false)).is_err());
        assert!(sane(&spec(vec![[0.0; 3], [9000.0, 9000.0, 0.0]], false)).is_ok());
        // an old long road is still read as a road: only a new one is checked
        let mut s = spec(vec![[0.0; 3], [100.0, 0.0, 0.0]], false);
        s.what = What::Road;
        let mut e = record(&s, &[1], 0.0, 0.0, [0.0; 3]);
        let long: String = (0..9).map(|k| format!("{} {} 0 192;", if k % 2 == 0 { -12000 } else { 12000 }, k * 200)).collect();
        e.set(PTS_KEY, &long);
        assert!(parse(&e).is_some());
        e.set(PTS_KEY, "0 0 0 192;nan 0 0 192;");
        assert!(parse(&e).is_none());
    }

    #[test]
    fn gaps_fill_from_neighbours() {
        assert_eq!(fill_gaps(&[None, Some(2.0), None, None, Some(8.0), None]).unwrap(), vec![2.0, 2.0, 4.0, 6.0, 8.0, 8.0]);
        assert!(fill_gaps(&[None, None]).is_none());
    }

    #[test]
    fn a_bank_painted_by_hand_is_told_from_the_rivers_own() {
        let grass = ("NATURE/BLENDGRASSDIRT".to_string(), vec![0.0, 0.0, 0.0, 0.0]);
        let bank = ("NATURE/BLENDGRASSDIRT".to_string(), vec![0.0, 120.0, 255.0, 40.0]);
        let rebuilt = ("NATURE/BLENDGRASSDIRT".to_string(), vec![0.0, 0.0, 255.0, 200.0]);
        let wrote = vec![bank.clone(), rebuilt.clone()];
        let is = |s: &(String, Vec<f64>), orig, wrote| repainted(&s.0, &s.1, orig, wrote);
        // what the builds left, or the ground from before (an undo), is the river's
        assert!(!is(&bank, Some(&grass), Some(&wrote)));
        assert!(!is(&rebuilt, Some(&grass), Some(&wrote)));
        assert!(!is(&grass, Some(&grass), Some(&wrote)));
        // a save rounds the blend: still the same
        assert!(!is(&("NATURE/BLENDGRASSDIRT".into(), vec![0.0, 120.2, 254.9, 40.0]), Some(&grass), Some(&wrote)));
        // anything else was painted after it, by hand
        assert!(is(&("NATURE/BLENDGRASSDIRT".into(), vec![0.0, 0.0, 0.0, 255.0]), Some(&grass), Some(&wrote)));
        assert!(is(&("NATURE/BLENDROCKDIRT".into(), bank.1.clone()), Some(&grass), Some(&wrote)));
        // the map reads the material back in lower case
        assert!(!is(&("nature/blendgrassdirt".into(), bank.1.clone()), Some(&grass), Some(&wrote)));
        // a patch no build painted is never taken for a hand-painted one
        assert!(!is(&bank, None, None));
    }

    #[test]
    fn a_river_area_is_its_band() {
        let s = spec(vec![[0.0, 0.0, 0.0], [1000.0, 300.0, 0.0], [2000.0, -200.0, 0.0], [2600.0, 600.0, 0.0]], false);
        let o = Outline::of(&s).unwrap();
        let b = o.bbox();
        let mut n = 0usize;
        let mut y = b[1] + 8.0;
        while y < b[3] {
            let mut x = b[0] + 8.0;
            while x < b[2] {
                n += (o.signed(x, y) > 0.0) as usize;
                x += 16.0;
            }
            y += 16.0;
        }
        assert!(n > 1000);
        let grid = n as f64 * 256.0;
        assert!((o.area() - grid).abs() < grid * 0.02, "{} vs {grid}", o.area());
    }

    #[test]
    fn a_hairpin_river_counts_its_water_once() {
        // the way back runs 150 from the way out, closer than the river's width of 200
        let s = spec(vec![[0.0, 0.0, 0.0], [1500.0, 0.0, 0.0], [1575.0, 75.0, 0.0], [1500.0, 150.0, 0.0], [0.0, 150.0, 0.0]], false);
        let o = Outline::of(&s).unwrap();
        let b = o.bbox();
        let mut n = 0usize;
        let mut y = b[1] + 8.0;
        while y < b[3] {
            let mut x = b[0] + 8.0;
            while x < b[2] {
                n += (o.signed(x, y) > 0.0) as usize;
                x += 16.0;
            }
            y += 16.0;
        }
        let grid = n as f64 * 256.0;
        assert!((o.area() - grid).abs() < grid * 0.02, "{} vs {grid}", o.area());
        let Outline::Strip { s: line, half, .. } = &o else { panic!("a river is a strip") };
        let band: f64 = line.windows(2).zip(half.windows(2)).map(|(p, h)| (p[1][0] - p[0][0]).hypot(p[1][1] - p[0][1]) * (h[0] + h[1])).sum();
        assert!(band > o.area() * 1.1, "the band alone would count the middle twice: {band} vs {}", o.area());
    }

    #[test]
    fn a_road_is_heavy_from_a_twentieth_of_the_limit() {
        assert_eq!(heavy_from(21_845), 1093);
        assert_eq!(heavy_from(20), 1);
    }

    #[test]
    fn a_river_band_is_covered_by_its_pieces() {
        let s = spec(vec![[0.0, 0.0, 0.0], [1000.0, 300.0, 0.0], [2000.0, -200.0, 0.0], [2600.0, 600.0, 0.0]], false);
        let o = Outline::of(&s).unwrap();
        let pieces = o.pieces(64.0);
        assert!(pieces.iter().all(|p| points::convex(p)));
        // every point of the band is under some piece, and pieces do not reach far outside
        let b = o.bbox();
        let (mut inside, mut covered, mut stray) = (0, 0, 0);
        let mut y = b[1];
        while y < b[3] {
            let mut x = b[0];
            while x < b[2] {
                let s = o.signed(x, y);
                let under = pieces.iter().any(|p| points::inside(p, x, y));
                if s > 2.0 {
                    inside += 1;
                    covered += under as usize;
                }
                if under && s < -64.0 - 8.0 {
                    stray += 1;
                }
                x += 20.0;
            }
            y += 20.0;
        }
        assert!(covered as f64 >= inside as f64 * 0.995, "{covered} of {inside}");
        assert!(stray < inside / 100, "{stray} outside");
    }

    #[test]
    fn a_lake_grows_and_splits() {
        let pts: Vec<V3> = (0..7).map(|k| {
            let a = k as f64 / 7.0 * std::f64::consts::TAU;
            let r = 600.0 + 150.0 * (2.0 * a).cos();
            [r * a.cos(), r * a.sin(), 0.0]
        }).collect();
        let o = Outline::of(&spec(pts, true)).unwrap();
        let ps = o.pieces(64.0);
        let sum: f64 = ps.iter().map(|p| points::area(p)).sum();
        assert!(sum > o.area() * 1.05, "grown: {sum} vs {}", o.area());
        assert!(ps.iter().all(|p| points::convex(p)));
    }

    #[test]
    fn prism_planes_face_out() {
        let poly = [[0.0, 0.0], [100.0, 0.0], [120.0, 80.0], [0.0, 100.0]];
        let t = prism_text(1, &[2, 3, 4, 5, 6, 7], &poly, -50.0, 10.0, "WATER", "\n");
        let g = crate::scene::solid_geo(&crate::brushedit::parse(&t).expect("parses"));
        assert!((g.hi[2] - 10.0).abs() < 1e-3 && (g.lo[2] + 50.0).abs() < 1e-3, "{:?} {:?}", g.lo, g.hi);
        assert!((g.hi[0] - 120.0).abs() < 1e-3 && (g.hi[1] - 100.0).abs() < 1e-3 && g.lo[0].abs() < 1e-3);
        // every corner of the polygon is inside every plane: none of them faces in
        for c in poly {
            for (n, d) in &g.planes {
                assert!(n[0] * c[0] + n[1] * c[1] + n[2] * 0.0 <= d + 1e-3, "{n:?} {d}");
            }
        }
        assert_eq!(t.matches("TOOLS/TOOLSNODRAW").count(), 5);
    }

    #[test]
    fn records_stay_out_of_the_build() {
        let t = "world\r\n{\r\n}\r\nentity\r\n{\r\n\t\"id\" \"5\"\r\n\t\"classname\" \"info_null\"\r\n\t\"rh_shape\" \"water\"\r\n}\r\nentity\r\n{\r\n\t\"classname\" \"light\"\r\n}\r\n";
        let s = strip_records(t);
        let nested = "entity\n{\n\t\"classname\" \"info_null\"\n\t\"rh_shape\" \"w\"\n\teditor\n\t{\n\t}\n}\nentity\n{\n\t\"classname\" \"logic_relay\"\n\tconnections\n\t{\n\t\t\"OnTrigger\" \"a,b,,0,-1\"\n\t}\n\teditor\n\t{\n\t}\n}\n";
        let ns = strip_records(nested);
        assert!(!ns.contains("rh_shape") && ns.starts_with("entity\n{\n\t\"classname\" \"logic_relay\"") && ns.ends_with("\t}\n}\n"), "{ns}");
        assert!(!s.contains("rh_shape") && s.contains("light") && s.starts_with("world\r\n{\r\n}\r\nentity"), "{s}");
        assert_eq!(strip_records("world\n{\n}\n"), "world\n{\n}\n");
    }

    #[test]
    fn the_record_reads_back() {
        let mut s = spec((0..80).map(|k| [k as f64 * 100.5, 3.0, 7.0]).collect(), false);
        s.level = Some(12.0);
        let ids: Vec<u64> = (100000..100300).collect();
        let e = record(&s, &ids, 12.0, 64.0, [0.0, 0.0, 0.0]);
        assert!(e.kv.iter().all(|(_, v)| v.len() <= VALUE_MAX + 40));
        let (b, ids2, level, margin) = parse(&e).unwrap();
        assert_eq!(ids2, ids);
        assert_eq!((level, margin), (12.0, 64.0));
        assert_eq!(b.pts.len(), 80);
        assert_eq!(b.level, Some(12.0));
        assert!((b.pts[79][0] - 7939.5).abs() < 0.1);
    }
}
