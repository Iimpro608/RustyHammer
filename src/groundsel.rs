//! The ground as one thing. A click on it takes it: all of the map's ground when it is one sheet of squares (what
//! «Новая карта» and «Новый рельеф» make), else the piece under the cursor, with «вся земля» one step further.
//! Its card sets one material on all of it, Delete takes it away after a question, «Положить землю» lays flat
//! ground inside the map's sky box where there is none.
//!
//! The selection lives here, apart from the brush selection: ground squares carry nothing along, have no move
//! handles and are never caught by a frame.

use std::collections::{BTreeSet, HashMap};
use std::time::Instant;

use bevy::gizmos::config::{GizmoConfig, GizmoConfigGroup, GizmoLineConfig};
use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::actions::{Action, ActionResult, Actions};
use crate::brush::V3;
use crate::brushes::Brushes;
use crate::cmds::Cmd;
use crate::doc::SolidOwner;
use crate::editor::{Editor, Selection};
use crate::icons::{Icon, IconSet};
use crate::scene::{to_bevy, to_source};
use crate::terrain::Terrain;
use crate::ui::theme;

/// Ground squares laid by «Положить землю» run this deep under the surface, as «Новая карта» makes them.
const DEPTH: f64 = 64.0;
/// Density of laid squares: 9×9 points, as «Новая карта».
const POWER: u32 = 3;
/// A vertex of the base material this far from the base blend counts as painted by the brush.
const PAINTED: f64 = 8.0;

use crate::app::newmap::{GROUNDS, GroundPreset};

/// Which of a ready blend's two textures is the ground (0 the first, 255 the second), from «Новая карта».
fn ready_alpha(material: &str) -> Option<f64> {
    crate::app::newmap::preset_of(material).map(|g| g.alpha)
}

/// The map's own content root and its `rh_<map>` material folder. `unsaved` is the refusal for an unsaved map.
pub fn map_own_dir(world: &World, unsaved: &str) -> Result<(std::path::PathBuf, String), String> {
    let map = world.get_resource::<Editor>().ok_or("карта ещё не открыта")?.doc.path.clone();
    let map = std::path::absolute(&map).unwrap_or(map);
    if map.file_stem().is_none_or(|s| s.is_empty()) {
        return Err(unsaved.to_string());
    }
    let l = crate::app::project::locate(&world.resource::<crate::AppPaths>().0, &map);
    let root = l.content_dir();
    let own = crate::content::own_name(&l, &map);
    Ok((root, own))
}

/// The material of ready ground `key` for the open map. Sand and snow are the map's own blends, as «Новая карта»
/// makes them: `<own folder>/ground_<key>` in the resources folder of the map's file as it is now (beside the map
/// when it has no project; after «Сохранить как» the new place), written there unless that very file is there.
fn ground_material(world: &mut World, key: &str) -> Result<(String, &'static GroundPreset), String> {
    let g = GROUNDS.iter().find(|g| g.key == key).ok_or_else(|| format!("ground: {} (not {key})", GROUNDS.iter().map(|g| g.key).collect::<Vec<_>>().join(", ")))?;
    let Some(own) = &g.own else { return Ok((g.material.to_string(), g)) };
    let unsaved = format!("«{}» — это свой материал карты, его файл кладётся в папку рядом с картой. Сохраните карту в файл и выберите снова.", g.label);
    let (root, own_dir) = map_own_dir(world, &unsaved)?;
    // switch the VFS to the map's destination project folder BEFORE reading layers (e.g. after Save As)
    crate::paint::sync_project_root(world, &root);
    let vfs = world.get_resource::<crate::assets::Lib>().map(|l| l.vfs.clone()).ok_or("карта ещё не открыта")?;
    let leaf = format!("ground_{key}");
    let flat = crate::paint::choose_flat_normal_in(world, &root, &own_dir)?;
    let pbr_mat = format!("{own_dir}/{leaf}_pbr");
    let pbr_ok = crate::paint::can_use_pbr_path(&root, &pbr_mat);
    let out = own.vmt_in(Some(&vfs), Some(&flat), pbr_ok.then_some(pbr_mat.as_str()));
    let m = map_blend(world, &leaf, &out, g.label, &unsaved)?;
    Ok((m, g))
}

/// A material of the map's own, `<own folder>/<leaf>`, in the resources folder of the map's file as it is now,
/// written with `text` unless that very file is there. `unsaved` is the refusal for a map not yet in a file.
pub fn map_material(world: &mut World, leaf: &str, text: &str, title: &str, unsaved: &str) -> Result<String, String> {
    let out = crate::paint::BlendVmt { text: text.to_string(), pbr: None, uses_flat: false, flat_tex: None };
    map_blend(world, leaf, &out, title, unsaved)
}

/// Like [`map_material`], also writing the map's shared flat normal and companion `_pbr.vmt` when needed.
pub fn map_blend(world: &mut World, leaf: &str, out: &crate::paint::BlendVmt, title: &str, unsaved: &str) -> Result<String, String> {
    let vfs = world.get_resource::<crate::assets::Lib>().map(|l| l.vfs.clone()).ok_or("карта ещё не открыта")?;
    let (root, own_dir) = map_own_dir(world, unsaved)?;
    let want = format!("{own_dir}/{leaf}");
    let rel = format!("materials/{want}.vmt");
    // the content in memory still reads the folder of the file the map was opened from
    let moved = vfs.project_root().is_none_or(|r| !same_dir(&r, &root));
    if moved {
        crate::wlog!("земля: папка ресурсов карты теперь {}", root.display());
        vfs.set_project(Some(root.clone()));
    }
    let known = vfs.exists(&rel);
    let exists = root.join(&rel).exists();
    let flat_written = if out.uses_flat {
        let flat = match out.flat_tex.clone() {
            Some(f) => f,
            None => crate::paint::choose_flat_normal_in(world, &root, &own_dir)?,
        };
        crate::paint::ensure_flat_normal(&root, &flat)?
    } else {
        false
    };
    let pbr_written = if let (Some(pbr), false) = (&out.pbr, exists) {
        crate::paint::ensure_pbr_vmt(&root, &format!("{want}_pbr"), pbr)?
    } else {
        false
    };
    let written = crate::app::newmap::ensure_vmt(&root, &want, &out.text, title)?;
    if written {
        crate::wlog!("земля: свой материал {want} в {}", root.display());
    }
    if moved || written || flat_written || pbr_written || root.join(&rel).is_file() != vfs.is_project(&rel) {
        crate::content::rescan(world);
    }
    if (!known || written) && world.contains_resource::<crate::brushes::Brushes>() {
        crate::brushes::material_arrived(world, &want);
    }
    Ok(want)
}

fn same_dir(a: &std::path::Path, b: &std::path::Path) -> bool {
    let n = |p: &std::path::Path| crate::vfs::normalize(&p.to_string_lossy()).trim_end_matches('/').to_string();
    n(a) == n(b)
}

/// The material a request names: a ready ground by its key, or any material that can be ground.
fn wanted(world: &mut World, r: &GroundReq) -> Result<String, String> {
    match r.ground.as_deref().filter(|k| !k.is_empty()) {
        Some(k) => ground_material(world, k).map(|(m, _)| m),
        None => {
            let m = r.material.clone().map(|m| m.trim().to_string()).unwrap_or_default();
            if let Some(why) = crate::app::newmap::ground_refusal(&m) {
                return Err(why.into());
            }
            Ok(m)
        }
    }
}

#[derive(Deserialize, Default, Clone, Debug)]
pub struct GroundReq {
    /// info, select (brush; all; add), clear, material (ground or material, painted), scale, ask_delete (on), delete,
    /// lay_open (on), lay (ground or material).
    pub op: String,
    #[serde(default)]
    pub brush: Option<u64>,
    #[serde(default)]
    pub all: bool,
    #[serde(default)]
    pub add: bool,
    #[serde(default)]
    pub material: Option<String>,
    /// A ready ground of «Новая карта» by key: grass, dirt, mud, sand, rock, snow.
    #[serde(default)]
    pub ground: Option<String>,
    /// material: also the squares the brush put on another blend, and the brush's paint wiped.
    #[serde(default)]
    pub painted: Option<bool>,
    #[serde(default)]
    pub on: Option<bool>,
    /// scale: the texture scale of the ground's picture, u and v alike (0.25 is the usual one).
    #[serde(default)]
    pub scale: Option<f64>,
    /// size: the piece's new low and high corners across, in units (whole squares are kept).
    #[serde(default)]
    pub lo: Option<[f64; 2]>,
    #[serde(default)]
    pub hi: Option<[f64; 2]>,
    /// size: the piece's new length east-west and north-south in units, about its middle; add: the new ground's.
    #[serde(default)]
    pub size: Option<[f64; 2]>,
    /// size: take away what stands on the ground that goes, instead of asking.
    #[serde(default)]
    pub drop: bool,
    /// add: east, west, north, south (beside the selected ground), below, above (a tier), at (corner `at`).
    #[serde(default)]
    pub place: Option<String>,
    /// add: beside, how much higher than the ground it joins; at, the height of its top (units).
    #[serde(default)]
    pub rise: Option<f64>,
    #[serde(default)]
    pub at: Option<[f64; 2]>,
    /// add: only where it would go and whether it fits.
    #[serde(default)]
    pub dry: bool,
    /// link: the sky box of the tier to cross to.
    #[serde(default)]
    pub tier: Option<usize>,
    /// Internal drag-start snapshot captured at handle press; never accepted from the control port.
    #[serde(skip)]
    pub(crate) drag_base: Option<crate::groundsize::DragBase>,
}

/// What the card shows about the selected ground.
#[derive(Clone, Debug, Default)]
pub struct GroundView {
    pub count: usize,
    /// Ground squares of the whole map.
    pub all: usize,
    pub whole: bool,
    /// The map's ground is one sheet: a click takes all of it.
    pub sheet: bool,
    pub lo: V3,
    pub hi: V3,
    /// The most common material of the selected squares (normalised), the base layer.
    pub base: String,
    /// Selected squares in another material: put there by the brush.
    pub other: usize,
    /// The texture scale all selected squares share; None when they differ.
    pub scale: Option<f64>,
    /// Points of base squares the brush painted away from the base.
    pub dabs: usize,
    /// A sky box floor closes the map under the ground.
    pub sealed: bool,
    /// Squares «Положить землю» would lay now.
    pub can_lay: usize,
    /// The selected piece of grid squares, whose size the card sets: its corners across.
    pub piece: Option<([f64; 2], [f64; 2])>,
    /// How many more grounds of its size the map takes, in words.
    pub room: Option<String>,
    /// Sky boxes on the map: more than one, and a crossing can be made.
    pub tiers: usize,
}

