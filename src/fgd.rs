//! The game's entity descriptions (FGD): every class with its keys, choices, flags, inputs and outputs, read
//! from the game's `bin/*.fgd` (garrysmod.fgd includes halflife2.fgd and base.fgd). The cards of game objects
//! without a hand-made block are made from them.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Key {
    /// As the FGD writes it; the VMF keeps the same spelling.
    pub name: String,
    /// The type in lower case: string, integer, float, choices, flags, color255, studio, sound, target_destination…
    pub kind: String,
    pub label: String,
    pub default: String,
    pub desc: String,
    pub choices: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Flag {
    pub bit: u32,
    pub label: String,
    pub on: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Class {
    pub name: String,
    pub solid: bool,
    pub base_only: bool,
    pub desc: String,
    pub keys: Vec<Key>,
    pub flags: Vec<Flag>,
    pub inputs: Vec<(String, String)>,
    pub outputs: Vec<(String, String)>,
    bases: Vec<String>,
}

impl Class {
    #[cfg_attr(not(test), allow(dead_code))]
    pub fn key(&self, name: &str) -> Option<&Key> {
        self.keys.iter().find(|k| k.name.eq_ignore_ascii_case(name))
    }

    /// The first sentence of the description, for a list row.
    pub fn line(&self) -> String {
        let d = self.desc.replace("\\n", " ");
        let d = d.trim();
        let end = d.find(". ").map(|i| i + 1).unwrap_or(d.len());
        d[..end].trim().to_string()
    }
}

#[derive(Default, Debug)]
pub struct Fgd {
    classes: HashMap<String, Class>,
    pub files: Vec<PathBuf>,
}

impl Fgd {
    pub fn class(&self, name: &str) -> Option<&Class> {
        self.classes.get(&name.to_ascii_lowercase()).filter(|c| !c.base_only)
    }

    /// Placeable classes, by name.
    pub fn list(&self) -> Vec<&Class> {
        let mut v: Vec<&Class> = self.classes.values().filter(|c| !c.base_only && c.name != "worldspawn").collect();
        v.sort_by(|a, b| a.name.cmp(&b.name));
        v
    }

    /// Reads `files` in order (each with what it includes, once); later classes replace earlier ones.
    pub fn read(files: &[PathBuf]) -> Fgd {
        let mut raw: Vec<Class> = Vec::new();
        let mut seen = HashSet::new();
        let mut read_from = Vec::new();
        for f in files {
            load_file(f, &mut raw, &mut seen, &mut read_from, 0, &mut 0);
        }
        let mut f = Fgd::from_classes(raw);
        f.files = read_from;
        f
    }

    #[cfg_attr(not(test), allow(dead_code))]
    pub fn parse(text: &str) -> Fgd {
        let mut raw = Vec::new();
        parse_into(text, &mut raw, &mut |_| {});
        Fgd::from_classes(raw)
    }

    fn from_classes(raw: Vec<Class>) -> Fgd {
        let mut by: HashMap<String, Class> = HashMap::new();
        for c in raw {
            by.insert(c.name.to_ascii_lowercase(), c);
        }
        let names: Vec<String> = by.keys().cloned().collect();
        let mut done: HashMap<String, Class> = HashMap::new();
        for n in names {
            resolve(&n, &by, &mut done, 0);
        }
        Fgd { classes: done, files: Vec::new() }
    }
}

/// Includes deeper than this, or more text than [`MAX_BYTES`] in all, are not read.
const MAX_DEPTH: usize = 16;
const MAX_BYTES: usize = 32 << 20;

/// `a/b/../c` as `a/c`, so one file reached by two spellings is read once.
fn normal(p: &Path) -> PathBuf {
    if let Ok(c) = std::fs::canonicalize(p) {
        return c;
    }
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            other => out.push(other),
        }
    }
    out
}

/// UTF-8 when the bytes are that; else the old Windows code page the stock files use (their ©).
fn decode(bytes: &[u8]) -> String {
    if let Ok(s) = std::str::from_utf8(bytes) {
        return s.to_string();
    }
    const HIGH: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ',
    ];
    bytes.iter().map(|&b| if (0x80..0xa0).contains(&b) { HIGH[(b - 0x80) as usize] } else { b as char }).collect()
}

