//! «Красить»: the terrain textures the map can blend, as a palette of swatches. A Source terrain face shows two
//! textures (a WorldVertexTransition material: $basetexture and $basetexture2) mixed by per-vertex alpha; a swatch
//! is one such texture, and painting it onto a face either moves the alpha toward it (it is one of the face's two)
//! or swaps the face to another blend material of the map that pairs it with the texture already there.

use std::collections::HashMap;
use std::sync::{mpsc, Arc, Mutex};

use bevy::prelude::*;
use bevy_egui::egui;
use serde_json::{json, Value};

/// A blend material of the map: its name as written in the VMF and its two textures (paths under materials/,
/// without .vtf).
#[derive(Clone, Debug, PartialEq)]
pub struct Pair {
    pub mat: String,
    pub a: String,
    pub b: String,
}

#[derive(Clone, Debug)]
pub struct Swatch {
    pub tex: String,
    pub name: String,
    /// Mean colour, 0..1; grey when the texture could not be read.
    pub rgb: [f32; 3],
}

#[derive(Resource, Default)]
pub struct Palette {
    pub built: bool,
    pub pairs: Vec<Pair>,
    pub swatches: Vec<Swatch>,
    /// The terrain materials it was built from, and the terrain's change tick they were read at: another map, new
    /// ground or a face swapped to a material from another folder builds it again.
    pub(crate) key: Vec<String>,
    pub(crate) tick: Option<bevy::ecs::change_detection::Tick>,
    /// Colour word and mean colour of each texture read so far: a rebuild does not read the files again.
    pub(crate) seen: HashMap<String, (Option<&'static str>, [f32; 3])>,
    /// The terrain materials pairs were found for.
    pub(crate) pairs_for: Vec<String>,
    /// Textures added with «Другая…» (texture, the material it was picked as), newest first, and the world key
    /// value they were read from.
    pub extras: Vec<(String, String)>,
    pub(crate) extras_key: String,
}

impl Palette {
    /// The swatches some blend of the map has: the ones tools other than «Красить» can lay, as they make no blends.
    pub fn paired(&self) -> impl Iterator<Item = &Swatch> {
        self.swatches.iter().filter(|s| self.pairs.iter().any(|p| p.a == s.tex || p.b == s.tex))
    }
}

/// World key of the textures added to the palette: their materials, newest first, separated by ';'. Kept in the
/// map so the palette of this map comes back on open.
pub const KEY: &str = "rh_ground_paints";

/// How many added textures the palette keeps.
const EXTRAS: usize = 12;

/// The palette is read again on the next build: a blend material was just written.
pub fn invalidate(world: &mut World) {
    let mut p = world.resource_mut::<Palette>();
    p.built = false;
    p.pairs_for.clear();
}

/// The terrain's materials with which of their two textures show somewhere ("MAT|ab", "MAT|a-", …), sorted, when
/// the terrain changed since `tick`.
fn terrain_key(world: &World, tick: Option<bevy::ecs::change_detection::Tick>) -> Option<(Vec<String>, bevy::ecs::change_detection::Tick)> {
    let t = world.get_resource_ref::<crate::terrain::Terrain>()?;
    let now = t.last_changed();
    if tick == Some(now) {
        return None;
    }
    let mut k: Vec<String> = t
        .patches
        .iter()
        .map(|p| {
            let a = p.alpha.iter().any(|&x| x < 255.0 - SHOWS);
            let b = p.alpha.iter().any(|&x| x > SHOWS);
            format!("{}|{}{}", p.material.to_ascii_uppercase(), if a { 'a' } else { '-' }, if b { 'b' } else { '-' })
        })
        .collect();
    k.sort();
    k.dedup();
    Some((k, now))
}

pub fn add(app: &mut App) {
    app.init_resource::<Palette>();
}

fn tex_of(p: &str) -> String {
    p.trim_start_matches("materials/").trim_end_matches(".vtf").to_ascii_lowercase()
}

/// A short Russian name from the texture's file name; the file name itself when nothing matches.
pub fn name_of(tex: &str) -> String {
    let stem = tex.rsplit('/').next().unwrap_or(tex).to_ascii_lowercase();
    const WORDS: &[(&str, &str)] = &[
        ("grass", "трава"),
        ("moss", "мох"),
        ("gravel", "гравий"),
        ("pebble", "галька"),
        ("sand", "песок"),
        ("mud", "грязь"),
        ("clay", "глина"),
        ("snow", "снег"),
        ("ash", "пепел"),
        ("leaf", "листва"),
        ("leaves", "листва"),
        ("needle", "хвоя"),
        ("road", "дорога"),
        ("path", "тропа"),
        ("trail", "тропа"),
        ("cobble", "булыжник"),
        ("cave", "камень пещеры"),
        ("cliff", "скала"),
        ("rock", "камень"),
        ("stone", "камень"),
        ("dirt", "земля"),
        ("soil", "земля"),
        ("ground", "земля"),
        ("field", "поле"),
        ("concrete", "бетон"),
        ("asphalt", "асфальт"),
        ("brick", "кирпич"),
        ("tile", "плитка"),
        ("wood", "доски"),
        ("plank", "доски"),
        ("metal", "металл"),
        ("plaster", "штукатурка"),
        ("floor", "пол"),
    ];
    // a file name no word fits says nothing to a beginner: a plain word, told apart later by its colour
    WORDS.iter().find(|(w, _)| stem.contains(w)).map_or("покрытие".to_string(), |(_, n)| n.to_string())
}

/// A colour word for an RGBA picture, from its mean colour.
pub fn tone(px: &[u8]) -> &'static str {
    let n = (px.len() / 4).max(1) as f64;
    let mut m = [0.0f64; 3];
    for p in px.chunks_exact(4) {
        for k in 0..3 {
            m[k] += p[k] as f64 / n;
        }
    }
    let (r, g, b) = (m[0], m[1], m[2]);
    let hi = r.max(g).max(b);
    let lo = r.min(g).min(b);
    let sat = if hi > 0.0 { (hi - lo) / hi } else { 0.0 };
    if sat < 0.12 {
        return if hi > 150.0 { "светлая" } else if hi < 70.0 { "тёмная" } else { "серая" };
    }
    if g >= r && g > b {
        "зелёная"
    } else if r > g * 1.25 {
        "рыжая"
    } else if hi < 80.0 {
        "тёмная"
    } else {
        "бурая"
    }
}

