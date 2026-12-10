//! Every editor action, whoever asks for it: the UI, a hotkey, the command line or the control port.
//! A request goes into [`Actions`]; [`run_actions`] carries them out in order. Actions that take time
//! (a shot, a save that runs the owner-edits script, reopening the map) hold the queue until they finish.
//! A new action is a new [`Action`] variant plus one match arm in [`execute`].

use std::collections::{HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use bevy::app::AppExit;
use bevy::camera::RenderTarget;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin};
use bevy::prelude::*;
use bevy::render::render_resource::{TextureFormat, TextureUsages};
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk};
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::catalog::Catalog;
use crate::layers::Layer;
use crate::tools;
use crate::doc::{self, Ent, fmt_vec3};
use crate::editor::{self, Editor, Ents, History, Selection, ViewState};
use crate::owner::{self, Proc};
use crate::scene::{self, to_bevy32, to_source};
use crate::{CamCtl, Loaded, Loader, MainCam, place_camera};

#[derive(Deserialize, Debug, Clone)]
#[serde(tag = "cmd", rename_all = "snake_case", deny_unknown_fields)]
pub enum Action {
    /// Load state, counts, frame rate, camera, selection, unsaved changes, build progress.
    Status,
    /// Frame times (avg, 1 % and 0.1 % lows, hitches), process CPU and memory, GPU memory since the
    /// last reset; `reset` starts a new measurement.
    Perf {
        #[serde(default)]
        reset: bool,
    },
    /// Move the view. `pos` is Source x y z, `ang` is pitch yaw in degrees.
    Camera {
        #[serde(default)]
        pos: Option<[f32; 3]>,
        #[serde(default)]
        ang: Option<[f32; 2]>,
    },
    /// Render a PNG offscreen, from the current view or from `pos`/`ang`, without moving the view.
    Shot {
        path: PathBuf,
        #[serde(default)]
        pos: Option<[f32; 3]>,
        #[serde(default)]
        ang: Option<[f32; 2]>,
        #[serde(default)]
        width: Option<u32>,
        #[serde(default)]
        height: Option<u32>,
        /// In the even editor light, without the map's night, fog and sky, whatever the view shows: the
        /// start screen's pictures stay readable for dark maps.
        #[serde(default)]
        even: bool,
    },
    /// PNG of the editor's own window with its panels (not the screen); needs a window, hidden or not.
    WindowShot { path: PathBuf },
    /// Reopen the working copy, or another VMF. `fresh` rebuilds the working copy from the generator
    /// output plus recorded edits first (the 1_open_map step). Unsaved changes block it unless `force`.
    Open {
        #[serde(default)]
        path: Option<PathBuf>,
        #[serde(default)]
        fresh: bool,
        #[serde(default)]
        force: bool,
    },
    /// Write the working copy and record the edits (the 2_save_edits step). `path` saves a copy to a new file.
    Save {
        #[serde(default)]
        path: Option<PathBuf>,
    },
    /// Save, then compile the test map in the background (the 3_build_test_map step).
    Build {
        #[serde(default)]
        install: bool,
        /// Idle priority on half the cores.
        #[serde(default)]
        gentle: bool,
    },
    /// Entities by class / model substring / Source box / selection / layer / my edits; `query` matches
    /// id, class, model and targetname. Also returns counts per layer.
    List {
        #[serde(default)]
        query: Option<String>,
        #[serde(default)]
        layer: Option<String>,
        #[serde(default)]
        mine: bool,
        #[serde(default)]
        class: Option<String>,
        #[serde(default)]
        model: Option<String>,
        #[serde(default)]
        min: Option<[f32; 3]>,
        #[serde(default)]
        max: Option<[f32; 3]>,
        #[serde(default)]
        selected: bool,
        #[serde(default)]
        limit: Option<usize>,
        /// Conditions such as `class=prop_static & scale>1.2 & model~tree` (see work::parse_expr).
        #[serde(default)]
        expr: Option<String>,
    },
    /// Change the selection: `ids` replace it, or `add`/`remove`/`toggle` them; `clear` empties it;
    /// `min`/`max` select point entities inside a Source box.
    Select {
        #[serde(default)]
        ids: Option<Vec<u64>>,
        #[serde(default)]
        add: bool,
        #[serde(default)]
        remove: bool,
        #[serde(default)]
        toggle: bool,
        #[serde(default)]
        clear: bool,
        #[serde(default)]
        min: Option<[f32; 3]>,
        #[serde(default)]
        max: Option<[f32; 3]>,
        /// Do not widen the choice to whole groups.
        #[serde(default)]
        exact: bool,
    },
    /// What a click would hit: a ray from `from` along `dir` (Source), or through the view centre.
    /// `select` makes the hit entity the selection, as a click does.
    Raycast {
        #[serde(default)]
        from: Option<[f32; 3]>,
        #[serde(default)]
        dir: Option<[f32; 3]>,
        #[serde(default)]
        select: bool,
        /// Only the ground (displacements): what a part's foot should stand on, through any walls above it.
        #[serde(default)]
        ground: bool,
    },
    /// Move by `delta` or to `to` (the first entity goes to `to`, the others keep their offsets).
    Move {
        #[serde(default)]
        ids: Option<Vec<u64>>,
        #[serde(default)]
        delta: Option<[f32; 3]>,
        #[serde(default)]
        to: Option<[f32; 3]>,
    },
    /// Turn each entity by `delta` (pitch yaw roll, added to its angles) or set `to`.
    Rotate {
        #[serde(default)]
        ids: Option<Vec<u64>>,
        #[serde(default)]
        delta: Option<[f32; 3]>,
        #[serde(default)]
        to: Option<[f32; 3]>,
    },
    /// Uniform model scale.
    Scale {
        #[serde(default)]
        ids: Option<Vec<u64>>,
        scale: f32,
    },
    /// Change model, skin, class or any keyvalues.
    Set {
        #[serde(default)]
        ids: Option<Vec<u64>>,
        #[serde(default)]
        model: Option<String>,
        #[serde(default)]
        skin: Option<usize>,
        #[serde(default)]
        class: Option<String>,
        #[serde(default)]
        kv: Option<Map<String, Value>>,
    },
    /// «Материалы модели»: `material` in place of texture `index` of the props, or their own back with none.
    Slot {
        #[serde(default)]
        ids: Option<Vec<u64>>,
        index: usize,
        #[serde(default)]
        material: Option<String>,
    },
    /// Exact placement of several entities as one step (what a gizmo drag produces).
    Transform {
        items: Vec<TfItem>,
        /// Said in the status line once it is done (a drag's thing fell off an edge).
        #[serde(default)]
        notice: Option<String>,
    },
    /// Put each entity on whatever is under it.
    Ground {
        #[serde(default)]
        ids: Option<Vec<u64>>,
    },
    /// Copies, selected afterwards; `offset` in Source units (default: one grid step on x and y).
    Duplicate {
        #[serde(default)]
        ids: Option<Vec<u64>>,
        #[serde(default)]
        offset: Option<[f32; 3]>,
    },
    /// Copies of the things set where the items say (Source), as one undo step; the originals stay.
    CopyTo {
        items: Vec<TfItem>,
    },
    /// Many copies at once (repeat.rs): «Ещё так же» after a moved copy, or with `ring` the copies around the
    /// chosen centre; `pick` starts or drops choosing that centre, `centre` sets it.
    Repeat {
        #[serde(default)]
        count: Option<u32>,
        #[serde(default)]
        ring: bool,
        #[serde(default)]
        pick: Option<bool>,
        #[serde(default)]
        centre: Option<[f64; 3]>,
        /// Only report: whether «Ещё так же» applies, the ring's centre and the counts.
        #[serde(default)]
        info: bool,
    },
    /// A row: `count` copies of the things, each `step` (Source units) further on, as one undo step.
    Row {
        #[serde(default)]
        ids: Option<Vec<u64>>,
        step: [f32; 3],
        count: u32,
    },
    Delete {
        #[serde(default)]
        ids: Option<Vec<u64>>,
    },
    /// New entity. With `model`: a prop, class chosen from the model ($staticprop -> prop_static, else
    /// prop_dynamic). With `class: "light"` and no model: a light with `color` and `brightness`.
    /// Without `pos` it goes where the view centre meets the ground; `ground` (default true) sets it down.
    Place {
        #[serde(default)]
        model: Option<String>,
        #[serde(default)]
        class: Option<String>,
        #[serde(default)]
        pos: Option<[f32; 3]>,
        #[serde(default)]
        angles: Option<[f32; 3]>,
        #[serde(default)]
        skin: Option<usize>,
        #[serde(default = "yes")]
        ground: bool,
        #[serde(default)]
        color: Option<[u8; 3]>,
        #[serde(default)]
        brightness: Option<f32>,
        #[serde(default)]
        kv: Option<Map<String, Value>>,
        /// A model pushed into a wall gets its opening in the same step (`modelcut`). Requests from outside
        /// leave walls alone unless they ask.
        #[serde(default)]
        cut: Option<bool>,
    },
    Hide {
        #[serde(default)]
        ids: Option<Vec<u64>>,
    },
    /// Show `ids`, or everything hidden.
    Show {
        #[serde(default)]
        ids: Option<Vec<u64>>,
    },
    Undo,
    Redo,
    /// Point the view at the entities.
    Focus {
        #[serde(default)]
        ids: Option<Vec<u64>>,
    },
    /// Jump to a named place; without `name` lists them.
    Teleport {
        #[serde(default)]
        name: Option<String>,
    },
    /// Layer switches: `show`/`hide` layer codes (trees, plants, rocks, buildings, furniture, lights, other,
    /// brushes, water), `only` shows just these, `only_mine` shows only added or changed entities.
    Layers {
        #[serde(default)]
        show: Option<Vec<String>>,
        #[serde(default)]
        hide: Option<Vec<String>>,
        #[serde(default)]
        only: Option<Vec<String>>,
        #[serde(default)]
        only_mine: Option<bool>,
    },
    /// Scatter brush: models spread on the ground around `center` (or each of `centers`, one stroke).
    /// `density` = items per 100 x 100 units; `stroke` joins calls into one undo step.
    Scatter {
        models: Vec<String>,
        #[serde(default)]
        center: Option<[f32; 3]>,
        #[serde(default)]
        centers: Option<Vec<[f32; 3]>>,
        radius: f32,
        density: f32,
        #[serde(default = "yes")]
        random_yaw: bool,
        #[serde(default)]
        scale: Option<[f32; 2]>,
        #[serde(default)]
        tilt: bool,
        #[serde(default)]
        min_dist: Option<f32>,
        #[serde(default)]
        min_dist_props: Option<f32>,
        #[serde(default)]
        max_slope: Option<f32>,
        #[serde(default)]
        seed: Option<u64>,
        #[serde(default)]
        stroke: Option<u64>,
    },
    /// Eraser brush: props of `layers` (default: all prop layers) within `radius` of the centre(s).
    Erase {
        #[serde(default)]
        center: Option<[f32; 3]>,
        #[serde(default)]
        centers: Option<Vec<[f32; 3]>>,
        radius: f32,
        #[serde(default)]
        layers: Option<Vec<String>>,
        #[serde(default)]
        stroke: Option<u64>,
    },
    /// The «Растения» brush: `op` "paint" lays the models in the circle, "erase" takes them (or, with
    /// `erase_any`, any prop) away. Strokes with one `stroke` id are one undo step.
    Foliage {
        op: String,
        center: [f32; 3],
        #[serde(default)]
        models: Vec<String>,
        #[serde(default = "foliage_radius")]
        radius: f32,
        #[serde(default)]
        density: Option<f32>,
        #[serde(default)]
        spacing: Option<f32>,
        #[serde(default)]
        scale: Option<[f32; 2]>,
        #[serde(default)]
        lean: bool,
        #[serde(default)]
        erase_any: bool,
        #[serde(default)]
        seed: Option<u64>,
        #[serde(default)]
        stroke: Option<u64>,
    },
    /// «Заселить»: `plan` an area by a recipe (or `rows`), `apply` the ready plan as one step, `cancel`.
    Populate {
        op: String,
        #[serde(default)]
        area: Option<crate::populate::AreaKind>,
        /// Source x0, y0, x1, y1 for a rectangle.
        #[serde(default)]
        rect: Option<[f32; 4]>,
        /// Source x, y corners for an outline (area «outline»).
        #[serde(default)]
        poly: Option<Vec<[f32; 2]>>,
        #[serde(default)]
        recipe: Option<String>,
        #[serde(default)]
        rows: Option<Vec<crate::populate::Row>>,
        #[serde(default)]
        density: Option<f32>,
        #[serde(default)]
        seed: Option<u64>,
    },
    /// Random turn (`yaw` = up to that many degrees either way, 180 = any) and tilt, optional size range.
    Randomize {
        #[serde(default)]
        ids: Option<Vec<u64>>,
        #[serde(default)]
        yaw: Option<f32>,
        #[serde(default)]
        tilt: Option<f32>,
        #[serde(default)]
        scale: Option<[f32; 2]>,
        #[serde(default)]
        seed: Option<u64>,
    },
    /// Mirror, line up or space out the selected blocks, or else the selected things: op is mirror_x|y,
    /// align_x|y|z_min|mid|max or spread_x|y.
    Arrange {
        op: String,
    },
    /// Stand each entity on the slope under it: up follows the ground normal, yaw stays.
    Align {
        #[serde(default)]
        ids: Option<Vec<u64>>,
    },
    /// Select visible entities with the selection's models (`same_model`) and/or within `radius` of
    /// `center` (default: the selection's centre), optionally only of `layers`.
    SelectLike {
        #[serde(default)]
        same_model: bool,
        #[serde(default)]
        radius: Option<f32>,
        #[serde(default)]
        center: Option<[f32; 3]>,
        #[serde(default)]
        layers: Option<Vec<String>>,
        #[serde(default)]
        add: bool,
    },
    /// Make the entities one group (selecting one selects all), or `ungroup` them.
    Group {
        #[serde(default)]
        ids: Option<Vec<u64>>,
        #[serde(default)]
        ungroup: bool,
    },
    /// The selection (or these things and brushes) to the clipboard, in a form any map and any running editor
    /// can paste.
    Copy {
        #[serde(default)]
        ids: Option<Vec<u64>>,
        #[serde(default)]
        brushes: Option<Vec<u64>>,
    },
    /// Copy the selection, then delete it.
    Cut,
    /// Paste the clipboard with its bottom middle at `pos` (default: where the view centre meets the ground).
    Paste {
        #[serde(default)]
        pos: Option<[f32; 3]>,
    },
    /// Distance and height between two Source points, or between the origins of two entities.
    Measure {
        #[serde(default)]
        a: Option<[f32; 3]>,
        #[serde(default)]
        b: Option<[f32; 3]>,
        #[serde(default)]
        ids: Option<Vec<u64>>,
    },
    /// Drop a 72-unit player figure at `pos` (default: view centre on the ground); `clear` removes them all.
    Figure {
        #[serde(default)]
        pos: Option<[f32; 3]>,
        #[serde(default)]
        clear: bool,
    },
    /// The top-down map: `refresh` redraws it, `show` opens or closes its window, `path` copies the picture there.
    Minimap {
        #[serde(default)]
        show: Option<bool>,
        #[serde(default)]
        refresh: bool,
        #[serde(default)]
        path: Option<PathBuf>,
    },
    /// Fly to Source x/y, `height` above the ground there (default 220), keeping the view direction.
    Goto {
        x: f32,
        y: f32,
        #[serde(default)]
        height: Option<f32>,
    },
    /// Night preview (moon from light_environment, fog from env_fog_controller) and the 2D sky.
    Env {
        #[serde(default)]
        night: Option<bool>,
        #[serde(default)]
        sky: Option<bool>,
    },
    /// Answer the offer of a copy of unsaved work. Made against the map as it is on disk: `apply` puts its changes
    /// back, else it is set aside. Made against another state of the map: `apply` opens it as a map of its own,
    /// else it is deleted.
    Restore { apply: bool },
    /// Test of the crash path: confirm = "crash" panics on the next frame, "hang" stops the main thread.
    CrashTest { confirm: String },
    /// View helpers and grid settings.
    View {
        #[serde(default)]
        foliage: Option<bool>,
        #[serde(default)]
        foliage_distance: Option<f32>,
        #[serde(default)]
        snap: Option<bool>,
        #[serde(default)]
        grid: Option<f32>,
        #[serde(default)]
        angle_snap: Option<f32>,
    },
    /// Catalogue search. `cat`: category code, "fav", "recent", "map" or empty.
    Catalog {
        #[serde(default)]
        query: Option<String>,
        #[serde(default)]
        cat: Option<String>,
        #[serde(default)]
        pack: Option<String>,
        #[serde(default)]
        show_hidden: bool,
        #[serde(default)]
        limit: Option<usize>,
        #[serde(default)]
        offset: Option<usize>,
    },
    Favorite {
        model: String,
        #[serde(default = "yes")]
        on: bool,
    },
    /// Make sure thumbnails exist for these models; replies with their files once rendered.
    Thumbs { models: Vec<String> },
    /// Switch the UI tool: select, move, rotate, place (with `model`), thing (with `kind`: spawn, sound, fire,
    /// smoke, steam, spark, glow, cubemap; `sound` for the sound one).
    Tool {
        name: String,
        #[serde(default)]
        model: Option<String>,
        #[serde(default)]
        kind: Option<String>,
        #[serde(default)]
        sound: Option<String>,
    },
    /// Editor settings; `set` changes the given fields and saves them.
    Settings {
        #[serde(default)]
        set: Option<serde_json::Map<String, Value>>,
    },
    /// Catalogue tags. With `model`: its tags, changed by `tag` + `on`, `reset` or `name`.
    /// With `stats`: coverage per group and `sample` random models (same `seed`, same models).
    Tags {
        #[serde(default)]
        model: Option<String>,
        #[serde(default)]
        tag: Option<String>,
        #[serde(default = "yes")]
        on: bool,
        #[serde(default)]
        reset: bool,
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        stats: bool,
        #[serde(default)]
        sample: Option<usize>,
        #[serde(default)]
        seed: Option<u64>,
    },
    /// Sounds: `entity` lists the files an entity plays, `play` plays a file (`sound/...`), `stop` stops.
    Sound {
        #[serde(default)]
        entity: Option<u64>,
        #[serde(default)]
        play: Option<String>,
        #[serde(default)]
        looped: bool,
        #[serde(default)]
        volume: Option<f32>,
        #[serde(default)]
        stop: bool,
    },
    /// A named command, the same ones as the hotkeys, menus and the palette; without `name` lists them.
    Run {
        #[serde(default)]
        name: Option<String>,
    },
    /// Where on the map: everything like `ids` (same model, or same class for entities without one),
    /// or of `model` / `class`. `step` flies to the next (1) or previous (-1) one, `select_all` selects
    /// them, `clear` ends the search. Without fields: the current search.
    Where {
        #[serde(default)]
        ids: Option<Vec<u64>>,
        #[serde(default)]
        model: Option<String>,
        #[serde(default)]
        class: Option<String>,
        #[serde(default)]
        step: Option<i64>,
        #[serde(default)]
        select_all: bool,
        #[serde(default)]
        clear: bool,
        /// Take exactly `ids`, not everything like them.
        #[serde(default)]
        exact: bool,
        /// Everything with this catalogue tag, at this site (as `stats` names them), or on this layer.
        #[serde(default)]
        tag: Option<String>,
        #[serde(default)]
        site: Option<String>,
        #[serde(default)]
        layer: Option<String>,
        /// Everything matching a `list`-style expression.
        #[serde(default)]
        expr: Option<String>,
    },
    /// Counts by layer, by model (`top` rows, default 50), by tag, by site; my edits against the generator.
    Stats {
        #[serde(default)]
        top: Option<usize>,
    },
    /// Engine limits: last build (exact) and the document now (estimate); `id` one limit, `open` the window.
    Limits {
        #[serde(default)]
        id: Option<String>,
        #[serde(default)]
        open: Option<bool>,
        #[serde(default)]
        refresh: bool,
    },
    /// Problems: scans the map; `fix` applies the one-click fix to these ids (only of `kind` if given).
    Problems {
        #[serde(default)]
        fix: Option<Vec<u64>>,
        #[serde(default)]
        kind: Option<String>,
    },
    /// The undo history; `goto` undoes or redoes until that many steps are done.
    History {
        #[serde(default)]
        goto: Option<usize>,
    },
    /// Saved variants of the map: `save` (a name; empty numbers it), `restore` or `delete` by name.
    /// A variant that does not match the working copy is refused unless `force`.
    Variant {
        #[serde(default)]
        save: Option<String>,
        #[serde(default)]
        restore: Option<String>,
        #[serde(default)]
        delete: Option<String>,
        #[serde(default)]
        force: bool,
    },
    /// Camera bookmarks of this map: `save` the view (empty name: named after the place), `go`, `delete`.
    Bookmark {
        #[serde(default)]
        save: Option<String>,
        #[serde(default)]
        go: Option<String>,
        #[serde(default)]
        delete: Option<String>,
    },
    /// Model sets: `name` with `add` / `remove` models, or `delete` the set; without `name` lists them.
    Kit {
        #[serde(default)]
        name: Option<String>,
        #[serde(default)]
        add: Option<Vec<String>>,
        #[serde(default)]
        remove: Option<Vec<String>>,
        #[serde(default)]
        delete: bool,
    },
    /// Random yaw and a little size, then set down: trees and plants upright, the rest along the slope.
    Natural {
        #[serde(default)]
        ids: Option<Vec<u64>>,
        #[serde(default)]
        seed: Option<u64>,
    },
    /// Hide every point entity outside the selection; `show` brings them back.
    Isolate,
    /// A copy of the selection set down with its bottom centre at `pos`; `vary` gives it its own turn and
    /// size within the settings' limits. What Alt+click does.
    Stamp {
        pos: [f32; 3],
        #[serde(default)]
        vary: bool,
        #[serde(default)]
        seed: Option<u64>,
    },
    /// Interface switches for checks and shots, and a pointer standing in for the mouse.
    /// Without fields: what the interface shows now (panel, hover label, pick list).
    Ui(UiReq),
    /// Brushes: `op` select (brush, ray, at; structure), clear, grow, shrink, split_mode, split (brush), take_along (on),
    /// name / select_named / forget_name (name), move (delta), rotate (deg, pivot), transform (r, t), duplicate
    /// (delta), delete, hide, show_all, ground, stale_apply / stale_forget (rec), info.
    Brush(crate::brushes::BrushReq),
    Water(crate::water::WaterReq),
    /// The ground as one thing: select it, one material on it, delete it, lay it again.
    GroundSel(crate::groundsel::GroundReq),
    /// Things by points: op arm (what water|flat, width, depth, bank), make (pts [[x,y,z,width]…], closed, level),
    /// enter, pop, cancel, info, probe (at).
    Shape(crate::shape::ShapeReq),
    /// Each thing's own history: `list` (the picked thing or `key`), `restore` entry `at`, `stats`, `flush`.
    Objhist(crate::objhist::HistReq),
    /// The «Мир» panel: op info, set (part, keys), moon (height, bearing), preset (preset), add (part),
    /// overview (on); stroke joins changes into one undo step.
    World(crate::world::WorldReq),
    Disp(crate::disp_make::DispReq),
    /// Build modes: op plan (time per mode), start (mode draft/area/full; box, around camera/selection,
    /// radius, spawn; install; launch), status, cancel, dialog.
    Compile(crate::buildjob::CompileReq),
    /// Faces of brushes: `op` select (brush + side, or ray; add), clear, eyedrop (on), pick (brush + side or ray:
    /// take that face's look onto the selected faces), material (material; every side of the selected brushes
    /// when no face is selected), set / nudge (shift_u, shift_v, scale_u, scale_v, rot; stroke), fit,
    /// align (mode world|face), justify (h left|center|right, v top|center|bottom), reset, info.
    Face(crate::faces::FaceReq),
    /// Building tools: `op` wall (a, b; base, top, height, thick, sink, out/inn/edge; dry), delete (ent),
    /// settings (height, thick, sink, out/inn/edge, level, clear_level), cancel, info.
    House(crate::build::HouseReq),
    /// «Что тяжёлое»: what makes the map heavy (op heavy|wait; measure, view, top, open, refresh, heat).
    Opt(crate::opt::OptReq),
    Cordon(crate::cordon::CordonReq),
    /// Mouse and keys as the window would get them: `steps` like {"move":[x,y]}, {"click":"left"},
    /// {"press":"left"}, {"drag":{"to":[x,y],"frames":8}}, {"key":"Escape"}, {"wait":3}. One step a frame;
    /// `status` shows what is still pending.
    Input {
        steps: Vec<crate::input::Step>,
    },
    /// Files and the start screen as the window does them: `op` state, open, working_copy, close, dialog,
    /// dialog_result, answer, about (see app::AppReq).
    App(crate::app::AppReq),
    /// Write the map to a new .vmf and go on editing that file.
    SaveAs(crate::app::SaveAsReq),
    /// Recently opened maps; `remove` drops one, `clear` all.
    Recent(crate::app::RecentReq),
    /// Game, content, tools and per-map settings of the open map's project (see app::project::ProjectReq).
    Project(crate::app::project::ProjectReq),
    /// «Ресурсы проекта»: op state, import (paths), card (title, usage, surface, second_image, second_texture),
    /// create, cancel, remove (rel), reveal (rel), pick, pick_result (paths). See content::AssetsReq.
    Assets(crate::content::AssetsReq),
    /// A numbered copy beside the map: name_v012.vmf.
    SaveVersion(crate::app::history::VersionReq),
    /// Backups, autosaves and saved variants of the open map: list, compare, restore.
    Backups(crate::app::history::BackupsReq),
    /// The selection (or ids) as a VMF of its own.
    ExportVmf(crate::app::history::ExportReq),
    /// Everything of another VMF pasted into the map as one group.
    ImportVmf(crate::app::history::ImportReq),
    /// Why the thing at a window point is not selected by a click there; without t, the note on screen.
    Explain {
        #[serde(default)]
        at: Option<[f32; 2]>,
    },
    /// A whole new map from nothing (name, size, ground, time; dir; dry), then opened (see app::newmap).
    NewMap(crate::app::newmap::NewMapReq),
    /// «Настройки сборки» of a plain map: what the build would use and what is missing; `show` opens or closes it.
    BuildSettings {
        #[serde(default)]
        show: Option<bool>,
    },
    /// «Границы мира»: the playable box against the engine's limit; show, or move its edges (see bounds).
    Bounds(crate::bounds::BoundsReq),
    /// «Рельеф из карты высот»: a picture laid over the ground squares, or the ground saved as one (see heightmap).
    Heightmap(crate::heightmap::HeightmapReq),
    /// Hammer visgroups in «Слои»: op list, hide / show / only (ids), all.
    Visgroups(crate::visgroups::VisReq),
    /// Keyvalues and outputs of any entity, brush entities included (see outputs).
    Io(crate::outputs::IoReq),
    /// «Механизмы»: make (kind, ids), zone (lo, hi, once), link, unlink, rename, hinge, links, broken, owner, preview, select.
    Mech(crate::mech::MechReq),
    /// «Игровые объекты»: zone (kind or class, lo, hi, yaw, text), fgd (class or query).
    Game(crate::gameobj::GameReq),
    /// «Мои заготовки»: op list, save (name, replace), place (slug, at, yaw), rename, delete, export (path), import (path).
    Prefab(crate::prefab::PrefabReq),
    /// Tabs of open maps: op state, switch (index or path), next (back), close (index or path, choice).
    Tabs(crate::tabs::TabsReq),
    /// «Уронить» by physics: op start (ids), scatter (ids, count, radius inches, seed), status, cancel.
    Drop(crate::drop::DropReq),
    /// What a map made elsewhere holds that the editor does not show (kept as is on save); `close` closes the note.
    Foreign {
        #[serde(default)]
        close: bool,
    },
    /// The leak trail of the last build: op state, show (draw it, fly to the hole), hide.
    Leak(crate::leak::LeakReq),
    /// «Проверить карту»: op state, scan, open (with the hole test), close, holes.
    Ready(crate::ready::ReadyReq),
    /// «Собрать отражения»: op state, ask, cancel, run (the game takes them), close.
    Cubemaps(crate::cubemaps::CubeReq),
    /// «Упаковать карту для отправки»: op state, open, refresh, pack, close.
    SendPack(crate::content::sendpack::SendReq),
    /// «Наклейка» (info_overlay): op place (from, dir, material, size, angle), shape (overlay, size, angle, material,
    /// stroke), reattach (overlay), info, materials (query).
    Decal(crate::decal::DecalReq),
    /// Shared editing: join (addr, code, name), leave, status, save, digest, save_copy (path), drop.
    Collab(crate::collab::client::CollabReq),
    Quit,
}