#[derive(Resource, Default)]
pub struct GroundSel {
    pub ids: BTreeSet<u64>,
    /// The square the click took it at.
    pub seed: Option<u64>,
    /// Delete waits for an answer.
    pub ask: bool,
    /// «и закрашенное тоже» on the card.
    pub painted_too: bool,
    /// «Положить землю» is open, with the chosen ready ground (index into GROUNDS).
    pub lay: Option<usize>,
    /// What the last change said (the card shows it until the selection changes).
    pub note: Option<String>,
    pub view: GroundView,
    last_click: Option<(Instant, u64)>,
    seen: Option<(u64, u64, u64)>,
    drawn: Option<(u64, u64, u64)>,
    outline: Vec<Vec<Vec3>>,
    tint: Vec<Entity>,
    tint_mat: Option<Handle<StandardMaterial>>,
    sheet_cache: Option<(u64, bool, usize)>,
    loads: u64,
    /// The brushes' revision the note speaks of: an undo or another change takes the note away.
    note_rev: u64,
    /// The brushes' revision the selection was last checked against.
    pruned: u64,
}

impl GroundReq {
    /// The ready ground asked for, or the material picked, is one of the maps' own blends.
    pub fn own_blend(&self) -> bool {
        self.ground.as_deref().is_some_and(|k| GROUNDS.iter().any(|g| g.key == k && g.own.is_some()))
            || self.material.as_deref().and_then(crate::app::newmap::preset_of).is_some_and(|g| g.own.is_some())
    }
}

impl GroundSel {
    fn key(&self) -> u64 {
        self.ids.iter().fold(self.ids.len() as u64, |h, id| h.wrapping_mul(1_000_003).wrapping_add(*id))
    }
}

#[derive(Default, Reflect, GizmoConfigGroup)]
struct Outline;

#[derive(Default, Reflect, GizmoConfigGroup)]
struct OutlineDark;

#[derive(Component)]
struct GroundTint;

pub fn add(app: &mut App) {
    app.insert_gizmo_config(OutlineDark, GizmoConfig { depth_bias: -0.0004, line: GizmoLineConfig { width: 6.0, ..default() }, ..default() })
        .insert_gizmo_config(Outline, GizmoConfig { depth_bias: -0.0006, line: GizmoLineConfig { width: 2.5, ..default() }, ..default() })
        .init_resource::<GroundSel>()
        .add_systems(Update, (refresh.after(crate::actions::run_actions), draw.after(refresh), draw_lines.after(draw), publish.after(refresh)))
        .add_systems(bevy_egui::EguiPrimaryContextPass, windows.run_if(|s: Res<crate::app::Session>| !s.start));
}

fn src(o: Vec3, d: Vec3) -> (V3, V3) {
    let (a, b) = (to_source(o), to_source(d));
    ([a[0] as f64, a[1] as f64, a[2] as f64], [b[0] as f64, b[1] as f64, b[2] as f64])
}

/// The ground squares of the map: world brushes with a displaced side, not hidden.
pub fn all_ground(world: &World) -> BTreeSet<u64> {
    let (Some(t), Some(ed)) = (world.get_resource::<Terrain>(), world.get_resource::<Editor>()) else { return BTreeSet::new() };
    let hidden = world.get_resource::<Brushes>().map(|b| &b.hidden);
    // paint on the sides of blocks is not ground: it goes with its block
    t.by_solid.iter().filter(|(_, ps)| !ps.iter().any(|&i| t.patches[i].sheet)).map(|(id, _)| *id).filter(|id| matches!(ed.doc.solid_owner(*id), Some(SolidOwner::World)) && ed.doc.solid(*id).is_some() && !hidden.is_some_and(|h| h.contains(id))).collect()
}

/// The ground square a Bevy-space ray meets first, and how far along it.
pub fn hit(world: &World, o: Vec3, d: Vec3) -> Option<(u64, f64)> {
    let t = world.get_resource::<Terrain>()?;
    let ed = world.get_resource::<Editor>()?;
    let b = world.get_resource::<Brushes>();
    let (os, ds) = src(o, d);
    let mut best: Option<(u64, f64)> = None;
    for p in &t.patches {
        if p.sheet || b.is_some_and(|b| b.hidden.contains(&p.solid)) || !matches!(ed.doc.solid_owner(p.solid), Some(SolidOwner::World)) {
            continue;
        }
        if let Some(h) = p.ray(os, ds, best.map_or(1e7, |b| b.1)) {
            best = Some((p.solid, h));
        }
    }
    best
}

/// Whether the map's ground is one sheet: every square a world brush with one displaced side facing up, their
/// boxes joined into one piece. Cached per brush revision.
fn sheet(world: &mut World) -> (bool, usize) {
    let rev = world.get_resource::<Editor>().map_or(0, |e| e.doc.solids_rev()) ^ crate::terrain::LOADS.load(std::sync::atomic::Ordering::Relaxed).wrapping_mul(0x9e37_79b9);
    if let Some((r, s, n)) = world.resource::<GroundSel>().sheet_cache {
        if r == rev {
            return (s, n);
        }
    }
    let all = all_ground(world);
    let s = is_sheet(world, &all);
    world.resource_mut::<GroundSel>().sheet_cache = Some((rev, s, all.len()));
    (s, all.len())
}

fn is_sheet(world: &World, all: &BTreeSet<u64>) -> bool {
    let (Some(t), Some(b)) = (world.get_resource::<Terrain>(), world.get_resource::<Brushes>()) else { return false };
    if all.is_empty() {
        return false;
    }
    for id in all {
        let ps = &t.by_solid[id];
        if ps.len() != 1 || t.patches[ps[0]].normal[2] < 0.7 {
            return false;
        }
    }
    let boxes: Vec<(V3, V3)> = all.iter().filter_map(|id| b.info.get(id).map(|i| (i.geo.lo, i.geo.hi))).collect();
    if boxes.len() != all.len() {
        return false;
    }
    // joined through boxes that touch, found cell by cell
    let cell = |x: f64| (x / crate::disp_make::TILE).floor() as i64;
    let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (k, (lo, hi)) in boxes.iter().enumerate() {
        for x in cell(lo[0] - 1.0)..=cell(hi[0] + 1.0) {
            for y in cell(lo[1] - 1.0)..=cell(hi[1] + 1.0) {
                grid.entry((x, y)).or_default().push(k);
            }
        }
    }
    let touch = |a: usize, c: usize| (0..3).all(|k| boxes[a].0[k] <= boxes[c].1[k] + 1.0 && boxes[c].0[k] <= boxes[a].1[k] + 1.0);
    let mut seen = vec![false; boxes.len()];
    let mut todo = vec![0usize];
    seen[0] = true;
    let mut n = 1;
    while let Some(a) = todo.pop() {
        let (lo, hi) = boxes[a];
        for x in cell(lo[0] - 1.0)..=cell(hi[0] + 1.0) {
            for y in cell(lo[1] - 1.0)..=cell(hi[1] + 1.0) {
                for &c in grid.get(&(x, y)).into_iter().flatten() {
                    if !seen[c] && touch(a, c) {
                        seen[c] = true;
                        n += 1;
                        todo.push(c);
                    }
                }
            }
        }
    }
    n == boxes.len()
}

/// Takes `ids` as the selection; the thing and block selections are let go.
fn take(world: &mut World, ids: BTreeSet<u64>, seed: Option<u64>) {
    if world.get_resource::<crate::brushes::BrushSel>().is_some_and(|s| !s.ids.is_empty()) {
        let _ = crate::brushes::op(world, crate::brushes::BrushReq { op: "clear".into(), ..Default::default() });
    }
    if !world.resource::<Selection>().ids.is_empty() {
        world.resource_mut::<Selection>().ids.clear();
    }
    let mut g = world.resource_mut::<GroundSel>();
    if g.ids != ids {
        g.note = None;
        g.ask = false;
    }
    g.ids = ids;
    g.seed = seed;
    crate::ui::open_card(world);
}

pub fn clear(world: &mut World) {
    if let Some(mut g) = world.get_resource_mut::<GroundSel>() {
        if !g.ids.is_empty() || g.ask {
            g.ids.clear();
            g.seed = None;
            g.ask = false;
            g.note = None;
        }
    }
}

/// Another map goes in: the squares, «Положить землю» and a half double click belonged to the old one.
pub fn map_replaced(world: &mut World) {
    if let Some(mut g) = world.get_resource_mut::<GroundSel>() {
        g.ids.clear();
        g.seed = None;
        g.ask = false;
        g.note = None;
        g.lay = None;
        g.last_click = None;
    }
}

pub fn selected(world: &World) -> bool {
    world.get_resource::<GroundSel>().is_some_and(|g| !g.ids.is_empty())
}

/// What a click on square `id` takes: the whole ground of a one-sheet map, else the flat piece of it, else that
/// square; a second click on the same square within half a second, the whole ground.
fn select_at(world: &mut World, id: u64, add: bool) {
    let now = Instant::now();
    let double = world.resource::<GroundSel>().last_click.is_some_and(|(at, last)| last == id && now.duration_since(at).as_secs_f32() < 0.5);
    world.resource_mut::<GroundSel>().last_click = Some((now, id));
    let (sheet, _) = sheet(world);
    let cur = world.resource::<GroundSel>().ids.clone();
    let ids = if add && !cur.is_empty() {
        let mut s = cur;
        if !s.remove(&id) {
            s.insert(id);
        }
        s
    } else if sheet || double {
        all_ground(world)
    } else {
        // several flat pieces (ground beside ground, tiers): the piece clicked
        crate::groundsize::piece_ids(world, id).filter(|p| p.len() > 1 && is_sheet(world, p)).unwrap_or_else(|| BTreeSet::from([id]))
    };
    if ids.is_empty() {
        clear(world);
    } else {
        take(world, ids, Some(id));
    }
}

/// A click with «Выбор» that found no thing and no block: the ground under it, when nothing pickable stands in
/// front of it and the work mode picks ground.
pub fn click(world: &mut World, o: Vec3, d: Vec3, shift: bool) -> bool {
    let tool_ok = world.get_resource::<crate::ui::UiState>().is_some_and(|u| matches!(u.tool, crate::ui::Tool::Select | crate::ui::Tool::Move | crate::ui::Tool::Rotate));
    if !tool_ok || !crate::modes::current(world).picks(crate::modes::Thing::Ground) {
        return false;
    }
    let Some((id, t)) = hit(world, o, d) else { return false };
    let (os, ds) = src(o, d);
    if world.get_resource::<Brushes>().and_then(|b| b.pick_ray(os, ds)).is_some_and(|(_, tb)| tb + 1.0 < t) {
        return false;
    }
    // other solid scenery in front (a cliff of another entity, a static model) hides the ground
    if world.resource::<Editor>().world_bvh.ray(o, d, 1e7).is_some_and(|h| (h.t as f64) + 4.0 < t) {
        return false;
    }
    select_at(world, id, shift);
    true
}