fn names_now(s: &[Swatch]) -> impl Iterator<Item = &str> {
    s.iter().map(|x| x.name.as_str())
}

/// The colour word (feminine, as `tone` gives it) agreeing with the noun the name starts with.
fn agree(name: &str, t: &str) -> String {
    let noun = name.split(' ').next().unwrap_or(name);
    let stem = t.trim_end_matches("ая");
    match noun {
        "камень" | "гравий" | "мох" | "песок" | "снег" | "пепел" | "булыжник" | "бетон" | "асфальт" | "кирпич" | "металл" | "пол" => format!("{stem}{}", if stem.ends_with('ж') { "ий" } else { "ый" }),
        "поле" | "покрытие" => format!("{stem}ое"),
        "доски" => format!("{stem}ые"),
        _ => t.to_string(),
    }
}

/// Every blend material in the folders the map's terrain materials come from, the project's own and the terrain
/// materials themselves.
fn blends(vfs: &crate::vfs::Vfs, used: &[String]) -> Vec<Pair> {
    let mut names: Vec<String> = used.to_vec();
    let mut dirs: Vec<String> = Vec::new();
    for m in used {
        if let Some((d, _)) = m.to_ascii_lowercase().rsplit_once('/') {
            let d = format!("materials/{d}/");
            if !dirs.contains(&d) {
                dirs.push(d);
            }
        }
    }
    for d in &dirs {
        for f in vfs.list(d) {
            if let Some(n) = f.strip_suffix(".vmt") {
                let n = n.trim_start_matches("materials/").to_ascii_uppercase();
                if !names.contains(&n) {
                    names.push(n);
                }
            }
        }
    }
    // blends made in the project's own folder or the library join the palette even before the map uses them
    for f in vfs.project_files().into_iter().map(|(f, _)| f).chain(vfs.library_files(".vmt")) {
        if let Some(n) = f.strip_suffix(".vmt") {
            let n = n.trim_start_matches("materials/").to_ascii_uppercase();
            if !names.contains(&n) {
                names.push(n);
            }
        }
    }
    let mut pairs = Vec::new();
    for n in names {
        let d = crate::material::resolve(vfs, &n);
        if !d.shader.contains("worldvertextransition") {
            continue;
        }
        if let (Some(a), Some(b)) = (&d.base, &d.base2) {
            let (a, b) = (tex_of(a), tex_of(b));
            if a != b {
                pairs.push(Pair { mat: n, a, b });
            }
        }
    }
    pairs
}

