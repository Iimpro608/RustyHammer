//! Model catalogue: the palette's sources and categories (exported by scripts/wf_export.py), favourites,
//! recent picks, and thumbnails rendered offscreen once and kept on disk.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::RenderLayers;
use bevy::camera::{ClearColorConfig, RenderTarget};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::image::{CompressedImageFormats, ImageSampler, ImageType};
use bevy::prelude::*;
use bevy::render::render_resource::{TextureFormat, TextureUsages};
use bevy::render::view::screenshot::{Screenshot, ScreenshotCaptured, save_to_disk};
use serde::{Deserialize, Serialize};

use crate::assets::Lib;
use crate::editor::{self, Ents};
use crate::findwords::{self, Query};
use crate::owner::{self, Proc};
use crate::render::WfMaterial;
use crate::scene::{self, AssetBatch};
use crate::tagger;

#[derive(Deserialize, Clone, Debug)]
pub struct Item {
    pub path: String,
    pub pack: String,
    pub pack_title: String,
    pub cat: String,
    pub cat_label: String,
    pub banned: bool,
    #[serde(rename = "static")]
    pub static_prop: bool,
    #[serde(default)]
    pub on_map: bool,
    #[serde(default)]
    pub lo: [f32; 3],
    #[serde(default)]
    pub hi: [f32; 3],
}

#[derive(Deserialize)]
struct CatFile {
    items: Vec<Item>,
    cats: Vec<CatLabel>,
    bans: Vec<CatLabel>,
}

#[derive(Deserialize, Clone)]
pub struct CatLabel {
    pub code: String,
    pub label: String,
}

#[derive(Serialize, Deserialize, Default)]
struct Prefs {
    favorites: BTreeSet<String>,
    recent: Vec<String>,
    #[serde(default)]
    tag_fix: HashMap<String, tagger::Fix>,
    #[serde(default)]
    names: HashMap<String, String>,
    #[serde(default)]
    kits: BTreeMap<String, Vec<String>>,
    /// The owner's names for sets of brushes, by brush hash.
    #[serde(default)]
    structures: BTreeMap<String, Vec<String>>,
}

pub enum ThumbState {
    Waiting,
    Ready(Handle<Image>),
    Failed,
}

pub enum LoadState {
    Exporting(Proc, Instant),
    Ready,
    Failed(String),
}

#[derive(Resource)]
pub struct Catalog {
    pub state: LoadState,
    pub items: Vec<Item>,
    index: HashMap<String, usize>,
    pub cats: Vec<CatLabel>,
    pub bans: Vec<CatLabel>,
    pub favorites: BTreeSet<String>,
    pub recent: Vec<String>,
    pub thumbs: HashMap<String, ThumbState>,
    /// The driver tick each ready thumbnail was last asked for, for [`THUMB_KEEP`].
    thumb_used: HashMap<String, u64>,
    thumb_tick: u64,
    queue: VecDeque<String>,
    loading: HashSet<String>,
    attempts: HashMap<String, u32>,
    rx: Mutex<mpsc::Receiver<(Vec<String>, AssetBatch)>>,
    tx: mpsc::Sender<(Vec<String>, AssetBatch)>,
    slots: Vec<Option<Slot>>,
    pub dir: PathBuf,
    cache_json: PathBuf,
    pub rendered: usize,
    /// Cached PNGs are decoded on a worker: requests out, images back (None for a file that would not decode).
    png_tx: mpsc::Sender<(String, PathBuf)>,
    png_rx: Mutex<mpsc::Receiver<(String, Option<Image>)>>,
    decoding: usize,
    /// Thumbnails whose cached file was bad and are drawn again once; when each failed, so it can be tried later.
    redraw: HashSet<String>,
    failed_at: HashMap<String, Instant>,
    pub tags: HashMap<String, tagger::Auto>,
    pub tag_fix: HashMap<String, tagger::Fix>,
    /// The owner's Russian names for models.
    pub names: HashMap<String, String>,
    /// The owner's model sets ("деревня"), by name.
    pub kits: BTreeMap<String, Vec<String>>,
    pub structures: BTreeMap<String, Vec<String>>,
    tag_rx: Option<Mutex<mpsc::Receiver<(HashMap<String, tagger::Auto>, usize, f32)>>>,
    pub tag_state: TagState,
    /// Goes up whenever tags, names or favourites change, so views can cache their lists.
    pub rev: u64,
    python: PathBuf,
    /// The Hammer palette scripts (wf_palette.py, check_mounts.py) the export imports.
    tools: PathBuf,
    /// No catalogue on disk yet: the first build takes longer, so the browser says so.
    pub first_build: bool,
    /// Models of the project's own resources folder, kept apart from the export.
    own: Vec<Item>,
    /// Models of the library's enabled packs.
    lib: Vec<Item>,
    /// What `lib` was taken from: the library's and the project folder's revisions, the content index.
    pub lib_key: Option<(u64, u64, usize)>,
    /// Exported models the current content has no file for.
    no_file: Vec<Item>,
    /// Models of installed addons and workshop packages the export does not list.
    installed: Vec<Item>,
    /// The content `installed` was taken from, so it is listed once per mount.
    installed_from: usize,
    /// Goes up each time the export is read, so the missing-file pass runs again.
    pub loads: u64,
    /// Why the export failed when only the game's own models are shown.
    pub export_error: Option<String>,
    /// Search words of every model, for (rev, loads, item count).
    words: Mutex<Option<((u64, u64, usize), HashMap<String, Words>)>>,
    /// The last query read for meaning: tooltips and reports ask for the same one many times.
    query: Mutex<Option<(String, Arc<Query>)>>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum TagState {
    Idle,
    Running,
    /// Models tagged anew (the rest came from the cache) and seconds it took.
    Done(usize, f32),
}

/// Filter for the browser: OR inside a tag group, AND across groups.
#[derive(Default, Clone)]
pub struct TagFilter {
    pub on: BTreeSet<String>,
}

impl TagFilter {
    pub fn passes(&self, tags: &[String]) -> bool {
        for (g, _) in tagger::GROUPS {
            let want: Vec<&String> = self.on.iter().filter(|t| t.starts_with(g)).collect();
            if !want.is_empty() && !want.iter().any(|w| tags.contains(w)) {
                return false;
            }
        }
        true
    }
}

struct Slot {
    path: String,
    cam: Entity,
    root: Entity,
    image: Handle<Image>,
    frames: u32,
    requested: bool,
    /// Set when the frame is captured: whether it came out as one flat colour.
    captured: Arc<Mutex<Option<bool>>>,
    file: PathBuf,
}

/// Categories when there is no export to name them; the codes are the palette's.
const STOCK_CATS: &[(&str, &str)] = &[
    ("tree", "Деревья"),
    ("stump", "Пни, брёвна, коряги"),
    ("plant", "Кусты, трава, цветы"),
    ("rock", "Камни и скалы"),
    ("light", "Свет и огонь"),
    ("furn", "Мебель"),
    ("camp", "Лагерь, обоз, знаки"),
    ("ware", "Утварь, бочки, ящики"),
    ("build", "Постройки, заборы, стены"),
];

pub const THUMB: u32 = 96;
pub const THUMB_KEEP: usize = 1200;
/// Folder of cached thumbnails; a new name when their look changes, so old pictures are not reused.
const THUMBS: &str = "thumbs2";
/// Mid grey: dark bark and iron read against it, and so do pale stone and cloth.
const THUMB_BACK: Color = Color::srgb(0.36, 0.37, 0.39);
/// Pack name of models from the project's own folder.
pub const OWN_PACK: &str = "project";
/// Pack name of models from installed addons and workshop packages.
pub const ADDON_PACK: &str = "addons";
/// Library packs: this prefix and the pack's folder name.
pub const LIB_PACK: &str = "lib:";

/// A palette category for an addon model, from words in its path.
pub fn guess_cat(path: &str) -> &'static str {
    let p = path.to_ascii_lowercase();
    let has = |w: &[&str]| w.iter().any(|w| p.contains(w));
    if has(&["stump", "log", "driftwood", "branch"]) {
        "stump"
    } else if has(&["tree", "pine", "oak", "birch", "spruce", "fir", "willow", "palm"]) {
        "tree"
    } else if has(&["bush", "shrub", "fern", "grass", "plant", "flower", "reed", "ivy", "hedge", "foliage"]) {
        "plant"
    } else if has(&["rock", "cliff", "stone", "boulder"]) {
        "rock"
    } else if has(&["lamp", "lantern", "torch", "candle", "light", "fire", "brazier"]) {
        "light"
    } else if has(&["chair", "table", "bed", "shelf", "cabinet", "bench", "desk", "stool", "wardrobe", "furniture", "chest"]) {
        "furn"
    } else if has(&["barrel", "crate", "box", "sack", "bottle", "pot", "bucket", "basket", "cart"]) {
        "ware"
    } else if has(&["fence", "wall", "door", "house", "roof", "beam", "plank", "window", "gate", "stair", "pillar", "bridge"]) {
        "build"
    } else {
        "misc"
    }
}