/// The file when it fits in `left` bytes: the size is asked first, and no more than that is ever read.
/// `Err(true)` when it is bigger, `Err(false)` when it cannot be read.
fn read_bounded(path: &Path, left: usize) -> Result<Vec<u8>, bool> {
    use std::io::Read;
    let f = std::fs::File::open(path).map_err(|_| false)?;
    if f.metadata().map_err(|_| false)?.len() > left as u64 {
        return Err(true);
    }
    let mut bytes = Vec::new();
    f.take(left as u64 + 1).read_to_end(&mut bytes).map_err(|_| false)?;
    if bytes.len() > left {
        return Err(true);
    }
    Ok(bytes)
}

fn load_file(path: &Path, raw: &mut Vec<Class>, seen: &mut HashSet<PathBuf>, read_from: &mut Vec<PathBuf>, depth: usize, total: &mut usize) {
    if depth > MAX_DEPTH || !seen.insert(normal(path)) {
        return;
    }
    let bytes = match read_bounded(path, MAX_BYTES.saturating_sub(*total)) {
        Ok(b) => b,
        Err(true) => {
            crate::wlog!("описания игровых объектов: больше {} МБ, {} не прочитан", MAX_BYTES >> 20, path.display());
            return;
        }
        Err(false) => return,
    };
    *total += bytes.len();
    let text = decode(&bytes);
    let dir = path.parent().map(Path::to_path_buf).unwrap_or_default();
    let mut includes = Vec::new();
    let mut own = Vec::new();
    parse_into(&text, &mut own, &mut |inc| includes.push(dir.join(inc)));
    for inc in includes {
        load_file(&inc, raw, seen, read_from, depth + 1, total);
    }
    raw.extend(own);
    read_from.push(path.to_path_buf());
}

fn resolve(name: &str, by: &HashMap<String, Class>, done: &mut HashMap<String, Class>, depth: usize) -> Option<Class> {
    if let Some(c) = done.get(name) {
        return Some(c.clone());
    }
    let own = by.get(name)?;
    let mut out = Class { name: own.name.clone(), solid: own.solid, base_only: own.base_only, desc: own.desc.clone(), ..Default::default() };
    if depth < 32 {
        for b in &own.bases {
            if let Some(bc) = resolve(&b.to_ascii_lowercase(), by, done, depth + 1) {
                merge(&mut out, &bc);
            }
        }
    }
    merge(&mut out, own);
    done.insert(name.to_string(), out.clone());
    Some(out)
}

fn merge(into: &mut Class, from: &Class) {
    for k in &from.keys {
        match into.keys.iter_mut().find(|x| x.name.eq_ignore_ascii_case(&k.name)) {
            Some(x) => *x = k.clone(),
            None => into.keys.push(k.clone()),
        }
    }
    for f in &from.flags {
        match into.flags.iter_mut().find(|x| x.bit == f.bit) {
            Some(x) => *x = f.clone(),
            None => into.flags.push(f.clone()),
        }
    }
    into.flags.sort_by_key(|f| f.bit);
    for (list, add) in [(&mut into.inputs, &from.inputs), (&mut into.outputs, &from.outputs)] {
        for (n, d) in add {
            if !list.iter().any(|(x, _)| x.eq_ignore_ascii_case(n)) {
                list.push((n.clone(), d.clone()));
            }
        }
    }
}

// ------------------------------------------------------------------------------------------ the parser

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Str(String),
    Word(String),
    P(char),
}

fn tokens(text: &str) -> Vec<Tok> {
    let b: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c.is_whitespace() {
            i += 1;
        } else if c == '/' && b.get(i + 1) == Some(&'/') {
            while i < b.len() && b[i] != '\n' {
                i += 1;
            }
        } else if c == '"' {
            let mut s = String::new();
            i += 1;
            while i < b.len() && b[i] != '"' {
                s.push(b[i]);
                i += 1;
            }
            i += 1;
            out.push(Tok::Str(s));
        } else if "()[]:=,@+".contains(c) {
            out.push(Tok::P(c));
            i += 1;
        } else {
            let mut s = String::new();
            while i < b.len() && !b[i].is_whitespace() && !"()[]:=,@+\"".contains(b[i]) {
                s.push(b[i]);
                i += 1;
            }
            out.push(Tok::Word(s));
        }
    }
    out
}

struct P {
    t: Vec<Tok>,
    i: usize,
}

