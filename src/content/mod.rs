//! «Ресурсы проекта»: the project's own folder of models, materials and sounds. Files dropped on the window go into
//! it (Source files at their own game paths, pictures as new materials), the content index sees them at once,
//! and a build packs the ones the map uses into the BSP.

pub mod addonpack;
pub mod clip;
pub mod glow;
pub mod import;
pub mod library;
pub mod ownwater;
pub mod pak;
pub mod recolor;
pub mod sendpack;
pub mod share;
pub mod texset;
pub mod vtf;
pub mod windows;
pub mod colors;
pub mod workshop;

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, mpsc};
use std::time::Instant;

use bevy::prelude::*;
use bevy::window::PrimaryWindow;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::actions::Actions;
use crate::app::project::ProjectState;
use crate::editor::Editor;
use crate::vfs::{Vfs, normalize};
use import::{Clear, MaterialJob, Second, Use};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Model,
    Material,
    Sound,
    /// A texture no material of the folder names.
    Texture,
}

impl Kind {
    pub fn ru(self) -> &'static str {
        match self {
            Kind::Model => "модель",
            Kind::Material => "материал",
            Kind::Sound => "звук",
            Kind::Texture => "текстура",
        }
    }
}

/// One resource of the folder: a model with its parts, a material with its textures, a sound.
#[derive(Clone, Debug)]
pub struct Entry {
    /// Path inside the game of its main file.
    pub rel: String,
    pub kind: Kind,
    /// Its files with the main one first, inside the game.
    pub files: Vec<String>,
    pub bytes: u64,
    /// The name as the map writes it: models/x.mdl, a material without materials/ and .vmt, a sound without sound/.
    pub name: String,
    /// The owner's own words for it, given on its card.
    pub title: Option<String>,
}

/// Titles of resources, kept in the folder beside materials/ (never packed).
const TITLES: &str = "names.json";

fn titles(root: &Path) -> BTreeMap<String, String> {
    std::fs::read_to_string(root.join(TITLES)).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// The owner's name of a material in the project folder («Снег»), for places that would show its file name.
pub fn material_title(m: &str) -> Option<String> {
    let m = normalize(m).trim_start_matches("materials/").trim_end_matches(".vmt").to_string();
    shared()
        .entries
        .iter()
        .find(|e| e.kind == Kind::Material && e.name.eq_ignore_ascii_case(&m))
        .and_then(|e| e.title.clone())
        .or_else(|| library::note_of(&m).map(|n| n.title).filter(|t| !t.is_empty()))
}

/// [`material_title`] of every material that has one, keyed by the lowercase name, for lists that look up
/// thousands of names at once.
pub fn material_titles() -> HashMap<String, String> {
    let mut out: HashMap<String, String> = HashMap::new();
    let mut seen = std::collections::HashSet::new();
    for e in shared().entries.iter().filter(|e| e.kind == Kind::Material) {
        let k = e.name.to_ascii_lowercase();
        // the first entry of a name decides, as in material_title; one without a title leaves it to the packs
        if seen.insert(k.clone()) {
            if let Some(t) = &e.title {
                out.insert(k, t.clone());
            }
        }
    }
    for p in library::packs().iter().filter(|p| p.m.on) {
        for (m, n) in &p.m.textures {
            if !n.title.is_empty() {
                out.entry(m.clone()).or_insert_with(|| n.title.clone());
            }
        }
    }
    out
}

/// A name the owner reads for a file of the folder. A names file that cannot be read is left as it is (the name is
/// skipped): rewriting it would lose every other name in it.
pub(crate) fn set_title(root: &Path, rel: &str, title: &str) {
    let f = root.join(TITLES);
    let mut m: BTreeMap<String, String> = match std::fs::read_to_string(&f) {
        Ok(t) => match serde_json::from_str(&t) {
            Ok(m) => m,
            Err(e) => {
                crate::wlog!("ресурсы: {} не прочитан ({e}), имя «{title}» не записано", f.display());
                return;
            }
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => BTreeMap::new(),
        Err(e) => {
            crate::wlog!("ресурсы: {} не прочитан ({e}), имя «{title}» не записано", f.display());
            return;
        }
    };
    m.insert(rel.to_string(), title.trim().to_string());
    if let Ok(t) = serde_json::to_string_pretty(&m) {
        if let Err(e) = crate::doc::write_atomic(&f, &t, None) {
            crate::wlog!("ресурсы: {e}");
        }
    }
}

/// A picture waiting for its card to be filled in.
#[derive(Clone, Debug)]
pub struct Card {
    pub id: u64,
    pub image: PathBuf,
    pub title: String,
    pub usage: Use,
    pub second: Option<Second>,
    pub surface: String,
    /// On a face: stretched once over it, not repeated.
    pub fit: bool,
    pub clear: Clear,
    pub glow: bool,
    /// «Объёмная поверхность» and its depth (the relief strength of the normal map).
    pub relief: bool,
    pub depth: f32,
    pub shiny: bool,
    pub grain: bool,
    pub motion: import::Motion,
    /// Picture size, read when the card opens: the card says what size the game gets.
    pub size: Option<(u32, u32)>,
    /// The picture has transparent parts.
    pub alpha: bool,
    pub error: Option<String>,
    /// The own texture this card makes again under its name («Изменить»), not a new one.
    pub editing: Option<String>,
    /// A recoloured copy of this game material («Сделать свою копию»): only the colour is chosen.
    pub copy_of: Option<String>,
    pub tone: recolor::Tone,
    /// Said on the card in warning colour: where a copied picture comes from when not every player has it.
    pub note: Option<String>,
    pub anim: CardAnim,
    /// «Небо» from six pictures dropped together, in [`import::SKY_SIDES`] order; empty: the picture is a panorama.
    pub sides: Vec<PathBuf>,
    /// Extra maps of a texture set for a wall material.
    pub set: Option<import::TexMaps>,
    /// True when any map in the set differs in size from the colour picture or is not a power of two.
    pub set_size_note: bool,
    /// True when editing a set material whose `sources/<m>.set/` pictures are not on this computer:
    /// surface maps, block and companion are preserved as they are and cannot be edited here.
    pub set_locked: bool,
}

impl Card {
    pub fn refresh_set_note(&mut self) {
        self.set_size_note = set_needs_resize(self.size, &self.image, self.set.as_ref());
    }
}

fn image_dims(p: &Path) -> Option<(u32, u32)> {
    if import::ext_of(p) == "vtf" {
        return std::fs::read(p).ok().and_then(|b| crate::texture::vtf_size(&b));
    }
    image::ImageReader::open(p).ok()?.with_guessed_format().ok()?.into_dimensions().ok()
}

fn set_needs_resize(color_size: Option<(u32, u32)>, image: &Path, set: Option<&import::TexMaps>) -> bool {
    let Some(s) = set.filter(|s| !s.is_empty()) else {
        return false;
    };
    let mut dims: Vec<(u32, u32)> = Vec::new();
    if let Some(d) = color_size.or_else(|| image_dims(image)) {
        dims.push(d);
    }
    for p in [&s.normal, &s.roughness, &s.ao, &s.height, &s.metal, &s.arm].into_iter().flatten() {
        if let Some(d) = image_dims(p) {
            dims.push(d);
        }
    }
    if dims.is_empty() {
        return false;
    }
    let first = dims[0];
    dims.iter().any(|&(w, h)| !w.is_power_of_two() || !h.is_power_of_two() || (w, h) != first)
}

/// A picture that looks like a panorama shot all round: twice as wide as high, and big enough to be one.
pub fn is_panorama(size: Option<(u32, u32)>) -> bool {
    size.is_some_and(|(w, h)| w >= 1024 && h > 0 && (w as f32 / h as f32 - 2.0).abs() < 0.1)
}

/// «Одна анимация» of a card.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CardAnim {
    /// Pictures dropped together with this one, in name order: the frames after it.
    pub frames: Vec<PathBuf>,
    /// Their own cards while they wait as pictures of their own.
    pub group: Vec<u64>,
    /// Frames inside the picture itself (a GIF), known once the card has read it.
    pub in_file: u32,
    pub on: bool,
    pub fps: f32,
}

/// Pace of a new animation, frames a second, and the range the card offers.
pub const ANIM_FPS: f32 = 10.0;
pub const ANIM_FPS_RANGE: (f32, f32) = (1.0, 30.0);

impl CardAnim {
    /// The card can be an animation: several pictures or a picture with frames.
    pub fn offered(&self) -> bool {
        !self.frames.is_empty() || self.in_file > 1
    }

    /// Frames the texture gets.
    pub fn count(&self) -> usize {
        if self.on {
            self.in_file.max(1) as usize + self.frames.len()
        } else {
            1
        }
    }

    /// What goes to the material: None for a still picture. On with one frame (a GIF not read yet) the material
    /// learns the frames from the file itself.
    pub fn job(&self) -> Option<import::Anim> {
        self.on.then(|| import::Anim { fps: self.fps, frames: self.frames.clone() })
    }
}

/// Turns «Одна анимация» of a card on or off. The pictures it takes as frames leave the list of cards waiting,
/// and come back as cards of their own when it is turned off.
pub fn set_anim(id: u64, on: bool) {
    let frames = {
        let mut s = shared();
        let Some(c) = s.cards.iter_mut().find(|c| c.id == id) else { return };
        if c.anim.on == on {
            return;
        }
        c.anim.on = on;
        let frames = c.anim.frames.clone();
        if on {
            let group = std::mem::take(&mut c.anim.group);
            s.cards.retain(|o| !group.contains(&o.id));
            drop(s);
            // the first picture may be opaque and a later one not: the card offers its holes then
            crate::bg::spawn(move || {
                let alpha = frames.iter().any(|p| import::load_picture(p).is_ok_and(|x| x.pixels().any(|q| q.0[3] < 250)));
                send_done(Done::FramesAlpha { id, alpha });
            });
            return;
        }
        // a remade animation's frames are its kept pictures, not cards to come back
        if c.editing.is_some() {
            return;
        }
        frames
    };
    let group: Vec<u64> = frames.into_iter().map(new_card).collect();
    if let Some(c) = shared().cards.iter_mut().find(|c| c.id == id) {
        c.anim.group = group;
    }
}

/// Something the map uses that is nowhere: neither in the project folder nor in the game.
#[derive(Clone, Debug, serde::Serialize)]
pub struct Missing {
    pub kind: Kind,
    pub name: String,
    pub ids: Vec<u64>,
}

/// A model whose .mdl is there but a file it cannot do without is not: the view draws a box for it and the build
/// drops it.
#[derive(Clone, Debug, serde::Serialize)]
pub struct Broken {
    pub name: String,
    /// The missing file, inside the game.
    pub part: String,
    /// Where the .mdl is read from, in words: «из дополнения «…»».
    pub from: String,
    pub ids: Vec<u64>,
}

/// Where a file is read from, as words to put in a sentence.
pub fn from_words(vfs: &Vfs, rel: &str) -> String {
    match vfs.source_of(rel) {
        Some(crate::vfs::Origin::Own { from, .. }) if from == "проект" => "из папки проекта".into(),
        Some(crate::vfs::Origin::Own { from, .. }) if from.starts_with("набор ") => format!("из {}", from.replacen("набор", "набора", 1)),
        Some(crate::vfs::Origin::Own { from, .. }) if !from.is_empty() => format!("из дополнения «{from}»"),
        _ => "из игры".into(),
    }
}

/// The file a present model lacks to be drawn and built: the same parts `model::load` reads.
pub fn model_gap(vfs: &Vfs, m: &str) -> Option<String> {
    if !vfs.exists(m) {
        return None;
    }
    let base = m.trim_end_matches(".mdl");
    if !vfs.exists(&format!("{base}.vvd")) {
        return Some(format!("{base}.vvd"));
    }
    (!["dx90.vtx", "vtx", "dx80.vtx", "sw.vtx"].iter().any(|e| vfs.exists(&format!("{base}.{e}")))).then(|| format!("{base}.dx90.vtx"))
}

/// A model the editor cannot draw and the build cannot put in, in a line for «Проблемы»; `None` when it is whole.
pub fn model_trouble(vfs: &Vfs, m: &str) -> Option<String> {
    let file = |p: &str| p.rsplit('/').next().unwrap_or(p).to_string();
    if !vfs.exists(m) {
        return Some(format!("нет файла {} ни в игре, ни в дополнениях", file(m)));
    }
    model_gap(vfs, m).map(|part| format!("нет файла {}, модель {}", file(&part), from_words(vfs, m)))
}

#[derive(Clone, Debug, Default)]
pub struct Usage {
    /// Entry rel → things on the map that use it.
    pub used: BTreeMap<String, Vec<u64>>,
    pub missing: Vec<Missing>,
    pub broken: Vec<Broken>,
    /// Project files the build packs: path inside the game, file.
    pub pack: Vec<(String, PathBuf)>,
    pub pack_bytes: u64,
    pub workshop: workshop::Report,
    /// Library packs the map takes things from: folder name, name, things.
    pub packs: Vec<(String, String, Vec<u64>)>,
    /// Per pack folder: what the map names that is read from it, and every file of it the map needs.
    pub pack_refs: BTreeMap<String, BTreeSet<String>>,
    pub pack_files: BTreeMap<String, BTreeSet<String>>,
    /// Switched-off packs that hold files the map misses: folder name, name, things.
    pub off: Vec<(String, String, Vec<u64>)>,
    /// Material the map names → how many things carry it.
    pub things: BTreeMap<String, usize>,
    pub key: Option<(u64, u64, u64)>,
}

/// How the last import went, for the plate under the list.
#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct Outcome {
    pub added: Vec<String>,
    pub refused: Vec<(String, String)>,
    pub notes: Vec<String>,
}

#[derive(Default)]
pub struct Shared {
    pub root: Option<PathBuf>,
    /// Folder inside materials/ and sound/ for files that do not say where they go.
    pub own: String,
    pub entries: Vec<Entry>,
    pub rev: u64,
    pub cards: VecDeque<Card>,
    pub next_card: u64,
    pub usage: Usage,
    pub last: Option<Outcome>,
    pub busy: usize,
    /// The «Ресурсы» list is on screen: usage is kept fresh only then.
    pub watched: Option<Instant>,
    /// Paths dropped on the window, taken together a frame after the last one.
    drops: Vec<PathBuf>,
    drop_frame: u64,
    /// Folder opened through «Показать в папке» in a hidden window (tests), instead of Explorer.
    pub revealed: Option<PathBuf>,
    pub dialog_open: bool,
    /// A pack being added or written out, in words, while it runs.
    pub lib_busy: Option<String>,
    /// Library jobs started and not done yet: they run one after another.
    lib_jobs: usize,
    /// How the last pack job went, for the «Наборы» window.
    pub lib_last: Option<Result<String, String>>,
    /// Packs the open map remembers and this computer lacks or has switched off.
    pub needs: Vec<library::Need>,
    /// The map the needs were read for.
    needs_for: Option<(PathBuf, u64)>,
    /// The «Наборы» window is open.
    pub packs_open: bool,
    /// Pictures picked from «Наклейка» open their cards as stickers.
    pub sticker_next: bool,
    /// «Мои текстуры» whole, for the share whose save dialog is open.
    share_whole: bool,
}

static SHARED: std::sync::LazyLock<Mutex<Shared>> = std::sync::LazyLock::new(Default::default);
static DONE: std::sync::LazyLock<Mutex<Option<mpsc::Receiver<Done>>>> = std::sync::LazyLock::new(Default::default);
static DONE_TX: std::sync::LazyLock<Mutex<Option<mpsc::Sender<Done>>>> = std::sync::LazyLock::new(Default::default);
static PICKED: Mutex<Option<Vec<PathBuf>>> = Mutex::new(None);

enum Done {
    /// `replaces`: in «Онлайн» an own texture already sent is changed under a new name, and this old one gives way.
    Material { card: Card, result: Result<Vec<String>, String>, noted: Result<(), String>, material: String, epoch: Option<u64>, replaces: Option<String> },
    CardInfo { id: u64, size: Option<(u32, u32)>, alpha: bool, frames: u32, fps: Option<f32> },
    FramesAlpha { id: u64, alpha: bool },
    Added { from: PathBuf, result: Result<library::Added, String>, last: bool },
    Exported { name: String, to: PathBuf, result: Result<u64, String> },
    Shared { name: String, to: PathBuf, result: Result<u64, String>, notes: Vec<String> },
    Received { from: PathBuf, result: Result<share::Received, String> },
    Pasted { got: Result<Option<clip::Got>, String>, sticker: bool, or_paste: bool },
}

static PICKED_PACKS: Mutex<Option<Vec<PathBuf>>> = Mutex::new(None);
static PICKED_EXPORT: Mutex<Option<(String, Option<PathBuf>)>> = Mutex::new(None);
static PICKED_SHARE: Mutex<Option<(bool, Option<PathBuf>)>> = Mutex::new(None);
static PICKED_MAP: Mutex<Option<(u64, String, Option<PathBuf>)>> = Mutex::new(None);

/// Opens a file dialog to choose one surface map for a waiting texture card.
pub fn pick_set_map(card_id: u64, slot: &str) {
    if shared().dialog_open {
        return;
    }
    shared().dialog_open = true;
    let slot = slot.to_string();
    crate::bg::spawn(move || {
        let r = rfd::FileDialog::new()
            .set_title(crate::lang::tr("Выбрать карту поверхности"))
            .add_filter(crate::lang::tr("Картинки"), &["png", "jpg", "jpeg", "tga", "bmp"])
            .pick_file();
        *PICKED_MAP.lock().unwrap() = Some((card_id, slot, r));
    });
}

pub fn shared() -> MutexGuard<'static, Shared> {
    SHARED.lock().unwrap_or_else(|e| e.into_inner())
}

/// Goes up whenever the folder changes, so lists built from the content index can be rebuilt.
pub fn rev() -> u64 {
    shared().rev
}

/// A map with a project is open: dropped resources have somewhere to go.
pub fn accepting() -> bool {
    shared().root.is_some()
}

/// A file dropped on the window; the drop is read once all its files have arrived.
pub fn queue_drop(p: PathBuf) {
    let mut s = shared();
    s.drops.push(p);
    s.drop_frame = 0;
}

pub fn add(app: &mut App) {
    let (tx, rx) = mpsc::channel();
    *DONE.lock().unwrap() = Some(rx);
    *DONE_TX.lock().unwrap() = Some(tx);
    app.add_systems(Update, drive.after(crate::actions::run_actions));
    app.add_systems(bevy_egui::EguiPrimaryContextPass, crate::ui::resources::windows);
}

pub(crate) fn own_name(l: &crate::app::project::Located, map: &Path) -> String {
    let n = if l.proj.name.trim().is_empty() { map.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default() } else { l.proj.name.clone() };
    format!("rh_{}", import::slug(&n))
}

/// The folder's files grouped into resources.
fn group(files: &[(String, PathBuf)]) -> Vec<Entry> {
    let size = |p: &Path| std::fs::metadata(p).map(|m| m.len()).unwrap_or(0);
    let by: BTreeMap<&str, &PathBuf> = files.iter().map(|(k, p)| (k.as_str(), p)).collect();
    let mut claimed: BTreeSet<String> = BTreeSet::new();
    let mut out = Vec::new();
    for (rel, p) in files {
        if let Some(base) = rel.strip_suffix(".mdl") {
            let mut fs = vec![rel.clone()];
            for part in import::MODEL_PARTS {
                let r = format!("{base}.{part}");
                if by.contains_key(r.as_str()) {
                    fs.push(r);
                }
            }
            let bytes = fs.iter().filter_map(|f| by.get(f.as_str())).map(|p| size(p)).sum();
            claimed.extend(fs.iter().cloned());
            out.push(Entry { rel: rel.clone(), kind: Kind::Model, files: fs, bytes, name: rel.clone(), title: None });
        } else if let Some(m) = rel.strip_suffix(".vmt").and_then(|r| r.strip_prefix("materials/")) {
            let read_vmt = |name: &str| by.get(format!("materials/{name}.vmt").as_str()).and_then(|f| std::fs::read_to_string(f).ok());
            if import::is_pbr_part(m, |name| read_vmt(name)) {
                continue;
            }
            let text = std::fs::read_to_string(p).unwrap_or_default();
            let mut fs = vec![rel.clone()];
            for t in import::vmt_refs(&text).0 {
                let r = format!("materials/{t}.vtf");
                if by.contains_key(r.as_str()) && !fs.contains(&r) {
                    fs.push(r);
                }
            }
            for fb in import::vmt_dx_fallbacks(&text) {
                if import::is_pbr_part(&fb, |name| read_vmt(name)) {
                    let fb_rel = format!("materials/{fb}.vmt");
                    if let Some(fb_p) = by.get(fb_rel.as_str()) {
                        if !fs.contains(&fb_rel) {
                            fs.push(fb_rel);
                        }
                        let fb_text = std::fs::read_to_string(fb_p).unwrap_or_default();
                        for t in import::vmt_own_tex_refs(&fb_text, true) {
                            let r = format!("materials/{t}.vtf");
                            if by.contains_key(r.as_str()) && !fs.contains(&r) {
                                fs.push(r);
                            }
                        }
                    }
                }
            }
            let bytes = fs.iter().filter_map(|f| by.get(f.as_str())).map(|p| size(p)).sum();
            claimed.extend(fs.iter().cloned());
            out.push(Entry { rel: rel.clone(), kind: Kind::Material, files: fs, bytes, name: m.to_string(), title: None });
        } else if let Some(s) = rel.strip_prefix("sound/") {
            claimed.insert(rel.clone());
            out.push(Entry { rel: rel.clone(), kind: Kind::Sound, files: vec![rel.clone()], bytes: size(p), name: s.to_string(), title: None });
        }
    }
    for (rel, p) in files {
        if rel.ends_with(".vtf") && !claimed.contains(rel) {
            let name = rel.trim_start_matches("materials/").trim_end_matches(".vtf").to_string();
            out.push(Entry { rel: rel.clone(), kind: Kind::Texture, files: vec![rel.clone()], bytes: size(p), name, title: None });
        }
    }
    out
}

/// Catalogue rows for the folder's models: size and the static flag from each model's header.
fn own_items(entries: &[Entry], root: &Path) -> Vec<crate::catalog::Item> {
    entries
        .iter()
        .filter(|e| e.kind == Kind::Model)
        .map(|e| {
            let h = std::fs::read(root.join(&e.rel)).ok().and_then(|b| import::mdl_head(&b).ok());
            crate::catalog::Item {
                path: e.rel.clone(),
                pack: crate::catalog::OWN_PACK.into(),
                pack_title: "Свои ресурсы".into(),
                cat: "own".into(),
                cat_label: "Свои".into(),
                banned: false,
                static_prop: h.as_ref().is_some_and(|h| h.static_prop),
                on_map: false,
                lo: h.as_ref().map_or([0.0; 3], |h| h.lo),
                hi: h.as_ref().map_or([0.0; 3], |h| h.hi),
            }
        })
        .collect()
}

/// Catalogue rows for the models of the library's enabled packs, each under its pack's name.
fn library_items(vfs: &Vfs) -> Vec<crate::catalog::Item> {
    vfs.library_models()
        .into_iter()
        .map(|(path, id, title)| {
            let h = vfs.read(&path).and_then(|b| import::mdl_head(&b).ok());
            crate::catalog::Item {
                cat: crate::catalog::guess_cat(&path).into(),
                cat_label: String::new(),
                banned: false,
                pack: format!("{}{id}", crate::catalog::LIB_PACK),
                pack_title: format!("Набор «{title}»"),
                static_prop: h.as_ref().is_none_or(|h| h.static_prop),
                on_map: false,
                lo: h.as_ref().map_or([0.0; 3], |h| h.lo),
                hi: h.as_ref().map_or([0.0; 3], |h| h.hi),
                path,
            }
        })
        .collect()
}

/// Reads the folder again and tells everything that lists content.
pub(crate) fn rescan(world: &mut World) {
    let Some(vfs) = world.get_resource::<crate::assets::Lib>().map(|l| l.vfs.clone()) else { return };
    vfs.rescan_project();
    vfs.set_library(library::mounted());
    let lib_items = library_items(&vfs);
    if let Some(mut cat) = world.get_resource_mut::<crate::catalog::Catalog>() {
        cat.set_library(lib_items);
    }
    let files = vfs.project_files();
    let mut entries = group(&files);
    let root = vfs.project_root();
    if let Some(r) = &root {
        let names = titles(r);
        for e in entries.iter_mut() {
            e.title = names.get(&e.rel).cloned();
        }
    }
    if let (Some(root), Some(mut cat)) = (root.as_ref(), world.get_resource_mut::<crate::catalog::Catalog>()) {
        cat.set_own(own_items(&entries, root));
    }
    world.resource_mut::<crate::paint::Palette>().built = false;
    let mut s = shared();
    s.entries = entries;
    s.rev += 1;
    s.usage.key = None;
}

// ------------------------------------------------------------------------------------------ what the map uses

/// Names the map uses, each with the things that use it.
#[derive(Default)]
pub struct Refs {
    pub materials: BTreeMap<String, Vec<u64>>,
    pub models: BTreeMap<String, Vec<u64>>,
    pub sounds: BTreeMap<String, Vec<u64>>,
}

fn sound_name(v: &str) -> Option<String> {
    let l = v.trim().trim_start_matches(['*', '#', '@', '<', '>', '^', ')', '(', '}', '$', '!', '?', '&', '~', '`', '+', '%']).to_ascii_lowercase();
    ([".wav", ".mp3", ".ogg"].iter().any(|e| l.ends_with(e))).then(|| normalize(&l).trim_start_matches("sound/").to_string())
}

pub fn refs(doc: &crate::doc::Doc) -> Refs {
    let mut r = Refs::default();
    let ids: Vec<u64> = doc.solids().map(|(id, _)| id).collect();
    for id in ids {
        let Some(text) = doc.solid(id) else { continue };
        let mut rest = text;
        while let Some(k) = rest.find("\"material\"") {
            rest = &rest[k + 10..];
            let Some(a) = rest.find('"') else { break };
            let Some(b) = rest[a + 1..].find('"') else { break };
            let m = normalize(&rest[a + 1..a + 1 + b]);
            rest = &rest[a + 2 + b..];
            let v = r.materials.entry(m).or_default();
            if v.last() != Some(&id) {
                v.push(id);
            }
        }
    }
    for (id, e) in doc.points() {
        for (k, v) in &e.kv {
            let k = k.to_ascii_lowercase();
            if k == "model" && v.to_ascii_lowercase().ends_with(".mdl") {
                r.models.entry(normalize(v)).or_default().push(id);
            } else if ["texture", "material", "detailmaterial"].contains(&k.as_str()) && !v.trim().is_empty() {
                r.materials.entry(normalize(v).trim_start_matches("materials/").trim_end_matches(".vmt").to_string()).or_default().push(id);
            } else if let Some(s) = sound_name(v) {
                r.sounds.entry(s).or_default().push(id);
            }
        }
        // a material put on a part of a model: its textures go with the map like any other's
        for s in crate::slots::swaps(e) {
            let v = r.materials.entry(s.mat).or_default();
            if v.last() != Some(&id) {
                v.push(id);
            }
        }
    }
    if let Some(d) = doc.world_key("detailmaterial").filter(|d| !d.trim().is_empty()) {
        r.materials.entry(normalize(&d)).or_default();
    }
    // the sky's six faces go with the map when they are the editor's to pack
    if let Some(sky) = doc.world_key("skyname").filter(|s| !s.trim().is_empty()) {
        for suf in import::SKY_SIDES {
            r.materials.entry(normalize(&format!("skybox/{}{suf}", sky.trim()))).or_default();
        }
    }
    r
}