/// Models that are not set on a map as scenery: characters, weapons, view models, gibs.
fn not_scenery(path: &str) -> bool {
    let p = path.to_ascii_lowercase();
    let name = p.rsplit('/').next().unwrap_or("");
    ["models/player", "models/weapons", "models/humans", "models/characters", "models/npc", "models/arms", "/gibs/", "models/gibs"].iter().any(|w| p.contains(w))
        || name.starts_with("v_")
        || name.starts_with("w_")
        || name.starts_with("c_")
        || name.contains("_gib")
}
const SLOTS: usize = 8;
/// A thumbnail that failed is asked for again after this long.
const THUMB_RETRY: Duration = Duration::from_secs(120);

/// Name for per-copy cache files: the map name plus a hash of the file's full path, so a test copy
/// and the working copy never share an autosave or a picture.
pub fn copy_key(map: &str, file: &std::path::Path) -> String {
    let s = file.to_string_lossy().replace('\\', "/").to_lowercase();
    let mut h: u32 = 0x811c9dc5;
    for b in s.bytes() {
        h = (h ^ b as u32).wrapping_mul(0x0100_0193);
    }
    format!("{map}.{h:08x}")
}

/// Favourites, recent picks and the owner's tag fixes and names; WF_PREFS points elsewhere for test runs.
pub fn prefs_file() -> PathBuf {
    std::env::var_os("WF_PREFS").map(PathBuf::from).unwrap_or_else(|| cache_dir().join("prefs.json"))
}

pub fn cache_dir() -> PathBuf {
    crate::app::data::dir()
}

fn export_script() -> Option<PathBuf> {
    crate::app::resource_dir("scripts", "wf_export.py").map(|d| d.join("wf_export.py"))
}

/// What the browser says when the export failed; the raw output only goes to the log.
pub fn failure_text(e: &str) -> String {
    let l = e.to_ascii_lowercase();
    if l.contains("no_script") {
        "Не найдена папка scripts рядом с программой. Переустановите Rusty Hammer.".into()
    } else if l.contains("python") && (l.contains("os error 2") || l.contains("os error 3") || l.contains("not found")) {
        "Не найден Python: без него каталог моделей не собрать. Поставьте Python 3 и нажмите «Повторить».".into()
    } else if l.contains("permissionerror") || l.contains("permission denied") {
        "Нет права записи в папку данных программы (%LOCALAPPDATA%\\RustyHammer). Проверьте права на эту папку и нажмите «Повторить».".into()
    } else if l.contains("modulenotfounderror") || l.contains("no module named") {
        "Не найдены скрипты палитры Hammer (build_hammer/tools). Проверьте, что папка Вдовьего поля на месте.".into()
    } else if l.contains("mount") || l.contains("garrysmod") || l.contains("filenotfounderror") {
        "Не найдены игровые файлы (Garry's Mod или пакеты из mount.cfg). Проверьте настройки проекта.".into()
    } else {
        "Каталог моделей не собрался. Подробности в журнале программы.".into()
    }
}

fn thumb_name(path: &str) -> String {
    // FNV-1a keeps file names short and stable
    let mut h: u64 = 0xcbf29ce484222325;
    for b in path.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    let stem = path.rsplit('/').next().unwrap_or("m").trim_end_matches(".mdl");
    let stem: String = stem.chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_').take(32).collect();
    format!("{stem}_{h:016x}.png")
}

fn first_upper(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// The kind tag of a palette category, for models without tags yet.
fn kind_of_code(cat: &str) -> &'static str {
    match cat {
        "tree" => "kind_tree",
        "stump" => "kind_stump",
        "plant" => "kind_plant",
        "rock" => "kind_rock",
        "build" => "kind_building",
        "furn" => "kind_furniture",
        "ware" => "kind_ware",
        "light" => "kind_light",
        "camp" => "kind_camp",
        _ => "kind_other",
    }
}

/// A Russian word for one thing of a kind, when the name gives no noun.
fn kind_noun(kind: &str) -> &'static str {
    match kind {
        "kind_tree" => "дерево",
        "kind_stump" => "коряга",
        "kind_plant" => "растение",
        "kind_rock" => "камень",
        "kind_building" => "постройка",
        "kind_furniture" => "мебель",
        "kind_ware" => "утварь",
        "kind_gear" => "снаряжение",
        "kind_light" => "светильник",
        "kind_grave" => "надгробие",
        "kind_camp" => "вещь лагеря",
        "kind_paper" => "бумаги",
        _ => "вещь",
    }
}

fn made_of(tag: &str) -> Option<&'static str> {
    Some(match tag {
        "mat_wood" => "из дерева",
        "mat_metal" => "из металла",
        "mat_stone" => "из камня",
        "mat_cloth" => "из ткани",
        "mat_leather" => "из кожи",
        "mat_bone" => "из кости",
        "mat_glass" => "из стекла",
        "mat_ceramic" => "из глины",
        "mat_paper" => "из бумаги",
        "mat_wax" => "из воска",
        _ => return None,
    })
}

/// A lower-detail copy of another model, kept beside it in packs: never set on a map by hand.
pub fn is_lod(path: &str) -> bool {
    let stem = path.rsplit('/').next().unwrap_or("").trim_end_matches(".mdl").to_ascii_lowercase();
    let t = stem.trim_end_matches(|c: char| c.is_ascii_digit());
    t.ends_with("-lod") || t.ends_with("_lod")
}

/// The words a model is searched by, kept per catalogue revision: building them for every model on each keystroke
/// cost about 150 ms with the addons listed.
#[derive(Default)]
struct Words {
    /// What the thing is called: the owner's name, the game model's Russian name, its noun.
    name: String,
    names: Vec<String>,
    cat: Vec<String>,
    tags: Vec<String>,
    meaning: findwords::Meaning,
}

/// The plain search's rank on the meaning search's scale: a word of the name stays first, a tag or category
/// word comes after what the thing is, a bare substring last.
fn old_tier(r: u8) -> u8 {
    match r {
        0 => 0,
        1 => 1,
        2 | 3 => 6,
        4 => 7,
        _ => 9,
    }
}