/// The palette for the ground as it is now; built again when its materials or the textures that show change.
pub fn build(world: &mut World) {
    if !world.contains_resource::<crate::terrain::Terrain>() {
        return;
    }
    let extras_now = world.get_resource::<crate::editor::Editor>().and_then(|e| e.doc.world_key(KEY)).unwrap_or_default();
    let tick = world.resource::<Palette>().tick;
    let fresh = terrain_key(world, tick);
    {
        let mut p = world.resource_mut::<Palette>();
        let same_extras = p.extras_key == extras_now;
        let key = match fresh {
            Some((key, now)) => {
                p.tick = Some(now);
                key
            }
            None if p.built && same_extras => return,
            None => p.key.clone(),
        };
        if p.built && p.key == key && same_extras {
            return;
        }
        p.key = key;
        p.extras_key = extras_now.clone();
    }
    let vfs = world.resource::<crate::assets::Lib>().vfs.clone();
    let used: Vec<String> = world.get_resource::<crate::terrain::Terrain>().map_or(vec![], |t| {
        let mut n: std::collections::HashMap<String, usize> = Default::default();
        for p in &t.patches {
            *n.entry(p.material.to_ascii_uppercase()).or_default() += 1;
        }
        let mut v: Vec<(String, usize)> = n.into_iter().collect();
        v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        v.into_iter().map(|x| x.0).collect()
    });
    let mut used_set = used.clone();
    used_set.sort();
    // the blends follow the materials only: painting that changes which texture shows reuses them
    let cached = {
        let p = world.resource::<Palette>();
        (p.built && p.pairs_for == used_set).then(|| p.pairs.clone())
    };
    let pairs = match cached {
        Some(p) => p,
        None => blends(&vfs, &used),
    };
    world.resource_mut::<Palette>().pairs_for = used_set;
    // only what can go on this ground: its own textures and those a blend pairs with one of them (a stock folder
    // holds dozens of blends, most of which no face here could take)
    let key = world.resource::<Palette>().key.clone();
    let mut on_ground: std::collections::HashSet<&String> = Default::default();
    for k in &key {
        let Some((m, shows)) = k.rsplit_once('|') else { continue };
        if let Some(p) = pairs.iter().find(|p| p.mat.eq_ignore_ascii_case(m)) {
            if shows.starts_with('a') {
                on_ground.insert(&p.a);
            }
            if shows.ends_with('b') {
                on_ground.insert(&p.b);
            }
        }
    }
    let mut swatches: Vec<Swatch> = Vec::new();
    for p in &pairs {
        if !on_ground.contains(&p.a) && !on_ground.contains(&p.b) {
            continue;
        }
        for t in [&p.a, &p.b] {
            if !swatches.iter().any(|s| &s.tex == t) {
                swatches.push(Swatch { tex: t.clone(), name: name_of(t), rgb: [0.5; 3] });
            }
        }
    }
    // the textures added by hand come first, newest first, whether or not a blend has them yet
    let extras = extras_of(&vfs, &extras_now);
    swatches.retain(|s| !extras.iter().any(|(t, _)| *t == s.tex));
    for (i, (t, m)) in extras.iter().enumerate() {
        swatches.insert(i, Swatch { tex: t.clone(), name: extra_name(t, m), rgb: [0.5; 3] });
    }
    world.resource_mut::<Palette>().extras = extras;
    // texture file names are often generic or wrong («grass» that is leaf litter): textures sharing a name are told
    // apart by their colour, and a numeral is the last resort
    let mut tones: Vec<Option<&str>> = Vec::new();
    let mut seen = std::mem::take(&mut world.resource_mut::<Palette>().seen);
    for s in swatches.iter_mut() {
        let (t, rgb) = seen.entry(s.tex.clone()).or_insert_with(|| {
            let px = vfs.read(&format!("materials/{}.vtf", s.tex)).and_then(|b| crate::texture::load_small_rgba(&b, 16)).map(|(_, _, px, _)| px);
            let mut m = [0.5f32; 3];
            if let Some(p) = &px {
                let n = (p.len() / 4).max(1) as f32;
                m = [0.0; 3];
                for q in p.chunks_exact(4) {
                    for k in 0..3 {
                        m[k] += q[k] as f32 / 255.0 / n;
                    }
                }
            }
            (px.as_ref().map(|p| tone(p)), m)
        });
        tones.push(*t);
        s.rgb = *rgb;
    }
    world.resource_mut::<Palette>().seen = seen;
    let names: Vec<String> = swatches.iter().map(|s| s.name.clone()).collect();
    for (i, s) in swatches.iter_mut().enumerate() {
        let shared = names.iter().filter(|n| **n == names[i]).count() > 1;
        if names[i] == "трава" && tones[i].is_some_and(|t| t != "зелёная") {
            s.name = "лесная подстилка".into();
        } else if let (true, Some(t)) = (shared, tones[i]) {
            s.name = format!("{} {}", names[i], agree(&names[i], t));
        }
    }
    for i in 0..swatches.len() {
        let same = names_now(&swatches[..i]).filter(|n| *n == swatches[i].name || n.strip_prefix(swatches[i].name.as_str()).is_some_and(|r| r.starts_with(' ') && r[1..].parse::<u32>().is_ok())).count();
        if same > 0 {
            swatches[i].name = format!("{} {}", swatches[i].name, same + 1);
        }
    }
    let mut p = world.resource_mut::<Palette>();
    p.pairs = pairs;
    p.swatches = swatches;
    p.built = true;
}

/// What painting swatch `s` does to a face of material `mat` with these alphas.
#[derive(Clone, Debug, PartialEq)]
pub enum Plan {
    /// Move the alpha toward this value (0: first texture, 255: second).
    Alpha(f64),
    /// Take another blend material first; `flip` turns the alphas over so the kept texture stays where it was.
    Swap { mat: String, flip: bool, to: f64 },
    /// Both textures show here and neither may go: ask which one the swatch replaces.
    Ask { a: String, b: String },
    /// Nothing to do, with the reason for the owner.
    No(String),
}

/// Alpha below this shows only the first texture, above 255 minus it only the second.
const SHOWS: f64 = 8.0;

pub fn pair_of<'a>(pairs: &'a [Pair], mat: &str) -> Option<&'a Pair> {
    pairs.iter().find(|p| p.mat.eq_ignore_ascii_case(mat))
}

/// `allow`: (swatch, texture it may replace) the owner agreed to.
pub fn plan(pairs: &[Pair], mat: &str, alpha: &[f64], s: &str, allow: &[(String, String)]) -> Plan {
    let Some(p) = pair_of(pairs, mat) else {
        return Plan::No(format!("у этой земли нет второй текстуры ({mat})"));
    };
    if s == p.a {
        return Plan::Alpha(0.0);
    }
    if s == p.b {
        return Plan::Alpha(255.0);
    }
    let Some(keep) = keep_of(p, alpha, s, allow) else {
        return Plan::Ask { a: p.a.clone(), b: p.b.clone() };
    };
    let Some(q) = pairs.iter().find(|q| (q.a == *keep && q.b == s) || (q.b == *keep && q.a == s)) else {
        // texture paths: the card shows them by their swatch names
        return Plan::No(format!("в материалах карты нет смеси «{keep}» и «{s}» — здесь эта текстура не ляжет"));
    };
    let was_first = *keep == p.a;
    let now_first = q.a == *keep;
    Plan::Swap { mat: q.mat.clone(), flip: was_first != now_first, to: if q.a == s { 0.0 } else { 255.0 } }
}

/// The texture of blend `p` that stays when swatch `s` goes on: the one that shows alone, or the one the owner
/// keeps; None when both show and nothing was chosen.
fn keep_of<'a>(p: &'a Pair, alpha: &[f64], s: &str, allow: &[(String, String)]) -> Option<&'a String> {
    let shows_a = alpha.iter().any(|&x| x < 255.0 - SHOWS);
    let shows_b = alpha.iter().any(|&x| x > SHOWS);
    let may = |t: &str| allow.iter().any(|(w, r)| w == s && r == t);
    match (shows_a, shows_b) {
        (true, false) => Some(&p.a),
        (false, true) => Some(&p.b),
        _ if may(&p.b) => Some(&p.a),
        _ if may(&p.a) => Some(&p.b),
        _ => None,
    }
}