/// Fields of the `ui` command; read by the interface on its next frame.
#[derive(Deserialize, Debug, Clone, Default, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct UiReq {
    /// Keep every painted text in the report (`texts.lines`) from now on.
    #[serde(default)]
    pub lines: Option<bool>,
    /// "catalog" or "map".
    #[serde(default)]
    pub source: Option<String>,
    /// "large", "small" or "rows".
    #[serde(default)]
    pub view: Option<String>,
    /// "browser" or "props".
    #[serde(default)]
    pub panel: Option<String>,
    #[serde(default)]
    pub settings: Option<bool>,
    #[serde(default)]
    pub legend: Option<bool>,
    #[serde(default)]
    pub help: Option<bool>,
    #[serde(default)]
    pub more: Option<bool>,
    #[serde(default)]
    pub filters: Option<Vec<String>>,
    #[serde(default)]
    pub show_filters: Option<bool>,
    #[serde(default)]
    pub search: Option<String>,
    /// Expand these groups of the map list (model path or class).
    #[serde(default)]
    pub expand: Option<Vec<String>>,
    /// Window pixel position of a pretend mouse; `release_pointer` gives the real one back.
    #[serde(default)]
    pub pointer: Option<[f32; 2]>,
    #[serde(default)]
    pub release_pointer: bool,
    /// A left click at the pointer, as the mouse would do it.
    #[serde(default)]
    pub click: bool,
    /// Tab: the next thing in the pick list.
    #[serde(default)]
    pub tab: bool,
    /// Opens the command palette with this text typed in.
    #[serde(default)]
    pub palette: Option<String>,
    #[serde(default)]
    pub close_palette: bool,
    /// Opens the context menu for what is under this window pixel, as a right click would.
    #[serde(default)]
    pub menu_at: Option<[f32; 2]>,
    #[serde(default)]
    pub close_menu: bool,
    /// Shows this text in the toast, as a command's word would come: for checks of its layout.
    #[serde(default)]
    pub toast: Option<String>,
    #[serde(default)]
    pub keys: Option<bool>,
    #[serde(default)]
    pub stats: Option<bool>,
    #[serde(default)]
    pub stats_tab: Option<usize>,
    #[serde(default)]
    pub problems: Option<bool>,
    #[serde(default)]
    pub history: Option<bool>,
    /// The 2D views to have open: "top", "front", "side".
    #[serde(default)]
    pub views: Option<Vec<String>>,
    /// Problem kinds to switch on or off in the list.
    #[serde(default)]
    pub problems_off: Option<Vec<String>>,
    #[serde(default)]
    pub confirm_delete: Option<bool>,
    /// Draws the grab areas of the handles and where the last press landed.
    #[serde(default)]
    pub debug_hits: Option<bool>,
}

fn yes() -> bool {
    true
}

fn foliage_radius() -> f32 {
    384.0
}

#[derive(Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct TfItem {
    pub id: u64,
    #[serde(default)]
    pub origin: Option<[f32; 3]>,
    #[serde(default)]
    pub angles: Option<[f32; 3]>,
    #[serde(default)]
    pub scale: Option<f32>,
}

impl Action {
    pub const NAMES: &[&str] = &[
        "status", "perf", "camera", "shot", "window_shot", "open", "save", "build", "list", "select", "raycast", "move", "rotate", "scale", "set", "transform", "ground", "duplicate", "delete",
        "place", "hide", "show", "undo", "redo", "focus", "teleport", "layers", "scatter", "erase", "randomize", "align", "select_like", "group",
        "copy", "cut", "paste", "measure", "figure", "minimap", "goto", "env", "restore", "crash_test", "view", "catalog", "favorite", "thumbs", "tool", "settings", "tags", "sound", "ui", "quit",
        "run", "where", "stats", "problems", "history", "variant", "bookmark", "kit", "natural", "isolate", "stamp", "brush", "water", "disp", "face", "house", "input", "limits", "compile", "foliage", "populate",
        "app", "save_as", "recent", "project", "save_version", "backups", "export_vmf", "import_vmf", "explain", "new_map", "build_settings", "bounds", "heightmap", "assets", "row", "copy_to", "repeat",
        "visgroups", "foreign", "io", "mech", "game", "prefab", "drop", "leak", "ready", "cubemaps", "send_pack", "decal", "collab", "shape", "objhist",
    ];

    /// Undo, saving, building, opening or closing a map, selecting another thing: a number typed into a card and not
    /// yet taken with Enter is written first, for the thing it was typed for.
    pub fn leaves_fields(&self) -> bool {
        matches!(self, Action::Undo | Action::Redo | Action::Save { .. } | Action::SaveAs(_) | Action::SaveVersion(_) | Action::Open { .. } | Action::NewMap(_) | Action::Build { .. } | Action::Compile(_) | Action::Select { .. } | Action::Quit | Action::App(crate::app::AppReq::Close { .. }))
    }

    fn needs_scene(&self) -> bool {
        !matches!(
            self,
            Action::Status | Action::Perf { .. } | Action::Quit | Action::Catalog { .. } | Action::Favorite { .. } | Action::View { .. } | Action::Tool { .. } | Action::Measure { a: Some(_), b: Some(_), .. }
                | Action::CrashTest { .. } | Action::Settings { .. } | Action::Tags { .. } | Action::Sound { entity: None, .. } | Action::Ui(_)
                | Action::Kit { .. } | Action::Run { name: None } | Action::Limits { .. }
                | Action::Open { .. } | Action::WindowShot { .. } | Action::App(_) | Action::SaveAs(_) | Action::Recent(_) | Action::Project(_) | Action::NewMap(_) | Action::BuildSettings { .. } | Action::Bounds(_)
                | Action::Collab(_) | Action::Tabs(_)
        )
    }
}

pub type ActionResult = Result<Value, String>;

pub struct Pending {
    pub action: Action,
    pub reply: Option<mpsc::Sender<ActionResult>>,
    /// Queued by the editor's own interface, for the map open at the time; the control port's commands are not.
    pub from_view: bool,
}

impl Pending {
    fn answer(self, r: ActionResult) {
        if let Some(tx) = self.reply {
            let _ = tx.send(r);
        }
    }
}

/// A finished action's message for the UI; `lines` open a report window.
pub struct Report {
    pub title: String,
    pub lines: Vec<String>,
    pub warnings: Vec<String>,
    pub error: bool,
}

/// A request from the UI or a hotkey that changes the tool rather than the map.
#[derive(Clone, Debug, PartialEq)]
pub enum ToolReq {
    Select,
    Move,
    Rotate,
    Place(String),
    PlaceLight,
    /// «Игровые» with a kind and, for the sound, a file.
    Thing(Option<String>, Option<String>),
    Scatter,
    Erase,
    Measure,
    Figure,
    Faces,
    Terrain,
    Build,
    Foliage,
    Block,
    Vertex,
    /// «Вершины» for a slope: only the top edges, and they go up and down.
    Slope,
    Clip,
    /// «Срезать угол»: an edge of a block cut off flat or rounded.
    Bevel,
    /// «Отверстие»: «Вырезать форму» set up for a plain hole, through or to a depth.
    Hole,
    /// «Проём»: a hole of a chosen shape dragged on a wall.
    Cutout,
    /// «Вырезать форму»: an outline on any face of a block, cut through it or kept.
    ShapeCut,
    /// «Приставная лестница»: a climb dragged up a wall.
    Ladder,
    Decal,
    /// «Править углы»: the corners of the selected outline block as handles.
    OutlineEdit,
}

#[derive(Resource)]
pub struct Actions {
    tx: mpsc::Sender<Pending>,
    rx: Mutex<mpsc::Receiver<Pending>>,
    queue: VecDeque<Pending>,
    job: Option<Job>,
    /// A window shot taken while a map loads, so the loading screen itself can be checked.
    side: Option<Job>,
    /// The start screen's picture of the map, taken beside the queue: it waits for the scene to warm up,
    /// and commands must not wait with it.
    pic_req: Option<Action>,
    pic: Option<Job>,
    quit_at: Option<Instant>,
    pub last_ui: Option<String>,
    pub report: Option<Report>,
    pub tool_req: Option<ToolReq>,
    pub warmup: Duration,
    pub build: Option<BuildState>,
    /// «Сохранить и выйти»: quit once the save is written and recorded, stay if it fails.
    pub quit_after_save: bool,
    /// «Выйти без сохранения»: the autosave is put aside on the way out, not offered next start.
    pub discard_on_exit: bool,
    /// A model replacement went through: the catalogue leaves replacement mode.
    pub replace_done: bool,
    pub crash_test: bool,
    /// Test of the watchdog: the main thread stops for good on the next frame.
    pub hang_test: bool,
    pub ui_req: Vec<UiReq>,
    /// What the interface showed last frame, for the `ui` command.
    pub ui_report: Value,
}

pub struct BuildState {
    pub proc: Proc,
    pub started: Instant,
}

enum Job {
    Shot(ShotJob),
    WindowShot { pending: Pending, path: PathBuf, started: Instant, frames: u32, captured: Arc<Mutex<bool>> },
    Script { pending: Pending, proc: Proc, kind: ScriptKind },
    Reopen { pending: Pending },
    Thumbs { pending: Pending, models: Vec<String>, until: Instant },
    Minimap { pending: Pending, path: Option<PathBuf>, until: Instant },
}

enum ScriptKind {
    Save { written: Value, forget: Vec<String> },
    Open { path: PathBuf },
}

impl Actions {
    pub fn new(warmup: Duration) -> Self {
        let (tx, rx) = mpsc::channel();
        Self { tx, rx: Mutex::new(rx), queue: VecDeque::new(),
            job: None, side: None, pic_req: None, pic: None, quit_at: None, discard_on_exit: false, last_ui: None, report: None, tool_req: None, warmup, build: None, quit_after_save: false, replace_done: false, crash_test: false, hang_test: false, ui_req: Vec::new(), ui_report: Value::Null }
    }

    pub fn sender(&self) -> mpsc::Sender<Pending> {
        self.tx.clone()
    }

    pub fn push(&mut self, action: Action) {
        self.queue.push_back(Pending { action, reply: None, from_view: true });
    }

    #[cfg(test)]
    pub fn queued(&self) -> Vec<&Action> {
        self.queue.iter().map(|p| &p.action).collect()
    }

    /// Queued like `push`, but its outcome is not shown in the status line.
    pub fn push_quiet(&mut self, action: Action) {
        let (tx, _) = mpsc::channel();
        self.queue.push_back(Pending { action, reply: Some(tx), from_view: true });
    }

    /// Another map takes the window: what the interface asked of the old map and is still waiting behind the
    /// load (a confirm pressed while the next map was opening) is dropped, so it cannot act on the new one by the
    /// same ids. Commands from the control port and requests that need no map (open, tabs, settings) stay.
    pub fn drop_old_map(&mut self) -> usize {
        let n = self.queue.len();
        self.queue.retain(|p| !p.from_view || !p.action.needs_scene());
        n - self.queue.len()
    }

    /// A picture for the start screen, taken when the scene is ready; a newer request replaces an older one.
    pub fn picture(&mut self, action: Action) {
        self.pic_req = Some(action);
    }

    pub fn busy(&self) -> bool {
        self.job.is_some() || !self.queue.is_empty()
    }

    /// Whether a map-replacing or tab-switching action is already queued.
    pub(crate) fn has_pending_map_change(&self) -> bool {
        self.queue.iter().any(|p| {
            replaces_map(&p.action)
                || matches!(
                    &p.action,
                    Action::Tabs(
                        crate::tabs::TabsReq::Switch { .. }
                            | crate::tabs::TabsReq::Next { .. }
                            | crate::tabs::TabsReq::Close { .. }
                            | crate::tabs::TabsReq::LessonOver
                    )
                )
        })
    }