impl Words {
    /// (worst word, sum over words), lower is better. The whole query as the plain search reads it, or every
    /// word of it by itself (by the plain rules or by meaning), whichever is better.
    fn score(&self, path: &str, q: &str, query: &Query, d: &findwords::Dict) -> Option<(u8, u16)> {
        // one word as typed: the whole query is that word, ranked below anyway
        let single = query.words.len() == 1 && query.words[0].typed == q;
        let whole = if single { None } else { self.rank(path, q).map(old_tier).map(|t| (t, t as u16)) };
        let mut per = Some((0u8, 0u16));
        for w in &query.words {
            let old = self.plain(path, w);
            let new = d.tier(&self.meaning, w).map(|t| t.0);
            match (old.into_iter().chain(new).min(), per.as_mut()) {
                (Some(t), Some(p)) => {
                    p.0 = p.0.max(t);
                    p.1 += t as u16;
                }
                _ => {
                    per = None;
                    break;
                }
            }
        }
        if query.words.is_empty() {
            per = None;
        }
        match (whole, per) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }

    /// The plain rank of one query word: as typed, and as read in the other layout or from Latin letters.
    fn plain(&self, path: &str, w: &findwords::QWord) -> Option<u8> {
        let mut best = self.rank(path, &w.typed);
        for f in w.forms.iter().filter(|f| **f != w.typed) {
            best = best.into_iter().chain(self.rank(path, f)).min();
        }
        best.map(old_tier)
    }

    /// «дерево → oak_large.mdl» for each word the model answers by meaning rather than by its shown name.
    fn why(&self, path: &str, query: &Query, d: &findwords::Dict) -> Vec<String> {
        let mut out = Vec::new();
        for w in &query.words {
            let old = self.plain(path, w);
            let Some((t, r)) = d.tier(&self.meaning, w) else { continue };
            if t == 0 || old.is_some_and(|o| o <= t) {
                continue;
            }
            let word = w.read_as.clone().unwrap_or_else(|| w.raw.clone());
            out.push(format!("{word} → {}", d.reason_text(&self.meaning, r, path)));
        }
        out
    }
}

impl Words {
    /// How well a model answers a query, lower is better, `None` when it does not match. The name beats the
    /// category and tags, and a tag counts only as a whole word: «стол» is not «столкновения».
    fn rank(&self, path: &str, q: &str) -> Option<u8> {
        if self.names.iter().any(|w| word_form(w, q)) {
            Some(0)
        } else if self.names.iter().any(|w| w.starts_with(q)) {
            Some(1)
        } else if self.cat.iter().chain(&self.tags).any(|w| word_form(w, q)) {
            Some(2)
        } else if self.cat.iter().any(|w| w.starts_with(q)) {
            Some(3)
        } else if self.name.contains(q) {
            // «тумбочка» for «бочка»
            Some(4)
        } else {
            path.contains(q).then_some(5)
        }
    }
}

fn split_words(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(String::from).collect()
}

/// The same Russian word with another ending: «бочка» is «бочки», «стол» is «столы», «столб» is another word.
fn word_form(w: &str, q: &str) -> bool {
    const VOWELS: &str = "аеёиоуыэюяйь";
    if w == q {
        return true;
    }
    let n = q.chars().count();
    let stem: String = if n >= 4 && q.chars().last().is_some_and(|c| VOWELS.contains(c)) { q.chars().take(n - 1).collect() } else { q.to_string() };
    let sn = stem.chars().count();
    w.starts_with(stem.as_str()) && w.chars().count() <= sn + 2 && w.chars().skip(sn).all(|c| VOWELS.contains(c))
}

#[cfg(test)]
mod word_tests {
    use super::word_form;

    #[test]
    fn endings_but_not_other_words() {
        assert!(word_form("столы", "стол"));
        assert!(word_form("бочки", "бочка"));
        assert!(word_form("дерево", "дерево"));
        assert!(!word_form("столб", "стол"));
        assert!(!word_form("столешница", "стол"));
        assert!(!word_form("тумбочка", "бочка"));
        assert!(!word_form("заборчик", "забор"));
    }

    fn words(path: &str, noun: &str, tags: &[&str]) -> super::Words {
        let tags: Vec<String> = tags.iter().map(|t| t.to_string()).collect();
        let mut w = super::Words { name: format!(" {noun}"), names: super::split_words(noun), ..Default::default() };
        for t in &tags {
            w.tags.extend(super::split_words(&crate::tagger::label(t).to_lowercase()));
        }
        w.meaning = crate::findwords::dict().meaning(&crate::findwords::Facts { path, title: noun, tags: &tags, ..Default::default() });
        w
    }

    fn score(w: &super::Words, path: &str, q: &str) -> Option<(u8, u16)> {
        let d = crate::findwords::dict();
        w.score(path, q, &crate::findwords::Query::new(q, d), d)
    }

    #[test]
    fn plain_results_stay_and_meaning_ranks_them() {
        // whatever the plain search found is still there: a bare substring of the path, a tag word
        let trash = "models/props_trainstation/trashcan_indoor001a.mdl";
        assert!(score(&words(trash, "", &[]), trash, "ash").is_some());
        assert!(score(&words(trash, "", &[]), trash, "can_ind").is_some());
        let table = "models/props_c17/furnituretable001a.mdl";
        let t = words(table, "стол", &["kind_furniture", "mat_wood"]);
        assert!(score(&t, table, "дерево").is_some());
        // a tree before a wooden table for «дерево»; the Russian-named tree first of all
        let oak = "models/props_foliage/oak_tree01.mdl";
        let o = words(oak, "дуб", &["kind_tree", "mat_wood"]);
        let ru = words("models/x/a.mdl", "дерево", &["kind_tree"]);
        let (s_ru, s_oak, s_table) = (score(&ru, "models/x/a.mdl", "дерево"), score(&o, oak, "дерево"), score(&t, table, "дерево"));
        assert!(s_ru < s_oak && s_oak < s_table, "{s_ru:?} {s_oak:?} {s_table:?}");
        // the trash can is far behind real ash trees for «ash»
        let ash = "models/props_foliage/ah_ash_tree_small001.mdl";
        assert!(score(&words(ash, "", &[]), ash, "ash") < score(&words(trash, "", &[]), trash, "ash"));
        // several words: each must match, by any rule
        assert!(score(&t, table, "стол деревянный").is_some());
        assert!(score(&t, table, "стол железный").is_none());
        // «тумбочка» for «бочка» stays, after barrels
        let tumb = words("models/x/nightstand.mdl", "тумбочка", &[]);
        let barrel = words("models/x/barrel01.mdl", "", &[]);
        assert!(score(&tumb, "models/x/nightstand.mdl", "бочка").is_some());
        assert!(score(&barrel, "models/x/barrel01.mdl", "бочка") < score(&tumb, "models/x/nightstand.mdl", "бочка"));
    }

    #[test]
    fn lod_copies() {
        assert!(super::is_lod("models/props_foliage/tree_deciduous_01a-lod.mdl"));
        assert!(super::is_lod("models/x/rock_lod1.mdl"));
        assert!(!super::is_lod("models/x/lodge.mdl"));
        assert!(!super::is_lod("models/x/tree01.mdl"));
    }
}

