//! What the assistant may ask for: commands, options and the files it may touch.

use super::*;

/// Commands the assistant never gets, whatever a tools list says, and why.
pub(super) const FORBIDDEN: &[(&str, &str)] = &[
    ("quit", "closes the editor"),
    ("crash_test", "crashes the editor"),
    ("run", "runs any menu command, starting the game among them"),
    ("cubemaps", "starts the game"),
    ("send_pack", "packs and writes files for sending"),
    ("input", "drives the person's mouse and keyboard"),
    ("ui", "drives the person's interface"),
    ("restore", "answers the person's question about lost work"),
    ("project", "changes the game, content and tool folders"),
    ("recent", "changes the person's list of recent maps"),
    ("to_model", "runs the model compiler"),
    ("save", "saves the person's map; saving is theirs"),
    ("save_as", "saves the person's map; saving is theirs"),
    ("variant", "replaces and drops the person's saved variants"),
    ("kit", "changes the person's catalogue kits"),
    ("copy", "writes the person's clipboard"),
    ("cut", "writes the person's clipboard"),
    ("paste", "reads the person's clipboard"),
    ("populate", "lays its result over later frames"),
    ("drop", "lands its result when the physics settles, later"),
    ("assets", "imports and removes the project's content files"),
    ("sound", "plays sounds to the person"),
    ("tool", "switches the person's tool"),
    ("favorite", "changes the person's favourites"),
    ("tags", "changes the person's tags"),
    ("thumbs", "makes catalogue pictures"),
    ("build_settings", "changes the build settings"),
    ("foreign", "changes how foreign content is handled"),
];

/// The folder the assistant's pictures and exports go to, under names the editor picks.
pub fn own_dirs() -> [PathBuf; 1] {
    [crate::app::data::dir().join("assist")]
}

pub struct Roots {
    /// The assistant's own folders; the first one gets files whose path was left out.
    pub own: Vec<PathBuf>,
    /// The open map's folder.
    pub map: Option<PathBuf>,
    /// Where new maps go.
    pub maps: PathBuf,
}

pub(super) fn roots_now() -> Roots {
    Roots { own: own_dirs().to_vec(), map: MAP_DIR.lock().ok().and_then(|m| m.clone()), maps: crate::app::newmap::maps_dir() }
}

pub(super) static MAP_DIR: Mutex<Option<PathBuf>> = Mutex::new(None);

/// Whether `p` lies inside `root`: absolute, no `..`, compared without case on Windows.
pub(super) fn inside(p: &Path, root: &Path) -> bool {
    if !p.is_absolute() || p.components().any(|c| matches!(c, Component::ParentDir | Component::CurDir)) {
        return false;
    }
    let norm = |p: &Path| {
        let s = p.to_string_lossy().replace('/', "\\");
        let s = s.trim_end_matches('\\').to_string();
        if cfg!(windows) { s.to_lowercase() } else { s }
    };
    let (p, r) = (norm(p), norm(root));
    !r.is_empty() && p.len() > r.len() && p.starts_with(&r) && p[r.len()..].starts_with('\\')
}

/// Where a path really leads: its longest existing part resolved through links, the rest as written.
pub(super) fn real(p: &Path) -> PathBuf {
    let mut head = p.to_path_buf();
    let mut tail = Vec::new();
    loop {
        if let Ok(c) = std::fs::canonicalize(&head) {
            return tail.iter().rev().fold(c, |acc, part| acc.join(part));
        }
        match (head.file_name().map(|n| n.to_os_string()), head.parent().map(Path::to_path_buf)) {
            (Some(n), Some(up)) => {
                tail.push(n);
                head = up;
            }
            _ => return p.to_path_buf(),
        }
    }
}

pub(super) fn stamp() -> u128 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0)
}