    /// Anything that must be polled next frame: a command, a job, a build, a pending quit.
    pub fn working(&self) -> bool {
        self.busy() || self.side.is_some() || self.pic.is_some() || self.pic_req.is_some() || self.quit_at.is_some() || self.build.as_ref().is_some_and(|b| !b.proc.done())
    }

    pub fn saving(&self) -> bool {
        matches!(self.job, Some(Job::Script { kind: ScriptKind::Save { .. }, .. })) || self.queue.iter().any(|q| matches!(q.action, Action::Save { .. }))
    }

    pub fn job_label(&self) -> Option<&'static str> {
        match &self.job {
            Some(Job::Shot(_)) | Some(Job::WindowShot { .. }) => Some("Снимок…"),
            Some(Job::Script { kind: ScriptKind::Save { .. }, .. }) => Some("Сохраняю… записываю правки"),
            Some(Job::Script { kind: ScriptKind::Open { .. }, .. }) => Some("Готовлю рабочую копию карты…"),
            Some(Job::Reopen { .. }) => Some("Загрузка карты…"),
            Some(Job::Thumbs { .. }) => Some("Значки каталога…"),
            Some(Job::Minimap { .. }) => Some("Рисую карту сверху…"),
            None => None,
        }
    }
}

struct ShotJob {
    pending: Pending,
    path: PathBuf,
    cam: Entity,
    image: Handle<Image>,
    size: (u32, u32),
    started: Instant,
    frames: u32,
    requested: bool,
    captured: Arc<Mutex<bool>>,
    view: Value,
}

#[derive(Component)]
pub struct ShotCam;

/// A shot in the editor's even light, whatever light the view has.
#[derive(Component)]
pub struct EvenShot;

pub fn camera_json(tf: &Transform, ctl: &CamCtl) -> Value {
    let p = tf.translation;
    let d = tf.forward().as_vec3();
    json!({
        "pos": [r1(p.x), r1(-p.z), r1(p.y)],
        "ang": [r1(-ctl.pitch.to_degrees()), r1((-d.z).atan2(d.x).to_degrees())],
        "speed": r1(ctl.speed),
    })
}

fn r1(v: f32) -> f64 {
    (v as f64 * 10.0).round() / 10.0
}

fn source_angles(tf: &Transform, ctl: &CamCtl) -> (f32, f32) {
    let d = tf.forward().as_vec3();
    (-ctl.pitch.to_degrees(), (-d.z).atan2(d.x).to_degrees())
}

/// Points the view at the entities from a little above, keeping the heading.
pub(crate) fn focus_ids(world: &mut World, ids: &[u64]) -> ActionResult {
    let ents = world.resource::<Ents>();
    let brushes = world.get_resource::<crate::brushes::Brushes>();
    let mut lo = Vec3::splat(f32::MAX);
    let mut hi = Vec3::splat(f32::MIN);
    for id in ids {
        if let Some(pi) = ents.pick.get(id) {
            lo = lo.min(pi.lo);
            hi = hi.max(pi.hi);
        } else if let Some(i) = brushes.and_then(|b| b.info.get(id)) {
            let (a, b) = (Vec3::from_array(to_bevy32(i.geo.lo.map(|v| v as f32))), Vec3::from_array(to_bevy32(i.geo.hi.map(|v| v as f32))));
            lo = lo.min(a.min(b));
            hi = hi.max(a.max(b));
        }
    }
    if lo.x > hi.x {
        return Err("nothing to focus on".into());
    }
    let c = (lo + hi) * 0.5;
    let r = ((hi - lo).length() * 0.5).max(48.0);
    let (cam, tf) = main_cam(world).ok_or("no camera")?;
    let mut dir = tf.forward().as_vec3();
    if dir.y > -0.25 {
        dir = Vec3::new(dir.x, -0.35, dir.z).normalize();
    }
    let eye = c - dir * (r * 2.6);
    let mut tf2 = tf;
    let pitch = -dir.y.asin().to_degrees();
    let yaw = (-dir.z).atan2(dir.x).to_degrees();
    world.resource_scope(|_, mut ctl: Mut<CamCtl>| place_camera(&mut tf2, &mut ctl, eye, pitch, yaw));
    world.entity_mut(cam).insert(tf2);
    Ok(camera_json(&tf2, world.resource::<CamCtl>()))
}

/// Camera to a Source position and pitch/yaw.
pub(crate) fn set_camera(world: &mut World, pos: [f32; 3], ang: [f32; 2]) -> ActionResult {
    let (cam, tf) = main_cam(world).ok_or("no camera")?;
    let mut tf2 = tf;
    world.resource_scope(|_, mut ctl: Mut<CamCtl>| place_camera(&mut tf2, &mut ctl, Vec3::from_array(to_bevy32(pos)), ang[0], ang[1]));
    world.entity_mut(cam).insert(tf2);
    Ok(camera_json(&tf2, world.resource::<CamCtl>()))
}

pub(crate) fn main_cam_pub(world: &mut World) -> Option<(Entity, Transform)> {
    main_cam(world)
}

/// Where a copy goes when no offset is given: beside the original, to the right on screen, along the map
/// axis nearest to the camera's right, one own size plus a gap away, rounded up to the grid. Source units;
/// `lo`/`hi` is the original's box in view space.
pub(crate) fn beside_offset(world: &mut World, lo: Vec3, hi: Vec3) -> [f32; 3] {
    let g = world.resource::<ViewState>().grid.max(1.0);
    let right = main_cam(world).map(|(_, t)| *t.right()).unwrap_or(Vec3::X);
    let r = to_source(right);
    let size = to_source(hi - lo).map(f32::abs);
    let (axis, sign) = if r[0].abs() >= r[1].abs() { (0, r[0].signum()) } else { (1, r[1].signum()) };
    let gap = (size[axis] * 0.25).clamp(8.0, 64.0);
    let step = ((size[axis] + gap) / g).ceil() * g;
    let mut off = [0.0; 3];
    off[axis] = sign * step.max(g);
    off
}

fn main_cam(world: &mut World) -> Option<(Entity, Transform)> {
    let mut q = world.query_filtered::<(Entity, &Transform), (With<MainCam>, Without<ShotCam>)>();
    q.single(world).ok().map(|(e, t)| (e, *t))
}

pub fn ent_json(id: u64, e: &Ent, world: &World) -> Value {
    let sel = world.resource::<Selection>().ids.contains(&id);
    let hidden = world.resource::<ViewState>().hidden.contains(&id);
    let mut v = json!({
        "id": id,
        "class": e.class(),
        "origin": e.vec3("origin"),
        "selected": sel,
        "hidden": hidden,
    });
    if let Some(m) = e.get("model") {
        v["model"] = json!(m);
    }
    if let Some(a) = e.vec3("angles") {
        v["angles"] = json!(a);
    }
    if let Some(s) = e.get("skin") {
        v["skin"] = json!(s.trim().parse::<i64>().unwrap_or(0));
    }
    if e.get(editor::scale_key(e)).is_some() {
        v["scale"] = json!(editor::ent_scale(e));
    }
    if let Some(n) = e.get("targetname") {
        v["targetname"] = json!(n);
    }
    let sw = crate::slots::swaps(e);
    if !sw.is_empty() {
        v["mats"] = json!(sw.iter().map(|s| json!({"index": s.index, "orig": s.orig, "material": s.mat})).collect::<Vec<_>>());
    }
    let ents = world.resource::<Ents>();
    if let Some(l) = ents.layer.get(&id) {
        v["layer"] = json!(l.code());
    }
    v["mine"] = json!(ents.mine.contains(&id));
    if let Some(p) = ents.pick.get(&id) {
        let (a, b) = (to_source(p.lo), to_source(p.hi));
        v["box"] = json!([[a[0].min(b[0]), a[1].min(b[1]), a[2].min(b[2])], [a[0].max(b[0]), a[1].max(b[1]), a[2].max(b[2])]]);
    }
    if let Some(g) = world.get_resource::<tools::Groups>().and_then(|g| g.of.get(&id).copied()) {
        v["group"] = json!(g);
    }
    v
}

fn perf_report(world: &mut World) -> Value {
    let mut r = world.resource::<crate::perf::Perf>().report(world.get_resource::<bevy::render::renderer::RenderDevice>());
    let gpu: Vec<Value> = world
        .resource::<DiagnosticsStore>()
        .iter()
        .filter(|d| d.path().as_str().starts_with("render/") && d.path().as_str().contains("elapsed"))
        .filter_map(|d| d.average().map(|v| json!([d.path().as_str(), (v * 100.0).round() / 100.0])))
        .collect();
    if !gpu.is_empty() {
        r["gpu_ms"] = json!(gpu);
    }
    let win = world.query_filtered::<&Window, With<bevy::window::PrimaryWindow>>().iter(world).next().map(|w| (w.focused, w.visible, w.resolution.physical_width(), w.resolution.physical_height()));
    r["window"] = json!({
        "occluded": world.resource::<crate::perf::WinState>().occluded,
        "focused": win.map(|w| w.0),
        "visible": win.map(|w| w.1),
        "size": win.map(|w| [w.2, w.3]),
    });
    r
}

fn status(world: &mut World) -> Value {
    let cam = main_cam(world).map(|(_, t)| t);
    // what the main camera spans: vertical field of view in degrees and the window in logical pixels
    let cam_view = {
        let mut q = world.query_filtered::<(&Camera, &Projection), (With<MainCam>, Without<ShotCam>)>();
        q.single(world).ok().map(|(c, p)| {
            let fov = if let Projection::Perspective(p) = p { Some(r1(p.fov.to_degrees())) } else { None };
            json!({"fov": fov, "size": c.logical_viewport_size().map(|s| [s.x, s.y])})
        })
    };
    let loader = world.resource::<Loader>();
    let loaded = world.resource::<Loaded>();
    let diag = world.resource::<DiagnosticsStore>();
    let ctl = world.resource::<CamCtl>();
    let actions = world.resource::<Actions>();
    let fps = diag.get(&FrameTimeDiagnosticsPlugin::FPS).and_then(|d| d.smoothed());
    let ms = diag.get(&FrameTimeDiagnosticsPlugin::FRAME_TIME).and_then(|d| d.smoothed());
    let mut v = json!({
        "build": crate::app::version::ID,
        "version": crate::app::VERSION,
        "map": loader.map.clone(),
        // where Ctrl+S writes: after «Сохранить как» no longer the map that was opened
        "file": world.get_resource::<Editor>().map(|e| e.doc.path.display().to_string()),
        "loaded": loaded.done && loaded.error.is_none(),
        "error": loaded.error.clone(),
        "fps": fps.map(|f| f.round()),
        "frame_ms": ms.map(|m| (m * 100.0).round() / 100.0),
        "camera": cam.map(|t| camera_json(&t, ctl)),
        "camera_view": cam_view,
        "busy": actions.busy(),
        "job": actions.job_label(),
        "input_pending": world.resource::<crate::input::Script>().pending(),
        "port_only_input": crate::input::port_only(),
        "viewer_refused": world.get_resource::<crate::collab::client::Collab>().map_or(0, |c| c.viewer_refused),
        "restored_from_minimised": crate::input::restored(),
        "pointer": world.resource::<crate::input::Pointer>().pos.map(|p| [p.x, p.y]),
    });
    {
        let s = world.resource::<crate::app::Session>();
        v["start_screen"] = json!(s.start);
        v["mode"] = json!(s.mode.map(|m| m.code()));
        v["asking"] = json!(s.confirm.is_some());
    }
    if let Some(u) = world.get_resource::<crate::ui::UiState>() {
        // empty before the first frame has loaded the set: checks read it once the editor is drawing
        v["icons"] = json!({"loaded": u.icons.tex.len(), "missing_art": crate::icons::missing_art(&u.icons)});
    }
    #[cfg(feature = "licensed")]
    if world.contains_resource::<crate::license::LicenseUi>() {
        v["license"] = crate::license::status(world);
    }
    if let Some(b) = &actions.build {
        let lines = b.proc.lines();
        v["build"] = json!({
            "running": !b.proc.done(),
            "exit": b.proc.exit(),
            "elapsed_s": r1(b.started.elapsed().as_secs_f32()),
            "last_lines": lines.iter().rev().take(8).rev().collect::<Vec<_>>(),
        });
    }
    if !loaded.done {
        let p = loader.prog.lock().unwrap();
        v["loading"] = json!({"stage": p.stage.clone(), "done": p.done, "total": p.total, "elapsed_s": r1(loader.started.elapsed().as_secs_f32())});
    } else {
        v["load_s"] = json!(r1(loaded.load_s));
    }
    {
        // stage start times from the loader thread, then the build on the main thread
        let p = loader.prog.lock().unwrap();
        v["load_stages"] = json!(p.timings.iter().map(|(s, t)| json!([s, (t * 100.0).round() / 100.0])).collect::<Vec<_>>());
    }
    if let Some(ed) = world.get_resource::<Editor>() {
        let h = world.resource::<History>();
        let sel = world.resource::<Selection>();
        v["file"] = json!(ed.doc.path.display().to_string());
        v["unsaved"] = json!(ed.needs_save());
        v["unrecorded"] = json!(ed.unrecorded);
        v["changed_entities"] = json!(ed.doc.changed_ent_count());
        v["changed_brushes"] = json!(ed.doc.changed_solid_count());
        v["undo"] = json!(h.undo.len());
        v["redo"] = json!(h.redo.len());
        v["undo_mb"] = json!(((h.undo.iter().chain(h.redo.iter()).map(crate::editor::Group::bytes).sum::<usize>() as f64) / 1048576.0 * 10.0).round() / 10.0);
        v["selection"] = json!(sel.ids.iter().take(500).collect::<Vec<_>>());
        v["selection_count"] = json!(sel.ids.len());
        let bsel: Vec<u64> = world.get_resource::<crate::brushes::BrushSel>().map(|b| b.ids.iter().take(500).copied().collect()).unwrap_or_default();
        let bsel_count = world.get_resource::<crate::brushes::BrushSel>().map_or(0, |b| b.ids.len());
        v["brush_selection"] = json!(bsel);
        v["brush_selection_count"] = json!(bsel_count);
        let lib = world.resource::<crate::assets::Lib>();
        let s = &lib.stats;
        v["material_relief"] = json!(lib.relief_applied);
        v["material_relief_busy"] = json!(lib.relief_busy());
        v["counts"] = json!({
            "point_entities": ed.doc.points().count(),
            "props": world.resource::<Ents>().pick.values().filter(|p| p.model.is_some()).count(),
            "brush_faces": s.brush_faces,
            "displacements": s.disp_faces,
            "models_loaded": lib.models.len(),
            "models_missing": s.models_missing.len() + s.models_failed.len(),
            "materials_missing": s.materials_missing.len(),
            "textures_ok": s.textures_ok,
            "textures": s.textures_unique,
        });
    }
    #[cfg(feature = "memtrace")]
    {
        if let Some(lib) = world.get_resource::<crate::assets::Lib>() {
        let images = world.resource::<Assets<Image>>();
        let img_bytes: usize = images.iter().map(|(_, i)| i.data.as_ref().map_or(0, |d| d.len())).sum();
        let meshes = world.resource::<Assets<Mesh>>();
        v["mem"] = json!({
            "lib_tex": lib.tex.len(), "lib_mats": lib.mats.len(), "lib_models": lib.models.len(),
            "images": images.len(), "image_cpu_mb": (img_bytes as f64 / 1048576.0).round(),
            "meshes": meshes.len(), "materials": world.resource::<Assets<crate::render::WfMaterial>>().len(),
            "thumbs": world.get_resource::<Catalog>().map(|c| c.thumbs.len()),
            "entities": world.entities().len(),
        });
        }
    }
    if let Some(c) = world.get_resource::<Catalog>() {
        v["catalog"] = json!({"ready": c.ready(), "models": c.items.len(), "stock_only": c.export_error.is_some(), "stock": c.items.iter().filter(|i| i.pack == crate::stock::PACK).count(), "addons": c.items.iter().filter(|i| i.pack == crate::catalog::ADDON_PACK).count(), "addons_shown": c.items.iter().filter(|i| i.pack == crate::catalog::ADDON_PACK && !i.banned).count(), "sources": c.sources().into_iter().map(|(k, n)| json!([k, n])).collect::<Vec<_>>(), "thumbs_pending": c.pending_thumbs(), "thumbs_rendered": c.rendered, "tags": match c.tag_state { crate::catalog::TagState::Idle => "idle", crate::catalog::TagState::Running => "running", crate::catalog::TagState::Done(..) => "done" }, "thumbs_ready": c.thumbs.values().filter(|s| matches!(s, crate::catalog::ThumbState::Ready(_))).count()});
    }
    if world.contains_resource::<Editor>() {
        v["layers"] = layers_json(world);
        v["groups"] = json!(world.resource::<tools::Groups>().list.len());
        v["clipboard"] = json!(world.resource::<tools::Clip>().count());
        v["figures"] = json!(world.resource::<tools::Figures>().0.len());
    }
    v["env"] = world.resource::<crate::env::EnvState>().info.clone();
    v["minimap"] = world.resource::<crate::minimap::Minimap>().json();
    let (moons, shadow_lights) = crate::lit::light_counts(world);
    let glows = crate::litglow::count(world);
    v["eyes"] = world.resource::<crate::eyes::Eyes>().json();
    v["listen"] = world.resource::<crate::listen::Listen>().json();
    v["foliage"] = crate::foliage::status(world);
    v["populate"] = crate::populate::status(world);
    if let Some(c) = world.get_resource::<crate::litcheck::Check>() {
        v["light_check"] = c.json();
    }
    if let Some(l) = world.get_resource::<crate::lit::Lit>() {
        v["light"] = json!({"mode": l.mode.label(), "overlay": l.overlay, "quality": l.quality, "status": crate::lit::status(l), "error": l.error, "exposure": l.exposure, "brighter": l.brighter, "lift": l.lift(), "farz": l.farz, "busy": l.busy(), "bsp": l.bake.as_ref().map(|b| b.path.display().to_string()), "moons": moons, "shadow_lights": shadow_lights, "shadow_cap": l.shadow_cap, "glows": glows});
    }
    let req_preview = world
        .get_resource::<crate::lit::Lit>()
        .map_or(crate::material::MaterialPreview::Ordinary, |l| l.material_preview);
    let (app_preview, preview_busy, supported, active) = world
        .get_resource::<crate::assets::Lib>()
        .map_or((crate::material::MaterialPreview::Ordinary, false, 0, 0), |lib| {
            (
                lib.preview_applied,
                lib.preview_busy() || lib.preview_applied != req_preview,
                lib.supported_dx12_count(),
                lib.active_dx12_count(),
            )
        });
    v["material_preview"] = json!({
        "requested": req_preview.code(),
        "requested_label": req_preview.label(),
        "applied": app_preview.code(),
        "applied_label": app_preview.label(),
        "busy": preview_busy,
        "relief": world.resource::<crate::settings::Settings>().material_relief,
        "supported": supported,
        "active": active,
    });
    if let Some(r) = world.get_resource::<crate::Restore>() {
        v["restore_offer"] = json!({"file": r.file.display().to_string(), "age_min": r.age_min, "same_map": r.same, "changes": r.count(), "brushes": r.solids.len(), "world": r.world.len()});
    }
    v["log"] = json!(crate::log::path().display().to_string());
    v
}

fn layer_list(v: &Option<Vec<String>>) -> Result<Option<HashSet<Layer>>, String> {
    match v {
        None => Ok(None),
        Some(list) => list
            .iter()
            .map(|c| Layer::from_code(c).ok_or_else(|| format!("no layer {c}; layers: {}", Layer::ALL.map(|l| l.code()).join(", "))))
            .collect::<Result<HashSet<_>, _>>()
            .map(Some),
    }
}

pub fn layers_json(world: &World) -> Value {
    let view = world.resource::<ViewState>();
    let ents = world.resource::<Ents>();
    let mut counts: std::collections::BTreeMap<Layer, usize> = Default::default();
    for l in ents.layer.values() {
        *counts.entry(*l).or_default() += 1;
    }
    let mut world_parts = 0;
    let list: Vec<Value> = Layer::ALL
        .iter()
        .map(|l| {
            let n = counts.get(l).copied().unwrap_or(0);
            if !l.is_entity_layer() {
                world_parts += 1;
            }
            json!({"code": l.code(), "label": l.label(), "visible": !view.layers_off.contains(l), "entities": n})
        })
        .collect();
    json!({"layers": list, "only_mine": view.only_mine, "mine": ents.mine.len(), "culled": view.culled.len(), "hidden": view.hidden.len()})
}