impl Catalog {
    pub fn new(python: &std::path::Path, tools: &std::path::Path, map_models: &HashSet<String>) -> Catalog {
        let dir = cache_dir();
        let _ = std::fs::create_dir_all(dir.join(THUMBS));
        let cache_json = dir.join("catalog.json");
        let (tx, rx) = mpsc::channel();
        let (png_tx, jobs) = mpsc::channel::<(String, PathBuf)>();
        let (done, png_rx) = mpsc::channel();
        std::thread::spawn(move || {
            for (key, file) in jobs {
                let img = load_png(&file);
                if img.is_none() {
                    let _ = std::fs::remove_file(&file);
                }
                if done.send((key, img)).is_err() {
                    break;
                }
            }
        });
        let mut c = Catalog {
            state: LoadState::Failed(String::new()),
            items: Vec::new(),
            index: HashMap::new(),
            cats: Vec::new(),
            bans: Vec::new(),
            favorites: BTreeSet::new(),
            recent: Vec::new(),
            thumbs: HashMap::new(),
            thumb_used: HashMap::new(),
            thumb_tick: 0,
            queue: VecDeque::new(),
            loading: HashSet::new(),
            attempts: HashMap::new(),
            rx: Mutex::new(rx),
            tx,
            slots: (0..SLOTS).map(|_| None).collect(),
            dir,
            python: python.to_path_buf(),
            tools: tools.to_path_buf(),
            first_build: false,
            cache_json,
            rendered: 0,
            png_tx,
            png_rx: Mutex::new(png_rx),
            decoding: 0,
            redraw: HashSet::new(),
            failed_at: HashMap::new(),
            tags: HashMap::new(),
            tag_fix: HashMap::new(),
            names: HashMap::new(),
            kits: BTreeMap::new(),
            structures: BTreeMap::new(),
            tag_rx: None,
            tag_state: TagState::Idle,
            rev: 0,
            own: Vec::new(),
            lib: Vec::new(),
            lib_key: None,
            no_file: Vec::new(),
            installed: Vec::new(),
            installed_from: 0,
            loads: 0,
            export_error: None,
            words: Mutex::new(None),
            query: Mutex::new(None),
        };
        if let Ok(t) = std::fs::read_to_string(prefs_file()) {
            if let Ok(p) = serde_json::from_str::<Prefs>(&t) {
                c.favorites = p.favorites;
                c.recent = p.recent;
                c.tag_fix = p.tag_fix;
                c.names = p.names;
                c.kits = p.kits;
                c.structures = p.structures;
            }
        }
        // the export takes seconds; a cached copy younger than a day is used as is
        let fresh = std::fs::metadata(&c.cache_json)
            .and_then(|m| m.modified())
            .map(|t| t.elapsed().map(|e| e < Duration::from_secs(86400)).unwrap_or(false))
            .unwrap_or(false);
        if fresh && c.read_json(map_models).is_ok() {
            c.state = LoadState::Ready;
        } else {
            c.start_export();
        }
        c
    }

    /// Runs the export again (the «Повторить» button and a first start).
    pub fn start_export(&mut self) {
        self.first_build = !self.cache_json.is_file();
        let out = self.cache_json.display().to_string();
        let tools = self.tools.display().to_string();
        let Some(script) = export_script() else {
            self.state = self.stock_only("no_script: scripts/wf_export.py is not next to the program".into());
            return;
        };
        crate::wlog!("каталог: собираю ({})", script.display());
        self.state = match owner::spawn(&self.python, &script, &[&out, &tools]) {
            Ok(p) => LoadState::Exporting(p, Instant::now()),
            Err(e) => self.stock_only(e),
        };
    }

    fn read_json(&mut self, map_models: &HashSet<String>) -> Result<(), String> {
        let t = std::fs::read_to_string(&self.cache_json).map_err(|e| e.to_string())?;
        let f: CatFile = serde_json::from_str(&t).map_err(|e| e.to_string())?;
        // the export's "map" rows are the Widows Field map's own models: on another map they are not on it, and
        // one the content has no file for must not stay in the catalogue as a magenta box
        let on_map = map_models;
        let mut seen = HashSet::new();
        let mut items = Vec::new();
        // a model the map already uses keeps its pack entry, flagged
        for mut it in f.items.iter().filter(|i| i.pack != "map").cloned() {
            if seen.insert(it.path.clone()) {
                it.on_map = on_map.contains(&it.path);
                items.push(it);
            }
        }
        for mut it in f.items.into_iter().filter(|i| i.pack == "map") {
            if seen.insert(it.path.clone()) {
                it.on_map = on_map.contains(&it.path);
                items.push(it);
            }
        }
        self.items = items;
        self.no_file.clear();
        self.loads += 1;
        self.cats = f.cats;
        self.bans = f.bans;
        self.export_error = None;
        self.merge_own();
        Ok(())
    }

    /// The export could not run (no packs, no palette scripts, no Python): the game's own models are still offered.
    fn stock_only(&mut self, error: String) -> LoadState {
        if self.cats.is_empty() {
            self.cats = STOCK_CATS.iter().map(|(c, l)| CatLabel { code: c.to_string(), label: l.to_string() }).collect();
        }
        self.items.retain(|i| i.pack == crate::stock::PACK || i.pack == OWN_PACK);
        self.no_file.clear();
        self.loads += 1;
        crate::wlog!("каталог пакетов не собран, показаны стандартные модели игры: {error}");
        self.export_error = Some(error);
        self.merge_own();
        LoadState::Ready
    }

    /// Models the export lists but the mounted content does not have: no tile for them, placing one gives a magenta
    /// box. Ones already on the map stay, the missing-files report names them.
    /// Kept aside, not thrown away: another project may mount the content that has them.
    pub fn drop_missing(&mut self, vfs: &crate::vfs::Vfs) -> usize {
        let back = std::mem::take(&mut self.no_file);
        let had = !back.is_empty();
        self.items.extend(back);
        let (keep, gone): (Vec<Item>, Vec<Item>) = std::mem::take(&mut self.items).into_iter().partition(|i| i.on_map || i.pack == OWN_PACK || i.pack.starts_with(LIB_PACK) || vfs.exists(&i.path));
        self.items = keep;
        self.no_file = gone;
        let n = self.no_file.len();
        if n > 0 || had {
            self.index = self.items.iter().enumerate().map(|(k, i)| (i.path.clone(), k)).collect();
            self.rev += 1;
            crate::wlog!("каталог: без файла модели — {n}, скрыты");
        }
        n
    }

    /// Models of the installed addons and workshop packages, offered beside the packs' ones without importing.
    /// Player models, weapons and gibs go under «Скрытые».
    pub fn set_installed(&mut self, vfs: &crate::vfs::Vfs) {
        let key = vfs as *const _ as usize;
        if self.installed_from == key {
            return;
        }
        self.installed_from = key;
        self.installed = vfs
            .addon_models()
            .into_iter()
            .map(|(path, from)| Item {
                cat: guess_cat(&path).into(),
                cat_label: String::new(),
                banned: not_scenery(&path),
                pack: ADDON_PACK.into(),
                pack_title: format!("Аддон «{from}»"),
                path,
                static_prop: true,
                on_map: false,
                lo: [0.0; 3],
                hi: [0.0; 3],
            })
            .collect();
        crate::wlog!("каталог: моделей из аддонов и мастерской {} (пакетов GMA {})", self.installed.len(), vfs.gma_paths.len());
        self.merge_own();
        if self.tag_state != TagState::Running {
            self.tag_state = TagState::Idle;
        }
    }

    /// How many offered models come from where, for the line over the catalogue.
    pub fn sources(&self) -> Vec<(&'static str, usize)> {
        let mut n = [0usize; 5];
        for i in &self.items {
            n[match i.pack.as_str() {
                OWN_PACK => 3,
                ADDON_PACK => 1,
                p if p == crate::stock::PACK => 2,
                p if p.starts_with(LIB_PACK) => 4,
                _ => 0,
            }] += 1;
        }
        [("пакеты проекта", n[0]), ("наборы", n[4]), ("аддоны и мастерская", n[1]), ("стандартные игры", n[2]), ("свои", n[3])].into_iter().filter(|(_, k)| *k > 0).collect()
    }