/// The file is the editor's to pack: from the project folder or a library pack, which players do not have.
fn own(vfs: &Vfs, rel: &str) -> bool {
    vfs.is_project(rel) || vfs.is_library(rel)
}

/// A material's own files that live in the project or a library pack: the .vmt, its textures, a material it
/// includes.
fn material_files(vfs: &Vfs, m: &str, out: &mut BTreeSet<String>, depth: u32) {
    let rel = format!("materials/{m}.vmt");
    if depth > 4 || !vfs.exists(&rel) {
        return;
    }
    if own(vfs, &rel) {
        out.insert(rel.clone());
    }
    // players get the game's own material, so its textures are what the project may override; an addon's copy
    // over it names files no one needs
    let bytes = if vfs.source_of(&rel) == Some(crate::vfs::Origin::Base) { vfs.read_stock(&rel) } else { vfs.read(&rel) };
    let text = bytes.map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    let refs = import::vmt_pack_refs(&text, |r| vfs.exists(r), |r| own(vfs, r));
    for t in refs.all_tex() {
        let r = format!("materials/{t}.vtf");
        if own(vfs, &r) {
            out.insert(r);
        }
    }
    if let Some(i) = refs.include {
        material_files(vfs, &i, out, depth + 1);
    }
    for m in import::vmt_materials(&text) {
        material_files(vfs, &m, out, depth + 1);
    }
}

fn model_files(vfs: &Vfs, m: &str, out: &mut BTreeSet<String>) {
    if !own(vfs, m) {
        return;
    }
    out.insert(m.to_string());
    let base = m.trim_end_matches(".mdl");
    for p in import::MODEL_PARTS {
        let r = format!("{base}.{p}");
        if own(vfs, &r) {
            out.insert(r);
        }
    }
    if let Some(h) = vfs.read(m).and_then(|b| import::mdl_head(&b).ok()) {
        for cands in h.textures {
            if let Some(c) = cands.iter().find(|c| vfs.exists(&format!("materials/{c}.vmt"))) {
                material_files(vfs, c, out, 0);
            }
        }
    }
}

/// What the map uses, against what is on disk; the project files a build would pack.
pub fn usage(vfs: &Vfs, r: &Refs, entries: &[Entry]) -> Usage {
    let mut u = Usage::default();
    let mut pack: BTreeSet<String> = BTreeSet::new();
    let skip = |m: &str| m.starts_with("tools/") || m.is_empty();
    for (m, ids) in &r.materials {
        if skip(m) {
            continue;
        }
        if vfs.exists(&format!("materials/{m}.vmt")) {
            material_files(vfs, m, &mut pack, 0);
        } else {
            u.missing.push(Missing { kind: Kind::Material, name: m.clone(), ids: ids.clone() });
        }
    }
    for (m, ids) in &r.models {
        if vfs.exists(m) {
            model_files(vfs, m, &mut pack);
            if let Some(part) = model_gap(vfs, m) {
                u.broken.push(Broken { name: m.clone(), part, from: from_words(vfs, m), ids: ids.clone() });
            }
        } else {
            u.missing.push(Missing { kind: Kind::Model, name: m.clone(), ids: ids.clone() });
        }
    }
    for (s, ids) in &r.sounds {
        let rel = format!("sound/{s}");
        if vfs.exists(&rel) {
            if own(vfs, &rel) {
                pack.insert(rel);
            }
        } else {
            u.missing.push(Missing { kind: Kind::Sound, name: s.clone(), ids: ids.clone() });
        }
    }
    for e in entries {
        let ids = match e.kind {
            Kind::Model => r.models.get(&e.name),
            Kind::Material => r.materials.get(&e.name),
            Kind::Sound => r.sounds.get(&e.name),
            Kind::Texture => None,
        };
        // a texture or model part counts as used when something packed needs it
        let packed = e.files.iter().any(|f| pack.contains(f));
        if let Some(ids) = ids.filter(|_| packed) {
            u.used.insert(e.rel.clone(), ids.clone());
        } else if packed {
            u.used.insert(e.rel.clone(), Vec::new());
        }
    }
    // which library packs the map takes its things from, and things whose file sits in a switched-off pack
    let mut by_pack: BTreeMap<String, (String, BTreeSet<u64>)> = BTreeMap::new();
    // a model's material or an included material may come from another pack: that pack is needed by the same things
    let mut deps = |key: &str, files: BTreeSet<String>, ids: &[u64], u: &mut Usage| {
        for f in std::iter::once(key.to_string()).chain(files) {
            if let Some((id, name)) = vfs.library_pack(&f) {
                by_pack.entry(id.clone()).or_insert_with(|| (name, BTreeSet::new())).1.extend(ids.iter().copied());
                u.pack_refs.entry(id.clone()).or_default().insert(key.to_string());
                u.pack_files.entry(id).or_default().insert(f);
            }
        }
    };
    for (m, ids) in &r.models {
        let mut files = BTreeSet::new();
        model_files(vfs, m, &mut files);
        deps(m, files, ids, &mut u);
    }
    for (m, ids) in r.materials.iter().filter(|(m, _)| !skip(m)) {
        let mut files = BTreeSet::new();
        material_files(vfs, m, &mut files, 0);
        deps(&format!("materials/{m}.vmt"), files, ids, &mut u);
    }
    for (s, ids) in &r.sounds {
        deps(&format!("sound/{s}"), BTreeSet::new(), ids, &mut u);
    }
    u.packs = by_pack.into_iter().map(|(id, (name, ids))| (id, name, ids.into_iter().collect())).collect();
    u.things = r.materials.iter().map(|(m, ids)| (m.clone(), ids.len().max(1))).collect();
    let mut off: BTreeMap<String, (String, BTreeSet<u64>)> = BTreeMap::new();
    for m in &u.missing {
        let rel = match m.kind {
            Kind::Model => m.name.clone(),
            Kind::Material => format!("materials/{}.vmt", m.name),
            Kind::Sound => format!("sound/{}", m.name),
            Kind::Texture => continue,
        };
        if let Some(p) = library::off_pack_with(&rel) {
            u.pack_refs.entry(p.id.clone()).or_default().insert(rel);
            off.entry(p.id).or_insert_with(|| (p.m.name, BTreeSet::new())).1.extend(m.ids.iter().copied());
        }
    }
    u.off = off.into_iter().map(|(id, (name, ids))| (id, name, ids.into_iter().collect())).collect();
    for rel in pack {
        if let Some(p) = vfs.own_file(&rel) {
            u.pack_bytes += std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0);
            u.pack.push((rel, p));
        }
    }
    u
}

/// The project files the open map uses, for a build to pack.
pub fn pack_files(world: &World) -> Vec<(String, PathBuf)> {
    let (Some(lib), Some(ed)) = (world.get_resource::<crate::assets::Lib>(), world.get_resource::<Editor>()) else { return Vec::new() };
    let entries = shared().entries.clone();
    usage(&lib.vfs, &refs(&ed.doc), &entries).pack
}

/// The map's workshop models with their files when the author chose «Не вкладывать»: the build leaves them out.
pub fn workshop_held(world: &World) -> BTreeSet<String> {
    let (Some(lib), Some(ed)) = (world.get_resource::<crate::assets::Lib>(), world.get_resource::<Editor>()) else { return BTreeSet::new() };
    if workshop::packed(&ed.doc) {
        return BTreeSet::new();
    }
    workshop::report(&lib.vfs, &refs(&ed.doc), false).files.into_iter().collect()
}

/// What the map takes from workshop packages, as last counted for the build dialog and «Проблемы».
pub fn workshop_report() -> workshop::Report {
    shared().usage.workshop.clone()
}

/// Keeps the counts fresh while a window that shows them is open.
pub fn watch() {
    shared().watched = Some(Instant::now());
}

/// What «Удалить совсем» of an own texture does, said in its confirmation wherever it is asked.
pub const DELETE_MINE_WARNING: &str = "Файлы текстуры удалятся с этого компьютера. На этой и на других картах всё, где она лежит, станет фиолетово-чёрной шахматкой. Вернуть её будет нельзя.";

/// How many things of the open map carry `material`, as last counted; asking keeps the count fresh.
pub fn things_with(material: &str) -> Option<usize> {
    watch();
    let s = shared();
    s.usage.key.map(|_| s.usage.things.get(&normalize(material)).copied().unwrap_or(0))
}

fn path_key(p: &Path) -> String {
    let p = std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    let s = p.to_string_lossy().replace('\\', "/");
    #[cfg(windows)]
    let s = s.trim_start_matches("//?/").to_ascii_lowercase();
    s.trim_end_matches('/').to_string()
}

pub(crate) fn same_path(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    path_key(a) == path_key(b)
}

/// Lightweight snapshot of the active project's own `Kind::Material` entries for the material picker.
#[derive(Clone, Debug, Default)]
pub struct ProjectMaterials {
    pub root: Option<PathBuf>,
    pub rev: u64,
    /// Normalized material name -> (project rel path, advisory usage count).
    pub by_name: HashMap<String, (String, usize)>,
}

/// Snapshots eligible local project `Kind::Material` entries once per frame without cloning full usage maps.
pub fn project_materials_snapshot(vfs: &Vfs, expected_root: Option<&Path>) -> ProjectMaterials {
    let Some(vfs_root) = vfs.project_root() else {
        return ProjectMaterials::default();
    };
    if let Some(exp) = expected_root {
        if !same_path(&vfs_root, exp) {
            return ProjectMaterials::default();
        }
    }
    let s = shared();
    let Some(shared_root) = s.root.as_ref() else {
        return ProjectMaterials::default();
    };
    if !same_path(&vfs_root, shared_root) {
        return ProjectMaterials::default();
    }
    let mut by_name = HashMap::new();
    for e in &s.entries {
        if e.kind == Kind::Material && vfs.is_project(&e.rel) {
            let used = match s.usage.used.get(&e.rel) {
                Some(ids) => ids.len().max(1),
                None => 0,
            };
            by_name.insert(e.name.clone(), (e.rel.clone(), used));
        }
    }
    ProjectMaterials { root: Some(vfs_root), rev: s.rev, by_name }
}

/// «свои ресурсы: N файлов, M МБ» for the build dialog; nothing when the map uses none.
pub fn pack_line() -> Option<String> {
    pack_line_of(&shared())
}

pub fn mb(b: u64) -> String {
    let m = b as f64 / 1_048_576.0;
    if m < 0.1 { format!("{:.0} КБ", (b as f64 / 1024.0).max(1.0)) } else { format!("{m:.1} МБ").replace('.', ",") }
}

// ------------------------------------------------------------------------------------------ import

fn send_done(d: Done) {
    if let Some(tx) = DONE_TX.lock().unwrap().as_ref() {
        let _ = tx.send(d);
    }
}

/// Takes the dropped or picked files: Source files are copied now, pictures wait for their cards.
pub fn import(world: &mut World, paths: Vec<PathBuf>) -> Result<Value, String> {
    let Some(vfs) = world.get_resource::<crate::assets::Lib>().map(|l| l.vfs.clone()) else { return Err("Сначала откройте карту".into()) };
    let (root, own) = {
        let s = shared();
        (s.root.clone(), s.own.clone())
    };
    let plan = import::plan(&paths, &vfs, &own);
    // pictures go to «Мои текстуры»; only Source files are copied into the project's folder
    let root = match root {
        Some(r) => r,
        None if plan.copies.is_empty() => PathBuf::new(),
        None => return Err("У карты нет проекта — файлы некуда положить".into()),
    };
    // one picture dropped while a ground card waits for its second one is that second one
    if let ([img], true, true) = (plan.images.as_slice(), plan.copies.is_empty(), plan.refused.is_empty()) {
        let mut s = shared();
        if let Some(c) = s.cards.front_mut().filter(|c| c.usage == Use::Ground && c.second.is_none()) {
            c.second = Some(Second::Image(img.clone()));
            c.error = None;
            return Ok(json!({"second": img.display().to_string(), "card": c.id}));
        }
    }
    let added = if plan.copies.is_empty() {
        Vec::new()
    } else {
        std::fs::create_dir_all(&root).map_err(|e| format!("{}: {e}", root.display()))?;
        import::copy_all(&root, &plan)?
    };
    for (n, why) in &plan.refused {
        crate::wlog!("ресурсы: {n} не взят: {why}");
    }
    // six pictures named by the sides of a sky are one sky: one card for them all
    let sides: Vec<Option<usize>> = plan.images.iter().map(|p| p.file_stem().and_then(|s| import::side_of(&s.to_string_lossy()))).collect();
    let sky = plan.images.len() == 6 && (0..6).all(|k| sides.iter().filter(|s| **s == Some(k)).count() == 1);
    let mut cards: Vec<u64> = Vec::new();
    if sky {
        let mut ordered = vec![PathBuf::new(); 6];
        for (p, s) in plan.images.iter().zip(&sides) {
            ordered[s.unwrap()] = p.clone();
        }
        let id = new_card_with(ordered[1].clone(), None, None);
        if let Some(c) = shared().cards.iter_mut().find(|c| c.id == id) {
            c.usage = Use::Sky;
            c.sides = ordered;
            // «nebo ft» is named after the sky, not its side
            let t = c.title.clone();
            c.title = t.rsplit_once(' ').map(|(a, _)| a.trim().to_string()).filter(|a| !a.is_empty()).unwrap_or(t);
        }
        cards.push(id);
    } else {
        let tagged: Vec<(PathBuf, bool)> = plan
            .images
            .iter()
            .map(|img| (img.clone(), paths.iter().any(|root| root.is_dir() && img.starts_with(root))))
            .collect();
        let grouped = texset::collect_cards(&tagged);
        let any_set = grouped.iter().any(|(_, set, _)| set.is_some());
        let mut card_images: Vec<PathBuf> = Vec::with_capacity(grouped.len());
        for (img, set, base_title) in grouped {
            card_images.push(img.clone());
            cards.push(new_card_with(img, set, base_title));
        }
        // several pictures at once may be the frames of one animation: the first card offers it, in name order
        if !any_set && (2..=vtf::MAX_FRAMES).contains(&card_images.len()) {
            let mut all = card_images;
            all.sort_by_key(|p| p.file_name().map(|n| n.to_string_lossy().to_lowercase()));
            let mut s = shared();
            let ids: Vec<(PathBuf, u64)> = s.cards.iter().filter(|c| cards.contains(&c.id)).map(|c| (c.image.clone(), c.id)).collect();
            let group: Vec<u64> = all[1..].iter().filter_map(|p| ids.iter().find(|x| &x.0 == p).map(|x| x.1)).collect();
            if let Some(c) = s.cards.iter_mut().find(|c| c.image == all[0] && cards.contains(&c.id)) {
                c.anim.frames = all[1..].to_vec();
                c.anim.group = group;
                // several pictures are several textures until asked otherwise, a GIF among them too
                c.anim.on = false;
            }
        }
    }
    if !added.is_empty() {
        crate::wlog!("ресурсы: добавлено {} файлов в {}", added.len(), root.display());
        rescan(world);
    }
    let out = Outcome { added: added.clone(), refused: plan.refused.clone(), notes: plan.notes.clone() };
    shared().last = Some(out.clone());
    if !plan.refused.is_empty() || !added.is_empty() {
        let mut a = world.resource_mut::<Actions>();
        a.last_ui = Some(match (added.len(), plan.refused.len()) {
            (n, 0) => format!("Добавлено в ресурсы: {}", crate::names::count(n, "файл", "файла", "файлов")),
            (0, k) => format!("Не добавлено: {} — причина в «Ресурсах»", crate::names::count(k, "файл", "файла", "файлов")),
            (n, k) => format!("Добавлено {n}, не взято {k} — причина в «Ресурсах»"),
        });
    }
    Ok(json!({"added": added, "refused": plan.refused, "notes": plan.notes, "cards": cards}))
}

/// What a card learns from reading its picture whole.
fn card_info(id: u64, image: &Path) -> Done {
    match import::load_frames(image) {
        Ok(f) => {
            let alpha = f.frames.iter().any(|x| x.pixels().any(|p| p.0[3] < 250));
            Done::CardInfo { id, size: Some(f.size), alpha, frames: f.frames.len() as u32, fps: f.fps }
        }
        Err(_) => Done::CardInfo { id, size: None, alpha: false, frames: 1, fps: None },
    }
}

fn new_card(image: PathBuf) -> u64 {
    let found = texset::discover(&image);
    let title = (found.has_extra() && !found.base.is_empty()).then(|| found.base.replace('_', " "));
    new_card_with(image, found.to_maps(), title)
}

fn new_card_with(image: PathBuf, set: Option<import::TexMaps>, base_title: Option<String>) -> u64 {
    let stem = image.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let title = base_title.filter(|t| !t.trim().is_empty()).unwrap_or_else(|| stem.replace(['_', '-'], " ").trim().to_string());
    let mut s = shared();
    s.next_card += 1;
    let id = s.next_card;
    // the size from the file's header at once; transparency needs every pixel, so a big photo is decoded on a
    // worker and the card learns it a moment later. A picture that does not open says so on «Создать».
    let size = image::ImageReader::open(&image).ok().and_then(|r| r.with_guessed_format().ok()).and_then(|r| r.into_dimensions().ok());
    let lower = title.to_lowercase();
    let has_set = set.as_ref().is_some_and(|m| !m.is_empty());
    let usage = if s.sticker_next {
        Use::Sticker
    } else if is_panorama(size) || ["небо", "sky", "панорам", "panorama"].iter().any(|w| lower.contains(w)) {
        Use::Sky
    } else if !has_set && import::guess_surface(&title, Use::Wall) == "grass" {
        Use::Ground
    } else {
        Use::Wall
    };
    let surface = import::guess_surface(&title, usage).to_string();
    let set_size_note = set_needs_resize(size, &image, set.as_ref());
    s.cards.push_back(Card { id, image: image.clone(), title, usage, second: None, surface, fit: false, clear: Clear::None, glow: false, relief: false, depth: vtf::RELIEF_DEFAULT, shiny: false, grain: false, motion: import::Motion::Still, size, alpha: false, error: None, editing: None, copy_of: None, tone: recolor::Tone::default(), note: None, anim: CardAnim { fps: ANIM_FPS, on: import::ext_of(&image) == "gif", ..Default::default() }, sides: Vec::new(), set, set_size_note, set_locked: false });
    crate::bg::spawn(move || {
        send_done(card_info(id, &image));
    });
    id
}

/// The own texture `material` is, when it can be made again: a material of «Мои текстуры».
pub fn editable(material: &str) -> Option<library::Pack> {
    let m = normalize(material);
    let m = m.trim_start_matches("materials/");
    // the name comes from a map or the control port: it must stay inside the pack
    if m.is_empty() || m.contains(':') || m.starts_with('/') || m.split('/').any(|c| c.is_empty() || c == "." || c == "..") {
        return None;
    }
    library::get(library::MINE).filter(|p| {
        p.dir.join(format!("materials/{m}.vmt")).is_file()
            && import::remake_source(&p.dir, &m).is_some()
            && !import::has_handwritten_companion(&p.dir, &m)
    })
}

/// [`editable`] for a button drawn every frame: the disk is looked at once per material and library state.
pub fn can_edit(material: &str) -> bool {
    static LAST: Mutex<Option<(String, u64, bool)>> = Mutex::new(None);
    let rev = library::rev();
    let mut last = LAST.lock().unwrap();
    if let Some((m, r, yes)) = last.as_ref() {
        if m == material && *r == rev {
            return *yes;
        }
    }
    let yes = editable(material).is_some();
    *last = Some((material.to_string(), rev, yes));
    yes
}

/// The card makes an ordinary texture: a wall, or ground with nothing to blend with. Only these take surface maps.
pub fn takes_set(usage: Use, second: &Option<Second>) -> bool {
    usage == Use::Wall || (usage == Use::Ground && second.is_none())
}

/// What a made texture may turn into under its own name. A sticker and a sky live in folders of their own and
/// are made another way: changing to or from them is a new texture.
pub fn use_switchable(from: Use, to: Use) -> bool {
    from == to || (matches!(from, Use::Wall | Use::Ground) && matches!(to, Use::Wall | Use::Ground))
}

/// (authored in «Мои текстуры», hidden from the catalogue) for a material, cheap enough for every frame.
pub fn mine_state(material: &str) -> (bool, bool) {
    let Some(key) = library::mine_material_key(material) else { return (false, false) };
    let c = library::mine_catalog();
    (c.on && c.authored.contains(&key), c.archived.contains(&key))
}

/// Whether the surface maps of an own texture can be changed again, and the kept pictures they were made from.
fn reopened_set(dir: &Path, m: &str, look: &import::Look) -> (bool, Option<import::TexMaps>) {
    let locked = matches!(look.usage, Use::Wall | Use::Ground) && import::set_sources_missing(dir, m);
    (locked, if look.has_set && !locked { import::kept_set(dir, m) } else { None })
}

/// Opens the card of an own texture again, set as it was made.
fn edit_own(material: &str) -> Result<Value, String> {
    let m = normalize(material).trim_start_matches("materials/").to_string();
    if library::get(library::MINE).is_some_and(|p| import::has_handwritten_companion(&p.dir, &m)) {
        return Err("У этой текстуры есть дополнительный файл, написанный вручную — её нельзя менять из карточки".into());
    }
    let pack = editable(&m).ok_or("Это не своя текстура: изменить можно только сделанную из картинки")?;
    if m.starts_with("skybox/") {
        return Err("Небо меняется целиком: перетащите картинку в окно ещё раз и выберите «Небо»".into());
    }
    if MAKING.lock().unwrap().contains(&m) {
        return Err("Эта текстура ещё делается".into());
    }
    let note = pack.m.textures.get(&m).cloned().unwrap_or_default();
    let look = match note.look.clone() {
        Some(l) => l,
        None => {
            let vmt = std::fs::read_to_string(pack.dir.join(format!("materials/{m}.vmt"))).map_err(|e| e.to_string())?;
            import::look_of_material(&pack.dir, &vmt, &m)
        }
    };
    let (set_locked, set) = reopened_set(&pack.dir, &m, &look);
    let image = import::remake_source(&pack.dir, &m).ok_or("картинки этой текстуры нет")?;
    let second = match look.usage {
        Use::Ground => look.second_texture.clone().map(Second::Texture).or_else(|| import::remake_source(&pack.dir, &format!("{m}_b")).map(Second::Image)),
        _ => None,
    };
    // a copy whose game picture did not come with the pack starts from its own, already turned colour
    let from_own = look.copy_of.is_some() && import::kept_source(&pack.dir, &m).is_none();
    let kept = import::kept_frames(&pack.dir, &m);
    let lost = look.more.map(|n| (kept.len() as u32, n)).filter(|(k, n)| k < n);
    let title = Some(note.title.clone()).filter(|t| !t.trim().is_empty()).unwrap_or_else(|| m.rsplit('/').next().unwrap_or(&m).to_string());
    let size = image::ImageReader::open(&image).ok().and_then(|r| r.with_guessed_format().ok()).and_then(|r| r.into_dimensions().ok());
    let id = {
        let mut s = shared();
        // one card per texture: asking again brings the open one forward
        s.cards.retain(|c| c.editing.as_deref() != Some(m.as_str()));
        s.next_card += 1;
        let id = s.next_card;
        s.cards.push_front(Card {
            id,
            image: image.clone(),
            title,
            usage: look.usage,
            second,
            surface: look.surface.clone(),
            fit: note.fit,
            clear: look.clear,
            glow: look.glow,
            relief: look.relief.is_some(),
            depth: look.relief.unwrap_or(vtf::RELIEF_DEFAULT).clamp(*vtf::RELIEF_RANGE.start(), *vtf::RELIEF_RANGE.end()),
            shiny: look.shiny,
            grain: look.grain,
            motion: look.motion,
            size,
            alpha: false,
            error: None,
            editing: Some(m.clone()),
            copy_of: look.copy_of.clone(),
            tone: if from_own { recolor::Tone::default() } else { look.tone.unwrap_or_default() },
            sides: Vec::new(),
            set_size_note: set_needs_resize(size, &image, set.as_ref()),
            set_locked,
            set,
            anim: CardAnim { frames: kept.clone(), group: Vec::new(), in_file: 1, on: look.fps.is_some(), fps: look.fps.unwrap_or(ANIM_FPS) },
            note: if from_own {
                Some("Картинки из игры у этой копии нет (набор пришёл от другого компьютера): цвет меняется от нынешнего".to_string())
            } else {
                lost.map(|(k, n)| format!("Из {n} кадров анимации после первого в наборе осталось {k}: «Сохранить» сделает её из оставшихся"))
            },
        });
        id
    };
    crate::bg::spawn(move || {
        send_done(card_info(id, &image));
    });
    Ok(json!({"card": id, "material": m}))
}

/// What a card was set to, kept with the texture.
fn look_of_card(card: &Card) -> import::Look {
    import::Look {
        usage: card.usage,
        surface: card.surface.clone(),
        clear: card.clear,
        glow: card.glow && card.usage != Use::Ground,
        // a blended ground has no relief or shine of its own
        relief: (card.relief && (card.usage != Use::Ground || card.second.is_none())).then_some(card.depth),
        shiny: card.shiny && (card.usage != Use::Ground || card.second.is_none()),
        grain: card.grain,
        motion: if card.usage == Use::Ground { import::Motion::Still } else { card.motion },
        fps: card.anim.job().filter(|_| matches!(card.usage, Use::Wall | Use::Sticker)).map(|a| a.fps),
        more: card.anim.job().filter(|_| matches!(card.usage, Use::Wall | Use::Sticker)).map(|a| a.frames.len() as u32),
        second_texture: match &card.second {
            Some(Second::Texture(t)) if card.usage == Use::Ground => Some(t.clone()),
            _ => None,
        },
        copy_of: card.copy_of.clone(),
        tone: card.copy_of.as_ref().map(|_| card.tone),
        has_set: takes_set(card.usage, &card.second) && (card.set_locked || card.set.as_ref().is_some_and(|s| !s.is_empty())),
    }
}