/// Properties a module's schema lists that the assistant is not offered: file names and folders it would choose.
const TRIM: &[(&str, &[&str])] = &[
    ("render_view", &["dir", "name"]),
    ("pick", &["dir", "name"]),
    ("inspect_object", &["dir", "name"]),
    ("look_at", &["dir", "name"]),
    ("fly_to", &["dir", "name"]),
    ("render_area", &["dir", "name"]),
    ("top_view", &["dir", "name"]),
    ("walkthrough", &["dir", "name"]),
];

/// The tools as the assistant gets them: without the forbidden commands and the trimmed properties.
pub(super) fn restrict(mut t: Vec<(&'static str, &'static str, Value)>) -> Vec<(&'static str, &'static str, Value)> {
    t.retain(|(n, _, _)| !FORBIDDEN.iter().any(|(f, _)| f == n));
    for (n, _, s) in t.iter_mut() {
        if let Some((_, gone)) = TRIM.iter().find(|(c, _)| c == n) {
            if let Some(p) = s.get_mut("properties").and_then(Value::as_object_mut) {
                for g in *gone {
                    p.remove(*g);
                }
            }
        }
    }
    t
}

fn schemas() -> &'static std::collections::HashMap<&'static str, Value> {
    static S: std::sync::OnceLock<std::collections::HashMap<&'static str, Value>> = std::sync::OnceLock::new();
    S.get_or_init(|| tools().into_iter().map(|(n, _, s)| (n, s)).collect())
}

/// `v` against the part of JSON Schema the tools use: type, enum, anyOf/oneOf, properties, required, items,
/// minItems/maxItems, additionalProperties. A property the schema does not list is refused, nested ones too:
/// the schema is the whole of what the assistant may send.
pub(super) fn conform(v: &Value, s: &Value, at: &str) -> Result<(), String> {
    if let Some(alts) = s.get("anyOf").or_else(|| s.get("oneOf")).and_then(Value::as_array) {
        return if alts.iter().any(|a| conform(v, a, at).is_ok()) { Ok(()) } else { Err(format!("`{at}`: not one of the allowed forms")) };
    }
    if let Some(e) = s.get("enum").and_then(Value::as_array) {
        if !e.contains(v) {
            let list: Vec<String> = e.iter().map(|x| x.to_string()).collect();
            return Err(format!("`{at}`: {v} is not one of {}", list.join(", ")));
        }
    }
    let is = |t: &str| match t {
        "object" => v.is_object(),
        "array" => v.is_array(),
        "string" => v.is_string(),
        "number" => v.is_number(),
        "integer" => v.is_i64() || v.is_u64(),
        "boolean" => v.is_boolean(),
        "null" => v.is_null(),
        _ => false,
    };
    let typed = match s.get("type") {
        Some(Value::String(t)) => is(t),
        Some(Value::Array(ts)) => ts.iter().filter_map(Value::as_str).any(is),
        _ => true,
    };
    if !typed {
        return Err(format!("`{at}`: expected {}", s["type"]));
    }
    match v {
        Value::Object(o) => {
            let props = s.get("properties").and_then(Value::as_object);
            for (k, x) in o {
                let sub = format!("{at}.{k}");
                match (props.and_then(|p| p.get(k)), s.get("additionalProperties")) {
                    (Some(ps), _) => conform(x, ps, &sub)?,
                    (None, Some(extra)) if extra.is_object() => conform(x, extra, &sub)?,
                    _ => return Err(format!("`{sub}`: not a field of this command (the tools list has every field)")),
                }
            }
            for r in s.get("required").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str) {
                if !o.contains_key(r) {
                    return Err(format!("`{at}.{r}` is required"));
                }
            }
        }
        Value::Array(a) => {
            let n = |k: &str| s.get(k).and_then(Value::as_u64).map(|x| x as usize);
            if n("minItems").is_some_and(|m| a.len() < m) || n("maxItems").is_some_and(|m| a.len() > m) {
                return Err(format!("`{at}`: wrong number of items ({})", a.len()));
            }
            if let Some(it) = s.get("items") {
                for (i, x) in a.iter().enumerate() {
                    conform(x, it, &format!("{at}[{i}]"))?;
                }
            }
        }
        _ => {}
    }
    Ok(())
}

