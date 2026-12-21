//! Editor commands an outside assistant may call: name, description and the JSON schema of the arguments.

use serde_json::{Map, Value, json};

// Properties go in as a list rather than one json! literal: the big multi-op schemas would run past the
// macro's recursion limit.
fn obj(props: Vec<(&str, Value)>, required: &[&str]) -> Value {
    let props: Map<String, Value> = props.into_iter().map(|(k, v)| (k.to_string(), v)).collect();
    json!({"type": "object", "properties": props, "required": required, "additionalProperties": false})
}

fn s(d: &str) -> Value {
    json!({"type": "string", "description": d})
}

fn n(d: &str) -> Value {
    json!({"type": "number", "description": d})
}

fn int(d: &str) -> Value {
    json!({"type": "integer", "minimum": 0, "description": d})
}

fn b(d: &str) -> Value {
    json!({"type": "boolean", "description": d})
}

fn en(values: &[&str], d: &str) -> Value {
    json!({"type": "string", "enum": values, "description": d})
}

fn nums(len: usize, d: &str) -> Value {
    json!({"type": "array", "items": {"type": "number"}, "minItems": len, "maxItems": len, "description": d})
}

fn v3(d: &str) -> Value {
    nums(3, d)
}

fn v2(d: &str) -> Value {
    nums(2, d)
}

fn pts3(d: &str) -> Value {
    json!({"type": "array", "items": nums(3, "x y z"), "description": d})
}

fn pts2(d: &str) -> Value {
    json!({"type": "array", "items": nums(2, "x y"), "description": d})
}

fn ints(d: &str) -> Value {
    json!({"type": "array", "items": {"type": "integer", "minimum": 0}, "description": d})
}

fn strs(d: &str) -> Value {
    json!({"type": "array", "items": {"type": "string"}, "description": d})
}

/// Point entity ids; the handlers fall back to the selection when the field is absent.
fn ids() -> Value {
    ints("point entity ids; omitted = the current selection")
}

fn kv(d: &str) -> Value {
    json!({"type": "object", "additionalProperties": {"type": ["string", "number", "null"]}, "description": d})
}

fn stroke() -> Value {
    int("calls with the same stroke number join one undo step (a dragged slider); omit for a step of its own")
}

const VMF_PATH: &str = "a .vmf in the editor's maps folder, the open map's folder or the assistant folder; other paths are refused";