/// The texture to pair with swatch `s` in a new blend, when only a missing blend stops it going onto this face.
pub fn needs_blend(pairs: &[Pair], mat: &str, alpha: &[f64], s: &str, allow: &[(String, String)]) -> Option<String> {
    let p = pair_of(pairs, mat)?;
    if s == p.a || s == p.b {
        return None;
    }
    let keep = keep_of(p, alpha, s, allow)?;
    (!pairs.iter().any(|q| (q.a == *keep && q.b == s) || (q.b == *keep && q.a == s))).then(|| keep.clone())
}

/// The world key value as (texture, material) pairs, unreadable materials left out.
fn extras_of(vfs: &crate::vfs::Vfs, key: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for m in key.split(';').map(str::trim).filter(|m| !m.is_empty()) {
        if let Some(t) = texture_of(vfs, m) {
            if !out.iter().any(|(x, _)| *x == t) {
                out.push((t, m.to_string()));
            }
        }
    }
    out
}

/// The picture a material shows, as a swatch texture: its first texture, a blend's included.
pub fn texture_of(vfs: &crate::vfs::Vfs, mat: &str) -> Option<String> {
    let d = crate::material::resolve(vfs, &crate::vfs::normalize(mat));
    d.base.as_deref().map(tex_of).filter(|t| vfs.exists(&format!("materials/{t}.vtf")))
}

/// An added texture's name: the owner's title of its material, a word from its file name, or the file name.
fn extra_name(tex: &str, mat: &str) -> String {
    if let Some(t) = crate::content::material_title(mat).filter(|t| !t.trim().is_empty()) {
        return t.trim().to_string();
    }
    let n = name_of(tex);
    if n != "покрытие" {
        return n;
    }
    tex.rsplit('/').next().unwrap_or(tex).replace('_', " ")
}

/// The blend material file for `a` ($basetexture) and `b` ($basetexture2), each with its surface.
pub fn blend_vmt(a: &str, sa: &str, b: &str, sb: &str) -> String {
    format!("\"WorldVertexTransition\"\r\n{{\r\n\t\"$basetexture\" \"{a}\"\r\n\t\"$surfaceprop\" \"{sa}\"\r\n\t\"$basetexture2\" \"{b}\"\r\n\t\"$surfaceprop2\" \"{sb}\"\r\n}}\r\n")
}

/// The file name of the map's blend of `a` and `b`: readable, and told apart by a hash of the two paths and their
/// tilings (`salt`) when two textures share a file name.
pub fn blend_leaf(a: &str, b: &str, salt: &str) -> String {
    let stem = |t: &str| crate::content::import::slug(t.rsplit('/').next().unwrap_or(t));
    let h = format!("{a}|{b}|{salt}").bytes().fold(2166136261u32, |h, c| (h ^ c as u32).wrapping_mul(16777619));
    format!("blend_{}_{}_{:06x}", stem(a), stem(b), h & 0xff_ffff)
}

/// Writes the map's own blend of `keep` and `with` beside the map (the build packs it with the map) and reads the
/// palette again. The material's name.
pub fn make_blend(world: &mut World, keep: &str, with: &str) -> Result<String, String> {
    let vfs = world.resource::<crate::assets::Lib>().vfs.clone();
    let (pairs, extras) = {
        let p = world.resource::<Palette>();
        (p.pairs.clone(), p.extras.clone())
    };
    let surface = |t: &str| -> String {
        let of_pair = pairs.iter().find_map(|p| {
            let k = if p.a == t { "$surfaceprop" } else if p.b == t { "$surfaceprop2" } else { return None };
            crate::material::param(&vfs, &p.mat, k)
        });
        of_pair
            .or_else(|| extras.iter().find(|(x, _)| x == t).and_then(|(_, m)| crate::material::param(&vfs, m, "$surfaceprop")))
            .filter(|s| !s.trim().is_empty() && !s.contains('"'))
            .unwrap_or_else(|| "dirt".into())
    };
    // each texture keeps the tiling its own material gives it, so the kept one does not shift on the square
    let transform = |t: &str| -> Option<String> {
        let of_pair = pairs.iter().find_map(|p| {
            let k = if p.a == t { "$basetexturetransform" } else if p.b == t { "$basetexturetransform2" } else { return None };
            Some(crate::material::param(&vfs, &p.mat, k))
        });
        let v = match of_pair {
            Some(v) => v,
            None => extras.iter().find(|(x, _)| x == t).and_then(|(_, m)| crate::material::param(&vfs, m, "$basetexturetransform")),
        };
        v.filter(|s| !s.trim().is_empty() && !s.contains('"'))
    };
    let (xa, xb) = (transform(keep), transform(with));
    let mut text = blend_vmt(keep, &surface(keep), with, &surface(with));
    let extra: String = [("$basetexturetransform", &xa), ("$basetexturetransform2", &xb)]
        .iter()
        .filter_map(|(k, v)| v.as_ref().map(|v| format!("\t\"{k}\" \"{v}\"\r\n")))
        .collect();
    if !extra.is_empty() {
        text = text.trim_end().trim_end_matches('}').to_string() + &extra + "}\r\n";
    }
    let leaf = blend_leaf(keep, with, &format!("{}|{}", xa.as_deref().unwrap_or(""), xb.as_deref().unwrap_or("")));
    let names = world.resource::<crate::ui::UiState>().terrain.swatches.clone();
    let name = |t: &str| names.iter().find(|(x, _)| x == t).map_or_else(|| name_of(t), |(_, n)| n.clone());
    let title = format!("Смесь: {} и {}", name(keep), name(with));
    let unsaved = "Своя текстура ложится на землю через материал этой карты, его файл кладётся рядом с картой. Сохраните карту в файл и покрасьте снова.";
    let m = crate::groundsel::map_material(world, &leaf, &text, &title, unsaved)?;
    invalidate(world);
    build(world);
    if pair_of(&world.resource::<Palette>().pairs, &m).is_none() {
        return Err(format!("Материал смеси {m} записан, но редактор его не видит — откройте карту заново"));
    }
    crate::wlog!("краска: смесь {keep} + {with} — {m}");
    Ok(m)
}