    fn merge_own(&mut self) {
        let placed: HashSet<String> = self.items.iter().filter(|i| i.on_map && i.pack == ADDON_PACK).map(|i| i.path.clone()).collect();
        self.items.retain(|i| i.pack != OWN_PACK && i.pack != ADDON_PACK);
        let have: HashSet<String> = self.items.iter().chain(self.no_file.iter()).map(|i| i.path.clone()).collect();
        for (path, _, cat) in crate::stock::MODELS.iter().filter(|m| !have.contains(m.0)) {
            let cat_label = self.cats.iter().find(|c| c.code == *cat).map(|c| c.label.clone()).or_else(|| STOCK_CATS.iter().find(|c| c.0 == *cat).map(|c| c.1.to_string())).unwrap_or_default();
            self.items.push(Item {
                path: path.to_string(),
                pack: crate::stock::PACK.into(),
                pack_title: crate::stock::PACK_TITLE.into(),
                cat: cat.to_string(),
                cat_label,
                banned: false,
                static_prop: true,
                on_map: false,
                lo: [0.0; 3],
                hi: [0.0; 3],
            });
        }
        let have: HashSet<String> = self.items.iter().chain(self.no_file.iter()).map(|i| i.path.clone()).collect();
        let cats = self.cats.clone();
        for it in self.installed.iter().filter(|i| !have.contains(&i.path)) {
            let label = cats.iter().find(|c| c.code == it.cat).map(|c| c.label.clone()).or_else(|| STOCK_CATS.iter().find(|c| c.0 == it.cat).map(|c| c.1.to_string())).unwrap_or_else(|| "Разное".into());
            self.items.push(Item { cat_label: label, on_map: placed.contains(&it.path), ..it.clone() });
        }
        self.items.retain(|i| !i.pack.starts_with(LIB_PACK));
        for it in &self.lib {
            let label = cats.iter().find(|c| c.code == it.cat).map(|c| c.label.clone()).or_else(|| STOCK_CATS.iter().find(|c| c.0 == it.cat).map(|c| c.1.to_string())).unwrap_or_else(|| "Разное".into());
            match self.items.iter_mut().find(|i| i.path == it.path) {
                // the pack's file is the one the editor and the build use
                Some(i) => *i = Item { on_map: i.on_map, cat_label: label, ..it.clone() },
                None => self.items.push(Item { cat_label: label, ..it.clone() }),
            }
        }
        for it in &self.own {
            match self.items.iter_mut().find(|i| i.path == it.path) {
                // the project's file is the one the editor and the build use
                Some(i) => *i = Item { on_map: i.on_map, ..it.clone() },
                None => self.items.push(it.clone()),
            }
        }
        self.index = self.items.iter().enumerate().map(|(k, i)| (i.path.clone(), k)).collect();
        self.rev += 1;
    }

    /// The project's own models, shown with the rest and marked «свой».
    pub fn set_own(&mut self, items: Vec<Item>) {
        self.own = items;
        self.merge_own();
    }

    /// The library's models, shown with the rest under their pack's name.
    pub fn set_library(&mut self, items: Vec<Item>) {
        self.lib = items;
        self.merge_own();
    }

    pub fn is_own(&self, path: &str) -> bool {
        self.item(path).is_some_and(|i| i.pack == OWN_PACK)
    }

    /// The export process has ended and waits to be read.
    pub fn export_done(&self) -> bool {
        matches!(&self.state, LoadState::Exporting(p, _) if p.done())
    }

    /// «Уже стоит на карте» from the models the map uses now.
    pub fn refresh_on_map(&mut self, map_models: &HashSet<String>) {
        let mut changed = false;
        for it in self.items.iter_mut().chain(self.no_file.iter_mut()) {
            let on = map_models.contains(&it.path);
            if it.on_map != on {
                it.on_map = on;
                changed = true;
            }
        }
        if changed {
            self.rev += 1;
        }
    }

    /// True on the frame the export finished, either way.
    pub fn poll_export(&mut self, map_models: &HashSet<String>) -> bool {
        let LoadState::Exporting(p, _) = &self.state else { return false };
        if !p.done() {
            return false;
        }
        let code = p.exit();
        let lines = p.lines();
        self.state = match code {
            Some(0) => match self.read_json(map_models) {
                Ok(()) => LoadState::Ready,
                Err(e) => self.stock_only(e),
            },
            _ => self.stock_only(lines.iter().rev().take(12).rev().cloned().collect::<Vec<_>>().join("\n")),
        };
        true
    }

    pub fn ready(&self) -> bool {
        matches!(self.state, LoadState::Ready)
    }

    pub fn item(&self, path: &str) -> Option<&Item> {
        self.index.get(path).and_then(|k| self.items.get(*k))
    }

    pub fn save_prefs(&mut self) {
        self.rev += 1;
        let p = Prefs { favorites: self.favorites.clone(), recent: self.recent.clone(), tag_fix: self.tag_fix.clone(), names: self.names.clone(), kits: self.kits.clone(), structures: self.structures.clone() };
        if let Err(e) = crate::settings::write_atomic(&prefs_file(), &serde_json::to_string_pretty(&p).unwrap_or_default()) {
            warn!("catalogue preferences not saved: {e}");
        }
    }

    /// Adds models to a set (made if new) or takes them out; an emptied set stays until deleted.
    pub fn kit_edit(&mut self, name: &str, add: &[String], remove: &[String]) {
        let k = self.kits.entry(name.to_string()).or_default();
        for m in add {
            if !k.contains(m) {
                k.push(m.clone());
            }
        }
        k.retain(|m| !remove.contains(m));
        self.save_prefs();
    }

    pub fn kit_delete(&mut self, name: &str) -> bool {
        let had = self.kits.remove(name).is_some();
        self.save_prefs();
        had
    }

    pub fn touch_recent(&mut self, path: &str) {
        self.recent.retain(|p| p != path);
        self.recent.insert(0, path.to_string());
        self.recent.truncate(40);
        self.save_prefs();
    }

    pub fn set_favorite(&mut self, path: &str, on: bool) {
        if on {
            self.favorites.insert(path.to_string());
        } else {
            self.favorites.remove(path);
        }
        self.save_prefs();
    }

    /// Tags of a model as shown: automatic ones, the owner's fix on top.
    pub fn tags_of(&self, path: &str) -> Vec<String> {
        let on_map = self.item(path).is_some_and(|i| i.on_map);
        tagger::effective(self.tags.get(path), self.tag_fix.get(path), on_map)
    }