/// «Сделать свою копию»: a card for a game material, its picture taken out of the game files.
fn copy_stock(world: &mut World, material: &str) -> Result<Value, String> {
    let Some(vfs) = world.get_resource::<crate::assets::Lib>().map(|l| l.vfs.clone()) else { return Err("Сначала откройте карту".into()) };
    let m = normalize(material).trim_start_matches("materials/").trim_end_matches(".vmt").to_string();
    if m.is_empty() || m.split('/').any(|c| c.is_empty() || c == "..") {
        return Err("нет такой текстуры".into());
    }
    if editable(&m).is_some() {
        return Err("Это уже своя текстура — её можно изменить".into());
    }
    let (_, params) = crate::material::expanded(&vfs, &m).ok_or("Такой текстуры нет ни в игре, ни в карте")?;
    let get = |k: &str| params.iter().rev().find(|n| n.key.eq_ignore_ascii_case(k)).and_then(|n| n.str()).map(|s| s.trim().to_string());
    let base = get("$basetexture").filter(|b| !b.is_empty()).ok_or("У этой текстуры нет картинки, которую можно перекрасить")?;
    let vtf_rel = crate::material::vtf_path(&base);
    let bytes = vfs.read(&vtf_rel).ok_or("картинки этой текстуры нет в файлах игры")?;
    // a folder per card: «a/b_c» and «a_b/c» never share a file, and the card shows the plain name
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let all = std::env::temp_dir().join(format!("rh_copies_{}", std::process::id()));
    // pictures of copy cards closed or made since: nothing reads them any more (while a texture is being made its
    // card is off the list, so nothing goes then)
    {
        let s = shared();
        let busy = !MAKING.lock().unwrap().is_empty();
        for e in std::fs::read_dir(&all).into_iter().flatten().flatten() {
            if !busy && !s.cards.iter().any(|c| c.image.starts_with(e.path())) {
                let _ = std::fs::remove_dir_all(e.path());
            }
        }
    }
    let dir = all.join(nanos.to_string());
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    let image = dir.join(format!("{}.vtf", m.rsplit('/').next().unwrap_or(&m)));
    std::fs::write(&image, &bytes).map_err(|e| format!("{}: {e}", image.display()))?;
    // a game not every Garry's Mod player owns: the map carries the copy, but the picture is that game's
    let note = match vfs.source_of(&vtf_rel) {
        Some(crate::vfs::Origin::Own { from, .. }) => Some(format!("Картинка взята из «{from}»: у игроков без этого её нет, копия упакуется в карту. Она принадлежит авторам «{from}» — для своей карты на сервере это обычно не мешает.")),
        _ => None,
    };
    let short = m.rsplit('/').next().unwrap_or(&m).to_string();
    let size = crate::texture::vtf_size(&bytes);
    let id = {
        let mut s = shared();
        s.cards.retain(|c| c.copy_of.as_deref() != Some(m.as_str()) || c.editing.is_some());
        s.next_card += 1;
        let id = s.next_card;
        s.cards.push_front(Card {
            id,
            image: image.clone(),
            title: format!("{short} своя"),
            usage: Use::Wall,
            second: None,
            surface: get("$surfaceprop").unwrap_or_else(|| "rock".into()).to_ascii_lowercase(),
            fit: false,
            clear: Clear::None,
            glow: false,
            relief: false,
            depth: vtf::RELIEF_DEFAULT,
            shiny: false,
            grain: false,
            motion: import::Motion::Still,
            size,
            alpha: false,
            error: None,
            editing: None,
            copy_of: Some(m.clone()),
            tone: recolor::Tone::default(),
            note,
            anim: CardAnim::default(),
            sides: Vec::new(),
            set: None,
            set_size_note: false,
            set_locked: false,
        });
        id
    };
    Ok(json!({"card": id, "copy_of": m}))
}

/// «Удалить совсем» of an own texture: its files leave «Мои текстуры», the map keeps naming it and shows the
/// missing look. Nothing goes into the undo history: the map is not changed and the files do not come back.
fn delete_mine(world: &mut World, material: &str) -> Result<Value, String> {
    let vfs = world.get_resource::<crate::assets::Lib>().map(|l| l.vfs.clone()).ok_or("Сначала откройте карту")?;
    let m = library::mine_material_key(material).ok_or("некорректное имя материала")?;
    // the server keeps every file it was sent: teammates would go on seeing it and the map would get it back
    if crate::collab::client::shared() {
        return Err("Во время совместной работы текстуру не удалить: она уже у товарищей. Удалите её, когда карта будет только у вас".into());
    }
    if m.starts_with("skybox/") {
        return Err("Небо так не удаляется: оно сделано из шести картинок и стоит у всей карты".into());
    }
    let rel = format!("materials/{m}.vmt");
    if vfs.library_pack(&rel).as_ref().map(|(id, _)| id.as_str()) != Some(library::MINE) {
        return Err("удалить совсем можно только текстуру из «Моих текстур»".into());
    }
    if MAKING.lock().unwrap().contains(&m) {
        return Err("Эта текстура ещё делается".into());
    }
    let title = library::note_of(&m).map(|n| n.title).filter(|t| !t.trim().is_empty()).unwrap_or_else(|| m.rsplit('/').next().unwrap_or(&m).to_string());
    let removed = library::delete_mine(&m)?;
    shared().cards.retain(|c| c.editing.as_deref() != Some(m.as_str()));
    remount(world);
    let vtfs: Vec<String> = removed.iter().filter(|f| f.ends_with(".vtf")).cloned().collect();
    if let Some(mut lib) = world.get_resource_mut::<crate::assets::Lib>() {
        lib.invalidate_tex_files(&vtfs);
    }
    let still_in_vfs = vfs.exists(&rel);
    if still_in_vfs {
        redraw_material(world, &m);
    } else {
        draw_missing(world, &m);
    }
    crate::faces::on_material_removed(world, &m, still_in_vfs);
    refresh_usage(world, true);
    if let Some(mut a) = world.get_resource_mut::<Actions>() {
        a.last_ui = Some(format!("Текстура «{}» удалена. Там, где она лежала, теперь фиолетово-чёрная шахматка", title));
    }
    Ok(json!({"material": m, "removed": removed}))
}

/// The cached look of a material whose files are gone, made again in place: blocks, stickers and model parts that
/// hold it show the missing checker at once, as after the map is opened again.
fn draw_missing(world: &mut World, m: &str) {
    if !world.get_resource::<crate::assets::Lib>().is_some_and(|l| l.has_material(m)) {
        return;
    }
    crate::brushes::forget_material(world, m);
    world.resource_scope(|world, mut lib: Mut<crate::assets::Lib>| {
        world.resource_scope(|world, mut images: Mut<Assets<Image>>| {
            world.resource_scope(|world, mut meshes: Mut<Assets<Mesh>>| {
                let mut mats = world.resource_mut::<Assets<crate::render::WfMaterial>>();
                lib.reload_one(m, &mut images, &mut meshes, &mut mats);
            });
        });
    });
}

/// The view draws a texture made again: its pictures are read anew, the faces that show it take the new look.
fn redraw_material(world: &mut World, m: &str) {
    let had = {
        let Some(mut lib) = world.get_resource_mut::<crate::assets::Lib>() else { return };
        let own: Vec<String> = ["", "_normal", "_normalh", "_mrao", "_b"].iter().map(|p| format!("materials/{m}{p}.vtf")).collect();
        lib.invalidate_tex_files(&own);
        lib.has_material(m)
    };
    if !had {
        return;
    }
    if world.get_resource::<crate::brushes::Brushes>().is_some() {
        // Reload updates the cached handle (and its model copy) in place, so blocks, stickers and model parts update together.
        crate::brushes::material_arrived(world, m);
    } else {
        world.resource_scope(|world, mut lib: Mut<crate::assets::Lib>| {
            world.resource_scope(|world, mut images: Mut<Assets<Image>>| {
                world.resource_scope(|world, mut meshes: Mut<Assets<Mesh>>| {
                    let mut mats = world.resource_mut::<Assets<crate::render::WfMaterial>>();
                    lib.reload_one(m, &mut images, &mut meshes, &mut mats);
                });
            });
        });
    }
}

/// Materials whose files a worker is writing now.
static MAKING: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());

/// The sky last asked for and the map's sky at that moment. A sky that finishes later than a newer one, or after the
/// sky was changed by hand, is made but not put on the map.
static SKY_ASKED: Mutex<Option<(String, Option<String>)>> = Mutex::new(None);

fn map_sky(world: &World) -> Option<String> {
    world.get_resource::<Editor>().and_then(|ed| ed.doc.world_key("skyname").map(|s| s.to_string()))
}

/// A material name not taken yet in the project, the library, the game, the pack folder itself (it may be switched
/// off) or by a card still being made.
fn free_material(vfs: &Vfs, dir: &Path, own: &str, title: &str) -> String {
    let base = format!("{own}/{}", import::slug(title));
    let mut m = base.clone();
    let mut k = 2;
    let making = MAKING.lock().unwrap();
    // a material also writes its relief map and the ground's second picture beside it: «kamen» must not
    // overwrite a texture named «kamen_normal», nor «kamen_b» the second picture of «kamen»
    const PARTS: [&str; 6] = ["", "_normal", "_normalh", "_mrao", "_pbr", "_b"];
    let used = |m: &str| {
        let (vmt, vtf) = (format!("materials/{m}.vmt"), format!("materials/{m}.vtf"));
        vfs.exists(&vmt)
            || vfs.exists(&vtf)
            || dir.join(&vmt).exists()
            || dir.join(&vtf).exists()
            || import::has_kept_sources(dir, m)
    };
    let taken = |m: &str| {
        PARTS.iter().any(|p| used(&format!("{m}{p}")))
            // and the other way: «kamen_normal» is where «kamen» puts its relief once it gets one
            || PARTS[1..].iter().any(|p| m.strip_suffix(p).is_some_and(|b| used(b)))
            || making.iter().any(|x| PARTS.iter().any(|p| *x == format!("{m}{p}") || m == format!("{x}{p}")))
    };
    while taken(&m) {
        m = format!("{base}_{k}");
        k += 1;
    }
    m
}

/// A sky name not taken yet: the engine reads `skybox/<name>ft` and the other five, flat in that folder.
fn free_sky(vfs: &Vfs, dir: &Path, own: &str, title: &str) -> String {
    let base = format!("skybox/{}_{}", own.replace('/', "_"), import::slug(title));
    let making = MAKING.lock().unwrap();
    let taken = |m: &str| {
        making.contains(m)
            || import::has_kept_sources(dir, m)
            || import::SKY_SIDES.iter().any(|s| {
                ["vmt", "vtf"].iter().any(|e| {
                    let f = format!("materials/{m}{s}.{e}");
                    vfs.exists(&f) || dir.join(&f).exists()
                })
            })
    };
    let mut m = base.clone();
    let mut k = 2;
    while taken(&m) {
        m = format!("{base}_{k}");
        k += 1;
    }
    m
}

/// Writes an own water into «Мои текстуры»: a new one, or `editing` again in place. `picture` is a new ripple
/// picture; without one an own water keeps the ripples it has. Returns the surface material.
pub fn make_water(world: &mut World, look: &ownwater::WaterLook, picture: Option<&Path>, editing: Option<&str>) -> Result<String, String> {
    let Some(vfs) = world.get_resource::<crate::assets::Lib>().map(|l| l.vfs.clone()) else { return Err("Сначала откройте карту".into()) };
    let (shader, top) = crate::material::as_written(&vfs, &look.from).ok_or_else(|| format!("нет воды {} в файлах игры", look.from))?;
    if !shader.eq_ignore_ascii_case("water") {
        return Err(format!("{} — не вода игры", look.from));
    }
    let bottom_name = top.iter().rev().find(|n| n.key.eq_ignore_ascii_case("$bottommaterial")).and_then(|n| n.str()).map(|s| s.trim().to_string()).ok_or("у этой воды игры нет вида снизу")?;
    let (bshader, bottom) = crate::material::as_written(&vfs, &bottom_name).ok_or_else(|| format!("нет {bottom_name} в файлах игры"))?;
    // what vbsp and the shader need of the two: without them the water is no water, or shows its top from below
    let flag = |p: &[crate::kv::Node], k: &str| p.iter().rev().find(|n| n.key.eq_ignore_ascii_case(k)).and_then(|n| n.str()).map(|v| v.trim().to_string());
    if flag(&top, "%compilewater").as_deref() != Some("1") || flag(&top, "$abovewater").as_deref() != Some("1") || flag(&bottom, "$abovewater").as_deref() != Some("0") || !bshader.eq_ignore_ascii_case("water") {
        return Err(format!("из воды {} своя не делается: выберите другой вид воды игры", look.from));
    }
    let (pack, folder) = library::ensure_mine()?;
    if !pack.m.on {
        return Err("набор «Мои текстуры» выключен — включите его в «Ресурсы»".into());
    }
    // working together, a water already sent is made anew under a free name: the server keeps a path for good
    let (editing, was) = if crate::collab::client::shared() { (None, editing) } else { (editing, None) };
    // the old ripples as mounted: a water that came from the server has them in that pack, not in «Мои текстуры»
    let old_normal = was.and_then(|w| vfs.read(&format!("materials/{}.vtf", ownwater::Names::of(w).normal)));
    // the name is chosen under the pack's hold: two windows never take the same new water
    let held = library::lock(&pack.dir)?;
    let top_name = match editing.filter(|m| pack.dir.join(format!("materials/{m}.vmt")).is_file()) {
        Some(m) => m.to_string(),
        None => {
            let used = |m: &str| ["", "_beneath", "_normal"].iter().any(|p| ["vmt", "vtf"].iter().any(|e| {
                let f = format!("materials/{m}{p}.{e}");
                vfs.exists(&f) || pack.dir.join(&f).exists()
            }));
            let base = format!("{folder}/water_svoya");
            let mut m = base.clone();
            let mut k = 2;
            while used(&m) {
                m = format!("{base}_{k}");
                k += 1;
            }
            m
        }
    };
    let names = ownwater::Names::of(&top_name);
    let normal_rel = format!("materials/{}.vtf", names.normal);
    if look.picture && picture.is_none() && !pack.dir.join(&normal_rel).is_file() && old_normal.is_none() {
        return Err("выберите картинку ряби".into());
    }
    let normal = match picture.filter(|_| look.picture) {
        Some(p) => Some((vtf::encode_normal(&import::load_picture(p)?, vtf::RELIEF_DEFAULT).bytes, std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))?, import::source_rel(&names.normal, p))),
        None => None,
    };
    let (top_text, bottom_text) = ownwater::make((&shader, &top), (&bshader, &bottom), look, &names);
    {
        let write = |rel: &str, bytes: &[u8]| {
            let p = pack.dir.join(rel);
            if let Some(d) = p.parent() {
                std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
            }
            std::fs::write(&p, bytes).map_err(|e| format!("{}: {e}", p.display()))
        };
        if let Some((nbytes, src, src_rel)) = &normal {
            write(&normal_rel, nbytes)?;
            write(src_rel, src)?;
        } else if let (true, Some(old)) = (look.picture, &old_normal) {
            write(&normal_rel, old)?;
        } else if !look.picture {
            // back to the game's ripples: the own picture is no longer named by the water
            let _ = std::fs::remove_file(pack.dir.join(&normal_rel));
        }
        write(&format!("materials/{}.vmt", names.bottom), bottom_text.as_bytes())?;
        write(&format!("materials/{top_name}.vmt"), top_text.as_bytes())?;
        library::note_held(&pack.dir, &top_name, library::TexNote { title: "Своя вода".into(), ..Default::default() })?;
    }
    drop(held);
    remount(world);
    for m in [&names.top, &names.bottom] {
        redraw_material(world, m);
    }
    Ok(top_name)
}

/// Recomputes whether an edited texture set is locked from the pack on disk right before saving, overriding
/// any stale unlocked state cached when the card was opened (both offline and in a shared room).
fn refresh_save_lock(root: &Path, card: &mut Card, replaces: Option<&str>, job: &mut MaterialJob) {
    if job.usage != Use::Wall || job.copy.is_some() {
        return;
    }
    let Some(origin) = replaces.or(card.editing.as_deref()) else {
        return;
    };
    if import::set_sources_missing(root, origin) || (card.set_locked && import::has_own_set_files(root, origin)) {
        card.set_locked = true;
        card.set = None;
        job.set = None;
        job.preserve_from = Some(origin.to_string());
    }
}

/// Runs the material save under the pack lock after recomputing the set lock from disk.
fn save_material_held(
    root: &Path,
    extra_roots: &[PathBuf],
    card: &mut Card,
    replaces: Option<&str>,
    job: &mut MaterialJob,
) -> Result<Vec<String>, String> {
    refresh_save_lock(root, card, replaces, job);
    if card.editing.is_some() {
        import::remake_held_with(root, extra_roots, job)
    } else {
        import::make_held(root, job)
    }
}

/// What a card makes on disk.
fn job_of_card(card: &Card, material: String) -> MaterialJob {
    MaterialJob {
        image: card.image.clone(),
        material,
        // ground without a second picture is an ordinary texture: «Краска» blends it with what the ground has
        usage: if card.usage == Use::Ground && card.second.is_none() { Use::Wall } else { card.usage },
        second: card.second.clone().filter(|_| card.usage == Use::Ground),
        surface: card.surface.clone(),
        clear: card.clear,
        glow: card.glow && card.usage != Use::Ground,
        relief: card.relief.then_some(card.depth),
        shiny: card.shiny,
        grain: card.grain,
        motion: if card.usage == Use::Ground { import::Motion::Still } else { card.motion },
        sides: card.sides.clone(),
        anim: card.anim.job().filter(|_| matches!(card.usage, Use::Wall | Use::Sticker)),
        copy: None,
        set: card.set.clone().filter(|s| takes_set(card.usage, &card.second) && !s.is_empty()),
        preserve_from: None,
    }
}

/// Makes the material of the first card on a worker thread.
fn create(world: &mut World, id: Option<u64>) -> Result<Value, String> {
    let Some(vfs) = world.get_resource::<crate::assets::Lib>().map(|l| l.vfs.clone()) else { return Err("Сначала откройте карту".into()) };
    let card = {
        let mut s = shared();
        let k = match id {
            Some(id) => s.cards.iter().position(|c| c.id == id).ok_or("такой карточки нет")?,
            None => (!s.cards.is_empty()).then_some(0).ok_or("нет картинок, ждущих карточки")?,
        };
        let c = s.cards[k].clone();
        if c.title.trim().is_empty() {
            s.cards[k].error = Some("Дайте материалу имя".into());
            return Err("Дайте материалу имя".into());
        }
        if c.editing.as_ref().is_some_and(|m| MAKING.lock().unwrap().contains(m)) {
            s.cards[k].error = Some("Эта текстура ещё делается".into());
            return Err("эта текстура ещё делается".into());
        }
        s.cards.remove(k);
        s.busy += 1;
        c
    };
    // pictures become materials of «Мои текстуры»: shared with every map, packed into the maps that use them,
    // handed to a teammate with the pack
    let (pack, folder) = match library::ensure_mine() {
        Ok(x) => x,
        Err(e) => {
            let mut s = shared();
            s.busy -= 1;
            s.cards.push_front(Card { error: Some(e.clone()), ..card });
            return Err(e);
        }
    };
    let own = if card.usage == Use::Sticker { format!("overlays/{folder}") } else { folder };
    // the server keeps a file under one path for good: an own texture changed while working together is made
    // anew under a free name, and the map takes it in place of the old one
    let mut card = card;
    let replaces = if crate::collab::client::shared() { card.editing.take() } else { None };
    let material = match &card.editing {
        Some(m) => m.clone(),
        None if card.usage == Use::Sky => free_sky(&vfs, &pack.dir, &own, &card.title),
        None => free_material(&vfs, &pack.dir, &own, &card.title),
    };
    MAKING.lock().unwrap().insert(material.clone());
    if card.usage == Use::Sky {
        *SKY_ASKED.lock().unwrap() = Some((material.clone(), map_sky(world)));
    }
    // a card made while another map was opened still becomes a texture, but is not painted onto that map
    let epoch = world.get_resource::<Editor>().map(|e| e.doc.epoch);
    let mut job = job_of_card(&card, material.clone());
    if card.copy_of.is_some() && card.editing.is_some() {
        // a copy made before keeps its own material text: the game it came from may be switched off since
        job.copy = Some(import::CopyJob { vmt: None, tone: card.tone });
    } else if let Some(was) = replaces.as_ref().filter(|_| card.copy_of.is_some()) {
        // the same, under its new name: the copy's text with the new picture
        let Some((shader, params)) = crate::material::as_written(&vfs, was) else {
            MAKING.lock().unwrap().remove(&material);
            let mut s = shared();
            s.busy -= 1;
            let e = format!("нет текстуры {was}");
            s.cards.push_front(Card { error: Some(e.clone()), editing: replaces.clone(), ..card });
            return Err(e);
        };
        job.copy = Some(import::CopyJob { vmt: Some(recolor::copy_vmt(&shader, &params, &material)), tone: card.tone });
    } else if let Some(stock) = &card.copy_of {
        // the original as the game reads it now, every line but its picture kept
        let Some((shader, params)) = crate::material::as_written(&vfs, stock) else {
            MAKING.lock().unwrap().remove(&material);
            let mut s = shared();
            s.busy -= 1;
            let e = format!("текстуры {stock} больше нет в игре");
            s.cards.push_front(Card { error: Some(e.clone()), ..card });
            return Err(e);
        };
        job.copy = Some(import::CopyJob { vmt: Some(recolor::copy_vmt(&shader, &params, &material)), tone: card.tone });
    }
    let root = pack.dir.clone();
    let mut extra_roots: Vec<PathBuf> = library::mounted().into_iter().map(|(_, _, d)| d).collect();
    if let Some(proj) = shared().root.clone() {
        extra_roots.push(proj);
    }
    crate::bg::spawn(move || {
        // files and their note in pack.json under one hold: two editors saving the same texture never mix them
        let (result, noted) = match library::lock(&root) {
            Ok(_held) => {
                let result = save_material_held(&root, &extra_roots, &mut card, replaces.as_deref(), &mut job);
                let noted = match &result {
                    Ok(_) => {
                        let note = library::TexNote { title: card.title.clone(), fit: card.fit && card.usage == Use::Wall, look: Some(look_of_card(&card)) };
                        library::note_held(&root, &job.material, note)
                    }
                    Err(_) => Ok(()),
                };
                (result, noted)
            }
            Err(e) => (Err(e), Ok(())),
        };
        send_done(Done::Material { card, result, noted, material: job.material, epoch, replaces });
    });
    Ok(json!({"material": material, "busy": true}))
}

/// Puts the library's state into the content index and the catalogue at once.
fn remount(world: &mut World) {
    rescan(world);
    if let Some(mut cat) = world.get_resource_mut::<crate::catalog::Catalog>() {
        cat.lib_key = None;
    }
    shared().usage.key = None;
}

fn finished(world: &mut World) {
    let got: Vec<Done> = DONE.lock().unwrap().as_ref().map(|r| r.try_iter().collect()).unwrap_or_default();
    for d in got {
        match d {
            Done::Material { card, result, noted, material, epoch, replaces } => {
                shared().busy -= 1;
                MAKING.lock().unwrap().remove(&material);
                match result {
                    Ok(files) => {
                        // a sky is six materials named after it
                        let m = material.clone();
                        crate::wlog!("ресурсы: материал {m} из {}", card.image.display());
                        if let Err(e) = &noted {
                            crate::wlog!("ресурсы: {e}");
                        }
                        remount(world);
                        let files: Vec<String> = files.into_iter().filter(|f| f.starts_with("materials/")).collect();
                        if let Some(old) = &replaces {
                            let same_map = crate::collab::client::active(world) && world.get_resource::<Editor>().map(|e| e.doc.epoch) == epoch;
                            let swapped = if same_map { swap_material(world, old, &m, card.usage == Use::Sky) } else { Ok(0) };
                            let said = match swapped {
                                Ok(_) if !same_map => "карта с тех пор сменилась, на ней ничего не тронуто".to_string(),
                                Ok(0) => "на этой карте её нигде нет".to_string(),
                                Ok(n) => format!("на карте заменена в {n} местах (отменить — {})", crate::cmds::fill("{key:edit.undo}")),
                                Err(e) => format!("на карте не заменилась: {e}"),
                            };
                            shared().last = Some(Outcome { added: files, refused: vec![], notes: vec![format!("Текстура «{}» изменена", card.title)] });
                            world.resource_mut::<Actions>().last_ui = Some(format!("Текстура «{}» изменена и, раз карта общая, сохранена под новым именем: {said}", card.title));
                            continue;
                        }
                        if card.editing.is_some() {
                            redraw_material(world, &m);
                            shared().last = Some(Outcome { added: files, refused: vec![], notes: vec![format!("Текстура «{}» изменена", card.title)] });
                            let tail = match noted {
                                Ok(()) => "везде, где она лежит".to_string(),
                                Err(e) => format!("но её настройки не записались ({e}): в следующий раз карточка откроется по самой текстуре"),
                            };
                            world.resource_mut::<Actions>().last_ui = Some(format!("Текстура «{}» изменена — {tail}", card.title));
                            continue;
                        }
                        let mut s = shared();
                        s.last = Some(Outcome { added: files, refused: vec![], notes: vec![format!("Текстура «{}» готова", card.title)] });
                        drop(s);
                        let same_map = world.get_resource::<Editor>().map(|e| e.doc.epoch) == epoch;
                        let what = if same_map { after_made(world, &card, &m) } else { "она в «Мои текстуры»".to_string() };
                        world.resource_mut::<Actions>().last_ui = Some(format!("Текстура «{}» готова — {what}", card.title));
                    }
                    Err(e) => {
                        crate::wlog!("ресурсы: материал из {} не сделан: {e}", card.image.display());
                        let mut s = shared();
                        // tried again, it is still an edit of the old one
                        let editing = replaces.or(card.editing.clone());
                        s.cards.push_front(Card { error: Some(e), editing, ..card });
                    }
                }
            }
            Done::Added { from, result, last } => {
                if last {
                    lib_end();
                }
                let text = match result {
                    Ok(a) => {
                        crate::wlog!("наборы: {} добавлен из {} ({} моделей, {} материалов, {} звуков)", a.pack.m.name, from.display(), a.pack.m.models, a.pack.m.materials, a.pack.m.sounds);
                        remount(world);
                        let n = pack_counts(a.pack.m.models, a.pack.m.materials, a.pack.m.sounds);
                        Ok(if a.replaced { format!("Набор «{}» обновлён: {n}", a.pack.m.name) } else { format!("Набор «{}» добавлен: {n}", a.pack.m.name) })
                    }
                    Err(e) => {
                        crate::wlog!("наборы: {} не добавлен: {e}", from.display());
                        Err(format!("{} не добавлен: {e}", from.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()))
                    }
                };
                world.resource_mut::<Actions>().last_ui = Some(match &text {
                    Ok(t) | Err(t) => t.clone(),
                });
                shared().lib_last = Some(text);
            }
            Done::Exported { name, to, result } => {
                lib_end();
                let text = match result {
                    Ok(b) => Ok(format!("Набор «{name}» выгружен в {} ({}) — отдайте этот файл, у другого человека: «Добавить набор…»", to.display(), mb(b))),
                    Err(e) => Err(format!("Набор «{name}» не выгружен: {e}")),
                };
                world.resource_mut::<Actions>().last_ui = Some(match &text {
                    Ok(t) | Err(t) => t.clone(),
                });
                shared().lib_last = Some(text);
            }
            Done::Shared { name, to, result, notes } => {
                lib_end();
                let text = match result {
                    Ok(b) => {
                        crate::wlog!("карта {name} с наборами выгружена в {} ({b} байт)", to.display());
                        let extra = if notes.is_empty() { String::new() } else { format!(" {}", notes.join(" ")) };
                        let file = to.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
                        let folder = to.parent().and_then(|d| d.file_name()).map(|n| format!(", папка «{}»", n.to_string_lossy())).unwrap_or_default();
                        Ok(format!("Карта «{name}» с наборами — в файле {file} ({}{folder}). Отдайте его товарищу: он перетащит файл в окно редактора, и карта откроется.{extra}", mb(b)))
                    }
                    Err(e) => Err(format!("Карта «{name}» не выгружена: {e}")),
                };
                world.resource_mut::<Actions>().last_ui = Some(match &text {
                    Ok(t) | Err(t) => t.clone(),
                });
                shared().lib_last = Some(text);
            }
            Done::FramesAlpha { id, alpha } => {
                let mut s = shared();
                if let Some(c) = s.cards.iter_mut().find(|c| c.id == id && c.anim.on) {
                    c.alpha |= alpha;
                    if alpha && c.clear == Clear::None && c.editing.is_none() {
                        c.clear = Clear::Cut;
                    }
                }
            }
            Done::CardInfo { id, size, alpha, frames, fps } => {
                let mut s = shared();
                if let Some(c) = s.cards.iter_mut().find(|c| c.id == id) {
                    c.size = size.or(c.size);
                    c.refresh_set_note();
                    c.alpha = alpha;
                    c.anim.in_file = frames;
                    // a GIF plays at its own pace; a card opened again keeps what was chosen
                    if let (Some(f), None) = (fps, &c.editing) {
                        c.anim.fps = f;
                    }
                    // a card opened again keeps what was chosen, «Не нужны» too
                    if alpha && c.clear == Clear::None && c.editing.is_none() {
                        c.clear = Clear::Cut;
                    }
                }
            }
            Done::Pasted { got, sticker, or_paste } => pasted(world, got, sticker, or_paste),
            Done::Received { from, result } => {
                lib_end();
                let text = match result {
                    Ok(r) => {
                        crate::wlog!("получена карта {} из {}", r.map.display(), from.display());
                        remount(world);
                        world.resource_mut::<Actions>().push(crate::actions::Action::App(crate::app::AppReq::Open { path: r.map.clone(), force: false }));
                        Ok(share::received_line(&r))
                    }
                    Err(e) => {
                        crate::wlog!("карта из {} не получена: {e}", from.display());
                        Err(format!("{} не открыт: {e}", from.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()))
                    }
                };
                world.resource_mut::<Actions>().last_ui = Some(match &text {
                    Ok(t) | Err(t) => t.clone(),
                });
                let mut s = shared();
                s.packs_open = true;
                s.lib_last = Some(text);
            }
        }
    }
}