/// «Другая…»: the texture of `mat` joins the palette of this map, first, and goes into the hand.
fn add_extra(world: &mut World, mat: &str) -> crate::actions::ActionResult {
    let mat = crate::vfs::normalize(mat.trim()).trim_start_matches("materials/").trim_end_matches(".vmt").to_string();
    if mat.is_empty() || mat.contains(['"', ';']) {
        return Err("material".into());
    }
    let (Some(vfs), true) = (world.get_resource::<crate::assets::Lib>().map(|l| l.vfs.clone()), world.contains_resource::<crate::editor::Editor>()) else {
        return Err("карта ещё не открыта".into());
    };
    let Some(tex) = texture_of(&vfs, &mat) else {
        return Err(format!("У материала «{mat}» нет картинки, которой можно красить землю — выберите другой"));
    };
    let was = world.resource::<crate::editor::Editor>().doc.world_key(KEY).unwrap_or_default();
    let mut list: Vec<String> = vec![mat.clone()];
    for m in was.split(';').map(str::trim).filter(|m| !m.is_empty()) {
        if !m.eq_ignore_ascii_case(&mat) && texture_of(&vfs, m).is_none_or(|t| t != tex) && list.len() < EXTRAS {
            list.push(m.to_string());
        }
    }
    let now = list.join(";");
    if now != was {
        crate::editor::apply_world_key_stroke(world, "Текстура в палитре земли", KEY, Some(now), None)?;
    }
    share(world);
    let mut u = world.resource_mut::<crate::ui::UiState>();
    u.terrain.swatch = Some(tex.clone());
    u.terrain.ask = None;
    u.terrain.note = None;
    Ok(json!({"texture": tex, "material": mat}))
}

/// The texture showing most at the vertex of patch `p` nearest to (x, y): the eyedropper.
pub fn texture_at(pairs: &[Pair], p: &crate::terrain::Patch, x: f64, y: f64) -> Option<String> {
    let q = pair_of(pairs, &p.material)?;
    let k = (0..p.pos.len()).min_by(|&i, &j| {
        let d = |k: usize| (p.pos[k][0] - x).powi(2) + (p.pos[k][1] - y).powi(2);
        d(i).total_cmp(&d(j))
    })?;
    Some(if p.alpha[k] < 127.5 { q.a.clone() } else { q.b.clone() })
}

/// The brush text with side `side`'s material set to `mat`.
pub fn set_material(text: &str, side: usize, mat: &str) -> String {
    set_material_sized(text, side, mat, |_, _| None)
}

/// `set_material`, scaling the face's texture coordinates by `factor(old, new)` (u, v) when it gives one, so the
/// texture both blends share keeps its size on the ground.
pub fn set_material_sized(text: &str, side: usize, mat: &str, factor: impl Fn(&str, &str) -> Option<(f64, f64)>) -> String {
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let mut lines: Vec<String> = text.split(nl).map(|l| l.to_string()).collect();
    let spans = {
        let v: Vec<&str> = lines.iter().map(|l| l.as_str()).collect();
        crate::disp_make::side_spans(&v)
    };
    let Some(s) = spans.get(side) else { return text.to_string() };
    if s.material.eq_ignore_ascii_case(mat) {
        return text.to_string();
    }
    let m = factor(&s.material, mat).filter(|m| (m.0 - 1.0).abs() > 1e-9 || (m.1 - 1.0).abs() > 1e-9);
    for l in &mut lines[s.start..=s.end] {
        let Some((k, v)) = crate::disp_make::kv(l).map(|(k, v)| (k.to_string(), v.to_string())) else { continue };
        let indent = l[..l.len() - l.trim_start().len()].to_string();
        match (k.as_str(), m) {
            ("material", _) => *l = format!("{indent}\"material\" \"{mat}\""),
            ("uaxis", Some((f, _))) | ("vaxis", Some((_, f))) => {
                if let Some(a) = rescale_axis(&v, f) {
                    *l = format!("{indent}\"{k}\" \"{a}\"");
                }
            }
            _ => {}
        }
    }
    lines.join(nl)
}

/// "[x y z shift] scale" with the texture coordinate it gives multiplied by `m`.
fn rescale_axis(v: &str, m: f64) -> Option<String> {
    let (vec, scale) = v.trim().strip_prefix('[')?.split_once(']')?;
    let n: Vec<f64> = vec.split_whitespace().map(|t| t.parse().ok()).collect::<Option<_>>()?;
    let scale: f64 = scale.trim().parse().ok()?;
    let [x, y, z, shift] = n[..] else { return None };
    let f = |v: f64| {
        let s = format!("{:.6}", v);
        let s = s.trim_end_matches('0').trim_end_matches('.');
        if s == "-0" { "0".to_string() } else { s.to_string() }
    };
    Some(format!("[{} {} {} {}] {}", f(x), f(y), f(z), f(shift * m), f(scale / m)))
}

/// How a blend tiles its two textures: the first texture's size, and per texture (path, u and v scale of its
/// transform).
struct Tiling {
    size: (f64, f64),
    tex: [(String, (f64, f64)); 2],
}