/// Generic actions meant for the selected ground: Delete asks (or deletes, from the control port), any selection
/// change lets the ground go.
pub fn route(world: &mut World, action: &Action, from_ui: bool) -> Option<Action> {
    if !selected(world) {
        return None;
    }
    match action {
        Action::Delete { ids: None } if world.resource::<Selection>().ids.is_empty() && world.get_resource::<crate::brushes::BrushSel>().is_none_or(|s| s.ids.is_empty()) => {
            Some(Action::GroundSel(GroundReq { op: if from_ui { "ask_delete" } else { "delete" }.into(), ..Default::default() }))
        }
        Action::Select { .. } => {
            clear(world);
            None
        }
        _ => None,
    }
}

/// Commands of the ground, and the generic ones that mean the selected ground. True when handled here.
pub fn command(world: &mut World, c: Cmd) -> bool {
    let only_ground = selected(world) && world.resource::<Selection>().ids.is_empty() && world.get_resource::<crate::brushes::BrushSel>().is_none_or(|s| s.ids.is_empty());
    let push = |world: &mut World, op: &str| world.resource_mut::<Actions>().push(Action::GroundSel(GroundReq { op: op.into(), ..Default::default() }));
    match c {
        Cmd::GroundSelect | Cmd::GroundMaterial | Cmd::GroundScale => {
            world.resource_mut::<Actions>().push(Action::GroundSel(GroundReq { op: "select".into(), all: true, ..Default::default() }));
            crate::ui::open_card(world);
        }
        Cmd::GroundDelete => {
            world.resource_mut::<Actions>().push(Action::GroundSel(GroundReq { op: "select".into(), all: true, ..Default::default() }));
            push(world, "ask_delete");
        }
        Cmd::GroundLay => push(world, "lay_open"),
        Cmd::GroundAdd => push(world, "add_open"),
        Cmd::Delete if only_ground => push(world, "ask_delete"),
        Cmd::Deselect if only_ground => clear(world),
        _ => return false,
    }
    true
}

pub fn op(world: &mut World, r: GroundReq) -> ActionResult {
    if !world.contains_resource::<Editor>() || !world.contains_resource::<Terrain>() {
        return Err("карта ещё не открыта".into());
    }
    match r.op.as_str() {
        "" | "info" => {}
        "select" => {
            if r.all {
                let all = all_ground(world);
                if all.is_empty() {
                    return Err("на карте нет земли".into());
                }
                take(world, all, None);
            } else {
                let id = r.brush.ok_or("brush или all")?;
                if !all_ground(world).contains(&id) {
                    return Err(format!("{id}: это не земля"));
                }
                select_at(world, id, r.add);
            }
        }
        "clear" => clear(world),
        "material" => {
            if !selected(world) {
                return Err("выберите землю".into());
            }
            let m = wanted(world, &r)?;
            let painted = r.painted.unwrap_or(world.resource::<GroundSel>().painted_too);
            set_material(world, &m, painted)?;
        }
        "scale" => {
            if !selected(world) {
                return Err("выберите землю".into());
            }
            set_scale(world, r.scale.ok_or("scale: число")?)?;
        }
        "painted" => world.resource_mut::<GroundSel>().painted_too = r.on.unwrap_or(true),
        "ask_delete" => {
            let on = r.on.unwrap_or(true);
            if on && !selected(world) {
                return Err("выберите землю".into());
            }
            world.resource_mut::<GroundSel>().ask = on;
        }
        "delete" => delete(world)?,
        "lay_open" => {
            let on = r.on.unwrap_or(true);
            world.resource_mut::<GroundSel>().lay = on.then_some(0);
        }
        "lay" => {
            let r = if r.ground.is_none() && r.material.is_none() { GroundReq { ground: Some(GROUNDS[0].key.into()), ..r } } else { r };
            lay(world, &r)?;
        }
        "size" => {
            let out = crate::groundsize::resize_with_base(world, r.lo, r.hi, r.size, r.drop, r.drag_base)?;
            refresh_view(world, true);
            let mut v = info(world);
            v["size"] = out;
            return Ok(v);
        }
        "size_cancel" => crate::groundsize::cancel_ask(world),
        "add_open" => crate::groundadd::open(world, r.on.unwrap_or(true)),
        "add_own" => {
            let m = r.material.clone().unwrap_or_default();
            if let Some(why) = crate::app::newmap::ground_refusal(&m) {
                return Err(why.into());
            }
            let mut u = world.resource_mut::<crate::groundadd::AddUi>();
            u.own = Some(m);
            u.open = true;
        }
        "link" => {
            let out = crate::groundadd::link(world, r.tier)?;
            refresh_view(world, true);
            let mut v = info(world);
            v["link"] = out;
            return Ok(v);
        }
        "add_mouse" => {
            let mut u = world.resource_mut::<crate::groundadd::AddUi>();
            u.placing = r.on.unwrap_or(true);
            u.ghost = None;
        }
        "add" => {
            let out = match crate::groundadd::op(world, &r) {
                Ok(v) => v,
                Err(e) => {
                    world.resource_mut::<crate::groundadd::AddUi>().note = Some(e.clone());
                    return Err(e);
                }
            };
            refresh_view(world, true);
            let mut v = info(world);
            v["add"] = out;
            return Ok(v);
        }
        o => return Err(format!("unknown ground op {o}")),
    }
    refresh_view(world, true);
    Ok(info(world))
}

/// The material a request names (a ready ground by key, or any material that can be ground).
pub fn wanted_material(world: &mut World, r: &GroundReq) -> Result<String, String> {
    wanted(world, r)
}

/// The card's line under the ground, until the brushes change again.
pub fn say_note(world: &mut World, text: String) {
    say(world, text);
}

/// The selection after the squares under it changed: `ids` that are still ground.
pub fn reselect(world: &mut World, ids: BTreeSet<u64>) {
    world.resource_mut::<GroundSel>().sheet_cache = None;
    let all = all_ground(world);
    let ids: BTreeSet<u64> = ids.into_iter().filter(|i| all.contains(i)).collect();
    if ids.is_empty() {
        clear(world);
    } else {
        let seed = world.resource::<GroundSel>().seed.filter(|s| ids.contains(s));
        take(world, ids, seed);
    }
}

fn say(world: &mut World, text: String) {
    let rev = world.resource::<Editor>().doc.solids_rev();
    let mut g = world.resource_mut::<GroundSel>();
    g.note = Some(text);
    g.note_rev = rev;
}

fn info(world: &World) -> Value {
    let g = world.resource::<GroundSel>();
    let v = &g.view;
    json!({
        "ids": g.ids.iter().collect::<Vec<_>>(), "count": g.ids.len(), "seed": g.seed, "whole": v.whole, "sheet": v.sheet, "all": v.all,
        "base": v.base, "other": v.other, "scale": v.scale, "dabs": v.dabs, "sealed": v.sealed, "can_lay": v.can_lay,
        "lo": v.lo, "hi": v.hi, "ask": g.ask, "lay": g.lay, "painted_too": g.painted_too, "note": g.note,
        "piece": v.piece.map(|(l, h)| json!({"lo": l, "hi": h})), "sizing": crate::groundsize::state(world), "room": v.room, "tiers": v.tiers,
        "adding": crate::groundadd::state(world),
        "outline": g.outline.iter().map(|l| l.len()).sum::<usize>(), "tint": !g.tint.is_empty(),
    })
}

/// One material on the selected ground, one undo step. The base layer (squares in the most common material)
/// takes it; the brush's paint on them is kept: the blend is mapped so the base shows the new ground and a fully
/// painted point the new material's other texture. Squares the brush put on another blend keep it unless
/// `painted`, which also wipes the paint: one even ground.
fn set_material(world: &mut World, material: &str, painted: bool) -> Result<(), String> {
    let ids = world.resource::<GroundSel>().ids.clone();
    if ids.is_empty() {
        return Err("выберите землю".into());
    }
    let want = crate::vfs::normalize(material);
    let (list, base, a0) = {
        let t = world.resource::<Terrain>();
        let list: Vec<usize> = ids.iter().flat_map(|id| t.by_solid.get(id).cloned().unwrap_or_default()).collect();
        let (base, a0) = base_of(t, &list);
        (list, base, a0)
    };
    let a1 = ready_alpha(material).unwrap_or(a0);
    // the base blend goes to the new ground's, a point painted all the way to the other end goes to the other end
    let k = if (255.0 - 2.0 * a0).abs() < 1e-6 { 1.0 } else { (255.0 - 2.0 * a1) / (255.0 - 2.0 * a0) };
    let mut touched = BTreeSet::new();
    world.resource_scope(|_, mut t: Mut<Terrain>| {
        for &i in &list {
            let p = &mut t.patches[i];
            if !painted && p.material != base {
                continue;
            }
            let alpha: Vec<f64> = p.alpha.iter().map(|a| if painted { a1 } else { (a1 + (a - a0) * k).clamp(0.0, 255.0) }).collect();
            let same = p.material == want && alpha.iter().zip(&p.alpha).all(|(x, y)| (x - y).abs() < 0.005);
            if same {
                continue;
            }
            p.material = material.to_string();
            p.alpha = alpha;
            touched.insert(i);
        }
    });
    if touched.is_empty() {
        say(world, "Земля уже такая: ничего не изменилось".into());
        return Ok(());
    }
    let n = touched.len();
    crate::sculpt::write_as(world, &touched, None, "Материал земли");
    let name = crate::app::newmap::preset_of(material).map_or_else(|| crate::ui::matrow::short(material), |g| g.label.to_string());
    say(world, format!("Материал «{name}»: {}", crate::names::count(n, "кусок", "куска", "кусков")));
    Ok(())
}

/// The texture scale a new face gets: the card's «обычно», ×1.
pub const SCALE_NORMAL: f64 = 0.25;
/// The card's ready sizes of the picture, as texture scales.
const SCALES: [(&str, f64); 4] = [("мелко", 0.125), ("обычно", SCALE_NORMAL), ("крупно", 0.5), ("очень крупно", 1.0)];
const SCALE_MIN: f64 = 0.02;
const SCALE_MAX: f64 = 8.0;

/// The `uaxis` and `vaxis` scales of every displaced side of a brush text.
fn disp_scales(text: &str) -> Vec<(f64, f64)> {
    let lines: Vec<&str> = text.lines().collect();
    let num = |v: &str| v.rsplit(']').next()?.trim().parse::<f64>().ok();
    crate::disp_make::side_spans(&lines)
        .iter()
        .filter(|s| s.disp.is_some())
        .filter_map(|s| {
            let get = |key: &str| lines[s.start..=s.end.min(lines.len() - 1)].iter().find_map(|l| crate::disp_make::kv(l).filter(|(k, _)| *k == key).and_then(|(_, v)| num(v)));
            Some((get("uaxis")?, get("vaxis")?))
        })
        .collect()
}

/// The scale the brushes' displaced sides share, None when they differ (or u and v differ on one).
fn common_scale<'a>(texts: impl IntoIterator<Item = &'a str>) -> Option<f64> {
    let mut out: Option<f64> = None;
    for (u, v) in texts.into_iter().flat_map(disp_scales) {
        if (u - v).abs() > 1e-4 || out.is_some_and(|o| (o - u).abs() > 1e-4) {
            return None;
        }
        out = Some(u);
    }
    out
}