/// «Карта берёт вещи из наборов, которых у вас нет: …» in one line.
pub fn needs_line(needs: &[library::Need]) -> String {
    let names = |off: bool| needs.iter().filter(|n| n.off.is_some() == off).map(|n| format!("«{}»", n.name)).collect::<Vec<_>>().join(", ");
    let (lack, off) = (names(false), names(true));
    match (lack.is_empty(), off.is_empty()) {
        (false, true) => format!("Карта берёт вещи из наборов, которых у вас нет: {lack}. Попросите автора отдать вам карту с наборами («Файл → Отдать карту товарищу…») и перетащите полученный файл в окно."),
        (true, false) => format!("Карта берёт вещи из выключенных наборов: {off} — включите их в «Наборы»."),
        _ => format!("Карта берёт вещи из наборов, которых у вас нет: {lack}; выключены: {off}. Откройте «Наборы»."),
    }
}

/// «1 модель, 3 материала» — only what the pack has.
pub fn pack_counts(models: usize, materials: usize, sounds: usize) -> String {
    let parts: Vec<String> = [(models, ["модель", "модели", "моделей"]), (materials, ["материал", "материала", "материалов"]), (sounds, ["звук", "звука", "звуков"])]
        .into_iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, w)| crate::names::count(n, w[0], w[1], w[2]))
        .collect();
    if parts.is_empty() { "ни моделей, ни материалов, ни звуков".into() } else { parts.join(", ") }
}

/// Adds packs one after another on a worker thread.
fn lib_start(what: String) {
    let mut s = shared();
    s.lib_busy = Some(what);
    s.lib_jobs += 1;
    s.lib_last = None;
}

fn lib_end() {
    let mut s = shared();
    s.lib_jobs = s.lib_jobs.saturating_sub(1);
    if s.lib_jobs == 0 {
        s.lib_busy = None;
    }
}

pub fn start_add(paths: Vec<PathBuf>) {
    let first = paths.first().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    lib_start(format!("Добавляю набор «{first}»…"));
    crate::bg::spawn(move || {
        let _job = library::job();
        let n = paths.len();
        for (k, p) in paths.into_iter().enumerate() {
            let result = library::add(&p);
            send_done(Done::Added { from: p, result, last: k + 1 == n });
        }
    });
}

fn start_export(id: &str, to: PathBuf) {
    let Some(p) = library::get(id) else { return };
    lib_start(format!("Выгружаю набор «{}»…", p.m.name));
    let id = id.to_string();
    crate::bg::spawn(move || {
        let _job = library::job();
        let result = library::export(&id, &to);
        send_done(Done::Exported { name: p.m.name, to, result });
    });
}

/// Ctrl+V or «Вставить из буфера». The clipboard is read on a worker (a big screenshot takes a moment to decode);
/// picture files copied in Explorer then open their cards like a drop, pixels are saved as a PNG first.
fn paste_picture(world: &mut World, png: Option<PathBuf>, sticker: bool, or_paste: bool) -> Result<Value, String> {
    if world.get_resource::<crate::assets::Lib>().is_none() {
        return Err("Сначала откройте карту".into());
    }
    let root = library::root();
    let keep: Vec<PathBuf> = shared().cards.iter().map(|c| c.image.clone()).collect();
    crate::bg::spawn(move || {
        let got = match png {
            Some(p) => std::fs::read(&p).map_err(|e| format!("{}: {e}", p.display())).and_then(|b| clip::decode(&b)).map(|i| Some(clip::Got::Pixels(i))),
            None => clip::take(),
        };
        let got = match got {
            Ok(Some(clip::Got::Pixels(img))) => clip::save_pixels(&img, &root, &keep).map(|p| Some(clip::Got::Files(vec![p]))),
            other => other,
        };
        send_done(Done::Pasted { got, sticker, or_paste });
    });
    Ok(json!({"reading": true}))
}

fn pasted(world: &mut World, got: Result<Option<clip::Got>, String>, sticker: bool, or_paste: bool) {
    match got {
        Ok(Some(clip::Got::Files(files))) => {
            shared().sticker_next = sticker;
            let r = import(world, files);
            shared().sticker_next = false;
            if let Err(e) = r {
                world.resource_mut::<Actions>().last_ui = Some(e);
            }
        }
        // Ctrl+V with things copied in the editor: no picture after all (or the clipboard is held by another
        // program), so the things are pasted
        Ok(_) | Err(_) if or_paste => {
            let at = world.get_resource::<crate::ui::UiState>().and_then(|u| u.hit.map(|h| h.0)).map(crate::scene::to_source);
            world.resource_mut::<Actions>().push(crate::actions::Action::Paste { pos: at });
        }
        Ok(_) => {
            world.resource_mut::<Actions>().last_ui = Some("В буфере обмена нет картинки. Скопируйте её (в браузере — «Копировать изображение», в папке — сам файл) и нажмите ещё раз".into());
        }
        Err(e) => world.resource_mut::<Actions>().last_ui = Some(format!("Картинка из буфера не взята: {e}")),
    }
}

fn start_receive(p: PathBuf) {
    lib_start(format!("Открываю карту из «{}»…", p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()));
    crate::bg::spawn(move || {
        let _job = library::job();
        let result = share::receive(&p);
        send_done(Done::Received { from: p, result });
    });
}

/// What «Отдать карту товарищу» puts into the file: the map as it is now (saved or not), its groups and note of
/// packs, every pack it takes things from — of «Мои текстуры» only what the map uses unless `whole_mine` — and the
/// project's own files it uses, as one more pack. Notes say what could not go in.
fn share_plan(world: &mut World, whole_mine: bool) -> Result<(share::Plan, Vec<String>), String> {
    refresh_usage(world, true);
    let (ed_path, vmf, named) = {
        let ed = world.get_resource::<Editor>().ok_or("Сначала откройте карту")?;
        (ed.doc.path.clone(), ed.doc.render(), map_names(&refs(&ed.doc)))
    };
    let vfs = world.get_resource::<crate::assets::Lib>().map(|l| l.vfs.clone()).ok_or("Сначала откройте карту")?;
    let stem = ed_path.file_stem().map(|s| s.to_string_lossy().to_string()).filter(|s| !s.is_empty()).unwrap_or_else(|| "map".into());
    let u = shared().usage.clone();
    let all = library::packs();
    let mut notes = Vec::new();
    let mut out = Vec::new();
    let mut ids: Vec<&String> = u.packs.iter().map(|(id, _, _)| id).collect();
    ids.extend(u.off.iter().map(|(id, _, _)| id).filter(|id| !u.packs.iter().any(|(p, _, _)| p == *id)));
    for id in ids {
        let Some(p) = all.iter().find(|p| &p.id == id) else { continue };
        let mut m = p.m.clone();
        m.on = true;
        m.archived.clear();
        let partial = p.id == library::MINE && !whole_mine;
        let files: Vec<(String, PathBuf)> = if partial {
            let used = u.pack_files.get(id).cloned().unwrap_or_default();
            m.textures.retain(|k, _| used.contains(&format!("materials/{k}.vmt")));
            used.into_iter().map(|r| (r.clone(), p.dir.join(&r))).filter(|(_, f)| f.is_file()).collect()
        } else {
            library::files_of(&p.dir)
        };
        if !files.is_empty() {
            out.push(share::PackOut { manifest: m, files, partial });
        }
    }
    // the project's own files the map uses travel as a pack of their own: the teammate has no such project
    let proj: Vec<(String, PathBuf)> = u.pack.iter().filter(|(rel, _)| vfs.is_project(rel)).cloned().collect();
    if !proj.is_empty() {
        let (title, content) = world
            .get_resource::<ProjectState>()
            .and_then(|p| p.cur.clone())
            .map(|l| (if l.proj.name.trim().is_empty() { stem.clone() } else { l.proj.name.clone() }, l.content_dir()))
            .unwrap_or_else(|| (stem.clone(), ed_path.with_file_name("content")));
        let changed = proj.iter().filter_map(|(_, f)| std::fs::metadata(f).and_then(|m| m.modified()).ok()).map(crate::app::time::unix).max().unwrap_or(0);
        let m = library::Manifest { name: format!("Ресурсы проекта «{title}»"), uid: share::project_uid(&content), on: true, changed, ..Default::default() };
        out.push(share::PackOut { manifest: m, files: proj, partial: false });
    }
    // the note beside the map, as the teammate should read it: the packs that go with it
    let mut used = used_packs(&all, &u, &named, library::read_sidecar(&ed_path));
    for p in &out {
        if !used.iter().any(|x| x.uid == p.manifest.uid) {
            let things = u.used.values().flatten().collect::<BTreeSet<_>>().len();
            used.push(library::Used { uid: p.manifest.uid.clone(), name: p.manifest.name.clone(), things, paths: Vec::new() });
        }
    }
    let lacking: Vec<String> = used.iter().filter(|x| !out.iter().any(|p| p.manifest.uid == x.uid)).map(|x| format!("«{}»", x.name)).collect();
    if !lacking.is_empty() {
        notes.push(format!("Наборов {} на этом компьютере нет — в файл они не вошли.", lacking.join(", ")));
    }
    let mut beside = Vec::new();
    if !used.is_empty() {
        beside.push((format!("{stem}.packs.json"), library::sidecar_text(&used)?.into_bytes()));
    }
    let groups = crate::tools::groups_file(&ed_path);
    if let Ok(b) = std::fs::read(&groups) {
        beside.push((format!(".{stem}.wfgroups.json"), b));
    }
    Ok((share::Plan { map_name: format!("{stem}.vmf"), vmf, beside, packs: out }, notes))
}

fn start_share(world: &mut World, whole_mine: bool, to: PathBuf) -> Result<(), String> {
    let (plan, notes) = share_plan(world, whole_mine)?;
    let name = plan.map_name.trim_end_matches(".vmf").to_string();
    lib_start(format!("Собираю карту «{name}» с наборами в один файл…"));
    crate::bg::spawn(move || {
        let _job = library::job();
        let result = share::write(&plan, &to);
        send_done(Done::Shared { name, to, result, notes });
    });
    Ok(())
}

/// After the map is written: the note beside it says which packs it takes things from.
pub fn after_save(world: &mut World, map: &Path) {
    refresh_usage(world, true);
    let named = world.get_resource::<Editor>().map(|e| map_names(&refs(&e.doc))).unwrap_or_default();
    let used = used_packs(&library::packs(), &shared().usage, &named, library::read_sidecar(map));
    if let Err(e) = library::write_sidecar(map, &used) {
        crate::wlog!("наборы: {e}");
    }
}

/// Everything the map names by game path: models/…mdl, materials/…vmt, sound/….
fn map_names(r: &Refs) -> BTreeSet<String> {
    let mut out: BTreeSet<String> = r.models.keys().cloned().collect();
    out.extend(r.materials.keys().map(|m| format!("materials/{m}.vmt")));
    out.extend(r.sounds.keys().map(|s| format!("sound/{s}")));
    out
}

/// The packs for the note beside the map. A pack the map was saved with stays while the map still names any path
/// the old note gave to it: this computer may lack it, have it switched off, or have a newer copy that lost those
/// files — the map still needs it either way. A note from before paths were kept keeps a pack that is not here.
fn used_packs(packs: &[library::Pack], u: &Usage, named: &BTreeSet<String>, old: Vec<library::Used>) -> Vec<library::Used> {
    let mut used: Vec<library::Used> = u
        .packs
        .iter()
        .chain(u.off.iter())
        .filter_map(|(id, name, ids)| {
            let p = packs.iter().find(|p| &p.id == id)?;
            let paths = u.pack_refs.get(id).map(|s| s.iter().cloned().collect()).unwrap_or_default();
            Some(library::Used { uid: p.m.uid.clone(), name: name.clone(), things: ids.len(), paths })
        })
        .collect();
    for o in old {
        let still: Vec<String> = o.paths.iter().filter(|p| named.contains(*p)).cloned().collect();
        if let Some(n) = used.iter_mut().find(|n| n.uid == o.uid) {
            for p in still {
                if !n.paths.contains(&p) {
                    n.paths.push(p);
                }
            }
            n.paths.sort();
            continue;
        }
        let here_on = packs.iter().any(|p| p.m.uid == o.uid && p.m.on);
        let keep = if o.paths.is_empty() { !here_on } else { !still.is_empty() };
        if keep {
            used.push(library::Used { paths: still, ..o });
        }
    }
    used
}

/// A material name as `refs` keys it: `materials/x.vmt`, `X` and `x` are one.
fn material_key(v: &str) -> String {
    normalize(v).trim_start_matches("materials/").trim_end_matches(".vmt").to_string()
}

/// `"key" "value"` of one VMF line, spacing and a trailing comment allowed.
fn vmf_pair(l: &str) -> Option<(&str, &str)> {
    let l = l.trim().strip_prefix('"')?;
    let (k, rest) = l.split_once('"')?;
    let rest = rest.trim_start().strip_prefix('"')?;
    let (v, tail) = rest.split_once('"')?;
    let tail = tail.trim();
    (tail.is_empty() || tail.starts_with("//")).then_some((k, v))
}

/// A solid's text with every face painted `old` (a [`material_key`]) painted `new`; None when no face is. Only the
/// value changes: indentation, what follows it and each line's own ending stay as written.
fn swap_in_solid(text: &str, old: &str, new: &str) -> Option<String> {
    let mut any = false;
    let out = text
        .split_inclusive('\n')
        .map(|l| {
            let Some((k, v)) = vmf_pair(l).filter(|(k, v)| k.eq_ignore_ascii_case("material") && material_key(v) == old) else { return l.to_string() };
            // the value is the second quoted string, after the key
            let key = l.find(&format!("\"{k}\"")).map(|i| i + k.len() + 2);
            let Some(at) = key.and_then(|s| l[s..].find(&format!("\"{v}\"")).map(|i| s + i)) else { return l.to_string() };
            any = true;
            format!("{}\"{new}\"{}", &l[..at], &l[at + v.len() + 2..])
        })
        .collect();
    any.then_some(out)
}

/// Every face, overlay, decal and model part of the open map painted with `old` takes `new`, as one step that
/// undoes; for a sky, the map's sky name. Returns how many brushes, entities and skies changed.
fn swap_material(world: &mut World, old: &str, new: &str, sky: bool) -> Result<usize, String> {
    if sky {
        let (old, new) = (old.trim_start_matches("skybox/"), new.trim_start_matches("skybox/"));
        if !world.get_resource::<Editor>().and_then(|e| e.doc.world_key("skyname")).is_some_and(|s| s.trim().eq_ignore_ascii_case(old)) {
            return Ok(0);
        }
        return crate::editor::apply_world_key(world, "Своё небо", "skyname", new.to_string()).map(|_| 1);
    }
    let Some(ed) = world.get_resource::<Editor>() else { return Ok(0) };
    let old = material_key(old);
    let mut solids = Vec::new();
    for (id, owner) in ed.doc.solids() {
        let Some(text) = ed.doc.solid(id) else { continue };
        if let Some(swapped) = swap_in_solid(text, &old, new) {
            solids.push((id, Some(swapped), owner.clone()));
        }
    }
    let mut ents: Vec<(u64, Option<crate::doc::Ent>)> = Vec::new();
    for (id, e) in ed.doc.points() {
        let mut changed = e.clone();
        let mut any = false;
        for (k, v) in changed.kv.iter_mut() {
            let lk = k.to_ascii_lowercase();
            if ["texture", "material", "detailmaterial"].contains(&lk.as_str()) && material_key(v) == old {
                *v = new.to_string();
                any = true;
            } else if lk.starts_with("rh_mat") {
                // a model part's swap: "<the model's material>><the one put on it>"
                if let Some((from, to)) = v.split_once('>') {
                    if material_key(to.trim()) == old {
                        *v = format!("{from}>{new}");
                        any = true;
                    }
                }
            }
        }
        if any {
            ents.push((id, Some(changed)));
        }
    }
    let n = solids.len() + ents.len();
    if n > 0 {
        if !solids.is_empty() {
            crate::collab::client::allow_edit(world)?;
            if !crate::brushes::ensure_material(world, new) {
                return Err(format!("не удалось загрузить материал {new}"));
            }
        }
        crate::editor::apply_mixed_stroke(world, "Своя текстура", ents, solids, None)?;
    }
    Ok(n)
}

/// What happens to a texture once made: onto the chosen faces, into the hand of «Наклейка», or a word where it is.
fn after_made(world: &mut World, card: &Card, material: &str) -> String {
    match card.usage {
        Use::Ground if card.second.is_none() => {
            if !world.contains_resource::<Editor>() {
                return "она в «Мои текстуры»: на карте красьте ею землю кистью «Краска» → «Другая…»".into();
            }
            world.resource_mut::<Actions>().push(crate::actions::Action::Disp(crate::disp_make::DispReq { op: "paint_add".into(), material: Some(material.to_string()), ..Default::default() }));
            "она в палитре кисти «Краска» у земли — красьте".into()
        }
        Use::Ground => "она в «Красить» у земли".into(),
        Use::Sky => {
            let name = material.trim_start_matches("skybox/").to_string();
            if let Some(mut w) = world.get_resource_mut::<crate::world::WorldUi>() {
                w.skies = None;
            }
            let latest = SKY_ASKED.lock().unwrap().as_ref().is_some_and(|(m, was)| m == material && *was == map_sky(world));
            if !latest {
                return "небо карты не менялось: выбрать его — «Мир» → «Сменить небо…»".to_string();
            }
            if !library::get(library::MINE).is_some_and(|p| p.m.on) {
                return "набор «Мои текстуры» выключен — включите его в «Ресурсы», тогда небо можно выбрать в «Мир»".to_string();
            }
            // seen at once, as a sky picked in «Мир», even where the flat view had the sky off
            crate::env::show_weather(world);
            match crate::editor::apply_world_key(world, "Своё небо", "skyname", name) {
                Ok(_) => crate::cmds::fill("это теперь небо карты, в игре — после сборки (отменить — {key:edit.undo})"),
                Err(e) => format!("небо карты не сменилось: {e}"),
            }
        }
        Use::Sticker if crate::collab::client::shared() => "она в «Мои текстуры»; наклейки при совместной работе не кладутся — положите её, когда карта будет только у вас".into(),
        Use::Sticker => {
            if let Some(mut u) = world.get_resource_mut::<crate::ui::UiState>() {
                u.decal.material = material.to_string();
                u.tool = crate::ui::Tool::Decal;
            }
            crate::cmds::fill("нажмите {mouse:left} по стене, куда её положить")
        }
        Use::Wall => {
            let faces = world.get_resource::<crate::faces::FaceSel>().is_some_and(|f| !f.faces.is_empty());
            let blocks = world.get_resource::<crate::brushes::BrushSel>().is_some_and(|b| !b.ids.is_empty());
            if faces || blocks {
                world.resource_mut::<Actions>().push(crate::actions::Action::Face(crate::faces::FaceReq { op: "material".into(), material: Some(material.to_string()), ..Default::default() }));
                crate::cmds::fill("положена на выбранное (отменить — {key:edit.undo})")
            } else {
                "выберите грань и возьмите её в «Сменить…»".into()
            }
        }
    }
}

// ------------------------------------------------------------------------------------------ the system

fn drive(world: &mut World, mut frame: Local<u64>, mut last_usage: Local<Option<Instant>>) {
    *frame += 1;
    // the project and its folder
    let want = world.get_resource::<ProjectState>().and_then(|p| p.cur.clone()).zip(world.get_resource::<Editor>().map(|e| e.doc.path.clone()));
    let lib_root = world.get_resource::<crate::assets::Lib>().map(|l| l.vfs.project_root());
    let (root, own) = match (&want, &lib_root) {
        (Some((l, map)), Some(Some(r))) => (Some(r.clone()), own_name(l, map)),
        _ => (None, String::new()),
    };
    let changed = {
        let s = shared();
        s.root != root || s.own != own
    };
    if changed {
        {
            let mut s = shared();
            s.root = root.clone();
            s.own = own;
            s.cards.clear();
            s.last = None;
        }
        if root.is_some() {
            rescan(world);
        } else {
            shared().entries.clear();
        }
    }
    finished(world);
    // a drop is complete once a frame passes without another file of it
    let drops = {
        let mut s = shared();
        if s.drops.is_empty() {
            None
        } else if s.drop_frame == 0 {
            s.drop_frame = *frame;
            None
        } else if *frame > s.drop_frame + 1 {
            Some(std::mem::take(&mut s.drops))
        } else {
            None
        }
    };
    if let Some(d) = drops {
        // a whole pack (an addon folder, .gma, .vpk, .zip) goes into the library; single files as before
        // a shared map brings its packs and opens; of several dropped at once each is taken, the last one opens
        let (maps, d): (Vec<PathBuf>, Vec<PathBuf>) = d.into_iter().partition(|p| share::is_share(p));
        for m in maps {
            start_receive(m);
        }
        let (packs, rest): (Vec<PathBuf>, Vec<PathBuf>) = d.into_iter().partition(|p| library::is_pack_file(p) || library::is_pack_folder(p));
        if !packs.is_empty() {
            start_add(packs);
            shared().packs_open = true;
        }
        // pictures become the map's own textures: not a viewer's to make
        if !rest.is_empty() && crate::collab::client::viewer(world) {
            crate::collab::client::viewer_refusal(world);
        } else if !rest.is_empty() {
            if let Err(e) = import(world, rest) {
                world.resource_mut::<Actions>().last_ui = Some(e);
            }
        }
    }
    if let Some(p) = PICKED_PACKS.lock().unwrap().take() {
        shared().dialog_open = false;
        if !p.is_empty() {
            start_add(p);
        }
    }
    if let Some((whole, to)) = PICKED_SHARE.lock().unwrap().take() {
        shared().dialog_open = false;
        if let Some(to) = to {
            if let Err(e) = start_share(world, whole, to) {
                world.resource_mut::<Actions>().last_ui = Some(e);
            }
        }
    }
    if let Some((id, to)) = PICKED_EXPORT.lock().unwrap().take() {
        shared().dialog_open = false;
        if let Some(to) = to {
            start_export(&id, to);
        }
    }
    if let Some((card_id, slot, path)) = PICKED_MAP.lock().unwrap().take() {
        let mut s = shared();
        s.dialog_open = false;
        if let (Some(p), Some(c)) = (path, s.cards.iter_mut().find(|c| c.id == card_id)) {
            let set = c.set.get_or_insert_with(Default::default);
            match slot.as_str() {
                "normal" => {
                    set.normal_gl = texset::is_normal_gl(&p);
                    set.normal = Some(p);
                }
                "roughness" => set.roughness = Some(p),
                "ao" => set.ao = Some(p),
                "height" => set.height = Some(p),
                "metal" => set.metal = Some(p),
                "arm" => set.arm = Some(p),
                _ => {}
            }
            c.refresh_set_note();
            c.error = None;
        }
    }
    // the catalogue takes the library's models whenever the library, the project folder or the content changes
    if let Some(vfs) = world.get_resource::<crate::assets::Lib>().map(|l| l.vfs.clone()) {
        let key = (library::rev(), shared().rev, std::sync::Arc::as_ptr(&vfs) as usize);
        if world.get_resource::<crate::catalog::Catalog>().is_some_and(|c| c.lib_key != Some(key)) {
            vfs.set_library(library::mounted());
            let items = library_items(&vfs);
            let mut cat = world.resource_mut::<crate::catalog::Catalog>();
            cat.set_library(items);
            cat.lib_key = Some(key);
        }
    }
    // packs the newly opened map remembers and this computer lacks
    let map_key = world.get_resource::<Editor>().map(|e| (e.doc.path.clone(), e.doc.epoch ^ (library::rev() << 40)));
    if map_key.is_some() && shared().needs_for != map_key {
        let (path, _) = map_key.clone().unwrap();
        let needs = library::needs(&library::read_sidecar(&path));
        let fresh = shared().needs_for.as_ref().is_none_or(|(p, _)| *p != path);
        if fresh && !needs.is_empty() {
            world.resource_mut::<Actions>().last_ui = Some(needs_line(&needs));
        }
        let mut s = shared();
        s.needs = needs;
        s.needs_for = map_key;
    }
    crate::paint::tidy_unused_blends(world);
    if let Some(p) = PICKED.lock().unwrap().take() {
        // the dialog may outlive the right to change the map: made a viewer meanwhile
        if !p.is_empty() && crate::collab::client::viewer(world) {
            crate::collab::client::viewer_refusal(world);
        } else if !p.is_empty() {
            if let Err(e) = import(world, p) {
                world.resource_mut::<Actions>().last_ui = Some(e);
            }
        }
        let mut s = shared();
        s.dialog_open = false;
        s.sticker_next = false;
    }
    // usage while the list is on screen, at most twice a second
    let dialog = world.get_resource::<crate::buildjob::BuildUi>().is_some_and(|b| b.dialog);
    let watched = dialog || shared().watched.is_some_and(|t| t.elapsed().as_secs_f32() < 1.0);
    if watched && last_usage.is_none_or(|t| t.elapsed().as_millis() > 500) {
        refresh_usage(world, false);
        *last_usage = Some(Instant::now());
    }
}