/// Where the cursor or the view centre would put something: a point given, else the view centre on the ground.
fn at_or_view(world: &mut World, pos: Option<[f32; 3]>) -> Result<[f32; 3], String> {
    match pos {
        Some(p) => Ok(p),
        None => view_ground(world).map(to_source).ok_or_else(|| "the view centre does not point at the ground".into()),
    }
}

fn centers(world: &mut World, center: Option<[f32; 3]>, list: Option<Vec<[f32; 3]>>) -> Result<Vec<[f32; 3]>, String> {
    match (center, list) {
        (_, Some(l)) if !l.is_empty() => Ok(l),
        (c, _) => Ok(vec![at_or_view(world, c)?]),
    }
}

fn check_png_path(path: &std::path::Path) -> Result<(), String> {
    if !path.extension().map(|e| e.eq_ignore_ascii_case("png")).unwrap_or(false) {
        return Err(format!("{}: shot path must end in .png", path.display()));
    }
    let parent = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(std::path::Path::new("."));
    if !parent.is_dir() {
        return Err(format!("{}: folder does not exist", parent.display()));
    }
    // without access a shot is the one file still written: an old name is unlinked first, so a link
    // standing there cannot carry the picture over a map
    if !crate::license::ok() && std::fs::symlink_metadata(path).is_ok() {
        std::fs::remove_file(path).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    Ok(())
}

pub(crate) fn target_ids(world: &World, ids: &Option<Vec<u64>>) -> Result<Vec<u64>, String> {
    let ed = world.resource::<Editor>();
    let list: Vec<u64> = match ids {
        Some(v) => v.clone(),
        None => world.resource::<Selection>().ids.iter().copied().collect(),
    };
    if list.is_empty() {
        return Err("nothing selected".into());
    }
    for id in &list {
        if ed.doc.get(*id).is_none() {
            return Err(format!("no entity {id}"));
        }
        if !ed.doc.is_point(*id) {
            return Err(format!("entity {id} is a brush entity; brushes are read-only"));
        }
    }
    Ok(list)
}

pub(crate) fn get_ent(world: &World, id: u64) -> Ent {
    world.resource::<Editor>().doc.get(id).cloned().unwrap()
}

pub(crate) fn edited(world: &mut World, label: &str, states: Vec<(u64, Option<Ent>)>) -> ActionResult {
    let ids = editor::apply(world, label, states)?;
    let ents: Vec<Value> = ids
        .iter()
        .filter_map(|id| world.resource::<Editor>().doc.get(*id).cloned().map(|e| ent_json(*id, &e, world)))
        .collect();
    Ok(json!({ "changed": ids, "entities": ents }))
}

fn val_str(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Array(a) => a.iter().map(val_str).collect::<Vec<_>>().join(" "),
        other => other.to_string(),
    }
}

/// Whether the model may be a prop_static, and whether it may only be a physics prop.
fn model_static(world: &mut World, model: &str) -> Result<(bool, bool), String> {
    let info = editor::model_info(world, model).ok_or_else(|| format!("{model}: not found"))?;
    if !info.ok {
        return Err(format!("{model}: {}", info.error.unwrap_or_else(|| "cannot be loaded".into())));
    }
    Ok((info.static_prop, info.physics_only))
}

fn prop_class_for(model: &str, st: bool, phys: bool, wanted: Option<&str>) -> Result<String, String> {
    match wanted {
        Some(c) if c.eq_ignore_ascii_case("prop_static") && !st => Err(format!(
            "{model} has no $staticprop: as prop_static it would stand in its bind pose in game; use prop_dynamic"
        )),
        Some(c) if c.eq_ignore_ascii_case("prop_static") && phys => Err(format!(
            "{model} is a physics model (prop_data): vbsp deletes it as prop_static; use prop_physics"
        )),
        Some(c) => Ok(c.to_string()),
        None if phys => Ok("prop_physics".to_string()),
        None => Ok(if st { "prop_static" } else { "prop_dynamic" }.to_string()),
    }
}

/// Promotes a marked stationary `prop_dynamic_override` to native `prop_static` on model
/// replacement only when both the new model and the entity's per-instance fields are native-static
/// compatible.
fn maybe_promote_still_override(e: &mut Ent, info: &scene::ModelInfo) {
    if crate::things::is_still_override(e) && crate::things::can_native_static_ent(e, info) {
        e.set("classname", "prop_static".to_string());
        e.remove(crate::things::STILL_KEY);
        editor::fix_scale_key(e);
    }
}

/// The class a prop of this model may use; asking for prop_static on a model without $staticprop, or on one
/// vbsp keeps for physics only, is refused.
pub(crate) fn prop_class(world: &mut World, model: &str, wanted: Option<&str>) -> Result<String, String> {
    let (st, phys) = model_static(world, model)?;
    prop_class_for(model, st, phys, wanted)
}

/// Where the view centre meets the ground, in Bevy space.
pub(crate) fn view_ground(world: &mut World) -> Option<Vec3> {
    let (_, t) = main_cam(world)?;
    let d = t.forward().as_vec3();
    let h = editor::cast(world, t.translation, d, &HashSet::new(), true)?;
    Some(t.translation + d * h.t)
}

fn places(world: &World) -> Vec<(String, [f32; 3], [f32; 2])> {
    world.resource::<crate::Places>().0.clone()
}

/// Delete, duplicate, hide, move and ground route through brushes when brushes (alone or mixed with
/// point entities) are selected so everything moves, copies or deletes in one atomic undo step.
fn brush_route(world: &World, a: &Action) -> Option<crate::brushes::BrushReq> {
    let has_brushes = world.get_resource::<crate::brushes::BrushSel>().is_some_and(|s| !s.ids.is_empty());
    if !has_brushes {
        return None;
    }
    let has_ents = world.get_resource::<Selection>().is_some_and(|s| !s.ids.is_empty());
    let op = match a {
        Action::Delete { ids: None } => "delete",
        Action::Duplicate { ids: None, .. } => "duplicate",
        Action::Hide { ids: None } => "hide",
        Action::Move { ids: None, delta: Some(_), to: None } => "move",
        Action::Ground { ids: None } if !has_ents => "ground",
        _ => return None,
    };
    let delta = match a {
        Action::Duplicate { offset: Some(o), .. } => Some([o[0] as f64, o[1] as f64, o[2] as f64]),
        Action::Move { delta: Some(d), .. } => Some([d[0] as f64, d[1] as f64, d[2] as f64]),
        _ => None,
    };
    Some(crate::brushes::BrushReq { op: op.into(), delta, ..Default::default() })
}

/// Actions that put another map in the editor's place.
pub(crate) fn replaces_map(a: &Action) -> bool {
    use crate::app::{AppReq, DialogKind};
    match a {
        Action::Open { .. } | Action::NewMap(_) => true,
        Action::App(r) => matches!(r, AppReq::Open { .. } | AppReq::OpenShared { .. } | AppReq::WorkingCopy { .. } | AppReq::Close { .. } | AppReq::DialogResult { kind: DialogKind::Open, path: Some(_) }),
        _ => false,
    }
}

/// Actions that open another map in its own tab without forcing the current Online session out.
fn opens_in_tab(a: &Action) -> bool {
    use crate::app::{AppReq, DialogKind};
    match a {
        Action::NewMap(r) => !r.force,
        Action::App(r) => matches!(
            r,
            AppReq::Open { force: false, .. } | AppReq::DialogResult { kind: DialogKind::Open, path: Some(_) }
        ),
        _ => false,
    }
}

/// An action run at once, outside the queue: a typed number written before what comes next sees the map.
pub fn run_now(world: &mut World, action: Action) {
    if let Some(job) = execute(world, Pending { action, reply: None, from_view: false }) {
        let mut a = world.resource_mut::<Actions>();
        if a.job.is_none() {
            a.job = Some(job);
        }
    }
}

/// What still goes through while the editor has no access: looking at the window, its shots and settings,
/// quitting, and saving a map that was open when access ran out.
fn without_access(world: &World, a: &Action) -> bool {
    match a {
        Action::Status | Action::Perf { .. } | Action::Input { .. } | Action::WindowShot { .. } | Action::Ui(_) | Action::Quit | Action::Settings { .. } => true,
        Action::App(crate::app::AppReq::State | crate::app::AppReq::About { .. }) => true,
        Action::Drop(crate::drop::DropReq::Status) => true,
        Action::Save { path: None } => crate::license::may_save() && crate::app::has_map(world),
        _ => false,
    }
}

