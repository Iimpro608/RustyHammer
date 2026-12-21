//! A helper program on this computer working with the map open in the window: an MCP client through
//! `wfedit-mcp.exe`, which talks to the editor over a port on 127.0.0.1.
//!
//! Off until «Разрешить помощнику работать с картой» is on in the settings. Then the editor opens a free port
//! and writes `assist.json` into its data folder: port, pid, a random key, version. A connection whose first
//! line does not carry that key is closed, so another program cannot just guess the port. The assistant's
//! commands go through the same queue as the window's, but only those of its tools list and never what
//! reaches outside the map ([`check`]). Each of its commands, or each of its batches, becomes one undo step
//! named «Помощник: …», so the person can take its work back in one go. The old `--control` port for checks
//! stays as it was, without a key.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, Shutdown, TcpListener, TcpStream};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use bevy::app::AppExit;
use bevy::prelude::*;
use bevy_egui::{EguiContexts, EguiPrimaryContextPass, egui};
use serde_json::{Map, Value, json};

use crate::actions::{Action, ActionResult, Actions, Pending};
use crate::editor::{Editor, Group, History};
use crate::settings::Settings;

mod batch;
mod check;
mod link;
mod registry;

pub use batch::*;
pub use check::*;
pub use link::*;

/// The file that names the open link, in the editor's data folder.
pub const POINTER: &str = "assist.json";
/// Undo steps of the assistant start with this; nothing the window does is named so.
pub const PREFIX: &str = "Помощник: ";
const MAX_LINE: u64 = 1 << 20;
const POINTER_V: u32 = 1;

/// Where an assistant's request came from: which connection, which opening of the link, for which map, and
/// until when it may still run. Checked again right before it runs ([`still_valid`]).
#[derive(Clone, Debug)]
pub struct Origin {
    pub cmd: String,
    pub conn: u64,
    pub epoch: u64,
    pub opened: Option<u64>,
    pub until: Instant,
}

/// The open map (`Doc::opened`) as the last frame saw it, for requests made on the link's threads.
static OPENED: Mutex<Option<u64>> = Mutex::new(None);

/// A request of the assistant that waited in the queue runs only if the link it came over is still the same
/// and still connected, the same map is open and it did not wait too long.
pub fn still_valid(world: &World, o: &Origin) -> Result<(), String> {
    if o.epoch != GEN.load(Ordering::Relaxed) || !alive(o.conn) {
        return Err("the assistant was disconnected before this ran; nothing was done".into());
    }
    if o.opened != world.get_resource::<Editor>().map(|e| e.doc.opened) {
        return Err("another map or tab was opened before this ran; nothing was done, look again".into());
    }
    if Instant::now() > o.until {
        return Err("the editor was busy too long; nothing was done, ask again".into());
    }
    Ok(())
}

/// Whether the link a request came over is still the same and still connected.
pub fn link_alive(o: &Origin) -> bool {
    o.epoch == GEN.load(Ordering::Relaxed) && alive(o.conn)
}

/// Every command the assistant may use: name, English description, JSON Schema of its arguments.
pub fn tools() -> Vec<(&'static str, &'static str, Value)> {
    let mut t = registry::all();
    t.extend(own());
    t.extend(extra());
    restrict(t)
}

/// Tools of the other assistant modules: the scene by ids, and pictures with what is under a pixel.
fn extra() -> Vec<(&'static str, &'static str, Value)> {
    let mut t = crate::assist_scene::tools();
    t.extend(crate::assist_space::tools());
    t.extend(crate::assist_usage::tools());
    t.extend(crate::assist_vision::tools());
    t.extend(crate::assist_edit::tools());
    t.extend(crate::assist_look::tools());
    t.extend(crate::assist_blend::tools());
    t
}

fn own() -> Vec<(&'static str, &'static str, Value)> {
    vec![
        (
            "batch_begin",
            "Start a batch: every change you make until batch_end becomes ONE undo step named «Помощник: <label>» in the person's history, so they can take the whole piece of work back with one undo or the «Отменить его правки» button. Use it around any multi-step job. Only one batch at a time, and only your connection can end or undo it; it closes by itself when you disconnect, another map opens, after 500 commands or 30 minutes. If the person (or another player in an Online map) changes what the batch changed, the batch continues as a new step after theirs, so undoing it never takes their change back. Works in Online (shared) maps too: the changes go to the server as usual. Returns {label, online, limits}.",
            json!({"type": "object", "properties": {"label": {"type": "string", "description": "short name of the work, shown in the undo history"}}, "required": []}),
        ),
        ("batch_end", "Close the open batch. Returns {label, open: false} and whether a step was made; harmless when no batch is open.", json!({"type": "object", "properties": {}, "required": []})),
        (
            "undo_batch",
            "Undo your newest step (a whole batch, or one command made outside a batch). all=true undoes each of your steps on top of the history. Refused when the newest undo step is not yours (the person changed the map after it). Returns the undone step names and the undo/redo depths.",
            json!({"type": "object", "properties": {"all": {"type": "boolean"}}, "required": []}),
        ),
    ]
}