/// A path the assistant may read: absolute, local, no `..`, and where it really leads lies in the maps folder,
/// the open map's folder or the assistant's folder, with one of `exts`. The answer does not tell whether a
/// file outside exists.
pub(super) fn readable(p: &str, roots: &Roots, exts: &[&str]) -> Result<(), String> {
    let refuse = || Err(format!("`path` must be a {} file in the editor's maps folder, the open map's folder or the assistant folder", exts.join("/")));
    let path = Path::new(p);
    let unc = p.starts_with("\\\\") || p.starts_with("//");
    if unc || !path.is_absolute() || path.components().any(|c| matches!(c, Component::ParentDir | Component::CurDir)) {
        return refuse();
    }
    if !path.extension().and_then(|x| x.to_str()).is_some_and(|x| exts.iter().any(|e| e.eq_ignore_ascii_case(x))) {
        return refuse();
    }
    let rooms: Vec<&Path> = roots.own.iter().map(PathBuf::as_path).chain(roots.map.as_deref()).chain(std::iter::once(roots.maps.as_path())).collect();
    let real_p = real(path);
    if rooms.iter().any(|r| inside(path, r) && inside(&real_p, &real(r))) { Ok(()) } else { refuse() }
}

/// Whether `p` really lies in the assistant's folder: for pictures a request names only through a file (an MTL).
pub fn in_own_dir(p: &Path) -> bool {
    own_file(p, crate::assist_blend::PICTURES)
}

/// Whether `p` really lies in the assistant's folder and is one of `exts`: for files a request names only
/// through another file (an OBJ's MTL, an MTL's pictures).
pub fn own_file(p: &Path, exts: &[&str]) -> bool {
    let own = own_dirs();
    let r = Roots { own: own.to_vec(), map: None, maps: own[0].clone() };
    readable(&p.to_string_lossy(), &r, exts).is_ok()
}

/// Turns a request of the assistant down, or lets it through. The request must fit its tool's schema
/// exactly; a command that names an operation must name it (no defaults are trusted); input files come only
/// from the map folders; files it makes get a name the editor picks in the assistant folder.
pub fn check(req: &mut Value, roots: &Roots) -> Result<(), String> {
    let Some(o) = req.as_object_mut() else { return Err("a request is a JSON object with \"cmd\"".into()) };
    let cmd = o.remove("cmd").and_then(|c| c.as_str().map(str::to_string)).unwrap_or_default();
    let back = |o: &mut Map<String, Value>| {
        o.insert("cmd".into(), json!(cmd));
    };
    if let Some((_, why)) = FORBIDDEN.iter().find(|(c, _)| *c == cmd) {
        return Err(format!("`{cmd}` is not available to the assistant: it {why}"));
    }
    let Some(schema) = schemas().get(cmd.as_str()) else {
        return Err(format!("unknown command `{cmd}`: the tools list has every command the assistant can use"));
    };
    let args = Value::Object(std::mem::take(o));
    let fits = conform(&args, schema, &cmd).and_then(|_| {
        let has_op = schema.pointer("/properties/op/enum").is_some();
        if has_op && args.get("op").is_none() { Err(format!("`{cmd}`: give `op`, one of the tools list's values")) } else { Ok(()) }
    });
    let Value::Object(args) = args else { unreachable!() };
    *o = args;
    back(o);
    fits?;
    let path = o.get("path").and_then(Value::as_str).map(str::to_string);
    match (cmd.as_str(), o.get("op").and_then(Value::as_str)) {
        ("open", _) | ("app", Some("open")) | ("import_vmf", _) => {
            if let Some(p) = &path {
                readable(p, roots, &["vmf"])?;
            }
        }
        ("heightmap", Some("load")) => readable(path.as_deref().unwrap_or(""), roots, &["png", "jpg", "jpeg", "bmp", "tga"])?,
        ("import_model", _) => {
            let own = Roots { own: roots.own.clone(), map: None, maps: roots.own[0].clone() };
            for (p, exts) in crate::assist_blend::input_paths(o) {
                readable(&p, &own, exts).map_err(|_| format!("`{p}` must be a {} file in the assistant folder", exts.join("/")))?;
            }
        }
        _ => {}
    }
    // the files it makes: a fresh name in its own folder, never one it chose
    let ext = match cmd.as_str() {
        "shot" | "window_shot" | "minimap" => Some("png"),
        "export_vmf" => Some("vmf"),
        "export_region" => Some("obj"),
        _ => None,
    };
    if let Some(ext) = ext {
        let dir = &roots.own[0];
        std::fs::create_dir_all(dir).map_err(|e| format!("assistant folder: {e}"))?;
        static N: AtomicU64 = AtomicU64::new(0);
        let name = format!("{cmd}-{}-{}.{ext}", stamp(), N.fetch_add(1, Ordering::Relaxed));
        o.insert("path".into(), json!(real(dir).join(name).display().to_string()));
    }
    Ok(())
}