fn refresh_usage(world: &mut World, force: bool) {
    let (Some(lib), Some(ed)) = (world.get_resource::<crate::assets::Lib>(), world.get_resource::<Editor>()) else { return };
    let key = (ed.doc.epoch, ed.revision, shared().rev);
    if !force && shared().usage.key == Some(key) {
        return;
    }
    let entries = shared().entries.clone();
    let r = refs(&ed.doc);
    let mut u = usage(&lib.vfs, &r, &entries);
    u.workshop = workshop::report(&lib.vfs, &r, workshop::packed(&ed.doc));
    u.key = Some(key);
    shared().usage = u;
}

fn window_hidden(world: &mut World) -> bool {
    let mut q = world.query_filtered::<&Window, With<PrimaryWindow>>();
    q.iter(world).next().is_some_and(|w| !w.visible)
}

/// Explorer at the folder (and the file selected); a hidden test window only notes what it would open.
fn reveal(world: &mut World, p: &Path) {
    if window_hidden(world) {
        shared().revealed = Some(p.to_path_buf());
        return;
    }
    let mut c = std::process::Command::new("explorer");
    if p.is_file() {
        c.arg(format!("/select,{}", p.display()));
    } else {
        c.arg(p);
    }
    let _ = c.spawn();
}

// ------------------------------------------------------------------------------------------ control

/// Deserializes an optional path field where absence means "leave unchanged" (`None`), `null` or `""` means
/// "clear" (`Some(None)`), and a non-empty path means "set" (`Some(Some(path))`).
fn opt_path<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Option<PathBuf>>, D::Error> {
    let v: Option<PathBuf> = Option::deserialize(d)?;
    Ok(Some(v.filter(|p| !p.as_os_str().is_empty())))
}

#[derive(Deserialize, Debug, Clone)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum AssetsReq {
    /// The folder, its resources with what uses them, waiting cards, missing names, what a build packs.
    State,
    /// The map's content shared through the server: the list, what is coming, the received packs.
    Shared,
    /// Files and folders as a drop would bring them.
    Import { paths: Vec<PathBuf> },
    /// Fields of a waiting card (the first one when no id): title, usage wall|ground, surface, second image or
    /// texture.
    Card {
        #[serde(default)]
        id: Option<u64>,
        #[serde(default)]
        title: Option<String>,
        #[serde(default)]
        usage: Option<Use>,
        #[serde(default)]
        surface: Option<String>,
        #[serde(default)]
        second_image: Option<PathBuf>,
        #[serde(default)]
        second_texture: Option<String>,
        #[serde(default)]
        fit: Option<bool>,
        #[serde(default)]
        clear: Option<Clear>,
        #[serde(default)]
        glow: Option<bool>,
        #[serde(default)]
        relief: Option<bool>,
        #[serde(default)]
        depth: Option<f32>,
        #[serde(default)]
        shiny: Option<bool>,
        #[serde(default)]
        grain: Option<bool>,
        #[serde(default)]
        motion: Option<import::Motion>,
        #[serde(default)]
        tone: Option<recolor::Tone>,
        /// «Одна анимация»
        #[serde(default)]
        anim: Option<bool>,
        #[serde(default)]
        fps: Option<f32>,
        /// Texture-set maps: omitted leaves untouched, null or "" clears, a path sets.
        #[serde(default, deserialize_with = "opt_path")]
        normal: Option<Option<PathBuf>>,
        #[serde(default, deserialize_with = "opt_path")]
        roughness: Option<Option<PathBuf>>,
        #[serde(default, deserialize_with = "opt_path")]
        ao: Option<Option<PathBuf>>,
        #[serde(default, deserialize_with = "opt_path")]
        height: Option<Option<PathBuf>>,
        #[serde(default, deserialize_with = "opt_path")]
        metal: Option<Option<PathBuf>>,
        #[serde(default, deserialize_with = "opt_path")]
        arm: Option<Option<PathBuf>>,
        #[serde(default)]
        normal_gl: Option<bool>,
    },
    /// The library: its folder, packs with counts, what the open map takes from them and lacks.
    Packs,
    /// Opens or closes the «Наборы» window.
    PacksWindow { open: bool },
    /// Folders, .gma, .vpk or .zip files added as packs (on a worker; `packs` tells when it is done).
    PackAdd { paths: Vec<PathBuf> },
    /// The native «Добавить набор…» dialog; `folder` picks a folder instead of a file.
    PackPick {
        #[serde(default)]
        folder: bool,
    },
    /// Packs are named by `pack`: `id` is the control port's own field.
    PackOn {
        #[serde(rename = "pack")]
        id: String,
        on: bool,
    },
    PackRename {
        #[serde(rename = "pack")]
        id: String,
        name: String,
    },
    /// Takes a pack out of the library; one the open map uses needs `force`.
    PackRemove {
        #[serde(rename = "pack")]
        id: String,
        #[serde(default)]
        force: bool,
    },
    /// One file with the pack for a teammate; without `path` the save dialog asks where.
    PackExport {
        #[serde(rename = "pack")]
        id: String,
        #[serde(default)]
        path: Option<PathBuf>,
    },
    PackReveal {
        #[serde(default, rename = "pack")]
        id: Option<String>,
    },
    /// One zip with the open map and every pack it uses, for a teammate; without `path` the save dialog asks.
    /// `whole_mine` takes all of «Мои текстуры», not only what the map uses.
    ShareMap {
        #[serde(default)]
        path: Option<PathBuf>,
        #[serde(default)]
        whole_mine: bool,
    },
    /// The picture in the system clipboard as an own texture's card. `png` stands in for the clipboard (tests);
    /// `sticker` makes the card a sticker's; `or_paste` falls back to pasting the editor's copied things.
    PastePicture {
        #[serde(default)]
        png: Option<PathBuf>,
        #[serde(default)]
        sticker: bool,
        #[serde(default)]
        or_paste: bool,
    },
    /// What the save dialog of `share_map` answers.
    ShareResult {
        #[serde(default)]
        path: Option<PathBuf>,
    },
    /// A shared map's zip taken as a drop would take it.
    Receive { path: PathBuf },
    /// Another library folder; none — back to the usual one.
    PackRoot {
        #[serde(default)]
        path: Option<PathBuf>,
    },
    /// The «Своя текстура из картинки…» dialog; `pick_result` answers it.
    PickPicture,
    /// The window pictures of the «Окна» shelf, made on first use; `take` puts the dark one into «Наклейка».
    Windows {
        #[serde(default)]
        take: bool,
    },
    Create {
        #[serde(default)]
        id: Option<u64>,
    },
    /// The card of an own texture of «Мои текстуры» opened again, set as it was made; «Сохранить» makes it anew
    /// under the same name.
    EditOwn { material: String },
    /// «Сделать свою копию» of a game material.
    CopyStock { material: String },
    Cancel {
        #[serde(default)]
        id: Option<u64>,
    },
    /// Takes a resource the map does not use out of the folder.
    Remove {
        rel: String,
        #[serde(default)]
        root: Option<PathBuf>,
    },
    /// Hides or restores a personal «Мои текстуры» material in the picker catalogue without deleting files.
    ArchiveMine {
        material: String,
        archived: bool,
    },
    /// Deletes a personal «Мои текстуры» material and its files for good; whatever carries it shows the missing look.
    DeleteMine { material: String },
    /// Explorer at the folder or at one resource.
    Reveal {
        #[serde(default)]
        rel: Option<String>,
    },
    /// The native «Добавить…» dialog (needs a person); `pick_result` answers it the way the dialog would.
    Pick,
    PickResult { paths: Vec<PathBuf> },
    /// Whether the build puts the map's workshop models into the map.
    PackWorkshop { on: bool },
}

fn entry_json(e: &Entry, u: &Usage) -> Value {
    json!({"rel": e.rel, "kind": e.kind, "name": e.name, "title": e.title, "files": e.files, "bytes": e.bytes, "used": u.used.contains_key(&e.rel), "ids": u.used.get(&e.rel)})
}

pub fn state_json() -> Value {
    let s = shared();
    let cards: Vec<Value> = s
        .cards
        .iter()
        .map(|c| {
            let second = match &c.second {
                Some(Second::Image(p)) => json!({"image": p.display().to_string()}),
                Some(Second::Texture(t)) => json!({"texture": t}),
                None => Value::Null,
            };
            let path_str = |p: &Option<PathBuf>| p.as_ref().map(|p| p.display().to_string());
            let set = json!({
                "normal": c.set.as_ref().and_then(|m| path_str(&m.normal)),
                "roughness": c.set.as_ref().and_then(|m| path_str(&m.roughness)),
                "ao": c.set.as_ref().and_then(|m| path_str(&m.ao)),
                "height": c.set.as_ref().and_then(|m| path_str(&m.height)),
                "metal": c.set.as_ref().and_then(|m| path_str(&m.metal)),
                "arm": c.set.as_ref().and_then(|m| path_str(&m.arm)),
                "normal_gl": c.set.as_ref().is_some_and(|m| m.normal_gl),
                "size_note": c.set_size_note,
                "locked": c.set_locked,
            });
            json!({"id": c.id, "image": c.image.display().to_string(), "title": c.title, "usage": c.usage, "surface": c.surface, "second": second, "fit": c.fit, "clear": c.clear, "glow": c.glow, "relief": c.relief, "depth": c.depth, "shiny": c.shiny, "grain": c.grain, "motion": c.motion, "size": c.size, "alpha": c.alpha, "error": c.error, "editing": c.editing, "copy_of": c.copy_of, "tone": c.tone, "note": c.note, "sides": c.sides.len(), "set": set, "anim": {"offered": c.anim.offered(), "on": c.anim.on, "frames": c.anim.count(), "fps": c.anim.fps, "more": c.anim.frames.len(), "in_file": c.anim.in_file}})
        })
        .collect();
    json!({
        "root": s.root.as_ref().map(|r| r.display().to_string()),
        "own": s.own,
        "entries": s.entries.iter().map(|e| entry_json(e, &s.usage)).collect::<Vec<_>>(),
        "cards": cards,
        "busy": s.busy,
        "missing": s.usage.missing,
        "broken": s.usage.broken,
        "unused": s.entries.iter().filter(|e| !s.usage.used.contains_key(&e.rel)).map(|e| e.rel.clone()).collect::<Vec<_>>(),
        "pack": s.usage.pack.iter().map(|(r, _)| r.clone()).collect::<Vec<_>>(),
        "pack_bytes": s.usage.pack_bytes,
        "workshop": s.usage.workshop.json(),
        "pack_line": pack_line_of(&s),
        "last": s.last,
        "revealed": s.revealed.as_ref().map(|p| p.display().to_string()),
        "rev": s.rev,
    })
}

fn pack_line_of(s: &Shared) -> Option<String> {
    let n = s.usage.pack.len();
    (s.root.is_some() && n > 0).then(|| format!("Свои ресурсы: {}, {}", crate::names::count(n, "файл", "файла", "файлов"), mb(s.usage.pack_bytes)))
}

pub fn execute(world: &mut World, req: AssetsReq) -> Result<Value, String> {
    match req {
        AssetsReq::Shared => Ok(crate::collab::content::state_json(world)),
        AssetsReq::State => {
            refresh_usage(world, true);
            Ok(state_json())
        }
        AssetsReq::Import { paths } => import(world, paths),
        AssetsReq::Card { id, title, usage, surface, second_image, second_texture, fit, clear, glow, relief, depth, shiny, grain, motion, tone, anim, fps, normal, roughness, ao, height, metal, arm, normal_gl } => {
            if let Some(on) = anim {
                let k = match id {
                    Some(id) => Some(id),
                    None => shared().cards.front().map(|c| c.id),
                };
                if let Some(k) = k {
                    set_anim(k, on);
                }
            }
            let mut s = shared();
            let c = match id {
                Some(id) => s.cards.iter_mut().find(|c| c.id == id),
                None => s.cards.front_mut(),
            }
            .ok_or("нет такой карточки")?;
            if let Some(t) = title {
                c.title = t;
            }
            if let Some(u) = usage {
                if c.editing.is_some() && !use_switchable(c.usage, u) {
                    return Err("наклейку и небо из сделанной текстуры не сделать: перетащите картинку в окно ещё раз".into());
                }
                c.usage = u;
            }
            if let Some(x) = surface {
                if !import::SURFACES.iter().any(|(k, _)| *k == x) {
                    return Err(format!("звук шагов {x} не знаю"));
                }
                c.surface = x;
            }
            if let Some(p) = second_image {
                c.second = Some(Second::Image(p));
            }
            if let Some(t) = second_texture {
                c.second = Some(Second::Texture(normalize(&t)));
            }
            if let Some(f) = fit {
                c.fit = f;
            }
            if let Some(x) = clear {
                c.clear = x;
            }
            if let Some(g) = glow {
                c.glow = g;
            }
            if let Some(r) = relief {
                c.relief = r;
            }
            if let Some(d) = depth {
                c.depth = d.clamp(*vtf::RELIEF_RANGE.start(), *vtf::RELIEF_RANGE.end());
            }
            if let Some(x) = shiny {
                c.shiny = x;
            }
            if let Some(x) = grain {
                c.grain = x;
            }
            if let Some(x) = motion {
                c.motion = x;
            }
            if let Some(x) = tone {
                c.tone = x;
            }
            if let Some(x) = fps {
                c.anim.fps = x.clamp(ANIM_FPS_RANGE.0, ANIM_FPS_RANGE.1);
            }
            if !c.set_locked && (normal.is_some() || roughness.is_some() || ao.is_some() || height.is_some() || metal.is_some() || arm.is_some() || normal_gl.is_some()) {
                let set = c.set.get_or_insert_with(Default::default);
                if let Some(p) = normal {
                    if let (Some(path), None) = (&p, normal_gl) {
                        set.normal_gl = texset::is_normal_gl(path);
                    }
                    set.normal = p;
                }
                if let Some(p) = roughness {
                    set.roughness = p;
                }
                if let Some(p) = ao {
                    set.ao = p;
                }
                if let Some(p) = height {
                    set.height = p;
                }
                if let Some(p) = metal {
                    set.metal = p;
                }
                if let Some(p) = arm {
                    set.arm = p;
                }
                if let Some(gl) = normal_gl {
                    set.normal_gl = gl;
                }
                if c.set.as_ref().is_some_and(|m| m.is_empty()) {
                    c.set = None;
                }
                c.refresh_set_note();
            }
            c.error = None;
            drop(s);
            Ok(state_json())
        }
        AssetsReq::Create { id } => create(world, id),
        AssetsReq::EditOwn { material } => edit_own(&material),
        AssetsReq::CopyStock { material } => copy_stock(world, &material),
        AssetsReq::PackWorkshop { on } => {
            let label = if on { "Вложить модели мастерской" } else { "Не вкладывать модели мастерской" };
            crate::editor::apply_world_key_stroke(world, label, workshop::KEY, (!on).then(|| "0".to_string()), None)?;
            refresh_usage(world, true);
            Ok(state_json())
        }
        AssetsReq::Cancel { id } => {
            let mut s = shared();
            match id {
                Some(id) => s.cards.retain(|c| c.id != id),
                None => {
                    s.cards.pop_front();
                }
            }
            drop(s);
            Ok(state_json())
        }
        AssetsReq::Remove { rel, root: expected_root } => {
            let vfs = world.get_resource::<crate::assets::Lib>().map(|l| l.vfs.clone()).ok_or("Сначала откройте карту")?;
            let vfs_root = vfs.project_root().ok_or("нет папки ресурсов")?;
            if let Some(proj_dir) = world.get_resource::<ProjectState>().and_then(|p| p.cur.as_ref()).map(|l| l.content_dir()) {
                if !same_path(&vfs_root, &proj_dir) {
                    return Err("проект изменился — удаление отменено".into());
                }
            }
            if let Some(want) = expected_root.as_deref() {
                if !same_path(&vfs_root, want) {
                    return Err("проект изменился — удаление отменено".into());
                }
            }
            if !vfs.is_project(&rel) {
                return Err("такого ресурса в папке проекта нет".into());
            }
            refresh_usage(world, true);
            let (root, e, used) = {
                let s = shared();
                let root = s.root.clone().ok_or("нет папки ресурсов")?;
                if !same_path(&vfs_root, &root) {
                    return Err("проект изменился — удаление отменено".into());
                }
                let e = s.entries.iter().find(|e| e.rel == rel).cloned().ok_or("такого ресурса в папке нет")?;
                (root, e, s.usage.used.contains_key(&rel))
            };
            if used {
                return Err("Этот ресурс стоит на карте — сначала уберите его оттуда".into());
            }
            let entries = shared().entries.clone();
            let extra_roots: Vec<PathBuf> = library::packs().into_iter().map(|p| p.dir).collect();
            let keep = keep_on_remove(&root, &extra_roots, &entries, &e);
            if e.kind == Kind::Material {
                let planned: BTreeSet<String> = e.files.iter().filter(|f| !keep.contains(*f)).cloned().collect();
                check_project_material_unused_in_saved_active_map(world, &vfs, &e, &planned)?;
                check_project_material_unused_in_other_maps(world, &vfs, &root, &e, &planned)?;
            }
            let mut removed_vtfs = Vec::new();
            for f in e.files.iter().filter(|f| !keep.contains(*f)) {
                let p = root.join(f);
                std::fs::remove_file(&p).map_err(|er| format!("{}: {er}", p.display()))?;
                if f.ends_with(".vtf") {
                    removed_vtfs.push(f.clone());
                }
            }
            rescan(world);
            if e.kind == Kind::Material {
                if !removed_vtfs.is_empty() {
                    if let Some(mut lib) = world.get_resource_mut::<crate::assets::Lib>() {
                        lib.invalidate_tex_files(&removed_vtfs);
                    }
                }
                let still_in_vfs = vfs.exists(&e.rel);
                if still_in_vfs {
                    redraw_material(world, &e.name);
                }
                crate::faces::on_material_removed(world, &e.name, still_in_vfs);
            }
            Ok(state_json())
        }
        AssetsReq::ArchiveMine { material, archived } => {
            let vfs = world.get_resource::<crate::assets::Lib>().map(|l| l.vfs.clone()).ok_or("Сначала откройте карту")?;
            let m = library::mine_material_key(&material).ok_or("некорректное имя материала")?;
            let rel = format!("materials/{m}.vmt");
            if vfs.library_pack(&rel).as_ref().map(|(id, _)| id.as_str()) != Some(library::MINE) {
                return Err("убрать из каталога можно только материал из «Моих текстур»".into());
            }
            let changed = library::set_mine_archived(&m, archived)?;
            if archived {
                crate::faces::on_material_archived(world, &m);
            }
            if changed {
                if let Some(mut a) = world.get_resource_mut::<Actions>() {
                    a.last_ui = Some(if archived {
                        "Материал убран из каталога — на картах ничего не изменится".into()
                    } else {
                        "Материал возвращён в каталог".into()
                    });
                }
            }
            Ok(json!({"material": m, "archived": archived, "changed": changed}))
        }
        AssetsReq::DeleteMine { material } => delete_mine(world, &material),
        AssetsReq::Reveal { rel } => {
            let root = shared().root.clone().ok_or("нет папки ресурсов")?;
            std::fs::create_dir_all(&root).map_err(|e| format!("{}: {e}", root.display()))?;
            let p = rel.map(|r| root.join(r)).filter(|p| p.exists()).unwrap_or(root);
            reveal(world, &p);
            Ok(json!({"revealed": p.display().to_string()}))
        }
        AssetsReq::Pick => {
            if shared().dialog_open {
                return Ok(json!({"dialog": "open"}));
            }
            shared().dialog_open = true;
            crate::bg::spawn(move || {
                let r = rfd::FileDialog::new()
                    .set_title(crate::lang::tr("Добавить в ресурсы проекта"))
                    .add_filter(crate::lang::tr("Картинки, модели, материалы, звуки"), &["png", "jpg", "jpeg", "tga", "bmp", "mdl", "vmt", "vtf", "wav", "mp3", "ogg"])
                    .pick_files();
                *PICKED.lock().unwrap() = Some(r.unwrap_or_default());
            });
            Ok(json!({"dialog": "open"}))
        }
        AssetsReq::PickResult { paths } => {
            *PICKED.lock().unwrap() = Some(paths);
            Ok(json!({"queued": true}))
        }
        AssetsReq::Packs => {
            refresh_usage(world, true);
            Ok(packs_json())
        }
        AssetsReq::PacksWindow { open } => {
            shared().packs_open = open;
            Ok(packs_json())
        }
        AssetsReq::PackAdd { paths } => {
            if shared().lib_busy.is_some() {
                return Err("Набор ещё добавляется — подождите".into());
            }
            start_add(paths);
            Ok(packs_json())
        }
        AssetsReq::PackPick { folder } => {
            if shared().dialog_open {
                return Ok(json!({"dialog": "open"}));
            }
            shared().dialog_open = true;
            crate::bg::spawn(move || {
                let d = rfd::FileDialog::new().set_title(crate::lang::tr("Добавить набор"));
                let r = if folder {
                    d.pick_folder().map(|p| vec![p])
                } else {
                    d.add_filter(crate::lang::tr("Наборы: аддон .gma, пакет .vpk, архив .zip"), &["gma", "vpk", "zip"]).pick_files()
                };
                *PICKED_PACKS.lock().unwrap() = Some(r.unwrap_or_default());
            });
            Ok(json!({"dialog": "open"}))
        }
        AssetsReq::PackOn { id, on } => {
            if shared().lib_busy.is_some() {
                return Err("Ещё идёт работа с наборами — подождите".into());
            }
            library::set_on(&id, on)?;
            remount(world);
            refresh_usage(world, true);
            Ok(packs_json())
        }
        AssetsReq::PackRename { id, name } => {
            if shared().lib_busy.is_some() {
                return Err("Ещё идёт работа с наборами — подождите".into());
            }
            library::rename(&id, &name)?;
            remount(world);
            Ok(packs_json())
        }
        AssetsReq::PackRemove { id, force } => {
            if shared().lib_busy.is_some() {
                return Err("Ещё идёт работа с наборами — подождите".into());
            }
            refresh_usage(world, true);
            // a switched-off pack's things are counted among the missing ones, not the used
            let things = {
                let s = shared();
                s.usage.packs.iter().chain(s.usage.off.iter()).filter(|(p, _, _)| *p == id).map(|(_, _, ids)| ids.len()).sum::<usize>()
            };
            if things > 0 && !force {
                return Err(format!("Этот набор использует {} на открытой карте — без него они пропадут из игры", crate::names::count(things, "вещь", "вещи", "вещей")));
            }
            library::remove(&id)?;
            remount(world);
            refresh_usage(world, true);
            Ok(packs_json())
        }
        AssetsReq::PackExport { id, path } => {
            let p = library::get(&id).ok_or("такого набора нет")?;
            match path {
                Some(to) => start_export(&id, to),
                None => {
                    if shared().dialog_open {
                        return Ok(json!({"dialog": "open"}));
                    }
                    shared().dialog_open = true;
                    let name = format!("{}.zip", import::slug(&p.m.name));
                    crate::bg::spawn(move || {
                        let r = rfd::FileDialog::new().set_title(crate::lang::tr("Выгрузить набор одним файлом")).set_file_name(&name).add_filter(crate::lang::tr("Архив zip"), &["zip"]).save_file();
                        *PICKED_EXPORT.lock().unwrap() = Some((id, r));
                    });
                }
            }
            Ok(packs_json())
        }
        AssetsReq::ShareMap { path, whole_mine } => {
            if shared().lib_busy.is_some() {
                return Err("Ещё идёт работа с наборами — подождите".into());
            }
            match path {
                Some(to) => start_share(world, whole_mine, to)?,
                None => {
                    if shared().dialog_open {
                        return Ok(json!({"dialog": "open"}));
                    }
                    let stem = world.get_resource::<Editor>().and_then(|e| e.doc.path.file_stem().map(|s| s.to_string_lossy().to_string())).ok_or("Сначала откройте карту")?;
                    shared().dialog_open = true;
                    shared().share_whole = whole_mine;
                    // a hidden test window shows no dialog: `share_result` answers for it
                    if window_hidden(world) {
                        return Ok(json!({"dialog": "waiting"}));
                    }
                    crate::bg::spawn(move || {
                        let r = rfd::FileDialog::new().set_title(crate::lang::tr("Отдать карту товарищу: куда положить файл")).set_file_name(format!("{stem}.zip")).add_filter(crate::lang::tr("Архив zip"), &["zip"]).save_file();
                        *PICKED_SHARE.lock().unwrap() = Some((whole_mine, r));
                    });
                }
            }
            Ok(packs_json())
        }
        AssetsReq::PastePicture { png, sticker, or_paste } => paste_picture(world, png, sticker, or_paste),
        AssetsReq::ShareResult { path } => {
            let whole = shared().share_whole;
            *PICKED_SHARE.lock().unwrap() = Some((whole, path));
            Ok(json!({"queued": true}))
        }
        AssetsReq::Receive { path } => {
            if shared().lib_busy.is_some() {
                return Err("Ещё идёт работа с наборами — подождите".into());
            }
            start_receive(path);
            Ok(packs_json())
        }
        AssetsReq::PackReveal { id } => {
            let root = library::root();
            std::fs::create_dir_all(&root).map_err(|e| format!("{}: {e}", root.display()))?;
            let p = id.and_then(|i| library::get(&i)).map(|p| p.dir).unwrap_or(root);
            reveal(world, &p);
            Ok(json!({"revealed": p.display().to_string()}))
        }
        AssetsReq::PackRoot { path } => {
            if shared().lib_busy.is_some() {
                return Err("Ещё идёт работа с наборами — подождите".into());
            }
            if let Some(p) = &path {
                if let Some(why) = library::root_refused(p) {
                    return Err(why);
                }
                std::fs::create_dir_all(p).map_err(|e| format!("{}: {e}", p.display()))?;
            }
            if let Some(mut s) = world.get_resource_mut::<crate::settings::Settings>() {
                s.library_dir = path.as_ref().map(|p| p.display().to_string()).unwrap_or_default();
                if let Err(e) = s.save() {
                    crate::wlog!("наборы: {e}");
                }
            }
            library::choose_root(path);
            remount(world);
            Ok(packs_json())
        }
        AssetsReq::PickPicture => {
            if shared().dialog_open {
                return Ok(json!({"dialog": "open"}));
            }
            shared().dialog_open = true;
            crate::bg::spawn(move || {
                let r = rfd::FileDialog::new().set_title(crate::lang::tr("Своя текстура из картинки")).add_filter(crate::lang::tr("Картинки"), &["png", "jpg", "jpeg", "tga", "bmp"]).pick_files();
                *PICKED.lock().unwrap() = Some(r.unwrap_or_default());
            });
            Ok(json!({"dialog": "open"}))
        }
        AssetsReq::Windows { take } => {
            let made = starter_windows(world)?;
            if take {
                if let (Some(first), Some(mut u)) = (made.first(), world.get_resource_mut::<crate::ui::UiState>()) {
                    u.decal.material = first.0.clone();
                    u.decal.shelf = true;
                    u.tool = crate::ui::Tool::Decal;
                }
                world.resource_mut::<Actions>().last_ui = Some(crate::cmds::fill("Окно-картинка: нажмите {mouse:left} по стене, куда поставить окно; не отпуская, потяните — так задаётся размер"));
            }
            Ok(json!({"windows": made.iter().map(|(m, t, lit)| json!({"material": m, "title": t, "lit": lit})).collect::<Vec<_>>()}))
        }
    }
}