/// The brush text with the texture of every displaced side at `scale`, u and v alike; other sides are left as they
/// are. Each shift is multiplied with the coordinate, so the picture grows about the same point of the world on every
/// patch and neighbours that met before still meet.
fn with_disp_scale(text: &str, scale: f64) -> String {
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = text.split(nl).map(|l| l.to_string()).collect();
    let spans: Vec<(usize, usize)> = {
        let v: Vec<&str> = lines.iter().map(|l| l.as_str()).collect();
        crate::disp_make::side_spans(&v).iter().filter(|s| s.disp.is_some()).map(|s| (s.start, s.end.min(v.len() - 1))).collect()
    };
    for (a, b) in spans {
        for l in &mut lines[a..=b] {
            let Some((k, v)) = crate::disp_make::kv(l).map(|(k, v)| (k.to_string(), v.to_string())) else { continue };
            if k != "uaxis" && k != "vaxis" {
                continue;
            }
            let Some(old) = v.rsplit(']').next().and_then(|s| s.trim().parse::<f64>().ok()).filter(|s| s.abs() > 1e-9) else { continue };
            if (old - scale).abs() < 1e-9 {
                continue;
            }
            if let Some(n) = crate::paint::rescale_axis(&v, old / scale) {
                let indent = l[..l.len() - l.trim_start().len()].to_string();
                *l = format!("{indent}\"{k}\" \"{n}\"");
            }
        }
    }
    lines.join(nl)
}

/// The picture on the selected ground at texture scale `scale`, one undo step.
fn set_scale(world: &mut World, scale: f64) -> Result<(), String> {
    let ids = world.resource::<GroundSel>().ids.clone();
    if ids.is_empty() {
        return Err("выберите землю".into());
    }
    if !scale.is_finite() || scale <= 0.0 {
        return Err("размер рисунка: нужно число больше нуля".into());
    }
    let scale = scale.clamp(SCALE_MIN, SCALE_MAX);
    let solids: Vec<(u64, Option<String>, SolidOwner)> = {
        let ed = world.resource::<Editor>();
        ids.iter()
            .filter_map(|id| {
                let text = ed.doc.solid(*id)?;
                let owner = ed.doc.solid_owner(*id)?.clone();
                let new = with_disp_scale(text, scale);
                (new != text).then_some((*id, Some(new), owner))
            })
            .collect()
    };
    if solids.is_empty() {
        say(world, "Рисунок уже такого размера: ничего не изменилось".into());
        return Ok(());
    }
    let n = solids.len();
    crate::editor::apply_mixed_stroke(world, "Размер рисунка земли", Vec::new(), solids, None)?;
    say(world, format!("Размер рисунка {}: {}", scale_words(scale), crate::names::count(n, "кусок", "куска", "кусков")));
    Ok(())
}

/// A texture scale in the card's words: «×2 (крупно)», «×1,5».
fn scale_words(scale: f64) -> String {
    let x = format!("×{}", crate::names::num(scale / SCALE_NORMAL, 2));
    match SCALES.iter().find(|(_, s)| (s - scale).abs() < 1e-6) {
        Some((w, _)) => format!("{x} ({})", crate::lang::tr_in(w, "рисунок")),
        None => x,
    }
}

/// The most common material of the patches and the most common blend on them.
fn base_of(t: &Terrain, list: &[usize]) -> (String, f64) {
    let mut mats: HashMap<&str, usize> = HashMap::new();
    for &i in list {
        *mats.entry(t.patches[i].material.as_str()).or_default() += 1;
    }
    let base = mats.into_iter().max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(a.0))).map(|(m, _)| m.to_string()).unwrap_or_default();
    let mut alphas: HashMap<i64, usize> = HashMap::new();
    for &i in list {
        if t.patches[i].material == base {
            for a in &t.patches[i].alpha {
                *alphas.entry(a.round() as i64).or_default() += 1;
            }
        }
    }
    let a0 = alphas.into_iter().max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(&a.0))).map_or(0.0, |(a, _)| a as f64);
    (base, a0)
}

fn delete(world: &mut World) -> Result<(), String> {
    let ids = world.resource::<GroundSel>().ids.clone();
    if ids.is_empty() {
        return Err("выберите землю".into());
    }
    let solids: Vec<(u64, Option<String>, SolidOwner)> = {
        let ed = world.resource::<Editor>();
        ids.iter().filter_map(|id| ed.doc.solid(*id).and(ed.doc.solid_owner(*id)).map(|o| (*id, None, o.clone()))).collect()
    };
    crate::editor::apply_mixed(world, "Удалить землю", vec![], solids)?;
    clear(world);
    Ok(())
}

/// The inside of the map's sky box, the box «Новая карта» puts round it: its floor slab and four walls, each
/// spanning the whole map. (x0, y0, x1, y1) and the height of the ground's top: the floor's top plus the ground's
/// depth.
fn shell(world: &World) -> Option<([f64; 4], f64)> {
    let b = world.get_resource::<Brushes>()?;
    let ed = world.get_resource::<Editor>()?;
    let boxes: Vec<(V3, V3)> = b.info.iter().filter(|(id, i)| !i.geo.disp && matches!(ed.doc.solid_owner(**id), Some(SolidOwner::World))).map(|(_, i)| (i.geo.lo, i.geo.hi)).collect();
    let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
    for (a, c) in &boxes {
        for k in 0..3 {
            lo[k] = lo[k].min(a[k]);
            hi[k] = hi[k].max(c[k]);
        }
    }
    let ext = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
    if ext.iter().any(|e| *e < 256.0) {
        return None;
    }
    let spans = |a: &V3, c: &V3, k: usize| c[k] - a[k] >= ext[k] * 0.95;
    let floor = boxes.iter().filter(|(a, c)| a[2] <= lo[2] + 1.0 && spans(a, c, 0) && spans(a, c, 1) && c[2] - a[2] < ext[2] * 0.25).map(|(_, c)| c[2]).fold(f64::MIN, f64::max);
    if floor == f64::MIN {
        return None;
    }
    // a wall: thin across, spanning along and up
    let wall = |side: usize, low: bool| -> Option<f64> {
        let along = 1 - side;
        let v: Vec<f64> = boxes
            .iter()
            .filter(|(a, c)| spans(a, c, along) && c[2] - a[2] >= ext[2] * 0.5 && c[side] - a[side] < ext[side] * 0.25 && if low { a[side] <= lo[side] + 1.0 } else { c[side] >= hi[side] - 1.0 })
            .map(|(a, c)| if low { c[side] } else { a[side] })
            .collect();
        if v.is_empty() { None } else if low { Some(v.iter().copied().fold(f64::MIN, f64::max)) } else { Some(v.iter().copied().fold(f64::MAX, f64::min)) }
    };
    let r = [wall(0, true)?, wall(1, true)?, wall(0, false)?, wall(1, false)?];
    (r[2] - r[0] >= 256.0 && r[3] - r[1] >= 256.0).then_some((r, floor + DEPTH))
}

/// The squares «Положить землю» lays: in every sky box «Новая карта» or a new tier made, cut as «Новая карта» cuts
/// them, where no ground lies already; each with its ground's top. A map whose boxes are not recognised falls back
/// to the walls round the whole map.
fn lay_plan(world: &mut World) -> Option<Vec<([f64; 4], f64)>> {
    let f = crate::groundsize::found(world);
    let boxes: Vec<([f64; 4], f64, [f64; 2])> = if f.shells.is_empty() {
        let (r, top) = shell(world)?;
        vec![(r, top, [f64::MIN, f64::MAX])]
    } else {
        f.shells.iter().map(|s| ([s.lo[0], s.lo[1], s.hi[0], s.hi[1]], ground_top(&f, s), [s.lo[2], s.hi[2]])).collect()
    };
    let t = world.get_resource::<Terrain>()?;
    let all = all_ground(world);
    // what is drawn and what is in the map: a hidden square is not drawn but still lies there
    let mut have: Vec<(V3, V3)> = all.iter().flat_map(|id| t.by_solid.get(id).into_iter().flatten()).map(|&i| (t.patches[i].lo, t.patches[i].hi)).collect();
    have.extend(f.tiles.iter().map(|t| (t.lo, t.hi)));
    have.extend(f.items.iter().filter(|i| i.ground).map(|i| (i.lo, i.hi)));
    Some(boxes.iter().flat_map(|(r, top, z)| lay_cells(*r, *z, &have).into_iter().map(move |c| (c, *top))).collect())
}

/// The height most of the ground squares in sky box `s` have their top at; on an empty box the one «Новая карта»
/// gives, the box's floor plus the ground's depth. A box grown down for a lower piece keeps its ground's height.
fn ground_top(f: &crate::bounds::Found, s: &crate::bounds::Shell) -> f64 {
    let mut n: HashMap<i64, usize> = HashMap::new();
    for t in crate::bounds::tiles_of(f, s) {
        *n.entry(t.hi[2].round() as i64).or_default() += 1;
    }
    n.into_iter().max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(&a.0))).map_or(s.lo[2] + DEPTH, |(z, _)| z as f64)
}

/// The squares of `r` cut as «Новая карта» cuts them that no ground of `have` between heights `z` covers.
fn lay_cells(r: [f64; 4], z: [f64; 2], have: &[(V3, V3)]) -> Vec<[f64; 4]> {
    let cut = |a: f64, b: f64| -> Vec<f64> {
        let n = ((b - a) / crate::disp_make::TILE).ceil().max(1.0) as usize;
        (0..=n).map(|i| a + (b - a) * i as f64 / n as f64).collect()
    };
    let (xs, ys) = (cut(r[0], r[2]), cut(r[1], r[3]));
    // ground of another tier lies right under or over this box and must not count
    let have: Vec<(V3, V3)> = have.iter().filter(|(a, c)| c[2] > z[0] - 1.0 && a[2] < z[1] + 1.0).copied().collect();
    let cell = |v: f64| (v / crate::disp_make::TILE).floor() as i64;
    let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (k, (a, c)) in have.iter().enumerate() {
        for gx in cell(a[0])..=cell(c[0]) {
            for gy in cell(a[1])..=cell(c[1]) {
                grid.entry((gx, gy)).or_default().push(k);
            }
        }
    }
    let mut out = Vec::new();
    for x in xs.windows(2) {
        for y in ys.windows(2) {
            let near = (cell(x[0])..=cell(x[1])).flat_map(|gx| (cell(y[0])..=cell(y[1])).map(move |gy| (gx, gy)));
            let taken = near.flat_map(|g| grid.get(&g).into_iter().flatten()).any(|&k| {
                let (a, c) = &have[k];
                a[0] < x[1] - 1.0 && c[0] > x[0] + 1.0 && a[1] < y[1] - 1.0 && c[1] > y[0] + 1.0
            });
            if !taken {
                out.push([x[0], y[0], x[1], y[1]]);
            }
        }
    }
    out
}