/// (command name as in the `cmd` field, English description, JSON Schema of the arguments without `cmd`)
pub(super) fn all() -> Vec<(&'static str, &'static str, Value)> {
    vec![
        // ------------------------------------------------------------------ state, view, pictures
        (
            "status",
            "Editor state: open map, load progress, counts, frame rate, camera, selection, unsaved changes, undo depth, build progress. Call it first and after long operations.",
            obj(vec![], &[]),
        ),
        (
            "camera",
            "Move the 3D view. pos = Source x y z (units, z up; 1 unit = 1 inch, a player is 72 tall), ang = [pitch, yaw] degrees (pitch 90 looks straight down, yaw 0 looks east +x, 90 north +y). Returns the new camera.",
            obj(vec![("pos", v3("eye position, Source units")), ("ang", nums(2, "[pitch, yaw] degrees"))], &[]),
        ),
        (
            "shot",
            "Render a PNG offscreen from the current view or from pos/ang, without moving the view. The file goes into the assistant folder and its path is returned; the picture also comes back as an image through the bridge. inline=true returns the picture itself. even=true renders in plain even light without the map's night, fog and sky.",
            obj(
                vec![
                    ("pos", v3("eye position, Source units")),
                    ("ang", nums(2, "[pitch, yaw] degrees")),
                    ("width", int("pixels")),
                    ("height", int("pixels")),
                    ("even", b("plain even light, no night, fog or sky")),
                    ("inline", b("return the PNG as an image")),
                ],
                &[],
            ),
        ),
        (
            "window_shot",
            "PNG of the editor's own window with its panels (never the screen). The file goes into the assistant folder and its path is returned; the picture also comes back as an image through the bridge. inline=true returns the picture itself.",
            obj(vec![("inline", b("return the PNG as an image"))], &[]),
        ),
        (
            "minimap",
            "Top-down picture of the whole map. refresh redraws it, show opens or closes its window. The PNG goes into the assistant folder and its path is returned, with the Source bounds the picture covers and the render time.",
            obj(vec![("show", b("open or close the minimap window")), ("refresh", b("redraw now"))], &[]),
        ),
        ("focus", "Point the view at point entities (ids omitted = the selection).", obj(vec![("ids", ids())], &[])),
        (
            "goto",
            "Fly to Source x, y at `height` units above the ground there (default 220), keeping the view direction (looking down at least 15 degrees). Returns the camera.",
            obj(vec![("x", n("Source x")), ("y", n("Source y")), ("height", n("units above the ground, default 220"))], &["x", "y"]),
        ),
        (
            "bookmark",
            "Camera bookmarks of this map, as the person saved them. go = fly to one; no field lists them.",
            obj(vec![("go", s("bookmark to fly to, as listed"))], &[]),
        ),
        (
            "view",
            "View helpers, not stored in the map: foliage visibility and fade distance (units), grid snap on/off, grid size (units), rotation snap step (degrees). Returns the settings.",
            obj(
                vec![
                    ("foliage", b("draw foliage")),
                    ("foliage_distance", n("foliage fade distance, units")),
                    ("snap", b("snap to the grid")),
                    ("grid", n("grid size, units")),
                    ("angle_snap", n("rotation step, degrees")),
                ],
                &[],
            ),
        ),
        (
            "layers",
            "Show or hide things by kind in the view (the map is not changed). Layer codes: trees, plants, rocks, buildings, furniture, lights, other, brushes, water. only = show just these; only_mine = show only added or changed entities. Returns layer state and counts.",
            obj(
                vec![
                    ("show", strs("layer codes to show")),
                    ("hide", strs("layer codes to hide")),
                    ("only", strs("show only these layers")),
                    ("only_mine", b("only added or changed entities")),
                ],
                &[],
            ),
        ),
        (
            "visgroups",
            "Hammer visgroups of the map (view only, the map is not changed). op must be given. list: the groups with ids and counts; hide / show (ids): switch groups; only (ids): these on, all others off; all: every group on.",
            obj(vec![("op", en(&["list", "hide", "show", "only", "all"], "what to do")), ("ids", ints("visgroup ids as list gives them"))], &["op"]),
        ),
        ("hide", "Hide point entities in the editor view only (the map is not changed). ids omitted = the selection.", obj(vec![("ids", ids())], &[])),
        ("show", "Show hidden point entities again; no ids = all of them.", obj(vec![("ids", ints("point entity ids; omitted = everything hidden"))], &[])),
        ("isolate", "Hide every point entity outside the selection in the view (the map is not changed); `show` without ids brings them back.", obj(vec![], &[])),
        (
            "env",
            "View-only light preview: night (moon from light_environment, fog from env_fog_controller) and the map's 2D sky. The map is not changed; use `world` to change the weather itself.",
            obj(vec![("night", b("night preview on or off")), ("sky", b("draw the 2D sky"))], &[]),
        ),
        (
            "figure",
            "Drop a 72-unit player figure at pos (default: where the view centre meets the ground) to judge scale; clear=true removes all figures. Figures are not written to the map.",
            obj(vec![("pos", v3("Source point")), ("clear", b("remove all figures"))], &[]),
        ),
        (
            "measure",
            "Distance, horizontal distance and height difference between two Source points (a, b) or between the origins of two point entities (ids, exactly two), in units and metres.",
            obj(vec![("a", v3("Source point")), ("b", v3("Source point")), ("ids", ints("exactly two point entity ids"))], &[]),
        ),
        (
            "explain",
            "Why a left click at window pixel `at` would not select what is under it (hidden, layer off, only-my-edits filter, past the foliage limit, tool-texture brush, hidden brush, displacement or other ground). Returns a code, a text, the thing's id and the fix button's label, or why=null when the click would take it. Without at: the note now shown in the status line.",
            obj(vec![("at", nums(2, "window pixel [x, y]"))], &[]),
        ),
        // ------------------------------------------------------------------ finding things
        (
            "list",
            "Query point entities by text (`query` matches id, class, model and targetname), class, model substring, layer code, my edits (mine=true), a Source box (min/max), the selection (selected=true) or a condition expression such as `class=prop_static & scale>1.2 & model~tree`. Returns the matches (ids are point entity ids) and counts per layer. Brushes are found with `brush op=info` / `brush op=select`.",
            obj(
                vec![
                    ("query", s("text matched against id, class, model, targetname")),
                    ("layer", s("layer code")),
                    ("mine", b("only added or changed entities")),
                    ("class", s("entity class")),
                    ("model", s("model path substring")),
                    ("min", v3("box corner, Source")),
                    ("max", v3("box corner, Source")),
                    ("selected", b("only the selection")),
                    ("limit", int("most rows returned")),
                    ("expr", s("conditions joined with &: key=value, key>number, key~substring")),
                ],
                &[],
            ),
        ),
        (
            "where",
            "The finder: everything like `ids` (same model, or same class for entities without one; exact=true takes just those ids), or of a model / class / catalogue tag / layer, or matching a `list`-style expr. Nearest to the camera first. step 1 / -1 flies to the next / previous one, select_all selects them all, clear ends the search; no fields returns the current search.",
            obj(
                vec![
                    ("ids", ids()),
                    ("model", s("model path")),
                    ("class", s("entity class")),
                    ("step", json!({"type": "integer", "enum": [1, -1], "description": "fly to the next (1) or previous (-1) match"})),
                    ("select_all", b("select every match")),
                    ("clear", b("end the search")),
                    ("exact", b("only exactly these ids")),
                    ("tag", s("catalogue tag")),
                    ("layer", s("layer code")),
                    ("expr", s("list-style expression")),
                ],
                &[],
            ),
        ),
        (
            "raycast",
            "What a left click would hit along a ray from `from` in direction `dir` (Source), or through the view centre when omitted. Returns the hit entity or brush and the point. select=true selects it as a click does; ground=true hits only the ground (displacements), through any walls above it.",
            obj(vec![("from", v3("ray start, Source")), ("dir", v3("ray direction, Source")), ("select", b("select the hit")), ("ground", b("only the ground"))], &[]),
        ),
        (
            "stats",
            "Counts by layer, by model (`top` rows, default 50), by catalogue tag, and my edits against the file as opened.",
            obj(vec![("top", int("model rows, default 50"))], &[]),
        ),
        (
            "limits",
            "Engine limits of the map: exact figures from the last build and an estimate of the map as it is now. id = one limit only; open opens or closes the limits window; refresh re-measures.",
            obj(vec![("id", s("one limit's id as listed")), ("open", b("open or close the window")), ("refresh", b("measure again"))], &[]),
        ),
        (
            "problems",
            "Scan the map for problems and return the list (kind, text, ids, position). With fix: apply the one-click fix to these ids (as the list gives them), only of `kind` when given; one undo step. Kinds: floating, sunk, twin, banned, not_static, outside, no_spawn, spawn_stuck, broken_link, tilted_hinge, portal, lost_decal, no_model.",
            obj(vec![("fix", ints("ids to fix, as the scan lists them")), ("kind", s("only this problem kind"))], &[]),
        ),
        (
            "ready",
            "Check the map before a build: what stops the build or breaks the map in the game. Changes nothing on the map. op must be given. state: the rows of the last scan and the last result of the hole (leak) test; scan: scan again; close: close the window. The hole test is started by the person; state only reports it. Every op returns the state: rows (key, stop = blocks the build or breaks the map in the game, text, why, button, go = the control commands its fix runs), stops (count), holes, open.",
            obj(vec![("op", en(&["state", "scan", "close"], "what to do"))], &["op"]),
        ),
        (
            "leak",
            "The leak trail of the last build. op must be given. state: whether there is one, its points, the hole and the thing reached from outside; show: draw it and fly to the hole; hide: stop drawing it.",
            obj(vec![("op", en(&["state", "show", "hide"], "what to do"))], &["op"]),
        ),
        (
            "opt",
            "Map weight and the «Оптимизация» fixes. heavy: what makes the last build heavy (seams tj, faces, brushes, planes) by thing or by material. The build file is read only while the window is open: the first call needs open=true, then poll heavy until busy is false (no report yet: only busy, error, open); `refresh` reads the build again after a new one; `measure` sorts, `view` groups, `top` rows (default 10), `heat` colours the 3D view by weight. models: placed props by model (copies, triangles, LOD count, size), the fixes the window offers and models the build could not load; its rows are counted only while open=true and models=true. summary: counts of what each fix below would find (hidden, overlap, detail, portals, fade, still), recounted in the background after each edit. disp only shows the plan to lower the density of ground whose shape and paint a coarser grid keeps; it changes nothing. Fix tools, each with a bare-name op that returns its state; found lists belong to the map version they were made on, so scan again after any edit. hidden: world faces only func_detail covers; hidden_scan runs in the background (poll hidden until busy is false), hidden_toggle {index, on} / hidden_all {on, default true} mark faces, hidden_apply paints the marked faces nodraw, hidden_restore paints back every face painted here (also after a save). overlap: blocks inside or into one another; overlap_scan runs in the background; overlap_fix {kind into|inside|twin|covered, default into; index, default current} fixes one place, overlap_fix_all {kind, or every kind} all fixable ones (removes, trims or nodraws blocks; world blocks give way only to world). fade: fade distance of props; fade_pick takes the selected props at one distance, fade_small every small prop without one at a distance by its size; fade_metres {index = metres, 5..150} sets the distance of a fade_pick list; fade_apply writes fademindist / fademaxdist; fade_clear drops the list. portal: a func_areaportal in each door opening; portal_scan, portal_toggle {index, on}, portal_apply adds the marked ones and names unnamed doors; portal_problems: existing portals that do not work. detail: small world blocks that could be func_detail; detail_scan runs in the background, detail_toggle {index, on}. hidden_show / overlap_show {kind} / fade_show / portal_show / detail_show {index}: fly the camera to a found item. toggle without `on` flips it. Every apply, fix and restore op changes the whole map as one undo step and returns how many items it changed. To fix by ids or in an area use `optimize_fix`.",
            obj(
                vec![
                    (
                        "op",
                        en(
                            &[
                                "heavy", "models", "summary", "disp", "hidden", "hidden_scan", "hidden_toggle", "hidden_all", "hidden_apply",
                                "hidden_restore", "hidden_show", "overlap", "overlap_scan", "overlap_fix", "overlap_fix_all", "overlap_show", "fade", "fade_pick",
                                "fade_small", "fade_metres", "fade_apply", "fade_clear", "fade_show", "portal", "portal_scan", "portal_toggle", "portal_apply",
                                "portal_problems", "portal_show", "detail", "detail_scan", "detail_toggle", "detail_show",
                            ],
                            "what to do",
                        ),
                    ),
                    ("open", b("heavy, models: open (true) or close the window; the build is read only while it is open")),
                    ("refresh", b("heavy: read the last build again")),
                    ("measure", en(&["tj", "faces", "brushes", "planes"], "heavy: sort rows by")),
                    ("view", en(&["things", "materials"], "heavy: rows by thing or by material")),
                    ("top", int("heavy, models: rows returned, default 10")),
                    ("heat", b("heavy: colour the 3D view by weight")),
                    ("models", b("true: the window's models part, needed for op models; false: blocks and seams")),
                    ("index", int("*_toggle / *_show / overlap_fix: found item, default the current one; fade_metres: metres")),
                    ("on", b("*_toggle: include (true) or leave out; hidden_all: all on or all off")),
                    ("kind", en(&["into", "inside", "twin", "covered"], "overlap ops: kind of place")),
                ],
                &["op"],
            ),
        ),
        (
            "objhist",
            "Each thing's own edit history. op must be given. list: the entries of `key` or of the one picked thing; restore: put the thing back as entry `at` was (0 = oldest), one undo step; stats: history store sizes. key is `e<id>` for an entity, `s<id>` for a brush, or a bare number.",
            obj(
                vec![
                    ("op", en(&["list", "restore", "stats"], "what to do")),
                    ("key", s("e12 (entity), s34 (brush) or a bare id")),
                    ("at", int("entry index, 0 = oldest")),
                ],
                &["op"],
            ),
        ),
        ("history", "The undo history: step labels and the current position. Reads only.", obj(vec![], &[])),
        (
            "undo",
            "Undo your own last step. Works only when the newest step of the history is yours; the person's steps are theirs and are refused. Returns its label and the undo/redo depth.",
            obj(vec![], &[]),
        ),
        (
            "redo",
            "Redo only the step of yours you just undid; the person's steps are theirs and are refused.",
            obj(vec![], &[]),
        ),
        // ------------------------------------------------------------------ selection and point entities
        (
            "select",
            "Change the selection of point entities: ids replace it (or add / remove / toggle them); clear empties it; min/max select the point entities inside a Source box. Groups are widened to whole groups unless exact. Brushes are selected with `brush op=select`.",
            obj(
                vec![
                    ("ids", ints("point entity ids")),
                    ("add", b("add to the selection")),
                    ("remove", b("remove from the selection")),
                    ("toggle", b("toggle each")),
                    ("clear", b("empty the selection")),
                    ("min", v3("box corner, Source")),
                    ("max", v3("box corner, Source")),
                    ("exact", b("do not widen to whole groups")),
                ],
                &[],
            ),
        ),
        (
            "select_like",
            "Select visible point entities with the selection's models (same_model) and/or within `radius` units of `center` (default: the selection's centre), optionally only of `layers`. add keeps the current selection. Give at least one of same_model, radius, layers.",
            obj(
                vec![
                    ("same_model", b("same models as the selection")),
                    ("radius", n("units")),
                    ("center", v3("Source point")),
                    ("layers", strs("layer codes")),
                    ("add", b("add to the selection")),
                ],
                &[],
            ),
        ),
        (
            "place",
            "Place a new point entity, one undo step; returns its id. With model: a prop (class from the model: $staticprop -> prop_static, else prop_dynamic; `class` overrides). With class=light and no model: a light with color and brightness. Any other class with kv for other entities. No pos = where the view centre meets the ground; ground (default true) sets it down on what is below. cut=true also cuts the model's opening into a wall it stands in.",
            obj(
                vec![
                    ("model", s("models/....mdl")),
                    ("class", s("entity class")),
                    ("pos", v3("Source position")),
                    ("angles", v3("[pitch, yaw, roll] degrees")),
                    ("skin", int("skin index")),
                    ("ground", b("set down on the ground, default true")),
                    (
                        "color",
                        json!({"type": "array", "items": {"type": "integer", "minimum": 0, "maximum": 255}, "minItems": 3, "maxItems": 3, "description": "light colour r g b"}),
                    ),
                    ("brightness", n("light brightness")),
                    ("kv", kv("extra keyvalues")),
                    ("cut", b("cut an opening into the wall the model stands in")),
                ],
                &[],
            ),
        ),
        (
            "move",
            "Move point entities by `delta` (Source units), or put the first at `to` keeping the others' offsets. One undo step. Brush entities are refused: move brushes with `brush op=move`.",
            obj(vec![("ids", ids()), ("delta", v3("Source offset")), ("to", v3("Source position"))], &[]),
        ),
        (
            "rotate",
            "Add delta [pitch, yaw, roll] degrees to each point entity's angles, or set them to `to`. One undo step.",
            obj(vec![("ids", ids()), ("delta", v3("[pitch, yaw, roll] degrees")), ("to", v3("[pitch, yaw, roll] degrees"))], &[]),
        ),
        ("scale", "Set the uniform model scale of props. One undo step.", obj(vec![("ids", ids()), ("scale", n("model scale, 1 = as made"))], &["scale"])),
        (
            "transform",
            "Exact placement of several point entities as one undo step: each item sets origin (Source), angles ([pitch, yaw, roll] degrees) and/or model scale of entity `id`.",
            obj(
                vec![
                    (
                        "items",
                        json!({"type": "array", "items": obj(vec![("id", int("point entity id")), ("origin", v3("Source position")), ("angles", v3("[pitch, yaw, roll] degrees")), ("scale", n("model scale"))], &["id"])}),
                    ),
                    ("notice", s("text shown in the status line afterwards")),
                ],
                &["items"],
            ),
        ),
        (
            "set",
            "Change model, skin, class or keyvalues of point entities (null value removes a key). One undo step. A model without $staticprop cannot become prop_static. For brush entities use `io op=set`.",
            obj(
                vec![("ids", ids()), ("model", s("models/....mdl")), ("skin", int("skin index")), ("class", s("entity class")), ("kv", kv("keyvalues; null removes the key"))],
                &[],
            ),
        ),
        (
            "slot",
            "Model materials: put `material` in place of the model's texture slot `index` on these props, or give them their own back when material is omitted. One undo step.",
            obj(vec![("ids", ids()), ("index", int("texture slot of the model, from 0")), ("material", s("material path without materials/ and .vmt"))], &["index"]),
        ),
        ("ground", "Set each point entity down on whatever is under it (world, displacement or props), using its model bounds. One undo step.", obj(vec![("ids", ids())], &[])),
        ("align", "Stand point entities on the slope under them: up follows the ground normal, yaw stays. One undo step.", obj(vec![("ids", ids())], &[])),
        (
            "randomize",
            "Random turn (yaw = up to that many degrees either way, default 180 = any), tilt (degrees, up to 45) and optional size range [min, max] for point entities. One undo step.",
            obj(
                vec![
                    ("ids", ids()),
                    ("yaw", n("degrees either way, 0..180, default 180")),
                    ("tilt", n("degrees, 0..45")),
                    ("scale", nums(2, "[min, max] model scale")),
                    ("seed", int("random seed")),
                ],
                &[],
            ),
        ),
        (
            "natural",
            "Make placed things look natural: random yaw and a little size, then set down (trees and plants upright, the rest along the slope). One undo step.",
            obj(vec![("ids", ids()), ("seed", int("random seed"))], &[]),
        ),
        (
            "group",
            "Group 2..400 ungrouped point entities and brushes by ids (default selection). Returns group and ids. ungroup=true dissolves the groups of these members.",
            obj(vec![("ids", ids()), ("ungroup", b("dissolve the group"))], &[]),
        ),
        (
            "duplicate",
            "Copy point entities by `offset` (Source units; default one grid step beside them). One undo step; the copies become the selection. Copy brushes with `brush op=duplicate`.",
            obj(vec![("ids", ids()), ("offset", v3("Source offset"))], &[]),
        ),
        ("delete", "Delete point entities. One undo step. Delete brushes with `brush op=delete`.", obj(vec![("ids", ids())], &[])),
        (
            "row",
            "A row: `count` copies of the point entities, each `step` (Source units) further on, as one undo step; the last copies stay selected so the row can go on.",
            obj(vec![("ids", ids()), ("step", v3("Source offset between copies")), ("count", int("number of copies"))], &["step", "count"]),
        ),
        (
            "copy_to",
            "Copies of point entities set where the items say (origin Source, angles [pitch, yaw, roll] degrees, scale), as one undo step; the originals stay and the copies end up selected.",
            obj(
                vec![(
                    "items",
                    json!({"type": "array", "items": obj(vec![("id", int("point entity id to copy")), ("origin", v3("Source position")), ("angles", v3("[pitch, yaw, roll] degrees")), ("scale", n("model scale"))], &["id"])}),
                )],
                &["items"],
            ),
        ),
        (
            "repeat",
            "Many copies at once. Without ring: `count` more copies continuing the last duplicate-and-move (the same offset and turn). ring=true: `count` copies in all on a circle round the chosen centre; set the centre first with `centre` (Source point). info=true only reports whether repeating applies, the ring centre and the counts. Works on the selected brushes, else the selected point entities; one undo step.",
            obj(vec![("count", int("copies")), ("ring", b("copies on a circle")), ("centre", v3("ring centre, Source")), ("info", b("only report"))], &[]),
        ),
        (
            "stamp",
            "A copy of the selection set down with its bottom centre at `pos` (Source); vary gives it its own turn and size within the settings' limits. One undo step; the copy becomes the selection.",
            obj(vec![("pos", v3("Source point")), ("vary", b("random turn and size")), ("seed", int("random seed"))], &["pos"]),
        ),
        (
            "arrange",
            "Mirror, line up or space out the selected blocks, or else the selected point entities: op mirror_x, mirror_y, align_x_min, align_x_mid, align_x_max (same for y and z), spread_x, spread_y. One undo step.",
            obj(
                vec![(
                    "op",
                    en(
                        &[
                            "mirror_x", "mirror_y", "align_x_min", "align_x_mid", "align_x_max", "align_y_min", "align_y_mid", "align_y_max", "align_z_min", "align_z_mid",
                            "align_z_max", "spread_x", "spread_y",
                        ],
                        "what to do",
                    ),
                )],
                &["op"],
            ),
        ),
        (
            "io",
            "Keyvalues and outputs of any entity, brush entities included (`ent` is the entity id). op get: keyvalues, output rows and the outputs aimed at it; set {ent, kv}: set keyvalues (null removes; id and classname cannot be removed), one undo step; add {ent, event, target, input, param, delay seconds, times (-1 = always)}: add an output row; remove {ent, index}: remove the row at index as get lists them; list: every entity with outputs or a name.",
            obj(
                vec![
                    ("op", en(&["get", "set", "add", "remove", "list"], "what to do")),
                    ("ent", int("entity id")),
                    ("kv", kv("keyvalues; null removes")),
                    ("event", s("output name, e.g. OnTrigger")),
                    ("target", s("target entity name")),
                    ("input", s("input name, e.g. Open")),
                    ("param", s("parameter")),
                    ("delay", n("seconds")),
                    ("times", json!({"type": "integer", "description": "times to fire, -1 = always"})),
                    ("index", int("output row index")),
                ],
                &["op"],
            ),
        ),
        // ------------------------------------------------------------------ catalogue and scattering
        (
            "catalog",
            "Search the model catalogue. cat: category code, fav, recent, map or empty; pack: one content pack; banned and broken models only with show_hidden. Returns model paths with sizes and counts.",
            obj(
                vec![
                    ("query", s("search text")),
                    ("cat", s("category code, fav, recent, map or empty")),
                    ("pack", s("content pack")),
                    ("show_hidden", b("include banned and broken models")),
                    ("limit", int("rows")),
                    ("offset", int("rows to skip")),
                ],
                &[],
            ),
        ),
        (
            "scatter",
            "Scatter brush: catalogue models spread on the ground around `center` (or each of `centers`). density = items per 100x100 units; radius in units. Class follows the static/dynamic rule. Calls with the same stroke id are one undo step. Returns the ids placed.",
            obj(
                vec![
                    ("models", strs("model paths")),
                    ("center", v3("Source point")),
                    ("centers", pts3("Source points, one stroke")),
                    ("radius", n("units")),
                    ("density", n("items per 100x100 units")),
                    ("random_yaw", b("random turn, default true")),
                    ("scale", nums(2, "[min, max] model scale")),
                    ("tilt", b("lean to the ground normal")),
                    ("min_dist", n("units between new items")),
                    ("min_dist_props", n("units from existing props")),
                    ("max_slope", n("degrees")),
                    ("seed", int("random seed")),
                    ("stroke", int("same stroke = one undo step")),
                ],
                &["models", "radius", "density"],
            ),
        ),
        (
            "erase",
            "Eraser brush: delete visible props of the given layers (default all prop layers but lights and other) within `radius` units of `center` / `centers`. Same stroke id = one undo step.",
            obj(
                vec![
                    ("center", v3("Source point")),
                    ("centers", pts3("Source points")),
                    ("radius", n("units")),
                    ("layers", strs("layer codes")),
                    ("stroke", int("same stroke = one undo step")),
                ],
                &["radius"],
            ),
        ),
        (
            "foliage",
            "The plants brush. op paint lays `models` in a circle of `radius` units (default 384) round `center`: density (default 0.1), spacing = least distance between them in units (default 120), scale [min, max] (default 0.85..1.2), lean = tilt to the slope. op erase takes away those models (or any prop with erase_any) in the circle. Strokes with one stroke id are one undo step.",
            obj(
                vec![
                    ("op", en(&["paint", "erase"], "what to do")),
                    ("center", v3("Source point")),
                    ("models", strs("model paths")),
                    ("radius", n("units, default 384")),
                    ("density", n("default 0.1")),
                    ("spacing", n("least distance between plants, units")),
                    ("scale", nums(2, "[min, max] model scale")),
                    ("lean", b("tilt to the slope")),
                    ("erase_any", b("erase: any prop")),
                    ("seed", int("random seed")),
                    ("stroke", int("same stroke = one undo step")),
                ],
                &["op", "center"],
            ),
        ),
        // ------------------------------------------------------------------ brushes (blocks)
        (
            "brush",
            "Brushes (solid blocks). Ids here are brush (solid) ids, not entity ids: find them with op=info (the selected brushes), op=select with `at`/`ray`, `raycast`, or the `ids` that ops return. Most ops act on the selected brushes (`ids` on move/rotate only checks they are still selected), are one undo step and return the selection info. \
Selection: select (brush id, or at = Source point -> smallest brush round it, or ray = [ox, oy, oz, dx, dy, dz]; or ids = brush ids to select directly; add / remove / toggle; structure = the whole touching structure, reach; exact = do not widen to groups), clear, grow / shrink (structure reach), split (brush: drop it and what hangs only on it), select_named (name: a brush selection the person saved), info (selection: ids, bounds, materials, owners, holes, gaps, problems). \
Make: box (lo, hi corners; material, default stone; shape block|wedge|cylinder|spike, sides; detail default true = func_detail, false = world brush that seals) -> created; outline (from = 3+ corner points, dist = height, or thickness off a face with normal) -> created; round (lo, hi; shape pipe|dome; sides, rings, wall thickness, arc degrees, dist height). \
Move and shape: move (delta), rotate (deg about z, pivot), transform (r 3x3 matrix, t), lock = texture lock (default true), duplicate (delta, default beside), delete (on=false keeps the things standing on them), ground (set the selection down), stretch (side 0..5 = -x +x -y +y -z +z, dist), stretch_box (lo, hi new bounds), resize (brush, size [w, d, h]), resize_all (size), height (brush, dist), face_move (brush, side or normal, dist along the outward normal), corners_move (brush, from, to point lists), clip (lo, hi line ends, normal, deg; keep both|left|right), bevel (brush, from = the edge's two ends, dist, sides = segments), hollow (dist = wall thickness), merge, subtract (brush = the cutter), join / reach (butt the last picked against the rest), close_gap (brush), to_world, tie (class = brush entity class, e.g. func_door, trigger_multiple). \
Openings: cut_add (brush, normal of the face, lo, hi on it; shape rect|arch|circle|oval), cut_move (side = opening number, delta [along, up, 0]), cut_size (side, size [w, h, above bottom]), cut_fill (side), shape_cut (brush, normal, from = outline corners; shape hole|keep; dist = depth), tunnel (brush, normal, t = point on the face, class door|window|arch|gate|hatch|roof, size, shape arch, on = with a door leaf), tunnel_move, hole_move / hole_fill / hole_size (brush, side, t / size), model_cut (ids = [model entity]), model_hole (ids = [model entity]: report only). \
Less common: figure / figure_edit (fig) and lettering / lettering_edit (txt) make or remake shaped blocks and cut text from recipe strings; round_edit / outline_edit (dist, sides, rings, wall, arc / from) change a pipe, dome or outline block; face_toward = face_move with the side picked by normal; edge_strip (side = edge index, size [width, height, shift], material): a strip along an edge; turn_step (deg 1..90): the rotation step; split_mode / take_along (on): click modes; cutter_swap / join_swap (brush): which selected brush cuts or gives way. \
Read: text (brush: its VMF text and owner entity), corners (brush: corners and edges). View: hide (ids), show (ids), show_all.",
            obj(
                vec![
                    (
                        "op",
                        en(
                            &[
                                "select", "clear", "grow", "shrink", "split_mode", "split", "take_along", "select_named", "info", "box", "outline", "round",
                                "figure", "figure_edit", "lettering", "lettering_edit", "round_edit", "outline_edit", "move", "rotate", "transform", "turn_step", "duplicate",
                                "delete", "ground", "stretch", "stretch_box", "resize", "resize_all", "height", "face_move", "face_toward", "corners_move", "close_gap", "clip",
                                "bevel", "hollow", "merge", "subtract", "cutter_swap", "join", "reach", "join_swap", "edge_strip", "to_world", "tie", "cut_add", "cut_move",
                                "cut_fill", "cut_size", "shape_cut", "tunnel", "tunnel_move", "hole_move", "hole_fill", "hole_size", "model_cut", "model_hole", "text", "corners",
                                "hide", "show", "show_all",
                            ],
                            "what to do",
                        ),
                    ),
                    ("brush", int("brush (solid) id")),
                    ("ids", ints("brush ids (model_cut: [the model entity id])")),
                    ("ray", nums(6, "pick ray [ox, oy, oz, dx, dy, dz], Source")),
                    ("at", v3("Source point: the smallest brush round it")),
                    ("add", b("add to the selection")),
                    ("remove", b("remove from the selection")),
                    ("toggle", b("toggle")),
                    ("exact", b("do not widen to groups")),
                    ("structure", b("select the whole touching structure")),
                    ("reach", int("structure reach step")),
                    ("delta", v3("Source offset (cut_move / tunnel_move: [along, up, 0])")),
                    ("deg", n("degrees (rotate about z; clip tilt; turn_step 1..90)")),
                    ("pivot", v3("Source point")),
                    ("r", json!({"type": "array", "items": nums(3, "row"), "minItems": 3, "maxItems": 3, "description": "3x3 rotation matrix rows"})),
                    ("t", v3("translation, or a point on a face (tunnel, hole_fill)")),
                    ("lock", b("texture lock, default true")),
                    ("on", b("switch; delete: false keeps the things on the blocks; tunnel: with a door leaf")),
                    ("name", s("select_named: saved selection name")),
                    ("lo", v3("Source corner (box, round, cut_add, stretch_box; clip: line start)")),
                    ("hi", v3("Source corner (clip: line end)")),
                    ("material", s("material path, e.g. STONE/STONEWALL006A")),
                    ("detail", b("box: func_detail (default true) or a sealing world brush")),
                    ("shape", s("box: block|wedge|cylinder|spike; round: pipe|dome; cut_add: rect|arch|circle|oval; shape_cut: hole|keep; tunnel: arch")),
                    ("sides", int("cylinder / round sides; bevel segments")),
                    ("side", int("face index 0..5 (stretch: -x +x -y +y -z +z) or opening number")),
                    ("dist", n("units: height, depth, distance or thickness")),
                    ("normal", v3("outward face normal")),
                    ("from", pts3("Source points")),
                    ("to", pts3("Source points, pairwise with from")),
                    ("class", s("tie: brush entity class; tunnel: door|window|arch|gate|hatch|roof")),
                    ("size", v3("[width, height or depth, height] units")),
                    ("ask", b("delete: ask first when things stand inside")),
                    ("keep", en(&["both", "left", "right"], "clip: what to keep")),
                    ("rings", int("dome rings")),
                    ("wall", n("round: wall thickness, 0 = solid")),
                    ("arc", int("pipe: degrees of the circle")),
                    ("fig", s("figure recipe string as brush info gives it")),
                    ("txt", s("lettering recipe string")),
                ],
                &["op"],
            ),
        ),
        (
            "face",
            "Faces of brushes and their textures. A face is [brush id, side index]. op select (brush + side, or ray; add toggles it into the selection), clear, info (the selected faces' material and mapping), pick (brush + side or ray: copy that face's material and scale onto the selected faces), material (material: on the selected faces, or every side of the selected brushes when no face is selected), set (shift_u, shift_v, scale_u, scale_v, rot: absolute values), nudge (the same as additions; grow multiplies the scale; frac shifts in parts of the texture size), fit, align (mode world|face), justify (h left|center|right, v top|center|bottom), reset, wrap, replace_all (from_mat -> material on every face of the map), count (material: faces using it), material_info (material). Changes are one undo step each, or per stroke.",
            obj(
                vec![
                    (
                        "op",
                        en(
                            &["select", "clear", "info", "pick", "material", "set", "nudge", "fit", "align", "justify", "reset", "wrap", "replace_all", "count", "material_info"],
                            "what to do",
                        ),
                    ),
                    ("brush", int("brush (solid) id")),
                    ("side", int("side index in the brush")),
                    ("ray", nums(6, "pick ray [ox, oy, oz, dx, dy, dz], Source")),
                    ("add", b("toggle into the selection")),
                    ("material", s("material path without materials/ and .vmt")),
                    ("shift_u", n("texture shift, texels")),
                    ("shift_v", n("texture shift, texels")),
                    ("scale_u", n("texture scale (0.25 is usual)")),
                    ("scale_v", n("texture scale")),
                    ("rot", n("texture rotation, degrees")),
                    ("mode", en(&["world", "face"], "align mode")),
                    ("h", en(&["left", "center", "right"], "justify across")),
                    ("v", en(&["top", "center", "bottom"], "justify up")),
                    ("stroke", stroke()),
                    ("on", b("wrap: on or off")),
                    ("grow", n("nudge: scale multiplier")),
                    ("frac", nums(2, "nudge: shift in parts of the texture's width and height")),
                    ("from_mat", s("replace_all: material that goes away")),
                ],
                &["op"],
            ),
        ),
        (
            "tone",
            "Brightness and colour of brush faces (the selected faces, or every side of the selected brushes): the editor makes tinted copies of the materials. op set (light -50..50, contrast -50..50, saturation -100..100, hue 0..345 degrees, tint 0..100; steps of 5, hue 15; fields left out stay), reset, everywhere (the same tone on every face of the map using `material`), info. One undo step, or per stroke.",
            obj(
                vec![
                    ("op", en(&["set", "reset", "everywhere", "info"], "what to do")),
                    ("light", json!({"type": "integer", "minimum": -50, "maximum": 50})),
                    ("contrast", json!({"type": "integer", "minimum": -50, "maximum": 50})),
                    ("saturation", json!({"type": "integer", "minimum": -100, "maximum": 100})),
                    ("hue", json!({"type": "integer", "minimum": 0, "maximum": 359, "description": "degrees, used when tint > 0"})),
                    ("tint", json!({"type": "integer", "minimum": 0, "maximum": 100})),
                    ("stroke", stroke()),
                    ("material", s("everywhere: the material")),
                ],
                &["op"],
            ),
        ),
        (
            "decal",
            "Decals on brush faces (info_overlay). op place: shoot the ray from/dir and lay `material` where it hits, size = [half width, half height] units, angle degrees -> the new overlay id; shape {overlay, size, angle, material, stroke}: change one; reattach {overlay}: lay it again on the faces under it; info (overlay optional): overlays with material, origin, normal, size and whether their faces were lost; materials (query): decal materials found.",
            obj(
                vec![
                    ("op", en(&["place", "shape", "reattach", "info", "materials"], "what to do")),
                    ("overlay", int("overlay entity id")),
                    ("material", s("decal material")),
                    ("from", v3("ray start, Source")),
                    ("dir", v3("ray direction")),
                    ("size", nums(2, "[half width, half height] units")),
                    ("angle", n("degrees")),
                    ("stroke", stroke()),
                    ("query", s("material search text")),
                ],
                &["op"],
            ),
        ),
        (
            "cover",
            "Lay slabs on top of the selected brushes (a cap, coping or roof). op check: what it would give; make: lay them as one undo step (replace takes away slabs already there); material {name}: the window's material, none for the block's own. opts: {over = reach past the edges 0..256, h = straight height 1..1024, top = flat|bevel|gable|tent, rise = sloped height 1..512, mat}, units; the saved settings where left out. ring = round a hollow outline.",
            obj(
                vec![
                    ("op", en(&["check", "make", "material"], "what to do")),
                    (
                        "opts",
                        obj(
                            vec![
                                ("over", n("units past the edges")),
                                ("h", n("straight part height, units")),
                                ("top", en(&["flat", "bevel", "gable", "tent"], "top shape")),
                                ("rise", n("sloped part height, units")),
                                ("mat", s("material; empty = the block's own")),
                            ],
                            &[],
                        ),
                    ),
                    ("ring", b("round a hollow outline")),
                    ("replace", b("make: replace existing slabs")),
                    ("name", s("material: material name")),
                ],
                &["op"],
            ),
        ),
        (
            "taper",
            "Draw the selected brushes in toward the top (or the bottom). op check: what it would give; make: do it as one undo step. opts: {inset = units on every side (below zero the top grows), split = separate along / across insets, along, across, down = the bottom is drawn in}; the saved settings where left out.",
            obj(
                vec![
                    ("op", en(&["check", "make"], "what to do")),
                    (
                        "opts",
                        obj(
                            vec![
                                ("inset", n("units, -512..512")),
                                ("split", b("separate insets")),
                                ("along", n("units along the length")),
                                ("across", n("units across")),
                                ("down", b("draw in the bottom instead")),
                            ],
                            &[],
                        ),
                    ),
                ],
                &["op"],
            ),
        ),
        (
            "shape",
            "Things laid along points: water (a river or lake), flat (a levelled ground patch), road, fence, plants (an outline to fill with plants). op make: build one from pts = [[x, y, z] or [x, y, z, width]...] Source, with what, closed, width, depth, bank (0..2), level, mat / edge (road surface and edge by index), part + material (a part's own material: road, edge) -> record id; one undo step. op set: change the selected one (width, depth, bank, level, mat, edge, part + material; rec = its record id to be sure); band_add / band_set / band_del (roads: strips along the edge; left, band index, width, rise, material); delete: the selected one; probe (at = [[x, y]...]): ground height, water top and inside-ness at points; info.",
            obj(
                vec![
                    ("op", en(&["make", "set", "band_add", "band_set", "band_del", "delete", "probe", "info", "cancel"], "what to do")),
                    ("what", en(&["water", "flat", "fence", "plants", "road"], "kind")),
                    (
                        "pts",
                        json!({"type": "array", "items": {"type": "array", "items": {"type": "number"}, "minItems": 3, "maxItems": 4}, "description": "Source [x, y, z] or [x, y, z, width]"}),
                    ),
                    ("closed", b("closed outline")),
                    ("width", n("units")),
                    ("depth", n("water depth, units")),
                    ("bank", int("bank shape 0..2")),
                    ("level", n("water or flat level, Source z")),
                    ("mat", int("road surface index")),
                    ("edge", int("road edge index")),
                    ("part", en(&["road", "edge"], "part whose material changes")),
                    ("material", s("material; empty = the ready one")),
                    ("at", pts2("probe points, Source [x, y]")),
                    ("rec", int("record id of the selected body")),
                    ("left", b("band on the left side")),
                    ("band", int("band index")),
                    ("rise", n("band rise, units")),
                ],
                &["op"],
            ),
        ),
        (
            "water",
            "Water brushes. op select {brush: a water brush id}: select its body; level {level: new top, Source z}; size {size: [width x, length y] units, one-piece box only}; create {rect: Source [x0, y0, x1, y1], level: top z, depth} -> created brush id; material {material: the one water material of the whole map}; info. Changes are one undo step, or per stroke.",
            obj(
                vec![
                    ("op", en(&["select", "level", "size", "create", "material", "info"], "what to do")),
                    ("brush", int("water brush id")),
                    ("level", n("Source z of the top")),
                    ("rect", nums(4, "Source [x0, y0, x1, y1]")),
                    ("depth", n("units")),
                    ("size", nums(2, "[width, length] units")),
                    ("stroke", stroke()),
                    ("material", s("water material")),
                ],
                &["op"],
            ),
        ),
        (
            "disp",
            "Ground (displacements). faces = [[brush id, side index]...], default the faces selected with the faces tool. op info: those faces, how many are ground already, how many can become ground, the squares they would make and why the others are refused; power {power 2..4}: the density used by later make and new; make {faces, power}: turn the faces into flat ground (one big face of a block is cut into squares of at most 512 units) and select the new ground faces; remove {faces}: take the ground off those faces; sew {faces}: move the border points of that ground onto the ground around it; new {rect = Source [x0, y0, x1, y1], at = Source z of the area}: new ground whose edges meet the ground around it, refused where ground already lies near that height; replace {rect, at}: reshape the ground already inside rect to the shape new ground would get there, border points kept; path_apply {points = [[x, y]...], at least two; width 48..512}: a path pressed into the ground and painted along the points; ramp_apply {points = its two ends; width 64..1024}: an even slope between the ground heights at the ends; stamp_apply {pos, kind hill|mound|pit|crater|ditch, size = radius 16..4096, turn degrees, strength 1..100}. path, ramp and stamp points must lie over ground; what they leave out keeps the tool's last value; they return `steps`, the undo steps added. seams {rect}: the points that ground squares inside rect share, with the largest height gap and normal angle there (reads only). palette: this map's ground paint palette (blend materials with their two textures, the textures); paint_add {material}: add that material's texture to the palette (kept in the map, one undo step) and take it as the paint. shapes / path: counts of the ramps, stamps and paths laid so far and the last one's result. Every other change is one undo step.",
            obj(
                vec![
                    (
                        "op",
                        en(
                            &[
                                "info", "power", "make", "remove", "sew", "new", "replace", "path_apply", "ramp_apply", "stamp_apply", "seams", "palette", "paint_add",
                                "shapes", "path",
                            ],
                            "what to do",
                        ),
                    ),
                    ("power", int("power: density 2..4 for later make / new; make: this make only")),
                    (
                        "faces",
                        json!({"type": "array", "items": {"type": "array", "items": {"type": "integer", "minimum": 0}, "minItems": 2, "maxItems": 2}, "description": "[brush id, side index] pairs; omitted = the faces selected with the faces tool"}),
                    ),
                    ("rect", nums(4, "new / replace / seams: Source [x0, y0, x1, y1]")),
                    ("at", n("new / replace: Source z of the area, the height the ground there is taken at")),
                    ("points", pts2("path_apply: Source [x, y] points along the path; ramp_apply: its two ends")),
                    ("width", n("path_apply 48..512, ramp_apply 64..1024 units")),
                    ("kind", en(&["hill", "mound", "pit", "crater", "ditch"], "stamp_apply: shape")),
                    ("pos", v2("stamp_apply: Source [x, y] centre")),
                    ("size", n("stamp_apply: radius, 16..4096 units")),
                    ("turn", n("stamp_apply: turn, degrees")),
                    ("strength", n("stamp_apply: height strength, 1..100")),
                    ("material", s("paint_add: material path without materials/ and .vmt; it needs a picture to paint with")),
                ],
                &["op"],
            ),
        ),
        (
            "ground_sel",
            "The ground as one thing. op must be given. info; select {brush: a ground brush id, add} or {all: true}; clear; material {ground = grass|dirt|mud|sand|rock|snow, or material; painted = also the painted squares}: one material on the selected ground; scale {scale: texture scale, 0.25 usual}; delete: delete the selected ground; lay {ground or material}: lay flat ground where the plan finds none; size {lo, hi = [x, y] corners, or size = [east-west, north-south] units about its middle; drop = remove what stands on ground that goes}; add {place east|west|north|south|below|above|at, size, rise, at, ground or material; dry = only where it would go}; link {tier}: link to another tier's sky box. Changes are one undo step.",
            obj(
                vec![
                    ("op", en(&["info", "select", "clear", "material", "scale", "delete", "lay", "size", "add", "link"], "what to do")),
                    ("brush", int("ground brush id")),
                    ("all", b("select all ground")),
                    ("add", b("add to the selection")),
                    ("material", s("material")),
                    ("ground", en(&["grass", "dirt", "mud", "sand", "rock", "snow"], "ready ground")),
                    ("painted", b("also painted squares")),
                    ("scale", n("texture scale")),
                    ("lo", v2("Source [x, y]")),
                    ("hi", v2("Source [x, y]")),
                    ("size", v2("units")),
                    ("drop", b("remove what stands on ground that goes")),
                    ("place", en(&["east", "west", "north", "south", "below", "above", "at"], "where new ground goes")),
                    ("rise", n("units higher than the ground it joins; at: top height")),
                    ("at", v2("Source [x, y] corner")),
                    ("dry", b("only report")),
                    ("tier", int("sky box of the tier")),
                ],
                &["op"],
            ),
        ),
        (
            "heightmap",
            "Relief from a height picture. op must be given. info / show: state, the ground area and its max height (`on` opens or closes the window); load {path}: read a picture, an image file in the editor's maps folder, the open map's folder or the assistant folder; set {preset low|mid|high or height units, smooth none|some|much}; create: lay the picture over the ground squares, one undo step; sample {at = [[x, y]...]}: values at Source points.",
            obj(
                vec![
                    ("op", en(&["info", "show", "load", "set", "create", "sample"], "what to do")),
                    ("on", b("show: open or close the window")),
                    ("path", s("load: image file in the editor's maps folder, the open map's folder or the assistant folder; other paths are refused")),
                    ("height", n("mountain height, units")),
                    ("preset", en(&["low", "mid", "high"], "height preset")),
                    ("smooth", en(&["none", "some", "much"], "smoothing")),
                    ("at", pts2("sample: Source [x, y] points")),
                ],
                &["op"],
            ),
        ),
        (
            "bounds",
            "World bounds: the playable box (the sky box round the map) against the engine's limit. No fields: its state. lo / hi = new [x, y] corners, top = new inside height of the sky; one undo step (or per stroke). show opens or closes the window.",
            obj(
                vec![
                    ("show", b("open or close the window")),
                    ("lo", v2("Source [x, y]")),
                    ("hi", v2("Source [x, y]")),
                    ("top", n("Source z of the sky's inside top")),
                    ("stroke", stroke()),
                ],
                &[],
            ),
        ),
        (
            "world",
            "Weather and the map-wide entities. op info; set {part, keys}: keyvalues of a part's entity (moon = light_environment, fog = env_fog_controller, disc = env_sun, shadow = shadow_control, eye = env_tonemap_controller, tint = color_correction, sky3d = sky_camera, sound = env_soundscape); moon {height, bearing: degrees}; preset {preset: day, dusk, moon_night, misty_morning, storm, dead_night, grey_day or from_file}: weather; fog_preset {preset}: only its fog; add {part; file for tint}: add a missing part; sky_fog {on}: fog in the 3D sky; skies: sky names available; sky {sky}: set the skyname; overview {on}. Sound zones: zones / holes {on}, zone_pick {at, flat}, zone_add {at, flat, scape, radius}, zone_kind {id, scape}, zone_radius {id, radius, -1 = as far as seen}, zone_remove {id}, listen {scape}. Changes are one undo step, or per stroke.",
            obj(
                vec![
                    (
                        "op",
                        en(
                            &[
                                "info", "set", "moon", "preset", "fog_preset", "add", "sky_fog", "skies", "sky", "overview", "zones", "holes", "zone_pick", "zone_add",
                                "zone_kind", "zone_radius", "zone_remove", "listen",
                            ],
                            "what to do",
                        ),
                    ),
                    ("part", en(&["moon", "fog", "disc", "shadow", "eye", "tint", "sky3d", "sound"], "map-wide part")),
                    ("keys", json!({"type": "object", "additionalProperties": {"type": "string"}, "description": "keyvalues"})),
                    ("height", n("moon height above the horizon, degrees")),
                    ("bearing", n("moon compass bearing, degrees")),
                    ("preset", s("weather preset code")),
                    ("on", b("switch")),
                    ("sky", s("skyname")),
                    ("file", s("tint: colour table .raw")),
                    ("id", int("env_soundscape entity id")),
                    ("at", v3("Source point")),
                    ("flat", b("only x and y count")),
                    ("scape", s("soundscape name")),
                    ("radius", n("units, -1 = as far as seen")),
                    ("stroke", stroke()),
                ],
                &["op"],
            ),
        ),
        (
            "cordon",
            "Build areas (Hammer cordons): with the main switch on, a build keeps only what is inside the switched-on areas, sealed with sky. op info; add {lo, hi, name}; set / move {index, box, lo, hi, on}: a box of an area (set without index changes the first, making one when there is none); on / off: the main switch; area {index, on}: one area's switch; rename {index, name}; remove {index}; clear; show {index, box}: fly to it; choose {index}; edit {on}: handles in the view. Each change is one undo step.",
            obj(
                vec![
                    ("op", en(&["info", "add", "set", "move", "on", "off", "area", "rename", "remove", "clear", "show", "choose", "edit"], "what to do")),
                    ("index", int("area, from 0")),
                    ("box", int("box of the area, from 0")),
                    ("lo", v3("Source corner")),
                    ("hi", v3("Source corner")),
                    ("on", b("switch")),
                    ("name", s("area name")),
                ],
                &["op"],
            ),
        ),
        (
            "house",
            "Building tools («Строить»): walls, rooms, floors, roofs, stairs, ramps, fences, towers, whole houses, and their openings. Points a, b, at are Source [x, y]; base, top, z are Source z; the other lengths are units. What a request leaves out comes from the tool card (settings, info). A part stands on the ground under it, or on the working level (settings level) where something is under it there; base overrides both. Every op that builds or changes takes dry=true (only counts brushes and sides, changes nothing) and otherwise is one undo step; wall / arch return ent, edit returns the part's new ent, the others ents = the new part entity ids. op wall / arch {a, b; base, top, height, thick, sink, out / inn / edge materials, crenel, upper, plinth, plinth_h, plinth_out; arch: w = pier width}; room {a, b = opposite corners of the wall centrelines; base, top, height, thick, sink, floor, ceiling, upper, crenel, plinth, plinth_h, plinth_out; materials from the card}; house {a = centre, size s|m|l, rooms (1 to 4 by size), turn quarter turns, kind = roof gable|hip|shed|flat, leaf}: rooms with doors, windows and a roof; slab {kind floor|ceiling, at = point inside closed built walls, or inside walls built by hand (blocks / add / skip, z), or a and b with base, top, height, upper}; slab {kind found, a, b, h}: a foundation; roof {at = point inside closed walls (built, or by hand as for slab), kind, idx = edge the ridge runs along or a shed's low eave, by = pitch degrees, w = overhang, floor = close the gable ends}; stair {a = foot, b = top end, w, h = rise; without h it ends on a door sill on its way}; ramp {a, b, w, h = rise}; fence {a, b, h, kind rail|stake}; tower {a = centre, w = outer radius, kind round|oct|square, thick, base, top, height, sink, floor, ceiling, upper, crenel, plinth, plinth_h, plinth_out}; opening {ent = wall, kind door|window|arch|gate, u = centre, units along the wall from its a, w, h, z0 = sill above the wall's base, arch, leaf = door or window model, which sets the size}; move_opening {ent, idx, u}; remove_opening {ent, idx}; gate {ent = fence, u, w}; remove_gate {ent, idx}; hole {ent = floor or ceiling, at, w, h}; move_hole {ent, idx, at}; remove_hole {ent, idx}; ladder_hatch {ent = ceiling, at, w, h, z0 = Source z of the ladder's foot, default the floor below}; roof_hole {ent = roof, kind window|hatch|dormer, at, w, h}; move_roof_hole {ent, idx, at}; remove_roof_hole {ent, idx}; drop_roof_holes {ent}: remove the roof's holes that no longer fit; move_wall {ent, by = units along the wall's left normal, sink}: the room's walls ending on it, its floors, ceilings and plinth follow; copy_house {ent = any part of a house, a = centre of the copy, turn}; edit {ent, room, set, sink}: change a built part, room = its whole room; delete {ent, room}: remove a part or its whole room (no dry). settings {kind, height, thick, sink, out, inn, edge, floor, ceiling, plinth, plinth_h, plinth_out, plinth_own, level, clear_level}: change the card for later requests, returns it; height and thick are kept per tool kind, so give kind with them or pass them in each building request. info: every built part (ent, kind, geometry, wall openings `ops`, slab holes, roof holes) and the card.",
            obj(
                vec![
                    (
                        "op",
                        en(
                            &[
                                "info", "settings", "wall", "arch", "room", "house", "slab", "roof", "stair", "ramp", "fence", "tower", "opening", "move_opening",
                                "remove_opening", "gate", "remove_gate", "hole", "move_hole", "remove_hole", "ladder_hatch", "roof_hole", "move_roof_hole", "remove_roof_hole",
                                "drop_roof_holes", "move_wall", "copy_house", "edit", "delete",
                            ],
                            "what to do",
                        ),
                    ),
                    ("a", v2("Source [x, y]: start, corner or centre")),
                    ("b", v2("Source [x, y]: end or opposite corner")),
                    ("base", n("Source z the part stands on (floor level), instead of the ground or the working level")),
                    ("top", n("Source z of the wall tops")),
                    ("height", n("wall height above base, units")),
                    ("thick", n("wall thickness, units")),
                    ("sink", n("units the walls' foot goes into the ground")),
                    ("out", s("wall / arch / settings: outer side material")),
                    ("inn", s("wall / arch / settings: inner side material")),
                    ("edge", s("wall / arch / settings: end and top material")),
                    ("level", n("settings: working level, Source z: parts stand on it where something is under it")),
                    ("clear_level", b("settings: drop the working level")),
                    ("plinth", b("on a stone plinth")),
                    ("plinth_h", n("plinth height, units")),
                    ("plinth_out", b("plinth stands out past the walls")),
                    ("plinth_own", b("settings: plinth in the card's own stone, not the walls' outer material")),
                    ("ent", int("built part entity id, as info lists them")),
                    ("dry", b("only count, change nothing")),
                    (
                        "kind",
                        s(
                            "slab: floor|ceiling|found; roof and house: gable|hip|shed|flat; opening: door|window|arch|gate; fence: rail|stake; tower: round|oct|square; roof_hole: window|hatch|dormer; settings: the card's tool, wall|room|floor|ceiling|opening|roof|stairs|fence|found|tower|ramp|arch|house",
                        ),
                    ),
                    ("at", v2("Source [x, y]: point inside a room (slab, roof) or where a hole goes")),
                    ("by", n("move_wall: units along the wall's left normal; roof: pitch, degrees")),
                    ("floor", b("room / tower / settings: with a floor; roof: close the gable ends")),
                    ("ceiling", b("room / tower / settings: with a ceiling")),
                    ("upper", b("stands on a storey below: no foot into the ground; default: whether the working level holds it")),
                    ("idx", int("index of the opening, gate or hole in its part, as info lists them; roof: ridge or eave edge")),
                    ("u", n("units along the wall or fence from its a to the opening's or gate's centre")),
                    ("w", n("width, units; tower: outer radius; arch: pier width; roof: overhang")),
                    ("h", n("height, units; stair / ramp: rise; slab found: foundation height")),
                    ("z0", n("opening: sill, units above the wall's base; ladder_hatch: Source z of the ladder's foot")),
                    ("arch", b("opening: arched top")),
                    ("leaf", b("opening / house: with a door or window model; the opening takes its size")),
                    ("room", b("edit / delete: the whole room of the part")),
                    (
                        "set",
                        obj(
                            vec![
                                ("a", v2("new start, Source [x, y]")),
                                ("b", v2("new end, Source [x, y]")),
                                ("height", n("units")),
                                ("thick", n("units")),
                                ("mats", json!({"type": "object", "additionalProperties": {"type": "string"}, "description": "material by slot: out, in, edge, floor, ceil, roof, under, stone, stone_top"})),
                                ("shape", en(&["gable", "hip", "shed", "flat"], "roof shape")),
                                ("pitch", n("roof pitch, degrees")),
                                ("over", n("roof overhang, units")),
                                ("gables", b("roof: close the gable ends")),
                                ("attic", en(&["", "shut", "open"], "under the roof: attic, shut, open to the roof")),
                                ("width", n("stair or ramp width, units")),
                                ("rise", n("stair or ramp rise, units")),
                                ("fence", en(&["rail", "stake"], "fence kind")),
                                ("fence_h", n("fence height, units")),
                                ("found_h", n("foundation height, units")),
                                ("crenel", n("battlement height, 0 takes them off")),
                                ("radius", n("tower outer radius, with room")),
                                ("sides", int("tower sides, with room")),
                            ],
                            &[],
                        ),
                    ),
                    ("crenel", n("battlement height, units, 0 = none")),
                    ("size", en(&["s", "m", "l"], "house: size")),
                    ("rooms", int("house: rooms, 1 to 4 by size")),
                    ("turn", int("house / copy_house: quarter turns")),
                    ("blocks", ints("slab / roof over walls built by hand: only these brush ids are the walls")),
                    ("add", ints("slab / roof by hand: brush ids taken as walls too")),
                    ("skip", ints("slab / roof by hand: brush ids not taken as walls")),
                    ("z", n("slab / roof by hand: Source z the walls are traced at")),
                ],
                &["op"],
            ),
        ),
        (
            "mech",
            "Mechanisms and map logic (ent = entity id). op make {kind slide|swing|button|mover, ids = brush ids or the selection, or lo/hi for a new block}; zone {lo, hi, once}: a trigger zone; link {from, event, to, more, input, delay seconds}: when event of from happens, input goes to to; unlink {from, index}; links {ent}: its rows in words; broken: rows leading nowhere; rename {ent, name}; hinge {ent, at 0..4}; axis {ent, axis x|y|z}; preview {ent}: play the motion in the view; select {ent, focus}; owner {brush}: the entity a brush belongs to; zone_kind {ent, kind tell|hurt|push|carry}; restore {ent, mode never|after|button, secs}; start_off {ent, off}; pair / pair_kind {ent, swing}: double doors; count / counts {ent, sources, all, n, act, reset, remove}; keys {sets = [[id, {key: value}]...]}: keyvalues of several things as one step; sets / set_make {set, name, side, shown, ents, brushes} / set_start {set, shown} / set_view {set, side}: swappable sets; rope {pts, kind rope|wire|chain|cable, on, material} / rope_set {id, slack, width, kind, wind, material} / rope_points {id, pts, on} / rope_draft {material} / ropes; ladder {a, top, normal} / ladder_plan; clip {all, ids, material}: invisible wall; look {material}; side_mats {ids}; model_door {ent, side 0 left 1 right} / model_door_hinge {ent, side}. Changes are one undo step.",
            obj(
                vec![
                    (
                        "op",
                        en(
                            &[
                                "make", "zone", "link", "unlink", "links", "broken", "rename", "hinge", "axis", "preview", "select", "owner", "zone_kind", "restore", "start_off",
                                "pair", "pair_kind", "count", "counts", "keys", "sets", "set_make", "set_start", "set_view", "rope", "rope_set", "rope_points", "rope_draft",
                                "ropes", "ladder", "ladder_plan", "clip", "look", "side_mats", "model_door", "model_door_hinge",
                            ],
                            "what to do",
                        ),
                    ),
                    ("kind", s("make: slide|swing|button|mover; zone_kind: tell|hurt|push|carry; rope: rope|wire|chain|cable")),
                    ("ids", ints("brush ids")),
                    ("lo", v3("Source corner")),
                    ("hi", v3("Source corner")),
                    ("once", b("zone works one time")),
                    ("from", int("entity id the row starts from")),
                    ("event", s("output event")),
                    ("to", int("target entity id")),
                    ("more", ints("more target entity ids")),
                    ("input", s("input name")),
                    ("delay", n("seconds")),
                    ("index", int("row index")),
                    ("ent", int("entity id")),
                    ("name", s("plain name")),
                    ("at", int("hinge place 0..4")),
                    ("axis", en(&["x", "y", "z"], "turn axis")),
                    ("focus", b("turn the camera to it")),
                    ("brush", int("brush (solid) id")),
                    ("mode", en(&["never", "after", "button"], "restore mode")),
                    ("secs", n("seconds")),
                    ("off", b("off at the start")),
                    ("swing", b("leaves swing apart (else slide)")),
                    ("sources", ints("button entity ids")),
                    ("all", b("count: all sources; clip: NPCs too")),
                    ("n", int("presses")),
                    ("act", s("action")),
                    ("reset", n("seconds")),
                    ("remove", b("take the counter away")),
                    ("sets", json!({"type": "array", "items": {"type": "array"}, "description": "keys: [[entity id, {key: value or null}]...]; for op sets leave out"})),
                    ("set", s("set name")),
                    ("side", int("set: 1 the set, 0 what replaces it; model_door: 0 left, 1 right")),
                    ("shown", b("seen at the start")),
                    ("ents", ints("entity ids")),
                    ("brushes", ints("brush ids")),
                    ("pts", pts3("Source points")),
                    ("on", json!({"type": "array", "items": {"type": ["integer", "null"]}, "description": "rope: entity each point is put on, or null"})),
                    ("material", s("material")),
                    ("id", int("rope node entity id")),
                    ("slack", n("units")),
                    ("width", n("units")),
                    ("wind", b("sways in the wind")),
                    ("a", v3("ladder foot, Source")),
                    ("top", n("ladder top, Source z")),
                    ("normal", v3("wall face normal")),
                ],
                &["op"],
            ),
        ),
        (
            "game",
            "Game objects. op zone {kind hurt|push|teleport|hint or any brush `class`, lo, hi Source corners (each side at least 8), yaw degrees for push and the teleport exit, text for a hint}: a trigger zone with its parts (teleport exit, hint text) already linked, one undo step -> id, brush, class; mirror {at, normal, w, h} / mirror_size {brush, w, h} / mirrors; screen {at, normal, w} / screen_camera {brush, at, normal} / camera_here {camera} / camera_look {camera} / camera_fov {camera, fov} / screen_size {brush, w} / screen_material {brush, material} / screen_one_camera {brush} / screen_select {brush} / screens: in-game monitors and their cameras; fgd {class}: the game's description of a class (keys, choices, flags), or {query}: classes found. Nothing here starts the game.",
            obj(
                vec![
                    (
                        "op",
                        en(
                            &[
                                "zone", "mirror", "mirror_size", "mirrors", "screen", "screen_camera", "camera_here", "camera_look", "camera_fov", "screen_size",
                                "screen_material", "screen_one_camera", "screen_select", "screens", "fgd",
                            ],
                            "what to do",
                        ),
                    ),
                    ("kind", en(&["hurt", "push", "teleport", "hint"], "zone kind")),
                    ("class", s("zone: brush class; fgd: class name")),
                    ("lo", v3("Source corner")),
                    ("hi", v3("Source corner")),
                    ("yaw", n("degrees")),
                    ("text", s("hint text")),
                    ("at", v3("Source point on the wall")),
                    ("normal", v3("wall's outward normal")),
                    ("w", n("width, units")),
                    ("h", n("height, units")),
                    ("brush", int("mirror or screen brush id")),
                    ("camera", int("camera entity id")),
                    ("fov", n("degrees")),
                    ("material", s("screen material")),
                    ("query", s("fgd search words")),
                ],
                &["op"],
            ),
        ),
        (
            "prefab",
            "Own prefabs (map pieces the person saved, kept in the editor's data). op list; include {names}: add what the piece's links reach; place {slug, at = Source bottom middle, yaw degrees}: one undo step.",
            obj(
                vec![
                    ("op", en(&["list", "include", "place"], "what to do")),
                    ("names", strs("entity names to include")),
                    ("slug", s("prefab id as list gives it")),
                    ("at", v3("Source bottom middle")),
                    ("yaw", n("degrees")),
                ],
                &["op"],
            ),
        ),
        // ------------------------------------------------------------------ files
        (
            "save_version",
            "Write <name>_v<N>.vmf beside the open map with the next free number; never replaces a file. The map stays open as it was.",
            obj(vec![], &[]),
        ),
        (
            "backups",
            "Copies of the open map: save backups, the autosave, numbered versions and saved variants. op list: newest first, with what restoring each would change (things and brushes added / removed / changed); diff {file}: the same for one; restore {file}: put the map back as it was there, one undo step, nothing written to disk.",
            obj(vec![("op", en(&["list", "diff", "restore"], "what to do")), ("file", s("file or variant name as list gives it"))], &["op"]),
        ),
        (
            "export_vmf",
            "Write point entities (ids) and brushes (brush ids), default the selection, to a VMF of their own; brushes of a brush entity go with its keys. The file goes into the assistant folder and its path is returned.",
            obj(
                vec![
                    ("ids", ints("point entity ids; omitted = the selection")),
                    ("brushes", ints("brush (solid) ids; omitted = the selected brushes")),
                ],
                &[],
            ),
        ),
        (
            "import_vmf",
            "Paste every entity and brush of another VMF into the open map as one undo step, with fresh ids; point entities become one group and everything pasted is selected.",
            obj(vec![("path", s(VMF_PATH))], &["path"]),
        ),
        (
            "open",
            "Open another VMF (path). With unsaved changes the editor asks the person first.",
            obj(vec![("path", s(VMF_PATH))], &["path"]),
        ),
        (
            "new_map",
            "A whole new map from nothing, then opened. name; size small|medium|large|custom (width, length in units); ground grass|dirt|mud|sand|rock|snow|custom (material); time night|dusk|day; relief flat|image; dry only reports what would be made. The map goes into the editor's maps folder under a free name; nothing is overwritten. With unsaved changes in the open map the editor asks the person first.",
            obj(
                vec![
                    ("name", s("map name")),
                    ("size", en(&["small", "medium", "large", "custom"], "map size")),
                    ("width", n("east-west, units")),
                    ("length", n("north-south, units")),
                    ("ground", en(&["grass", "dirt", "mud", "sand", "rock", "snow", "custom"], "ground")),
                    ("material", s("own ground material")),
                    ("time", en(&["night", "dusk", "day"], "time of day")),
                    ("relief", en(&["flat", "image"], "flat, or open the height picture tool")),
                    ("dry", b("only report")),
                ],
                &[],
            ),
        ),
        (
            "app",
            "The program around the map. op state: open map, recent maps, start screen, last save, pending question; open {path}: open a VMF as the window does, with a reason when it cannot; close: close the map and go back to the start screen. With unsaved changes open and close make the editor ask the person first.",
            obj(
                vec![
                    ("op", en(&["state", "open", "close"], "what to do")),
                    ("path", s(VMF_PATH)),
                ],
                &["op"],
            ),
        ),
        (
            "tabs",
            "Tabs of open maps. op state: the tabs with path, title and unsaved state; switch {index or path}: go to a tab.",
            obj(vec![("op", en(&["state", "switch"], "what to do")), ("index", int("tab position")), ("path", s("map file of the tab"))], &["op"]),
        ),
        // ------------------------------------------------------------------ builds, editor
        (
            "compile",
            "Reads the state of a build the person started: progress, stages and the result of the running or last build. op status must be given. Builds are started, planned and cancelled only by the person.",
            obj(vec![("op", en(&["status"], "status"))], &["op"]),
        ),
        ("settings", "Read the editor settings. Reads only.", obj(vec![], &[])),
        (
            "collab",
            "Read the shared-map state. op must be given. status: the connection, the people and what each holds, the change journal; digest: the fingerprint of the map as this editor has it, to compare with the server's.",
            obj(vec![("op", en(&["status", "digest"], "what to do"))], &["op"]),
        ),
        (
            "perf",
            "Frame times (average, 1 % and 0.1 % lows, hitches), process CPU and memory, GPU memory since the last reset. reset=true clears the counters and starts a new measurement.",
            obj(vec![("reset", b("clear the counters"))], &[]),
        ),
    ]
}