    /// The owner's name, else the precise noun with the file name.
    pub fn display(&self, path: &str) -> String {
        if let Some(n) = self.own_name(path) {
            return n;
        }
        if let Some(n) = crate::stock::name(path) {
            return n.to_string();
        }
        // a model on the map that the catalogue does not list still gets its noun from the words of its path
        let noun = self.tags.get(path).map(|a| a.noun.clone()).filter(|n| !n.is_empty()).or_else(|| tagger::noun_of(path).map(|(n, _)| n.to_string()));
        // a model of one's own pack: its file name says more to its owner than «Вещь»
        let noun = noun.or_else(|| {
            self.item(path).filter(|i| i.pack.starts_with(LIB_PACK)).map(|_| path.rsplit('/').next().unwrap_or(path).trim_end_matches(".mdl").replace(['_', '-'], " "))
        });
        let tags = self.tags_of(path);
        let kind = tags.iter().find(|t| t.starts_with("kind_")).map(String::as_str).or_else(|| self.item(path).map(|i| kind_of_code(&i.cat)));
        let noun = noun.unwrap_or_else(|| kind_noun(kind.unwrap_or("")).to_string());
        let mut label = first_upper(&noun);
        // the second word tells like things apart: height for what grows or lies about, what it is made of for the rest
        let natural = matches!(kind, Some("kind_tree" | "kind_stump" | "kind_plant" | "kind_rock"));
        let made = tags.iter().find_map(|t| made_of(t)).filter(|_| !natural);
        let tall = self.item(path).map(|i| i.hi[2] - i.lo[2]).filter(|h| *h > 1.0);
        // « · » puts it on the tile's second line
        if let Some(m) = made {
            label.push_str(" · ");
            label.push_str(m);
        } else if let Some(h) = tall {
            label.push_str(&format!(" · {} м", crate::opt::lod::metres(h as f64)));
        }
        label
    }

    pub fn own_name(&self, path: &str) -> Option<String> {
        self.names.get(path).filter(|n| !n.trim().is_empty()).cloned()
    }

    pub fn set_tag(&mut self, path: &str, tag: &str, on: bool) {
        let auto_has = self.tags.get(path).is_some_and(|a| a.tags.iter().any(|t| t == tag));
        let f = self.tag_fix.entry(path.to_string()).or_default();
        let g = tagger::group_of(tag);
        if on {
            f.remove.remove(tag);
            if tagger::single(g) {
                f.add.retain(|t| tagger::group_of(t) != g);
            }
            if !auto_has || tagger::single(g) {
                f.add.insert(tag.to_string());
            }
        } else {
            f.add.remove(tag);
            if auto_has {
                f.remove.insert(tag.to_string());
            }
        }
        if f.add.is_empty() && f.remove.is_empty() {
            self.tag_fix.remove(path);
        }
        self.save_prefs();
    }

    pub fn reset_tags(&mut self, path: &str) {
        self.tag_fix.remove(path);
        self.save_prefs();
    }

    pub fn rename(&mut self, path: &str, name: &str) {
        if name.trim().is_empty() {
            self.names.remove(path);
        } else {
            self.names.insert(path.to_string(), name.trim().to_string());
        }
        self.save_prefs();
    }

    /// What a search query is matched against: category, noun, the owner's name, tag labels.
    pub fn haystack(&self, path: &str) -> String {
        let mut h = path.to_string();
        if let Some(i) = self.item(path) {
            h.push(' ');
            h.push_str(&i.cat_label.to_lowercase());
        }
        if let Some(a) = self.tags.get(path) {
            h.push(' ');
            h.push_str(&a.noun);
        }
        if let Some(n) = self.names.get(path) {
            h.push(' ');
            h.push_str(&n.to_lowercase());
        }
        if let Some(n) = crate::stock::name(path) {
            h.push(' ');
            h.push_str(&n.to_lowercase());
        }
        for t in self.tags_of(path) {
            h.push(' ');
            h.push_str(&tagger::label(&t).to_lowercase());
        }
        h
    }

    pub fn start_tagging(&mut self, vfs: Arc<crate::vfs::Vfs>) {
        if self.tag_state != TagState::Idle || !self.ready() {
            return;
        }
        let inputs: Vec<tagger::Input> = self
            .items
            .iter()
            .map(|i| tagger::Input { path: i.path.clone(), cat: i.cat.clone(), static_prop: i.static_prop, lo: i.lo, hi: i.hi })
            .collect();
        let file = self.dir.join("tags.json");
        let (tx, rx) = mpsc::channel();
        crate::bg::spawn(move || {
            let t = Instant::now();
            let (m, fresh) = tagger::run(&vfs, &inputs, &file);
            let _ = tx.send((m, fresh, t.elapsed().as_secs_f32()));
        });
        self.tag_rx = Some(Mutex::new(rx));
        self.tag_state = TagState::Running;
    }

    pub fn poll_tagging(&mut self) {
        let got = self.tag_rx.as_ref().and_then(|r| r.lock().unwrap().try_recv().ok());
        if let Some((m, fresh, secs)) = got {
            crate::wlog!("метки каталога: {} моделей, заново {fresh}, {secs:.1} с", m.len());
            self.tags = m;
            self.tag_state = TagState::Done(fresh, secs);
            self.rev += 1;
            self.tag_rx = None;
        }
    }