/// Flat ground of the asked material where the plan finds none, one undo step; the new ground is selected.
fn lay(world: &mut World, r: &GroundReq) -> Result<(), String> {
    let Some(tiles) = lay_plan(world) else {
        return Err("Не нашёл, где у этой карты края: землю целиком кладут на карте из «Новой карты». Здесь нарисуйте её — «Новый рельеф».".into());
    };
    if tiles.is_empty() {
        return Err("Земля уже лежит по всей карте".into());
    }
    crate::disp_new::budget(world.get_resource::<Terrain>().map_or(0, |t| t.patches.len()), tiles.len())?;
    let material = wanted(world, r)?;
    let material = material.as_str();
    let alpha = ready_alpha(material).unwrap_or(0.0);
    let scale = crate::app::newmap::light_scale(all_ground(world).len() + tiles.len());
    let mut solids = Vec::new();
    for (r, top) in &tiles {
        let top = *top;
        let (sid, text) = {
            let mut ed = world.resource_mut::<Editor>();
            let sid = ed.doc.alloc_id();
            let sides: Vec<u64> = (0..6).map(|_| ed.doc.alloc_id()).collect();
            let nl = ed.doc.line_break();
            (sid, crate::app::newmap::with_light_scale(&crate::water::box_text(sid, &sides, [r[0], r[1], top - DEPTH], [r[2], r[3], top], material, nl), scale))
        };
        let d = crate::disp_make::with_disp_rows(&text, 0, POWER, None)?;
        let d = if alpha != 0.0 { crate::disp_make::set_alphas(&d, alpha) } else { d };
        solids.push((sid, Some(d), SolidOwner::World));
    }
    let ids: BTreeSet<u64> = solids.iter().map(|s| s.0).collect();
    crate::brushes::ensure_material(world, material);
    crate::editor::apply_mixed(world, "Положить землю", vec![], solids)?;
    let mut g = world.resource_mut::<GroundSel>();
    g.lay = None;
    g.sheet_cache = None;
    drop(g);
    let (sheet, _) = sheet(world);
    let take_ids = if sheet { all_ground(world) } else { ids };
    take(world, take_ids, None);
    let n = tiles.len();
    say(world, format!("Положено {}", crate::names::count(n, "кусок земли", "куска земли", "кусков земли")));
    Ok(())
}

// ------------------------------------------------------------------------------------------ keeping it current

fn refresh(world: &mut World) {
    if !world.contains_resource::<GroundSel>() {
        return;
    }
    let loads = crate::terrain::LOADS.load(std::sync::atomic::Ordering::Relaxed);
    if world.get_resource::<Terrain>().is_none() || world.get_resource::<Editor>().is_none() {
        clear(world);
        return;
    }
    // another map came in: the ids meant the old one's squares
    if world.resource::<GroundSel>().loads != loads {
        clear(world);
        world.resource_mut::<GroundSel>().loads = loads;
    }
    let rev = world.resource::<Editor>().doc.solids_rev();
    if world.resource::<GroundSel>().note.is_some() && world.resource::<GroundSel>().note_rev != rev {
        world.resource_mut::<GroundSel>().note = None;
    }
    // another selection takes over; squares that went away (deleted, undone) leave it
    if selected(world) {
        let other = !world.resource::<Selection>().ids.is_empty() || world.get_resource::<crate::brushes::BrushSel>().is_some_and(|s| !s.ids.is_empty());
        if other {
            clear(world);
        } else if world.resource::<GroundSel>().pruned != rev {
            world.resource_mut::<GroundSel>().pruned = rev;
            let all = all_ground(world);
            let mut g = world.resource_mut::<GroundSel>();
            if g.ids.iter().any(|id| !all.contains(id)) {
                g.ids.retain(|id| all.contains(id));
                if g.ids.is_empty() {
                    g.ask = false;
                    g.seed = None;
                }
            }
        }
    }
    refresh_view(world, false);
}

fn refresh_view(world: &mut World, force: bool) {
    let loads = crate::terrain::LOADS.load(std::sync::atomic::Ordering::Relaxed);
    let rev = world.get_resource::<Editor>().map_or(0, |e| e.doc.solids_rev());
    let key = (rev, world.resource::<GroundSel>().key(), loads);
    let lay_open = world.resource::<GroundSel>().lay.is_some();
    // while a sculpt or paint tool is in hand every stroke is a new revision: the card is not on screen, so it waits
    let selecting = world.get_resource::<crate::ui::UiState>().is_some_and(|u| matches!(u.tool, crate::ui::Tool::Select | crate::ui::Tool::Move | crate::ui::Tool::Rotate));
    let seen = world.resource::<GroundSel>().seen;
    if !force && (seen == Some(key) || !selecting && !lay_open && seen.is_some_and(|s| s.1 == key.1 && s.2 == key.2)) {
        return;
    }
    let ids = world.resource::<GroundSel>().ids.clone();
    if ids.is_empty() && !lay_open {
        let mut g = world.resource_mut::<GroundSel>();
        g.view = GroundView::default();
        g.seen = Some(key);
        return;
    }
    let (sheet, all) = sheet(world);
    let mut v = GroundView { count: ids.len(), all, sheet, whole: !ids.is_empty() && ids.len() == all, ..Default::default() };
    if let Some(t) = world.get_resource::<Terrain>() {
        let list: Vec<usize> = ids.iter().flat_map(|id| t.by_solid.get(id).cloned().unwrap_or_default()).collect();
        let (base, a0) = base_of(t, &list);
        let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
        for &i in &list {
            let p = &t.patches[i];
            for k in 0..3 {
                lo[k] = lo[k].min(p.lo[k]);
                hi[k] = hi[k].max(p.hi[k]);
            }
            if p.material != base {
                v.other += 1;
            } else {
                v.dabs += p.alpha.iter().filter(|a| (*a - a0).abs() > PAINTED).count();
            }
        }
        if !list.is_empty() {
            v.lo = lo;
            v.hi = hi;
        }
        v.base = base;
    }
    if let Some(ed) = world.get_resource::<Editor>() {
        v.scale = common_scale(ids.iter().filter_map(|id| ed.doc.solid(*id)));
    }
    let plan = lay_plan(world);
    v.sealed = plan.is_some();
    v.can_lay = plan.map_or(0, |p| p.len());
    if !ids.is_empty() {
        if let Some(p) = crate::groundsize::selected_piece(world) {
            v.piece = Some((p.lo, p.hi));
            v.room = crate::groundsize::room_words(world, &p);
            v.tiers = crate::groundadd::tiers(world);
        }
    }
    let mut g = world.resource_mut::<GroundSel>();
    g.view = v;
    g.seen = Some(key);
}

/// The outer border of the selected squares: the parts of their edges no other selected square shares.
fn outline(t: &Terrain, ids: &BTreeSet<u64>) -> Vec<Vec<Vec3>> {
    let list: Vec<usize> = ids.iter().flat_map(|id| t.by_solid.get(id).cloned().unwrap_or_default()).collect();
    let cell = |x: f64| (x / 256.0).floor() as i64;
    let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for &i in &list {
        let p = &t.patches[i];
        for x in cell(p.lo[0] - 1.0)..=cell(p.hi[0] + 1.0) {
            for y in cell(p.lo[1] - 1.0)..=cell(p.hi[1] + 1.0) {
                grid.entry((x, y)).or_default().push(i);
            }
        }
    }
    // a point lies on another square's edge (in plan): that stretch is inside the selection
    let on_edge = |j: usize, m: V3| -> bool {
        let q = &t.patches[j];
        q.edges().iter().any(|e| {
            e.windows(2).any(|w| {
                let (a, b) = (q.pos[w[0]], q.pos[w[1]]);
                let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
                let l2 = dx * dx + dy * dy;
                if l2 < 1e-9 {
                    return false;
                }
                let s = (((m[0] - a[0]) * dx + (m[1] - a[1]) * dy) / l2).clamp(0.0, 1.0);
                let (fx, fy) = (a[0] + dx * s - m[0], a[1] + dy * s - m[1]);
                fx * fx + fy * fy < 0.25 && (a[2] + (b[2] - a[2]) * s - m[2]).abs() < 32.0
            })
        })
    };
    let mut out = Vec::new();
    for &i in &list {
        let p = &t.patches[i];
        for e in p.edges() {
            let mut run: Vec<Vec3> = Vec::new();
            for w in e.windows(2) {
                let (a, b) = (p.pos[w[0]], p.pos[w[1]]);
                let m = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0, (a[2] + b[2]) / 2.0];
                let shared = grid.get(&(cell(m[0]), cell(m[1]))).into_iter().flatten().any(|&j| j != i && on_edge(j, m));
                let lift = |v: V3| Vec3::from_array(to_bevy([v[0], v[1], v[2] + 2.0]));
                if shared {
                    if run.len() > 1 {
                        out.push(std::mem::take(&mut run));
                    }
                    run.clear();
                    continue;
                }
                if run.is_empty() {
                    run.push(lift(a));
                }
                run.push(lift(b));
            }
            if run.len() > 1 {
                out.push(run);
            }
        }
    }
    out
}

/// A light tint over the selected squares and their outer border, two-tone so it reads on any ground; only
/// while a selecting tool is in hand (the brushes have their own rings).
fn draw(world: &mut World) {
    let show = selected(world) && world.get_resource::<crate::ui::UiState>().is_some_and(|u| matches!(u.tool, crate::ui::Tool::Select | crate::ui::Tool::Move | crate::ui::Tool::Rotate));
    let key = if show {
        let rev = world.get_resource::<Terrain>().map_or(0, |t| t.rev);
        Some((rev, world.resource::<GroundSel>().key(), crate::terrain::LOADS.load(std::sync::atomic::Ordering::Relaxed)))
    } else {
        None
    };
    if world.resource::<GroundSel>().drawn != key {
        let old = std::mem::take(&mut world.resource_mut::<GroundSel>().tint);
        for e in old {
            if let Ok(e) = world.get_entity_mut(e) {
                e.despawn();
            }
        }
        world.resource_mut::<GroundSel>().outline.clear();
        if key.is_some() {
            build_tint(world);
        }
        world.resource_mut::<GroundSel>().drawn = key;
    }
}