fn execute(world: &mut World, p: Pending) -> Option<Job> {
    use crate::collab::client;
    if !crate::license::ok() && !without_access(world, &p.action) {
        finish(world, p, Err("нет доступа: ключ не проверен".into()));
        return None;
    }
    if client::viewer(world) {
        client::rollback_viewer(world);
        if client::viewer_action(world, &p.action) {
            client::viewer_refusal(world);
            p.answer(Err(client::VIEWER_TEXT.into()));
            return None;
        }
    }
    let mut action = p.action.clone();
    if let Some(mut r) = brush_route(world, &action) {
        // Delete pressed in the editor asks before taking what is inside; the control port deletes at once
        if r.op == "delete" && p.reply.is_none() {
            r.ask = Some(true);
        }
        action = Action::Brush(r);
    }
    if let Some(a) = crate::groundsel::route(world, &action, p.reply.is_none()) {
        action = a;
    }
    if matches!(&action, Action::Select { clear: true, .. }) && world.get_resource::<crate::brushes::BrushSel>().is_some_and(|s| !s.ids.is_empty()) {
        let _ = crate::brushes::op(world, crate::brushes::BrushReq { op: "clear".into(), ..Default::default() });
    }
    if matches!(&action, Action::App(crate::app::AppReq::OpenShared { .. })) {
        if !client::is_shared_copy(world, &action) { return None; }
    } else if crate::collab::active(world) && replaces_map(&action) {
        if !(opens_in_tab(&action) && crate::tabs::can_park(world)) {
            if p.from_view && matches!(&action, Action::App(crate::app::AppReq::Close { .. })) {
                crate::collab::room::ask_leave_or_stop(world);
            }
            finish(world, p, Err("Чтобы сменить карту, выберите в меню «Онлайн» пункт «Закрыть комнату…» или «Отключиться…».".into()));
            return None;
        }
    }
    if let Some(text) = crate::drop::refuses(world, &action) {
        crate::ui::modebar::say(world, text.clone(), None);
        finish(world, p, Err(text));
        return None;
    }
    if let Some(what) = crate::collab::client::unshared_action(&action) {
        let text = crate::collab::client::not_shared_text(what);
        crate::ui::modebar::say(world, text.clone(), None);
        finish(world, p, Err(text));
        return None;
    }
    let hiding = crate::hidden::before(world, &action);
    if let Some(r) = crate::hidden::undo_redo(world, &action) {
        finish(world, p, r);
        return None;
    }
    let r: ActionResult = match action {
        Action::Brush(req) => crate::brushes::op(world, req),
        Action::Water(req) => crate::water::op(world, req),
        Action::GroundSel(req) => crate::groundsel::op(world, req),
        Action::Shape(req) => crate::shape::op(world, req),
        Action::Objhist(req) => crate::objhist::op(world, req),
        Action::World(req) => crate::world::op(world, req),
        Action::Disp(req) => crate::disp_make::op(world, req),
        Action::Face(req) => crate::faces::op(world, req),
        Action::House(req) => crate::build::op(world, req),
        Action::Opt(req) => crate::opt::op(world, req),
        Action::Cordon(req) => crate::cordon::op(world, req),
        Action::Input { steps } => {
            let n = world.resource_mut::<crate::input::Script>().queue(steps);
            Ok(json!({"queued": n}))
        }
        Action::Status => Ok(status(world)),
        Action::Perf { reset } => {
            let r = perf_report(world);
            if reset {
                world.resource_mut::<crate::perf::Perf>().reset();
            }
            Ok(r)
        }
        Action::Camera { pos, ang } => {
            let Some((cam, tf)) = main_cam(world) else {
                p.answer(Err("no camera".into()));
                return None;
            };
            let mut tf2 = tf;
            world.resource_scope(|_, mut ctl: Mut<CamCtl>| {
                let (pitch, yaw) = ang.map(|a| (a[0], a[1])).unwrap_or_else(|| source_angles(&tf, &ctl));
                let at = pos.map(|v| Vec3::from_array(to_bevy32(v))).unwrap_or(tf.translation);
                place_camera(&mut tf2, &mut ctl, at, pitch, yaw);
            });
            world.entity_mut(cam).insert(tf2);
            Ok(camera_json(&tf2, world.resource::<CamCtl>()))
        }
        Action::Shot { path, pos, ang, width, height, even } => {
            if let Err(e) = check_png_path(&path) {
                p.answer(Err(e));
                return None;
            }
            let Some((cam, tf)) = main_cam(world) else {
                p.answer(Err("no camera".into()));
                return None;
            };
            let proj = world.get::<Projection>(cam).cloned().unwrap_or_default();
            let size = (width.unwrap_or(1600).clamp(16, 8192), height.unwrap_or(900).clamp(16, 8192));
            let mut shot_tf = tf;
            let ctl0 = world.resource::<CamCtl>();
            let mut shot_ctl = CamCtl { ..*ctl0 };
            if pos.is_some() || ang.is_some() {
                let (pitch, yaw) = ang.map(|a| (a[0], a[1])).unwrap_or_else(|| source_angles(&tf, ctl0));
                let at = pos.map(|v| Vec3::from_array(to_bevy32(v))).unwrap_or(tf.translation);
                place_camera(&mut shot_tf, &mut shot_ctl, at, pitch, yaw);
            }
            let view = camera_json(&shot_tf, &shot_ctl);
            // same format as the window swap chain, so the window's pipelines are reused
            let mut img = Image::new_target_texture(size.0, size.1, TextureFormat::Bgra8UnormSrgb, None);
            img.texture_descriptor.usage |= TextureUsages::COPY_SRC;
            let image = world.resource_mut::<Assets<Image>>().add(img);
            let (fog, sky) = if even { (None, None) } else { crate::env::copy_view_env(world, cam) };
            let clear = if even { ClearColorConfig::Custom(world.resource::<crate::env::EnvState>().day_clear) } else { ClearColorConfig::default() };
            let cam = world
                .spawn((
                    Camera3d::default(),
                    Camera { order: -1, clear_color: clear, ..default() },
                    proj,
                    Tonemapping::None,
                    shot_tf,
                    RenderTarget::Image(image.clone().into()),
                    // without the moon's layer the flat night's moon does not reach this view
                    if even { bevy::camera::visibility::RenderLayers::layer(0) } else { crate::env::main_layers() },
                    ShotCam,
                ))
                .id();
            if even {
                // alpha −3: wf.wgsl draws the editor's even light and leaves out a moon this view may still see (the
                // game view's shadowed moon stands on layer 0 too); lit.rs keeps its game flag off this camera
                world.entity_mut(cam).insert((AmbientLight { color: Color::linear_rgba(0.0, 0.0, 0.0, -3.0), brightness: 1.0, ..default() }, EvenShot));
            }
            if let Some(f) = fog {
                world.entity_mut(cam).insert(f);
            }
            if let Some(s) = sky {
                world.entity_mut(cam).insert(s);
            }
            let job = ShotJob { pending: p, path, cam, image, size, started: Instant::now(), frames: 0, requested: false, captured: Arc::new(Mutex::new(false)), view };
            return Some(Job::Shot(job));
        }
        Action::WindowShot { path } => {
            if let Err(e) = check_png_path(&path) {
                p.answer(Err(e));
                return None;
            }
            if world.resource::<crate::Cli>().offscreen {
                p.answer(Err("no window in this mode; use shot".into()));
                return None;
            }
            return Some(Job::WindowShot { pending: p, path, started: Instant::now(), frames: 0, captured: Arc::new(Mutex::new(false)) });
        }
        Action::Open { path, fresh, force } => {
            let dirty = world.get_resource::<Editor>().map(|e| e.needs_save()).unwrap_or(false);
            if dirty && !force {
                Err("there are unsaved changes: save first, or pass force".into())
            } else {
                let paths = world.resource::<crate::AppPaths>();
                let target = path.clone().unwrap_or_else(|| paths.0.edit_vmf());
                if fresh || (path.is_none() && !target.exists()) {
                    let pp = &paths.0;
                    match owner::spawn(&pp.python, &pp.edits_py, &["open", "--no-launch"]) {
                        Ok(proc) => return Some(Job::Script { pending: p, proc, kind: ScriptKind::Open { path: target } }),
                        Err(e) => Err(e),
                    }
                } else if !target.exists() {
                    Err(format!("{}: no such file", target.display()))
                } else if let Err(e) = crate::app::files::check_vmf(&target) {
                    Err(e)
                } else {
                    crate::start_reload(world, target);
                    return Some(Job::Reopen { pending: p });
                }
            }
        }
        Action::App(req) => match crate::app::execute(world, req) {
            crate::app::AppOut::Done(r) => r,
            crate::app::AppOut::Reload(path) => {
                crate::start_reload(world, path);
                return Some(Job::Reopen { pending: p });
            }
            crate::app::AppOut::Then(action) => return execute(world, Pending { action, reply: p.reply, from_view: p.from_view }),
        },
        Action::Tabs(req) => match crate::tabs::execute(world, req) {
            crate::tabs::Out::Done(r) => r,
            crate::tabs::Out::Load(path) => {
                let mut s = world.resource_mut::<crate::app::Session>();
                s.error = None;
                s.opening = Some(path.clone());
                crate::start_reload(world, path);
                return Some(Job::Reopen { pending: p });
            }
            crate::tabs::Out::Then(action) => return execute(world, Pending { action, reply: p.reply, from_view: p.from_view }),
        },
        Action::SaveAs(r) => crate::app::save_as(world, &r.path),
        Action::Recent(r) => crate::app::recent_cmd(world, r),
        Action::Project(r) => crate::app::project::execute(world, r),
        Action::Assets(r) => crate::content::execute(world, r),
        Action::SaveVersion(r) => crate::app::history::save_version(world, r),
        Action::Backups(r) => crate::app::history::backups(world, r),
        Action::ExportVmf(r) => crate::app::history::export(world, r),
        Action::ImportVmf(r) => crate::app::history::import(world, r),
        Action::Explain { at } => crate::ui::explain::cmd(world, at),
        Action::Bounds(r) => crate::bounds::op(world, r),
        Action::Heightmap(r) => crate::heightmap::op(world, r),
        Action::Visgroups(r) => crate::visgroups::action(world, r),
        Action::Io(r) => crate::outputs::action(world, r),
        Action::Mech(r) => crate::mech::action(world, r),
        Action::Game(r) => crate::gameobj::action(world, r),
        Action::Prefab(r) => crate::prefab::action(world, r),
        Action::Drop(r) => crate::drop::action(world, r),
        Action::Foreign { close } => Ok(crate::foreign::info(world, close)),
        Action::Leak(r) => crate::leak::op(world, r),
        Action::Ready(r) => crate::ready::op(world, r),
        Action::Cubemaps(r) => crate::cubemaps::op(world, r),
        Action::SendPack(r) => crate::content::sendpack::op(world, r),
        Action::Decal(r) => crate::decal::op(world, r),
        Action::BuildSettings { show } => {
            if let Some(s) = show {
                crate::ui::buildset::set_open(s);
            }
            Ok(crate::plainbuild::settings_json(world))
        }
        Action::NewMap(r) => {
            // reuse the loaded VFS only when the open project adds no extra mounts; ensure_own_in skips its project overlay
            let has_mounts = world
                .get_resource::<crate::app::project::ProjectState>()
                .and_then(|p| p.get())
                .is_some_and(|l| !l.proj.mounts.is_empty());
            let vfs = (!has_mounts).then(|| world.get_resource::<crate::assets::Lib>().map(|l| l.vfs.clone())).flatten();
            match crate::app::newmap::make_with(&r, vfs.as_deref()) {
                Ok((_, info)) if r.dry => Ok(info),
                Ok((path, _)) => {
                    world.resource_mut::<crate::app::Session>().new_map = false;
                    if r.relief.as_deref() == Some("image") {
                        crate::heightmap::open_after_load();
                    }
                    let action = Action::App(crate::app::AppReq::Open { path, force: r.force });
                    return execute(world, Pending { action, reply: p.reply, from_view: p.from_view });
                }
                Err(e) => {
                    world.resource_mut::<crate::app::Session>().new_map_error = Some(e.clone());
                    Err(e)
                }
            }
        }
        // a shared map is written by its server
        Action::Save { path: None } if crate::collab::active(world) => crate::collab::client::request_save(world),
        Action::Collab(r) => crate::collab::client::request(world, r),
        Action::Save { path: None } if crate::app::is_plain(world) => {
            let r = crate::app::save_plain(world);
            let quit = std::mem::take(&mut world.resource_mut::<Actions>().quit_after_save);
            if r.is_ok() && quit {
                world.resource_mut::<Actions>().push(Action::Quit);
            }
            r
        }
        Action::Save { path } => match save(world, path) {
            Ok(Some((written, proc, forget))) => {
                return Some(Job::Script { pending: p, proc, kind: ScriptKind::Save { written, forget } });
            }
            Ok(None) => Ok(json!({"saved": true})),
            Err(e) => {
                world.resource_mut::<Actions>().quit_after_save = false;
                Err(e)
            }
        },
        Action::Build { install, gentle } => build(world, install, gentle),
        Action::Compile(req) => crate::buildjob::action(world, req),
        Action::List { query, layer, mine, class, model, min, max, selected, limit, expr } => (|| {
            let expr = match expr.as_deref().map(str::trim).filter(|x| !x.is_empty()) {
                Some(x) => Some(crate::work::parse_expr(x)?),
                None => None,
            };
            let want_layer = match &layer {
                Some(c) => Some(Layer::from_code(c).ok_or_else(|| format!("no layer {c}"))?),
                None => None,
            };
            let q = query.map(|q| q.to_lowercase());
            let ed = world.resource::<Editor>();
            let sel = world.resource::<Selection>();
            let ents = world.resource::<Ents>();
            let (lo, hi) = match (min, max) {
                (Some(a), Some(b)) => (Some([a[0].min(b[0]), a[1].min(b[1]), a[2].min(b[2])]), Some([a[0].max(b[0]), a[1].max(b[1]), a[2].max(b[2])])),
                _ => (None, None),
            };
            let cls = class.map(|c| c.to_ascii_lowercase());
            let mdl = model.map(|m| m.to_ascii_lowercase().replace('\\', "/"));
            let mut out = Vec::new();
            let mut total = 0;
            for (id, e) in ed.doc.points() {
                if selected && !sel.ids.contains(&id) {
                    continue;
                }
                if mine && !ents.mine.contains(&id) {
                    continue;
                }
                if let Some(l) = want_layer {
                    if ents.layer.get(&id) != Some(&l) {
                        continue;
                    }
                }
                if let Some(q) = &q {
                    if !crate::ui::ent_matches(id, e, q) {
                        continue;
                    }
                }
                if let Some(c) = &cls {
                    if !e.class().eq_ignore_ascii_case(c) {
                        continue;
                    }
                }
                if let Some(x) = &expr {
                    if !crate::work::expr_match(x, id, e, ents) {
                        continue;
                    }
                }
                if let Some(m) = &mdl {
                    if !e.get("model").map(|x| x.to_ascii_lowercase().contains(m.as_str())).unwrap_or(false) {
                        continue;
                    }
                }
                if let (Some(lo), Some(hi)) = (lo, hi) {
                    let Some(o) = e.vec3("origin") else { continue };
                    if (0..3).any(|k| o[k] < lo[k] || o[k] > hi[k]) {
                        continue;
                    }
                }
                total += 1;
                if out.len() < limit.unwrap_or(200) {
                    out.push((id, e.clone()));
                }
            }
            let list: Vec<Value> = out.iter().map(|(id, e)| ent_json(*id, e, world)).collect();
            Ok(json!({"total": total, "entities": list, "layers": layers_json(world)}))
        })(),
        Action::Select { ids, add, remove, toggle, clear, min, max, exact } => {
            let mut chosen: Vec<u64> = ids.unwrap_or_default();
            if let (Some(a), Some(b)) = (min, max) {
                let lo = [a[0].min(b[0]), a[1].min(b[1]), a[2].min(b[2])];
                let hi = [a[0].max(b[0]), a[1].max(b[1]), a[2].max(b[2])];
                let ed = world.resource::<Editor>();
                let view = world.resource::<ViewState>();
                for (id, e) in ed.doc.points() {
                    if view.hidden.contains(&id) {
                        continue;
                    }
                    if let Some(o) = e.vec3("origin") {
                        if (0..3).all(|k| o[k] >= lo[k] && o[k] <= hi[k]) {
                            chosen.push(id);
                        }
                    }
                }
            }
            let ed_ok: Vec<u64> = {
                let ed = world.resource::<Editor>();
                chosen.into_iter().filter(|id| ed.doc.get(*id).is_some() && ed.doc.is_point(*id)).collect()
            };
            if !remove && !toggle {
                crate::modes::follow(world, &ed_ok, &[]);
            }
            let expanded = if exact {
                ed_ok
            } else {
                let mut v = group_note(world, ed_ok, remove);
                let doc = &world.resource::<Editor>().doc;
                for id in v.clone() {
                    if let Some(sid) = crate::modeldoor::solid_of_model(doc, id) {
                        if !v.contains(&sid) {
                            v.push(sid);
                        }
                    }
                }
                v
            };
            let (pts, sols) = tools::split_members(&world.resource::<Editor>().doc, &expanded);
            let has_brushes = world.contains_resource::<crate::brushes::Brushes>();
            if clear {
                world.resource_mut::<Selection>().ids.clear();
            }
            if add {
                world.resource_mut::<Selection>().ids.extend(pts);
                if has_brushes && !sols.is_empty() {
                    crate::brushes::select(world, sols.clone(), true, sols.first().copied(), None);
                }
            } else if remove {
                {
                    let mut sel = world.resource_mut::<Selection>();
                    for id in &pts {
                        sel.ids.remove(id);
                    }
                }
                if has_brushes && !sols.is_empty() {
                    crate::brushes::deselect(world, &sols);
                }
            } else if toggle {
                let all_on = (!pts.is_empty() || !sols.is_empty())
                    && pts.iter().all(|id| world.resource::<Selection>().ids.contains(id))
                    && (!has_brushes || sols.iter().all(|id| world.resource::<crate::brushes::BrushSel>().ids.contains(id)));
                if all_on {
                    {
                        let mut sel = world.resource_mut::<Selection>();
                        for id in &pts {
                            sel.ids.remove(id);
                        }
                    }
                    if has_brushes && !sols.is_empty() {
                        crate::brushes::deselect(world, &sols);
                    }
                } else {
                    world.resource_mut::<Selection>().ids.extend(pts);
                    if has_brushes && !sols.is_empty() {
                        crate::brushes::select(world, sols.clone(), true, sols.first().copied(), None);
                    }
                }
            } else if !clear || !pts.is_empty() || !sols.is_empty() {
                if has_brushes {
                    crate::brushes::select(world, Vec::new(), false, None, None);
                    if !sols.is_empty() {
                        crate::brushes::select(world, sols.clone(), true, sols.first().copied(), None);
                    }
                }
                world.resource_mut::<Selection>().ids = pts.into_iter().collect();
            }
            let sel_out: Vec<u64> = world.resource::<Selection>().ids.iter().copied().collect();
            let brush_out: Vec<u64> = world.get_resource::<crate::brushes::BrushSel>().map(|b| b.ids.iter().copied().collect()).unwrap_or_default();
            Ok(json!({"selection": sel_out, "brushes": brush_out}))
        }
        Action::Raycast { from: Some(f), dir: Some(d), ground: true, .. } => (|| {
            let o = [f[0] as f64, f[1] as f64, f[2] as f64];
            let d = [d[0] as f64, d[1] as f64, d[2] as f64];
            let n = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
            if n == 0.0 {
                return Err("dir is zero".into());
            }
            let d = [d[0] / n, d[1] / n, d[2] / n];
            let Some((_, _, t)) = crate::disp_make::pick(world, o, d) else { return Ok(json!({"hit": false})) };
            Ok(json!({"hit": true, "point": [o[0] + d[0] * t, o[1] + d[1] * t, o[2] + d[2] * t], "distance": t}))
        })(),
        Action::Raycast { from, dir, select, .. } => (|| {
            let (o, d) = match (from, dir) {
                (Some(f), Some(d)) => (Vec3::from_array(to_bevy32(f)), Vec3::from_array(to_bevy32(d)).normalize_or_zero()),
                _ => {
                    let (_, t) = main_cam(world).ok_or("no camera")?;
                    (t.translation, t.forward().as_vec3())
                }
            };
            if d == Vec3::ZERO {
                return Err("dir is zero".into());
            }
            let t0 = Instant::now();
            let hit = editor::cast(world, o, d, &HashSet::new(), true);
            let ms = t0.elapsed().as_secs_f64() * 1000.0;
            let Some(h) = hit else { return Ok(json!({"hit": false, "ms": ms})) };
            if select {
                world.resource_mut::<Selection>().ids = h.id.into_iter().collect();
            }
            let ent = h.id.and_then(|id| world.resource::<Editor>().doc.get(id).cloned().map(|e| ent_json(id, &e, world)));
            Ok(json!({"hit": true, "point": to_source(o + d * h.t), "distance": h.t, "normal": to_source(h.normal), "entity": ent, "ms": ms}))
        })(),
        Action::Move { ids, delta, to } => (|| {
            let ids = target_ids(world, &ids)?;
            let d = match (delta, to) {
                (Some(d), _) => d,
                (None, Some(t)) => {
                    let o = get_ent(world, ids[0]).vec3("origin").unwrap_or([0.0; 3]);
                    [t[0] - o[0], t[1] - o[1], t[2] - o[2]]
                }
                _ => return Err("give delta or to".into()),
            };
            let states = ids
                .iter()
                .map(|id| {
                    let mut e = get_ent(world, *id);
                    let o = e.vec3("origin").unwrap_or([0.0; 3]);
                    e.set("origin", fmt_vec3([o[0] + d[0], o[1] + d[1], o[2] + d[2]]));
                    (*id, Some(e))
                })
                .collect();
            edited(world, "Перемещение", states)
        })(),
        Action::Rotate { ids, delta, to } => (|| {
            let ids = target_ids(world, &ids)?;
            let states = ids
                .iter()
                .map(|id| {
                    let mut e = get_ent(world, *id);
                    let a = e.vec3("angles").unwrap_or([0.0; 3]);
                    let n = match (to, delta) {
                        (Some(t), _) => t,
                        (None, Some(d)) => {
                            let w = |x: f32| {
                                let r = x.rem_euclid(360.0);
                                if r > 180.0 { r - 360.0 } else { r }
                            };
                            [w(a[0] + d[0]), w(a[1] + d[1]).rem_euclid(360.0), w(a[2] + d[2])]
                        }
                        _ => a,
                    };
                    e.set("angles", fmt_vec3(n));
                    (*id, Some(e))
                })
                .collect();
            if to.is_none() && delta.is_none() {
                return Err("give delta or to".into());
            }
            edited(world, "Поворот", states)
        })(),
        Action::Scale { ids, scale } => (|| {
            if !(scale > 0.01 && scale < 100.0) {
                return Err("scale must be between 0.01 and 100".into());
            }
            let ids = target_ids(world, &ids)?;
            let states = ids
                .iter()
                .map(|id| {
                    let mut e = get_ent(world, *id);
                    if (scale - editor::ent_scale(&e)).abs() < 1e-4 {
                        return (*id, Some(e));
                    }
                    let k = editor::scale_key(&e);
                    e.set(k, doc::fmt_num(scale));
                    (*id, Some(e))
                })
                .collect();
            edited(world, "Масштаб", states)
        })(),
        Action::Set { ids, model, skin, class, kv } => (|| {
            let ids = target_ids(world, &ids)?;
            let model = model.map(|m| crate::vfs::normalize(&m));
            // a new model alone is a replacement: props only, class and skin follow the model
            let replace = model.is_some() && class.is_none() && kv.is_none();
            let mut skipped = Vec::new();
            let mut states = Vec::new();
            for id in &ids {
                let mut e = get_ent(world, *id);
                if replace {
                    if scene::prop_model(&e).is_none() {
                        skipped.push(*id);
                        continue;
                    }
                    let m = model.clone().unwrap_or_default();
                    if e.class().eq_ignore_ascii_case("prop_static") {
                        let c = prop_class(world, &m, None)?;
                        if c != "prop_static" {
                            e.set("classname", c);
                            editor::fix_scale_key(&mut e);
                        }
                    } else if crate::modeldoor::controller_of(&world.resource::<Editor>().doc, *id).is_some() {
                        if let Some(info) = editor::model_info(world, &m) {
                            let want = crate::modeldoor::visual_prop_class(&info);
                            if !e.class().eq_ignore_ascii_case(want) {
                                e.set("classname", want.to_string());
                                editor::fix_scale_key(&mut e);
                            }
                        }
                    } else if crate::things::is_still_override(&e) {
                        if let Some(info) = editor::model_info(world, &m) {
                            maybe_promote_still_override(&mut e, &info);
                        }
                    }
                    if skin.is_none() {
                        let have: usize = e.get("skin").and_then(|s| s.trim().parse().ok()).unwrap_or(0);
                        let skins = editor::model_info(world, &m).map(|i| i.skins).unwrap_or(1);
                        if have >= skins {
                            e.set("skin", "0".to_string());
                        }
                    }
                }
                let before = (e.class().to_ascii_lowercase(), e.get("model").map(|m| m.to_ascii_lowercase()));
                if let Some(m) = &model {
                    e.set("model", m.clone());
                }
                if let Some(c) = &class {
                    e.set("classname", c.clone());
                    editor::fix_scale_key(&mut e);
                }
                if let Some(s) = skin {
                    e.set("skin", s.to_string());
                }
                if let Some(kv) = &kv {
                    let mut class_changed = false;
                    for (k, v) in kv {
                        if k.eq_ignore_ascii_case("id") {
                            return Err("id cannot be set".into());
                        }
                        if k.eq_ignore_ascii_case("classname") {
                            class_changed = true;
                        }
                        if v.is_null() {
                            e.remove(k);
                        } else {
                            e.set(k, val_str(v));
                        }
                    }
                    if class_changed {
                        editor::fix_scale_key(&mut e);
                    }
                }
                crate::things::sanitize_still_marker(&mut e);
                // swapped materials name the textures of the old model: another model starts with its own
                if before.1.as_deref().map(crate::vfs::normalize) != e.get("model").map(crate::vfs::normalize) {
                    for k in crate::slots::keys_of(&e) {
                        e.remove(&k);
                    }
                }
                if let Some(m) = scene::prop_model(&e) {
                    if before != (e.class().to_ascii_lowercase(), e.get("model").map(|m| m.to_ascii_lowercase())) {
                        let cls = e.class().to_string();
                        prop_class(world, &m, Some(&cls))?;
                    }
                    if let Some(s) = skin {
                        let skins = editor::model_info(world, &m).map(|i| i.skins).unwrap_or(1);
                        if s >= skins {
                            return Err(format!("{m} has {skins} skin(s); skin {s} does not exist"));
                        }
                    }
                }
                states.push((*id, Some(e)));
            }
            if replace && states.is_empty() {
                return Err(format!("nothing to replace: the selection has no props ({} other things skipped)", skipped.len()));
            }
            let mut r = edited(world, if replace { "Замена модели" } else { "Свойства" }, states)?;
            if replace {
                r["skipped"] = json!(skipped);
                world.resource_mut::<Actions>().replace_done = true;
                if !skipped.is_empty() {
                    world.resource_mut::<Actions>().report = Some(Report { title: "Модель заменена".into(), lines: vec![], warnings: vec![format!("Пропущено не-моделей: {} (свет, звуки и т. п.)", skipped.len())], error: false });
                }
            }
            Ok(r)
        })(),
        Action::Slot { ids, index, material } => (|| {
            let ids = target_ids(world, &ids)?;
            let mat = match &material {
                Some(m) => Some(crate::slots::clean_material(m).ok_or_else(|| format!("«{m}» — не имя материала"))?),
                None => None,
            };
            if let Some(m) = &mat {
                let vfs = world.resource::<crate::assets::Lib>().vfs.clone();
                let Some((shader, _)) = crate::material::shader_params(&vfs, m) else { return Err(format!("материал {m} не найден")) };
                if let Some(why) = crate::slots::refused(m, &shader) {
                    world.resource_mut::<Actions>().report = Some(Report { title: "Материал не подходит для модели".into(), lines: vec![], warnings: vec![format!("{m}: {why}.")], error: true });
                    return Err(format!("{m}: {why}"));
                }
            }
            let mut states = Vec::new();
            for id in &ids {
                let mut e = get_ent(world, *id);
                let Some(model) = scene::prop_model(&e) else { continue };
                let k = crate::slots::key(index);
                // a key written another way for the same texture ("rh_mat03") goes too
                for old in crate::slots::keys_of(&e).into_iter().filter(|o| crate::slots::index_of(o) == Some(index) && !o.eq_ignore_ascii_case(&k)) {
                    e.remove(&old);
                }
                match &mat {
                    Some(m) => {
                        let info = editor::model_info(world, &model).ok_or_else(|| format!("{model} не загрузилась"))?;
                        let Some((name, own)) = info.textures.get(index) else { return Err(format!("у {model} нет материала №{index}")) };
                        // the model's own material picked again is no swap
                        if m == own {
                            e.remove(&k);
                        } else {
                            e.set(&k, crate::slots::value(name, m));
                        }
                    }
                    None => e.remove(&k),
                }
                states.push((*id, Some(e)));
            }
            if states.is_empty() {
                return Err("в выделении нет моделей".into());
            }
            edited(world, if mat.is_some() { "Материал модели" } else { "Свой материал модели" }, states)
        })(),
        Action::Transform { items, notice } => (|| {
            let ids: Vec<u64> = items.iter().map(|i| i.id).collect();
            target_ids(world, &Some(ids))?;
            let states = items
                .iter()
                .map(|it| {
                    let mut e = get_ent(world, it.id);
                    let mut tf = editor::ent_transform(&e);
                    if let Some(o) = it.origin {
                        tf.translation = Vec3::from_array(to_bevy32(o));
                    }
                    if let Some(a) = it.angles {
                        tf.rotation = scene::angles_to_quat(a[0], a[1], a[2]);
                    }
                    if let Some(s) = it.scale {
                        tf.scale = Vec3::splat(s.clamp(0.01, 100.0));
                    }
                    editor::set_transform(&mut e, &tf);
                    // given angles are kept as written, not as a round trip through a quaternion
                    if let Some(a) = it.angles {
                        let old = e.vec3("angles").unwrap_or([0.0; 3]);
                        if old.iter().zip(a.iter()).any(|(x, y)| (x - y).abs() > 0.005) {
                            e.set("angles", fmt_vec3(a));
                        }
                    }
                    (it.id, Some(e))
                })
                .collect();
            let turned = items.iter().any(|i| i.angles.is_some());
            let moved = items.iter().any(|i| i.origin.is_some());
            let label = match (moved, turned) {
                (false, true) => "Поворот",
                (true, true) => "Перемещение и поворот",
                _ => "Перемещение",
            };
            let mut r = edited(world, label, states)?;
            if let Some(n) = notice {
                r["notice"] = json!(n);
            }
            Ok(r)
        })(),
        Action::Ground { ids } => (|| {
            let ids = target_ids(world, &ids)?;
            let skip: HashSet<u64> = ids.iter().copied().collect();
            let mut states = Vec::new();
            let mut missed = Vec::new();
            for id in &ids {
                match editor::ground_origin(world, *id, &skip) {
                    Some(o) => {
                        let mut e = get_ent(world, *id);
                        let mut tf = editor::ent_transform(&e);
                        tf.translation = o;
                        editor::set_transform(&mut e, &tf);
                        states.push((*id, Some(e)));
                    }
                    None => missed.push(*id),
                }
            }
            let mut r = edited(world, "На землю", states)?;
            if !missed.is_empty() {
                r["no_ground_below"] = json!(missed);
            }
            Ok(r)
        })(),
        Action::Duplicate { ids: None, offset: None } if crate::repeat::shown(world).again => crate::repeat::again_once(world).unwrap_or_else(|| Err("Нечего повторить".into())),
        Action::Duplicate { ids, offset } => (|| {
            let ids = target_ids(world, &ids)?;
            let off = match offset {
                Some(o) => o,
                None => {
                    let (mut lo, mut hi) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
                    for id in &ids {
                        if let Some(p) = world.resource::<Ents>().pick.get(id) {
                            lo = lo.min(p.lo);
                            hi = hi.max(p.hi);
                        }
                    }
                    if lo.x > hi.x {
                        // a fine nudging grid would leave the copy almost on top of the original
                        let g = world.resource::<ViewState>().grid.max(editor::COPY_GAP);
                        [g, g, 0.0]
                    } else {
                        beside_offset(world, lo, hi)
                    }
                }
            };
            // a rope is copied whole: any node of it picked, or both its ends on things copied
            let ids = crate::rope::copy_set(&world.resource::<Editor>().doc, &ids);
            let src: Vec<(u64, crate::doc::Ent)> = ids.iter().map(|id| (*id, get_ent(world, *id))).collect();
            let mut names = crate::mech::Names::of(&world.resource::<Editor>().doc);
            let states = crate::rope::copy_batch(world, &mut names, &src, |_, e| {
                let o = e.vec3("origin").unwrap_or([0.0; 3]);
                e.set("origin", fmt_vec3([o[0] + off[0], o[1] + off[1], o[2] + off[2]]));
            });
            let new_ids: Vec<u64> = states.iter().map(|s| s.0).collect();
            {
                let doc = &world.resource::<Editor>().doc;
                crate::objhist::copied(ids.iter().zip(&new_ids).map(|(o, n)| (crate::objhist::Key::E(*n), crate::objhist::thing_name(doc, crate::objhist::Key::E(*o)))).collect::<Vec<_>>());
            }
            let counted = {
                let ix = crate::mech::index(&world.resource::<Editor>().doc, 0);
                ids.iter().any(|id| !crate::mechcount::counts_for(&ix, *id).is_empty())
            };
            let mut r = edited(world, "Копия", states)?;
            let pair_solids: Vec<u64> = {
                let doc = &world.resource::<Editor>().doc;
                new_ids.iter().filter_map(|id| crate::modeldoor::solid_of_model(doc, *id)).collect()
            };
            if !pair_solids.is_empty() {
                if world.contains_resource::<crate::brushes::Brushes>() {
                    crate::brushes::select(world, pair_solids, false, None, None);
                } else if let Some(mut bs) = world.get_resource_mut::<crate::brushes::BrushSel>() {
                    bs.ids = pair_solids.into_iter().collect();
                    bs.seed = None;
                    bs.reach = None;
                }
            }
            world.resource_mut::<Selection>().ids = new_ids.iter().copied().collect();
            crate::repeat::copied_things(ids.clone(), new_ids);
            if counted && r.is_object() {
                r["notice"] = json!(crate::mechcount::COPY_NOTE);
            }
            Ok(r)
        })(),
        Action::Row { ids, step, count } => crate::kit::row(world, &ids, step, count),
        Action::Repeat { info: true, .. } => Ok(crate::repeat::status(world)),
        Action::Repeat { count, ring, pick, centre, .. } => crate::repeat::op(world, count, ring, pick, centre),
        Action::CopyTo { items } => crate::kit::copy_to(world, &items),
        Action::Delete { ids } => (|| {
            let ids = target_ids(world, &ids)?;
            let states = ids.iter().map(|id| (*id, None)).collect();
            let r = edited(world, "Удаление", states)?;
            crate::mechcount::tidy(world)?;
            Ok(r)
        })(),
        Action::Place { model, class, pos, angles, skin, ground, color, brightness, kv, cut } => (|| {
            let at_bevy = match pos {
                Some(p) => Vec3::from_array(to_bevy32(p)),
                None => view_ground(world).ok_or("the view centre does not point at the ground")?,
            };
            let ang = angles.unwrap_or([0.0; 3]);
            let mut e = match &model {
                Some(m) => {
                    let m = crate::vfs::normalize(m);
                    let cls = prop_class(world, &m, class.as_deref())?;
                    let info = editor::model_info(world, &m).unwrap();
                    if let Some(s) = skin {
                        if s >= info.skins {
                            return Err(format!("{m} has {} skin(s)", info.skins));
                        }
                    }
                    editor::new_prop(&cls, &m, to_source(at_bevy), ang, skin.unwrap_or(0))
                }
                None => {
                    let cls = class.clone().unwrap_or_else(|| "light".into());
                    if cls == "light" {
                        editor::new_light(to_source(at_bevy), color.unwrap_or([255, 200, 140]), brightness.unwrap_or(200.0))
                    } else {
                        let mut kv = vec![("classname".into(), cls)];
                        if let Some(a) = angles {
                            kv.push(("angles".into(), fmt_vec3(a)));
                        }
                        kv.push(("origin".into(), fmt_vec3(to_source(at_bevy))));
                        Ent { kv, subs: String::new() }
                    }
                }
            };
            if let Some(kv) = &kv {
                for (k, v) in kv {
                    if !k.eq_ignore_ascii_case("id") {
                        e.set(k, val_str(v));
                    }
                }
            }
            let id = world.resource_mut::<Editor>().doc.alloc_id();
            // pushed into a wall: the model and its opening are one step
            let mut refused = None;
            let opened = if cut == Some(true) && !ground && model.is_some() {
                match crate::modelcut::cut_with(world, id, &e) {
                    Ok(v) => v,
                    Err(why) => {
                        refused = Some(why);
                        None
                    }
                }
            } else {
                None
            };
            if opened.is_none() {
                edited(world, "Новая вещь", vec![(id, Some(e.clone()))])?;
            }
            if let Some(why) = &refused {
                crate::ui::toast(world, &format!("Проём не прорезан: {why}"));
            }
            // only a prop is set down; the step is part of the same undo
            if ground && model.is_some() {
                let skip: HashSet<u64> = [id].into_iter().collect();
                if let Some(o) = editor::ground_origin(world, id, &skip) {
                    let mut tf = editor::ent_transform(&e);
                    tf.translation = o;
                    let mut e2 = get_ent(world, id);
                    editor::set_transform(&mut e2, &tf);
                    world.resource_mut::<Editor>().doc.put(id, Some(e2.clone()))?;
                    editor::sync(world, id);
                    if let Some(g) = world.resource_mut::<History>().undo.last_mut() {
                        if let Some(c) = g.changes.iter_mut().find(|c| c.id == id) {
                            c.after = Some(e2);
                        }
                    }
                }
            }
            if let Some(m) = &model {
                if let Some(mut c) = world.get_resource_mut::<Catalog>() {
                    c.touch_recent(&crate::vfs::normalize(m));
                }
            }
            world.resource_mut::<Selection>().ids = [id].into_iter().collect();
            let e = get_ent(world, id);
            Ok(json!({"id": id, "entity": ent_json(id, &e, world), "opening": opened, "refused": refused}))
        })(),
        Action::Hide { ids } => (|| {
            let ids = target_ids(world, &ids)?;
            for id in &ids {
                world.resource_mut::<ViewState>().hidden.insert(*id);
                if let Some(r) = world.resource::<Ents>().roots.get(id).copied() {
                    world.entity_mut(r).insert(Visibility::Hidden);
                }
                world.resource_mut::<Selection>().ids.remove(id);
            }
            Ok(json!({"hidden": world.resource::<ViewState>().hidden.len()}))
        })(),
        Action::Show { ids } => {
            let all = ids.is_none();
            let list: Vec<u64> = match ids {
                Some(v) => v,
                None => world.resource::<ViewState>().hidden.iter().copied().collect(),
            };
            for id in &list {
                world.resource_mut::<ViewState>().hidden.remove(id);
                if let Some(r) = world.resource::<Ents>().roots.get(id).copied() {
                    world.entity_mut(r).insert(Visibility::Inherited);
                }
            }
            if all {
                crate::visgroups::all_on(world);
            }
            let brushes = if all && world.contains_resource::<crate::brushes::Brushes>() {
                crate::brushes::op(world, crate::brushes::BrushReq { op: "show_all".into(), ..Default::default() }).ok().and_then(|v| v["shown"].as_u64()).unwrap_or(0)
            } else {
                0
            };
            Ok(json!({"shown": list.len(), "brushes_shown": brushes, "hidden": world.resource::<ViewState>().hidden.len()}))
        }
        Action::Undo | Action::Redo => {
            let redo = matches!(p.action, Action::Redo);
            match editor::undo(world, redo) {
                Some(label) => Ok(json!({"done": label, "undo": world.resource::<History>().undo.len(), "redo": world.resource::<History>().redo.len()})),
                None => Err(world.resource_mut::<History>().failed.take().unwrap_or_else(|| if redo { "nothing to redo" } else { "nothing to undo" }.into())),
            }
        }
        // brush ids are framed as well as things
        Action::Focus { ids } => (|| {
            let ids = match ids {
                Some(v) if !v.is_empty() && v.iter().all(|id| world.resource::<Editor>().doc.solid(*id).is_some() || world.resource::<Editor>().doc.get(*id).is_some()) => v,
                Some(v) => target_ids(world, &Some(v))?,
                None => {
                    let mut all: Vec<u64> = world.resource::<Selection>().ids.iter().copied().collect();
                    if let Some(b) = world.get_resource::<crate::brushes::BrushSel>() {
                        all.extend(b.ids.iter().copied());
                    }
                    if all.is_empty() {
                        return Err("nothing selected".into());
                    }
                    all
                }
            };
            focus_ids(world, &ids)
        })(),
        Action::Teleport { name } => {
            let list = places(world);
            match name {
                None => Ok(json!(list.iter().map(|(n, p, a)| json!({"name": n, "pos": p, "ang": a})).collect::<Vec<_>>())),
                Some(n) => match list.iter().find(|(pn, _, _)| pn.eq_ignore_ascii_case(&n)) {
                    None => Err(format!("no place {n}; places: {}", list.iter().map(|x| x.0.as_str()).collect::<Vec<_>>().join(", "))),
                    Some((_, pos, ang)) => {
                        let (cam, tf) = main_cam(world).ok_or("no camera").unwrap();
                        let mut tf2 = tf;
                        world.resource_scope(|_, mut ctl: Mut<CamCtl>| place_camera(&mut tf2, &mut ctl, Vec3::from_array(to_bevy32(*pos)), ang[0], ang[1]));
                        world.entity_mut(cam).insert(tf2);
                        Ok(camera_json(&tf2, world.resource::<CamCtl>()))
                    }
                },
            }
        }
        Action::Layers { show, hide, only, only_mine } => (|| {
            let show = layer_list(&show)?;
            let hide = layer_list(&hide)?;
            let only = layer_list(&only)?;
            let mut v = world.resource_mut::<ViewState>();
            if let Some(o) = only {
                v.layers_off = Layer::ALL.into_iter().filter(|l| !o.contains(l)).collect();
            }
            for l in show.unwrap_or_default() {
                v.layers_off.remove(&l);
            }
            for l in hide.unwrap_or_default() {
                v.layers_off.insert(l);
            }
            if let Some(m) = only_mine {
                v.only_mine = m;
            }
            Ok(layers_json(world))
        })(),
        Action::Scatter { models, center, centers: list, radius, density, random_yaw, scale, tilt, min_dist, min_dist_props, max_slope, seed, stroke } => (|| {
            let cs = centers(world, center, list)?;
            tools::scatter(
                world,
                tools::ScatterArgs {
                    models,
                    centers: cs,
                    radius,
                    density,
                    random_yaw,
                    scale: scale.unwrap_or([1.0, 1.0]),
                    tilt,
                    min_dist: min_dist.unwrap_or(0.0).max(0.0),
                    min_dist_props: min_dist_props.unwrap_or(0.0).max(0.0),
                    max_slope: max_slope.unwrap_or(50.0),
                    seed,
                    stroke,
                },
            )
        })(),
        Action::Erase { center, centers: list, radius, layers, stroke } => (|| {
            let cs = centers(world, center, list)?;
            let ls = layer_list(&layers)?.unwrap_or_else(|| Layer::ALL.into_iter().filter(|l| l.is_entity_layer() && *l != Layer::Lights && *l != Layer::Other).collect());
            tools::erase(world, &cs, radius, &ls, stroke)
        })(),
        Action::Foliage { op, center, models, radius, density, spacing, scale, lean, erase_any, seed, stroke } => match op.as_str() {
            "paint" => crate::foliage::paint(
                world,
                crate::foliage::Paint {
                    center,
                    models,
                    radius,
                    density: density.unwrap_or(0.1),
                    spacing: spacing.unwrap_or(120.0).max(0.0),
                    scale: scale.unwrap_or([0.85, 1.2]),
                    lean,
                    seed,
                    stroke,
                },
            ),
            "erase" => crate::foliage::erase(world, center, radius, &models, erase_any, stroke),
            o => Err(format!("op must be paint or erase, not {o}")),
        },
        Action::Populate { op, area, rect, poly, recipe, rows, density, seed } => match op.as_str() {
            "plan" => (|| {
                let key = recipe.clone().unwrap_or_else(|| if rows.is_some() { "own".into() } else { "forest_edge".into() });
                let rows = match rows {
                    Some(r) => r,
                    None => crate::populate::recipe(&key).ok_or_else(|| format!("no recipe {key}"))?.rows,
                };
                let spec = crate::populate::Spec { area: area.unwrap_or_default(), rect, poly, recipe: key, rows, density: density.unwrap_or(1.0), seed: seed.unwrap_or_else(tools::seed_now) };
                crate::populate::start(world, spec)
            })(),
            "apply" => crate::populate::apply(world),
            "items" => Ok(crate::populate::summary(world, true)),
            "cancel" => {
                crate::populate::cancel(world);
                Ok(json!({"cancelled": true}))
            }
            o => Err(format!("op must be plan, apply, items or cancel, not {o}")),
        },
        Action::Randomize { ids, yaw, tilt, scale, seed } => (|| {
            let ids = target_ids(world, &ids)?;
            tools::randomize(world, &ids, yaw.unwrap_or(180.0).clamp(0.0, 180.0), tilt.unwrap_or(0.0).clamp(0.0, 45.0), scale, seed)
        })(),
        Action::Arrange { op } => crate::arrange::run(world, &op),
        Action::Align { ids } => (|| {
            let ids = target_ids(world, &ids)?;
            tools::align_to_ground(world, &ids)
        })(),
        Action::SelectLike { same_model, radius, center, layers, add } => (|| {
            if !same_model && radius.is_none() && layers.is_none() {
                return Err("give same_model, radius or layers".into());
            }
            let ls = layer_list(&layers)?;
            let mut found = tools::select_like(world, same_model, radius, center, ls)?;
            // run inside a mode it stays with the mode's kind; when that leaves nothing, it is a way to
            // the things it found, and the mode follows them
            let fits: Vec<u64> = found.iter().copied().filter(|id| crate::modes::ent_ok(world, *id)).collect();
            if fits.is_empty() {
                crate::modes::follow(world, &found, &[]);
            } else {
                found = fits;
            }
            let mut sel = world.resource_mut::<Selection>();
            if !add {
                sel.ids.clear();
            }
            sel.ids.extend(found.iter().copied());
            Ok(json!({"selected": sel.ids.len(), "found": found.len()}))
        })(),
        Action::Group { ids, ungroup } => (|| {
            let list: Vec<u64> = match ids {
                Some(v) => {
                    let doc = &world.resource::<Editor>().doc;
                    for id in &v {
                        if !doc.is_point(*id) && doc.solid(*id).is_none() {
                            return Err(format!("no entity or brush {id}"));
                        }
                    }
                    v
                }
                None => {
                    let mut all: Vec<u64> = world.resource::<Selection>().ids.iter().copied().collect();
                    if let Some(b) = world.get_resource::<crate::brushes::BrushSel>() {
                        all.extend(b.ids.iter().copied());
                    }
                    all
                }
            };
            if list.is_empty() {
                return Err("nothing selected".into());
            }
            tools::group(world, &list, ungroup)
        })(),
        Action::Copy { ids, brushes } => crate::mapclip::copy(world, ids, brushes).map(|r| r.0),
        Action::Cut => match crate::mapclip::cut(world) {
            Ok((_, delete)) => return execute(world, Pending { action: delete, reply: p.reply, from_view: p.from_view }),
            Err(e) => Err(e),
        },
        Action::Paste { pos } => (|| {
            let at = at_or_view(world, pos)?;
            crate::mapclip::paste(world, at)
        })(),
        Action::Measure { a, b, ids } => (|| match (a, b, ids) {
            (Some(a), Some(b), _) => Ok(tools::measure(a, b)),
            (_, _, Some(ids)) if ids.len() == 2 => {
                let ids = target_ids(world, &Some(ids))?;
                let o = |id| get_ent(world, id).vec3("origin").unwrap_or([0.0; 3]);
                Ok(tools::measure(o(ids[0]), o(ids[1])))
            }
            _ => Err("give a and b, or two ids".into()),
        })(),
        Action::Figure { pos, clear } => (|| {
            if clear {
                world.resource_mut::<tools::Figures>().0.clear();
                return Ok(json!({"figures": 0}));
            }
            let at = at_or_view(world, pos)?;
            world.resource_mut::<tools::Figures>().0.push(Vec3::from_array(to_bevy32(at)));
            Ok(json!({"figures": world.resource::<tools::Figures>().0.len(), "at": at}))
        })(),
        Action::Minimap { show, refresh, path } => {
            if let Some(s) = show {
                world.resource_mut::<crate::minimap::Minimap>().show = s;
            }
            let rev = world.resource::<Editor>().revision;
            let stale = world.resource::<crate::minimap::Minimap>().stale(rev);
            if refresh || (path.is_some() && stale) {
                if let Err(e) = crate::minimap::request(world) {
                    p.answer(Err(e));
                    return None;
                }
            }
            if let Some(pp) = &path {
                if let Err(e) = check_png_path(pp) {
                    p.answer(Err(e));
                    return None;
                }
            }
            if world.resource::<crate::minimap::Minimap>().busy || path.is_some() {
                return Some(Job::Minimap { pending: p, path, until: Instant::now() + Duration::from_secs(60) });
            }
            Ok(world.resource::<crate::minimap::Minimap>().json())
        }
        Action::Goto { x, y, height } => (|| {
            let (cam, tf) = main_cam(world).ok_or("no camera")?;
            let bvh = world.resource::<Editor>().world_bvh.clone();
            let b = Vec3::from_array(to_bevy32([x, y, 0.0]));
            let top = 60000.0;
            let ground = bvh.ray(Vec3::new(b.x, top, b.z), Vec3::NEG_Y, top * 2.0).map(|h| top - h.t);
            let gy = ground.ok_or("no ground at that point")?;
            let eye = Vec3::new(b.x, gy + height.unwrap_or(220.0), b.z);
            let mut tf2 = tf;
            world.resource_scope(|_, mut ctl: Mut<CamCtl>| {
                let (pitch, yaw) = source_angles(&tf, &ctl);
                place_camera(&mut tf2, &mut ctl, eye, pitch.max(15.0), yaw)
            });
            world.entity_mut(cam).insert(tf2);
            Ok(camera_json(&tf2, world.resource::<CamCtl>()))
        })(),
        Action::Env { night, sky } => crate::env::set_choice(world, night, sky),
        Action::Restore { apply } => (|| {
            let r = world.remove_resource::<crate::Restore>().ok_or("no copy of unsaved work is waiting for an answer")?;
            let doc_path = world.resource::<Editor>().doc.path.clone();
            let out = match (r.same, apply) {
                (true, true) => {
                    let n = crate::lay_back(world, "Восстановление несохранённого", crate::Changes { states: r.states, solids: r.solids, heads: r.heads, world: r.world, cordons: None })?;
                    crate::crashcopy::adopt(&r.file, &doc_path);
                    crate::wlog!("несохранённая работа восстановлена: {} изменений", n);
                    json!({"restored": n})
                }
                (true, false) => {
                    let to = crate::crashcopy::set_aside(&r.file);
                    crate::wlog!("копия несохранённой работы отложена: {}", to.display());
                    json!({"discarded": to.display().to_string()})
                }
                // made against another state of the map: never laid over it, only opened as a map of its own
                (false, true) => {
                    let text = crate::crashcopy::separate_text(&r.file, world.resource::<Editor>().doc.source())?;
                    let to = crate::crashcopy::separate_name(&doc_path);
                    std::fs::write(&to, text).map_err(|e| format!("{}: {e}", to.display()))?;
                    crate::crashcopy::remove(&r.file);
                    crate::wlog!("копия несохранённой работы открыта как отдельная карта: {}", to.display());
                    world.resource_mut::<Actions>().push(Action::Open { path: Some(to.clone()), fresh: false, force: true });
                    return Ok(json!({"opened": to.display().to_string()}));
                }
                (false, false) => {
                    crate::crashcopy::remove(&r.file);
                    crate::wlog!("копия несохранённой работы удалена: {}", r.file.display());
                    json!({"deleted": r.file.display().to_string()})
                }
            };
            // another editor may have left a copy too
            crate::check_autosave(world);
            Ok(out)
        })(),
        Action::CrashTest { confirm } => {
            match confirm.as_str() {
                "crash" => {
                    world.resource_mut::<Actions>().crash_test = true;
                    Ok(json!({"crashing": true}))
                }
                "hang" => {
                    world.resource_mut::<Actions>().hang_test = true;
                    Ok(json!({"hanging": true}))
                }
                // what bevy does when the driver takes the device away: the render error handler, no panic
                "gpu" => {
                    use bevy::render::error_handler::{ErrorType, RenderError, RenderErrorHandler};
                    let f = world.resource::<RenderErrorHandler>().0;
                    let err = RenderError { ty: ErrorType::DeviceLost, description: "crash_test".into(), source: None };
                    f(&err, world, &mut World::new());
                    Ok(json!({"device": "lost"}))
                }
                _ => Err("confirm must be \"crash\", \"hang\" or \"gpu\"".into()),
            }
        }
        Action::View { foliage, foliage_distance, snap, grid, angle_snap } => {
            let mut v = world.resource_mut::<ViewState>();
            if let Some(f) = foliage {
                for l in [Layer::Trees, Layer::Plants] {
                    if f {
                        v.layers_off.remove(&l);
                    } else {
                        v.layers_off.insert(l);
                    }
                }
            }
            if let Some(d) = foliage_distance {
                v.foliage_distance = d.max(0.0);
            }
            if let Some(s) = snap {
                v.snap = s;
            }
            if let Some(g) = grid {
                v.grid = g.clamp(0.25, 1024.0);
            }
            if let Some(a) = angle_snap {
                v.angle_snap = a.clamp(0.0, 90.0);
            }
            let fol = !v.layers_off.contains(&Layer::Trees) || !v.layers_off.contains(&Layer::Plants);
            Ok(json!({"foliage": fol, "foliage_distance": v.foliage_distance, "snap": v.snap, "grid": v.grid, "angle_snap": v.angle_snap}))
        }
        Action::Catalog { .. } | Action::Favorite { .. } if !world.contains_resource::<Catalog>() => Err("the catalogue is not loaded yet: it comes with the first map".into()),
        Action::Catalog { query, cat, pack, show_hidden, limit, offset } => {
            let c = world.resource::<Catalog>();
            if !c.ready() {
                Err(match &c.state {
                    crate::catalog::LoadState::Failed(e) => format!("catalogue failed: {e}"),
                    _ => "catalogue is still loading".into(),
                })
            } else {
                let t0 = std::time::Instant::now();
                let found = c.search(query.as_deref().unwrap_or(""), cat.as_deref().unwrap_or(""), pack.as_deref().unwrap_or(""), show_hidden);
                let ms = t0.elapsed().as_secs_f64() * 1000.0;
                let total = found.len();
                let items: Vec<Value> = found
                    .into_iter()
                    .skip(offset.unwrap_or(0))
                    .take(limit.unwrap_or(50))
                    .map(|i| {
                        json!({"model": i.path, "title": c.display(&i.path), "pack": i.pack_title, "cat": i.cat, "cat_label": i.cat_label, "static": i.static_prop,
                               "class": if i.static_prop {"prop_static"} else {"prop_dynamic"}, "hidden_by_default": i.banned || i.cat == "sky",
                               "on_map": i.on_map, "favorite": c.favorites.contains(&i.path), "why": c.why(&i.path, query.as_deref().unwrap_or(""))})
                    })
                    .collect();
                let cats: Vec<Value> = c.cats.iter().chain(c.bans.iter()).map(|x| json!({"code": x.code, "label": x.label})).collect();
                Ok(json!({"total": total, "items": items, "cats": cats, "ms": (ms * 100.0).round() / 100.0}))
            }
        }
        Action::Favorite { model, on } => {
            let m = crate::vfs::normalize(&model);
            let mut c = world.resource_mut::<Catalog>();
            c.set_favorite(&m, on);
            Ok(json!({"favorites": c.favorites.len()}))
        }
        Action::Thumbs { models } => {
            let models: Vec<String> = models.iter().map(|m| crate::vfs::normalize(m)).collect();
            let mut c = world.resource_mut::<Catalog>();
            for m in &models {
                c.thumb(m);
            }
            return Some(Job::Thumbs { pending: p, models, until: Instant::now() + Duration::from_secs(300) });
        }
        Action::Tool { name, model, kind, sound } => {
            let t = match name.as_str() {
                "select" => Some(ToolReq::Select),
                "move" => Some(ToolReq::Move),
                "rotate" => Some(ToolReq::Rotate),
                "place" => model.map(|m| ToolReq::Place(crate::vfs::normalize(&m))),
                "light" => Some(ToolReq::PlaceLight),
                "thing" => Some(ToolReq::Thing(kind, sound)),
                "scatter" => Some(ToolReq::Scatter),
                "erase" => Some(ToolReq::Erase),
                "measure" => Some(ToolReq::Measure),
                "figure" => Some(ToolReq::Figure),
                "faces" => Some(ToolReq::Faces),
                "terrain" => Some(ToolReq::Terrain),
                "build" | "wall" => Some(ToolReq::Build),
                "foliage" => Some(ToolReq::Foliage),
                "block" => Some(ToolReq::Block),
                "vertex" => Some(ToolReq::Vertex),
                "slope" => Some(ToolReq::Slope),
                "clip" => Some(ToolReq::Clip),
                "bevel" | "corner" => Some(ToolReq::Bevel),
                "hole" => Some(ToolReq::Hole),
                "cutout" | "opening" => Some(ToolReq::Cutout),
                "shapecut" | "shape" => Some(ToolReq::ShapeCut),
                "ladder" => Some(ToolReq::Ladder),
                "decal" => Some(ToolReq::Decal),
                _ => None,
            };
            match t {
                Some(t) => {
                    world.resource_mut::<Actions>().tool_req = Some(t);
                    Ok(json!({"tool": name}))
                }
                None => Err("tools: select, move, rotate, place (with model), light, scatter, erase, measure, figure".into()),
            }
        }
        Action::Settings { set } => {
            let cur = world.resource::<crate::settings::Settings>().clone();
            match set {
                Some(patch) => match cur.merged(&patch) {
                    Ok(n) => {
                        let v = n.json();
                        match n.save() {
                            Ok(()) => {
                                crate::settings::set_material_relief(n.material_relief);
                                *world.resource_mut::<crate::settings::Settings>() = n;
                                Ok(json!({"settings": v, "file": crate::settings::file()}))
                            }
                            Err(e) => Err(format!("настройки не записаны: {e}")),
                        }
                    }
                    Err(e) => Err(e),
                },
                None => Ok(json!({"settings": cur.json(), "file": crate::settings::file()})),
            }
        }
        Action::Tags { model, tag, on, reset, name, stats, sample, seed } => tags_cmd(world, model, tag, on, reset, name, stats, sample, seed),
        Action::Sound { entity, play, looped, volume, stop } => {
            if stop {
                crate::sound::stop(world);
                Ok(json!({"stopped": true}))
            } else if let Some(path) = play {
                crate::sound::play(world, &crate::sound::wave_path(&path), looped, volume.unwrap_or(0.8))
            } else if let Some(id) = entity {
                sound_files(world, id)
            } else {
                let s = world.resource::<crate::sound::Sounds>();
                Ok(json!({"playing": s.playing.as_ref().map(|p| p.0.clone()), "error": s.last_error}))
            }
        }
        Action::Run { name } => match name {
            None => Ok(crate::cmds::table(world.resource::<crate::settings::Settings>())),
            Some(n) => match crate::cmds::by_id(&n) {
                None => Err(format!("no command {n}; `run` without name lists them")),
                Some(d) => {
                    let (ready, sel, props) = crate::cmds::counts_for(world, d.cmd);
                    if !crate::cmds::enabled(d.cmd, ready, sel, props) {
                        Err(format!("{n} needs {}", crate::cmds::need_text(d.need)))
                    } else if crate::ui::ui_command(world, d.cmd) {
                        Ok(json!({"done": n, "ui": true}))
                    } else {
                        match crate::cmds::to_action(world, d.cmd) {
                            Some(a) => return execute(world, Pending { action: a, reply: p.reply, from_view: p.from_view }),
                            None => Ok(json!({"done": n})),
                        }
                    }
                }
            },
        },
        Action::Where { ids, model, class, step, select_all, clear, exact, tag, site, layer, expr } => {
            crate::work::where_find(world, crate::work::WhereQuery { ids, model, class, exact, tag, site, layer, expr }, step, select_all, clear)
        }
        Action::Stats { top } => Ok(crate::work::stats_json(world, top.unwrap_or(50))),
        Action::Limits { id, open, refresh } => crate::limits::action(world, open, refresh, id),
        Action::Problems { fix, kind } => (|| {
            let kind = match kind {
                Some(k) => Some(crate::work::Trouble::ALL.into_iter().find(|t| t.code() == k).ok_or_else(|| format!("no kind {k}"))?),
                None => None,
            };
            match fix {
                Some(ids) => {
                    crate::work::scan(world)?;
                    crate::work::fix(world, &ids, kind)
                }
                None => crate::work::scan(world),
            }
        })(),
        Action::History { goto } => match goto {
            Some(n) => crate::work::history_goto(world, n),
            None => Ok(crate::work::history_json(world)),
        },
        Action::Variant { save, restore, delete, force } => match (save, restore, delete) {
            (Some(n), _, _) => crate::work::variant_save(world, &n),
            (_, Some(n), _) => crate::work::variant_restore(world, &n, force),
            (_, _, Some(n)) => crate::work::variant_delete(world, &n),
            _ => Ok(crate::work::variants_json(world)),
        },
        Action::Bookmark { save, go, delete } => {
            let changed = save.is_some() || delete.is_some();
            let r = crate::work::bookmark(world, save, go, delete);
            if changed {
                if let Some(mut u) = world.get_resource_mut::<crate::ui::UiState>() {
                    u.refresh_lists();
                }
            }
            r
        }
        Action::Kit { name, add, remove, delete } => (|| {
            let mut c = world.get_resource_mut::<Catalog>().ok_or("the catalogue is not loaded")?;
            let Some(n) = name else {
                return Ok(json!(c.kits));
            };
            if delete {
                return if c.kit_delete(&n) { Ok(json!({"deleted": n})) } else { Err(format!("no set {n}")) };
            }
            let norm = |v: Option<Vec<String>>| v.unwrap_or_default().iter().map(|m| crate::vfs::normalize(m)).collect::<Vec<_>>();
            c.kit_edit(&n, &norm(add), &norm(remove));
            Ok(json!({"name": n, "models": c.kits.get(&n)}))
        })(),
        Action::Natural { ids, seed } => (|| {
            let ids = target_ids(world, &ids)?;
            crate::work::natural(world, &ids, seed)
        })(),
        Action::Isolate => crate::work::isolate(world),
        Action::Stamp { pos, vary, seed } => {
            let v = {
                let s = world.resource::<crate::settings::Settings>();
                vary.then_some((s.vary_yaw, s.vary_scale))
            };
            crate::work::stamp(world, pos, v, seed)
        }
        Action::Ui(req) => {
            if let Some(on) = req.lines.filter(|_| UiReq { lines: None, ..req.clone() } == UiReq::default()) {
                crate::ui::textaudit::want_lines(on);
                Ok(json!({"lines": on}))
            } else if let Some(t) = req.toast.as_deref().filter(|_| UiReq { toast: None, ..req.clone() } == UiReq::default()) {
                crate::ui::toast(world, t);
                Ok(json!({"toast": t}))
            } else if req == UiReq::default() {
                let mut r = world.resource::<Actions>().ui_report.clone();
                // chips read as «[ЛКМ]», and where they were painted; a text kept with its tokens (a status
                // message is filled only when drawn) says its words too, but what was painted is left as it is:
                // a token on screen is a bug a check must see
                let painted = r.get_mut("texts").and_then(|t| t.get_mut("lines")).map(std::mem::take);
                crate::mouse::mark_json(&mut r);
                if let Some(mut p) = painted {
                    crate::mouse::mark_painted(&mut p);
                    r["texts"]["lines"] = p;
                }
                r["mouse"] = crate::mouse::report();
                Ok(r)
            } else {
                world.resource_mut::<Actions>().ui_req.push(req);
                Ok(json!({"queued": true}))
            }
        }
        Action::Quit => {
            crate::wlog!("выход по команде");
            world.resource_mut::<Actions>().quit_at = Some(Instant::now());
            Ok(json!({"quitting": true}))
        }
    };
    crate::hidden::after(world, hiding, &r);
    finish(world, p, r);
    None
}