pub(crate) fn tools_json() -> Value {
    json!(tools().into_iter().map(|(n, d, s)| json!({"name": n, "description": d, "inputSchema": s})).collect::<Vec<_>>())
}

// ---- in the editor: the link's life, the batch, the plate

#[derive(Resource, Default)]
pub struct Link {
    server: Option<Server>,
    /// Another window of the editor holds the link (its pid); tried again from time to time.
    pub held_by: Option<u32>,
    pub error: Option<String>,
    tried: Option<Instant>,
    batch: Option<Batch>,
}

impl Link {
    pub fn on(&self) -> bool {
        self.server.is_some()
    }

    pub fn batch_label(&self) -> Option<&str> {
        self.batch.as_ref().map(|b| b.label.as_str())
    }
}

struct Batch {
    label: String,
    /// The map it was opened on (`Doc::opened`): another map ends it.
    opened: u64,
    /// The connection that opened it: only its commands go into the batch, only it may end or undo it.
    conn: u64,
    started: Instant,
    commands: u32,
    /// Its newest step as it was left, once it has one (see [`batch::Sig`]).
    top: Option<batch::Sig>,
}

pub fn add(app: &mut App) {
    app.init_resource::<Link>()
        .add_systems(Update, tick.after(crate::actions::run_actions))
        .add_systems(Last, on_exit)
        .add_systems(EguiPrimaryContextPass, plate);
}

fn tick(world: &mut World) {
    let want = world.get_resource::<Settings>().is_some_and(|s| s.assist);
    let map_dir = world.get_resource::<Editor>().and_then(|e| e.doc.path.parent().map(Path::to_path_buf));
    if let Ok(mut m) = MAP_DIR.lock() {
        *m = map_dir;
    }
    let opened = world.get_resource::<Editor>().map(|e| e.doc.opened);
    if let Ok(mut o) = OPENED.lock() {
        *o = opened;
    }
    let tx = world.resource::<Actions>().sender();
    let mut link = world.resource_mut::<Link>();
    if want && link.server.is_none() && link.tried.is_none_or(|t| t.elapsed() > Duration::from_secs(5)) {
        link.tried = Some(Instant::now());
        match open(tx) {
            Ok(s) => {
                crate::wlog!("помощнику открыт доступ: 127.0.0.1:{}", s.port);
                link.server = Some(s);
                link.held_by = None;
                link.error = None;
            }
            Err(OpenErr::Held(pid)) => link.held_by = Some(pid),
            Err(OpenErr::Failed(e)) => {
                if link.error.as_deref() != Some(e.as_str()) {
                    crate::wlog!("доступ помощнику не открыт: {e}");
                }
                link.error = Some(e);
            }
        }
    }
    if !want {
        link.tried = None;
        link.held_by = None;
        link.error = None;
        if let Some(s) = link.server.take() {
            s.close();
            crate::wlog!("доступ помощнику закрыт");
        }
    }
    if let Ok(mut s) = STATE.lock() {
        *s = (link.server.is_some(), link.held_by, link.error.clone());
    }
    let on = link.server.is_some();
    if let Some(why) = link.batch.as_ref().and_then(|b| b.stale(opened, on)) {
        let b = link.batch.take().unwrap();
        crate::wlog!("пакет помощника «{}» закрыт сам: {why}", b.label);
    }
}

fn on_exit(mut ev: MessageReader<AppExit>, mut link: ResMut<Link>) {
    if ev.read().next().is_some() {
        if let Some(s) = link.server.take() {
            s.close();
        }
    }
}