/// The «Окна» shelf's materials (drawn once into «Мои текстуры»): material, title, lit.
pub fn starter_windows(world: &mut World) -> Result<Vec<(String, &'static str, bool)>, String> {
    let (pack, folder) = library::ensure_mine()?;
    let made = windows::ensure(&pack.dir, &folder)?;
    let fresh = made.iter().any(|(m, k)| library::note_of(m).is_none_or(|n| n.title != k.title));
    if fresh {
        for (m, k) in &made {
            library::set_texture(&pack.id, m, library::TexNote { title: k.title.into(), fit: false, ..Default::default() })?;
        }
        library::recount(&pack.id)?;
        remount(world);
    }
    Ok(made.into_iter().map(|(m, k)| (m, k.title, k.lit)).collect())
}

/// The plain paints (drawn once into «Мои текстуры»): material, title.
pub fn starter_colors(world: &mut World) -> Result<Vec<(String, &'static str)>, String> {
    let (pack, folder) = library::ensure_mine()?;
    let made = colors::ensure(&pack.dir, &folder)?;
    let fresh = made.iter().any(|(m, p)| library::note_of(m).is_none_or(|n| n.title != p.title));
    if fresh {
        for (m, p) in &made {
            library::set_texture(&pack.id, m, library::TexNote { title: p.title.into(), fit: false, ..Default::default() })?;
        }
        library::recount(&pack.id)?;
        remount(world);
    }
    Ok(made.into_iter().map(|(m, p)| (m, p.title)).collect())
}

/// A colour picked by hand, made into «Мои текстуры» on first use; its material.
pub fn own_color(world: &mut World, rgb: [u8; 3]) -> Result<String, String> {
    let (pack, folder) = library::ensure_mine()?;
    let m = colors::ensure_own(&pack.dir, &folder, rgb)?;
    if library::note_of(&m).is_none() {
        let title = format!("Цвет #{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2]);
        library::set_texture(&pack.id, &m, library::TexNote { title, fit: false, ..Default::default() })?;
        library::recount(&pack.id)?;
        remount(world);
    }
    Ok(m)
}

pub fn packs_json() -> Value {
    let s = shared();
    let used: BTreeMap<&str, usize> = s.usage.packs.iter().map(|(id, _, ids)| (id.as_str(), ids.len())).collect();
    let packs: Vec<Value> = library::packs()
        .iter()
        .map(|p| {
            json!({"id": p.id, "name": p.m.name, "uid": p.m.uid, "on": p.m.on, "source": p.m.source, "added": p.m.added, "models": p.m.models,
                "materials": p.m.materials, "sounds": p.m.sounds, "bytes": p.m.bytes, "dir": p.dir.display().to_string(), "used": used.get(p.id.as_str()).copied().unwrap_or(0)})
        })
        .collect();
    json!({
        "root": library::root().display().to_string(),
        "packs": packs,
        "busy": s.lib_busy,
        "last": s.lib_last.as_ref().map(|r| match r { Ok(t) => json!({"ok": t}), Err(e) => json!({"error": e}) }),
        "needs": s.needs,
        "off": s.usage.off.iter().map(|(id, name, ids)| json!({"id": id, "name": name, "things": ids.len()})).collect::<Vec<_>>(),
        "open": s.packs_open,
    })
}

/// Files of `removing` that must stay on disk because another resource or material (in `root` or any
/// library pack in `extra_roots`, under any key, inside `Proxies`, or inside a hidden companion `.vmt`)
/// still references them.
fn keep_on_remove(root: &Path, extra_roots: &[PathBuf], entries: &[Entry], removing: &Entry) -> BTreeSet<String> {
    fn walk_vmts(dir: &Path, out: &mut Vec<PathBuf>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        let mut paths: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        paths.sort();
        for p in paths {
            if p.is_dir() {
                walk_vmts(&p, out);
            } else if import::ext_of(&p) == "vmt" {
                out.push(p);
            }
        }
    }

    let mut keep: BTreeSet<String> = BTreeSet::new();
    for o in entries.iter().filter(|o| o.rel != removing.rel) {
        keep.extend(o.files.iter().cloned());
    }

    let mut roots: Vec<(bool, PathBuf)> = Vec::new();
    let mut seen_roots: Vec<PathBuf> = Vec::new();
    let mut push_root = |is_root: bool, r: PathBuf| {
        let key = std::fs::canonicalize(&r).unwrap_or_else(|_| r.clone());
        if !seen_roots.contains(&key) {
            seen_roots.push(key);
            roots.push((is_root, r));
        }
    };
    push_root(true, root.to_path_buf());
    for r in extra_roots {
        push_root(false, r.clone());
    }

    let mut vmts: Vec<(bool, PathBuf, String, String)> = Vec::new();
    for (is_root, r_root) in &roots {
        let mat_dir = r_root.join("materials");
        if !mat_dir.is_dir() {
            continue;
        }
        let mut files = Vec::new();
        walk_vmts(&mat_dir, &mut files);
        for f in files {
            let Ok(sub) = f.strip_prefix(&mat_dir) else { continue };
            let rel = format!("materials/{}", normalize(&sub.to_string_lossy()));
            if let Ok(text) = std::fs::read_to_string(&f) {
                vmts.push((*is_root, r_root.clone(), rel, text));
            }
        }
    }

    let removing_set: BTreeSet<&str> = removing.files.iter().map(String::as_str).collect();
    for (is_root, _, rel, text) in &vmts {
        if *is_root && removing_set.contains(rel.as_str()) {
            continue;
        }
        for m in import::vmt_materials(text) {
            let m_rel = format!("materials/{m}.vmt");
            if removing_set.contains(m_rel.as_str()) {
                keep.insert(m_rel);
            }
        }
        if let Some(inc) = import::vmt_pack_refs(text, |_| false, |_| false).include {
            let m_rel = format!("materials/{inc}.vmt");
            if removing_set.contains(m_rel.as_str()) {
                keep.insert(m_rel);
            }
        }
    }

    for (is_root, r_root, rel, text) in &vmts {
        if *is_root && removing_set.contains(rel.as_str()) && !keep.contains(rel) {
            continue;
        }
        let has = |r: &str| r_root.join(r).is_file() || root.join(r).is_file();
        for t in import::vmt_pack_refs(text, has, has).all_tex() {
            keep.insert(format!("materials/{t}.vtf"));
        }
    }
    keep
}

fn map_display_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "карта".into())
}

fn doc_uses_planned_material(vfs: &Vfs, doc: &crate::doc::Doc, e: &Entry, planned: &BTreeSet<String>) -> bool {
    if planned.is_empty() {
        return false;
    }
    let r = refs(doc);
    if planned.contains(&e.rel) && r.materials.contains_key(&e.name) {
        return true;
    }
    let mut needed = BTreeSet::new();
    for m in r.materials.keys() {
        if m.starts_with("tools/") || m.is_empty() {
            continue;
        }
        if vfs.exists(&format!("materials/{m}.vmt")) {
            material_files(vfs, m, &mut needed, 0);
        }
    }
    for m in r.models.keys() {
        if vfs.exists(m) {
            model_files(vfs, m, &mut needed);
        }
    }
    planned.iter().any(|f| needed.contains(f))
}

/// Read-only guard for `AssetsReq::Remove` on `Kind::Material`: when the active local VMF has unsaved edits,
/// refuses deletion before any filesystem mutation if its last saved file on disk still uses any planned-to-be-deleted
/// file or exists on disk but cannot be read/parsed.
fn check_project_material_unused_in_saved_active_map(
    world: &World,
    vfs: &Vfs,
    e: &Entry,
    planned: &BTreeSet<String>,
) -> Result<(), String> {
    if planned.is_empty() || crate::collab::client::shared() {
        return Ok(());
    }
    let Some(ed) = world.get_resource::<Editor>() else {
        return Ok(());
    };
    if !ed.doc.is_dirty() {
        return Ok(());
    }
    let path = &ed.doc.path;
    if path.as_os_str().is_empty() || crate::collab::client::is_server_cache_path(path) {
        return Ok(());
    }
    if crate::tabs::list()
        .into_iter()
        .any(|tab| tab.shared_map.is_some() && !tab.path.as_os_str().is_empty() && same_path(&tab.path, path))
    {
        return Ok(());
    }
    let name = map_display_name(path);
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(err) => {
            crate::wlog!("ресурсы: не удалось прочитать карту {}: {err}", path.display());
            return Err(format!("Не удалось проверить карту «{name}» — удаление отменено"));
        }
    };
    let saved_doc = match crate::doc::Doc::from_text(path.clone(), text) {
        Ok(d) => d,
        Err(err) => {
            crate::wlog!("ресурсы: не удалось разобрать карту {}: {err}", path.display());
            return Err(format!("Не удалось проверить карту «{name}» — удаление отменено"));
        }
    };
    if doc_uses_planned_material(vfs, &saved_doc, e, planned) {
        return Err(format!(
            "Материал ещё используется в сохранённой версии карты «{name}». Сначала сохраните изменения, убирающие его последнее использование"
        ));
    }
    Ok(())
}