impl P {
    fn peek(&self) -> Option<&Tok> {
        self.t.get(self.i)
    }
    fn peek_at(&self, k: usize) -> Option<&Tok> {
        self.t.get(self.i + k)
    }
    fn next(&mut self) -> Option<Tok> {
        let t = self.t.get(self.i).cloned();
        self.i += 1;
        t
    }
    fn is(&self, c: char) -> bool {
        self.peek() == Some(&Tok::P(c))
    }
    fn eat(&mut self, c: char) -> bool {
        let y = self.is(c);
        if y {
            self.i += 1;
        }
        y
    }
    /// A string glued with `+`, a bare word, or nothing.
    fn value(&mut self) -> String {
        match self.peek().cloned() {
            Some(Tok::Str(s)) => {
                self.i += 1;
                let mut s = s;
                while self.is('+') && matches!(self.peek_at(1), Some(Tok::Str(_))) {
                    self.i += 1;
                    if let Some(Tok::Str(more)) = self.next() {
                        s.push_str(&more);
                    }
                }
                s
            }
            Some(Tok::Word(w)) => {
                self.i += 1;
                w
            }
            _ => String::new(),
        }
    }
    /// Skips a bracketed block, nested ones too; the opening bracket is next.
    fn skip_block(&mut self, open: char, close: char) {
        if !self.eat(open) {
            return;
        }
        let mut depth = 1;
        while let Some(t) = self.next() {
            match t {
                Tok::P(c) if c == open => depth += 1,
                Tok::P(c) if c == close => {
                    depth -= 1;
                    if depth == 0 {
                        return;
                    }
                }
                _ => {}
            }
        }
    }
}

fn parse_into(text: &str, out: &mut Vec<Class>, include: &mut dyn FnMut(&str)) {
    let mut p = P { t: tokens(text), i: 0 };
    while let Some(t) = p.next() {
        if t != Tok::P('@') {
            continue;
        }
        let Some(Tok::Word(kind)) = p.next() else { continue };
        let kind = kind.to_ascii_lowercase();
        match kind.as_str() {
            "include" => {
                let f = p.value();
                include(&f);
            }
            "mapsize" => p.skip_block('(', ')'),
            "materialexclusion" => p.skip_block('[', ']'),
            "autovisgroup" => {
                p.eat('=');
                p.value();
                p.skip_block('[', ']');
            }
            k if k.ends_with("class") => {
                if let Some(c) = class(&mut p, &kind) {
                    out.push(c);
                }
            }
            _ => {}
        }
    }
}

fn class(p: &mut P, kind: &str) -> Option<Class> {
    let mut bases = Vec::new();
    // helpers up to the «=»: base(...), size(...), studio("..."), iconsprite(...), sphere(...), color(...)…
    while let Some(t) = p.peek().cloned() {
        match t {
            Tok::P('=') => {
                p.i += 1;
                break;
            }
            Tok::Word(w) => {
                p.i += 1;
                if p.is('(') {
                    if w.eq_ignore_ascii_case("base") {
                        p.i += 1;
                        while let Some(t) = p.next() {
                            match t {
                                Tok::P(')') => break,
                                Tok::Word(b) => bases.push(b),
                                _ => {}
                            }
                        }
                    } else {
                        p.skip_block('(', ')');
                    }
                }
            }
            Tok::P('@') | Tok::P('[') => return None,
            _ => p.i += 1,
        }
    }
    let Some(Tok::Word(name)) = p.next() else { return None };
    let mut desc = String::new();
    if p.eat(':') {
        desc = p.value();
    }
    let mut c = Class { name, solid: kind == "solidclass", base_only: kind == "baseclass", desc, bases, ..Default::default() };
    if !p.eat('[') {
        return Some(c);
    }
    loop {
        match p.peek().cloned() {
            None => break,
            Some(Tok::P(']')) => {
                p.i += 1;
                break;
            }
            Some(Tok::Word(w)) if (w.eq_ignore_ascii_case("input") || w.eq_ignore_ascii_case("output")) && matches!(p.peek_at(1), Some(Tok::Word(_))) => {
                p.i += 1;
                let Some(Tok::Word(n)) = p.next() else { continue };
                p.skip_block('(', ')');
                let d = if p.eat(':') { p.value() } else { String::new() };
                if w.eq_ignore_ascii_case("input") { c.inputs.push((n, d)) } else { c.outputs.push((n, d)) }
            }
            Some(Tok::Word(n)) if p.peek_at(1) == Some(&Tok::P('(')) => {
                p.i += 2;
                let kind = match p.next() {
                    Some(Tok::Word(k)) => k.to_ascii_lowercase(),
                    _ => String::new(),
                };
                p.eat(')');
                while matches!(p.peek(), Some(Tok::Word(w)) if w.eq_ignore_ascii_case("readonly") || w.eq_ignore_ascii_case("report")) {
                    p.i += 1;
                }
                let mut fields: Vec<String> = Vec::new();
                while p.eat(':') {
                    if p.is(':') || p.is('=') || p.is(']') {
                        fields.push(String::new());
                    } else {
                        fields.push(p.value());
                    }
                }
                let mut key = Key {
                    name: n,
                    kind: kind.clone(),
                    label: fields.first().cloned().unwrap_or_default(),
                    default: fields.get(1).cloned().unwrap_or_default(),
                    desc: fields.get(2).cloned().unwrap_or_default(),
                    choices: Vec::new(),
                };
                if p.eat('=') && p.eat('[') {
                    while !p.is(']') && p.peek().is_some() {
                        let v = p.value();
                        if !p.eat(':') {
                            // a stray token: step over it
                            if v.is_empty() {
                                p.i += 1;
                            }
                            continue;
                        }
                        let label = p.value();
                        let on = if p.eat(':') { p.value() != "0" } else { false };
                        if kind == "flags" {
                            if let Ok(bit) = v.trim().parse::<u32>() {
                                c.flags.push(Flag { bit, label, on });
                            }
                        } else {
                            key.choices.push((v, label));
                        }
                    }
                    p.eat(']');
                }
                if kind != "flags" {
                    if key.label.is_empty() {
                        key.label = key.name.clone();
                    }
                    c.keys.push(key);
                }
            }
            Some(_) => p.i += 1,
        }
    }
    Some(c)
}