/// The files an entity plays and whether each can be played here.
pub fn sound_files(world: &mut World, id: u64) -> ActionResult {
    let e = world.resource::<Editor>().doc.get(id).cloned().ok_or_else(|| format!("no entity {id}"))?;
    let vfs = world.get_resource::<crate::assets::Lib>().ok_or("content is still loading")?.vfs.clone();
    let class = e.class().to_ascii_lowercase();
    let (what, waves) = {
        let mut s = world.resource_mut::<crate::sound::Sounds>();
        if class.starts_with("env_soundscape") {
            let name = e.get("soundscape").unwrap_or("").to_string();
            let w = s.soundscape(&vfs, &name);
            (name, w)
        } else {
            let m = e.get("message").unwrap_or("").to_string();
            let w = s.message(&vfs, &m);
            (m, Some(w))
        }
    };
    let Some(waves) = waves else { return Ok(json!({"name": what, "found": false, "files": []})) };
    let files: Vec<Value> = waves
        .iter()
        .map(|w| {
            let ok = crate::sound::playable(&vfs, &w.path);
            json!({"path": w.path, "how": w.how, "volume": w.volume, "playable": ok.is_ok(), "error": ok.err(), "from": vfs.origin(&w.path)})
        })
        .collect();
    Ok(json!({"name": what, "found": true, "files": files}))
}