/// The plate over the view while an assistant is connected: what it does, and two buttons.
fn plate(mut contexts: EguiContexts, link: Res<Link>, history: Option<Res<History>>, mut actions: ResMut<Actions>, mut set: ResMut<Settings>) -> Result {
    if !link.on() || connected() == 0 {
        return Ok(());
    }
    let ctx = contexts.ctx_mut()?.clone();
    let view = crate::ui::theme::view_rect();
    let view = if view.is_finite() && view.width() > 50.0 { view } else { ctx.content_rect() };
    let ours = history.as_ref().and_then(|h| h.undo.last()).is_some_and(|g| g.label.starts_with(PREFIX));
    let busy = LAST.lock().ok().and_then(|l| l.as_ref().map(|(_, t)| t.elapsed() < Duration::from_secs(2))).unwrap_or(false);
    // the buttons stay in view on a narrow window: the words and the name of the work give way, not them;
    // about 7 px a letter at 13 px, the dot, both buttons and the margins take near 330 px
    let room = ((view.width() - 330.0) / 7.0).clamp(0.0, 80.0) as usize;
    let full = link.batch_label().map(|l| format!("Помощник работает: {l}"));
    let title = match link.batch_label() {
        Some(l) if l.chars().count() + 19 <= room => format!("Помощник работает: {l}"),
        Some(l) if room >= 14 => format!("Помощник: {}…", l.chars().take((room - 11).min(l.chars().count())).collect::<String>()),
        Some(_) => "Помощник".to_string(),
        None if busy && room >= 17 => "Помощник работает".to_string(),
        None if room >= 18 => "Помощник подключён".to_string(),
        None => "Помощник".to_string(),
    };
    let (mut undo, mut off) = (false, false);
    use crate::ui::theme;
    egui::Area::new(egui::Id::new("assist_plate"))
        .order(egui::Order::Middle)
        .pivot(egui::Align2::CENTER_TOP)
        // below the strip of grid and snapping switches along the view's top edge
        .fixed_pos(egui::pos2(view.center().x, view.top() + 48.0))
        .show(&ctx, |ui| {
            let r = egui::Frame::new().fill(theme::PANEL).stroke(egui::Stroke::new(1.0, theme::ACCENT)).corner_radius(8).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    let (dot, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
                    ui.painter().circle_filled(dot.center(), 4.0, if busy || link.batch_label().is_some() { theme::ACCENT } else { egui::Color32::from_rgb(110, 190, 120) });
                    let t = ui.label(egui::RichText::new(title).size(13.0).color(theme::TEXT));
                    if let Some(full) = &full {
                        t.on_hover_text(full.as_str());
                    }
                    ui.add_space(6.0);
                    let b = ui.add_enabled(ours, egui::Button::new("Отменить его правки")).on_hover_text("Отменить всё, что помощник сделал последним, пока после него никто не менял карту").on_disabled_hover_text("Последняя правка карты — не помощника");
                    theme::mark(ui.ctx(), "assist:undo", b.rect);
                    undo = b.clicked();
                    let b = ui.button("Отключить").on_hover_text("Разорвать связь и выключить доступ помощнику (включается снова в настройках)");
                    theme::mark(ui.ctx(), "assist:off", b.rect);
                    off = b.clicked();
                });
            });
            theme::mark(ui.ctx(), "assist:plate", r.response.rect);
        });
    if undo {
        actions.push(Action::UndoBatch { all: true });
    }
    if off {
        crate::wlog!("доступ помощнику выключен кнопкой «Отключить»");
        set.assist = false;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roots() -> Roots {
        Roots { own: vec![PathBuf::from("C:/data/RustyHammer/assist")], map: Some(PathBuf::from("C:/maps/field")), maps: PathBuf::from("C:/docs/maps") }
    }

    fn try_req(mut v: Value) -> Result<Value, String> {
        check(&mut v, &roots()).map(|_| v)
    }

    fn parsed(v: Value) -> Action {
        serde_json::from_value(v).unwrap()
    }

    #[test]
    fn every_tool_is_a_command_the_editor_parses() {
        for (name, desc, schema) in tools() {
            // Russian only where it names what the person sees, in «»
            let plain: String = desc.split('«').map(|s| s.split_once('»').map_or(s, |(_, rest)| rest)).collect();
            assert!(!desc.is_empty() && !crate::lang::has_cyrillic(&plain), "{name}: description in English");
            assert_eq!(schema["type"], "object", "{name}: schema is an object");
            let e = serde_json::from_value::<Action>(json!({"cmd": name})).err().map(|e| e.to_string()).unwrap_or_default();
            assert!(!e.contains("unknown variant"), "{name}: not a command: {e}");
            // every property the schema offers is a field the command takes
            if let Some(props) = schema["properties"].as_object() {
                for p in props.keys().filter(|p| *p != "inline") {
                    let mut req = json!({"cmd": name});
                    req[p.as_str()] = Value::Null;
                    let e = serde_json::from_value::<Action>(req).err().map(|e| e.to_string()).unwrap_or_default();
                    assert!(!e.contains("unknown field"), "{name}.{p}: {e}");
                }
            }
        }
        let names: Vec<&str> = tools().iter().map(|t| t.0).collect();
        let mut seen = std::collections::HashSet::new();
        assert!(names.iter().all(|n| seen.insert(*n)), "a tool is listed twice");
    }

    #[test]
    fn new_assistant_commands_reach_the_assistant() {
        const NEW: &[&str] = &[
            "find_gaps", "find_stretched", "walk_map", "walk_path", "find_floating", "nearby", "describe_area", "region_grid",
            "place_model", "place_models", "make_shape", "cut_opening", "bevel", "set_uv", "move_group", "copy_group", "name", "group_info", "ungroup", "apply_many",
            "scene_usage",
            "inspect_object", "look_at", "fly_to", "render_area", "top_view", "walkthrough", "trace_ray",
            "export_region", "import_model", "place_imported", "replace_with_model", "model_info",
        ];
        let listed: Vec<String> = tools_json().as_array().unwrap().iter().filter_map(|t| t["name"].as_str().map(str::to_string)).collect();
        for n in NEW {
            assert!(listed.iter().any(|l| l == n), "`{n}` is missing from the tools list");
            assert!(Action::NAMES.contains(n), "`{n}` is missing from Action::NAMES");
            // the schema gate knows it; an empty request may still lack required fields
            if let Err(e) = try_req(json!({"cmd": n})) {
                assert!(!e.contains("unknown command") && !e.contains("not available"), "{n}: {e}");
            }
        }
        let ok = try_req(json!({"cmd": "scene_usage", "box": [0, 0, 0, 64, 64, 64], "limit": 10})).unwrap();
        assert!(guard(&parsed(ok)).is_ok());
        assert!(try_req(json!({"cmd": "scene_usage", "extra": 1})).is_err());
    }

    #[test]
    fn the_registry_covers_the_commands() {
        let names: Vec<&str> = tools().iter().map(|t| t.0).collect();
        for n in Action::NAMES {
            assert!(names.contains(n) || FORBIDDEN.iter().any(|(f, _)| f == n), "`{n}` is neither offered to the assistant nor kept from it");
        }
        for (n, _) in FORBIDDEN {
            assert!(!names.contains(n), "`{n}` is forbidden but offered");
        }
        for n in [
            "brush", "shape", "disp", "face", "decal", "water", "io", "mech", "problems", "bounds", "heightmap", "select", "list", "set", "stamp", "prefab", "visgroups", "objhist", "history", "batch_begin", "batch_end",
            "undo_batch", "get_selection", "get_region", "find_space", "check_collisions", "validate_map", "make_block", "edit_mesh", "paint_faces", "ground_edit", "optimize_report", "optimize_fix", "render_view",
            "pick", "settings", "collab", "perf",
        ] {
            assert!(names.contains(&n), "`{n}` missing from the tools");
        }
    }

    /// Every op each command's handler takes (read from the handlers). Those the tools list does not offer
    /// must be refused, and the ones that reach outside the map must not be offered at all.
    const HANDLER_OPS: &[(&str, &[&str])] = &[
        ("compile", &["", "start", "plan", "status", "cancel", "dialog", "open_log"]),
        (
            "opt",
            &[
                "heavy", "wait", "models", "disp", "disp_apply", "summary", "hidden", "hidden_scan", "hidden_apply", "hidden_restore", "hidden_show", "hidden_toggle", "hidden_all", "overlap", "overlap_scan",
                "overlap_show", "overlap_fix", "overlap_fix_all", "fade", "fade_pick", "fade_small", "fade_metres", "fade_show", "fade_apply", "fade_clear", "portal", "portal_scan", "portal_apply", "portal_show",
                "portal_toggle", "portal_problems", "detail", "detail_scan", "detail_check", "detail_apply", "detail_show", "detail_toggle", "nav", "nav_build", "nav_stop", "nav_act", "nav_path",
            ],
        ),
        ("ready", &["state", "scan", "holes", "stop", "open", "close"]),
        ("leak", &["state", "show", "hide"]),
        ("heightmap", &["", "info", "show", "load", "set", "create", "export", "sample", "pick", "pick_result", "paint"]),
        ("prefab", &["list", "save", "include", "place", "rename", "delete", "export", "import"]),
        ("backups", &["list", "diff", "restore", "open", "show"]),
        ("tone", &["set", "reset", "everywhere", "info", "bake"]),
        ("objhist", &["", "list", "restore", "stats", "flush"]),
        ("app", &["state", "open", "close", "dialog", "dialog_result", "answer", "continue", "about"]),
        ("tabs", &["state", "switch", "next", "close", "lesson_over"]),
        ("ground_sel", &["", "info", "painted", "ask_delete", "lay_open", "size_cancel", "add_open", "add_own", "add_mouse"]),
        ("water", &["draw", "pick_picture", "own"]),
        ("disp", &["draw", "auto", "wall_make", "wall_remove", "wall_seams", "wall_info"]),
        ("brush", &["strip_mat", "ask_cancel", "name", "forget_name"]),
        ("face", &["eyedrop", "paint_mode", "paint", "replace_from"]),
        ("cover", &["open"]),
        ("taper", &["open"]),
        ("shape", &["arm", "draw_mat", "look", "enter", "pop"]),
        ("house", &["level_site", "stale", "heal", "unplinth", "select", "rebuild_preview", "screen", "ray_at", "gap", "ground_z", "cancel"]),
        ("game", &["screen_ask_camera"]),
        ("collab", &["status", "digest", "people", "journal", "join", "server", "trust", "admin", "password", "upload", "upload_open", "leave", "save", "save_copy", "drop", "puppet"]),
    ];

    /// Ops that start programs, write or delete files outside the assistant's folder, or change the person's
    /// settings: never offered.
    const NEVER: &[(&str, &str)] = &[
        ("compile", ""), ("compile", "start"), ("compile", "plan"), ("compile", "cancel"), ("compile", "open_log"), ("opt", "nav_path"), ("opt", "nav_build"), ("opt", "nav_stop"), ("opt", "nav_act"),
        ("opt", "detail_check"), ("opt", "disp_apply"), ("ready", "holes"), ("ready", "open"), ("ready", "stop"), ("heightmap", "export"), ("heightmap", "pick"), ("heightmap", "pick_result"), ("prefab", "export"),
        ("prefab", "import"), ("prefab", "delete"), ("prefab", "save"), ("prefab", "rename"), ("backups", "open"), ("tone", "bake"), ("objhist", "flush"), ("app", "answer"),
        ("app", "dialog"), ("water", "own"), ("water", "pick_picture"), ("brush", "name"), ("brush", "forget_name"), ("collab", "leave"), ("collab", "save_copy"), ("collab", "join"),
    ];

    #[test]
    fn handler_ops_outside_the_tools_list_are_refused() {
        let all = tools();
        for (cmd, ops) in HANDLER_OPS {
            let offered: Vec<&str> = all.iter().find(|t| t.0 == *cmd).and_then(|t| t.2.pointer("/properties/op/enum")).and_then(Value::as_array).map(|e| e.iter().filter_map(Value::as_str).collect()).unwrap_or_default();
            for op in *ops {
                let r = try_req(json!({"cmd": cmd, "op": op}));
                if !offered.contains(op) {
                    assert!(r.is_err(), "{cmd} {op:?} is not in the tools list but went through");
                }
            }
        }
        for (cmd, op) in NEVER {
            let offered = all.iter().find(|t| t.0 == *cmd).and_then(|t| t.2.pointer("/properties/op/enum")).and_then(Value::as_array).is_some_and(|e| e.contains(&json!(op)));
            assert!(!offered, "{cmd} {op:?} reaches outside the map and must not be offered");
        }
        // a command that takes an op must name it: the handler's default is not trusted
        for (name, _, schema) in &all {
            if schema.pointer("/properties/op/enum").is_some() {
                assert!(try_req(json!({"cmd": name})).is_err(), "{name} without op went through");
            }
        }
    }

    #[test]
    fn forbidden_commands_and_options_are_refused() {
        for v in [
            json!({"cmd": "quit"}),
            json!({"cmd": "crash_test", "confirm": "crash"}),
            json!({"cmd": "run", "name": "x"}),
            json!({"cmd": "send_pack", "op": "pack"}),
            json!({"cmd": "settings", "set": {"assist": false}}),
            json!({"cmd": "collab", "op": "leave"}),
            json!({"cmd": "open", "path": "C:/maps/field/a.vmf", "force": true}),
            json!({"cmd": "new_map", "name": "x", "force": true}),
            json!({"cmd": "app", "op": "close", "force": true}),
            json!({"cmd": "app", "op": "answer", "choice": "discard"}),
            json!({"cmd": "compile"}),
            json!({"cmd": "compile", "install": true, "launch": true}),
            json!({"cmd": "compile", "op": "status", "install": true}),
            json!({"cmd": "opt", "op": "nav_path", "path": "C:/Windows/System32/calc.exe"}),
            json!({"cmd": "opt", "op": "nav_build"}),
            json!({"cmd": "ready", "op": "holes"}),
            json!({"cmd": "heightmap", "op": "pick_result", "what": "export", "path": "C:/Users/x/a.png"}),
            json!({"cmd": "prefab", "op": "export", "name": "x", "path": "C:/maps/field/field.vmf"}),
            json!({"cmd": "prefab", "op": "export", "name": "x", "path": "C:/data/RustyHammer/assist/x.exe"}),
            json!({"cmd": "save"}),
            json!({"cmd": "save", "path": "C:/maps/field/copy.vmf"}),
            json!({"cmd": "save_as", "path": "C:/maps/field/copy.vmf"}),
            json!({"cmd": "history", "goto": 0}),
            json!({"cmd": "status", "anything": 1}),
            json!({"cmd": "camera", "pos": [0, 0, 0, 0]}),
            json!({"cmd": "no_such_thing"}),
        ] {
            assert!(try_req(v.clone()).is_err(), "{v} went through");
        }
        let e = try_req(json!({"cmd": "quit"})).unwrap_err();
        assert!(e.contains("not available to the assistant"), "{e}");
        assert!(try_req(json!({"cmd": "open", "path": "C:/maps/field/a.vmf"})).is_ok(), "open without force: the person is asked");
        assert!(try_req(json!({"cmd": "app", "op": "close"})).is_ok());
        assert!(try_req(json!({"cmd": "compile", "op": "status"})).is_ok());
        assert!(try_req(json!({"cmd": "history"})).is_ok());
    }

    #[test]
    fn nested_fields_are_checked_too() {
        let s = json!({"type": "object", "additionalProperties": false, "properties": {
            "look_at": {"type": "object", "additionalProperties": false, "properties": {"ids": {"type": "array", "items": {"type": "integer"}}}},
            "keys": {"type": "object", "additionalProperties": {"type": "string"}},
            "mode": {"anyOf": [{"type": "string", "enum": ["a", "b"]}, {"type": "array", "items": {"type": "number"}, "minItems": 3, "maxItems": 3}]},
        }});
        assert!(conform(&json!({"look_at": {"ids": [1, 2]}, "keys": {"k": "v"}, "mode": "a"}), &s, "x").is_ok());
        assert!(conform(&json!({"mode": [1, 2, 3]}), &s, "x").is_ok());
        assert!(conform(&json!({"look_at": {"ids": [1], "path": "C:/x"}}), &s, "x").is_err(), "unknown nested field");
        assert!(conform(&json!({"look_at": {"ids": ["1"]}}), &s, "x").is_err(), "wrong item type");
        assert!(conform(&json!({"keys": {"k": 1}}), &s, "x").is_err());
        assert!(conform(&json!({"mode": "c"}), &s, "x").is_err());
        assert!(conform(&json!({"mode": [1, 2]}), &s, "x").is_err());
    }

    #[test]
    fn the_parsed_command_is_checked_again() {
        for v in [
            json!({"cmd": "compile"}),
            json!({"cmd": "compile", "op": "start"}),
            json!({"cmd": "opt", "op": "nav_build"}),
            json!({"cmd": "ready"}),
            json!({"cmd": "ready", "op": "holes"}),
            json!({"cmd": "save"}),
            json!({"cmd": "history", "goto": 3}),
            json!({"cmd": "tone", "op": "bake"}),
            json!({"cmd": "quit"}),
            json!({"cmd": "new_map", "force": true}),
            json!({"cmd": "app", "op": "close", "force": true}),
        ] {
            assert!(guard(&parsed(v.clone())).is_err(), "{v} passed the second check");
        }
        for v in [json!({"cmd": "compile", "op": "status"}), json!({"cmd": "ready", "op": "state"}), json!({"cmd": "app", "op": "close"}), json!({"cmd": "status"})] {
            assert!(guard(&parsed(v.clone())).is_ok(), "{v} refused");
        }
    }

    #[test]
    fn files_go_only_where_the_assistant_may_write() {
        for (cmd, ext) in [("shot", "png"), ("window_shot", "png"), ("minimap", "png"), ("export_vmf", "vmf")] {
            let v = try_req(json!({"cmd": cmd})).unwrap();
            let p = PathBuf::from(v["path"].as_str().unwrap());
            assert!(p.extension().unwrap() == ext && p.to_string_lossy().to_lowercase().replace('/', "\\").contains("rustyhammer\\assist\\"), "{cmd}: {p:?}");
            // it never chooses the file itself
            assert!(try_req(json!({"cmd": cmd, "path": "C:/data/RustyHammer/assist/x.png"})).is_err(), "{cmd} with a path");
        }
        let a = try_req(json!({"cmd": "shot"})).unwrap();
        let b = try_req(json!({"cmd": "shot"})).unwrap();
        assert_ne!(a["path"], b["path"], "a fresh name each time");
        assert!(try_req(json!({"cmd": "render_view", "dir": "C:/data/RustyHammer/assist"})).is_err());
        assert!(try_req(json!({"cmd": "render_view", "name": "x"})).is_err());
        assert!(try_req(json!({"cmd": "render_view"})).is_ok());
        assert!(try_req(json!({"cmd": "new_map", "name": "x", "dir": "C:/docs/maps/mine"})).is_err());
    }

    #[test]
    fn files_are_read_only_from_the_map_folders() {
        for ok in ["C:/maps/field/a.vmf", "C:/docs/maps/other/b.vmf", "C:/data/RustyHammer/assist/c.vmf"] {
            assert!(try_req(json!({"cmd": "open", "path": ok})).is_ok(), "{ok}");
            assert!(try_req(json!({"cmd": "import_vmf", "path": ok})).is_ok(), "{ok}");
        }
        for bad in [
            "\\\\server\\share\\a.vmf",
            "//server/share/a.vmf",
            "C:/Users/x/Desktop/a.vmf",
            "C:/maps/field/../../Users/x/a.vmf",
            "maps/field/a.vmf",
            "C:/maps/field/a.exe",
            "C:/maps/fieldother/a.vmf",
        ] {
            let e = try_req(json!({"cmd": "open", "path": bad})).unwrap_err();
            assert!(e.contains("must be a vmf file"), "{bad}: {e}");
            assert!(try_req(json!({"cmd": "app", "op": "open", "path": bad})).is_err(), "{bad}");
            assert!(try_req(json!({"cmd": "import_vmf", "path": bad})).is_err(), "{bad}");
        }
        assert!(try_req(json!({"cmd": "heightmap", "op": "load", "path": "C:/maps/field/h.png"})).is_ok());
        assert!(try_req(json!({"cmd": "heightmap", "op": "load", "path": "C:/Users/x/h.png"})).is_err());
    }

    #[test]
    fn the_bridge_is_put_in_place_and_replaced_by_a_new_build() {
        let dir = std::env::temp_dir().join(format!("rh_assist_bridge_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("build")).unwrap();
        let (from, home) = (dir.join("build").join(BRIDGE), dir.join("assist-bridge").join(BRIDGE));
        std::fs::write(&from, b"one").unwrap();
        assert_eq!(place_bridge(&from, &home), Ok(true));
        assert_eq!(place_bridge(&from, &home), Ok(false), "the same build is left as it is");
        std::fs::write(&from, b"two!").unwrap();
        assert_eq!(place_bridge(&from, &home), Ok(true));
        assert_eq!(std::fs::read(&home).unwrap(), b"two!");
        std::fs::write(dir.join("assist-bridge").join("wfedit-mcp.old-1.exe"), b"x").unwrap();
        assert_eq!(place_bridge(&from, &home), Ok(false));
        let left: Vec<_> = std::fs::read_dir(dir.join("assist-bridge")).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(left, vec![BRIDGE.to_string()], "an old bridge moved aside goes once it is free");
        assert_ne!(bridge_home().parent(), Some(own_dirs()[0].as_path()), "the bridge is not where the assistant's files go");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_key_must_match_exactly() {
        assert!(same_key("abc123", "abc123"));
        assert!(!same_key("abc123", "abc124") && !same_key("abc12", "abc123") && !same_key("", "abc"));
        let (a, b) = (new_key().unwrap(), new_key().unwrap());
        assert_eq!(a.len(), 48);
        assert_ne!(a, b);
    }

    #[test]
    fn the_pointer_is_written_for_its_owner_only() {
        let dir = std::env::temp_dir().join(format!("rh_assist_ptr_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("assist.json");
        write_private(&p, "{\"key\": \"x\"}").unwrap();
        write_private(&p, "{\"key\": \"y\"}").unwrap();
        assert_eq!(std::fs::read_to_string(&p).unwrap(), "{\"key\": \"y\"}");
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "no temporary file left");
        #[cfg(windows)]
        {
            let out = std::process::Command::new("icacls").arg(&p).output().unwrap();
            let text = String::from_utf8_lossy(&out.stdout).to_lowercase();
            assert!(!text.contains("(i)"), "nothing inherited from the folder: {text}");
            assert!(text.lines().filter(|l| l.contains(":(")).count() <= 2, "the owner and the system only: {text}");
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn world_with_map() -> World {
        let mut w = World::new();
        w.init_resource::<History>();
        w.init_resource::<crate::hidden::HideSteps>();
        w.init_resource::<Link>();
        w
    }

    fn step(label: &str, id: u64, before: Option<&str>, after: Option<&str>) -> Group {
        let ent = |t: &str| crate::doc::Ent { kv: vec![("classname".into(), t.into())], subs: String::new() };
        Group { label: label.into(), changes: vec![crate::editor::Change { id, before: before.map(ent), after: after.map(ent) }], ..Default::default() }
    }

    #[test]
    fn a_batch_is_one_undo_step() {
        let mut w = world_with_map();
        w.resource_mut::<History>().undo.push(step("Поставить", 1, None, Some("prop_static")));
        // three commands of the batch, each pushing a step of its own (the third two)
        w.resource_mut::<Link>().batch = Some(Batch::new("забор".into(), 7, 1));
        for (k, n) in [(10u64, 1), (11, 1), (12, 2)] {
            let m = Mark { len: w.resource::<History>().undo.len(), branch: w.resource::<History>().branch, opened: Some(7), conn: 1, counts: true };
            for j in 0..n {
                let mut h = w.resource_mut::<History>();
                h.undo.push(step("Поставить", k * 10 + j, None, Some("prop_static")));
                h.branch += 1;
            }
            after_on(&mut w, m, 7);
        }
        let h = w.resource::<History>();
        assert_eq!(h.undo.len(), 2, "the person's step and one of the assistant's");
        assert_eq!(h.undo[1].label, "Помощник: забор");
        assert_eq!(h.undo[1].changes.len(), 4);
        assert_eq!(h.undo[0].label, "Поставить", "the step before the batch is left alone");
        // without a batch each command is a step of its own, named as the assistant's
        w.resource_mut::<Link>().batch = None;
        let m = Mark { len: 2, branch: w.resource::<History>().branch, opened: Some(7), conn: 1, counts: true };
        {
            let mut h = w.resource_mut::<History>();
            h.undo.push(step("Удалить", 1, Some("prop_static"), None));
            h.branch += 1;
        }
        after_on(&mut w, m, 7);
        let h = w.resource::<History>();
        assert_eq!(h.undo.len(), 3);
        assert_eq!(h.undo[2].label, "Помощник: Удалить");
    }

    #[test]
    fn the_persons_step_in_between_starts_a_new_part() {
        let mut w = world_with_map();
        w.resource_mut::<Link>().batch = Some(Batch::new("дом".into(), 7, 1));
        let push = |w: &mut World, label: &str, id: u64| {
            let mut h = w.resource_mut::<History>();
            h.undo.push(step(label, id, None, Some("x")));
            h.branch += 1;
        };
        let mark = |w: &World| Mark { len: w.resource::<History>().undo.len(), branch: w.resource::<History>().branch, opened: Some(7), conn: 1, counts: true };
        let m = mark(&w);
        push(&mut w, "Стена", 1);
        after_on(&mut w, m, 7);
        push(&mut w, "Покрасить", 2); // the person's own
        let m = mark(&w);
        push(&mut w, "Крыша", 3);
        after_on(&mut w, m, 7);
        let labels: Vec<String> = w.resource::<History>().undo.iter().map(|g| g.label.clone()).collect();
        assert_eq!(labels, ["Помощник: дом", "Покрасить", "Помощник: дом"]);
    }

    #[test]
    fn undo_batch_leaves_the_persons_step_alone() {
        let mut w = world_with_map();
        w.resource_mut::<History>().undo.push(step("Помощник: дом", 1, None, Some("x")));
        w.resource_mut::<History>().undo.push(step("Покрасить", 2, None, Some("x")));
        assert!(undo_batch(&mut w, true, None).unwrap_err().contains("not the assistant's"));
        assert_eq!(w.resource::<History>().undo.len(), 2);
    }

    #[test]
    fn squash_keeps_first_before_and_last_after_of_a_brush() {
        let sc = |b: Option<&str>, a: Option<&str>| crate::editor::SolidChange { id: 5, before: b.map(String::from), after: a.map(String::from), owner: crate::doc::SolidOwner::World };
        let g1 = Group { label: "a".into(), solids: vec![sc(Some("A"), Some("B"))], cordons: Some((None, Some("c1".into()))), ..Default::default() };
        let g2 = Group { label: "b".into(), solids: vec![sc(Some("B"), Some("C"))], cordons: Some((Some("c1".into()), Some("c2".into()))), ..Default::default() };
        let g = squash(vec![g1, g2], "x".into());
        assert_eq!(g.solids.len(), 1);
        assert_eq!((g.solids[0].before.as_deref(), g.solids[0].after.as_deref()), (Some("A"), Some("C")));
        assert_eq!(g.cordons, Some((None, Some("c2".into()))));
    }

    fn after_on(w: &mut World, m: Mark, opened: u64) {
        after_with(w, m, Some(opened));
    }
}