fn tiling(vfs: &crate::vfs::Vfs, mat: &str) -> Option<Tiling> {
    let d = crate::material::resolve(vfs, &crate::vfs::normalize(mat));
    let (b1, b2) = (d.base.clone()?, d.base2.clone()?);
    let (w, h) = vfs.read(&b1).and_then(|b| crate::texture::vtf_size(&b))?;
    // a transform without rotation: its scales are the lengths of its columns
    let sc = |x: Option<[f32; 6]>| x.map_or((1.0, 1.0), |m| ((m[0] as f64).hypot(m[3] as f64), (m[1] as f64).hypot(m[4] as f64)));
    Some(Tiling { size: (w as f64, h as f64), tex: [(b1, sc(d.xf1)), (b2, sc(d.xf2))] })
}

/// The factor for `set_material_sized` that keeps the texture `old` and `new` share tiled as it was. Texture
/// coordinates are divided by the first texture's size and then scaled by each texture's own transform, in the
/// game as in the editor, so two blends of the same texture can show it at different sizes.
pub fn keep_factor(vfs: &crate::vfs::Vfs, old: &str, new: &str) -> Option<(f64, f64)> {
    let (o, n) = (tiling(vfs, old)?, tiling(vfs, new)?);
    let (so, sn) = o.tex.iter().find_map(|(t, s)| n.tex.iter().find(|(u, _)| u == t).map(|(_, r)| (*s, *r)))?;
    Some((so.0 / o.size.0 / (sn.0 / n.size.0), so.1 / o.size.1 / (sn.1 / n.size.1)))
}
/// Swatch pictures, loaded off the main thread from the textures themselves. Shared (cheap to clone) so the brush
/// settings can carry it into the tool card.
#[derive(Clone, Default)]
pub struct Thumbs(Arc<Mutex<ThumbCache>>);

impl std::fmt::Debug for Thumbs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Thumbs")
    }
}

type Img = Option<(u32, u32, Vec<u8>)>;

#[derive(Default)]
struct ThumbCache {
    vfs: Option<Arc<crate::vfs::Vfs>>,
    tx: Option<mpsc::Sender<String>>,
    rx: Option<mpsc::Receiver<(String, Img)>>,
    have: HashMap<String, Option<egui::TextureHandle>>,
}

impl Thumbs {
    pub fn set_vfs(&self, vfs: Arc<crate::vfs::Vfs>) {
        if let Ok(mut c) = self.0.lock() {
            if c.vfs.is_none() {
                c.vfs = Some(vfs);
            }
        }
    }

    pub fn get(&self, ctx: &egui::Context, tex: &str) -> Option<egui::TextureId> {
        let mut c = self.0.lock().ok()?;
        if c.tx.is_none() {
            let vfs = c.vfs.clone()?;
            let (tx, rx) = mpsc::channel::<String>();
            let (btx, brx) = mpsc::channel();
            std::thread::spawn(move || {
                while let Ok(t) = rx.recv() {
                    let img = vfs.read(&format!("materials/{t}.vtf")).and_then(|b| crate::texture::load_small_rgba(&b, 128)).map(|(w, h, px, _)| (w, h, px));
                    if btx.send((t, img)).is_err() {
                        break;
                    }
                }
            });
            c.tx = Some(tx);
            c.rx = Some(brx);
        }
        let got: Vec<(String, Img)> = c.rx.as_ref().map(|r| r.try_iter().collect()).unwrap_or_default();
        for (t, img) in got {
            let h = img.map(|(w, h, px)| ctx.load_texture(format!("swatch:{t}"), egui::ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &px), egui::TextureOptions::LINEAR));
            c.have.insert(t, h);
        }
        match c.have.get(tex) {
            Some(h) => h.as_ref().map(|h| h.id()),
            None => {
                if let Some(tx) = &c.tx {
                    let _ = tx.send(tex.to_string());
                }
                c.have.insert(tex.to_string(), None);
                None
            }
        }
    }
}

/// Keeps the swatch list of the brush settings in step with the palette. A texture in hand that the new palette
/// lacks is put down, and the «Авто-краска» roles are chosen again.
pub fn share(world: &mut World) {
    build(world);
    let (sw, paired): (Vec<(String, String)>, Vec<(String, String)>) = {
        let p = world.resource::<Palette>();
        (p.swatches.iter().map(|s| (s.tex.clone(), s.name.clone())).collect(), p.paired().map(|s| (s.tex.clone(), s.name.clone())).collect())
    };
    {
        let t = &world.resource::<crate::ui::UiState>().terrain;
        if t.swatches == sw && t.paired == paired {
            return;
        }
    }
    let vfs = world.resource::<crate::assets::Lib>().vfs.clone();
    let mut u = world.resource_mut::<crate::ui::UiState>();
    let t = &mut u.terrain;
    t.thumbs.set_vfs(vfs);
    let has = |x: &Option<String>| x.as_ref().is_none_or(|x| sw.iter().any(|(s, _)| s == x));
    let has_paired = |x: &Option<String>| x.as_ref().is_none_or(|x| paired.iter().any(|(s, _)| s == x));
    if !has(&t.swatch) {
        t.swatch = None;
    }
    if !has_paired(&t.path_swatch) {
        t.path_swatch = None;
    }
    if t.auto_roles.iter().any(|r| !has_paired(r)) || paired.is_empty() {
        t.auto_roles = [None, None, None, None];
    }
    t.ask = None;
    t.swatches = sw;
    t.paired = paired;
}