    /// Filtered view. `cat` is a category code, "fav", "recent", "map" or "" for all.
    pub fn search<'a>(&'a self, query: &str, cat: &str, pack: &str, show_hidden: bool) -> Vec<&'a Item> {
        self.search_tags(query, cat, pack, show_hidden, &TagFilter::default())
    }

    pub fn search_tags<'a>(&'a self, query: &str, cat: &str, pack: &str, show_hidden: bool, tf: &TagFilter) -> Vec<&'a Item> {
        let q = query.trim().to_lowercase();
        let base: Vec<&Item> = match cat {
            "recent" => self.recent.iter().filter_map(|p| self.item(p)).collect(),
            k if k.starts_with("kit:") => self.kits.get(&k[4..]).map(|v| v.iter().filter_map(|p| self.item(p)).collect()).unwrap_or_default(),
            _ => self.items.iter().collect(),
        };
        let mut found: Vec<&Item> = base
            .into_iter()
            .filter(|i| show_hidden || cat.starts_with("ban") || cat.starts_with("kit:") || !(i.banned || i.cat == "sky" || is_lod(&i.path)))
            .filter(|i| match cat {
                "" | "recent" => true,
                k if k.starts_with("kit:") => true,
                "fav" => self.favorites.contains(&i.path),
                "map" => i.on_map,
                c => i.cat == c,
            })
            .filter(|i| pack.is_empty() || i.pack == pack)
            .filter(|i| tf.on.is_empty() || tf.passes(&self.tags_of(&i.path)))
            .collect();
        // what every player has comes first: the map's own files, then the game's, then packs, then installed addons;
        // recent picks keep their order
        let addon = |i: &Item| match i.pack.as_str() {
            OWN_PACK => 0u8,
            // an export pack may list a stock model under its own name
            p if p == crate::stock::PACK || crate::stock::name(&i.path).is_some() => 1,
            ADDON_PACK => 3,
            _ => 2,
        };
        if q.is_empty() {
            if !(cat == "recent" || cat.starts_with("kit:")) {
                found.sort_by_key(|i| addon(i));
            }
            return found;
        }
        let d = findwords::dict();
        let query = self.query_of(&q);
        let mut idx = self.words_index();
        let words = &idx.as_mut().unwrap().1;
        let mut ranked: Vec<((u8, u16), &Item)> = found.drain(..).filter_map(|i| words.get(&i.path).and_then(|w| w.score(&i.path, &q, &query, d)).map(|r| (r, i))).collect();
        ranked.sort_by_key(|(r, i)| (*r, addon(i)));
        ranked.into_iter().map(|(_, i)| i).collect()
    }

    fn query_of(&self, q: &str) -> Arc<Query> {
        let mut last = self.query.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((_, v)) = last.as_ref().filter(|(k, _)| k == q) {
            return v.clone();
        }
        let v = Arc::new(Query::new(q, findwords::dict()));
        *last = Some((q.to_string(), v.clone()));
        v
    }

    fn words_index(&self) -> std::sync::MutexGuard<'_, Option<((u64, u64, usize), HashMap<String, Words>)>> {
        let mut idx = self.words.lock().unwrap_or_else(|e| e.into_inner());
        let key = (self.rev, self.loads, self.items.len());
        if idx.as_ref().is_none_or(|(k, _)| *k != key) {
            let t = Instant::now();
            *idx = Some((key, self.items.iter().map(|i| (i.path.clone(), self.words_of(&i.path))).collect()));
            crate::wlog!("поиск каталога: слова {} моделей, {:.0} мс", self.items.len(), t.elapsed().as_secs_f64() * 1000.0);
        }
        idx
    }

    /// Whether a model answers a query by name or by meaning, for lists other than the catalogue's.
    pub fn answers(&self, path: &str, q: &str, query: &Query) -> bool {
        let d = findwords::dict();
        let idx = self.words_index();
        match idx.as_ref().and_then(|(_, m)| m.get(path)) {
            Some(w) => w.score(path, q, query, d).is_some(),
            None => self.words_of(path).score(path, q, query, d).is_some(),
        }
    }

    /// Why a model is in the results of `query` when its shown name does not say it: «найдено по: дерево →
    /// oak_large.mdl». None when the name or the plain search explains it.
    pub fn why(&self, path: &str, query: &str) -> Option<String> {
        let q = query.trim().to_lowercase();
        if q.is_empty() {
            return None;
        }
        let d = findwords::dict();
        let query = self.query_of(&q);
        let idx = self.words_index();
        let parts = idx.as_ref().and_then(|(_, m)| m.get(path)).map(|w| w.why(path, &query, d)).unwrap_or_default();
        (!parts.is_empty()).then(|| format!("{} {}", findwords::say("найдено по:", "found by:"), parts.join("; ")))
    }

    fn words_of(&self, path: &str) -> Words {
        let mut w = Words::default();
        let mut name = String::new();
        for n in [self.own_name(path), crate::stock::name(path).map(String::from), self.tags.get(path).map(|a| a.noun.clone())].into_iter().flatten() {
            name.push(' ');
            name.push_str(&n.to_lowercase());
        }
        w.names = split_words(&name);
        w.name = name;
        if let Some(i) = self.item(path) {
            w.cat = split_words(&i.cat_label.to_lowercase());
        }
        let tags = self.tags_of(path);
        for t in &tags {
            w.tags.extend(split_words(&tagger::label(t).to_lowercase()));
        }
        let item = self.item(path);
        let auto = self.tags.get(path);
        let tall = item.map(|i| i.hi[2] - i.lo[2]).filter(|h| *h > 1.0).or_else(|| auto.map(|a| a.tall)).unwrap_or(0.0);
        w.meaning = findwords::dict().meaning(&findwords::Facts {
            path,
            title: &w.name,
            tags: &tags,
            cat_label: item.map_or("", |i| i.cat_label.as_str()),
            pack_title: item.map_or("", |i| i.pack_title.as_str()),
            look: auto.map_or(&[][..], |a| a.look.as_slice()),
            tall,
        });
        w
    }

    /// Asks for a thumbnail; returns it when it is ready.
    pub fn thumb(&mut self, path: &str) -> Option<Handle<Image>> {
        match self.thumbs.get(path) {
            Some(ThumbState::Ready(h)) => {
                match self.thumb_used.get_mut(path) {
                    Some(t) => *t = self.thumb_tick,
                    None => {
                        self.thumb_used.insert(path.to_string(), self.thumb_tick);
                    }
                }
                Some(h.clone())
            }
            // a model that would not draw may draw later (pipelines, a pack mounted since): try it again
            Some(ThumbState::Failed) if self.failed_at.get(path).is_some_and(|t| t.elapsed() > THUMB_RETRY) => {
                self.failed_at.remove(path);
                self.attempts.remove(path);
                self.redraw.remove(path);
                self.thumbs.insert(path.to_string(), ThumbState::Waiting);
                self.queue.push_back(path.to_string());
                None
            }
            Some(_) => None,
            None => {
                self.thumbs.insert(path.to_string(), ThumbState::Waiting);
                self.queue.push_back(path.to_string());
                None
            }
        }
    }

    /// Over [`THUMB_KEEP`] ready thumbnails the ones not asked for longest are let go (36 KB each on the
    /// GPU, and the browser registers every ready one with egui each frame); they come back from the disk
    /// cache when shown again.
    fn forget_thumbs(&mut self) {
        self.thumb_tick += 1;
        if self.thumb_tick % 120 != 0 {
            return;
        }
        // one that just arrived counts as asked for now
        let tick = self.thumb_tick;
        for (p, s) in &self.thumbs {
            if matches!(s, ThumbState::Ready(_)) && !self.thumb_used.contains_key(p) {
                self.thumb_used.insert(p.clone(), tick);
            }
        }
        let ready: Vec<(&String, u64)> = self.thumbs.iter().filter(|(_, s)| matches!(s, ThumbState::Ready(_))).map(|(p, _)| (p, self.thumb_used[p])).collect();
        if ready.len() <= THUMB_KEEP {
            return;
        }
        let recent = self.thumb_tick.saturating_sub(120);
        let mut old: Vec<(String, u64)> = ready.iter().filter(|(_, t)| *t < recent).map(|(p, t)| ((*p).clone(), *t)).collect();
        old.sort_by_key(|x| x.1);
        let n = (ready.len() - THUMB_KEEP * 3 / 4).min(old.len());
        for (p, _) in old.into_iter().take(n) {
            self.thumbs.remove(&p);
            self.thumb_used.remove(&p);
        }
    }

    pub fn thumb_file(&self, path: &str) -> PathBuf {
        self.dir.join(THUMBS).join(thumb_name(path))
    }

    pub fn pending_thumbs(&self) -> usize {
        self.queue.len() + self.decoding + self.slots.iter().filter(|s| s.is_some()).count()
    }

    fn fail_thumb(&mut self, path: String) {
        self.failed_at.insert(path.clone(), Instant::now());
        self.thumbs.insert(path, ThumbState::Failed);
    }
}

fn load_png(path: &std::path::Path) -> Option<Image> {
    let bytes = std::fs::read(path).ok()?;
    Image::from_buffer(&bytes, ImageType::Extension("png"), CompressedImageFormats::NONE, true, ImageSampler::linear(), RenderAssetUsages::RENDER_WORLD)
        .ok()
}

/// Model path and skin of a thumbnail key (`path` or `path#skin`).
pub fn thumb_key(key: &str) -> (&str, u32) {
    match key.rsplit_once('#') {
        Some((p, s)) => (p, s.parse().unwrap_or(0)),
        None => (key, 0),
    }
}

fn model_in_use(world: &World, path: &str) -> bool {
    world.resource::<Ents>().pick.values().any(|p| p.model.as_deref() == Some(path))
}

