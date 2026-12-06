//! MCP server (stdio, JSON-RPC 2.0, one message per line) that forwards tool calls to a running
//! wfedit's control port on 127.0.0.1. Each tool is one editor command; arguments pass through as is.
//!
//! usage: wfedit-mcp [--port N]   (default: WFEDIT_PORT or 27731)

use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpStream};
use std::time::Duration;

use serde_json::{Value, json};

const PROTOCOL: &str = "2025-06-18";

fn obj(props: Value, required: &[&str]) -> Value {
    json!({"type": "object", "properties": props, "required": required})
}

fn ids() -> Value {
    json!({"type": "array", "items": {"type": "integer"}, "description": "entity ids; omitted = the current selection"})
}

fn strs() -> Value {
    json!({"type": "array", "items": {"type": "string"}})
}

fn v3(desc: &str) -> Value {
    json!({"type": "array", "items": {"type": "number"}, "minItems": 3, "maxItems": 3, "description": desc})
}

/// (command, description, input schema)
fn tools() -> Vec<(&'static str, &'static str, Value)> {
    vec![
        ("status", "Editor state: map, load progress, frame rate, camera, selection, unsaved changes, undo depth, build progress.", obj(json!({}), &[])),
        ("camera", "Move the view. pos = Source x y z, ang = [pitch, yaw] degrees.", obj(json!({"pos": v3("Source position"), "ang": {"type": "array", "items": {"type": "number"}}}), &[])),
        (
            "shot",
            "Render a PNG offscreen from the current view or from pos/ang without moving the view. Set inline=true to get the image back.",
            obj(
                json!({"path": {"type": "string", "description": "absolute .png path in an existing folder"}, "pos": v3("Source position"),
                       "ang": {"type": "array", "items": {"type": "number"}}, "width": {"type": "integer"}, "height": {"type": "integer"},
                       "inline": {"type": "boolean"}}),
                &["path"],
            ),
        ),
        ("window_shot", "PNG of the editor's own window including its panels (not the screen).", obj(json!({"path": {"type": "string"}, "inline": {"type": "boolean"}}), &["path"])),
        (
            "open",
            "Reopen the working copy (or another VMF). fresh=true rebuilds the working copy from generator output plus recorded edits. Refuses with unsaved changes unless force.",
            obj(json!({"path": {"type": "string"}, "fresh": {"type": "boolean"}, "force": {"type": "boolean"}}), &[]),
        ),
        (
            "app",
            "The program around the map. op: state (open map, mode, recent, start screen, pending question); open {path, force} any VMF, with a Russian reason when it cannot; working_copy {force}; close {force}; \
answer {choice: save|discard|cancel} to the unsaved-changes question; about {show}; dialog {kind: open|save_as} shows the native file dialog (needs a person); \
dialog_result {kind, path} feeds a chosen path into the same code as that dialog.",
            obj(
                json!({"op": {"type": "string", "enum": ["state", "open", "working_copy", "close", "answer", "about", "dialog", "dialog_result"]},
                       "path": {"type": "string"}, "force": {"type": "boolean"}, "choice": {"type": "string"}, "kind": {"type": "string"}, "show": {"type": "boolean"}}),
                &["op"],
            ),
        ),
        ("save_as", "Write the open map to a new .vmf (extension added when missing) with a backup of any file it replaces; the editor then works on the new file.", obj(json!({"path": {"type": "string"}}), &["path"])),
        ("recent", "Recently opened maps with counts and last view; remove = drop one path, clear = empty the list.", obj(json!({"remove": {"type": "string"}, "clear": {"type": "boolean"}}), &[])),
        ("project", "The open map's project (.rhproj): game folder, content mounts in search order, build tools, output folder and per-map settings. Paths are stored relative to the project and also returned absolute. op get | set {name, game, game_content, output, tools {python|edits_py|vbsp|vvis|vrad: path}, map {autosave_min, backups, kits, grid}} | detect {apply} (Garry's Mod via Steam) | mount_add {kind folder|vpk|gma|addons|mount_cfg, path, at} | mount_move {index, to} | mount_toggle {index, on} | mount_remove {index} | apply (reload the saved map with the new content) | save_to {path} (write the project beside the maps) | show {show} | pick {what} (native dialog, needs a person) | pick_result {what, path} (what the dialog would answer).", obj(json!({
            "op": {"type": "string", "enum": ["get", "set", "detect", "mount_add", "mount_move", "mount_toggle", "mount_remove", "apply", "save_to", "show", "pick", "pick_result"]},
            "name": {"type": "string"}, "game": {"type": "string"}, "game_content": {"type": "boolean"}, "output": {"type": "string"},
            "tools": {"type": "object"}, "map": {"type": "object"}, "apply": {"type": "boolean"},
            "kind": {"type": "string"}, "path": {"type": ["string", "null"]}, "at": {"type": "integer"}, "index": {"type": "integer"}, "to": {"type": "integer"},
            "on": {"type": "boolean"}, "show": {"type": "boolean"}, "what": {"type": "string"}
        }), &["op"])),
        ("save_version", "Write a numbered copy beside the map (name_v012.vmf, one above the highest there); the map stays open as it was.", obj(json!({}), &[])),
        ("backups", "Copies of the open map: save backups, the autosave, numbered versions and saved variants. op list (newest first, with what restoring each would change: add/remove/change for things and brushes) | diff {file} | restore {file} (one undo step, nothing written to disk) | show {show} (the window).", obj(json!({
            "op": {"type": "string", "enum": ["list", "diff", "restore", "show"]}, "file": {"type": "string"}, "show": {"type": "boolean"}
        }), &["op"])),
        ("export_vmf", "Write the selection (or ids / brushes) to a VMF of its own; brushes of a brush entity go with its keys.", obj(json!({
            "path": {"type": "string"}, "ids": {"type": "array", "items": {"type": "integer"}}, "brushes": {"type": "array", "items": {"type": "integer"}}
        }), &["path"])),
        ("explain", "Why a click at a window point does not select what is there: hidden, layer switched off, only-my-edits filter, past the foliage limit, a tool-texture brush, a hidden brush, a displacement or other ground. Returns code, Russian text, the thing's id and the fix button's label, or why=null when the click would take it. Without at: the note now in the status line.", obj(json!({"at": {"type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 2}}), &[])),
        ("import_vmf", "Paste every entity and brush of another VMF into the open map as one undo step, with fresh ids; point entities become one group and everything pasted is selected.", obj(json!({"path": {"type": "string"}}), &["path"])),
        ("save", "Write the open map (lossless, with a backup). The Widows Field working copy also records the owner edits and returns the summary and warnings; any other VMF is just written back to its own file. path = write a copy to a new file instead.", obj(json!({"path": {"type": "string"}}), &[])),
        ("build", "Save, then compile the test map in the background (3_build_test_map). Nothing is copied into the game unless install is true; gentle runs at idle priority on half the cores. Progress via status.", obj(json!({"install": {"type": "boolean"}, "gentle": {"type": "boolean"}}), &[])),
        (
            "list",
            "Query point entities by text (id, class, model, targetname), class, model substring, layer code, my edits (mine=true), Source box or selection. Returns counts per layer too.",
            obj(json!({"query": {"type": "string"}, "layer": {"type": "string"}, "mine": {"type": "boolean"}, "class": {"type": "string"}, "model": {"type": "string"}, "min": v3("box corner"), "max": v3("box corner"), "selected": {"type": "boolean"}, "limit": {"type": "integer"}}), &[]),
        ),
        (
            "select",
            "Change the selection: ids replace it (or add/remove/toggle), clear empties it, min/max select inside a Source box.",
            obj(json!({"ids": ids(), "add": {"type": "boolean"}, "remove": {"type": "boolean"}, "toggle": {"type": "boolean"}, "clear": {"type": "boolean"}, "min": v3("box corner"), "max": v3("box corner"), "exact": {"type": "boolean", "description": "do not widen to whole groups"}}), &[]),
        ),
        ("raycast", "What a click would hit along a Source ray (or the view centre); select=true selects it.", obj(json!({"from": v3("ray start"), "dir": v3("ray direction"), "select": {"type": "boolean"}}), &[])),
        ("move", "Move by delta, or put the first entity at `to` keeping the others' offsets.", obj(json!({"ids": ids(), "delta": v3("Source offset"), "to": v3("Source position")}), &[])),
        ("rotate", "Add delta [pitch yaw roll] to each entity's angles, or set `to`.", obj(json!({"ids": ids(), "delta": v3("degrees"), "to": v3("degrees")}), &[])),
        ("scale", "Uniform model scale.", obj(json!({"ids": ids(), "scale": {"type": "number"}}), &["scale"])),
        (
            "set",
            "Change model, skin, class or keyvalues (null removes a key). A model without $staticprop cannot become prop_static.",
            obj(json!({"ids": ids(), "model": {"type": "string"}, "skin": {"type": "integer"}, "class": {"type": "string"}, "kv": {"type": "object"}}), &[]),
        ),
        (
            "transform",
            "Exact placement of several entities as one undo step.",
            obj(
                json!({"items": {"type": "array", "items": {"type": "object", "properties": {"id": {"type": "integer"}, "origin": v3("Source position"), "angles": v3("degrees"), "scale": {"type": "number"}}, "required": ["id"]}}}),
                &["items"],
            ),
        ),
        ("ground", "Put each entity on whatever is under it (world, displacement or props), using its model bounds.", obj(json!({"ids": ids()}), &[])),
        ("duplicate", "Copy entities by offset (default one grid step); the copies become the selection.", obj(json!({"ids": ids(), "offset": v3("Source offset")}), &[])),
        ("delete", "Delete point entities.", obj(json!({"ids": ids()}), &[])),
        (
            "place",
            "New entity. With model: a prop, class chosen from the model ($staticprop -> prop_static, else prop_dynamic). With class=light and no model: a light. No pos = where the view centre meets the ground.",
            obj(
                json!({"model": {"type": "string"}, "class": {"type": "string"}, "pos": v3("Source position"), "angles": v3("degrees"), "skin": {"type": "integer"},
                       "ground": {"type": "boolean"}, "color": {"type": "array", "items": {"type": "integer"}}, "brightness": {"type": "number"}, "kv": {"type": "object"}}),
                &[],
            ),
        ),
        ("hide", "Hide entities in the editor view (the map is not changed).", obj(json!({"ids": ids()}), &[])),
        ("show", "Show hidden entities; no ids = all.", obj(json!({"ids": ids()}), &[])),
        ("undo", "Undo the last change.", obj(json!({}), &[])),
        ("redo", "Redo the last undone change.", obj(json!({}), &[])),
        ("focus", "Point the view at entities.", obj(json!({"ids": ids()}), &[])),
        ("teleport", "Jump the view to a named place; no name = list the places.", obj(json!({"name": {"type": "string"}}), &[])),
        (
            "view",
            "View helpers: foliage visibility, foliage fade distance, grid snap, grid size, angle step.",
            obj(json!({"foliage": {"type": "boolean"}, "foliage_distance": {"type": "number"}, "snap": {"type": "boolean"}, "grid": {"type": "number"}, "angle_snap": {"type": "number"}}), &[]),
        ),
        (
            "catalog",
            "Search the model catalogue. cat: category code, fav, recent, map or empty; banned and broken models only with show_hidden.",
            obj(json!({"query": {"type": "string"}, "cat": {"type": "string"}, "pack": {"type": "string"}, "show_hidden": {"type": "boolean"}, "limit": {"type": "integer"}, "offset": {"type": "integer"}}), &[]),
        ),
        ("favorite", "Mark or unmark a catalogue model as favourite.", obj(json!({"model": {"type": "string"}, "on": {"type": "boolean"}}), &["model"])),
        ("thumbs", "Render (or reuse cached) catalogue thumbnails; returns their files.", obj(json!({"models": {"type": "array", "items": {"type": "string"}}}), &["models"])),
        ("tool", "Switch the window's tool: select, move, rotate, place (with model), light, scatter, erase, measure, figure.", obj(json!({"name": {"type": "string"}, "model": {"type": "string"}}), &["name"])),
        (
            "layers",
            "Show/hide by kind. Codes: trees, plants, rocks, buildings, furniture, lights, other, brushes, water. only = show just these; only_mine = only added or changed entities. Returns layer state and counts.",
            obj(json!({"show": strs(), "hide": strs(), "only": strs(), "only_mine": {"type": "boolean"}}), &[]),
        ),
        (
            "scatter",
            "Scatter brush: catalogue models spread on the ground around center (or each of centers). density = items per 100x100 units. Class follows the static/dynamic rule. Calls with the same stroke id are one undo step.",
            obj(
                json!({"models": strs(), "center": v3("Source point"), "centers": {"type": "array", "items": v3("Source point")}, "radius": {"type": "number"}, "density": {"type": "number"},
                       "random_yaw": {"type": "boolean"}, "scale": {"type": "array", "items": {"type": "number"}, "description": "[min, max]"}, "tilt": {"type": "boolean", "description": "lean to the ground normal"},
                       "min_dist": {"type": "number", "description": "between new items"}, "min_dist_props": {"type": "number", "description": "from existing props"},
                       "max_slope": {"type": "number", "description": "degrees"}, "seed": {"type": "integer"}, "stroke": {"type": "integer"}}),
                &["models", "radius", "density"],
            ),
        ),
        (
            "erase",
            "Eraser brush: delete visible props of the given layers (default all prop layers) within radius of center/centers. Same stroke id = one undo step.",
            obj(json!({"center": v3("Source point"), "centers": {"type": "array", "items": v3("Source point")}, "radius": {"type": "number"}, "layers": strs(), "stroke": {"type": "integer"}}), &["radius"]),
        ),
        (
            "randomize",
            "Random turn (yaw = up to that many degrees either way, 180 = any), tilt and size range for entities; one undo step.",
            obj(json!({"ids": ids(), "yaw": {"type": "number"}, "tilt": {"type": "number"}, "scale": {"type": "array", "items": {"type": "number"}}, "seed": {"type": "integer"}}), &[]),
        ),
        ("align", "Stand entities on the slope under them (up = ground normal, yaw kept).", obj(json!({"ids": ids()}), &[])),
        (
            "select_like",
            "Select visible entities with the selection's models (same_model) and/or within radius of center (default: selection centre), optionally only of layers.",
            obj(json!({"same_model": {"type": "boolean"}, "radius": {"type": "number"}, "center": v3("Source point"), "layers": strs(), "add": {"type": "boolean"}}), &[]),
        ),
        ("group", "Make entities one group (selecting one selects all, they move together), or ungroup=true.", obj(json!({"ids": ids(), "ungroup": {"type": "boolean"}}), &[])),
        ("copy", "Copy entities and brushes (default: the selection) to the clipboard as a map piece another editor window can paste.", obj(json!({"ids": ids(), "brushes": ids()}), &[])),
        ("cut", "Copy the selection to the clipboard, then delete it.", obj(json!({}), &[])),
        ("paste", "Paste the clipboard with its bottom centre at pos (default: view centre on the ground); one undo step.", obj(json!({"pos": v3("Source point")}), &[])),
        ("measure", "Distance, horizontal distance and height between two Source points or two entities, in units and metres.", obj(json!({"a": v3("Source point"), "b": v3("Source point"), "ids": ids()}), &[])),
        ("figure", "Drop a 72-unit player figure at pos (default view centre on the ground) to judge scale; clear=true removes all. Not written to the map.", obj(json!({"pos": v3("Source point"), "clear": {"type": "boolean"}}), &[])),
        ("minimap", "Top-down map: refresh redraws (cached on disk), show opens/closes its window, path copies the PNG there. Returns bounds and render time.", obj(json!({"show": {"type": "boolean"}, "refresh": {"type": "boolean"}, "path": {"type": "string"}}), &[])),
        ("goto", "Fly to Source x/y, height above the ground there (default 220), keeping the view direction.", obj(json!({"x": {"type": "number"}, "y": {"type": "number"}, "height": {"type": "number"}}), &["x", "y"])),
        ("env", "Night preview (moon from light_environment, fog from env_fog_controller) and the map's 2D sky.", obj(json!({"night": {"type": "boolean"}, "sky": {"type": "boolean"}}), &[])),
        ("restore", "Answer the offer of a copy of unsaved work (status.restore_offer). same_map=true: apply=true puts its changes back, false sets the copy aside. same_map=false (the map changed since): apply=true opens the copy as a separate map beside the original, false deletes it.", obj(json!({"apply": {"type": "boolean"}}), &["apply"])),
    ]
}

fn send(port: u16, cmd: &str, mut args: Value) -> Result<Value, String> {
    let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
    let s = TcpStream::connect_timeout(&addr, Duration::from_secs(3))
        .map_err(|e| format!("wfedit is not listening on 127.0.0.1:{port} ({e}); start it with --control {port}"))?;
    s.set_read_timeout(Some(Duration::from_secs(900))).ok();
    if !args.is_object() {
        args = json!({});
    }
    args["cmd"] = json!(cmd);
    let mut w = s.try_clone().map_err(|e| e.to_string())?;
    w.write_all(format!("{args}\n").as_bytes()).map_err(|e| e.to_string())?;
    let mut line = String::new();
    BufReader::new(s).read_line(&mut line).map_err(|e| e.to_string())?;
    let r: Value = serde_json::from_str(&line).map_err(|e| format!("bad reply: {e}"))?;
    if r["ok"].as_bool() == Some(true) { Ok(r["result"].clone()) } else { Err(r["error"].as_str().unwrap_or("error").to_string()) }
}

fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let b = [c[0], *c.get(1).unwrap_or(&0), *c.get(2).unwrap_or(&0)];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        for k in 0..4 {
            if k <= c.len() {
                out.push(T[(n >> (18 - 6 * k) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn call_tool(port: u16, name: &str, mut args: Value) -> Value {
    let inline = args.get("inline").and_then(|v| v.as_bool()).unwrap_or(false);
    if let Some(o) = args.as_object_mut() {
        o.remove("inline");
    }
    match send(port, name, args) {
        Ok(v) => {
            let mut content = vec![json!({"type": "text", "text": serde_json::to_string_pretty(&v).unwrap_or_default()})];
            if inline {
                if let Some(p) = v["path"].as_str() {
                    match std::fs::read(p) {
                        Ok(bytes) => content.push(json!({"type": "image", "data": base64(&bytes), "mimeType": "image/png"})),
                        Err(e) => content.push(json!({"type": "text", "text": format!("could not read {p}: {e}")})),
                    }
                }
            }
            json!({"content": content, "isError": false})
        }
        Err(e) => json!({"content": [{"type": "text", "text": e}], "isError": true}),
    }
}

fn main() {
    let mut port: u16 = std::env::var("WFEDIT_PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(27731);
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--port") {
        port = args.get(i + 1).and_then(|p| p.parse().ok()).unwrap_or_else(|| {
            eprintln!("usage: wfedit-mcp [--port N]");
            std::process::exit(2)
        });
    }
    let table = tools();
    let stdin = std::io::stdin();
    let mut out = std::io::stdout();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let msg: Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(e) => {
                let r = json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": e.to_string()}});
                let _ = writeln!(out, "{r}");
                let _ = out.flush();
                continue;
            }
        };
        // notifications carry no id and get no answer
        let Some(id) = msg.get("id").cloned() else { continue };
        let method = msg["method"].as_str().unwrap_or("");
        let params = msg.get("params").cloned().unwrap_or(json!({}));
        let result: Result<Value, (i64, String)> = match method {
            "initialize" => {
                let v = params["protocolVersion"].as_str().unwrap_or(PROTOCOL).to_string();
                Ok(json!({
                    "protocolVersion": v,
                    "capabilities": {"tools": {"listChanged": false}},
                    "serverInfo": {"name": "wfedit", "version": env!("CARGO_PKG_VERSION")},
                    "instructions": "Drives a running wfedit (Widow's Field prop editor). Coordinates are Source units (x y z, z up), angles are pitch yaw roll degrees. Every change is one undo step; save writes the working copy and records owner edits."
                }))
            }
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({"tools": table.iter().map(|(n, d, s)| json!({"name": n, "description": d, "inputSchema": s})).collect::<Vec<_>>()})),
            "tools/call" => {
                let name = params["name"].as_str().unwrap_or("");
                if table.iter().any(|(n, _, _)| *n == name) {
                    Ok(call_tool(port, name, params.get("arguments").cloned().unwrap_or(json!({}))))
                } else {
                    Err((-32602, format!("unknown tool {name}")))
                }
            }
            m => Err((-32601, format!("method not found: {m}"))),
        };
        let r = match result {
            Ok(v) => json!({"jsonrpc": "2.0", "id": id, "result": v}),
            Err((code, m)) => json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": m}}),
        };
        let _ = writeln!(out, "{r}");
        let _ = out.flush();
    }
}