fn build_tint(world: &mut World) {
    let (lines, cells) = {
        let g = world.resource::<GroundSel>();
        let t = world.resource::<Terrain>();
        let lines = outline(t, &g.ids);
        let mut cells: HashMap<(i32, i32), crate::scene::Acc> = HashMap::new();
        for id in &g.ids {
            for &i in t.by_solid.get(id).into_iter().flatten() {
                let p = &t.patches[i];
                let acc = cells.entry(crate::scene::cell_of(p.flat[p.flat.len() / 2])).or_default();
                let base = acc.pos.len() as u32;
                let mut nrm = vec![[0.0f64; 3]; p.pos.len()];
                for tr in &p.tris {
                    let nn = crate::brush::tri_normal(p.pos[tr[0] as usize], p.pos[tr[1] as usize], p.pos[tr[2] as usize]);
                    for &k in tr {
                        for a in 0..3 {
                            nrm[k as usize][a] += nn[a];
                        }
                    }
                }
                for (k, v) in p.pos.iter().enumerate() {
                    let nn = crate::brush::normalize3(nrm[k]);
                    acc.pos.push(to_bevy([v[0] + nn[0] * 1.5, v[1] + nn[1] * 1.5, v[2] + nn[2] * 1.5]));
                    acc.nrm.push(to_bevy(nn));
                    acc.uv.push([0.0, 0.0]);
                    acc.col.push([1.0, 0.78, 0.42, 0.22]);
                }
                for tr in &p.tris {
                    acc.idx.extend_from_slice(&[base + tr[0], base + tr[1], base + tr[2]]);
                }
            }
        }
        (lines, cells)
    };
    let mat = match world.resource::<GroundSel>().tint_mat.clone() {
        Some(m) => m,
        None => {
            let m = world.resource_mut::<Assets<StandardMaterial>>().add(StandardMaterial {
                base_color: Color::WHITE,
                unlit: true,
                alpha_mode: AlphaMode::Blend,
                double_sided: true,
                cull_mode: None,
                ..default()
            });
            world.resource_mut::<GroundSel>().tint_mat = Some(m.clone());
            m
        }
    };
    let mut ents = Vec::new();
    for (_, acc) in cells {
        let (mesh, aabb) = crate::render::make_world_mesh(acc.into_mesh(true));
        let h = world.resource_mut::<Assets<Mesh>>().add(mesh);
        ents.push(world.spawn((Mesh3d(h), MeshMaterial3d(mat.clone()), Transform::IDENTITY, aabb, GroundTint)).id());
    }
    let mut g = world.resource_mut::<GroundSel>();
    g.tint = ents;
    g.outline = lines;
}

fn draw_lines(g: Res<GroundSel>, mut dark: Gizmos<OutlineDark>, mut bright: Gizmos<Outline>) {
    if g.drawn.is_none() {
        return;
    }
    for l in &g.outline {
        dark.linestrip(l.iter().copied(), Color::srgba(0.08, 0.06, 0.03, 0.85));
        bright.linestrip(l.iter().copied(), Color::srgb(1.0, 0.8, 0.42));
    }
}

fn publish(mut contexts: EguiContexts, g: Res<GroundSel>) -> Result {
    let ctx = contexts.ctx_mut()?;
    let shown = (!g.ids.is_empty()).then(|| Shown { view: g.view.clone(), painted_too: g.painted_too, note: g.note.clone() });
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(VIEW), shown));
    Ok(())
}

const VIEW: &str = "groundsel_view";

/// Ground is selected (as the interface saw it this frame).
pub fn shown(ctx: &egui::Context) -> bool {
    ctx.data(|d| d.get_temp::<Option<Shown>>(egui::Id::new(VIEW))).is_some_and(|s| s.is_some())
}

#[derive(Clone, Default)]
struct Shown {
    view: GroundView,
    painted_too: bool,
    note: Option<String>,
}

// ------------------------------------------------------------------------------------------ card

/// Ground tiles in the card and in «Положить землю»: the height of «Новая карта»'s.
const TILE_H: f32 = 88.0;
const SWATCH_H: f32 = 44.0;

/// The lit tile of the ground row for material `base`: a ready ground's, else the own one with its name.
fn lit_tile(base: &str) -> (Option<usize>, Option<&str>) {
    match crate::app::newmap::preset_of(base) {
        Some(g) => (GROUNDS.iter().position(|x| x.key == g.key), None),
        None if base.is_empty() => (None, None),
        None => (Some(GROUNDS.len()), Some(base)),
    }
}

fn metres(u: f64) -> String {
    format!("{} м", crate::names::num(u / crate::tools::UNITS_PER_M as f64, 0))
}

/// The card of the selected ground; false when no ground is selected.
pub fn card(ui: &mut egui::Ui, set: &IconSet, actions: &mut Actions, cmds: &mut Vec<Cmd>, vfs: Option<&std::sync::Arc<crate::vfs::Vfs>>) -> bool {
    let Some(Some(s)) = ui.ctx().data(|d| d.get_temp::<Option<Shown>>(egui::Id::new(VIEW))) else { return false };
    let v = &s.view;
    let push = |actions: &mut Actions, r: GroundReq| actions.push(Action::GroundSel(r));
    egui::ScrollArea::vertical().id_salt("ground_card").auto_shrink([false, false]).show(ui, |ui| {
        theme::mark(ui.ctx(), "card:view", ui.clip_rect());
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(egui::vec2(32.0, 32.0), egui::Sense::hover());
            crate::icons::paint(ui.painter(), r, Icon::KindTerrain, theme::ACCENT, set);
            ui.vertical(|ui| {
                let title = if v.whole { "Вся земля карты" } else if v.count == 1 { "Кусок земли" } else { "Часть земли" };
                let r = ui.label(egui::RichText::new(title).size(17.0).strong());
                theme::mark(ui.ctx(), "ground:title", r.rect);
                let size = format!("{} × {}", metres(v.hi[0] - v.lo[0]), metres(v.hi[1] - v.lo[1]));
                let r = ui.label(theme::dim(format!("{} · {size}", crate::names::count(v.count, "кусок", "куска", "кусков"))));
                theme::mark(ui.ctx(), "ground:size", r.rect);
            });
        });
        if !v.whole {
            ui.add_space(4.0);
            let why = if v.sheet {
                "Выбрана не вся земля."
            } else {
                "Земля этой карты — не одно поле (ярусы, скалы, пещеры, отдельные участки), поэтому {mouse:left} берёт ровный участок, на который нажали, или один кусок, а {mouse:double} — всю землю."
            };
            ui.label(theme::faint(crate::cmds::fill(why)));
            let b = theme::chip(ui, set, Some(Icon::GroundAll), &format!("Вся земля карты ({})", crate::names::count(v.all, "кусок", "куска", "кусков")), None, false);
            theme::mark(ui.ctx(), "ground:all", b.rect);
            if b.clicked() {
                push(actions, GroundReq { op: "select".into(), all: true, ..Default::default() });
            }
        }
        if let Some((lo, hi)) = v.piece {
            ui.add_space(8.0);
            theme::section(ui, "Размер");
            size_rows(ui, actions, lo, hi);
            if let Some(r) = &v.room {
                let r = ui.label(theme::dim(r.as_str()));
                theme::mark(ui.ctx(), "ground:room", r.rect);
            }
        }
        // more ground, tiers and the sky: near the size, where one thinks of the map's extent
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
            let b = theme::chip(ui, set, Some(Icon::GroundAdd), "Добавить землю…", None, false).on_hover_text("Ещё земля рядом с этой или отдельным ярусом ниже или выше");
            theme::mark(ui.ctx(), "ground:addland", b.rect);
            if b.clicked() {
                push(actions, GroundReq { op: "add_open".into(), ..Default::default() });
            }
            if v.tiers > 1 {
                let b = theme::chip(ui, set, Some(Icon::EntTeleport), "Переход в другой ярус", None, false).on_hover_text("Зона здесь переносит в другой ярус, а такая же там — обратно");
                theme::mark(ui.ctx(), "ground:link", b.rect);
                if b.clicked() {
                    push(actions, GroundReq { op: "link".into(), ..Default::default() });
                }
            }
            let b = theme::chip(ui, set, Some(Icon::SkyPick), "Небо…", None, false).on_hover_text("Выбрать небо карты: одно на всю карту, видно из каждого яруса");
            theme::mark(ui.ctx(), "ground:sky", b.rect);
            if b.clicked() {
                cmds.push(Cmd::SkyPick);
            }
        });
        ui.add_space(8.0);
        theme::section(ui, if v.whole { "Материал всей земли" } else { "Материал этой земли" });
        let painted = s.painted_too;
        let tip = crate::cmds::fill("Меняется вся выбранная земля разом, одним шагом; {key:edit.undo} — назад");
        let then = move |m: String| Action::GroundSel(GroundReq { op: "material".into(), material: Some(m), painted: Some(painted), ..Default::default() });
        let (lit, own) = lit_tile(&v.base);
        let w = ui.available_width() - 12.0;
        let (clicked, own_resp) = crate::ui::newmap::ground_row(ui, "ground:look", w, TILE_H, SWATCH_H, false, lit, own, vfs);
        if let Some(resp) = own_resp {
            resp.on_hover_text(match own {
                Some(m) => format!("{m}
Нажмите — выбрать другой в окне материалов"),
                None => "Свой материал: любой из окна материалов — игры, наборов или свой".to_string(),
            });
        }
        match clicked {
            // a lit own blend is asked again: a copied map may carry another map's blend name with no file of its own
            Some(crate::ui::newmap::GroundClick::Ready(k)) if lit != Some(k) || GROUNDS[k].own.is_some() => {
                push(actions, GroundReq { op: "material".into(), ground: Some(GROUNDS[k].key.into()), painted: Some(painted), ..Default::default() });
            }
            Some(crate::ui::newmap::GroundClick::Own) => crate::ui::matrow::ask("ground:look", then),
            _ => {}
        }
        ui.label(theme::faint(tip.as_str()));
        if v.other > 0 || v.dabs > 0 {
            let squares = if v.other > 0 { format!(", а {} в другой краске останутся как есть", crate::names::count(v.other, "кусок", "куска", "кусков")) } else { String::new() };
            let r = ui.label(theme::faint(format!("Где вы красили кистью, краска останется: на этой земле она станет второй краской нового материала{squares}.")));
            theme::mark(ui.ctx(), "ground:painted_note", r.rect);
            let mut on = painted;
            let c = ui.checkbox(&mut on, "и закрашенное тоже").on_hover_text("Вся выбранная земля станет одного вида: краска кисти сотрётся");
            theme::mark(ui.ctx(), "ground:painted_too", c.rect);
            if c.changed() {
                push(actions, GroundReq { op: "painted".into(), on: Some(on), ..Default::default() });
            }
        } else {
            let r = ui.label(theme::faint("Кистью здесь ничего не закрашено: сменится вся земля."));
            theme::mark(ui.ctx(), "ground:painted_note", r.rect);
        }
        ui.add_space(6.0);
        scale_row(ui, actions, v.scale);
        if let Some(n) = &s.note {
            let r = ui.label(theme::dim(n.as_str()));
            theme::mark(ui.ctx(), "ground:note", r.rect);
        }
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
            let b = theme::chip(ui, set, Some(Icon::ToolTerrain), "Лепить", None, false).on_hover_text("Холмы, ямы и краска кистью: инструмент «Лепить»");
            theme::mark(ui.ctx(), "ground:sculpt", b.rect);
            if b.clicked() {
                cmds.push(Cmd::ToolTerrain);
            }
            let b = theme::chip(ui, set, Some(Icon::Delete), "Удалить землю…", None, false).on_hover_text(crate::cmds::fill("Спросит, прежде чем удалить ({key:sel.delete})"));
            theme::mark(ui.ctx(), "ground:delete", b.rect);
            if b.clicked() {
                push(actions, GroundReq { op: "ask_delete".into(), ..Default::default() });
            }
            if v.can_lay > 0 {
                let b = theme::chip(ui, set, Some(Icon::GroundLay), "Положить землю…", None, false).on_hover_text("Ровная земля туда, где её нет");
                theme::mark(ui.ctx(), "ground:lay", b.rect);
                if b.clicked() {
                    push(actions, GroundReq { op: "lay_open".into(), ..Default::default() });
                }
            }
        });
        ui.add_space(4.0);
        ui.label(theme::faint(crate::cmds::fill("Вещь или блок на земле выбираются как прежде: {mouse:left} по ним. Рамка землю не берёт.")));
    });
    true
}