/// Feeds thumbnail slots: cached PNGs are read, the rest are rendered on their own render layer.
pub fn thumb_driver(world: &mut World) {
    if !world.contains_resource::<Catalog>() || !world.contains_resource::<Lib>() {
        return;
    }
    world.resource_mut::<Catalog>().forget_thumbs();
    if world.resource::<Catalog>().thumb_tick % 120 == 60 {
        world.resource_mut::<Lib>().drop_loose();
    }
    // finished background loads
    let batches: Vec<(Vec<String>, AssetBatch)> = {
        let cat = world.resource::<Catalog>();
        cat.rx.lock().unwrap().try_iter().collect()
    };
    for (paths, batch) in batches {
        world.resource_scope(|world, mut lib: Mut<Lib>| {
            world.resource_scope(|world, mut images: Mut<Assets<Image>>| {
                world.resource_scope(|world, mut meshes: Mut<Assets<Mesh>>| {
                    let mut mats = world.resource_mut::<Assets<WfMaterial>>();
                    lib.upload_loose(batch, &mut images, &mut meshes, &mut mats);
                })
            })
        });
        let mut cat = world.resource_mut::<Catalog>();
        for p in paths {
            cat.loading.remove(&p);
        }
    }
    let decoded: Vec<(String, Option<Image>)> = {
        let cat = world.resource::<Catalog>();
        cat.png_rx.lock().unwrap().try_iter().collect()
    };
    for (path, img) in decoded {
        let h = img.map(|i| world.resource_mut::<Assets<Image>>().add(i));
        let mut cat = world.resource_mut::<Catalog>();
        cat.decoding = cat.decoding.saturating_sub(1);
        match h {
            Some(h) => {
                cat.thumbs.insert(path, ThumbState::Ready(h));
            }
            // the worker removed the bad file: draw the model again, once
            None if cat.redraw.insert(path.clone()) => cat.queue.push_back(path),
            None => cat.fail_thumb(path),
        }
    }

    for k in 0..SLOTS {
        let slot = world.resource_mut::<Catalog>().slots[k].take();
        match slot {
            Some(mut s) => {
                s.frames += 1;
                if !s.requested && s.frames >= 6 {
                    let flag = s.captured.clone();
                    world
                        .spawn(Screenshot::image(s.image.clone()))
                        .observe(save_to_disk(s.file.clone()))
                        .observe(move |ev: On<ScreenshotCaptured>| {
                            let d = ev.image.data.as_deref().unwrap_or(&[]);
                            let flat = d.chunks_exact(4).all(|px| px == &d[..4.min(d.len())]);
                            *flag.lock().unwrap() = Some(flat);
                        });
                    s.requested = true;
                }
                let got = *s.captured.lock().unwrap();
                // a model whose pipelines were not ready yet renders as plain background; try again later
                if got == Some(true) {
                    let n = {
                        let mut cat = world.resource_mut::<Catalog>();
                        let n = cat.attempts.entry(s.path.clone()).or_insert(0);
                        *n += 1;
                        *n
                    };
                    if n < 4 {
                        world.entity_mut(s.cam).despawn();
                        world.entity_mut(s.root).despawn();
                        let _ = std::fs::remove_file(&s.file);
                        world.resource_mut::<Catalog>().queue.push_back(s.path.clone());
                        continue;
                    }
                }
                let done = got.is_some();
                // still blank after the retries: no picture rather than an empty one, asked for again later
                let blank = got == Some(true);
                if done || s.frames > 600 {
                    world.entity_mut(s.cam).despawn();
                    world.entity_mut(s.root).despawn();
                    let model = thumb_key(&s.path).0.to_string();
                    let busy = model_in_use(world, &model) || world.resource::<Catalog>().slots.iter().flatten().any(|o| thumb_key(&o.path).0 == model);
                    if !busy {
                        world.resource_mut::<Lib>().models.remove(&model);
                    }
                    if blank {
                        let _ = std::fs::remove_file(&s.file);
                    }
                    let mut cat = world.resource_mut::<Catalog>();
                    if done && !blank {
                        cat.rendered += 1;
                        cat.thumbs.insert(s.path.clone(), ThumbState::Ready(s.image.clone()));
                    } else {
                        cat.fail_thumb(s.path.clone());
                    }
                } else {
                    world.resource_mut::<Catalog>().slots[k] = Some(s);
                }
            }
            None => start_slot(world, k),
        }
    }
}

fn start_slot(world: &mut World, k: usize) {
    // take the next thumbnail that can start now; models still loading stay queued
    let mut need_load = Vec::new();
    let next = {
        let mut cat = world.resource_mut::<Catalog>();
        let mut picked = None;
        let n = cat.queue.len();
        for _ in 0..n {
            let p = cat.queue.pop_front().unwrap();
            let file = cat.thumb_file(&p);
            // a cached flat image is about 500 bytes; render those again
            let small = std::fs::metadata(&file).map(|m| m.len() < 800).unwrap_or(false);
            if small {
                let _ = std::fs::remove_file(&file);
            }
            if file.is_file() {
                picked = Some((p, file, true));
                break;
            }
            if cat.loading.contains(thumb_key(&p).0) {
                cat.queue.push_back(p);
                continue;
            }
            picked = Some((p, file, false));
            break;
        }
        picked
    };
    let Some((path, file, cached)) = next else { return };
    if cached {
        let mut cat = world.resource_mut::<Catalog>();
        if cat.png_tx.send((path.clone(), file)).is_ok() {
            cat.decoding += 1;
        } else {
            cat.fail_thumb(path);
        }
        return;
    }
    let model = thumb_key(&path).0.to_string();
    let skin = thumb_key(&path).1 as usize;
    if !world.resource::<Lib>().models.contains_key(&model) {
        // load this one and a few more queued ones on a worker thread
        need_load.push(model.clone());
        {
            let lib = world.resource::<Lib>();
            let cat = world.resource::<Catalog>();
            let more: Vec<String> = cat
                .queue
                .iter()
                .filter(|p| !cat.thumb_file(p).is_file())
                .map(|p| thumb_key(p).0.to_string())
                .filter(|m| !cat.loading.contains(m) && !lib.models.contains_key(m) && *m != model)
                .take(7)
                .collect();
            need_load.extend(more);
        }
        {
            let mut cat = world.resource_mut::<Catalog>();
            for p in &need_load {
                cat.loading.insert(p.clone());
            }
            cat.queue.push_back(path);
        }
        let lib = world.resource::<Lib>();
        let vfs = lib.vfs.clone();
        let have_m = lib.have_mats();
        let have_t = lib.have_tex();
        let relief = lib.relief_applied;
        let tex_gen = lib.tex_gen();
        let tx = world.resource::<Catalog>().tx.clone();
        let paths = need_load;
        crate::bg::spawn(move || {
            let mut st = scene::Stats::default();
            let mut b = scene::build_assets(&vfs, &paths, &[], &have_m, &have_t, relief, None, &mut st);
            b.tex_gen = Some(tex_gen);
            let _ = tx.send((paths, b));
        });
        return;
    }
    let info = world.resource::<Lib>().models[&model].info.clone();
    let layer = RenderLayers::layer(k + 1);
    let root = editor::spawn_model(world, &model, skin, Transform::IDENTITY, Some(layer.clone()));
    let c = (info.min + info.max) * 0.5;
    let r = ((info.max - info.min).length() * 0.5).max(4.0);
    let fov = 30f32.to_radians();
    let dist = r / (fov * 0.5).sin() * 1.02;
    let dir = Vec3::new(1.0, 0.55, -0.75).normalize();
    let eye = c + dir * dist;
    let mut img = Image::new_target_texture(THUMB, THUMB, TextureFormat::Bgra8UnormSrgb, None);
    img.texture_descriptor.usage |= TextureUsages::COPY_SRC;
    let image = world.resource_mut::<Assets<Image>>().add(img);
    let cam = world
        .spawn((
            Camera3d::default(),
            Camera { order: -10 - k as isize, clear_color: ClearColorConfig::Custom(THUMB_BACK), ..default() },
            Projection::Perspective(PerspectiveProjection { fov, near: (dist - r).max(0.5) * 0.5, far: dist + r * 2.0, ..default() }),
            Tonemapping::None,
            Transform::from_translation(eye).looking_at(c, Vec3::Y),
            RenderTarget::Image(image.clone().into()),
            layer,
        ))
        .id();
    world.resource_mut::<Catalog>().slots[k] = Some(Slot {
        path,
        cam,
        root,
        image,
        frames: 0,
        requested: false,
        captured: Arc::new(Mutex::new(None)),
        file,
    });
}