/// Read-only guard for `AssetsReq::Remove` on `Kind::Material`: refuses deletion before any filesystem mutation
/// if any known local VMF sharing this exact project content folder (open/parked tabs, maps registered in the
/// active project, or immediate `.vmf` siblings of the active map) still uses any planned-to-be-deleted file or
/// cannot be read/parsed/verified.
fn check_project_material_unused_in_other_maps(
    world: &World,
    vfs: &Vfs,
    root: &Path,
    e: &Entry,
    planned: &BTreeSet<String>,
) -> Result<(), String> {
    if planned.is_empty() {
        return Ok(());
    }
    let active_map = world.get_resource::<Editor>().map(|ed| ed.doc.path.clone());
    let fallback_paths;
    let app_paths = match world.get_resource::<crate::AppPaths>() {
        Some(p) => &p.0,
        None => {
            fallback_paths = crate::scene::default_paths();
            &fallback_paths
        }
    };

    struct Candidate {
        path: PathBuf,
        parked: bool,
        from_tab: bool,
        from_sibling: bool,
    }

    let mut candidates: BTreeMap<String, Candidate> = BTreeMap::new();
    let mut register = |path: PathBuf, parked: bool, from_tab: bool, from_sibling: bool| {
        if path.as_os_str().is_empty() {
            return;
        }
        if active_map.as_deref().is_some_and(|cur| same_path(cur, &path)) {
            return;
        }
        let key = path_key(&path);
        candidates
            .entry(key)
            .and_modify(|c| {
                c.parked |= parked;
                c.from_tab |= from_tab;
                c.from_sibling |= from_sibling;
            })
            .or_insert(Candidate { path, parked, from_tab, from_sibling });
    };

    for tab in crate::tabs::list() {
        if tab.shared_map.is_some() || crate::collab::client::is_server_cache_path(&tab.path) {
            continue;
        }
        register(tab.path, tab.parked, true, false);
    }

    let located_proj = world
        .get_resource::<ProjectState>()
        .and_then(|p| p.cur.clone())
        .or_else(|| {
            active_map
                .as_deref()
                .map(|m| crate::app::project::locate(app_paths, m))
                .filter(|l| same_path(&l.content_dir(), root))
        });
    if let Some(proj) = &located_proj {
        for key in proj.proj.maps.keys() {
            if key.trim().is_empty() {
                continue;
            }
            register(proj.abs(key), false, false, false);
        }
    }

    if let Some(dir) = active_map.as_deref().and_then(Path::parent).filter(|d| !d.as_os_str().is_empty()) {
        if dir.is_dir() {
            match std::fs::read_dir(dir) {
                Ok(rd) => {
                    for item in rd {
                        match item {
                            Ok(ent) => {
                                let p = ent.path();
                                if p.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("vmf")) {
                                    register(p, false, false, true);
                                }
                            }
                            Err(err) => {
                                crate::wlog!("ресурсы: не удалось прочитать папку карты {}: {err}", dir.display());
                                return Err("Не удалось проверить соседние карты проекта — удаление отменено".into());
                            }
                        }
                    }
                }
                Err(err) => {
                    crate::wlog!("ресурсы: не удалось прочитать папку карты {}: {err}", dir.display());
                    return Err("Не удалось проверить соседние карты проекта — удаление отменено".into());
                }
            }
        }
    }

    for cand in candidates.values() {
        let cand_root = crate::app::project::locate(app_paths, &cand.path).content_dir();
        if !same_path(&cand_root, root) {
            continue;
        }
        let name = map_display_name(&cand.path);
        let text = match std::fs::read_to_string(&cand.path) {
            Ok(t) => t,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound && !cand.from_tab && !cand.parked && !cand.from_sibling => {
                continue;
            }
            Err(err) => {
                crate::wlog!("ресурсы: не удалось прочитать карту {}: {err}", cand.path.display());
                return Err(format!("Не удалось проверить карту «{name}» — удаление отменено"));
            }
        };
        let base_doc = match crate::doc::Doc::from_text(cand.path.clone(), text) {
            Ok(d) => d,
            Err(err) => {
                crate::wlog!("ресурсы: не удалось разобрать карту {}: {err}", cand.path.display());
                return Err(format!("Не удалось проверить карту «{name}» — удаление отменено"));
            }
        };
        if doc_uses_planned_material(vfs, &base_doc, e, planned) {
            return Err(format!("Материал используется в карте «{name}». Сначала уберите его оттуда"));
        }
        if cand.parked {
            let parked_path = crate::tabs::parked_file(&cand.path);
            match crate::crashcopy::load(&parked_path, &base_doc) {
                crate::crashcopy::Kept::Same(parked_doc, _) => {
                    if doc_uses_planned_material(vfs, &parked_doc, e, planned) {
                        return Err(format!(
                            "Материал используется в карте «{name}» (в несохранённых правках вкладки). Сначала уберите его оттуда"
                        ));
                    }
                }
                crate::crashcopy::Kept::Other { .. } | crate::crashcopy::Kept::Unreadable => {
                    crate::wlog!("ресурсы: не удалось проверить отложенные правки карты {}", cand.path.display());
                    return Err(format!("Не удалось проверить отложенные правки карты «{name}» — удаление отменено"));
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_face_line_is_read_whatever_its_spacing_and_case() {
        assert_eq!(vmf_pair("\t\t\t\"material\" \"MyTex/Plain\""), Some(("material", "MyTex/Plain")));
        assert_eq!(vmf_pair("\"Material\"\t\"a/b\"  // note"), Some(("Material", "a/b")));
        assert_eq!(vmf_pair("\"material\" \"a/b\" extra"), None);
        assert_eq!(vmf_pair("material a/b"), None);
        assert_eq!(material_key("materials/MyTex/Plain.vmt"), material_key("mytex/plain"));
    }

    #[test]
    fn a_swap_changes_only_the_faces_of_that_material_and_keeps_the_text_around() {
        let solid = "solid\r\n{\r\n\tside\r\n\t{\r\n\t\t\"material\" \"MYTEX/PLAIN\"\r\n\t}\n\tside\n\t{\n\t\t\"Material\"  \"mytex/plain\" // top\n\t\t\"material2\" \"mytex/plain\"\n\t}\n\tside\n\t{\n\t\t\"material\" \"mytex/plain_2b\"\n\t}\n}\n";
        let out = swap_in_solid(solid, &material_key("mytex/plain"), "mytex/plain_2").unwrap();
        assert_eq!(out, solid.replacen("\"MYTEX/PLAIN\"", "\"mytex/plain_2\"", 1).replacen("\"Material\"  \"mytex/plain\" // top", "\"Material\"  \"mytex/plain_2\" // top", 1));
        assert!(swap_in_solid(solid, &material_key("other/x"), "y").is_none());
    }

    #[test]
    fn a_material_put_on_a_model_part_is_named_by_the_map() {
        let vmf = "versioninfo\n{\n}\nworld\n{\n\"id\" \"1\"\n\"classname\" \"worldspawn\"\n}\nentity\n{\n\"id\" \"7\"\n\"classname\" \"prop_static\"\n\"model\" \"models/props/crate.mdl\"\n\"rh_mat0\" \"models/props/crate_wood>mypack/planks\"\n\"rh_mat1\" \"models/props/crate_metal>mypack/planks\"\n}\n";
        let doc = crate::doc::Doc::from_text(PathBuf::from("t.vmf"), vmf.into()).unwrap();
        let r = refs(&doc);
        let (id, _) = doc.points().next().unwrap();
        assert_eq!(r.materials.get("mypack/planks"), Some(&vec![id]));
        assert!(r.models.contains_key("models/props/crate.mdl"));
    }

    fn pack(id: &str, uid: &str, on: bool) -> library::Pack {
        library::Pack { id: id.into(), dir: PathBuf::from(id), m: library::Manifest { name: id.into(), uid: uid.into(), on, ..Default::default() } }
    }

    fn old(uid: &str, paths: &[&str]) -> library::Used {
        library::Used { uid: uid.into(), name: uid.into(), things: 2, paths: paths.iter().map(|s| s.to_string()).collect() }
    }

    #[test]
    fn the_note_keeps_packs_the_map_still_names() {
        let packs = vec![pack("a", "ua", true), pack("b", "ub", true), pack("c", "uc", false)];
        let mut u = Usage::default();
        u.packs = vec![("a".into(), "a".into(), vec![1, 2])];
        u.pack_refs.insert("a".into(), ["models/a/x.mdl".to_string()].into());
        let named: BTreeSet<String> = ["models/a/x.mdl", "models/b/gone.mdl", "materials/a/old.vmt"].iter().map(|s| s.to_string()).collect();
        let notes = vec![
            // a newer copy of «b» lost the model the map still names: «b» stays
            old("ub", &["models/b/gone.mdl"]),
            // «a» is in use; a path the old note gave it and the map still names is kept with it
            old("ua", &["materials/a/old.vmt", "models/a/removed.mdl"]),
            // the things that used «c» were deleted from the map: «c» goes, though it is off here
            old("uc", &["models/c/deleted.mdl"]),
            // an old note without paths keeps a pack this computer lacks, as before
            old("ud", &[]),
            // and drops one that is here and on but no longer used
            old("ub2", &[]),
        ];
        let mut packs2 = packs.clone();
        packs2.push(pack("b2", "ub2", true));
        let used = used_packs(&packs2, &u, &named, notes);
        let got: Vec<(&str, Vec<&str>)> = used.iter().map(|x| (x.uid.as_str(), x.paths.iter().map(String::as_str).collect())).collect();
        assert_eq!(got, vec![("ua", vec!["materials/a/old.vmt", "models/a/x.mdl"]), ("ub", vec!["models/b/gone.mdl"]), ("ud", vec![])]);
        assert_eq!(used[0].things, 2);
    }

    #[test]
    fn card_request_distinguishes_omitted_clear_and_set_for_maps() {
        let req: AssetsReq = serde_json::from_str(r#"{"op":"card","normal":"a/n_gl.png","roughness":null,"ao":""}"#).unwrap();
        let AssetsReq::Card { normal, roughness, ao, height, normal_gl, .. } = req else { panic!("expected Card") };
        assert_eq!(normal, Some(Some(PathBuf::from("a/n_gl.png"))));
        assert_eq!(roughness, Some(None));
        assert_eq!(ao, Some(None));
        assert_eq!(height, None);
        assert_eq!(normal_gl, None);
    }

    #[test]
    fn group_hides_pbr_companion_vmt_and_attaches_its_textures_to_base_material() {
        let dir = std::env::temp_dir().join(format!("rh_group_pbr_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("materials/rh")).unwrap();
        let write = |rel: &str, text: &str| {
            let p = dir.join(rel);
            std::fs::write(&p, text).unwrap();
            (rel.to_string(), p)
        };
        let files = vec![
            write("materials/rh/wall.vmt", "\"LightmappedGeneric\"\r\n{\r\n\t\"$basetexture\" \"rh/wall\"\r\n\t\"$bumpmap\" \"rh/wall_normal\"\r\n\t\">=DX120\"\r\n\t{\r\n\t\t\"$fallbackmaterial\" \"rh/wall_pbr\"\r\n\t}\r\n}\r\n"),
            write("materials/rh/wall_pbr.vmt", "\"PBR_Brush\"\r\n{\r\n\t\"$basetexture\" \"rh/wall\"\r\n\t\"$bumpmap\" \"rh/wall_normalh\"\r\n\t\"$mraotexture\" \"rh/wall_mrao\"\r\n\t\"$envmap\" \"env_cubemap\"\r\n\t\"$surfaceprop\" \"rock\"\r\n\t\"$parallax\" \"1\"\r\n\t\"$parallaxdepth\" \"0.03\"\r\n\t\"$parallaxcenter\" \"0.5\"\r\n}\r\n"),
            write("materials/rh/wall.vtf", "c"),
            write("materials/rh/wall_normal.vtf", "n"),
            write("materials/rh/wall_normalh.vtf", "nh"),
            write("materials/rh/wall_mrao.vtf", "m"),
        ];
        let entries = group(&files);
        assert_eq!(entries.len(), 1, "{entries:?}");
        assert_eq!(entries[0].name, "rh/wall");
        for f in ["materials/rh/wall.vmt", "materials/rh/wall.vtf", "materials/rh/wall_normal.vtf", "materials/rh/wall_pbr.vmt", "materials/rh/wall_normalh.vtf", "materials/rh/wall_mrao.vtf"] {
            assert!(entries[0].files.contains(&f.to_string()), "{f} in {:?}", entries[0].files);
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn group_keeps_handwritten_pbr_visible_and_does_not_claim_loose_anykey_textures() {
        let dir = std::env::temp_dir().join(format!("rh_group_hand_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("materials/rh")).unwrap();
        let write = |rel: &str, text: &str| {
            let p = dir.join(rel);
            std::fs::write(&p, text).unwrap();
            (rel.to_string(), p)
        };
        let files = vec![
            // hand-written companion with an extra key ($emissiontexture): must stay visible and separate
            write("materials/rh/hand.vmt", "\"LightmappedGeneric\"\r\n{\r\n\t\"$basetexture\" \"rh/hand\"\r\n\t\"$weirdkey\" \"rh/loose\"\r\n\t\">=DX120\"\r\n\t{\r\n\t\t\"$fallbackmaterial\" \"rh/hand_pbr\"\r\n\t}\r\n}\r\n"),
            write("materials/rh/hand_pbr.vmt", "\"PBR_Brush\"\r\n{\r\n\t\"$basetexture\" \"rh/hand\"\r\n\t\"$mraotexture\" \"rh/hand_mrao\"\r\n\t\"$emissiontexture\" \"rh/hand_emit\"\r\n}\r\n"),
            // top-level $fallbackmaterial (not inside a DX block): companion must stay visible
            write("materials/rh/top.vmt", "\"LightmappedGeneric\"\r\n{\r\n\t\"$basetexture\" \"rh/hand\"\r\n\t\"$fallbackmaterial\" \"rh/top_pbr\"\r\n}\r\n"),
            write("materials/rh/top_pbr.vmt", "\"PBR_Brush\"\r\n{\r\n\t\"$basetexture\" \"rh/hand\"\r\n\t\"$mraotexture\" \"rh/hand_mrao\"\r\n}\r\n"),
            write("materials/rh/hand.vtf", "c"),
            write("materials/rh/hand_mrao.vtf", "m"),
            write("materials/rh/hand_emit.vtf", "e"),
            write("materials/rh/loose.vtf", "l"),
        ];
        let entries = group(&files);
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        assert!(names.contains(&"rh/hand") && names.contains(&"rh/hand_pbr"), "hand-written _pbr stays visible: {names:?}");
        assert!(names.contains(&"rh/top") && names.contains(&"rh/top_pbr"), "non-DX fallback _pbr stays visible: {names:?}");
        let hand = entries.iter().find(|e| e.name == "rh/hand").unwrap();
        assert!(!hand.files.contains(&"materials/rh/hand_pbr.vmt".to_string()), "not grouped for removal: {:?}", hand.files);
        assert!(!hand.files.contains(&"materials/rh/loose.vtf".to_string()), "loose any-key texture not claimed for removal: {:?}", hand.files);
        assert!(entries.iter().any(|e| e.kind == Kind::Texture && e.name == "rh/loose"), "loose texture remains its own entry: {entries:?}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn group_does_not_claim_unknown_key_with_mrao_suffix_and_material_files_packs_proxy_vtf() {
        let dir = std::env::temp_dir().join(format!("rh_group_proxy_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("materials/rh")).unwrap();
        let write = |rel: &str, text: &str| {
            let p = dir.join(rel);
            std::fs::write(&p, text).unwrap();
            (rel.to_string(), p)
        };
        let files = vec![
            write(
                "materials/rh/wall.vmt",
                "\"LightmappedGeneric\"\r\n{\r\n\t\"$basetexture\" \"rh/wall\"\r\n\t\"$shaderlabel\" \"rh/wall_mrao\"\r\n\t\"Proxies\"\r\n\t{\r\n\t\t\"CustomProxy\"\r\n\t\t{\r\n\t\t\t\"tex\" \"rh/proxy_tex\"\r\n\t\t}\r\n\t}\r\n}\r\n",
            ),
            write("materials/rh/wall.vtf", "c"),
            write("materials/rh/wall_mrao.vtf", "foreign"),
            write("materials/rh/proxy_tex.vtf", "proxy"),
        ];
        let entries = group(&files);
        let wall = entries.iter().find(|e| e.name == "rh/wall").unwrap();
        assert!(!wall.files.contains(&"materials/rh/wall_mrao.vtf".to_string()), "unknown key must not claim _mrao: {:?}", wall.files);
        assert!(entries.iter().any(|e| e.kind == Kind::Texture && e.name == "rh/wall_mrao"));

        let vfs = Vfs::build(&[]);
        vfs.set_project(Some(dir.clone()));
        let mut packed = BTreeSet::new();
        material_files(&vfs, "rh/wall", &mut packed, 0);
        assert!(packed.contains("materials/rh/proxy_tex.vtf"), "own proxy .vtf must be packed: {packed:?}");
        assert!(packed.contains("materials/rh/wall_mrao.vtf"), "any-key existing .vtf still packed: {packed:?}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn remove_keeps_vtf_referenced_by_hidden_companion_of_another_material() {
        let dir = std::env::temp_dir().join(format!("rh_remove_hidden_pbr_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let proj = dir.join("proj");
        let pack = dir.join("pack");
        std::fs::create_dir_all(proj.join("materials/walls")).unwrap();
        std::fs::create_dir_all(pack.join("materials/walls")).unwrap();
        let write = |base: &Path, rel: &str, text: &str| {
            let p = base.join(rel);
            std::fs::write(&p, text).unwrap();
            (rel.to_string(), p)
        };
        // Project has unused A referencing walls/b_mrao and walls/proxy_shared; unused B in project references
        // walls/proxy_shared only inside Proxies (not in B's grouped files); Pack has B2 with a hidden own
        // companion referencing walls/b_mrao.
        let files = vec![
            write(&proj, "materials/walls/a.vmt", "\"LightmappedGeneric\"\r\n{\r\n\t\"$basetexture\" \"walls/b_mrao\"\r\n\t\"$bumpmap\" \"walls/proxy_shared\"\r\n}\r\n"),
            write(
                &proj,
                "materials/walls/b.vmt",
                "\"LightmappedGeneric\"\r\n{\r\n\t\"$basetexture\" \"walls/b\"\r\n\t\"Proxies\"\r\n\t{\r\n\t\t\"CustomProxy\"\r\n\t\t{\r\n\t\t\t\"mask\" \"walls/proxy_shared\"\r\n\t\t}\r\n\t}\r\n}\r\n",
            ),
            write(&proj, "materials/walls/b.vtf", "b"),
            write(&proj, "materials/walls/b_mrao.vtf", "shared_mrao"),
            write(&proj, "materials/walls/proxy_shared.vtf", "shared_proxy"),
        ];
        write(
            &pack,
            "materials/walls/b.vmt",
            "\"LightmappedGeneric\"\r\n{\r\n\t\"$basetexture\" \"walls/b\"\r\n\t\"$bumpmap\" \"walls/b_normal\"\r\n\t\">=DX120\"\r\n\t{\r\n\t\t\"$fallbackmaterial\" \"walls/b_pbr\"\r\n\t}\r\n}\r\n",
        );
        write(
            &pack,
            "materials/walls/b_pbr.vmt",
            "\"PBR_Brush\"\r\n{\r\n\t\"$basetexture\" \"walls/b\"\r\n\t\"$bumpmap\" \"walls/b_normal\"\r\n\t\"$mraotexture\" \"walls/b_mrao\"\r\n\t\"$envmap\" \"env_cubemap\"\r\n\t\"$surfaceprop\" \"rock\"\r\n}\r\n",
        );
        let entries = group(&files);
        let a = entries.iter().find(|e| e.name == "walls/a").unwrap().clone();
        assert!(a.files.contains(&"materials/walls/b_mrao.vtf".to_string()));
        assert!(a.files.contains(&"materials/walls/proxy_shared.vtf".to_string()));
        let keep = keep_on_remove(&proj, &[pack], &entries, &a);
        assert!(keep.contains("materials/walls/b_mrao.vtf"), "VTF used by hidden companion in another pack stays: {keep:?}");
        assert!(keep.contains("materials/walls/proxy_shared.vtf"), "VTF used inside Proxies stays: {keep:?}");
        for f in a.files.iter().filter(|f| !keep.contains(*f)) {
            std::fs::remove_file(proj.join(f)).unwrap();
        }
        assert!(!proj.join("materials/walls/a.vmt").exists());
        assert_eq!(std::fs::read(proj.join("materials/walls/b_mrao.vtf")).unwrap(), b"shared_mrao");
        assert_eq!(std::fs::read(proj.join("materials/walls/proxy_shared.vtf")).unwrap(), b"shared_proxy");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn save_recomputes_lock_from_disk_when_slots_txt_removed_after_card_opened() {
        let dir = std::env::temp_dir().join(format!("rh_live_lock_save_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let col = dir.join("col.png");
        let nor = dir.join("nor.png");
        let hgt = dir.join("hgt.png");
        let ao = dir.join("ao.png");
        image::RgbaImage::from_pixel(16, 16, image::Rgba([200, 180, 160, 255])).save(&col).unwrap();
        image::RgbaImage::from_pixel(16, 16, image::Rgba([128, 128, 255, 255])).save(&nor).unwrap();
        image::RgbaImage::from_pixel(16, 16, image::Rgba([100, 100, 100, 255])).save(&hgt).unwrap();
        image::RgbaImage::from_pixel(16, 16, image::Rgba([20, 20, 20, 255])).save(&ao).unwrap();

        let init = MaterialJob {
            image: col,
            material: "mytex_t/live_lock".into(),
            usage: Use::Wall,
            second: None,
            surface: "rock".into(),
            clear: Clear::None,
            glow: false,
            relief: None,
            shiny: false,
            grain: false,
            motion: crate::content::import::Motion::Still,
            sides: Vec::new(),
            anim: None,
            copy: None,
            set: Some(crate::content::import::TexMaps {
                normal: Some(nor),
                height: Some(hgt),
                ao: Some(ao),
                ..Default::default()
            }),
            preserve_from: None,
        };
        crate::content::import::make_material(&dir, &init).unwrap();
        assert!(!crate::content::import::set_sources_missing(&dir, "mytex_t/live_lock"));

        // Card opened while set was unlocked: caches set_locked = false and the old source map paths
        let open_image = crate::content::import::remake_source(&dir, "mytex_t/live_lock").unwrap();
        let open_set = crate::content::import::kept_set(&dir, "mytex_t/live_lock");
        let make_card = |editing: Option<String>| Card {
            id: 1,
            image: open_image.clone(),
            title: "live lock".into(),
            usage: Use::Wall,
            second: None,
            surface: "brick".into(),
            fit: false,
            clear: Clear::None,
            glow: false,
            relief: false,
            depth: crate::content::vtf::RELIEF_DEFAULT,
            shiny: false,
            grain: false,
            motion: crate::content::import::Motion::Still,
            size: Some((16, 16)),
            alpha: false,
            error: None,
            editing,
            copy_of: None,
            tone: crate::content::recolor::Tone::default(),
            note: None,
            anim: CardAnim::default(),
            sides: Vec::new(),
            set: open_set.clone(),
            set_size_note: false,
            set_locked: false,
        };
        let make_job = |material: &str| MaterialJob {
            image: open_image.clone(),
            material: material.into(),
            usage: Use::Wall,
            second: None,
            surface: "brick".into(),
            clear: Clear::None,
            glow: false,
            relief: None,
            shiny: false,
            grain: false,
            motion: crate::content::import::Motion::Still,
            sides: Vec::new(),
            anim: None,
            copy: None,
            set: open_set.clone(),
            preserve_from: None,
        };

        // Meanwhile another editor merged a newer height normal and removed slots.txt
        let before_base = std::fs::read(dir.join("materials/mytex_t/live_lock.vtf")).unwrap();
        let merged_nh = b"merged normalh vtf bytes from newer pack";
        std::fs::write(dir.join("materials/mytex_t/live_lock_normalh.vtf"), merged_nh).unwrap();
        std::fs::remove_file(dir.join(crate::content::import::set_rel("mytex_t/live_lock")).join("slots.txt")).unwrap();

        // Shared room save: card says unlocked, but save recomputes lock and carries merged bytes
        let mut room_card = make_card(None);
        let mut room_job = make_job("mytex_t/live_lock_2");
        save_material_held(&dir, &[], &mut room_card, Some("mytex_t/live_lock"), &mut room_job).unwrap();
        assert!(room_card.set_locked, "room save must mark card locked");
        assert_eq!(std::fs::read(dir.join("materials/mytex_t/live_lock_2.vtf")).unwrap(), before_base);
        assert_eq!(std::fs::read(dir.join("materials/mytex_t/live_lock_2_normalh.vtf")).unwrap(), merged_nh);
        assert!(std::fs::read_to_string(dir.join("materials/mytex_t/live_lock_2_pbr.vmt")).unwrap().contains("\"$surfaceprop\" \"brick\""));

        // Offline save: card says unlocked, but save recomputes lock and keeps merged bytes
        let mut off_card = make_card(Some("mytex_t/live_lock".into()));
        let mut off_job = make_job("mytex_t/live_lock");
        save_material_held(&dir, &[], &mut off_card, None, &mut off_job).unwrap();
        assert!(off_card.set_locked, "offline save must mark card locked");
        assert_eq!(std::fs::read(dir.join("materials/mytex_t/live_lock.vtf")).unwrap(), before_base);
        assert_eq!(std::fs::read(dir.join("materials/mytex_t/live_lock_normalh.vtf")).unwrap(), merged_nh);
        assert!(std::fs::read_to_string(dir.join("materials/mytex_t/live_lock_pbr.vmt")).unwrap().contains("\"$surfaceprop\" \"brick\""));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn ground_without_blend_keeps_surface_maps_and_opens_back_as_ground() {
        let dir = std::env::temp_dir().join(format!("rh_ground_set_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let col = dir.join("col.png");
        let nor = dir.join("nor.png");
        let ao = dir.join("ao.png");
        image::RgbaImage::from_pixel(16, 16, image::Rgba([120, 100, 70, 255])).save(&col).unwrap();
        image::RgbaImage::from_pixel(16, 16, image::Rgba([128, 128, 255, 255])).save(&nor).unwrap();
        image::RgbaImage::from_pixel(16, 16, image::Rgba([40, 40, 40, 255])).save(&ao).unwrap();
        let m = "mytex_t/mud";
        let mut card = Card {
            id: 1,
            image: col.clone(),
            title: "mud".into(),
            usage: Use::Ground,
            second: None,
            surface: "dirt".into(),
            fit: false,
            clear: Clear::None,
            glow: true,
            relief: false,
            depth: crate::content::vtf::RELIEF_DEFAULT,
            shiny: false,
            grain: true,
            motion: crate::content::import::Motion::Still,
            size: Some((16, 16)),
            alpha: false,
            error: None,
            editing: None,
            copy_of: None,
            tone: crate::content::recolor::Tone::default(),
            note: None,
            anim: CardAnim::default(),
            sides: Vec::new(),
            set: Some(crate::content::import::TexMaps { normal: Some(nor), ao: Some(ao), ..Default::default() }),
            set_size_note: false,
            set_locked: false,
        };
        let job = job_of_card(&card, m.into());
        assert_eq!(job.usage, Use::Wall, "unblended ground is an ordinary texture");
        assert!(job.set.is_some() && !job.glow);
        crate::content::import::make_material(&dir, &job).unwrap();
        let vmt = std::fs::read_to_string(dir.join(format!("materials/{m}.vmt"))).unwrap();
        assert!(vmt.contains("_normal") || vmt.contains("_pbr"), "{vmt}");

        // the note kept in pack.json, read back the way the card reads it
        let look = look_of_card(&card);
        let look: crate::content::import::Look = serde_json::from_str(&serde_json::to_string(&look).unwrap()).unwrap();
        assert_eq!((look.usage, look.has_set, look.glow, look.second_texture.as_deref()), (Use::Ground, true, false, None));
        let (locked, set) = reopened_set(&dir, m, &look);
        let set = set.expect("the kept maps come back");
        assert!(!locked && set.normal.is_some() && set.ao.is_some());

        // blended with a second texture the same name becomes a blend, and the maps go
        card.editing = Some(m.into());
        card.second = Some(Second::Texture("nature/grass01".into()));
        card.set = Some(set);
        let job = job_of_card(&card, m.into());
        assert_eq!(job.usage, Use::Ground);
        assert!(job.set.is_none());
        crate::content::import::remake_material(&dir, &job).unwrap();
        let vmt = std::fs::read_to_string(dir.join(format!("materials/{m}.vmt"))).unwrap();
        assert!(vmt.contains("WorldVertexTransition") && vmt.contains("nature/grass01"), "{vmt}");
        assert!(!dir.join(format!("materials/{m}_pbr.vmt")).exists() && !dir.join(crate::content::import::set_rel(m)).exists());
        let look = look_of_card(&card);
        assert_eq!((look.usage, look.has_set, look.second_texture.as_deref()), (Use::Ground, false, Some("nature/grass01")));
        assert_eq!(reopened_set(&dir, m, &look), (false, None));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn only_wall_and_ground_switch_in_place() {
        assert!(use_switchable(Use::Wall, Use::Ground) && use_switchable(Use::Ground, Use::Wall));
        assert!(use_switchable(Use::Sticker, Use::Sticker));
        for (a, b) in [(Use::Wall, Use::Sticker), (Use::Ground, Use::Sky), (Use::Sticker, Use::Wall), (Use::Sky, Use::Ground)] {
            assert!(!use_switchable(a, b), "{a:?} -> {b:?}");
        }
        assert!(takes_set(Use::Wall, &None) && takes_set(Use::Ground, &None));
        assert!(!takes_set(Use::Ground, &Some(Second::Texture("nature/grass01".into()))) && !takes_set(Use::Sticker, &None));
    }

    #[test]
    fn free_material_skips_names_with_kept_sources_even_without_compiled_files() {
        let dir = std::env::temp_dir().join(format!("rh_free_name_sources_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("materials/mytex_t")).unwrap();
        std::fs::create_dir_all(dir.join("sources/mytex_t/wall_2.set")).unwrap();
        std::fs::create_dir_all(dir.join("sources/mytex_t/wall_4.frames")).unwrap();

        // wall has compiled files; wall_2..wall_4 have only kept sources (compiled files gone)
        std::fs::write(dir.join("materials/mytex_t/wall.vmt"), "\"LightmappedGeneric\"\n{\n}\n").unwrap();
        std::fs::write(dir.join("sources/mytex_t/wall_2.set/normal.png"), b"kept set normal").unwrap();
        std::fs::write(dir.join("sources/mytex_t/wall_3.png"), b"kept colour").unwrap();
        std::fs::write(dir.join("sources/mytex_t/wall_4.frames/000.png"), b"kept frame").unwrap();

        let vfs = Vfs::build(&[]);
        assert_eq!(free_material(&vfs, &dir, "mytex_t", "wall"), "mytex_t/wall_5");

        // Direct make_held also refuses to overwrite a name whose kept .set folder exists
        let pic = dir.join("pic.png");
        image::RgbaImage::from_pixel(16, 16, image::Rgba([120, 120, 120, 255])).save(&pic).unwrap();
        let j = MaterialJob {
            image: pic,
            material: "mytex_t/wall_2".into(),
            usage: Use::Wall,
            second: None,
            surface: "rock".into(),
            clear: Clear::None,
            glow: false,
            relief: None,
            shiny: false,
            grain: false,
            motion: crate::content::import::Motion::Still,
            sides: Vec::new(),
            anim: None,
            copy: None,
            set: None,
            preserve_from: None,
        };
        assert!(crate::content::import::make_held(&dir, &j).is_err());
        assert_eq!(std::fs::read(dir.join("sources/mytex_t/wall_2.set/normal.png")).unwrap(), b"kept set normal");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn assets_req_serde_accepts_archive_mine_and_remove_with_optional_root() {
        let r1: AssetsReq = serde_json::from_str(r#"{"op":"remove","rel":"materials/own/a.vmt"}"#).unwrap();
        assert!(matches!(r1, AssetsReq::Remove { ref rel, root: None } if rel == "materials/own/a.vmt"));
        let r2: AssetsReq = serde_json::from_str(r#"{"op":"remove","rel":"materials/own/a.vmt","root":"proj/content"}"#).unwrap();
        assert!(matches!(r2, AssetsReq::Remove { ref rel, root: Some(ref p) } if rel == "materials/own/a.vmt" && p == Path::new("proj/content")));
        let a: AssetsReq = serde_json::from_str(r#"{"op":"archive_mine","material":"mytex_1/wall","archived":true}"#).unwrap();
        assert!(matches!(a, AssetsReq::ArchiveMine { ref material, archived: true } if material == "mytex_1/wall"));
        let d: AssetsReq = serde_json::from_str(r#"{"op":"delete_mine","material":"mytex_1/wall"}"#).unwrap();
        assert!(matches!(d, AssetsReq::DeleteMine { ref material } if material == "mytex_1/wall"));
        assert!(crate::collab::client::unshared_action(&crate::actions::Action::Assets(r1)).is_none());
        assert!(crate::collab::client::unshared_action(&crate::actions::Action::Assets(a)).is_none());
    }

    #[test]
    fn archive_mine_and_remove_backend_guards_persistence_and_usage() {
        let d = std::env::temp_dir().join(format!("rh_content_mat_remove_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let lib_dir = d.join("lib");
        let stock_dir = d.join("stock");
        let proj_a = d.join("proj_a");
        let proj_b = d.join("proj_b");
        std::fs::create_dir_all(stock_dir.join("materials/stock")).unwrap();
        std::fs::create_dir_all(proj_a.join("materials/own")).unwrap();
        std::fs::create_dir_all(proj_b.join("materials/own")).unwrap();
        let _guard = library::test_hold_root(lib_dir.clone());

        let (mine, folder) = library::ensure_mine().unwrap();
        let mine_used = format!("{folder}/brick_used");
        let mine_shadowed = format!("{folder}/shadowed");
        let write = |p: PathBuf, text: &str| {
            if let Some(parent) = p.parent() {
                std::fs::create_dir_all(parent).unwrap();
            }
            std::fs::write(p, text).unwrap();
        };
        write(mine.dir.join(format!("materials/{mine_used}.vmt")), "\"LightmappedGeneric\" { \"$basetexture\" \"x\" }");
        write(mine.dir.join(format!("materials/{mine_used}.vtf")), "mine_vtf");
        write(mine.dir.join(format!("materials/{mine_shadowed}.vmt")), "\"LightmappedGeneric\" {}");
        library::set_texture(library::MINE, &mine_used, library::TexNote { title: "Кирпич".into(), ..Default::default() }).unwrap();
        library::set_texture(library::MINE, &mine_shadowed, library::TexNote { title: "Перекрыт".into(), ..Default::default() }).unwrap();

        // Connected peer pack material must never be archivable.
        let peer_dir = lib_dir.join("peer_pack");
        write(peer_dir.join("materials/peer/tile.vmt"), "\"LightmappedGeneric\" {}");
        let peer_m = library::Manifest { name: "Набор".into(), uid: "peer0001".into(), on: true, ..Default::default() };
        std::fs::write(peer_dir.join(library::MANIFEST), serde_json::to_string_pretty(&peer_m).unwrap()).unwrap();
        library::reload();

        // Stock material, project unused material, project material used on a model slot, and project override of MINE id.
        write(stock_dir.join("materials/stock/wall.vmt"), "\"LightmappedGeneric\" {}");
        write(proj_a.join("materials/own/unused.vmt"), "\"LightmappedGeneric\" { \"$basetexture\" \"own/unused\" }");
        write(proj_a.join("materials/own/unused.vtf"), "unused_vtf");
        write(proj_a.join("materials/own/used_slot.vmt"), "\"LightmappedGeneric\" {}");
        write(proj_a.join(format!("materials/{mine_shadowed}.vmt")), "\"LightmappedGeneric\" {}");

        let vfs = std::sync::Arc::new(Vfs::build(&[crate::vfs::Source::Folder(stock_dir.clone())]));
        vfs.set_project(Some(proj_a.clone()));
        vfs.set_library(library::mounted());

        let vmf = format!(
            "versioninfo\n{{\n}}\nworld\n{{\n\"id\" \"1\"\n\"classname\" \"worldspawn\"\nsolid\n{{\n\"id\" \"5\"\nside\n{{\n\"id\" \"6\"\n\"plane\" \"(0 64 64) (128 64 64) (128 0 64)\"\n\"material\" \"{mine_used}\"\n\"uaxis\" \"[1 0 0 0] 0.25\"\n\"vaxis\" \"[0 -1 0 0] 0.25\"\n}}\n}}\n}}\nentity\n{{\n\"id\" \"10\"\n\"classname\" \"prop_static\"\n\"model\" \"models/props/crate.mdl\"\n\"rh_mat0\" \"models/props/crate>own/used_slot\"\n}}\n"
        );
        let doc = crate::doc::Doc::from_text(d.join("t.vmf"), vmf).unwrap();
        let bvh = std::sync::Arc::new(crate::pick::Bvh::new(Vec::new()));

        let mut world = World::new();
        let mut images = Assets::<Image>::default();
        let mut meshes = Assets::<Mesh>::default();
        let mut mats = Assets::<crate::render::WfMaterial>::default();
        let lib = crate::assets::Lib::new(vfs.clone(), &mut images, &mut meshes, &mut mats);
        world.insert_resource(images);
        world.insert_resource(meshes);
        world.insert_resource(mats);
        world.insert_resource(lib);
        world.insert_resource(Editor {
            doc,
            world_bvh: bvh.clone(),
            water_bvh: bvh,
            revision: 1,
            saved_revision: 1,
            touched: Default::default(),
            found: Default::default(),
            unrecorded: None,
            forget: Vec::new(),
            recorded: Default::default(),
            opened_recorded: None,
        });
        world.insert_resource(crate::ui::UiState::new_for_test());
        world.init_resource::<crate::paint::Palette>();
        world.init_resource::<crate::faces::FaceUi>();
        world.init_resource::<crate::faces::FaceSel>();
        world.init_resource::<crate::faces::FaceView>();
        world.insert_resource(Actions::new(std::time::Duration::ZERO));

        {
            let mut s = shared();
            s.root = Some(proj_a.clone());
            s.entries = group(&vfs.project_files());
            s.usage.key = None;
        }
        {
            let mut f = world.resource_mut::<crate::faces::FaceUi>();
            f.picked = Some(mine_used.clone());
            f.replace_to = Some(mine_used.clone());
        }
        world.resource_mut::<crate::faces::FaceSel>().paint = Some(mine_used.clone());
        world.resource_mut::<crate::ui::UiState>().block_material = mine_used.clone();

        // Archiving a MINE texture that is used on the current map succeeds, cleans picker state, and keeps files & packing intact.
        execute(&mut world, AssetsReq::ArchiveMine { material: mine_used.clone(), archived: true }).unwrap();
        assert!(library::mine_catalog().archived.contains(&mine_used));
        assert!(mine.dir.join(format!("materials/{mine_used}.vmt")).is_file());
        assert!(mine.dir.join(format!("materials/{mine_used}.vtf")).is_file());
        assert!(vfs.exists(&format!("materials/{mine_used}.vmt")));
        assert!(world.resource::<crate::faces::FaceUi>().picked.is_none());
        assert!(world.resource::<crate::faces::FaceUi>().replace_to.is_none());
        assert!(world.resource::<crate::faces::FaceSel>().paint.is_none());
        assert_eq!(world.resource::<crate::ui::UiState>().block_material, crate::brushes::BOX_MATERIAL);
        assert!(world.resource::<Editor>().doc.solid(5).is_some_and(|s| s.contains(&mine_used)));
        let u = usage(&vfs, &refs(&world.resource::<Editor>().doc), &shared().entries);
        assert!(u.pack_files.get(library::MINE).is_some_and(|fs| fs.contains(&format!("materials/{mine_used}.vmt"))), "archived MINE texture still packs for maps");

        // ArchiveMine refuses stock, connected peer pack, project material, and project-shadowed MINE id.
        assert!(execute(&mut world, AssetsReq::ArchiveMine { material: "stock/wall".into(), archived: true }).is_err());
        assert!(execute(&mut world, AssetsReq::ArchiveMine { material: "peer/tile".into(), archived: true }).is_err());
        assert!(execute(&mut world, AssetsReq::ArchiveMine { material: "own/unused".into(), archived: true }).is_err());
        assert!(execute(&mut world, AssetsReq::ArchiveMine { material: mine_shadowed.clone(), archived: true }).is_err());

        // Project Remove refuses model-slot-used material and mismatched project root, then removes unused project material.
        assert!(execute(&mut world, AssetsReq::Remove { rel: "materials/own/used_slot.vmt".into(), root: Some(proj_a.clone()) }).is_err());
        assert!(proj_a.join("materials/own/used_slot.vmt").is_file());
        assert!(execute(&mut world, AssetsReq::Remove { rel: "materials/own/unused.vmt".into(), root: Some(proj_b.clone()) }).is_err());
        assert!(proj_a.join("materials/own/unused.vmt").is_file());

        world.resource_mut::<crate::faces::FaceUi>().picked = Some("own/unused".into());
        world.resource_mut::<crate::faces::FaceSel>().paint = Some("own/unused".into());
        execute(&mut world, AssetsReq::Remove { rel: "materials/own/unused.vmt".into(), root: Some(proj_a.clone()) }).unwrap();
        assert!(!proj_a.join("materials/own/unused.vmt").exists());
        assert!(!proj_a.join("materials/own/unused.vtf").exists());
        assert!(world.resource::<crate::faces::FaceUi>().picked.is_none());
        assert!(world.resource::<crate::faces::FaceSel>().paint.is_none());

        {
            let mut s = shared();
            s.root = None;
            s.entries.clear();
            s.usage.key = None;
        }
        drop(_guard);
        let _ = std::fs::remove_dir_all(&d);
    }

    fn vmf_with_face(material: &str) -> String {
        format!(
            "versioninfo\n{{\n}}\nworld\n{{\n\"id\" \"1\"\n\"classname\" \"worldspawn\"\nsolid\n{{\n\"id\" \"5\"\nside\n{{\n\"id\" \"6\"\n\"plane\" \"(0 64 64) (128 64 64) (128 0 64)\"\n\"material\" \"{material}\"\n\"uaxis\" \"[1 0 0 0] 0.25\"\n\"vaxis\" \"[0 -1 0 0] 0.25\"\n}}\n}}\n}}\n"
        )
    }

    fn vmf_with_slot(material: &str) -> String {
        format!(
            "versioninfo\n{{\n}}\nworld\n{{\n\"id\" \"1\"\n\"classname\" \"worldspawn\"\n}}\nentity\n{{\n\"id\" \"10\"\n\"classname\" \"prop_static\"\n\"model\" \"models/props/crate.mdl\"\n\"rh_mat0\" \"models/props/crate>{material}\"\n}}\n"
        )
    }

    fn isolated_app_paths(dir: &Path) -> crate::AppPaths {
        crate::AppPaths(crate::scene::Paths {
            wf: dir.join("wf"),
            vmf: dir.join("wf/edit/none.vmf"),
            mount_cfg: dir.join("wf/mount.cfg"),
            gmod: dir.join("gmod"),
            python: PathBuf::from("python"),
            edits_py: dir.join("wf/edits.py"),
            edit_dir: dir.join("wf/edit"),
            map_name: "none".into(),
            shots_json: dir.join("wf/shots.json"),
        })
    }

    fn make_remove_world(dir: &Path, active_vmf: &Path, content_root: &Path) -> World {
        let app_paths = isolated_app_paths(dir);
        let located = crate::app::project::locate(&app_paths.0, active_vmf);
        let vfs = std::sync::Arc::new(Vfs::build(&[]));
        vfs.set_project(Some(content_root.to_path_buf()));
        vfs.set_library(library::mounted());

        let text = std::fs::read_to_string(active_vmf).unwrap();
        let doc = crate::doc::Doc::from_text(active_vmf.to_path_buf(), text).unwrap();
        let bvh = std::sync::Arc::new(crate::pick::Bvh::new(Vec::new()));

        let mut world = World::new();
        let mut images = Assets::<Image>::default();
        let mut meshes = Assets::<Mesh>::default();
        let mut mats = Assets::<crate::render::WfMaterial>::default();
        let lib = crate::assets::Lib::new(vfs.clone(), &mut images, &mut meshes, &mut mats);
        world.insert_resource(images);
        world.insert_resource(meshes);
        world.insert_resource(mats);
        world.insert_resource(lib);
        world.insert_resource(Editor {
            doc,
            world_bvh: bvh.clone(),
            water_bvh: bvh,
            revision: 1,
            saved_revision: 1,
            touched: Default::default(),
            found: Default::default(),
            unrecorded: None,
            forget: Vec::new(),
            recorded: Default::default(),
            opened_recorded: None,
        });
        world.insert_resource(ProjectState {
            cur: Some(located.clone()),
            shared: Mutex::new(Some(located)),
            ..Default::default()
        });
        world.insert_resource(app_paths);
        world.insert_resource(crate::ui::UiState::new_for_test());
        world.init_resource::<crate::paint::Palette>();
        world.init_resource::<crate::faces::FaceUi>();
        world.init_resource::<crate::faces::FaceSel>();
        world.init_resource::<crate::faces::FaceView>();
        world.insert_resource(Actions::new(std::time::Duration::ZERO));

        {
            let mut s = shared();
            s.root = Some(content_root.to_path_buf());
            s.entries = group(&vfs.project_files());
            s.usage.key = None;
        }
        world
    }

    fn clear_shared_state() {
        let mut s = shared();
        s.root = None;
        s.entries.clear();
        s.usage.key = None;
    }

    fn assert_no_abs_path(err: &str, dir: &Path) {
        let d1 = dir.display().to_string();
        let d2 = d1.replace('\\', "/");
        assert!(!err.contains(&d1) && !err.contains(&d2), "error leaked absolute path: {err}");
        assert!(!err.contains(":\\") && !err.contains(":/"), "error leaked drive path: {err}");
    }

    #[test]
    fn project_material_remove_blocks_closed_same_root_sibling_and_registered_map() {
        let d = std::env::temp_dir().join(format!("rh_mat_rem_sibling_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let _lib_guard = library::test_hold_root(d.join("lib"));
        let _tabs_guard = crate::tabs::TabsTestGuard::new("mat_rem_sibling");

        let proj_dir = d.join("proj");
        let content_dir = proj_dir.join("content");
        let sub_dir = proj_dir.join("sub");
        std::fs::create_dir_all(content_dir.join("materials/qbdel")).unwrap();
        std::fs::create_dir_all(&sub_dir).unwrap();

        let proj = crate::app::project::Project {
            name: "SiblingProj".into(),
            maps: BTreeMap::from([("sub/registered_map.vmf".into(), Default::default())]),
            ..Default::default()
        };
        std::fs::write(proj_dir.join("project.rhproj"), serde_json::to_string_pretty(&proj).unwrap()).unwrap();

        let working = proj_dir.join("working_map.vmf");
        let closed_sibling = proj_dir.join("old_archived_map.vmf");
        let registered = sub_dir.join("registered_map.vmf");
        std::fs::write(&working, vmf_with_face("dev/dev_measuregeneric01")).unwrap();
        std::fs::write(
            &closed_sibling,
            "versioninfo\n{\n}\nworld\n{\n\"id\" \"1\"\n\"classname\" \"worldspawn\"\nsolid\n{\n\"id\" \"5\"\nside\n{\n\"id\" \"6\"\n\"plane\" \"(0 64 64) (128 64 64) (128 0 64)\"\n\"material\" \"qbdel/project_remove_plain\"\n\"uaxis\" \"[1 0 0 0] 0.25\"\n\"vaxis\" \"[0 -1 0 0] 0.25\"\n}\nside\n{\n\"id\" \"7\"\n\"plane\" \"(0 0 0) (128 0 0) (128 64 0)\"\n\"material\" \"qbdel/used_by_sibling\"\n\"uaxis\" \"[1 0 0 0] 0.25\"\n\"vaxis\" \"[0 -1 0 0] 0.25\"\n}\n}\n}\n",
        )
        .unwrap();
        std::fs::write(&registered, vmf_with_slot("qbdel/slot_only")).unwrap();

        let write_mat = |name: &str, tex: &str| {
            std::fs::write(
                content_dir.join(format!("materials/{name}.vmt")),
                format!("\"LightmappedGeneric\" {{ \"$basetexture\" \"{tex}\" }}"),
            )
            .unwrap();
        };
        write_mat("qbdel/project_remove_plain", "qbdel/project_remove_plain");
        std::fs::write(content_dir.join("materials/qbdel/project_remove_plain.vtf"), b"plain_vtf").unwrap();
        write_mat("qbdel/slot_only", "qbdel/slot_only");
        std::fs::write(content_dir.join("materials/qbdel/slot_only.vtf"), b"slot_vtf").unwrap();
        write_mat("qbdel/used_by_sibling", "qbdel/shared");
        write_mat("qbdel/shared_tex_unused", "qbdel/shared");
        std::fs::write(content_dir.join("materials/qbdel/shared.vtf"), b"shared_vtf").unwrap();
        write_mat("qbdel/truly_unused", "qbdel/truly_unused");
        std::fs::write(content_dir.join("materials/qbdel/truly_unused.vtf"), b"unused_vtf").unwrap();

        let mut world = make_remove_world(&d, &working, &content_dir);

        // Closed same-root sibling face reference blocks removal before deleting anything.
        let err = execute(
            &mut world,
            AssetsReq::Remove { rel: "materials/qbdel/project_remove_plain.vmt".into(), root: Some(content_dir.clone()) },
        )
        .unwrap_err();
        assert!(err.contains("old_archived_map.vmf"), "{err}");
        assert_no_abs_path(&err, &d);
        assert!(content_dir.join("materials/qbdel/project_remove_plain.vmt").is_file());
        assert!(content_dir.join("materials/qbdel/project_remove_plain.vtf").is_file());

        // Registered same-root map (in subdirectory via proj.maps) model-slot reference blocks removal.
        let err = execute(
            &mut world,
            AssetsReq::Remove { rel: "materials/qbdel/slot_only.vmt".into(), root: Some(content_dir.clone()) },
        )
        .unwrap_err();
        assert!(err.contains("registered_map.vmf"), "{err}");
        assert_no_abs_path(&err, &d);
        assert!(content_dir.join("materials/qbdel/slot_only.vmt").is_file());
        assert!(content_dir.join("materials/qbdel/slot_only.vtf").is_file());

        // Unused material sharing a VTF with a sibling-used material is allowed; keep_on_remove retains shared.vtf.
        execute(
            &mut world,
            AssetsReq::Remove { rel: "materials/qbdel/shared_tex_unused.vmt".into(), root: Some(content_dir.clone()) },
        )
        .unwrap();
        assert!(!content_dir.join("materials/qbdel/shared_tex_unused.vmt").exists());
        assert_eq!(std::fs::read(content_dir.join("materials/qbdel/shared.vtf")).unwrap(), b"shared_vtf");

        // Truly unused material deletes cleanly along with its unshared VTF.
        execute(
            &mut world,
            AssetsReq::Remove { rel: "materials/qbdel/truly_unused.vmt".into(), root: Some(content_dir.clone()) },
        )
        .unwrap();
        assert!(!content_dir.join("materials/qbdel/truly_unused.vmt").exists());
        assert!(!content_dir.join("materials/qbdel/truly_unused.vtf").exists());

        clear_shared_state();
        drop(_tabs_guard);
        drop(_lib_guard);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn project_material_remove_checks_parked_tabs_and_refuses_unverifiable_parked() {
        let d = std::env::temp_dir().join(format!("rh_mat_rem_parked_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let _lib_guard = library::test_hold_root(d.join("lib"));
        let tabs_guard = crate::tabs::TabsTestGuard::new("mat_rem_parked");

        let proj_dir = d.join("proj");
        let content_dir = proj_dir.join("content");
        let other_sub = proj_dir.join("other_sub");
        std::fs::create_dir_all(content_dir.join("materials/qbdel")).unwrap();
        std::fs::create_dir_all(&other_sub).unwrap();
        std::fs::write(proj_dir.join("project.rhproj"), serde_json::to_string_pretty(&crate::app::project::Project::default()).unwrap()).unwrap();

        let working = proj_dir.join("working_map.vmf");
        let parked_adds = other_sub.join("parked_adds.vmf");
        let parked_removes = other_sub.join("parked_removes.vmf");
        let parked_stale = other_sub.join("parked_stale.vmf");

        std::fs::write(&working, vmf_with_face("dev/dev_measuregeneric01")).unwrap();
        std::fs::write(&parked_adds, vmf_with_face("dev/dev_measuregeneric01")).unwrap();
        std::fs::write(&parked_removes, vmf_with_face("qbdel/saved_only")).unwrap();
        std::fs::write(&parked_stale, vmf_with_face("dev/dev_measuregeneric01")).unwrap();

        let park_with_material = |map: &Path, old_mat: &str, new_mat: &str| {
            let text = std::fs::read_to_string(map).unwrap();
            let mut doc = crate::doc::Doc::from_text(map.to_path_buf(), text).unwrap();
            doc.disk = crate::doc::stamp(map);
            let old_solid = doc.solid(5).unwrap().to_string();
            assert!(old_solid.contains(old_mat), "{old_solid}");
            let updated = old_solid.replace(old_mat, new_mat);
            doc.put_solid(5, Some(updated)).unwrap();
            crate::crashcopy::park(&doc, &crate::tabs::parked_file(map)).unwrap();
        };

        park_with_material(&parked_adds, "dev/dev_measuregeneric01", "qbdel/parked_only");
        park_with_material(&parked_removes, "qbdel/saved_only", "dev/dev_measuregeneric01");
        park_with_material(&parked_stale, "dev/dev_measuregeneric01", "dev/dev_measuregeneric02");

        for m in ["qbdel/parked_only", "qbdel/saved_only", "qbdel/unused_mat"] {
            std::fs::write(content_dir.join(format!("materials/{m}.vmt")), format!("\"LightmappedGeneric\" {{ \"$basetexture\" \"{m}\" }}")).unwrap();
            std::fs::write(content_dir.join(format!("materials/{m}.vtf")), b"vtf").unwrap();
        }

        tabs_guard.set_tabs(vec![
            crate::tabs::Tab { path: working.clone(), parked: false, ..Default::default() },
            crate::tabs::Tab { path: parked_adds.clone(), parked: true, ..Default::default() },
            crate::tabs::Tab { path: parked_removes.clone(), parked: true, ..Default::default() },
            crate::tabs::Tab { path: parked_stale.clone(), parked: true, ..Default::default() },
        ]);

        let mut world = make_remove_world(&d, &working, &content_dir);

        // Parked snapshot adds material usage that is not yet saved on disk -> blocked.
        let err = execute(
            &mut world,
            AssetsReq::Remove { rel: "materials/qbdel/parked_only.vmt".into(), root: Some(content_dir.clone()) },
        )
        .unwrap_err();
        assert!(err.contains("parked_adds.vmf"), "{err}");
        assert_no_abs_path(&err, &d);
        assert!(content_dir.join("materials/qbdel/parked_only.vmt").is_file());

        // Saved file uses material even though parked snapshot removed it -> still blocked (unsaved work can be discarded).
        let err = execute(
            &mut world,
            AssetsReq::Remove { rel: "materials/qbdel/saved_only.vmt".into(), root: Some(content_dir.clone()) },
        )
        .unwrap_err();
        assert!(err.contains("parked_removes.vmf"), "{err}");
        assert_no_abs_path(&err, &d);
        assert!(content_dir.join("materials/qbdel/saved_only.vmt").is_file());

        // Base map changed on disk -> parked snapshot becomes Kept::Other -> unverifiable refusal.
        std::fs::write(&parked_stale, vmf_with_face("dev/dev_measuregeneric03")).unwrap();
        let err = execute(
            &mut world,
            AssetsReq::Remove { rel: "materials/qbdel/unused_mat.vmt".into(), root: Some(content_dir.clone()) },
        )
        .unwrap_err();
        assert!(err.contains("parked_stale.vmf"), "{err}");
        assert_no_abs_path(&err, &d);
        assert!(content_dir.join("materials/qbdel/unused_mat.vmt").is_file());

        // Corrupt parked file (invalid UTF-8) -> Kept::Unreadable -> unverifiable refusal.
        std::fs::write(crate::tabs::parked_file(&parked_stale), [0xffu8, 0xfe, 0x00]).unwrap();
        let err = execute(
            &mut world,
            AssetsReq::Remove { rel: "materials/qbdel/unused_mat.vmt".into(), root: Some(content_dir.clone()) },
        )
        .unwrap_err();
        assert!(err.contains("parked_stale.vmf"), "{err}");
        assert_no_abs_path(&err, &d);
        assert!(content_dir.join("materials/qbdel/unused_mat.vmt").is_file());

        // Re-park cleanly against current disk state (neither saved nor parked uses unused_mat) -> deletion succeeds.
        park_with_material(&parked_stale, "dev/dev_measuregeneric03", "dev/dev_measuregeneric02");
        execute(
            &mut world,
            AssetsReq::Remove { rel: "materials/qbdel/unused_mat.vmt".into(), root: Some(content_dir.clone()) },
        )
        .unwrap();
        assert!(!content_dir.join("materials/qbdel/unused_mat.vmt").exists());
        assert!(!content_dir.join("materials/qbdel/unused_mat.vtf").exists());

        clear_shared_state();
        drop(tabs_guard);
        drop(_lib_guard);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn project_material_remove_ignores_different_project_root_and_refuses_unreadable_same_root() {
        let d = std::env::temp_dir().join(format!("rh_mat_rem_roots_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let _lib_guard = library::test_hold_root(d.join("lib"));
        let tabs_guard = crate::tabs::TabsTestGuard::new("mat_rem_roots");

        let proj_a = d.join("proj_a");
        let content_a = proj_a.join("content");
        let sub_same = proj_a.join("sub_same");
        let sub_other = proj_a.join("sub_other");
        let proj_b = d.join("proj_b");
        std::fs::create_dir_all(content_a.join("materials/qbdel")).unwrap();
        std::fs::create_dir_all(&sub_same).unwrap();
        std::fs::create_dir_all(&sub_other).unwrap();
        std::fs::create_dir_all(&proj_b).unwrap();

        let proj_a_cfg = crate::app::project::Project {
            name: "ProjA".into(),
            maps: BTreeMap::from([
                ("sub_other/other_root_map.vmf".into(), Default::default()),
                ("sub_same/official_bad.vmf".into(), Default::default()),
                ("ghost_deleted.vmf".into(), Default::default()),
            ]),
            ..Default::default()
        };
        std::fs::write(proj_a.join("project.rhproj"), serde_json::to_string_pretty(&proj_a_cfg).unwrap()).unwrap();
        std::fs::write(sub_other.join("sub.rhproj"), serde_json::to_string_pretty(&crate::app::project::Project::default()).unwrap()).unwrap();
        std::fs::write(proj_b.join("project.rhproj"), serde_json::to_string_pretty(&crate::app::project::Project::default()).unwrap()).unwrap();

        let working = proj_a.join("working_map.vmf");
        let foreign_tab = proj_b.join("foreign_map.vmf");
        let sub_other_map = sub_other.join("other_root_map.vmf");
        let official_bad = sub_same.join("official_bad.vmf");

        std::fs::write(&working, vmf_with_face("dev/dev_measuregeneric01")).unwrap();
        // Foreign maps reference the same material name AND foreign_tab even has a corrupt parked copy,
        // but both resolve to different content roots and must not block ProjA.
        std::fs::write(&foreign_tab, vmf_with_face("qbdel/shared_name")).unwrap();
        std::fs::write(crate::tabs::parked_file(&foreign_tab), "corrupt parked foreign").unwrap();
        std::fs::write(&sub_other_map, vmf_with_face("qbdel/shared_name")).unwrap();

        for m in ["qbdel/shared_name", "qbdel/kept_on_err"] {
            std::fs::write(content_a.join(format!("materials/{m}.vmt")), format!("\"LightmappedGeneric\" {{ \"$basetexture\" \"{m}\" }}")).unwrap();
            std::fs::write(content_a.join(format!("materials/{m}.vtf")), b"vtf").unwrap();
        }

        tabs_guard.set_tabs(vec![
            crate::tabs::Tab { path: working.clone(), parked: false, ..Default::default() },
            crate::tabs::Tab { path: foreign_tab.clone(), parked: true, ..Default::default() },
        ]);

        let mut world = make_remove_world(&d, &working, &content_a);

        // Different project roots (open/parked foreign tab and nested .rhproj in proj.maps) + stale deleted proj.maps key do not block.
        execute(
            &mut world,
            AssetsReq::Remove { rel: "materials/qbdel/shared_name.vmt".into(), root: Some(content_a.clone()) },
        )
        .unwrap();
        assert!(!content_a.join("materials/qbdel/shared_name.vmt").exists());
        assert!(!content_a.join("materials/qbdel/shared_name.vtf").exists());

        // Unparseable same-root immediate sibling refuses deletion read-only.
        let broken_sibling = proj_a.join("broken_sibling.vmf");
        std::fs::write(&broken_sibling, "world\n{\n\t\"id\" \"1\"\n").unwrap();
        let err = execute(
            &mut world,
            AssetsReq::Remove { rel: "materials/qbdel/kept_on_err.vmt".into(), root: Some(content_a.clone()) },
        )
        .unwrap_err();
        assert!(err.contains("broken_sibling.vmf"), "{err}");
        assert_no_abs_path(&err, &d);
        assert!(content_a.join("materials/qbdel/kept_on_err.vmt").is_file());
        assert!(content_a.join("materials/qbdel/kept_on_err.vtf").is_file());

        // Unreadable (invalid UTF-8) same-root immediate sibling refuses deletion read-only.
        std::fs::write(&broken_sibling, [0xffu8, 0xfe, 0x00]).unwrap();
        let err = execute(
            &mut world,
            AssetsReq::Remove { rel: "materials/qbdel/kept_on_err.vmt".into(), root: Some(content_a.clone()) },
        )
        .unwrap_err();
        assert!(err.contains("broken_sibling.vmf"), "{err}");
        assert_no_abs_path(&err, &d);
        assert!(content_a.join("materials/qbdel/kept_on_err.vmt").is_file());
        std::fs::remove_file(&broken_sibling).unwrap();

        // Corrupt official same-root map known only via project.proj.maps refuses deletion read-only.
        std::fs::write(&official_bad, "not a vmf at all").unwrap();
        let err = execute(
            &mut world,
            AssetsReq::Remove { rel: "materials/qbdel/kept_on_err.vmt".into(), root: Some(content_a.clone()) },
        )
        .unwrap_err();
        assert!(err.contains("official_bad.vmf"), "{err}");
        assert_no_abs_path(&err, &d);
        assert!(content_a.join("materials/qbdel/kept_on_err.vmt").is_file());

        // Once the unreadable same-root map is removed, unused material deletes cleanly.
        std::fs::remove_file(&official_bad).unwrap();
        execute(
            &mut world,
            AssetsReq::Remove { rel: "materials/qbdel/kept_on_err.vmt".into(), root: Some(content_a.clone()) },
        )
        .unwrap();
        assert!(!content_a.join("materials/qbdel/kept_on_err.vmt").exists());
        assert!(!content_a.join("materials/qbdel/kept_on_err.vtf").exists());

        clear_shared_state();
        drop(tabs_guard);
        drop(_lib_guard);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn swap_material_registers_new_brush_material_and_rejects_missing_vmt_cleanly() {
        let d = std::env::temp_dir().join(format!("rh_swap_mat_brush_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let pack_dir = d.join("pack");
        std::fs::create_dir_all(pack_dir.join("materials/mytex_t")).unwrap();

        let vtf_old = vtf::encode(&image::RgbaImage::from_pixel(16, 16, image::Rgba([200, 120, 80, 255]))).bytes;
        let vtf_new = vtf::encode(&image::RgbaImage::from_pixel(32, 32, image::Rgba([80, 140, 200, 255]))).bytes;
        std::fs::write(pack_dir.join("materials/mytex_t/facade.vtf"), &vtf_old).unwrap();
        std::fs::write(
            pack_dir.join("materials/mytex_t/facade.vmt"),
            "\"LightmappedGeneric\"\n{\n\t\"$basetexture\" \"mytex_t/facade\"\n}\n",
        )
        .unwrap();
        std::fs::write(pack_dir.join("materials/mytex_t/facade_2.vtf"), &vtf_new).unwrap();
        std::fs::write(
            pack_dir.join("materials/mytex_t/facade_2.vmt"),
            "\"LightmappedGeneric\"\n{\n\t\"$basetexture\" \"mytex_t/facade_2\"\n\t\"$surfaceprop\" \"brick\"\n\t\">=DX120\"\n\t{\n\t\t\"$fallbackmaterial\" \"mytex_t/facade_2_pbr\"\n\t}\n}\n",
        )
        .unwrap();
        std::fs::write(
            pack_dir.join("materials/mytex_t/facade_2_pbr.vmt"),
            "\"PBR_Brush\"\n{\n\t\"$basetexture\" \"mytex_t/facade_2\"\n\t\"$mraotexture\" \"dev/default_mrao\"\n\t\"$surfaceprop\" \"brick\"\n}\n",
        )
        .unwrap();

        let vfs = std::sync::Arc::new(Vfs::build(&[crate::vfs::Source::Folder(pack_dir.clone())]));

        let mut next_id = 10u64;
        let mut fresh = || {
            let id = next_id;
            next_id += 1;
            id
        };
        let solid_a = crate::brushedit::box_solid([0.0, 0.0, 0.0], [64.0, 64.0, 128.0], "mytex_t/facade", &mut fresh);
        let id_a = crate::brushedit::key_id(&solid_a).unwrap();
        let solid_b = crate::brushedit::box_solid([128.0, 0.0, 0.0], [192.0, 64.0, 128.0], "mytex_t/facade", &mut fresh);
        let id_b = crate::brushedit::key_id(&solid_b).unwrap();
        let vmf = format!(
            "versioninfo\n{{\n}}\nworld\n{{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n\t\"skyname\" \"old_sky\"\n{solid_a}{solid_b}}}\nentity\n{{\n\t\"id\" \"50\"\n\t\"classname\" \"infodecal\"\n\t\"origin\" \"0 0 0\"\n\t\"texture\" \"mytex_t/entity_only\"\n}}\n"
        );
        let doc = crate::doc::Doc::from_text(d.join("map.vmf"), vmf).unwrap();

        let mut ctx = crate::scene::BrushCtx::default();
        ctx.known.insert("mytex_t/facade".into());
        ctx.sizes.insert("mytex_t/facade".into(), (16, 16));
        let mut pieces = Vec::new();
        let mut geo = Vec::new();
        for id in [id_a, id_b] {
            let text = doc.solid(id).unwrap();
            let owner = doc.solid_owner(id).unwrap().clone();
            let parsed = crate::brushedit::parse(text).unwrap();
            let mut map = HashMap::new();
            crate::scene::mesh_solid(&parsed, &ctx, &mut map, &mut crate::scene::MeshCount::default());
            assert!(!map.is_empty());
            pieces.push((id, map.into_iter().collect()));
            geo.push((crate::scene::solid_geo(&parsed), crate::brushedit::key(text), owner));
        }
        let brush_set = crate::scene::BrushSet { ctx, pieces, static_tris: Vec::new(), geo };

        let mut world = World::new();
        let mut images = Assets::<Image>::default();
        let mut meshes = Assets::<Mesh>::default();
        let mut mats = Assets::<crate::render::WfMaterial>::default();
        let mut lib = crate::assets::Lib::new(vfs.clone(), &mut images, &mut meshes, &mut mats);
        let mut st = crate::scene::Stats::default();
        let init_batch = crate::scene::build_assets(
            &vfs,
            &[],
            &["mytex_t/facade".into()],
            &std::collections::HashSet::new(),
            &std::collections::HashSet::new(),
            false,
            None,
            &mut st,
        );
        lib.upload(init_batch, &mut images, &mut meshes, &mut mats);
        assert!(lib.mats.contains_key("mytex_t/facade"));
        assert!(!lib.mats.contains_key("mytex_t/facade_2"));

        let bvh = std::sync::Arc::new(crate::pick::Bvh::new(Vec::new()));
        world.insert_resource(images);
        world.insert_resource(meshes);
        world.insert_resource(mats);
        world.insert_resource(lib);
        world.insert_resource(Editor {
            doc,
            world_bvh: bvh.clone(),
            water_bvh: bvh,
            revision: 1,
            saved_revision: 1,
            touched: Default::default(),
            found: Default::default(),
            unrecorded: None,
            forget: Vec::new(),
            recorded: Default::default(),
            opened_recorded: None,
        });
        world.insert_resource(isolated_app_paths(&d));
        world.insert_resource(crate::settings::Settings::default());
        world.init_resource::<crate::brushes::BrushSel>();
        world.init_resource::<crate::editor::Selection>();
        world.init_resource::<crate::editor::History>();
        world.init_resource::<crate::editor::Ents>();
        world.init_resource::<crate::editor::ViewState>();
        crate::brushes::install(&mut world, brush_set);
        world.resource_mut::<crate::brushes::BrushSel>().ids.insert(id_a);

        // Missing new VMT fails cleanly before committing: old assignment, geometry, history and selection remain intact.
        let err = swap_material(&mut world, "mytex_t/facade", "mytex_t/missing_vmt", false).unwrap_err();
        assert!(err.contains("mytex_t/missing_vmt"), "{err}");
        assert_eq!(world.resource::<Editor>().revision, 1);
        assert!(world.resource::<crate::editor::History>().undo.is_empty());
        for id in [id_a, id_b] {
            assert!(world.resource::<Editor>().doc.solid(id).unwrap().contains("mytex_t/facade"));
            assert!(!world.resource::<Editor>().doc.solid(id).unwrap().contains("mytex_t/missing_vmt"));
            let faces = world.resource::<crate::brushes::Brushes>().faces(id).unwrap();
            assert!(faces.iter().any(|(k, a)| k.0 == "mytex_t/facade" && !a.idx.is_empty()));
        }

        // Valid unregistered new VMT is registered before applying: both selected and unselected solids stay meshed and drawn.
        let swapped = swap_material(&mut world, "mytex_t/facade", "mytex_t/facade_2", false).unwrap();
        assert_eq!(swapped, 2);
        assert!(world.resource::<crate::assets::Lib>().mats.contains_key("mytex_t/facade_2"));
        assert_eq!(crate::brushes::tex_size(&world, "mytex_t/facade_2"), (32, 32));
        assert!(world.resource::<crate::brushes::BrushSel>().ids.contains(&id_a));
        for id in [id_a, id_b] {
            assert!(world.resource::<Editor>().doc.solid(id).unwrap().contains("mytex_t/facade_2"));
            let faces = world.resource::<crate::brushes::Brushes>().faces(id).unwrap();
            assert!(
                faces.iter().any(|(k, a)| k.0 == "mytex_t/facade_2" && !a.idx.is_empty()),
                "solid {id} must keep non-empty meshed faces after swap"
            );
        }
        let new_mat_handle = world.resource::<crate::assets::Lib>().mats.get("mytex_t/facade_2").unwrap().id();
        let mut q = world.query::<(&Mesh3d, &MeshMaterial3d<crate::render::WfMaterial>)>();
        let drawn_with_new = q.iter(&world).filter(|(_, m)| m.0.id() == new_mat_handle).count();
        assert_eq!(drawn_with_new, 2, "both swapped solids must have spawned render meshes");

        // Pure entity and sky swaps do not require brush material registration.
        let ent_swapped = swap_material(&mut world, "mytex_t/entity_only", "mytex_t/entity_only_2", false).unwrap();
        assert_eq!(ent_swapped, 1);
        assert_eq!(
            world.resource::<Editor>().doc.get(50).and_then(|e| e.get("texture")),
            Some("mytex_t/entity_only_2")
        );
        assert!(!world.resource::<crate::assets::Lib>().mats.contains_key("mytex_t/entity_only_2"));

        let sky_swapped = swap_material(&mut world, "skybox/old_sky", "skybox/new_sky", true).unwrap();
        assert_eq!(sky_swapped, 1);
        assert_eq!(world.resource::<Editor>().doc.world_key("skyname").as_deref(), Some("new_sky"));

        let _ = std::fs::remove_dir_all(&d);
    }
}