/// The «Красить» part of the tool card: big swatches, soft or hard edge, and the question when a face already
/// has two textures.
pub fn card(ui: &mut egui::Ui, t: &mut crate::sculpt::SculptUi) {
    use crate::ui::{prop, theme};
    if t.swatches.is_empty() {
        prop::note(ui, "У земли этой карты нет смесей текстур — палитры нет");
        return;
    }
    let ctx = ui.ctx().clone();
    // four to a row, the name in up to two lines under the picture
    let side = ((ui.available_width() - 3.0 * 6.0) / 4.0).floor().clamp(56.0, 96.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
        for (i, (tex, name)) in t.swatches.clone().iter().enumerate() {
            let on = t.swatch.as_deref() == Some(tex.as_str());
            let (r, resp) = ui.allocate_exact_size(egui::vec2(side, side + 34.0), egui::Sense::click());
            let img = egui::Rect::from_min_size(r.min, egui::vec2(side, side));
            match t.thumbs.get(&ctx, tex) {
                Some(id) => ui.painter().image(id, img, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE),
                None => ui.painter().rect_filled(img, 4.0, theme::BG),
            };
            let edge = if on { egui::Stroke::new(3.0, theme::ACCENT) } else { egui::Stroke::new(1.0, if resp.hovered() { theme::ACCENT } else { theme::LINE }) };
            ui.painter().rect_stroke(img, 4.0, edge, egui::StrokeKind::Inside);
            let mut job = egui::text::LayoutJob::simple(name.clone(), egui::FontId::proportional(12.5), if on { theme::ACCENT } else { theme::TEXT }, side);
            job.halign = egui::Align::Center;
            job.wrap.max_rows = 2;
            let g = ui.painter().layout_job(job);
            ui.painter().galley(egui::pos2(r.center().x, img.bottom() + 3.0), g, theme::TEXT);
            theme::mark(&ctx, format!("paint:swatch:{i}"), r);
            if resp.on_hover_text(format!("Красить: {name}")).clicked() {
                t.swatch = Some(tex.clone());
                t.ask = None;
                t.note = None;
            }
        }
        let (r, resp) = ui.allocate_exact_size(egui::vec2(side, side + 34.0), egui::Sense::click());
        let img = egui::Rect::from_min_size(r.min, egui::vec2(side, side));
        let hot = resp.hovered() || t.pick_other.is_some();
        ui.painter().rect_filled(img, 4.0, theme::BG);
        ui.painter().rect_stroke(img, 4.0, egui::Stroke::new(1.0, if hot { theme::ACCENT } else { theme::LINE }), egui::StrokeKind::Inside);
        ui.painter().text(img.center(), egui::Align2::CENTER_CENTER, "+", egui::FontId::proportional(side * 0.45), if hot { theme::ACCENT } else { theme::TEXT });
        ui.painter().text(egui::pos2(r.center().x, img.bottom() + 3.0), egui::Align2::CENTER_TOP, "Другая…", egui::FontId::proportional(12.5), if hot { theme::ACCENT } else { theme::TEXT });
        theme::mark(&ctx, "paint:other", r);
        if resp.on_hover_text("Красить любой текстурой: из игры или своей").clicked() {
            t.pick_other = Some(false);
        }
    });
    if let (Some((a, b)), Some(s)) = (t.ask.clone(), t.swatch.clone()) {
        let (na, nb, ns) = (name_of_in(t, &a), name_of_in(t, &b), name_of_in(t, &s));
        prop::warn_plain(ui, format!("На одном квадрате земли бывает только две текстуры, а здесь уже {na} и {nb}. Какую заменить на «{ns}»? Замена — на всём квадрате. Чтобы сохранить обе, красьте «{ns}» на соседнем квадрате."));
        prop::buttons(ui, |ui| {
            for (tex, label, mark) in [(&a, format!("Вместо «{na}»"), "paint:replace:a"), (&b, format!("Вместо «{nb}»"), "paint:replace:b")] {
                let r = ui.button(label);
                theme::mark(ui.ctx(), mark, r.rect);
                if r.clicked() {
                    t.allow.retain(|(w, _)| *w != s);
                    t.allow.push((s.clone(), tex.clone()));
                    t.ask = None;
                }
            }
            let r = ui.button("Не менять");
            theme::mark(ui.ctx(), "paint:keep", r.rect);
            if r.clicked() {
                t.ask = None;
            }
        });
    } else if let Some(n) = &t.note {
        let mut n = n.clone();
        for (tex, name) in &t.swatches {
            n = n.replace(&format!("«{tex}»"), &format!("«{name}»"));
        }
        prop::note(ui, n);
    }
    prop::note(ui, "Alt + {mouse:left} по земле — взять её текстуру");
}

fn name_of_in(t: &crate::sculpt::SculptUi, tex: &str) -> String {
    t.swatches.iter().find(|(x, _)| x == tex).map_or_else(|| name_of(tex), |(_, n)| n.clone())
}

pub fn report(world: &World) -> Value {
    let p = world.resource::<Palette>();
    json!({
        "pairs": p.pairs.iter().map(|x| json!([x.mat, x.a, x.b])).collect::<Vec<_>>(),
        "swatches": p.swatches.iter().map(|s| json!([s.tex, s.name])).collect::<Vec<_>>(),
        "extras": p.extras.iter().map(|x| json!([x.0, x.1])).collect::<Vec<_>>(),
        "rgb": p.swatches.iter().map(|s| (s.tex.clone(), s.rgb)).collect::<std::collections::BTreeMap<_, _>>(),
    })
}