#[allow(clippy::too_many_arguments)]
fn tags_cmd(world: &mut World, model: Option<String>, tag: Option<String>, on: bool, reset: bool, name: Option<String>, stats: bool, sample: Option<usize>, seed: Option<u64>) -> ActionResult {
    let mut c = world.resource_mut::<Catalog>();
    if !c.ready() {
        return Err("catalogue is still loading".into());
    }
    if !matches!(c.tag_state, crate::catalog::TagState::Done(..)) {
        return Err("tags are still being computed".into());
    }
    let one = |c: &Catalog, m: &str| {
        let a = c.tags.get(m);
        json!({"model": m, "name": c.display(m), "own_name": c.own_name(m), "noun": a.map(|a| a.noun.clone()), "surfaceprop": a.map(|a| a.surfaceprop.clone()),
               "skins": a.map(|a| a.skins), "tags": c.tags_of(m), "labels": c.tags_of(m).iter().map(|t| crate::tagger::label(t)).collect::<Vec<_>>(),
               "fixed": c.tag_fix.contains_key(m), "cat": c.item(m).map(|i| i.cat_label.clone())})
    };
    if let Some(m) = model {
        let m = crate::vfs::normalize(&m);
        if c.item(&m).is_none() {
            return Err(format!("{m} is not in the catalogue"));
        }
        if reset {
            c.reset_tags(&m);
        }
        if let Some(t) = tag {
            if crate::tagger::group_of(&t).is_empty() {
                return Err(format!("unknown tag {t}; tags: {}", crate::tagger::all_tags().join(", ")));
            }
            c.set_tag(&m, &t, on);
        }
        if let Some(n) = name {
            c.rename(&m, &n);
        }
        return Ok(one(&c, &m));
    }
    if !stats {
        return Err("give model, or stats".into());
    }
    let n = c.items.len().max(1);
    let mut groups = serde_json::Map::new();
    for (g, label) in crate::tagger::GROUPS {
        let have = c.items.iter().filter(|i| c.tags_of(&i.path).iter().any(|t| t.starts_with(g))).count();
        let mut per: Vec<(String, usize)> = crate::tagger::all_tags()
            .into_iter()
            .filter(|t| t.starts_with(g))
            .map(|t| (t.to_string(), c.items.iter().filter(|i| c.tags_of(&i.path).iter().any(|x| x == t)).count()))
            .collect();
        per.sort_by(|a, b| b.1.cmp(&a.1));
        groups.insert(g.trim_end_matches('_').into(), json!({"label": label, "covered": have, "share": (have as f64 / n as f64 * 1000.0).round() / 10.0, "tags": per}));
    }
    let nouns = c.items.iter().filter(|i| c.tags.get(&i.path).is_some_and(|a| !a.noun.is_empty())).count();
    let other = c.items.iter().filter(|i| c.tags_of(&i.path).iter().any(|t| t == "kind_other")).count();
    let mut picks: Vec<Value> = Vec::new();
    if let Some(k) = sample {
        // xorshift: the same seed gives the same sample
        let mut x = seed.unwrap_or(1).max(1);
        let mut idx: Vec<usize> = (0..c.items.len()).collect();
        for i in (1..idx.len()).rev() {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            idx.swap(i, (x % (i as u64 + 1)) as usize);
        }
        for i in idx.into_iter().take(k) {
            let m = c.items[i].path.clone();
            picks.push(one(&c, &m));
        }
    }
    Ok(json!({"models": c.items.len(), "with_noun": nouns, "kind_other": other, "groups": groups, "state": format!("{:?}", c.tag_state), "sample": picks}))
}

/// Writes the working copy and starts the edits recording; `None` when a copy was written elsewhere.
fn save(world: &mut World, path: Option<PathBuf>) -> Result<Option<(Value, Proc, Vec<String>)>, String> {
    // this path also runs the edits script and writes copies; after access ended only the plain writer saves
    if !crate::license::ok() {
        return Err("нет доступа: рабочая копия сборки сохраняется только с ключом".into());
    }
    let paths = &world.resource::<crate::AppPaths>().0;
    let edit_vmf = paths.edit_vmf();
    let python = paths.python.clone();
    let script = paths.edits_py.clone();
    let backups = paths.edit_dir.join("backups");
    let ed = world.resource::<Editor>();
    let text = ed.doc.render();
    let changed = ed.doc.changed_ids().len();
    let changed_brushes = ed.doc.changed_solids().len();
    let same = |a: &std::path::Path, b: &std::path::Path| match (a.canonicalize(), b.canonicalize()) {
        (Ok(x), Ok(y)) => x == y,
        _ => a == b,
    };
    if let Some(p) = path {
        if p.exists() {
            return Err(format!("{}: exists; a copy is only written to a new file", p.display()));
        }
        doc::write_atomic(&p, &text, None)?;
        return Ok(None);
    }
    if !same(&ed.doc.path, &edit_vmf) {
        return Err(format!(
            "{} is not the working copy ({}); only the working copy is saved in place - pass path to write a copy",
            ed.doc.path.display(),
            edit_vmf.display()
        ));
    }
    // the build reads the working copy and records the owner edits itself: a save in the middle would
    // hand it another revision and race it on the same owner_edits.json
    if crate::buildjob::running(world) {
        return Err("идёт сборка: сохранить можно, когда она закончится".into());
    }
    ed.doc.check_disk()?;
    let backup = doc::write_atomic_keep(&edit_vmf, &text, Some(&backups), crate::app::project::backups_keep(world))?;
    let bytes = text.len();
    {
        let mut ed = world.resource_mut::<Editor>();
        ed.doc.disk = doc::stamp(&edit_vmf);
        ed.doc.rebase(text)?;
        ed.saved_revision = ed.revision;
    }
    crate::minimap::on_saved(world);
    let taken = crate::brushes::take_forget(world);
    let forget = taken.join(",");
    let mut args = vec!["save"];
    if !forget.is_empty() {
        args.push("--forget");
        args.push(&forget);
    }
    let proc = match owner::spawn(&python, &script, &args) {
        Ok(p) => p,
        Err(e) => {
            crate::brushes::restore_forget(world, taken);
            world.resource_mut::<Editor>().unrecorded = Some(e.clone());
            return Err(e);
        }
    };
    let written = json!({"file": edit_vmf.display().to_string(), "bytes": bytes, "changed_entities": changed, "changed_brushes": changed_brushes, "backup": backup.map(|b| b.display().to_string())});
    Ok(Some((written, proc, taken)))
}