/// Length and width of the selected piece: a number in metres and a square less or more. The number is sent when
/// it is let go (typed and Enter, or dragged and released), so one change is one undo step.
fn size_rows(ui: &mut egui::Ui, actions: &mut Actions, lo: [f64; 2], hi: [f64; 2]) {
    let step = crate::disp_make::TILE;
    let upm = crate::tools::UNITS_PER_M as f64;
    let cur = [hi[0] - lo[0], hi[1] - lo[1]];
    let send = |actions: &mut Actions, size: [f64; 2]| actions.push(Action::GroundSel(GroundReq { op: "size".into(), size: Some(size), ..Default::default() }));
    for (a, label) in [(0usize, "Длина ↔"), (1, "Ширина ↕")] {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
            let r = ui.add_sized([74.0, 24.0], egui::Label::new(label));
            theme::mark(ui.ctx(), format!("ground:size:label:{a}"), r.rect);
            let id = egui::Id::new(("ground_size_edit", a));
            let mut m = ui.ctx().data(|d| d.get_temp::<f64>(id)).unwrap_or(cur[a] / upm);
            let shown = cur[a] / upm;
            let sized = move |v: f64| {
                let mut s = cur;
                s[a] = v.clamp(MIN_M, MAX_M) * upm;
                ((s[a] - cur[a]).abs() >= 1.0).then(|| Action::GroundSel(GroundReq { op: "size".into(), size: Some(s), ..Default::default() }))
            };
            let dv = egui::DragValue::new(&mut m).speed(0.25).range(MIN_M..=MAX_M).max_decimals(1).suffix(" м");
            // typed text goes through the shared buffer, so a click elsewhere still writes it
            let t = crate::ui::typing::num(ui, crate::ui::typing::Owner::Map, id.with("typed"), dv, move || crate::ui::typing::comma(shown, 1, " м"), crate::ui::typing::parse_comma(" м"), sized);
            theme::mark(ui.ctx(), format!("ground:size:value:{a}"), t.resp.rect);
            if !t.typing {
                if t.resp.changed() {
                    ui.ctx().data_mut(|d| d.insert_temp(id, m));
                }
                if t.resp.drag_stopped() {
                    ui.ctx().data_mut(|d| d.remove::<f64>(id));
                    if let Some(act) = sized(m) {
                        actions.push(act);
                    }
                } else if !t.resp.dragged() {
                    ui.ctx().data_mut(|d| d.remove::<f64>(id));
                }
            }
            for (sign, text, tip) in [(-1.0, "−", "Короче на один кусок"), (1.0, "+", "Длиннее на один кусок")] {
                let b = ui.add_sized([26.0, 24.0], egui::Button::new(text)).on_hover_text(format!("{tip} ({})", crate::app::newmap::metres(step)));
                theme::mark(ui.ctx(), format!("ground:size:{}:{a}", if sign < 0.0 { "less" } else { "more" }), b.rect);
                if b.clicked() {
                    let mut s = cur;
                    s[a] = (cur[a] + sign * step).max(step);
                    send(actions, s);
                }
            }
        });
    }
    ui.label(theme::faint(crate::cmds::fill(&format!(
        "Земля растёт и сжимается целыми кусками по {}, чтобы края сходились без щелей. Холмы и краска остаются. Любой край можно тянуть мышью — {{mouse:drag}} за жёлтый квадрат на краю.",
        crate::app::newmap::metres(step)
    ))));
}

/// «Размер рисунка»: how large the ground's picture is, as times the usual size, with the ready sizes beside it.
/// The number goes when it is let go, so one change is one undo step.
fn scale_row(ui: &mut egui::Ui, actions: &mut Actions, cur: Option<f64>) {
    let (lo, hi) = (SCALE_MIN / SCALE_NORMAL, SCALE_MAX / SCALE_NORMAL);
    let scaled = move |x: f64| {
        let s = x.clamp(lo, hi) * SCALE_NORMAL;
        cur.is_none_or(|c| (c - s).abs() > 1e-6).then(|| Action::GroundSel(GroundReq { op: "scale".into(), scale: Some(s), ..Default::default() }))
    };
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
        let r = ui.label("Размер рисунка").on_hover_text("Насколько крупно лежит рисунок материала на выбранной земле. ×2 — вдвое крупнее обычного");
        theme::mark(ui.ctx(), "ground:scale:label", r.rect);
        let id = egui::Id::new("ground_scale_edit");
        let held = ui.ctx().data(|d| d.get_temp::<f64>(id));
        let shown = cur.map_or(1.0, |c| c / SCALE_NORMAL);
        let mut m = held.unwrap_or(shown);
        let mixed = cur.is_none() && held.is_none();
        let dv = egui::DragValue::new(&mut m).speed(0.02).range(lo..=hi).max_decimals(2).custom_formatter(move |x, _| {
            if mixed { crate::lang::tr("разный").into_owned() } else { format!("×{}", crate::ui::typing::comma(x, 2, "")) }
        });
        let parse = |t: &str| crate::ui::typing::parse_comma("")(t.trim().trim_start_matches(['×', 'x', 'X']));
        let t = crate::ui::typing::num(ui, crate::ui::typing::Owner::Map, id.with("typed"), dv, move || crate::ui::typing::comma(shown, 2, ""), parse, scaled);
        theme::mark(ui.ctx(), "ground:scale:value", t.resp.rect);
        if !t.typing {
            if t.resp.changed() {
                ui.ctx().data_mut(|d| d.insert_temp(id, m));
            }
            if t.resp.drag_stopped() {
                ui.ctx().data_mut(|d| d.remove::<f64>(id));
                if let Some(act) = scaled(m) {
                    actions.push(act);
                }
            } else if !t.resp.dragged() {
                ui.ctx().data_mut(|d| d.remove::<f64>(id));
            }
        }
    });
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
        for (word, s) in SCALES {
            let on = cur.is_some_and(|c| (c - s).abs() < 1e-6);
            let b = ui.selectable_label(on, crate::lang::tr_in(word, "рисунок").into_owned()).on_hover_text(format!("×{}", crate::names::num(s / SCALE_NORMAL, 2)));
            theme::mark(ui.ctx(), format!("ground:scale:{s}"), b.rect);
            if b.clicked() && !on {
                actions.push(Action::GroundSel(GroundReq { op: "scale".into(), scale: Some(s), ..Default::default() }));
            }
        }
    });
}

const MIN_M: f64 = 9.0;
const MAX_M: f64 = 605.0;

// ------------------------------------------------------------------------------------------ questions