pub fn op(world: &mut World, r: &crate::disp_make::DispReq) -> crate::actions::ActionResult {
    match r.op.as_str() {
        "palette" => {
            build(world);
            Ok(report(world))
        }
        "paint_add" => add_extra(world, r.material.as_deref().ok_or("material")?),
        o => Err(format!("unknown paint op {o}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs() -> Vec<Pair> {
        let p = |m: &str, a: &str, b: &str| Pair { mat: m.into(), a: a.into(), b: b.into() };
        vec![p("FIELD_G", "dirt", "ground"), p("FOREST_G", "grass", "ground"), p("ROCK_G", "rock", "ground")]
    }

    #[test]
    fn plans() {
        let ps = pairs();
        assert_eq!(plan(&ps, "field_g", &[0.0, 0.0], "ground", &[]), Plan::Alpha(255.0));
        // only the ground shows: grass takes the dirt's place, alphas stay
        assert_eq!(plan(&ps, "FIELD_G", &[255.0, 250.0], "grass", &[]), Plan::Swap { mat: "FOREST_G".into(), flip: false, to: 0.0 });
        // only the dirt shows: there is no dirt + grass blend
        assert!(matches!(plan(&ps, "FIELD_G", &[0.0, 3.0], "grass", &[]), Plan::No(_)));
        // both show: ask, then follow the answer
        assert_eq!(plan(&ps, "FIELD_G", &[0.0, 255.0], "rock", &[]), Plan::Ask { a: "dirt".into(), b: "ground".into() });
        assert_eq!(plan(&ps, "FIELD_G", &[0.0, 255.0], "rock", &[("rock".into(), "dirt".into())]), Plan::Swap { mat: "ROCK_G".into(), flip: false, to: 0.0 });
        assert!(matches!(plan(&ps, "NOPE", &[0.0], "rock", &[]), Plan::No(_)));
    }

    #[test]
    fn a_texture_without_a_blend_asks_for_one_with_the_texture_that_stays() {
        let ps = pairs();
        // only the dirt shows: a blend of dirt and grass is wanted
        assert_eq!(needs_blend(&ps, "FIELD_G", &[0.0, 3.0], "grass", &[]), Some("dirt".into()));
        // a texture of the face itself, or a blend already there: nothing to make
        assert_eq!(needs_blend(&ps, "FIELD_G", &[0.0, 3.0], "dirt", &[]), None);
        assert_eq!(needs_blend(&ps, "FIELD_G", &[255.0, 250.0], "grass", &[]), None);
        // both show and the owner has not said which goes: the question comes first
        assert_eq!(needs_blend(&ps, "FIELD_G", &[0.0, 255.0], "mine/red", &[]), None);
        assert_eq!(needs_blend(&ps, "FIELD_G", &[0.0, 255.0], "mine/red", &[("mine/red".into(), "dirt".into())]), Some("ground".into()));
        // with the new blend the face swaps to it
        let mut more = ps.clone();
        more.push(Pair { mat: "RH_X/BLEND".into(), a: "dirt".into(), b: "mine/red".into() });
        assert_eq!(plan(&more, "FIELD_G", &[0.0, 3.0], "mine/red", &[]), Plan::Swap { mat: "RH_X/BLEND".into(), flip: false, to: 255.0 });
    }

    #[test]
    fn a_blend_file_names_both_textures() {
        let v = blend_vmt("nature/grass", "grass", "mytex_1/red", "brick");
        assert!(v.starts_with("\"WorldVertexTransition\"") && v.contains("\"$basetexture\" \"nature/grass\"") && v.contains("\"$basetexture2\" \"mytex_1/red\""));
        let a = blend_leaf("nature/grass", "mytex_1/red", "|");
        assert!(a.starts_with("blend_grass_red_"), "{a}");
        // same file names from other folders, or another tiling, get another file
        assert_ne!(a, blend_leaf("other/grass", "mytex_1/red", "|"));
        assert_ne!(a, blend_leaf("nature/grass", "mytex_1/red", "scale 2 2|"));
        assert_eq!(a, blend_leaf("nature/grass", "mytex_1/red", "|"));
    }

    #[test]
    fn colour_words() {
        assert_eq!(agree("камень", "серая"), "серый");
        assert_eq!(agree("камень пещеры", "рыжая"), "рыжий");
        assert_eq!(agree("поле", "бурая"), "бурое");
        assert_eq!(agree("земля", "зелёная"), "зелёная");
        assert_eq!(tone(&[40, 120, 30, 255]), "зелёная");
        assert_eq!(tone(&[128, 128, 126, 255]), "серая");
    }

    #[test]
    fn material_line() {
        let t = "\tsolid\n\t{\n\t\t\"id\" \"1\"\n\t\tside\n\t\t{\n\t\t\t\"id\" \"2\"\n\t\t\t\"plane\" \"(0 0 0) (1 0 0) (1 1 0)\"\n\t\t\t\"material\" \"A/B\"\n\t\t}\n\t}";
        let n = set_material(t, 0, "C/D");
        assert_eq!(n, t.replace("A/B", "C/D"));
        assert_eq!(set_material(&n, 0, "c/d"), n);
    }

    #[test]
    fn a_swap_to_a_smaller_first_texture_keeps_the_texels_in_place() {
        let t = "\tsolid\n\t{\n\t\t\"id\" \"1\"\n\t\tside\n\t\t{\n\t\t\t\"id\" \"2\"\n\t\t\t\"plane\" \"(0 0 0) (1 0 0) (1 1 0)\"\n\t\t\t\"material\" \"A/B\"\n\t\t\t\"uaxis\" \"[1 0 0 16] 0.25\"\n\t\t\t\"vaxis\" \"[0 -1 0 -8] 0.25\"\n\t\t}\n\t}";
        let size = |_: &str, _: &str| Some((0.5, 1.0));
        let n = set_material_sized(t, 0, "C/D", size);
        assert!(n.contains("\"uaxis\" \"[1 0 0 8] 0.5\""), "{n}");
        // the height is the same size: v stays
        assert!(n.contains("\"vaxis\" \"[0 -1 0 -8] 0.25\""), "{n}");
        // and back gives the original
        let back = |_: &str, _: &str| Some((2.0, 1.0));
        assert_eq!(set_material_sized(&n, 0, "A/B", back), t);
    }
}