fn build(world: &mut World, install: bool, gentle: bool) -> ActionResult {
    if world.resource::<Actions>().build.as_ref().map(|b| !b.proc.done()).unwrap_or(false) {
        return Err("a build is already running".into());
    }
    if let Some(why) = crate::buildnav::busy(world) {
        return Err(why.into());
    }
    let paths = &world.resource::<crate::AppPaths>().0;
    let edit_vmf = paths.edit_vmf();
    let (python, script) = (paths.python.clone(), paths.edits_py.clone());
    let backups = paths.edit_dir.join("backups");
    let ed = world.resource::<Editor>();
    if ed.doc.path.canonicalize().ok() != edit_vmf.canonicalize().ok() {
        return Err("only the working copy can be built".into());
    }
    // the script records the edits itself before compiling, so the file just has to be current
    if ed.doc.is_dirty() {
        ed.doc.check_disk()?;
        let text = ed.doc.render();
        doc::write_atomic_keep(&edit_vmf, &text, Some(&backups), crate::app::project::backups_keep(world))?;
        let mut ed = world.resource_mut::<Editor>();
        ed.doc.disk = doc::stamp(&edit_vmf);
        ed.doc.rebase(text)?;
        ed.saved_revision = ed.revision;
    }
    let mut args = vec!["build"];
    if install {
        args.push("--install");
    }
    if gentle {
        args.push("--gentle");
    }
    let proc = owner::spawn(&python, &script, &args)?;
    world.resource_mut::<Actions>().build = Some(BuildState { proc, started: Instant::now() });
    Ok(json!({"started": true, "install": install, "gentle": gentle}))
}

/// `ids` widened to their whole groups. A group is one thing even in a work mode that picks only some of
/// its kinds: all of it is selected, and the note by the cursor says what else came along.
fn group_note(world: &mut World, ids: Vec<u64>, remove: bool) -> Vec<u64> {
    let all = world.resource::<tools::Groups>().expand(&ids);
    let m = crate::modes::current(world);
    if remove || m == crate::modes::Mode::All || all.len() == ids.len() {
        return all;
    }
    let mut other: Vec<crate::modes::Thing> = Vec::new();
    for id in all.iter().filter(|id| !ids.contains(id)) {
        if world.resource::<Editor>().doc.solid(*id).is_some() {
            if !crate::modes::brush_ok(world, *id) && !other.contains(&crate::modes::Thing::Block) {
                other.push(crate::modes::Thing::Block);
            }
        } else if !crate::modes::ent_ok(world, *id) {
            if let Some(t) = crate::modes::ent_thing(world, *id).filter(|t| !other.contains(t)) {
                other.push(t);
            }
        }
    }
    if !other.is_empty() {
        let before = world.resource::<crate::ui::UiState>().mode_note.as_ref().map(|n| n.text.clone()).filter(|t| t.starts_with("Режим:"));
        let text = format!("Выбрана вся группа: в ней есть и {}. «Удалить» и «Скрыть» действуют на всю группу", crate::modes::words_of(&other));
        crate::ui::modebar::say(world, before.map_or(text.clone(), |b| format!("{b}. {text}")), None);
    }
    all
}

fn finish(world: &mut World, p: Pending, r: ActionResult) {
    if p.reply.is_none() {
        let mut a = world.resource_mut::<Actions>();
        a.last_ui = Some(match &r {
            Ok(v) => {
                let n = |k: &str| v.get(k).and_then(|x| x.as_array()).map_or(0, |a| a.len());
                match v.get("path").and_then(|x| x.as_str()) {
                    Some(path) => format!("Снимок сохранён: {path}"),
                    None if n("no_ground_below") > 0 => format!("Сделано не со всем: нет земли внизу, не сдвинуто: {}", n("no_ground_below")),
                    None if n("skipped") > 0 => format!("Сделано не со всем, пропущено: {}", n("skipped")),
                    None if v.get("notice").is_some_and(|x| x.is_string()) => v["notice"].as_str().unwrap_or_default().to_string(),
                    None => "Готово".into(),
                }
            }
            Err(e) => format!("Не вышло: {}", crate::log::ru_ui(e)),
        });
        if let Err(e) = &r {
            crate::wlog!("{e}");
        }
    }
    p.answer(r);
}

fn poll_job(world: &mut World, job: Job) -> Option<Job> {
    match job {
        Job::Shot(mut job) => {
            job.frames += 1;
            let warm = world.resource::<Loaded>().at.map(|a| a.elapsed() >= world.resource::<Actions>().warmup).unwrap_or(false);
            let ready = warm && job.frames >= 10 && job.started.elapsed() >= Duration::from_millis(500);
            if !job.requested && ready {
                let flag = job.captured.clone();
                world
                    .spawn(Screenshot::image(job.image.clone()))
                    .observe(save_to_disk(job.path.clone()))
                    .observe(move |_: On<ScreenshotCaptured>| *flag.lock().unwrap() = true);
                job.requested = true;
            }
            let done = *job.captured.lock().unwrap();
            if done && job.path.is_file() {
                world.entity_mut(job.cam).despawn();
                world.resource_mut::<Assets<Image>>().remove(&job.image);
                crate::wlog!("снимок {}", job.path.display());
                let r = json!({ "path": job.path.display().to_string(), "width": job.size.0, "height": job.size.1, "view": job.view });
                finish(world, job.pending, Ok(r));
                None
            } else if job.started.elapsed() > Duration::from_secs(120) {
                world.entity_mut(job.cam).despawn();
                world.resource_mut::<Assets<Image>>().remove(&job.image);
                let e = format!("{}: shot was not saved in time", job.path.display());
                finish(world, job.pending, Err(e));
                None
            } else {
                Some(Job::Shot(job))
            }
        }
        Job::WindowShot { pending, path, started, mut frames, captured } => {
            frames += 1;
            // a few frames so the panels show the state after the previous commands
            if frames == 4 {
                let flag = captured.clone();
                world
                    .spawn(Screenshot::primary_window())
                    .observe(save_to_disk(path.clone()))
                    .observe(move |_: On<ScreenshotCaptured>| *flag.lock().unwrap() = true);
            }
            let done = *captured.lock().unwrap();
            if done && path.is_file() {
                finish(world, pending, Ok(json!({"path": path.display().to_string()})));
                None
            } else if started.elapsed() > Duration::from_secs(60) {
                finish(world, pending, Err(format!("{}: window shot was not saved; a window that is never shown may not draw", path.display())));
                None
            } else {
                Some(Job::WindowShot { pending, path, started, frames, captured })
            }
        }
        Job::Script { pending, proc, kind } => {
            if !proc.done() {
                return Some(Job::Script { pending, proc, kind });
            }
            let lines = proc.lines();
            let code = proc.exit().unwrap_or(-1);
            match kind {
                ScriptKind::Save { written, forget } => {
                    let (summary, warnings) = owner::save_summary(&lines);
                    let ok = code == 0;
                    let quit = std::mem::take(&mut world.resource_mut::<Actions>().quit_after_save);
                    if ok {
                        crate::wlog!("сохранено: {}, правки записаны{}", written["file"], if quit { ", выход" } else { "" });
                    } else {
                        crate::wlog!("сохранено: {}, запись правок не прошла: {}", written["file"], lines.join(" | "));
                    }
                    if ok {
                        world.resource_mut::<Editor>().unrecorded = None;
                        editor::read_recorded(world);
                        if quit {
                            world.resource_mut::<Actions>().push(Action::Quit);
                        }
                    } else {
                        // keep the forget list and the unsaved state, so the next save retries all of it
                        crate::brushes::restore_forget(world, forget);
                        world.resource_mut::<Editor>().unrecorded = Some(lines.last().cloned().unwrap_or_else(|| format!("edits.py exit {code}")));
                    }
                    world.resource_mut::<Actions>().report = Some(Report {
                        title: if ok { "Сохранено".into() } else { "Файл записан, но запись правок не прошла".into() },
                        lines: summary.clone(),
                        warnings: warnings.clone(),
                        error: !ok,
                    });
                    let r = if ok {
                        Ok(json!({"written": written, "edits_script": {"exit": code, "summary": summary, "warnings": warnings}}))
                    } else {
                        Err(format!("file written ({}), but edits.py save failed: {}", written["file"], lines.join(" | ")))
                    };
                    finish(world, pending, r);
                }
                ScriptKind::Open { path } => {
                    if code != 0 {
                        world.resource_mut::<Actions>().report =
                            Some(Report { title: "Рабочая копия не собрана".into(), lines: lines.clone(), warnings: vec![], error: true });
                        finish(world, pending, Err(lines.join(" | ")));
                        return None;
                    }
                    crate::start_reload(world, path);
                    return Some(Job::Reopen { pending });
                }
            }
            None
        }
        Job::Reopen { pending } => {
            let loaded = world.resource::<Loaded>();
            if !loaded.done || world.get_resource::<Editor>().is_none() && loaded.error.is_none() {
                return Some(Job::Reopen { pending });
            }
            let r = match &loaded.error {
                Some(e) => Err(e.clone()),
                None => Ok(json!({"opened": world.resource::<Editor>().doc.path.display().to_string(), "load_s": r1(loaded.load_s)})),
            };
            finish(world, pending, r);
            None
        }
        Job::Minimap { pending, path, until } => {
            let m = world.resource::<crate::minimap::Minimap>();
            if m.busy {
                if Instant::now() > until {
                    // let the button try again instead of spinning forever
                    crate::minimap::cancel(world);
                    finish(world, pending, Err("the top-down map was not drawn in time".into()));
                    return None;
                }
                return Some(Job::Minimap { pending, path, until });
            }
            if let Some(e) = &m.error {
                let e = e.clone();
                finish(world, pending, Err(e));
                return None;
            }
            let mut v = m.json();
            if path.is_some() && !m.map_file.as_ref().is_some_and(|f| f.is_file()) {
                finish(world, pending, Err("the top-down map has no cached picture".into()));
                return None;
            }
            if let (Some(to), Some(from)) = (&path, &m.map_file) {
                match std::fs::copy(from, to) {
                    Ok(_) => v["path"] = json!(to.display().to_string()),
                    Err(e) => {
                        finish(world, pending, Err(format!("{}: {e}", to.display())));
                        return None;
                    }
                }
            }
            finish(world, pending, Ok(v));
            None
        }
        Job::Thumbs { pending, models, until } => {
            let c = world.resource::<Catalog>();
            let all_done = models.iter().all(|m| !matches!(c.thumbs.get(m), Some(crate::catalog::ThumbState::Waiting) | None));
            if all_done || Instant::now() > until {
                let out: Vec<Value> = models
                    .iter()
                    .map(|m| {
                        let st = match c.thumbs.get(m) {
                            Some(crate::catalog::ThumbState::Ready(_)) => "ready",
                            Some(crate::catalog::ThumbState::Failed) => "failed",
                            _ => "pending",
                        };
                        json!({"model": m, "state": st, "file": c.thumb_file(m).display().to_string()})
                    })
                    .collect();
                finish(world, pending, Ok(json!({"thumbs": out})));
                None
            } else {
                Some(Job::Thumbs { pending, models, until })
            }
        }
    }
}

/// Another map is coming in: a picture not taken yet would show it under the old map's name.
pub fn drop_picture(world: &mut World) {
    let mut a = world.resource_mut::<Actions>();
    a.pic_req = None;
    if let Some(Job::Shot(job)) = a.pic.take() {
        if let Ok(e) = world.get_entity_mut(job.cam) {
            e.despawn();
        }
        world.resource_mut::<Assets<Image>>().remove(&job.image);
    }
}

pub fn run_actions(world: &mut World) {
    if world.resource::<Actions>().crash_test {
        panic!("проверочный сбой по команде crash_test");
    }
    if world.resource::<Actions>().hang_test {
        crate::wlog!("проверочное зависание по команде crash_test");
        loop {
            std::thread::sleep(Duration::from_secs(1));
        }
    }
    if let Some(t) = world.resource::<Actions>().quit_at {
        if t.elapsed() > Duration::from_millis(250) {
            world.write_message(AppExit::Success);
        }
        return;
    }
    let incoming: Vec<Pending> = world.resource::<Actions>().rx.lock().unwrap().try_iter().collect();
    for p in incoming {
        // status never waits behind a long action
        if matches!(p.action, Action::Status) {
            let s = status(world);
            p.answer(Ok(s));
        } else if let Action::Perf { reset } = p.action {
            let r = perf_report(world);
            if reset {
                world.resource_mut::<crate::perf::Perf>().reset();
            }
            p.answer(Ok(r));
        } else {
            world.resource_mut::<Actions>().queue.push_back(p);
        }
    }
    if let Some(job) = world.resource_mut::<Actions>().side.take() {
        let left = poll_job(world, job);
        world.resource_mut::<Actions>().side = left;
    }
    let ready = world.resource::<Loaded>().done && world.get_resource::<Editor>().is_some();
    if ready && world.resource::<Actions>().pic.is_none() {
        if let Some(action) = world.resource_mut::<Actions>().pic_req.take() {
            let (tx, _) = mpsc::channel();
            let job = execute(world, Pending { action, reply: Some(tx), from_view: false });
            world.resource_mut::<Actions>().pic = job;
        }
    }
    if let Some(job) = world.resource_mut::<Actions>().pic.take() {
        let left = poll_job(world, job);
        world.resource_mut::<Actions>().pic = left;
    }
    if let Some(job) = world.resource_mut::<Actions>().job.take() {
        let left = poll_job(world, job);
        let loading = matches!(left, Some(Job::Reopen { .. }));
        world.resource_mut::<Actions>().job = left;
        if loading && world.resource::<Actions>().side.is_none() && matches!(world.resource::<Actions>().queue.front().map(|p| &p.action), Some(Action::WindowShot { .. })) {
            let p = world.resource_mut::<Actions>().queue.pop_front().unwrap();
            let side = execute(world, p);
            world.resource_mut::<Actions>().side = side;
        }
        if world.resource::<Actions>().job.is_some() {
            return;
        }
    }
    // a number typed and taken (Enter, the field left) is written before anything queued after it
    crate::ui::typing::flush_done(world);
    // several quick actions per frame, so a scripted session does not crawl at the frame rate
    for _ in 0..32 {
        if let Some(a) = world.resource::<Actions>().queue.front().map(|p| p.action.clone()).filter(|a| a.leaves_fields()) {
            // closing the map ends a fall first, so the typed text is still written for it
            let _ = crate::drop::refuses(world, &a);
            crate::ui::typing::flush(world);
        }
        let Some(front) = world.resource::<Actions>().queue.front().map(|p| p.action.needs_scene()) else { return };
        let has_open_map = world.get_resource::<Editor>().is_some() && !world.contains_resource::<crate::app::NoMap>();
        let ready = world.resource::<Loaded>().done && has_open_map;
        let failed = if has_open_map {
            None
        } else {
            world.resource::<Loaded>().error.clone().or_else(|| world.contains_resource::<crate::app::NoMap>().then(|| "no map is open".to_string()))
        };
        if front && !ready && failed.is_none() {
            return;
        }
        let p = world.resource_mut::<Actions>().queue.pop_front().unwrap();
        if world.resource::<crate::Cli>().offscreen && matches!(p.action, Action::Input { .. } | Action::Ui(_) | Action::Explain { .. }) {
            finish(world, p, Err("no window in this mode: input, ui and explain need the editor window".into()));
            continue;
        }
        if front {
            if let Some(e) = failed {
                // the start screen has a window to look at and click on
                let screen = world.contains_resource::<crate::app::NoMap>() && matches!(p.action, Action::Input { .. } | Action::WindowShot { .. });
                if !matches!(p.action, Action::Open { .. }) && !screen {
                    finish(world, p, Err(format!("map did not load: {e}")));
                    continue;
                }
            }
        }
        if let Some(job) = execute(world, p) {
            world.resource_mut::<Actions>().job = Some(job);
            return;
        }
    }
}

#[cfg(test)]
mod map_change_tests {
    use super::*;

    #[test]
    fn a_confirm_pressed_for_the_old_map_does_not_run_on_the_new_one() {
        let mut a = Actions::new(Duration::ZERO);
        // «Удалить» confirmed while the next map was opening: it waits behind the load
        a.push(Action::Delete { ids: Some(vec![12, 13]) });
        a.push(Action::Tabs(crate::tabs::TabsReq::LessonOver));
        let (tx, _rx) = mpsc::channel();
        a.queue.push_back(Pending { action: Action::Delete { ids: Some(vec![12]) }, reply: Some(tx), from_view: false });
        assert_eq!(a.drop_old_map(), 1);
        // the tabs request needs no map, the control port's command is the check's own
        assert_eq!(a.queue.len(), 2);
        assert!(a.queue.iter().all(|p| !(p.from_view && matches!(p.action, Action::Delete { .. }))));
    }

    #[test]
    fn prop_class_keeps_strict_static_guard_and_allows_dynamic_override() {
        assert!(prop_class_for("models/anim.mdl", false, false, Some("prop_static")).is_err());
        assert!(prop_class_for("models/barrel.mdl", true, true, Some("prop_static")).is_err());
        assert_eq!(
            prop_class_for("models/anim.mdl", false, false, Some("prop_dynamic_override")).as_deref(),
            Ok("prop_dynamic_override")
        );
        assert_eq!(
            prop_class_for("models/barrel.mdl", true, true, Some("prop_dynamic_override")).as_deref(),
            Ok("prop_dynamic_override")
        );
        assert_eq!(
            prop_class_for("models/rock.mdl", true, false, Some("prop_static")).as_deref(),
            Ok("prop_static")
        );
        assert_eq!(prop_class_for("models/rock.mdl", true, false, None).as_deref(), Ok("prop_static"));
        assert_eq!(prop_class_for("models/barrel.mdl", true, true, None).as_deref(), Ok("prop_physics"));
    }

    #[test]
    fn model_replacement_keeps_still_override_when_instance_has_nonstatic_exception() {
        let static_info = scene::ModelInfo {
            ok: true,
            static_prop: true,
            physics_only: false,
            pose_preview: crate::model::PosePreview::Pending,
            skins: 1,
            min: Vec3::ZERO,
            max: Vec3::ONE,
            rest_lift: 0.0,
            tris: 12,
            lods: 1,
            card_share: 0.0,
            error: None,
            textures: vec![],
            part_tex: vec![],
        };

        let mut with_body = Ent {
            kv: vec![
                ("classname".into(), "prop_dynamic_override".into()),
                ("model".into(), "models/props/new.mdl".into()),
                ("modelscale".into(), "1.5".into()),
                ("body".into(), "2".into()),
                (crate::things::STILL_KEY.into(), "1".into()),
            ],
            subs: String::new(),
        };
        maybe_promote_still_override(&mut with_body, &static_info);
        assert_eq!(with_body.class(), "prop_dynamic_override");
        assert_eq!(with_body.get(crate::things::STILL_KEY), Some("1"));
        assert_eq!(with_body.get("body"), Some("2"));
        assert_eq!(with_body.get("modelscale"), Some("1.5"));

        let mut plain = Ent {
            kv: vec![
                ("classname".into(), "prop_dynamic_override".into()),
                ("model".into(), "models/props/new.mdl".into()),
                ("modelscale".into(), "1.5".into()),
                ("skin".into(), "1".into()),
                (crate::things::STILL_KEY.into(), "1".into()),
            ],
            subs: String::new(),
        };
        maybe_promote_still_override(&mut plain, &static_info);
        assert_eq!(plain.class(), "prop_static");
        assert_eq!(plain.get(crate::things::STILL_KEY), None);
        assert_eq!(plain.get("uniformscale"), Some("1.5"));
        assert_eq!(plain.get("modelscale"), None);
    }
}