fn windows(mut contexts: EguiContexts, mut g: ResMut<GroundSel>, mut actions: ResMut<Actions>, lib: Option<Res<crate::assets::Lib>>) -> Result {
    let ctx = contexts.ctx_mut()?.clone();
    if g.ask && !g.ids.is_empty() {
        let v = g.view.clone();
        let mut answer: Option<bool> = None;
        egui::Modal::new(egui::Id::new("ground_delete")).show(&ctx, |ui| {
            ui.set_max_width(440.0);
            let title = if v.whole { "Удалить всю землю?" } else if v.count == 1 { "Удалить этот кусок земли?" } else { "Удалить эту землю?" };
            let r = ui.label(egui::RichText::new(title).strong().size(16.0));
            theme::mark(ui.ctx(), "ground:ask:title", r.rect);
            let size = format!("{} × {}", metres(v.hi[0] - v.lo[0]), metres(v.hi[1] - v.lo[1]));
            ui.label(format!("Это {} земли, {size}.", crate::names::count(v.count, "кусок", "куска", "кусков")));
            let below = if v.sealed && v.whole {
                "Снизу карту закрывает невидимое дно, так что сборка пройдёт, но земли в игре не будет: игрок встанет на пустое дно."
            } else {
                "Если эта земля закрывала карту снизу, в карте будет дыра, и сборка остановится на утечке, пока земли там нет."
            };
            ui.label(egui::RichText::new(below).color(theme::WARN));
            ui.label("Вещи и блоки на земле останутся висеть в воздухе.");
            let back = if v.sealed {
                "Вернуть: {key:edit.undo} сразу после удаления, или потом «Положить землю» в поиске команд ({key:view.palette})."
            } else {
                "Вернуть: {key:edit.undo} сразу после удаления, или нарисовать землю заново — «Новый рельеф»."
            };
            ui.label(theme::dim(crate::cmds::fill(back)));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let b = ui.button(egui::RichText::new("Удалить землю").color(theme::ERROR));
                theme::mark(ui.ctx(), "ground:ask:yes", b.rect);
                if b.clicked() {
                    answer = Some(true);
                }
                let c = ui.button("Не удалять");
                theme::mark(ui.ctx(), "ground:ask:no", c.rect);
                if c.clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    answer = Some(false);
                }
            });
            theme::mark(ui.ctx(), "ground:ask:box", ui.min_rect());
        });
        match answer {
            Some(true) => {
                g.ask = false;
                actions.push(Action::GroundSel(GroundReq { op: "delete".into(), ..Default::default() }));
            }
            Some(false) => g.ask = false,
            None => {}
        }
    }
    if let Some(k) = g.lay {
        let v = g.view.clone();
        let mut close = false;
        let mut pick = k;
        egui::Modal::new(egui::Id::new("ground_lay")).show(&ctx, |ui| {
            ui.set_max_width(440.0);
            let r = ui.label(egui::RichText::new("Положить землю").strong().size(16.0));
            theme::mark(ui.ctx(), "ground:lay:title", r.rect);
            if v.can_lay == 0 {
                let text = if v.sealed { "Земля уже лежит по всей карте." } else { "Не нашёл, где у этой карты края: землю целиком кладут на карте из «Новой карты». Здесь нарисуйте её прямоугольником — «Новый рельеф»." };
                let r = ui.label(text);
                theme::mark(ui.ctx(), "ground:lay:none", r.rect);
                ui.horizontal(|ui| {
                    if !v.sealed {
                        let b = ui.button("Новый рельеф");
                        theme::mark(ui.ctx(), "ground:lay:draw", b.rect);
                        if b.clicked() {
                            actions.push(Action::Disp(crate::disp_make::DispReq { op: "draw".into(), on: Some(true), ..Default::default() }));
                            close = true;
                        }
                    }
                    let c = ui.button("Закрыть");
                    theme::mark(ui.ctx(), "ground:lay:no", c.rect);
                    if c.clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                        close = true;
                    }
                });
                return;
            }
            ui.label(format!("Ровная земля ляжет по карте везде, где её сейчас нет: {}.", crate::names::count(v.can_lay, "кусок", "куска", "кусков")));
            ui.label("Какая земля:");
            let (clicked, own) = crate::ui::newmap::ground_row(ui, "ground:lay", 440.0, TILE_H, SWATCH_H, false, Some(pick), None, lib.as_ref().map(|l| &l.vfs));
            if let Some(resp) = own {
                resp.on_hover_text("Свой материал: любой из окна материалов — игры, наборов или свой");
            }
            match clicked {
                Some(crate::ui::newmap::GroundClick::Ready(k)) => pick = k,
                Some(crate::ui::newmap::GroundClick::Own) => {
                    // the material window cannot open over this question: it closes, the pick lays the ground
                    crate::ui::matrow::ask("ground:lay", |m| Action::GroundSel(GroundReq { op: "lay".into(), material: Some(m), ..Default::default() }));
                    close = true;
                }
                None => {}
            }
            ui.label(theme::faint("Ровная, как в «Новой карте». Холмы потом — «Лепить» или «Рельеф из картинки высот…»."));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let b = ui.button(egui::RichText::new("Положить").strong());
                theme::mark(ui.ctx(), "ground:lay:yes", b.rect);
                if b.clicked() {
                    actions.push(Action::GroundSel(GroundReq { op: "lay".into(), ground: GROUNDS.get(pick).map(|g| g.key.into()), ..Default::default() }));
                    close = true;
                }
                let c = ui.button("Отмена");
                theme::mark(ui.ctx(), "ground:lay:no", c.rect);
                if c.clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                    close = true;
                }
            });
            theme::mark(ui.ctx(), "ground:lay:box", ui.min_rect());
        });
        if close {
            g.lay = None;
        } else {
            g.lay = Some(pick);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::newmap::{CUSTOM, own_material};

    /// The card and «Положить землю» offer the grounds of «Новая карта», in its order, and a ground set from a
    /// tile lights that same tile again, whatever map name its own blend carries.
    #[test]
    fn laying_counts_only_this_tiers_ground() {
        let r = [0.0, 0.0, 1024.0, 1024.0];
        let sq = |x: f64, y: f64, z: f64| ([x, y, z - 64.0], [x + 512.0, y + 512.0, z]);
        // this tier's ground at 0 covers one square; a tier below covers the whole of it from above
        let have = vec![sq(0.0, 0.0, 0.0), sq(0.0, 0.0, -2000.0), sq(512.0, 0.0, -2000.0), sq(0.0, 512.0, -2000.0), sq(512.0, 512.0, -2000.0)];
        let cells = lay_cells(r, [-64.0, 3000.0], &have);
        assert_eq!(cells.len(), 3, "{cells:?}");
        assert!(!cells.contains(&[0.0, 0.0, 512.0, 512.0]));
        // and the tier below sees only its own
        assert!(lay_cells(r, [-2064.0, -1000.0], &have).is_empty());
    }

    #[test]
    fn ground_choices_are_the_new_maps() {
        let keys: Vec<&str> = GROUNDS.iter().map(|g| g.key).collect();
        assert_eq!(keys, ["grass", "dirt", "mud", "sand", "rock", "snow"]);
        for (k, g) in GROUNDS.iter().enumerate() {
            let req = GroundReq { op: "material".into(), ground: Some(g.key.into()), ..Default::default() };
            assert_eq!(req.own_blend(), g.own.is_some(), "{}", g.key);
            let picked = GroundReq { op: "material".into(), material: Some(if g.own.is_some() { own_material("Чужая", g.key) } else { g.material.into() }), ..Default::default() };
            assert_eq!(picked.own_blend(), g.own.is_some(), "{}", g.key);
            let m = if g.own.is_some() { own_material("Старое поле", g.key) } else { g.material.to_string() };
            assert_eq!(lit_tile(&m), (Some(k), None), "{}", g.key);
            assert_eq!(lit_tile(&m.to_ascii_uppercase()), (Some(k), None), "{}", g.key);
            assert_eq!(ready_alpha(&m), Some(g.alpha), "{}", g.key);
        }
        assert_eq!(lit_tile("nature/grassfloor002a"), (Some(GROUNDS.len()), Some("nature/grassfloor002a")));
        assert_eq!(lit_tile(""), (None, None));
        assert_eq!(CUSTOM, "custom");
    }

    /// A ground brush: a displaced top at `scale` with shifts, and a plain bottom side.
    fn ground_solid(id: u64, scale: &str) -> String {
        format!(
            "\tsolid\n\t{{\n\t\t\"id\" \"{id}\"\n\t\tside\n\t\t{{\n\t\t\t\"id\" \"{a}\"\n\t\t\t\"plane\" \"(0 0 0) (0 512 0) (512 512 0)\"\n\t\t\t\"material\" \"NATURE/BLENDGRASSGRAVEL001A\"\n\t\t\t\"uaxis\" \"[1 0 0 16] {scale}\"\n\t\t\t\"vaxis\" \"[0 -1 0 -8] {scale}\"\n\t\t\t\"rotation\" \"0\"\n\t\t\tdispinfo\n\t\t\t{{\n\t\t\t\t\"power\" \"2\"\n\t\t\t\tdistances\n\t\t\t\t{{\n\t\t\t\t\t\"row0\" \"0 0 0 0 0\"\n\t\t\t\t}}\n\t\t\t}}\n\t\t}}\n\t\tside\n\t\t{{\n\t\t\t\"id\" \"{b}\"\n\t\t\t\"plane\" \"(0 512 -64) (0 0 -64) (512 0 -64)\"\n\t\t\t\"material\" \"TOOLS/TOOLSNODRAW\"\n\t\t\t\"uaxis\" \"[1 0 0 16] 0.25\"\n\t\t\t\"vaxis\" \"[0 -1 0 -8] 0.25\"\n\t\t}}\n\t}}\n",
            a = id * 10 + 1,
            b = id * 10 + 2
        )
    }

    #[test]
    fn picture_size_rewrites_only_the_displaced_sides_scales() {
        let t = ground_solid(5, "0.25");
        let n = with_disp_scale(&t, 0.5);
        // texel = p·axis / scale + shift: the shift goes with the coordinate, so a point of the world keeps its place
        // in the picture relative to the others and neighbouring patches still meet
        assert!(n.contains("\"uaxis\" \"[1 0 0 8] 0.5\""), "{n}");
        assert!(n.contains("\"vaxis\" \"[0 -1 0 -4] 0.5\""), "{n}");
        // the bottom side keeps its own
        assert_eq!(n.matches("\"uaxis\" \"[1 0 0 16] 0.25\"").count(), 1, "{n}");
        assert_eq!(n.matches("\"vaxis\" \"[0 -1 0 -8] 0.25\"").count(), 1, "{n}");
        let changed: Vec<(&str, &str)> = t.lines().zip(n.lines()).filter(|(a, b)| a != b).collect();
        assert_eq!(changed.len(), 2, "{changed:?}");
        assert_eq!(t.lines().count(), n.lines().count());
        // the same scale again is no change; CRLF text keeps its line ends
        assert_eq!(with_disp_scale(&n, 0.5), n);
        let crlf = t.replace('\n', "\r\n");
        assert_eq!(with_disp_scale(&crlf, 0.5), n.replace('\n', "\r\n"));
        // the world point that sits at texel 0 stays there on any patch: -shift * scale
        let world0 = |s: &str| {
            let (v, sc) = s.split_once("\"uaxis\" \"[").unwrap().1.split_once('"').unwrap().0.split_once(']').unwrap();
            -v.split_whitespace().nth(3).unwrap().parse::<f64>().unwrap() * sc.trim().parse::<f64>().unwrap()
        };
        let odd = ground_solid(6, "0.4");
        assert!((world0(&with_disp_scale(&odd, 1.0)) - world0(&odd)).abs() < 1e-6);
        assert!((world0(&n) - world0(&t)).abs() < 1e-9);
    }

    #[test]
    fn picture_size_shows_mixed_when_pieces_differ() {
        let (a, b, c) = (ground_solid(5, "0.25"), ground_solid(6, "0.25"), ground_solid(7, "0.5"));
        assert_eq!(common_scale([a.as_str(), b.as_str()]), Some(0.25));
        assert_eq!(common_scale([a.as_str(), c.as_str()]), None);
        // u and v apart on one piece is mixed too
        let uv = a.replacen("[0 -1 0 -8] 0.25", "[0 -1 0 -8] 0.5", 1);
        assert_eq!(common_scale([uv.as_str()]), None);
        // the plain bottom sides do not count
        assert_eq!(common_scale([c.as_str()]), Some(0.5));
        assert_eq!(scale_words(0.5), "×2 (крупно)");
        assert_eq!(scale_words(0.375), "×1,5");
    }

    #[test]
    fn picture_size_is_one_undo_step() {
        let map = format!("world\n{{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n{}{}}}\n", ground_solid(5, "0.25"), ground_solid(6, "0.5"));
        let doc = crate::doc::Doc::from_text("map.vmf".into(), map).unwrap();
        let before = doc.render();
        let mut w = World::new();
        let bvh = std::sync::Arc::new(crate::pick::Bvh::new(Vec::new()));
        w.insert_resource(Editor {
            doc,
            world_bvh: bvh.clone(),
            water_bvh: bvh,
            revision: 0,
            saved_revision: 0,
            touched: Default::default(),
            found: Default::default(),
        });
        w.init_resource::<crate::editor::History>();
        let mut g = GroundSel::default();
        g.ids.extend([5, 6]);
        w.insert_resource(g);
        set_scale(&mut w, 1.0).unwrap();
        let after = w.resource::<Editor>().doc.render();
        assert_ne!(after, before);
        assert_eq!(common_scale([5u64, 6].iter().map(|id| w.resource::<Editor>().doc.solid(*id).unwrap())), Some(1.0));
        assert_eq!(w.resource::<crate::editor::History>().undo.len(), 1);
        assert_eq!(crate::editor::undo(&mut w, false).as_deref(), Some("Размер рисунка земли"));
        assert_eq!(w.resource::<Editor>().doc.render(), before);
    }

    #[test]
    fn the_old_maps_ground_selection_and_lay_panel_do_not_open_on_the_next() {
        let mut w = World::new();
        let mut g = GroundSel::default();
        g.ids.insert(7);
        g.seed = Some(7);
        g.lay = Some(2);
        g.last_click = Some((Instant::now(), 7));
        w.insert_resource(g);
        crate::drop::map_replaced(&mut w);
        let g = w.resource::<GroundSel>();
        assert!(g.ids.is_empty() && g.seed.is_none());
        assert!(g.lay.is_none(), "«Положить землю» stayed open with the old map's choice");
        // square 7 of the next map clicked now is a single click
        assert!(g.last_click.is_none());
    }
}