/// The same rules once more on the parsed command, for the options that reach outside the map: whatever the
/// schema says, these never run for the assistant.
pub fn guard(a: &Action) -> Result<(), String> {
    use crate::app::AppReq;
    let no = |why: &str| Err(format!("not available to the assistant: {why}"));
    match a {
        Action::Compile(r) if r.op != "status" => no("builds run the compilers and may copy the map into the game; the person starts them"),
        Action::ToModel(_) | Action::Cubemaps(_) | Action::SendPack(_) => no("it runs outside programs"),
        Action::Opt(r) if r.op.starts_with("nav") || matches!(r.op.as_str(), "wait" | "detail_check" | "detail_apply" | "disp_apply") => {
            no("this op runs outside programs, changes the settings or applies a change later")
        }
        Action::Ready(r) if !matches!(r.op.as_deref(), Some("state" | "scan" | "close")) => no("the leak check runs the compiler; the person starts it"),
        Action::Open { force: true, .. } => no("`force` drops the person's unsaved changes"),
        Action::NewMap(r) if r.force => no("`force` drops the person's unsaved changes"),
        Action::App(AppReq::State | AppReq::Close { force: false }) => Ok(()),
        Action::App(AppReq::Open { force, .. }) if !*force => Ok(()),
        Action::App(_) => no("only state, open and close of the app, without force"),
        Action::Save { .. } | Action::SaveAs(_) => no("saving is the person's"),
        Action::Tone(r) if r.op == "bake" => no("it writes and deletes content files"),
        Action::History { goto: Some(_) } => no("moving through the whole history undoes the person's steps too"),
        Action::Settings { set: Some(_) } => no("the settings are the person's"),
        Action::Quit | Action::CrashTest { .. } | Action::Run { .. } | Action::Input { .. } | Action::Ui(_) | Action::Restore { .. } | Action::Project(_) | Action::Recent(_) => no("it reaches outside the map"),
        _ => Ok(()),
    }
}

/// Commands that only read: they run even while the editor waits for the person.
const READS: &[&str] = &[
    "find_gaps", "find_stretched", "walk_map", "walk_path", "find_floating", "nearby", "describe_area", "region_grid", "scene_usage", "group_info",
    "status", "list", "where", "raycast", "stats", "limits", "explain", "measure", "history", "leak", "objhist", "catalog", "settings", "collab", "perf", "get_selection", "get_region",
    "find_space", "check_collisions", "validate_map", "optimize_report", "render_view", "pick", "shot", "window_shot", "batch_end",
    "inspect_object", "look_at", "fly_to", "render_area", "top_view", "walkthrough", "trace_ray", "export_region", "model_info",
];

/// While a question, a dialog or a lesson waits for the person, the assistant only reads.
pub fn not_waiting(world: &World, o: &Origin) -> Result<(), String> {
    if READS.contains(&o.cmd.as_str()) {
        return Ok(());
    }
    match crate::handoff::waiting(world) {
        Some(why) => Err(format!("the editor is waiting for the user ({why}); only reading commands run until they answer")),
        None => Ok(()),
    }
}