// ------------------------------------------------------------------------------------------ the game's FGDs

static LOADED: OnceLock<Mutex<Option<(PathBuf, Arc<Fgd>)>>> = OnceLock::new();

/// The FGD files of a game folder (GarrysMod): garrysmod.fgd first, which includes the others; else every
/// FGD in `bin`.
pub fn files_of(game: &Path) -> Vec<PathBuf> {
    let bin = game.join("bin");
    let main = bin.join("garrysmod.fgd");
    if main.is_file() {
        return vec![main];
    }
    let mut v: Vec<PathBuf> = std::fs::read_dir(&bin).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("fgd"))).collect();
    v.sort();
    v
}

/// The descriptions of `game`'s classes, read once per game folder.
pub fn of_game(game: Option<&Path>) -> Option<Arc<Fgd>> {
    let game = game?;
    let m = LOADED.get_or_init(|| Mutex::new(None));
    if let Some((p, f)) = m.lock().unwrap().as_ref() {
        if p == game {
            return Some(f.clone());
        }
    }
    // read without the lock: the cards ask for what is loaded while this runs
    let files = files_of(game);
    if files.is_empty() {
        return None;
    }
    let t = std::time::Instant::now();
    let f = Arc::new(Fgd::read(&files));
    crate::wlog!("описания игровых объектов: {} классов из {} файлов за {} мс", f.classes.len(), f.files.len(), t.elapsed().as_millis());
    *m.lock().unwrap() = Some((game.to_path_buf(), f.clone()));
    Some(f)
}

/// What was last read, without reading anything.
pub fn current() -> Option<Arc<Fgd>> {
    LOADED.get().and_then(|m| m.lock().unwrap().as_ref().map(|(_, f)| f.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn includes_of_itself_and_old_code_page() {
        let d = std::env::temp_dir().join(format!("rh_fgd_{}", std::process::id()));
        std::fs::create_dir_all(d.join("sub")).unwrap();
        let a = d.join("a.fgd");
        let mut bytes = b"@include \"sub/../a.fgd\"\n@include \"./a.fgd\"\n@PointClass = thing_a : \"Thing \xa9 \" []\n".to_vec();
        bytes.extend_from_slice(b"\n");
        std::fs::write(&a, &bytes).unwrap();
        let f = Fgd::read(&[a.clone()]);
        assert!(f.class("thing_a").is_some());
        assert_eq!(f.class("thing_a").unwrap().desc.trim(), "Thing ©");
        std::fs::write(d.join("u.fgd"), "@PointClass = thing_u : \"Ящик\" []\n").unwrap();
        assert_eq!(Fgd::read(&[d.join("u.fgd")]).class("thing_u").unwrap().desc, "Ящик");
        // a file over what is left is refused by its size, not read
        assert_eq!(read_bounded(&a, bytes.len()).map(|b| b.len()), Ok(bytes.len()));
        assert_eq!(read_bounded(&a, bytes.len() - 1), Err(true));
        assert_eq!(read_bounded(&d.join("none.fgd"), 100), Err(false));
        let _ = std::fs::remove_dir_all(&d);
    }
    const SAMPLE: &str = r#"
// comment
@BaseClass = Targetname
[
	targetname(target_source) : "Name" : : "The name that other entities refer to this entity by."
	input Kill(void) : "Removes this entity from the world."
]
@BaseClass base(Targetname) = Trigger
[
	spawnflags(flags) =
	[
		1: "Clients" : 1
		2: "NPCs" : 0
	]
	output OnStartTouch(void) : "Fired when touched."
]
@SolidClass base(Trigger, Targetname) = trigger_hurt :
	"A trigger volume that " +
	"damages entities."
[
	master(string) : "Master (Obsolete)" : : "Legacy"
	damage(integer) : "Damage" : 10 : "The amount of damage."
	damagetype(choices) : "Damage Type" : 0 =
	[
		0 : "GENERIC"
		8 : "BURN"
	]
	spawnflags(flags) =
	[
		2: "NPCs too" : 1
	]
]
@PointClass base(Targetname) sphere(radius) size(-8 -8 -8, 8 8 8) = point_message :
	"An entity that displays a text message in the world, at its origin."
[
	message(string) : "Entity Message"
	radius(integer) : "Show message radius" : 128 : "Distance."
	color(color255) readonly : "Color" : "255 255 255"
]
@AutoVisGroup = "Brushes"
[
	"Triggers"
	[
		"trigger_hurt"
	]
]
"#;

    #[test]
    fn reads_keys_choices_flags_and_bases() {
        let f = Fgd::parse(SAMPLE);
        let h = f.class("TRIGGER_HURT").unwrap();
        assert!(h.solid);
        assert_eq!(h.desc, "A trigger volume that damages entities.");
        let names: Vec<&str> = h.keys.iter().map(|k| k.name.as_str()).collect();
        assert_eq!(names, ["targetname", "master", "damage", "damagetype"]);
        assert_eq!(h.key("master").unwrap().default, "");
        assert_eq!(h.key("master").unwrap().desc, "Legacy");
        assert_eq!(h.key("damage").unwrap().default, "10");
        assert_eq!(h.key("damagetype").unwrap().choices, vec![("0".to_string(), "GENERIC".to_string()), ("8".to_string(), "BURN".to_string())]);
        assert_eq!(h.flags, vec![Flag { bit: 1, label: "Clients".into(), on: true }, Flag { bit: 2, label: "NPCs too".into(), on: true }]);
        assert_eq!(h.outputs[0].0, "OnStartTouch");
        assert_eq!(h.inputs[0].0, "Kill");
        assert!(f.class("Trigger").is_none(), "a base class is not placed");
        let m = f.class("point_message").unwrap();
        assert!(!m.solid);
        assert_eq!(m.key("message").unwrap().label, "Entity Message");
        assert_eq!(m.key("radius").unwrap().default, "128");
        assert_eq!(m.key("color").unwrap().kind, "color255");
        assert_eq!(m.line(), "An entity that displays a text message in the world, at its origin.");
        assert_eq!(f.list().len(), 2);
    }

    #[test]
    fn reads_the_games_own_files_when_they_are_here() {
        let game = Path::new("C:/Program Files (x86)/Steam/steamapps/common/GarrysMod");
        let files = files_of(game);
        if files.is_empty() {
            return;
        }
        let f = Fgd::read(&files);
        assert!(f.files.len() >= 3, "{:?}", f.files);
        for c in ["info_player_start", "weapon_smg1", "item_healthkit", "npc_citizen", "trigger_hurt", "trigger_push", "trigger_teleport", "info_teleport_destination", "point_message", "env_hudhint", "prop_physics", "lua_run", "ambient_generic"] {
            assert!(f.class(c).is_some(), "{c}");
        }
        assert!(f.list().len() > 300);
        let hurt = f.class("trigger_hurt").unwrap();
        assert!(hurt.flags.iter().any(|x| x.bit == 1 && x.on), "Clients on by default");
        assert!(hurt.key("damagetype").unwrap().choices.len() > 10);
        let push = f.class("trigger_push").unwrap();
        assert_eq!(push.key("speed").unwrap().default, "40");
        let cit = f.class("npc_citizen").unwrap();
        assert!(cit.key("additionalequipment").is_some());
    }
}
