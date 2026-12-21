//! «Красить»: the terrain textures the map can blend, as a palette of swatches. A Source terrain face shows two
//! textures (a WorldVertexTransition material: $basetexture and $basetexture2) mixed by per-vertex alpha; a swatch
//! is one such texture, and painting it onto a face either moves the alpha toward it (it is one of the face's two)
//! or swaps the face to another blend material of the map that pairs it with the texture already there.

use std::collections::{BTreeSet, HashMap};
use std::path::Path;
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
    /// Specific source material when added via «Другая…»; None for plain ground textures.
    pub mat: Option<String>,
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

/// True when `name` is a companion `*_pbr.vmt` material (never listed as a blend or paint tile of its own).
fn is_pbr_mat(name: &str) -> bool {
    let n = crate::vfs::normalize(name);
    let n = n.trim_start_matches("materials/").trim_end_matches(".vmt");
    n.ends_with("_pbr")
}

/// Every blend material in the folders the map's terrain materials come from, the project's own and the terrain
/// materials themselves.
fn blends(vfs: &crate::vfs::Vfs, used: &[String]) -> Vec<Pair> {
    let mut names: Vec<String> = used.iter().filter(|m| !is_pbr_mat(m)).cloned().collect();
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
                if !is_pbr_mat(&n) && !names.contains(&n) {
                    names.push(n);
                }
            }
        }
    }
    // blends made in the project's own folder or the library join the palette even before the map uses them
    for f in vfs.project_files().into_iter().map(|(f, _)| f).chain(vfs.library_files(".vmt")) {
        if let Some(n) = f.strip_suffix(".vmt") {
            let n = n.trim_start_matches("materials/").to_ascii_uppercase();
            if !is_pbr_mat(&n) && !names.contains(&n) {
                names.push(n);
            }
        }
    }
    let mut pairs = Vec::new();
    for n in names {
        if is_pbr_mat(&n) {
            continue;
        }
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
                swatches.push(Swatch { tex: t.clone(), name: name_of(t), rgb: [0.5; 3], mat: None });
            }
        }
    }
    // the textures added by hand come first, newest first, whether or not a blend has them yet
    let extras = extras_of(&vfs, &extras_now);
    swatches.retain(|s| !extras.iter().any(|(t, _)| *t == s.tex));
    for (i, (t, m)) in extras.iter().enumerate() {
        swatches.insert(i, Swatch { tex: t.clone(), name: extra_name(t, m), rgb: [0.5; 3], mat: Some(m.clone()) });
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
pub(crate) const SHOWS: f64 = 8.0;

pub fn pair_of<'a>(pairs: &'a [Pair], mat: &str) -> Option<&'a Pair> {
    pairs.iter().find(|p| p.mat.eq_ignore_ascii_case(mat))
}

/// The texture of a ground lying under one ordinary material, no blend: the first other texture painted onto it
/// needs a blend of the two made, with this one kept.
pub fn lone_texture(vfs: &crate::vfs::Vfs, pairs: &[Pair], mat: &str) -> Option<String> {
    if pair_of(pairs, mat).is_some() {
        return None;
    }
    let d = crate::material::resolve(vfs, &crate::vfs::normalize(mat));
    if !d.found || d.shader.contains("worldvertextransition") {
        return None;
    }
    texture_of(vfs, mat)
}

/// `allow`: (swatch, texture it may replace) the owner agreed to.
pub fn plan(pairs: &[Pair], mat: &str, alpha: &[f64], s: &str, allow: &[(String, String)]) -> Plan {
    plan_for(pairs, mat, alpha, s, allow, |_, _| true)
}

/// Like [`plan`], checking `same_slot(pair, is_second)` when two source materials share the colour texture `s`.
pub fn plan_for(pairs: &[Pair], mat: &str, alpha: &[f64], s: &str, allow: &[(String, String)], same_slot: impl Fn(&Pair, bool) -> bool) -> Plan {
    let Some(p) = pair_of(pairs, mat) else {
        return Plan::No(format!("у этой земли нет второй текстуры ({mat})"));
    };
    if s == p.a && same_slot(p, false) {
        return Plan::Alpha(0.0);
    }
    if s == p.b && same_slot(p, true) {
        return Plan::Alpha(255.0);
    }
    let Some(keep) = keep_of(p, alpha, s, allow) else {
        return Plan::Ask { a: p.a.clone(), b: p.b.clone() };
    };
    let Some(q) = pairs.iter().find(|q| (q.a == *keep && q.b == s && same_slot(q, true)) || (q.b == *keep && q.a == s && same_slot(q, false))) else {
        // texture paths: the card shows them by their swatch names
        return Plan::No(format!("в материалах карты нет смеси «{keep}» и «{s}» — здесь эта текстура не ляжет"));
    };
    let was_first = *keep == p.a;
    let now_first = q.a == *keep;
    Plan::Swap { mat: q.mat.clone(), flip: was_first != now_first, to: if q.a == s && same_slot(q, false) { 0.0 } else { 255.0 } }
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
    needs_blend_for(pairs, mat, alpha, s, allow, |_, _| true)
}

/// Like [`needs_blend`], checking `same_slot(pair, is_second)` when two source materials share the colour texture `s`.
pub fn needs_blend_for(pairs: &[Pair], mat: &str, alpha: &[f64], s: &str, allow: &[(String, String)], same_slot: impl Fn(&Pair, bool) -> bool) -> Option<String> {
    let p = pair_of(pairs, mat)?;
    if (s == p.a && same_slot(p, false)) || (s == p.b && same_slot(p, true)) {
        return None;
    }
    let keep = keep_of(p, alpha, s, allow)?;
    (!pairs.iter().any(|q| (q.a == *keep && q.b == s && same_slot(q, true)) || (q.b == *keep && q.a == s && same_slot(q, false)))).then(|| keep.clone())
}

/// The world key value as (texture, material) pairs, unreadable materials left out; deduplicated by material name
/// so two materials sharing one colour texture both stay in the palette.
fn extras_of(vfs: &crate::vfs::Vfs, key: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    for m in key.split(';').map(str::trim).filter(|m| !m.is_empty() && !is_pbr_mat(m)) {
        if let Some(t) = texture_of(vfs, m) {
            if !out.iter().any(|(_, x)| x.eq_ignore_ascii_case(m)) {
                out.push((t, m.to_string()));
            }
        }
    }
    out
}

/// The two textures of a blend material as the palette names them, and the level of its joint mask (`heightmix`,
/// 0 when it blends smoothly).
pub fn blend_textures(vfs: &crate::vfs::Vfs, mat: &str) -> Option<(String, String, u8)> {
    let d = crate::material::resolve(vfs, &crate::vfs::normalize(mat));
    let level = d.blendmod.as_deref().and_then(crate::heightmix::level_of).unwrap_or(0);
    Some((tex_of(d.base.as_deref()?), tex_of(d.base2.as_deref()?), level))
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

/// How a base material masks `$envmap` reflections.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum EnvMask {
    #[default]
    None,
    /// `$normalmapalphaenvmapmask 1`
    NormalAlpha,
    /// `$basealphaenvmapmask 1`
    BaseAlpha,
    /// Separate `$envmapmask` texture (cannot be used together with `$bumpmap`).
    Separate,
}

/// Reflection properties of one base material.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shine {
    pub tint: [f32; 3],
    pub mask: EnvMask,
}

/// Combined reflection properties of a two-layer blend.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlendShine {
    pub tint: [f32; 3],
    pub mask: EnvMask,
}

/// What a base material contributes to one layer of a ground blend.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BlendLayer {
    pub tex: String,
    pub surface: String,
    pub transform: Option<String>,
    pub bump: Option<String>,
    pub bump_transform: Option<String>,
    pub ssbump: bool,
    pub shine: Option<Shine>,
    /// Normal map from the base's `PBR_Brush` fallback (may carry height in alpha).
    pub pbr_bump: Option<String>,
    /// `$mraotexture` from the base's `PBR_Brush` fallback.
    pub mrao: Option<String>,
    /// `$parallax` depth and center of the base's `PBR_Brush` fallback (its `pbr_bump` alpha is then a height).
    pub parallax: Option<crate::material::Dx12Parallax>,
    /// First layer only: the `$blendmodulatetexture` made from its height (`heightmix`), so the second texture
    /// comes into its joints first.
    pub modulate: Option<String>,
}

impl BlendLayer {
    pub fn plain(tex: impl Into<String>, surface: impl Into<String>) -> Self {
        Self { tex: tex.into(), surface: surface.into(), ..Default::default() }
    }

    pub fn has_pbr(&self) -> bool {
        clean_val(&self.mrao).is_some_and(|m| !m.eq_ignore_ascii_case(DEFAULT_MRAO))
    }

    /// The height controls when this layer's companion normal map is its own height map.
    fn pbr_height(&self) -> Option<crate::material::Dx12Parallax> {
        (self.has_pbr() && clean_val(&self.pbr_bump).is_some()).then_some(self.parallax).flatten()
    }
}

/// `$parallax` for a two-layer companion: only when both layers carry their own height map, since the game reads
/// one depth for both and any other layer's normal alpha (the flat map's zero, a shine mask) would show as height.
/// Different depths take the shallower layer's depth and center, so neither layer is pushed past what it was made for.
fn blend_parallax(a: &BlendLayer, b: &BlendLayer) -> Option<crate::material::Dx12Parallax> {
    let (pa, pb) = (a.pbr_height()?, b.pbr_height()?);
    Some(if pb.depth < pa.depth { pb } else { pa })
}

/// Fallback MRAO texture shipped by shaderapidx12 itself for layers without an MRAO map.
/// It does not exist among the map's files; `$mraotexture` / `$mraotexture2` are not in
/// `import::TEX_KEYS`, so the packing walk ignores it and never reports it as missing.
const DEFAULT_MRAO: &str = "dev/default_mrao";

/// Generated text of a ground blend, its optional `PBR_Brush` companion for shaderapidx12, whether either
/// references the shared flat normal map, and the flat normal texture path used.
#[derive(Clone, Debug, PartialEq)]
pub struct BlendVmt {
    pub text: String,
    pub pbr: Option<String>,
    pub uses_flat: bool,
    pub flat_tex: Option<String>,
}

fn fmt_f32(v: f32) -> String {
    let v = (v.clamp(0.0, 1.0) * 1000.0).round() / 1000.0;
    let s = format!("{v:.3}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s.is_empty() || s == "-0" { "0".to_string() } else { s.to_string() }
}

fn fmt_tint(t: [f32; 3]) -> String {
    format!("[{} {} {}]", fmt_f32(t[0]), fmt_f32(t[1]), fmt_f32(t[2]))
}

/// Combines reflection settings of two blend layers for `WorldVertexTransition`.
///
/// Only bumped blends where both layers mask reflections with `$normalmapalphaenvmapmask` emit `$envmap`
/// (with per-channel min tint). Unbumped blends and every other bumped combination return `None`.
pub fn blend_shine(a: Option<Shine>, b: Option<Shine>, has_bump: bool) -> Option<BlendShine> {
    if !has_bump {
        return None;
    }
    match (a, b) {
        (Some(sa), Some(sb)) if sa.mask == EnvMask::NormalAlpha && sb.mask == EnvMask::NormalAlpha => {
            let tint = [0, 1, 2].map(|k| sa.tint[k].min(sb.tint[k]));
            Some(BlendShine { tint, mask: EnvMask::NormalAlpha })
        }
        _ => None,
    }
}

/// Renders a `PBR_Brush` companion blend VMT from its resolved field values (no `$bumptransform` in blends:
/// `PBR_Brush` has no `$bumptransform` parameters). `parallax` is the depth and center as written.
#[allow(clippy::too_many_arguments)]
fn pbr_blend_vmt(
    a: &str,
    sa: &str,
    b: &str,
    sb: &str,
    xa: Option<&str>,
    xb: Option<&str>,
    bump_a: Option<&str>,
    bump_b: Option<&str>,
    mrao_a: &str,
    mrao_b: &str,
    parallax: Option<(&str, &str)>,
) -> String {
    let mut p = format!(
        "\"PBR_Brush\"\r\n{{\r\n\t\"$basetexture\" \"{a}\"\r\n\t\"$surfaceprop\" \"{sa}\"\r\n\t\"$basetexture2\" \"{b}\"\r\n\t\"$surfaceprop2\" \"{sb}\"\r\n"
    );
    if let Some(x) = xa {
        p.push_str(&format!("\t\"$basetexturetransform\" \"{x}\"\r\n"));
    }
    if let Some(x) = xb {
        p.push_str(&format!("\t\"$basetexturetransform2\" \"{x}\"\r\n"));
    }
    if let Some(n) = bump_a {
        p.push_str(&format!("\t\"$bumpmap\" \"{n}\"\r\n"));
    }
    if let Some(n) = bump_b {
        p.push_str(&format!("\t\"$bumpmap2\" \"{n}\"\r\n"));
    }
    // DEFAULT_MRAO is shipped by shaderapidx12 and absent from map files; $mraotexture/$mraotexture2
    // are not in TEX_KEYS so packing ignores it and never reports it as missing.
    p.push_str(&format!("\t\"$mraotexture\" \"{mrao_a}\"\r\n\t\"$mraotexture2\" \"{mrao_b}\"\r\n\t\"$envmap\" \"env_cubemap\"\r\n"));
    if let Some((depth, center)) = parallax {
        p.push_str(&format!("\t\"$parallax\" \"1\"\r\n\t\"$parallaxdepth\" \"{depth}\"\r\n\t\"$parallaxcenter\" \"{center}\"\r\n"));
    }
    p.push_str("}\r\n");
    p
}

fn clean_val(o: &Option<String>) -> Option<&str> {
    o.as_deref().filter(|v| !v.trim().is_empty() && !v.contains('"'))
}

fn pbr_normal<'a>(l: &'a BlendLayer, flat_normal: Option<&'a str>, uses_flat: &mut bool) -> Option<&'a str> {
    if l.has_pbr() {
        if let Some(n) = clean_val(&l.pbr_bump) {
            return Some(n);
        }
    }
    // self-shadowed bump maps store directional basis weights, not tangent-space normals
    if !l.ssbump {
        if let Some(n) = clean_val(&l.bump) {
            return Some(n);
        }
    }
    if let Some(f) = flat_normal {
        *uses_flat = true;
        return Some(f);
    }
    None
}

/// Builds the `WorldVertexTransition` VMT text for two ground layers, plus a `PBR_Brush` companion and a
/// trailing `>=DX120` `$fallbackmaterial` block when either base has a real MRAO texture and `pbr_mat` is given.
pub fn blend_vmt_of(a: &BlendLayer, b: &BlendLayer, flat_normal: Option<&str>, pbr_mat: Option<&str>) -> BlendVmt {
    let mut s = format!(
        "\"WorldVertexTransition\"\r\n{{\r\n\t\"$basetexture\" \"{}\"\r\n\t\"$surfaceprop\" \"{}\"\r\n\t\"$basetexture2\" \"{}\"\r\n\t\"$surfaceprop2\" \"{}\"\r\n",
        a.tex, a.surface, b.tex, b.surface
    );
    let xa = clean_val(&a.transform);
    let xb = clean_val(&b.transform);
    if let Some(x) = xa {
        s.push_str(&format!("\t\"$basetexturetransform\" \"{x}\"\r\n"));
    }
    if let Some(x) = xb {
        s.push_str(&format!("\t\"$basetexturetransform2\" \"{x}\"\r\n"));
    }
    // WorldVertexTransition in Source 2013 / Garry's Mod does not support $ssbump reliably on blended ground:
    // drop self-shadowed bumps and emit tangent-space normals only.
    let ba = (!a.ssbump).then(|| clean_val(&a.bump)).flatten();
    let bb = (!b.ssbump).then(|| clean_val(&b.bump)).flatten();
    let mut uses_flat = false;
    let mut flat_a = false;
    let mut flat_b = false;
    let bump_pair = match (ba, bb) {
        (Some(x), Some(y)) => Some((x, y)),
        (Some(x), None) => flat_normal.map(|f| {
            uses_flat = true;
            flat_b = true;
            (x, f)
        }),
        (None, Some(y)) => flat_normal.map(|f| {
            uses_flat = true;
            flat_a = true;
            (f, y)
        }),
        (None, None) => None,
    };
    if let Some((x, y)) = bump_pair {
        s.push_str(&format!("\t\"$bumpmap\" \"{x}\"\r\n\t\"$bumpmap2\" \"{y}\"\r\n"));
        if !flat_a {
            if let Some(bx) = clean_val(&a.bump_transform) {
                s.push_str(&format!("\t\"$bumptransform\" \"{bx}\"\r\n"));
            }
        }
        if !flat_b {
            if let Some(bx) = clean_val(&b.bump_transform) {
                s.push_str(&format!("\t\"$bumptransform2\" \"{bx}\"\r\n"));
            }
        }
    }
    let shine_a = ba.and(a.shine);
    let shine_b = bb.and(b.shine);
    if let Some(sh) = blend_shine(shine_a, shine_b, bump_pair.is_some()) {
        s.push_str(&format!("\t\"$envmap\" \"env_cubemap\"\r\n\t\"$envmaptint\" \"{}\"\r\n\t\"$normalmapalphaenvmapmask\" \"1\"\r\n", fmt_tint(sh.tint)));
    }
    // the mask is read at the untransformed base coordinates: it takes the first texture's tiling to stay on its joints
    if let Some(m) = clean_val(&a.modulate) {
        s.push_str(&format!("\t\"$blendmodulatetexture\" \"{m}\"\r\n"));
        if let Some(x) = xa {
            s.push_str(&format!("\t\"$blendmasktransform\" \"{x}\"\r\n"));
        }
    }
    let pbr_name = (a.has_pbr() || b.has_pbr()).then_some(pbr_mat).flatten().filter(|v| !v.trim().is_empty() && !v.contains('"'));
    let pbr = if let Some(name) = pbr_name {
        s.push_str(&format!("\t\">=DX120\"\r\n\t{{\r\n\t\t\"$fallbackmaterial\" \"{name}\"\r\n\t}}\r\n"));
        let na = pbr_normal(a, flat_normal, &mut uses_flat);
        let nb = pbr_normal(b, flat_normal, &mut uses_flat);
        let ma = clean_val(&a.mrao).filter(|m| !m.eq_ignore_ascii_case(DEFAULT_MRAO)).unwrap_or(DEFAULT_MRAO);
        let mb = clean_val(&b.mrao).filter(|m| !m.eq_ignore_ascii_case(DEFAULT_MRAO)).unwrap_or(DEFAULT_MRAO);
        let px = blend_parallax(a, b).map(|px| (px.depth.to_string(), px.center.to_string()));
        let px = px.as_ref().map(|(d, c)| (d.as_str(), c.as_str()));
        Some(pbr_blend_vmt(&a.tex, &a.surface, &b.tex, &b.surface, xa, xb, na, nb, ma, mb, px))
    } else {
        None
    };
    s.push_str("}\r\n");
    let flat_tex = uses_flat.then(|| flat_normal.map(str::to_string)).flatten();
    BlendVmt { text: s, pbr, uses_flat, flat_tex }
}

/// The blend material file for `a` ($basetexture) and `b` ($basetexture2), each with its surface.
#[cfg(test)]
pub fn blend_vmt(a: &str, sa: &str, b: &str, sb: &str) -> String {
    blend_vmt_of(&BlendLayer::plain(a, sa), &BlendLayer::plain(b, sb), None, None).text
}

fn is_true_vmt(v: Option<&str>) -> bool {
    match v {
        Some(s) => {
            let s = s.trim();
            s == "1" || s.eq_ignore_ascii_case("true") || s.parse::<f32>().map(|f| f != 0.0).unwrap_or(false)
        }
        None => false,
    }
}

fn clean_tex(v: &str) -> Option<String> {
    let t = v.trim();
    if t.is_empty() || t.contains(['"', '\r', '\n']) {
        return None;
    }
    let n = crate::vfs::normalize(t);
    let n = n.trim_start_matches("materials/").trim_end_matches(".vtf").trim();
    (!n.is_empty()).then(|| n.to_string())
}

fn clean_prop(v: &str) -> Option<String> {
    let t = v.trim();
    (!t.is_empty() && !t.contains(['"', '\r', '\n'])).then(|| t.to_string())
}

fn is_lit_surface(shader: &str) -> bool {
    shader == "lightmappedgeneric" || shader.starts_with("lightmappedgeneric_") || shader.contains("worldvertextransition")
}

fn clean_mat(v: &str) -> Option<String> {
    let t = v.trim();
    if t.is_empty() || t.contains(['"', '\r', '\n']) {
        return None;
    }
    let n = crate::vfs::normalize(t);
    let n = n.trim_start_matches("materials/").trim_end_matches(".vmt").trim();
    (!n.is_empty()).then(|| n.to_string())
}

fn is_dx12_block(key: &str) -> bool {
    let k = key.trim();
    k.eq_ignore_ascii_case(">=dx120") || k.eq_ignore_ascii_case("==dx120") || k.eq_ignore_ascii_case(">=dx110")
}

/// Reads the PBR normal map and MRAO texture for layer 1 (or layer 2 when `second`) from the material's
/// `>=DX120` / `==DX120` / `>=DX110` `$fallbackmaterial` when that material exists, uses shader `PBR_Brush`,
/// carries a real `$mraotexture` (not `dev/default_mrao`), and the named `.vtf` files exist.
fn read_pbr_slot_with(
    mat: &str,
    second: bool,
    as_written: &impl Fn(&str) -> Option<(String, Vec<crate::kv::Node>)>,
    expanded: &impl Fn(&str) -> Option<(String, Vec<crate::kv::Node>)>,
    exists: &impl Fn(&str) -> bool,
) -> (Option<String>, Option<String>, Option<crate::material::Dx12Parallax>) {
    let Some((_, raw)) = as_written(mat) else {
        return (None, None, None);
    };
    let fallback = raw
        .iter()
        .rev()
        .filter(|n| matches!(n.value, crate::kv::Value::Block(_)) && is_dx12_block(&n.key))
        .find_map(|b| {
            b.children()
                .iter()
                .rev()
                .find(|c| c.key.eq_ignore_ascii_case("$fallbackmaterial"))
                .and_then(|c| c.str())
                .and_then(clean_mat)
        });
    let Some(fallback) = fallback else {
        return (None, None, None);
    };
    let Some((shader, params)) = expanded(&fallback) else {
        return (None, None, None);
    };
    if shader != "pbr_brush" {
        return (None, None, None);
    }
    let get = |k: &str| params.iter().rev().find(|n| n.key.eq_ignore_ascii_case(k)).and_then(|n| n.str());
    let (k_bump, k_mrao) = if second { ("$bumpmap2", "$mraotexture2") } else { ("$bumpmap", "$mraotexture") };
    let mrao = get(k_mrao)
        .and_then(clean_tex)
        .filter(|t| !t.eq_ignore_ascii_case(DEFAULT_MRAO) && exists(&crate::material::vtf_path(t)));
    if mrao.is_none() {
        return (None, None, None);
    }
    let pbr_bump = get(k_bump).and_then(clean_tex).filter(|t| exists(&crate::material::vtf_path(t)));
    let parallax = pbr_bump
        .is_some()
        .then(|| crate::material::parse_dx12_parallax_controls(get("$parallax"), get("$parallaxdepth"), get("$parallaxcenter")))
        .flatten();
    (pbr_bump, mrao, parallax)
}

/// Reads layer 1 (or layer 2 when `second` is true on a blend) of a material, with patches and DirectX
/// blocks resolved via the supplied reader functions.
fn read_layer_slot_with(
    mat: &str,
    second: bool,
    as_written: &impl Fn(&str) -> Option<(String, Vec<crate::kv::Node>)>,
    expanded: &impl Fn(&str) -> Option<(String, Vec<crate::kv::Node>)>,
    exists: &impl Fn(&str) -> bool,
) -> Option<BlendLayer> {
    let (shader, params) = expanded(mat)?;
    if second && !shader.contains("worldvertextransition") {
        return None;
    }
    let get = |k: &str| params.iter().rev().find(|n| n.key.eq_ignore_ascii_case(k)).and_then(|n| n.str());
    let (k_tex, k_surf, k_xform, k_bump, k_norm, k_bxform, k_noenv) = if second {
        ("$basetexture2", "$surfaceprop2", "$basetexturetransform2", "$bumpmap2", "$normalmap2", "$bumptransform2", "$basetexture2noenvmap")
    } else {
        ("$basetexture", "$surfaceprop", "$basetexturetransform", "$bumpmap", "$normalmap", "$bumptransform", "$basetexturenoenvmap")
    };
    let tex = get(k_tex).and_then(clean_tex).or_else(|| (!second).then(|| clean_tex(mat)).flatten())?;
    let surface = get(k_surf).and_then(clean_prop).unwrap_or_else(|| "dirt".into());
    let transform = get(k_xform).and_then(clean_prop);
    if !is_lit_surface(&shader) {
        let mut l = BlendLayer::plain(tex, surface);
        l.transform = transform;
        return Some(l);
    }
    let bump = get(k_bump)
        .and_then(clean_tex)
        .or_else(|| get(k_norm).and_then(clean_tex))
        .filter(|t| exists(&crate::material::vtf_path(t)));
    let ssbump = bump.is_some() && is_true_vmt(get("$ssbump"));
    let bump_transform = (bump.is_some() && !ssbump).then(|| get(k_bxform).and_then(clean_prop)).flatten();
    let shine = if !is_true_vmt(get(k_noenv)) && get("$envmap").is_some_and(|v| !v.trim().is_empty()) {
        let tint = get("$envmaptint")
            .and_then(crate::material::parse_color)
            .unwrap_or([1.0; 3])
            .map(|c| if c.is_finite() { c.clamp(0.0, 1.0) } else { 1.0 });
        let mask = if get("$envmapmask").is_some_and(|v| !v.trim().is_empty()) {
            EnvMask::Separate
        } else if is_true_vmt(get("$normalmapalphaenvmapmask")) {
            EnvMask::NormalAlpha
        } else if is_true_vmt(get("$basealphaenvmapmask")) {
            EnvMask::BaseAlpha
        } else {
            EnvMask::None
        };
        (mask != EnvMask::NormalAlpha || (bump.is_some() && !ssbump)).then_some(Shine { tint, mask })
    } else {
        None
    };
    let (pbr_bump, mrao, parallax) = read_pbr_slot_with(mat, second, as_written, expanded, exists);
    Some(BlendLayer { tex, surface, transform, bump, bump_transform, ssbump, shine, pbr_bump, mrao, parallax, modulate: None })
}

fn read_layer_slot(vfs: &crate::vfs::Vfs, mat: &str, second: bool) -> Option<BlendLayer> {
    read_layer_slot_with(
        mat,
        second,
        &|m| crate::material::as_written(vfs, m),
        &|m| crate::material::expanded(vfs, m),
        &|p| vfs.exists(p),
    )
}

/// Reads what a base material contributes to a ground blend (layer 1 if it is itself a blend).
pub fn read_layer(vfs: &crate::vfs::Vfs, mat: &str) -> Option<BlendLayer> {
    read_layer_slot(vfs, mat, false)
}

/// Like [`read_layer`], skipping the VFS's project overlay (for new maps before their own project exists).
pub fn read_layer_without_project(vfs: &crate::vfs::Vfs, mat: &str) -> Option<BlendLayer> {
    read_layer_slot_with(
        mat,
        false,
        &|m| crate::material::as_written_without_project(vfs, m),
        &|m| crate::material::expanded_without_project(vfs, m),
        &|p| vfs.exists_without_project(p),
    )
}

/// Flat tangent-space normal map (128, 128, 255) with zero alpha (matte under `$normalmapalphaenvmapmask`),
/// 4×4 BGRA8888 VTF with `NORMAL | EIGHTBITALPHA`.
pub fn flat_normal_vtf() -> Vec<u8> {
    let img = image::RgbaImage::from_pixel(4, 4, image::Rgba([128, 128, 128, 255]));
    let alpha = image::RgbaImage::from_pixel(4, 4, image::Rgba([0, 0, 0, 255]));
    crate::content::vtf::encode_normal_with_alpha(&img, 1.0, Some(&alpha)).bytes
}

fn write_atomic_bytes(dst: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(d) = dst.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("не создать папку {}: {e}", d.display()))?;
    }
    let ext = dst.extension().map(|e| e.to_string_lossy().to_string()).unwrap_or_default();
    let part = dst.with_extension(format!("{ext}.{}.rh_part", std::process::id()));
    std::fs::write(&part, bytes).and_then(|_| std::fs::rename(&part, dst)).map_err(|e| {
        let _ = std::fs::remove_file(&part);
        format!("не записать {}: {e}", dst.display())
    })
}

const FLAT_NORMAL_LIMIT: u32 = 64;

fn choose_flat_normal_with(root: &Path, own_dir: &str, taken: impl Fn(&str, &[u8]) -> bool) -> Result<String, String> {
    let want = flat_normal_vtf();
    for k in 1..=FLAT_NORMAL_LIMIT {
        let leaf = if k == 1 { "flat_normal".to_string() } else { format!("flat_normal_{k}") };
        let mat = format!("{own_dir}/{leaf}");
        let rel = format!("materials/{mat}.vtf");
        if taken(&rel, &want) {
            continue;
        }
        let dst = root.join(&rel);
        match std::fs::read(&dst) {
            Ok(have) if have == want => return Ok(mat),
            Ok(_) => continue,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(mat),
            Err(e) => return Err(format!("не прочитать {}: {e}", dst.display())),
        }
    }
    Err(format!("в папке {own_dir} заняты все {FLAT_NORMAL_LIMIT} имён для служебной карты нормалей"))
}

/// Picks `own_dir/flat_normal` (or `flat_normal_2` .. `flat_normal_64`) so a foreign file already sitting at
/// `materials/<own_dir>/flat_normal.vtf` is never overwritten or silently reused.
pub fn choose_flat_normal(root: &Path, own_dir: &str) -> Result<String, String> {
    choose_flat_normal_with(root, own_dir, |_, _| false)
}

/// Like [`choose_flat_normal`], also skipping any path the active online room already serves with different bytes.
pub fn choose_flat_normal_in(world: &World, root: &Path, own_dir: &str) -> Result<String, String> {
    choose_flat_normal_with(root, own_dir, |rel, bytes| crate::collab::content::path_taken_with_other_bytes(world, rel, bytes))
}

/// Writes `materials/<flat_tex>.vtf` into `root` once, atomically; returns true when written now.
/// Refuses to overwrite an existing file with different bytes.
pub fn ensure_flat_normal(root: &Path, flat_tex: &str) -> Result<bool, String> {
    let dst = root.join(format!("materials/{flat_tex}.vtf"));
    let want = flat_normal_vtf();
    if dst.exists() {
        if std::fs::read(&dst).ok().as_deref() == Some(want.as_slice()) {
            return Ok(false);
        }
        return Err(format!("файл {} уже занят другим файлом", dst.display()));
    }
    write_atomic_bytes(&dst, &want)?;
    Ok(true)
}

/// True when `materials/<pbr_mat>.vmt` does not exist in `root`.
pub fn can_use_pbr_path(root: &Path, pbr_mat: &str) -> bool {
    matches!(std::fs::metadata(root.join(format!("materials/{pbr_mat}.vmt"))), Err(e) if e.kind() == std::io::ErrorKind::NotFound)
}

/// Writes `materials/<pbr_mat>.vmt` into `root` when absent; returns true when written now.
/// Never overwrites an existing file and never adds a user-facing title to `names.json`.
pub fn ensure_pbr_vmt(root: &Path, pbr_mat: &str, text: &str) -> Result<bool, String> {
    let dst = root.join(format!("materials/{pbr_mat}.vmt"));
    if dst.exists() {
        return Ok(false);
    }
    if let Some(d) = dst.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("не создать папку {}: {e}", d.display()))?;
    }
    let mut f = match std::fs::OpenOptions::new().write(true).create_new(true).open(&dst) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => return Ok(false),
        Err(e) => return Err(format!("не записать {}: {e}", dst.display())),
    };
    use std::io::Write;
    if let Err(e) = f.write_all(text.as_bytes()).and_then(|_| f.sync_all()) {
        drop(f);
        let _ = std::fs::remove_file(&dst);
        return Err(format!("не записать {}: {e}", dst.display()));
    }
    Ok(true)
}

/// The file name of the map's blend of `a` and `b`: readable, and told apart by a hash of the two paths and their
/// tilings (`salt`) when two textures share a file name.
pub fn blend_leaf(a: &str, b: &str, salt: &str) -> String {
    let stem = |t: &str| crate::content::import::slug(t.rsplit('/').next().unwrap_or(t));
    let h = format!("{a}|{b}|{salt}").bytes().fold(2166136261u32, |h, c| (h ^ c as u32).wrapping_mul(16777619));
    format!("blend_{}_{}_{:06x}", stem(a), stem(b), h & 0xff_ffff)
}

const PBR_PROBE: &str = "__rh_pbr_probe__";

fn leaf_hash_from_texts(a: &str, b: &str, src_a: &str, src_b: &str, stock_probe: &str, pbr_text: &str) -> String {
    let salt = format!(
        "{}|{}|{}|{}",
        crate::vfs::normalize(src_a),
        crate::vfs::normalize(src_b),
        stock_probe,
        pbr_text,
    );
    blend_leaf(a, b, &salt)
}

/// Content-addressed leaf name for a ground blend: hashes both source material names and the complete generated
/// VMT outputs (stock with a fixed companion placeholder + optional PBR companion), so any change to source
/// material, normal, bump transform, shine, MRAO, or companion yields a distinct path.
pub fn blend_leaf_for(a: &BlendLayer, b: &BlendLayer, src_a: &str, src_b: &str, flat_normal: Option<&str>, allow_pbr: bool) -> String {
    let out = blend_vmt_of(a, b, flat_normal, allow_pbr.then_some(PBR_PROBE));
    leaf_hash_from_texts(&a.tex, &b.tex, src_a, src_b, &out.text, out.pbr.as_deref().unwrap_or(""))
}

/// Strips a numeric collision suffix (`_2`, `_3`, ...) appended after the 6-hex-digit hash of a blend leaf.
fn strip_collision_suffix(leaf: &str) -> &str {
    if let Some((head, tail)) = leaf.rsplit_once('_') {
        if !tail.is_empty() && tail.bytes().all(|b| b.is_ascii_digit()) {
            if let Some((_, hex)) = head.rsplit_once('_') {
                if hex.len() == 6 && hex.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return head;
                }
            }
        }
    }
    leaf
}

fn is_own_blend_mat(mat: &str, own_dir: Option<&str>) -> bool {
    let m = crate::vfs::normalize(mat);
    let m = m.trim_start_matches("materials/").trim_end_matches(".vmt");
    if let Some(dir) = own_dir {
        if m.split_once('/').is_some_and(|(d, rest)| d.eq_ignore_ascii_case(dir) && !rest.contains('/')) {
            return true;
        }
    }
    m.starts_with("rh_") && m.split_once('/').is_some_and(|(_, f)| f.starts_with("blend_") || f.starts_with("ground_"))
}

/// Ensures `Lib::vfs` points at `root` before reading layers for the map's destination project (e.g. after Save As).
pub(crate) fn sync_project_root(world: &mut World, root: &Path) -> bool {
    let Some(vfs) = world.get_resource::<crate::assets::Lib>().map(|l| l.vfs.clone()) else { return false };
    let same = vfs.project_root().is_some_and(|r| {
        let n = |p: &Path| crate::vfs::normalize(&p.to_string_lossy()).trim_end_matches('/').to_string();
        n(&r) == n(root)
    });
    if !same {
        vfs.set_project(Some(root.to_path_buf()));
        if world.contains_resource::<Palette>() {
            crate::content::rescan(world);
        }
        true
    } else {
        false
    }
}

/// Resolves a blend layer and its source material name for texture `tex`, preferring `preferred_mat` when given,
/// else `extras`, a same-named material, or a non-own blend pair.
fn resolve_layer(
    vfs: &crate::vfs::Vfs,
    tex: &str,
    preferred_mat: Option<&str>,
    pairs: &[Pair],
    extras: &[(String, String)],
    surface: &str,
    own_dir: Option<&str>,
) -> (BlendLayer, String) {
    let resolved = preferred_mat
        .and_then(|m| read_layer(vfs, m).map(|l| (l, crate::vfs::normalize(m))))
        .or_else(|| {
            extras
                .iter()
                .find(|(t, _)| t.eq_ignore_ascii_case(tex))
                .and_then(|(_, m)| read_layer(vfs, m).map(|l| (l, crate::vfs::normalize(m))))
        })
        .or_else(|| read_layer(vfs, tex).map(|l| (l, crate::vfs::normalize(tex))))
        .or_else(|| {
            pairs.iter().filter(|p| !is_own_blend_mat(&p.mat, own_dir)).find_map(|p| {
                if p.a.eq_ignore_ascii_case(tex) {
                    read_layer_slot(vfs, &p.mat, false).map(|l| (l, crate::vfs::normalize(&p.mat)))
                } else if p.b.eq_ignore_ascii_case(tex) {
                    read_layer_slot(vfs, &p.mat, true).map(|l| (l, crate::vfs::normalize(&p.mat)))
                } else {
                    None
                }
            })
        });
    let (mut layer, src) = resolved.unwrap_or_else(|| (BlendLayer::plain(tex, surface), crate::vfs::normalize(tex)));
    layer.tex = tex.to_string();
    layer.surface = surface.to_string();
    (layer, src)
}

/// True when slot `second` of `pair` matches `src_mat` (used when two or more extra materials share one colour
/// texture so painting with the second never reuses the first's blend).
pub fn slot_matches_material(
    vfs: &crate::vfs::Vfs,
    pair: &Pair,
    second: bool,
    src_mat: &str,
    pairs: &[Pair],
    extras: &[(String, String)],
    own_dir: Option<&str>,
) -> bool {
    let slot_tex = if second { &pair.b } else { &pair.a };
    if extras.iter().filter(|(t, _)| t.eq_ignore_ascii_case(slot_tex)).count() <= 1 {
        return true;
    }
    let norm = crate::vfs::normalize(&pair.mat).trim_start_matches("materials/").trim_end_matches(".vmt").to_string();
    if !is_own_blend_mat(&norm, own_dir) {
        return false;
    }
    let Some((_, leaf)) = norm.rsplit_once('/') else { return false };
    let base_leaf = strip_collision_suffix(leaf);
    let Some(stock_bytes) = vfs.read(&format!("materials/{norm}.vmt")) else { return false };
    let stock_text = String::from_utf8_lossy(&stock_bytes);
    let pbr_mat = format!("{norm}_pbr");
    let stock_crlf = stock_text.replace("\r\n", "\n").replace('\n', "\r\n");
    let stock_probe = stock_crlf.replace(&pbr_mat, PBR_PROBE);
    let pbr_crlf = vfs
        .read(&format!("materials/{pbr_mat}.vmt"))
        .map(|b| String::from_utf8_lossy(&b).replace("\r\n", "\n").replace('\n', "\r\n"))
        .unwrap_or_default();
    let other_tex = if second { &pair.a } else { &pair.b };
    let mut other_cands: Vec<String> = extras
        .iter()
        .filter(|(t, _)| t.eq_ignore_ascii_case(other_tex))
        .map(|(_, m)| crate::vfs::normalize(m))
        .collect();
    let (_, default_other) = resolve_layer(vfs, other_tex, None, pairs, extras, "dirt", own_dir);
    if !other_cands.iter().any(|c| c.eq_ignore_ascii_case(&default_other)) {
        other_cands.push(default_other);
    }
    let src_norm = crate::vfs::normalize(src_mat);
    other_cands.iter().any(|other_src| {
        let (sa, sb) = if second { (other_src.as_str(), src_norm.as_str()) } else { (src_norm.as_str(), other_src.as_str()) };
        let h = leaf_hash_from_texts(&pair.a, &pair.b, sa, sb, &stock_probe, &pbr_crlf);
        base_leaf.eq_ignore_ascii_case(&h)
    })
}

const BLEND_LEAF_LIMIT: u32 = 64;

/// Picks a free blend leaf starting from `base_leaf` (`base_leaf`, `base_leaf_2`, ...) that does not collide with
/// different content on disk or in the active online room; reuses an existing file pair when its bytes match and it
/// is not `skip_leaf`. When a PBR companion is wanted and only the companion path is occupied by a foreign file,
/// tries the next candidate for the whole pair before giving up on the companion.
#[allow(clippy::too_many_arguments)]
fn pick_free_blend_leaf(
    world: &World,
    root: &Path,
    own_dir: &str,
    base_leaf: &str,
    skip_leaf: &str,
    la: &BlendLayer,
    lb: &BlendLayer,
    flat: &str,
) -> Result<(String, BlendVmt), String> {
    let wants_pbr = la.has_pbr() || lb.has_pbr();
    let try_mode = |with_pbr: bool| -> Option<(String, BlendVmt)> {
        for k in 1..=BLEND_LEAF_LIMIT {
            let leaf = if k == 1 { base_leaf.to_string() } else { format!("{base_leaf}_{k}") };
            if !skip_leaf.is_empty() && leaf.eq_ignore_ascii_case(skip_leaf) {
                continue;
            }
            let mat = format!("{own_dir}/{leaf}");
            let pbr_mat = format!("{mat}_pbr");
            let rel = format!("materials/{mat}.vmt");
            let pbr_rel = format!("materials/{pbr_mat}.vmt");
            let out = blend_vmt_of(la, lb, Some(flat), with_pbr.then_some(pbr_mat.as_str()));
            if crate::collab::content::path_taken_with_other_bytes(world, &rel, out.text.as_bytes()) {
                continue;
            }
            if let Some(pbr) = &out.pbr {
                if crate::collab::content::path_taken_with_other_bytes(world, &pbr_rel, pbr.as_bytes()) {
                    continue;
                }
            }
            let stock_disk = match std::fs::read_to_string(root.join(&rel)) {
                Ok(have) => Some(have),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                Err(_) => continue,
            };
            let pbr_disk = if out.pbr.is_some() {
                match std::fs::read_to_string(root.join(&pbr_rel)) {
                    Ok(have) => Some(have),
                    Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
                    Err(_) => continue,
                }
            } else {
                None
            };
            let ok = match (&stock_disk, &out.pbr, &pbr_disk) {
                (None, Some(_), None) | (None, None, None) => true,
                (Some(s), Some(w), Some(h)) => s == &out.text && h == w,
                (Some(s), None, None) => s == &out.text,
                _ => false,
            };
            if ok {
                return Some((leaf, out));
            }
        }
        None
    };
    if wants_pbr {
        if let Some(res) = try_mode(true) {
            return Ok(res);
        }
    }
    try_mode(false).ok_or_else(|| format!("в папке {own_dir} не нашлось свободного имени для материала смеси"))
}

/// Writes the map's own blend of `keep` and `with` beside the map (the build packs it with the map) and reads the
/// palette again. The material's name.
pub fn make_blend(world: &mut World, keep: &str, with: &str) -> Result<String, String> {
    let with_mat = world.get_resource::<crate::ui::UiState>().and_then(|u| u.terrain.swatch_mat.clone());
    make_blend_from(world, keep, None, with, with_mat.as_deref())
}

/// Like [`make_blend`], resolving `keep` and `with` from explicit source materials when known.
pub fn make_blend_from(world: &mut World, keep: &str, keep_mat: Option<&str>, with: &str, with_mat: Option<&str>) -> Result<String, String> {
    make_blend_seams(world, keep, keep_mat, with, with_mat, 0)
}

/// Like [`make_blend_from`]; with `level` 1..=[`crate::heightmix::LEVELS`] the second texture comes into the
/// joints of the first before its stones (a modulation texture made from the first one's height is written too).
/// Without a readable picture of the first texture the blend stays smooth.
pub fn make_blend_seams(world: &mut World, keep: &str, keep_mat: Option<&str>, with: &str, with_mat: Option<&str>, level: u8) -> Result<String, String> {
    let unsaved = "Своя текстура ложится на землю через материал этой карты, его файл кладётся рядом с картой. Сохраните карту в файл и покрасьте снова.";
    let (root, own_dir) = crate::groundsel::map_own_dir(world, unsaved)?;
    // switch the VFS to the map's destination project folder BEFORE reading layers (e.g. after Save As)
    sync_project_root(world, &root);
    let vfs = world.resource::<crate::assets::Lib>().vfs.clone();
    let (pairs, extras) = {
        let p = world.resource::<Palette>();
        (p.pairs.clone(), p.extras.clone())
    };
    let surface = |t: &str, pref: Option<&str>| -> String {
        if let Some(m) = pref {
            if let Some(s) = crate::material::param(&vfs, m, "$surfaceprop").filter(|s| !s.trim().is_empty() && !s.contains('"')) {
                return s;
            }
        }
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
    let transform = |t: &str, pref: Option<&str>| -> Option<String> {
        if let Some(m) = pref {
            if let Some(v) = crate::material::param(&vfs, m, "$basetexturetransform").filter(|s| !s.trim().is_empty() && !s.contains('"')) {
                return Some(v);
            }
        }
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
    let (xa, xb) = (transform(keep, keep_mat), transform(with, with_mat));
    let (mut la, src_a) = resolve_layer(&vfs, keep, keep_mat, &pairs, &extras, &surface(keep, keep_mat), Some(&own_dir));
    let (mut lb, src_b) = resolve_layer(&vfs, with, with_mat, &pairs, &extras, &surface(with, with_mat), Some(&own_dir));
    la.transform = xa;
    lb.transform = xb;
    if level > 0 {
        la.modulate = ensure_seams_tex(world, &root, &own_dir, &vfs, &la, level);
    }
    let flat = choose_flat_normal_in(world, &root, &own_dir)?;
    let base_leaf = blend_leaf_for(&la, &lb, &src_a, &src_b, Some(&flat), true);
    let (leaf, out) = pick_free_blend_leaf(world, &root, &own_dir, &base_leaf, "", &la, &lb, &flat)?;
    let names = world.resource::<crate::ui::UiState>().terrain.swatches.clone();
    let name = |t: &str| names.iter().find(|(x, _)| x == t).map_or_else(|| name_of(t), |(_, n)| n.clone());
    let title = format!("Смесь: {} и {}", name(keep), name(with));
    let m = crate::groundsel::map_blend(world, &leaf, &out, &title, unsaved)?;
    invalidate(world);
    build(world);
    if pair_of(&world.resource::<Palette>().pairs, &m).is_none() {
        return Err(format!("Материал смеси {m} записан, но редактор его не видит — откройте карту заново"));
    }
    crate::wlog!("краска: смесь {keep} + {with} — {m}");
    Ok(m)
}

/// The map's modulation texture for `layer` at `level` (`heightmix`), written beside the map unless it is there:
/// from the height in the alpha of its PBR normal map when it has one, else from its brightness. Named after the
/// source picture's bytes, so a changed picture gets a new one.
fn ensure_seams_tex(world: &World, root: &Path, own_dir: &str, vfs: &crate::vfs::Vfs, layer: &BlendLayer, level: u8) -> Option<String> {
    let (tex, bytes, from_alpha) = seams_source(own_dir, vfs, layer, level)?;
    let rel = format!("materials/{tex}.vtf");
    if !root.join(&rel).is_file() {
        let (w, hh, rgba) = crate::texture::load_rgba(&bytes)?;
        let vtf = crate::heightmix::vtf(w, hh, &crate::heightmix::heights(&rgba, from_alpha), level);
        if crate::collab::content::path_taken_with_other_bytes(world, &rel, &vtf) {
            return None;
        }
        if let Err(e) = write_atomic_bytes(&root.join(&rel), &vtf) {
            crate::wlog!("краска: {e}");
            return None;
        }
        vfs.rescan_project();
    }
    Some(tex)
}

/// The name of the modulation texture for `layer` at `level`, with the picture it is made from and whether the
/// height is that picture's alpha.
fn seams_source(own_dir: &str, vfs: &crate::vfs::Vfs, layer: &BlendLayer, level: u8) -> Option<(String, Vec<u8>, bool)> {
    let (src, from_alpha) = match layer.pbr_height().and(clean_val(&layer.pbr_bump)) {
        Some(b) => (b.to_string(), true),
        None => (layer.tex.clone(), false),
    };
    let bytes = vfs.read(&crate::material::vtf_path(&src))?;
    let h = bytes.iter().chain(src.as_bytes()).chain(&[level, from_alpha as u8]).fold(2166136261u32, |h, c| (h ^ *c as u32).wrapping_mul(16777619));
    let stem = crate::content::import::slug(layer.tex.rsplit('/').next().unwrap_or(&layer.tex));
    Some((format!("{own_dir}/seams_{stem}_{level}_{:06x}", h & 0xff_ffff), bytes, from_alpha))
}

/// Whether `tex` is a modulation texture this painter writes into the map's folder `own_dir`.
fn is_own_seams(tex: &str, own_dir: &str) -> bool {
    let t = crate::vfs::normalize(tex);
    t.split_once('/').is_some_and(|(d, leaf)| d.eq_ignore_ascii_case(own_dir) && !leaf.contains('/') && leaf.starts_with("seams_"))
}

struct OwnBlendParsed {
    a: String,
    sa: String,
    b: String,
    sb: String,
    xa: Option<String>,
    xb: Option<String>,
    bump_a: Option<String>,
    bump_b: Option<String>,
    fallback: Option<String>,
    modulate: Option<String>,
}

fn exact_kv_line_indented<'a>(line: &'a str, indent: &str) -> Option<(&'a str, &'a str)> {
    let rest = line.strip_prefix(indent)?.strip_prefix('"')?;
    let (k, rest) = rest.split_once("\" \"")?;
    let v = rest.strip_suffix('"')?;
    if k.contains('"') || v.contains('"') || k.contains(['\r', '\n']) || v.contains(['\r', '\n']) {
        return None;
    }
    Some((k, v))
}

fn exact_kv_line(line: &str) -> Option<(&str, &str)> {
    exact_kv_line_indented(line, "\t")
}

/// Recognises a stock blend VMT whose text is byte-for-byte (line endings aside) what [`blend_vmt_of`] or the
/// earlier colour-only writer emits for some valid inputs, with any `>=DX120` fallback pointing at
/// `expected_pbr`. Regenerates the exact candidate via [`blend_vmt_of`] rather than stripping keys, so hand-made
/// materials (extra keys, unsupported combinations, reordered keys, formatting tweaks, comments) return None.
fn parse_own_blend(text: &str, expected_pbr: &str) -> Option<OwnBlendParsed> {
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let body = text.strip_suffix(nl)?;
    let lines: Vec<&str> = body.split(nl).collect();
    if lines.len() < 7 || lines[0] != "\"WorldVertexTransition\"" || lines[1] != "{" || lines[lines.len() - 1] != "}" {
        return None;
    }
    let non_empty = |v: &str| !v.trim().is_empty() && !v.contains('"');
    let (a, sa, b, sb) = (
        exact_kv_line(lines[2]).filter(|(k, v)| *k == "$basetexture" && non_empty(v))?.1,
        exact_kv_line(lines[3]).filter(|(k, v)| *k == "$surfaceprop" && non_empty(v))?.1,
        exact_kv_line(lines[4]).filter(|(k, v)| *k == "$basetexture2" && non_empty(v))?.1,
        exact_kv_line(lines[5]).filter(|(k, v)| *k == "$surfaceprop2" && non_empty(v))?.1,
    );
    let mut kv_end = lines.len() - 1;
    let mut fallback = None;
    if kv_end >= 10 && lines[kv_end - 4] == "\t\">=DX120\"" && lines[kv_end - 3] == "\t{" && lines[kv_end - 1] == "\t}" {
        let (k, v) = exact_kv_line_indented(lines[kv_end - 2], "\t\t")?;
        if k != "$fallbackmaterial" || !v.eq_ignore_ascii_case(expected_pbr) {
            return None;
        }
        fallback = Some(v.to_string());
        kv_end -= 4;
    }
    let (mut xa, mut xb) = (None, None);
    let (mut bump_a, mut bump_b) = (None, None);
    let (mut bxf_a, mut bxf_b) = (None, None);
    let (mut has_env, mut env_tint, mut has_norm_alpha) = (false, None, false);
    let (mut modulate, mut mask_xf): (Option<String>, Option<&str>) = (None, None);
    for &line in &lines[6..kv_end] {
        let (k, v) = exact_kv_line(line)?;
        if !non_empty(v) {
            return None;
        }
        match k {
            "$basetexturetransform" if xa.is_none() => xa = Some(v.to_string()),
            "$basetexturetransform2" if xb.is_none() => xb = Some(v.to_string()),
            "$bumpmap" if bump_a.is_none() => bump_a = Some(v.to_string()),
            "$bumpmap2" if bump_b.is_none() => bump_b = Some(v.to_string()),
            "$bumptransform" if bxf_a.is_none() => bxf_a = Some(v.to_string()),
            "$bumptransform2" if bxf_b.is_none() => bxf_b = Some(v.to_string()),
            "$envmap" if !has_env && v == "env_cubemap" => has_env = true,
            "$envmaptint" if env_tint.is_none() => {
                let c = crate::material::parse_color(v)?;
                if !c.iter().all(|x| x.is_finite() && (0.0..=1.0).contains(x)) {
                    return None;
                }
                env_tint = Some(c);
            }
            "$normalmapalphaenvmapmask" if !has_norm_alpha && v == "1" => has_norm_alpha = true,
            "$blendmodulatetexture" if modulate.is_none() => modulate = Some(v.to_string()),
            "$blendmasktransform" if mask_xf.is_none() => mask_xf = Some(v),
            _ => return None,
        }
    }
    if mask_xf.is_some() && (modulate.is_none() || mask_xf != xa.as_deref()) {
        return None;
    }
    let mut cand_a = BlendLayer::plain(a, sa);
    cand_a.modulate = modulate.clone();
    let mut cand_b = BlendLayer::plain(b, sb);
    cand_a.transform = xa.clone();
    cand_b.transform = xb.clone();
    match (bump_a.as_deref(), bump_b.as_deref()) {
        (Some(ba), Some(bb)) => {
            cand_a.bump = Some(ba.to_string());
            cand_b.bump = Some(bb.to_string());
            cand_a.bump_transform = bxf_a;
            cand_b.bump_transform = bxf_b;
            if has_env {
                let tint = env_tint?;
                if !has_norm_alpha {
                    return None;
                }
                let sh = Some(Shine { tint, mask: EnvMask::NormalAlpha });
                cand_a.shine = sh;
                cand_b.shine = sh;
            } else if env_tint.is_some() || has_norm_alpha {
                return None;
            }
        }
        (None, None) => {
            if bxf_a.is_some() || bxf_b.is_some() || has_env || env_tint.is_some() || has_norm_alpha {
                return None;
            }
        }
        _ => return None,
    }
    if fallback.is_some() {
        cand_a.mrao = Some(PBR_PROBE.into());
    }
    let regen = blend_vmt_of(&cand_a, &cand_b, None, fallback.as_deref()).text;
    if regen.replace("\r\n", nl) != text {
        return None;
    }
    Some(OwnBlendParsed { a: a.to_string(), sa: sa.to_string(), b: b.to_string(), sb: sb.to_string(), xa, xb, bump_a, bump_b, fallback, modulate })
}

struct OwnPbrBlendParsed<'a> {
    a: &'a str,
    sa: &'a str,
    b: &'a str,
    sb: &'a str,
    xa: Option<&'a str>,
    xb: Option<&'a str>,
    bump_a: Option<&'a str>,
    bump_b: Option<&'a str>,
    mrao_a: &'a str,
    mrao_b: &'a str,
}

/// Recognises a two-layer `PBR_Brush` ground companion whose text is byte-for-byte (line endings aside)
/// what [`pbr_blend_vmt`] emits from the fields parsed out of it, with at least one real MRAO texture.
fn parse_own_pbr_blend(text: &str) -> Option<OwnPbrBlendParsed<'_>> {
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let body = text.strip_suffix(nl)?;
    let lines: Vec<&str> = body.split(nl).collect();
    if lines.len() < 10 || lines[0] != "\"PBR_Brush\"" || lines[1] != "{" || lines[lines.len() - 1] != "}" {
        return None;
    }
    let non_empty = |v: &str| !v.trim().is_empty() && !v.contains('"');
    let a = exact_kv_line(lines[2]).filter(|(k, v)| *k == "$basetexture" && non_empty(v))?.1;
    let sa = exact_kv_line(lines[3]).filter(|(k, v)| *k == "$surfaceprop" && non_empty(v))?.1;
    let b = exact_kv_line(lines[4]).filter(|(k, v)| *k == "$basetexture2" && non_empty(v))?.1;
    let sb = exact_kv_line(lines[5]).filter(|(k, v)| *k == "$surfaceprop2" && non_empty(v))?.1;
    let (mut xa, mut xb) = (None, None);
    let (mut bump_a, mut bump_b) = (None, None);
    let (mut mrao_a, mut mrao_b) = (None, None);
    let mut has_env = false;
    let (mut px_on, mut px_depth, mut px_center) = (false, None, None);
    for &line in &lines[6..lines.len() - 1] {
        let (k, v) = exact_kv_line(line)?;
        if !non_empty(v) {
            return None;
        }
        match k {
            "$basetexturetransform" if xa.is_none() => xa = Some(v),
            "$basetexturetransform2" if xb.is_none() => xb = Some(v),
            "$bumpmap" if bump_a.is_none() => bump_a = Some(v),
            "$bumpmap2" if bump_b.is_none() => bump_b = Some(v),
            "$mraotexture" if mrao_a.is_none() => mrao_a = Some(v),
            "$mraotexture2" if mrao_b.is_none() => mrao_b = Some(v),
            "$envmap" if !has_env && v == "env_cubemap" => has_env = true,
            "$parallax" if !px_on && v == "1" => px_on = true,
            "$parallaxdepth" if px_depth.is_none() => px_depth = Some(v),
            "$parallaxcenter" if px_center.is_none() => px_center = Some(v),
            _ => return None,
        }
    }
    if !has_env {
        return None;
    }
    let (mrao_a, mrao_b) = (mrao_a?, mrao_b?);
    if mrao_a.eq_ignore_ascii_case(DEFAULT_MRAO) && mrao_b.eq_ignore_ascii_case(DEFAULT_MRAO) {
        return None;
    }
    let parallax = match (px_on, px_depth, px_center) {
        (true, Some(d), Some(c)) => Some((d, c)),
        (false, None, None) => None,
        _ => return None,
    };
    let expected = pbr_blend_vmt(a, sa, b, sb, xa, xb, bump_a, bump_b, mrao_a, mrao_b, parallax);
    if expected.replace("\r\n", nl) != text {
        return None;
    }
    Some(OwnPbrBlendParsed { a, sa, b, sb, xa, xb, bump_a, bump_b, mrao_a, mrao_b })
}

/// True when `pbr_text` is an exact canonical two-layer `PBR_Brush` companion emitted by [`pbr_blend_vmt`]
/// and its base material (from `read_base`) is an exact canonical `WorldVertexTransition` blend emitted by
/// [`blend_vmt_of`] whose `>=DX120` `$fallbackmaterial` names `expected_pbr` with matching layer fields
/// (CRLF/LF differences aside). Used only for picker hiding in `content::import::is_pbr_part`, never for
/// destructive single-layer ownership.
pub(crate) fn is_own_pbr_blend_for(
    expected_pbr: &str,
    pbr_text: &str,
    read_base: impl FnOnce() -> Option<String>,
) -> bool {
    let Some(pbr) = parse_own_pbr_blend(pbr_text) else {
        return false;
    };
    let Some(stock_text) = read_base() else {
        return false;
    };
    let Some(stock) = parse_own_blend(&stock_text, expected_pbr) else {
        return false;
    };
    let bump_ok = |mrao: &str, pbr_bump: Option<&str>, stock_bump: Option<&str>| match stock_bump {
        None => true,
        Some(sb) if mrao.eq_ignore_ascii_case(DEFAULT_MRAO) => pbr_bump == Some(sb),
        Some(_) => pbr_bump.is_some(),
    };
    stock.fallback.is_some()
        && pbr.a == stock.a
        && pbr.sa == stock.sa
        && pbr.b == stock.b
        && pbr.sb == stock.sb
        && pbr.xa == stock.xa.as_deref()
        && pbr.xb == stock.xb.as_deref()
        && bump_ok(pbr.mrao_a, pbr.bump_a, stock.bump_a.as_deref())
        && bump_ok(pbr.mrao_b, pbr.bump_b, stock.bump_b.as_deref())
}

/// Resolves the two source layers of an existing own blend on disk, disambiguating by its leaf hash when two or
/// more materials in `extras` share one colour texture. Returns `None` if ambiguous so one material never hijacks
/// another's blend.
#[allow(clippy::too_many_arguments)]
fn resolve_existing_sources(
    vfs: &crate::vfs::Vfs,
    leaf: &str,
    stock_text: &str,
    pbr_mat: &str,
    pbr_disk: Option<&str>,
    parsed: &OwnBlendParsed,
    pairs: &[Pair],
    extras: &[(String, String)],
    own_dir: &str,
) -> Option<(BlendLayer, String, BlendLayer, String)> {
    let cands_for = |tex: &str| -> Vec<String> {
        extras
            .iter()
            .filter(|(t, _)| t.eq_ignore_ascii_case(tex))
            .map(|(_, m)| crate::vfs::normalize(m))
            .collect()
    };
    let ca = cands_for(&parsed.a);
    let cb = cands_for(&parsed.b);
    let (pref_a, pref_b) = if ca.len() <= 1 && cb.len() <= 1 {
        (ca.first().cloned(), cb.first().cloned())
    } else {
        let base_leaf = strip_collision_suffix(leaf);
        let stock_crlf = stock_text.replace("\r\n", "\n").replace('\n', "\r\n");
        let stock_probe = stock_crlf.replace(pbr_mat, PBR_PROBE);
        let pbr_crlf = pbr_disk.map(|t| t.replace("\r\n", "\n").replace('\n', "\r\n")).unwrap_or_default();
        let list_a: Vec<Option<String>> = if ca.is_empty() { vec![None] } else { ca.into_iter().map(Some).collect() };
        let list_b: Vec<Option<String>> = if cb.is_empty() { vec![None] } else { cb.into_iter().map(Some).collect() };
        let mut matched: Vec<(Option<String>, Option<String>)> = Vec::new();
        for a_opt in &list_a {
            let (_, sa) = resolve_layer(vfs, &parsed.a, a_opt.as_deref(), pairs, extras, &parsed.sa, Some(own_dir));
            for b_opt in &list_b {
                let (_, sb) = resolve_layer(vfs, &parsed.b, b_opt.as_deref(), pairs, extras, &parsed.sb, Some(own_dir));
                if base_leaf.eq_ignore_ascii_case(&leaf_hash_from_texts(&parsed.a, &parsed.b, &sa, &sb, &stock_probe, &pbr_crlf)) {
                    matched.push((a_opt.clone(), b_opt.clone()));
                }
            }
        }
        if matched.len() == 1 {
            matched.remove(0)
        } else {
            return None;
        }
    };
    let (mut la, src_a) = resolve_layer(vfs, &parsed.a, pref_a.as_deref(), pairs, extras, &parsed.sa, Some(own_dir));
    let (mut lb, src_b) = resolve_layer(vfs, &parsed.b, pref_b.as_deref(), pairs, extras, &parsed.sb, Some(own_dir));
    la.transform = parsed.xa.clone();
    lb.transform = parsed.xb.clone();
    la.modulate = parsed.modulate.clone();
    Some((la, src_a, lb, src_b))
}

/// Every material referenced on an actual displacement (ground) side of `doc`, normalised without `materials/` or `.vmt`.
pub fn doc_ground_materials(doc: &crate::doc::Doc) -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    for (id, _) in doc.solids() {
        let Some(text) = doc.solid(id) else { continue };
        if !crate::brushedit::has_disp(text) {
            continue;
        }
        let lines: Vec<&str> = text.lines().collect();
        for s in crate::disp_make::side_spans(&lines) {
            if lines[s.start..=s.end].iter().any(|l| l.trim() == "dispinfo") {
                let m = crate::vfs::normalize(&s.material).trim_start_matches("materials/").trim_end_matches(".vmt").to_string();
                if !m.is_empty() {
                    out.insert(m);
                }
            }
        }
    }
    out
}

fn pairs_and_extras(world: &mut World, vfs: &crate::vfs::Vfs) -> (Vec<Pair>, Vec<(String, String)>) {
    if world.contains_resource::<crate::terrain::Terrain>() {
        build(world);
        let p = world.resource::<Palette>();
        return (p.pairs.clone(), p.extras.clone());
    }
    let key = world.get_resource::<crate::editor::Editor>().and_then(|e| e.doc.world_key(KEY)).unwrap_or_default();
    let extras = extras_of(vfs, &key);
    let used: Vec<String> = world.get_resource::<crate::editor::Editor>().map(|ed| crate::content::refs(&ed.doc).materials.into_keys().collect()).unwrap_or_default();
    (blends(vfs, &used), extras)
}

fn is_own_flat_tex(tex: &str, own_dir: &str) -> bool {
    let n = crate::vfs::normalize(tex);
    let n = n.trim_start_matches("materials/").trim_end_matches(".vtf");
    let Some((d, leaf)) = n.rsplit_once('/') else { return false };
    d.eq_ignore_ascii_case(own_dir)
        && (leaf == "flat_normal" || leaf.strip_prefix("flat_normal_").is_some_and(|k| !k.is_empty() && k.bytes().all(|b| b.is_ascii_digit())))
}

fn flat_normals_in_vmt(text: &str, own_dir: &str) -> Vec<String> {
    let mut out = Vec::new();
    for node in crate::kv::parse(text) {
        for c in node.children() {
            if c.key.eq_ignore_ascii_case("$bumpmap") || c.key.eq_ignore_ascii_case("$bumpmap2") {
                if let Some(v) = c.str().and_then(clean_tex) {
                    if is_own_flat_tex(&v, own_dir) && !out.contains(&v) {
                        out.push(v);
                    }
                }
            }
        }
    }
    out
}

/// Checks whether `mat` is an editor-written ground blend of the open map whose text is out of date relative to
/// its two source materials. When stale, ensures an up-to-date blend exists under a free path (never modifying or
/// deleting `mat` or its companion), refreshes the palette, and returns the new uppercase material name so the
/// caller's paint stroke swaps only the sides it touches. Returns `Ok(None)` when `mat` is not ours, ambiguous,
/// or already up to date.
pub fn upgrade_stale_blend(world: &mut World, mat: &str) -> Result<Option<String>, String> {
    let norm = crate::vfs::normalize(mat).trim_start_matches("materials/").trim_end_matches(".vmt").to_string();
    if is_pbr_mat(&norm) {
        return Ok(None);
    }
    let Ok((root, own_dir)) = crate::groundsel::map_own_dir(world, "") else { return Ok(None) };
    let Some((dir, leaf)) = norm.rsplit_once('/') else { return Ok(None) };
    let rel = format!("materials/{norm}.vmt");
    if !dir.eq_ignore_ascii_case(&own_dir) || leaf.is_empty() || !crate::vfs::safe_rel(&rel) {
        return Ok(None);
    }
    let path = root.join(&rel);
    if !path.is_file() {
        return Ok(None);
    }
    let Ok(text) = std::fs::read_to_string(&path) else { return Ok(None) };
    let pbr_mat = format!("{norm}_pbr");
    let Some(parsed) = parse_own_blend(&text, &pbr_mat) else { return Ok(None) };
    sync_project_root(world, &root);
    let Some(vfs) = world.get_resource::<crate::assets::Lib>().map(|l| l.vfs.clone()) else { return Ok(None) };
    let (pairs, extras) = pairs_and_extras(world, &vfs);
    let pbr_path = root.join(format!("materials/{pbr_mat}.vmt"));
    let pbr_disk = match std::fs::read_to_string(&pbr_path) {
        Ok(t) => Some(t),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(_) => return Ok(None),
    };
    let Some((la, src_a, lb, src_b)) = resolve_existing_sources(&vfs, leaf, &text, &pbr_mat, pbr_disk.as_deref(), &parsed, &pairs, &extras, &own_dir) else {
        return Ok(None);
    };
    let flat = choose_flat_normal_in(world, &root, &own_dir)?;
    let wants_pbr = la.has_pbr() || lb.has_pbr();
    let out_same = blend_vmt_of(&la, &lb, Some(&flat), wants_pbr.then_some(pbr_mat.as_str()));
    let eq_nl = |x: &str, y: &str| x.replace("\r\n", "\n") == y.replace("\r\n", "\n");
    let stock_same = eq_nl(&out_same.text, &text);
    let pbr_same = match (&out_same.pbr, &pbr_disk) {
        (Some(w), Some(h)) => eq_nl(w, h),
        (None, _) => true,
        (Some(_), None) => false,
    };
    if stock_same && pbr_same {
        if out_same.uses_flat && ensure_flat_normal(&root, &flat)? {
            vfs.rescan_project();
        }
        return Ok(None);
    }
    let base_leaf = blend_leaf_for(&la, &lb, &src_a, &src_b, Some(&flat), true);
    let (new_leaf, out_new) = pick_free_blend_leaf(world, &root, &own_dir, &base_leaf, leaf, &la, &lb, &flat)?;
    let names = world.get_resource::<crate::ui::UiState>().map(|u| u.terrain.swatches.clone()).unwrap_or_default();
    let name = |t: &str| names.iter().find(|(x, _)| x == t).map_or_else(|| name_of(t), |(_, n)| n.clone());
    let title = format!("Смесь: {} и {}", name(&parsed.a), name(&parsed.b));
    let m = crate::groundsel::map_blend(world, &new_leaf, &out_new, &title, "")?;
    if world.contains_resource::<Palette>() {
        invalidate(world);
        build(world);
    }
    crate::wlog!("краска: новая смесь для устаревшей {norm} — {m}");
    Ok(Some(m.to_ascii_uppercase()))
}

/// Before a build, ensures that missing helper files named by the open map's ground blends (flat normal maps, joint
/// masks and companion `_pbr.vmt` files) exist on disk. Never modifies or deletes any existing `.vmt` or `.vtf`, and never
/// changes the document, revision, dirty flag, or undo/redo history.
pub fn ensure_map_blend_files(world: &mut World) {
    let Ok((root, own_dir)) = crate::groundsel::map_own_dir(world, "") else { return };
    let ground_mats: Vec<String> = world
        .get_resource::<crate::editor::Editor>()
        .map(|ed| {
            doc_ground_materials(&ed.doc)
                .into_iter()
                .filter(|m| !is_pbr_mat(m) && m.rsplit_once('/').is_some_and(|(d, _)| d.eq_ignore_ascii_case(&own_dir)))
                .collect()
        })
        .unwrap_or_default();
    if ground_mats.is_empty() {
        return;
    }
    let mut wrote_any = false;
    let mut cached_pe: Option<(Vec<Pair>, Vec<(String, String)>)> = None;
    for mat in ground_mats {
        let Some((_, leaf)) = mat.rsplit_once('/') else { continue };
        let rel = format!("materials/{mat}.vmt");
        if leaf.is_empty() || !crate::vfs::safe_rel(&rel) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(root.join(&rel)) else { continue };
        let named_flats = flat_normals_in_vmt(&text, &own_dir);
        for f in &named_flats {
            if !root.join(format!("materials/{f}.vtf")).exists() {
                match ensure_flat_normal(&root, f) {
                    Ok(true) => wrote_any = true,
                    Ok(false) => {}
                    Err(e) => crate::wlog!("краска: не записать {f}: {e}"),
                }
            }
        }
        let pbr_mat = format!("{mat}_pbr");
        let Some(parsed) = parse_own_blend(&text, &pbr_mat) else { continue };
        // a joint mask gone from the folder is made again from the same picture; a changed picture would give
        // another mask, so then nothing is written
        if let Some(mask) = parsed.modulate.as_deref().filter(|m| is_own_seams(m, &own_dir) && !root.join(format!("materials/{m}.vtf")).exists()) {
            let level = mask.rsplit('_').nth(1).and_then(|l| l.parse::<u8>().ok());
            let vfs = world.get_resource::<crate::assets::Lib>().map(|l| l.vfs.clone());
            if let (Some(level), Some(vfs)) = (level, vfs) {
                let (pairs, extras) = cached_pe.get_or_insert_with(|| pairs_and_extras(world, &vfs));
                let fb = parsed.fallback.clone().unwrap_or_else(|| pbr_mat.clone());
                let la = resolve_existing_sources(&vfs, leaf, &text, &fb, None, &parsed, pairs, extras, &own_dir).map(|x| x.0);
                match la.filter(|la| seams_source(&own_dir, &vfs, la, level).is_some_and(|s| s.0.eq_ignore_ascii_case(mask))) {
                    Some(la) if ensure_seams_tex(world, &root, &own_dir, &vfs, &la, level).is_some() => wrote_any = true,
                    _ => crate::wlog!("краска: маску переходов {mask} не сделать заново"),
                }
            }
        }
        let Some(fb) = &parsed.fallback else { continue };
        let pbr_path = root.join(format!("materials/{fb}.vmt"));
        if pbr_path.is_file() {
            if let Ok(pbr_text) = std::fs::read_to_string(&pbr_path) {
                for f in flat_normals_in_vmt(&pbr_text, &own_dir) {
                    if !root.join(format!("materials/{f}.vtf")).exists() {
                        match ensure_flat_normal(&root, &f) {
                            Ok(true) => wrote_any = true,
                            Ok(false) => {}
                            Err(e) => crate::wlog!("краска: не записать {f}: {e}"),
                        }
                    }
                }
            }
            continue;
        }
        if pbr_path.exists() {
            continue;
        }
        let Some(vfs) = world.get_resource::<crate::assets::Lib>().map(|l| l.vfs.clone()) else { continue };
        let (pairs, extras) = cached_pe.get_or_insert_with(|| pairs_and_extras(world, &vfs));
        let Some((la, _, lb, _)) = resolve_existing_sources(&vfs, leaf, &text, fb, None, &parsed, pairs, extras, &own_dir) else {
            continue;
        };
        let flat_opt = named_flats.first().cloned().or_else(|| choose_flat_normal_in(world, &root, &own_dir).ok());
        let out = blend_vmt_of(&la, &lb, flat_opt.as_deref(), Some(fb));
        if let Some(pbr_text) = &out.pbr {
            if out.uses_flat {
                if let Some(f) = out.flat_tex.as_deref().or(flat_opt.as_deref()) {
                    if !root.join(format!("materials/{f}.vtf")).exists() {
                        match ensure_flat_normal(&root, f) {
                            Ok(true) => wrote_any = true,
                            Ok(false) => {}
                            Err(e) => crate::wlog!("краска: не записать {f}: {e}"),
                        }
                    }
                }
            }
            match ensure_pbr_vmt(&root, fb, pbr_text) {
                Ok(true) => wrote_any = true,
                Ok(false) => {}
                Err(e) => crate::wlog!("краска: не записать {fb}: {e}"),
            }
        }
    }
    if wrote_any {
        if let Some(vfs) = world.get_resource::<crate::assets::Lib>().map(|l| l.vfs.clone()) {
            let same_root = vfs.project_root().is_some_and(|r| {
                let n = |p: &Path| crate::vfs::normalize(&p.to_string_lossy()).trim_end_matches('/').to_string();
                n(&r) == n(&root)
            });
            if same_root {
                if world.contains_resource::<Palette>() {
                    crate::content::rescan(world);
                } else {
                    vfs.rescan_project();
                }
            }
        }
    }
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
        if !m.eq_ignore_ascii_case(&mat) && list.len() < EXTRAS {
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
    u.terrain.swatch_mat = Some(mat.clone());
    u.terrain.ask = None;
    u.terrain.note = None;
    Ok(json!({"texture": tex, "material": mat}))
}

/// The texture showing most at the vertex of patch `p` nearest to `c`: the eyedropper.
pub fn texture_at(pairs: &[Pair], p: &crate::terrain::Patch, c: crate::brush::V3) -> Option<String> {
    let q = pair_of(pairs, &p.material)?;
    let k = (0..p.pos.len()).min_by(|&i, &j| {
        let d = |k: usize| (0..3).map(|a| (p.pos[k][a] - c[a]).powi(2)).sum::<f64>();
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
pub(crate) fn rescale_axis(v: &str, m: f64) -> Option<String> {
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
    let (sw, sw_mats, paired): (Vec<(String, String)>, Vec<Option<String>>, Vec<(String, String)>) = {
        let p = world.resource::<Palette>();
        (
            p.swatches.iter().map(|s| (s.tex.clone(), s.name.clone())).collect(),
            p.swatches.iter().map(|s| s.mat.clone()).collect(),
            p.paired().map(|s| (s.tex.clone(), s.name.clone())).collect(),
        )
    };
    {
        let t = &world.resource::<crate::ui::UiState>().terrain;
        if t.swatches == sw && t.swatch_mats == sw_mats && t.paired == paired {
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
        t.swatch_mat = None;
    } else if let (Some(tex), Some(mat)) = (&t.swatch, &t.swatch_mat) {
        let ok = sw.iter().zip(&sw_mats).any(|((s, _), m)| s == tex && m.as_deref().is_some_and(|x| x.eq_ignore_ascii_case(mat)));
        if !ok {
            t.swatch_mat = None;
        }
    }
    if !has_paired(&t.path_swatch) {
        t.path_swatch = None;
    }
    if t.auto_roles.iter().any(|r| !has_paired(r)) || paired.is_empty() {
        t.auto_roles = [None, None, None, None];
    }
    t.ask = None;
    t.swatches = sw;
    t.swatch_mats = sw_mats;
    t.paired = paired;
}

/// The «Красить» part of the tool card: big swatches, soft or hard edge, and the question when a face already
/// has two textures.
pub fn card(ui: &mut egui::Ui, t: &mut crate::sculpt::SculptUi) {
    use crate::ui::{prop, theme};
    if t.swatches.is_empty() {
        prop::note(ui, "У этой земли пока одна текстура. Нажмите «Другая…» и выберите вторую — ей можно будет красить");
    }
    let ctx = ui.ctx().clone();
    // four to a row, the name in up to two lines under the picture
    let side = ((ui.available_width() - 3.0 * 6.0) / 4.0).floor().clamp(56.0, 96.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
        for (i, (tex, name)) in t.swatches.clone().iter().enumerate() {
            let sw_mat = t.swatch_mats.get(i).cloned().flatten();
            let on = t.swatch.as_deref() == Some(tex.as_str())
                && (t.swatch_mat.is_none() || sw_mat.as_deref() == t.swatch_mat.as_deref());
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
            let tip = if t.square_pick.is_some() { format!("Положить на квадрат: {name}") } else { format!("Красить: {name}") };
            if resp.on_hover_text(tip).clicked() {
                match (t.square_pick.take(), &t.square) {
                    (Some(slot), Some(sq)) => {
                        let old = sq.tex[slot].clone();
                        t.square_pin = Some(sq.at);
                        t.square_do = Some((sq.at, crate::seams::SquareOp::Replace { old, new: tex.clone(), new_mat: sw_mat }));
                    }
                    _ => {
                        t.swatch = Some(tex.clone());
                        t.swatch_mat = sw_mat;
                        t.ask = None;
                        t.note = None;
                    }
                }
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
                    // the answer is for this square alone: its texture is replaced now, and the next square with two
                    // textures is asked again
                    if let Some(at) = t.ask_at {
                        t.square_do = Some((at, crate::seams::SquareOp::Replace { old: Some(tex.clone()), new: s.clone(), new_mat: t.swatch_mat.clone() }));
                    }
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
    square_card(ui, t);
    seams_card(ui, t);
}

/// The two textures of one square, each replaceable from the palette, swapped, or one kept on all of it.
fn square_card(ui: &mut egui::Ui, t: &mut crate::sculpt::SculptUi) {
    use crate::ui::{prop, theme};
    let wall = t.square.as_ref().is_some_and(|s| s.wall);
    // the same card for paint on a block, in words that do not call a wall the ground
    let title = if wall { "Участок стены" } else { "Квадрат земли" };
    prop::section(ui, title);
    let Some(sq) = t.square.clone() else {
        prop::note(ui, "Наведите кисть на землю или покрашенную стену — здесь появятся две текстуры участка под ней");
        return;
    };
    let ctx = ui.ctx().clone();
    let side = ((ui.available_width() - 6.0) / 2.0).floor().clamp(56.0, 96.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
        for slot in 0..2 {
            let tex = sq.tex[slot].clone();
            let (r, resp) = ui.allocate_exact_size(egui::vec2(side, side + 34.0), egui::Sense::click());
            let img = egui::Rect::from_min_size(r.min, egui::vec2(side, side));
            let picking = t.square_pick == Some(slot);
            let hot = resp.hovered() || picking;
            let name = match &tex {
                Some(x) => name_of_in(t, x),
                None => "Вторая…".to_string(),
            };
            match tex.as_deref().and_then(|x| t.thumbs.get(&ctx, x)) {
                Some(id) => {
                    ui.painter().image(id, img, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), if sq.shows[slot] { egui::Color32::WHITE } else { egui::Color32::from_gray(120) });
                }
                None => {
                    ui.painter().rect_filled(img, 4.0, theme::BG);
                    if tex.is_none() {
                        ui.painter().text(img.center(), egui::Align2::CENTER_CENTER, "+", egui::FontId::proportional(side * 0.45), if hot { theme::ACCENT } else { theme::TEXT });
                    }
                }
            }
            let edge = if picking { egui::Stroke::new(3.0, theme::ACCENT) } else { egui::Stroke::new(1.0, if hot { theme::ACCENT } else { theme::LINE }) };
            ui.painter().rect_stroke(img, 4.0, edge, egui::StrokeKind::Inside);
            let mut job = egui::text::LayoutJob::simple(name.clone(), egui::FontId::proportional(12.5), if hot { theme::ACCENT } else { theme::TEXT }, side);
            job.halign = egui::Align::Center;
            job.wrap.max_rows = 2;
            let g = ui.painter().layout_job(job);
            ui.painter().galley(egui::pos2(r.center().x, img.bottom() + 3.0), g, theme::TEXT);
            theme::mark(&ctx, format!("paint:square:{slot}"), r);
            let tip = match &tex {
                Some(_) if !sq.shows[slot] => crate::cmds::fill(&format!("«{name}» на этом участке сейчас не видна. {{mouse:left}} — выбрать вместо неё другую из палитры")),
                Some(_) => crate::cmds::fill(&format!("{{mouse:left}} — выбрать в палитре текстуру вместо «{name}»: она ляжет там, где была «{name}»")),
                None => crate::cmds::fill("{mouse:left} — выбрать в палитре вторую текстуру участка: ей можно будет красить"),
            };
            if resp.on_hover_text(tip).clicked() {
                t.square_pick = if picking { None } else { Some(slot) };
                t.square_pin = Some(sq.at);
            }
        }
    });
    if let Some(slot) = t.square_pick {
        let what = sq.tex[slot].as_deref().map(|x| format!("Выберите в палитре выше текстуру вместо «{}»", name_of_in(t, x))).unwrap_or_else(|| "Выберите в палитре выше вторую текстуру участка".to_string());
        prop::warn_plain(ui, what);
    }
    prop::buttons(ui, |ui| {
        if let [Some(a), Some(b)] = &sq.tex {
            let (na, nb) = (name_of_in(t, a), name_of_in(t, b));
            let r = ui.button("Поменять местами").on_hover_text(format!("Где была «{na}», станет «{nb}», и наоборот — на всём участке"));
            theme::mark(ui.ctx(), "paint:square:swap", r.rect);
            if r.clicked() {
                t.square_pin = Some(sq.at);
                t.square_do = Some((sq.at, crate::seams::SquareOp::Swap));
            }
            for (x, n, mark) in [(a, &na, "paint:square:only:0"), (b, &nb, "paint:square:only:1")] {
                let r = ui.button(format!("Только «{n}»")).on_hover_text(format!("Залить весь участок текстурой «{n}»"));
                theme::mark(ui.ctx(), mark, r.rect);
                if r.clicked() {
                    t.square_pin = Some(sq.at);
                    t.square_do = Some((sq.at, crate::seams::SquareOp::Only(x.clone())));
                }
            }
        }
        if sq.pinned {
            let r = ui.button("Открепить").on_hover_text("Карточка снова показывает участок под кистью");
            theme::mark(ui.ctx(), "paint:square:unpin", r.rect);
            if r.clicked() {
                t.square_pin = None;
                t.square_pick = None;
            }
        }
    });
    prop::note(ui, if sq.pinned { "Участок закреплён (обведён голубым) · Ctrl + {mouse:left} по земле или стене — другой" } else { "Ctrl + {mouse:left} по земле или стене — закрепить участок, чтобы карточка не перескакивала" });
}

/// Stitching the borders between squares: on by itself after each stroke, or on request.
fn seams_card(ui: &mut egui::Ui, t: &mut crate::sculpt::SculptUi) {
    use crate::ui::{prop, theme};
    prop::check(ui, "Швы", "Когда соседние квадраты на общей границе показывают разные текстуры, после мазка граница плавно сводится к одной текстуре", "paint:seams", &mut t.seams, "сшивать сами");
    prop::buttons(ui, |ui| {
        let r = ui.button("Сшить швы здесь").on_hover_text("Квадраты под кистью (или закреплённый квадрат) с их соседями");
        theme::mark(ui.ctx(), "paint:stitch:here", r.rect);
        if r.clicked() {
            t.stitch_do = Some(false);
        }
        let r = ui.button("Сшить все швы").on_hover_text("Вся земля карты, одним шагом отмены");
        theme::mark(ui.ctx(), "paint:stitch:all", r.rect);
        if r.clicked() {
            t.stitch_do = Some(true);
        }
    });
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

// ------------------------------------------------------------------------------------------ automatic blends

/// A ground blend the painter wrote by itself: `<folder>/blend_…` whose text is exactly what [`blend_vmt_of`]
/// writes. Hand-made blends and the ready grounds of «Новая карта» (`ground_*`) are not.
pub fn is_auto_blend(material: &str, read_vmt: impl FnOnce(&str) -> Option<String>) -> bool {
    let m = crate::vfs::normalize(material);
    let m = m.trim_start_matches("materials/").trim_end_matches(".vmt");
    let Some((dir, leaf)) = m.split_once('/') else { return false };
    if dir.is_empty() || leaf.contains('/') || !leaf.starts_with("blend_") || is_pbr_mat(m) {
        return false;
    }
    read_vmt(m).is_some_and(|t| parse_own_blend(&t, &format!("{m}_pbr")).is_some())
}

/// Files of automatic blends in the map's own folder that nothing of `doc` carries: each blend and its own
/// `_pbr` companion, and the joint masks (`seams_*.vtf`) no material left in the folder names. Flat normals, ready
/// grounds and anything written by hand are never among them.
fn unused_auto_blend_files(root: &Path, own_dir: &str, doc: &crate::doc::Doc) -> Vec<std::path::PathBuf> {
    let dir = root.join("materials").join(own_dir);
    let Ok(meta) = std::fs::symlink_metadata(&dir) else { return Vec::new() };
    if !meta.file_type().is_dir() {
        return Vec::new();
    }
    let mut used: std::collections::HashSet<String> = crate::content::refs(doc).materials.into_keys().collect();
    used.extend(doc_ground_materials(doc).into_iter().map(|m| crate::vfs::normalize(&m)));
    let mut out = Vec::new();
    let mut files: Vec<std::path::PathBuf> = std::fs::read_dir(&dir).into_iter().flatten().flatten().map(|e| e.path()).collect();
    files.sort();
    for p in files {
        let plain = std::fs::symlink_metadata(&p).is_ok_and(|m| m.file_type().is_file());
        let (Some(stem), true) = (p.file_stem().map(|s| s.to_string_lossy().to_string()), plain && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("vmt"))) else { continue };
        let name = crate::vfs::normalize(&format!("{own_dir}/{stem}"));
        if used.contains(&name) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&p) else { continue };
        if !is_auto_blend(&name, |_| Some(text.clone())) {
            continue;
        }
        let pbr = p.with_file_name(format!("{stem}_pbr.vmt"));
        let pbr_plain = std::fs::symlink_metadata(&pbr).is_ok_and(|m| m.file_type().is_file());
        if pbr_plain && std::fs::read_to_string(&pbr).is_ok_and(|t| is_own_pbr_blend_for(&format!("{name}_pbr"), &t, || Some(text.clone()))) {
            out.push(pbr);
        }
        out.push(p);
    }
    // joint masks no material left in the folder names
    let mut named: std::collections::HashSet<String> = std::collections::HashSet::new();
    for p in files_of(&dir, "vmt").into_iter().filter(|p| !out.contains(p)) {
        let Ok(text) = std::fs::read_to_string(&p) else { continue };
        for line in text.lines() {
            let mut q = line.split('"').skip(1).step_by(2);
            if let (Some(_), Some(v)) = (q.next(), q.next()) {
                named.insert(crate::vfs::normalize(v.trim()));
            }
        }
    }
    for p in files_of(&dir, "vtf") {
        let Some(stem) = p.file_stem().map(|s| s.to_string_lossy().to_string()) else { continue };
        let name = crate::vfs::normalize(&format!("{own_dir}/{stem}"));
        if is_own_seams(&name, own_dir) && !named.contains(&name) && !used.contains(&name) {
            out.push(p);
        }
    }
    out
}

/// Plain files of `dir` with extension `ext`, sorted.
fn files_of(dir: &Path, ext: &str) -> Vec<std::path::PathBuf> {
    let mut v: Vec<std::path::PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| std::fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_file()) && p.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext)))
        .collect();
    v.sort();
    v
}

/// Once per opened map, while its undo history is still empty: automatic blends of its own folder that it no longer
/// carries are deleted. Not while working together, where the server holds the files.
pub fn tidy_unused_blends(world: &mut World) {
    static SEEN: Mutex<Option<(std::path::PathBuf, u64)>> = Mutex::new(None);
    let Some(key) = world.get_resource::<crate::editor::Editor>().map(|e| (e.doc.path.clone(), e.doc.opened)) else { return };
    {
        let mut seen = SEEN.lock().unwrap();
        if seen.as_ref() == Some(&key) {
            return;
        }
        *seen = Some(key);
    }
    let fresh = world.get_resource::<crate::editor::History>().is_some_and(|h| h.undo.is_empty() && h.redo.is_empty());
    if !fresh || crate::collab::client::shared() || crate::collab::client::active(world) {
        return;
    }
    tidy_unused_blends_now(world);
}

fn tidy_unused_blends_now(world: &mut World) -> usize {
    let Ok((root, own_dir)) = crate::groundsel::map_own_dir(world, "") else { return 0 };
    let files = match world.get_resource::<crate::editor::Editor>() {
        Some(ed) => unused_auto_blend_files(&root, &own_dir, &ed.doc),
        None => return 0,
    };
    let gone = files.iter().filter(|p| std::fs::remove_file(p).is_ok()).count();
    if gone > 0 {
        crate::wlog!("краска: убрано неиспользуемых смесей земли: {gone} в {}", root.join("materials").join(&own_dir).display());
        let vfs = world.get_resource::<crate::assets::Lib>().map(|l| l.vfs.clone());
        if vfs.as_ref().and_then(|v| v.project_root()).is_some_and(|r| crate::content::same_path(&r, &root)) {
            if world.contains_resource::<Palette>() {
                crate::content::rescan(world);
            } else if let Some(v) = vfs {
                v.rescan_project();
            }
        }
    }
    gone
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

    #[test]
    fn plain_blend_matches_colour_only_text_exactly() {
        let legacy = "\"WorldVertexTransition\"\r\n{\r\n\t\"$basetexture\" \"nature/dirt\"\r\n\t\"$surfaceprop\" \"dirt\"\r\n\t\"$basetexture2\" \"nature/grass\"\r\n\t\"$surfaceprop2\" \"grass\"\r\n}\r\n";
        let out = blend_vmt_of(&BlendLayer::plain("nature/dirt", "dirt"), &BlendLayer::plain("nature/grass", "grass"), Some("rh_m/flat_normal"), Some("rh_m/blend_pbr"));
        assert!(!out.uses_flat);
        assert!(out.pbr.is_none());
        assert_eq!(out.text, legacy);
        assert_eq!(blend_vmt("nature/dirt", "dirt", "nature/grass", "grass"), legacy);
    }

    #[test]
    fn unbumped_blend_stays_byte_identical_to_colour_only_writer() {
        let legacy = "\"WorldVertexTransition\"\r\n{\r\n\t\"$basetexture\" \"nature/dirt\"\r\n\t\"$surfaceprop\" \"dirt\"\r\n\t\"$basetexture2\" \"nature/grass\"\r\n\t\"$surfaceprop2\" \"grass\"\r\n}\r\n";
        let legacy_xf = "\"WorldVertexTransition\"\r\n{\r\n\t\"$basetexture\" \"nature/dirt\"\r\n\t\"$surfaceprop\" \"dirt\"\r\n\t\"$basetexture2\" \"nature/grass\"\r\n\t\"$surfaceprop2\" \"grass\"\r\n\t\"$basetexturetransform\" \"center .5 .5 scale 2 2 rotate 0 translate 0 0\"\r\n\t\"$basetexturetransform2\" \"center .5 .5 scale 0.5 0.5 rotate 0 translate 0 0\"\r\n}\r\n";

        // any shine mask on unbumped layers produces zero $envmap* keys and matches the colour-only text byte-for-byte
        for mask in [EnvMask::None, EnvMask::BaseAlpha, EnvMask::NormalAlpha, EnvMask::Separate] {
            let mut a = BlendLayer::plain("nature/dirt", "dirt");
            a.shine = Some(Shine { tint: [0.35; 3], mask });
            let mut b = BlendLayer::plain("nature/grass", "grass");
            b.shine = Some(Shine { tint: [0.25; 3], mask });
            let out = blend_vmt_of(&a, &b, Some("rh_m/flat_normal"), Some("rh_m/blend_pbr"));
            assert!(!out.uses_flat && out.pbr.is_none() && out.flat_tex.is_none());
            assert_eq!(out.text, legacy, "mask={mask:?}");

            // with texture transforms, still byte-identical to the colour-only writer with transforms
            a.transform = Some("center .5 .5 scale 2 2 rotate 0 translate 0 0".into());
            b.transform = Some("center .5 .5 scale 0.5 0.5 rotate 0 translate 0 0".into());
            let out_xf = blend_vmt_of(&a, &b, Some("rh_m/flat_normal"), Some("rh_m/blend_pbr"));
            assert!(!out_xf.uses_flat && out_xf.pbr.is_none() && out_xf.flat_tex.is_none());
            assert_eq!(out_xf.text, legacy_xf, "mask={mask:?}");
        }

        // self-shadowed bumps, stray bump_transform and shine without a usable tangent-space normal also fall back to exact colour-only text
        let mut ssb = BlendLayer::plain("nature/dirt", "dirt");
        ssb.bump = Some("nature/dirt_ssbump".into());
        ssb.bump_transform = Some("center .5 .5 scale 2 2 rotate 0 translate 0 0".into());
        ssb.ssbump = true;
        ssb.shine = Some(Shine { tint: [0.4; 3], mask: EnvMask::NormalAlpha });
        let out_ssb = blend_vmt_of(&ssb, &BlendLayer::plain("nature/grass", "grass"), Some("rh_m/flat_normal"), Some("rh_m/blend_pbr"));
        assert!(!out_ssb.uses_flat && out_ssb.pbr.is_none() && out_ssb.flat_tex.is_none());
        assert_eq!(out_ssb.text, legacy);

        // single tangent-space bump with no flat_normal available -> unbumped, byte-identical to colour-only text
        let mut one = BlendLayer::plain("nature/dirt", "dirt");
        one.bump = Some("nature/dirt_n".into());
        one.shine = Some(Shine { tint: [0.4; 3], mask: EnvMask::NormalAlpha });
        let out_no_flat = blend_vmt_of(&one, &BlendLayer::plain("nature/grass", "grass"), None, Some("rh_m/blend_pbr"));
        assert!(!out_no_flat.uses_flat && out_no_flat.pbr.is_none() && out_no_flat.flat_tex.is_none());
        assert_eq!(out_no_flat.text, legacy);
    }

    #[test]
    fn blend_normals_and_flat_fallback() {
        let mut a = BlendLayer::plain("nature/dirt", "dirt");
        a.bump = Some("nature/dirt_n".into());
        let mut b = BlendLayer::plain("nature/rock", "rock");
        b.bump = Some("nature/rock_n".into());

        // both have ordinary normals: no flat map
        let both = blend_vmt_of(&a, &b, Some("rh_m/flat_normal"), Some("rh_m/b_pbr"));
        assert!(!both.uses_flat && both.pbr.is_none());
        assert!(both.text.contains("\"$bumpmap\" \"nature/dirt_n\"\r\n") && both.text.contains("\"$bumpmap2\" \"nature/rock_n\"\r\n") && !both.text.contains("$ssbump"), "{}", both.text);

        // only first has a normal: flat map for second
        let first_only = blend_vmt_of(&a, &BlendLayer::plain("nature/grass", "grass"), Some("rh_m/flat_normal"), Some("rh_m/b_pbr"));
        assert!(first_only.uses_flat && first_only.pbr.is_none());
        assert!(first_only.text.contains("\"$bumpmap\" \"nature/dirt_n\"\r\n") && first_only.text.contains("\"$bumpmap2\" \"rh_m/flat_normal\"\r\n"), "{}", first_only.text);

        // only second has a normal: flat map for first
        let second_only = blend_vmt_of(&BlendLayer::plain("nature/grass", "grass"), &b, Some("rh_m/flat_normal"), Some("rh_m/b_pbr"));
        assert!(second_only.uses_flat && second_only.pbr.is_none());
        assert!(second_only.text.contains("\"$bumpmap\" \"rh_m/flat_normal\"\r\n") && second_only.text.contains("\"$bumpmap2\" \"nature/rock_n\"\r\n"), "{}", second_only.text);
    }

    #[test]
    fn blend_ssbump_rules() {
        let mut a = BlendLayer::plain("nature/a", "rock");
        a.bump = Some("nature/a_ss".into());
        a.ssbump = true;
        let mut b = BlendLayer::plain("nature/b", "dirt");
        b.bump = Some("nature/b_ss".into());
        b.ssbump = true;

        // $ssbump is never emitted on blends: two ssbump layers drop bumps cleanly
        let both = blend_vmt_of(&a, &b, Some("rh_m/flat_normal"), Some("rh_m/b_pbr"));
        assert!(!both.uses_flat && both.pbr.is_none());
        assert!(!both.text.contains("$bumpmap") && !both.text.contains("$ssbump"), "{}", both.text);

        // ssbump + ordinary tangent-space normal -> keeps the ordinary normal with flat_normal, never emits $ssbump
        let mut ord = BlendLayer::plain("nature/b", "dirt");
        ord.bump = Some("nature/b_n".into());
        let mix_ab = blend_vmt_of(&a, &ord, Some("rh_m/flat_normal"), Some("rh_m/b_pbr"));
        assert!(mix_ab.uses_flat && !mix_ab.text.contains("$ssbump"), "{}", mix_ab.text);
        assert!(mix_ab.text.contains("\"$bumpmap\" \"rh_m/flat_normal\"\r\n") && mix_ab.text.contains("\"$bumpmap2\" \"nature/b_n\"\r\n"), "{}", mix_ab.text);

        let mix_ba = blend_vmt_of(&ord, &a, Some("rh_m/flat_normal"), Some("rh_m/b_pbr"));
        assert!(mix_ba.uses_flat && !mix_ba.text.contains("$ssbump"), "{}", mix_ba.text);
        assert!(mix_ba.text.contains("\"$bumpmap\" \"nature/b_n\"\r\n") && mix_ba.text.contains("\"$bumpmap2\" \"rh_m/flat_normal\"\r\n"), "{}", mix_ba.text);

        // ssbump + plain -> colour only
        let plain = BlendLayer::plain("nature/b", "dirt");
        for (l1, l2) in [(&a, &plain), (&plain, &a)] {
            let out = blend_vmt_of(l1, l2, Some("rh_m/flat_normal"), Some("rh_m/b_pbr"));
            assert!(!out.uses_flat && !out.text.contains("$bumpmap") && !out.text.contains("$ssbump"), "{}", out.text);
        }
    }

    #[test]
    fn blend_shine_table() {
        let sh = |t: f32, mask: EnvMask| Some(Shine { tint: [t; 3], mask });
        // none
        assert_eq!(blend_shine(None, None, true), None);
        // unbumped blends never emit $envmap
        assert_eq!(blend_shine(sh(0.5, EnvMask::None), sh(0.25, EnvMask::None), false), None);
        assert_eq!(blend_shine(sh(0.4, EnvMask::BaseAlpha), sh(0.3, EnvMask::BaseAlpha), false), None);
        assert_eq!(blend_shine(sh(0.25, EnvMask::NormalAlpha), sh(0.4, EnvMask::NormalAlpha), false), None);
        // bumped: both NormalAlpha -> weaker tint
        assert_eq!(
            blend_shine(sh(0.2, EnvMask::NormalAlpha), sh(0.6, EnvMask::NormalAlpha), true),
            Some(BlendShine { tint: [0.2; 3], mask: EnvMask::NormalAlpha })
        );
        // bumped: one NormalAlpha + one matte (even with flat normal) -> none
        assert_eq!(blend_shine(sh(0.25, EnvMask::NormalAlpha), None, true), None);
        assert_eq!(blend_shine(None, sh(0.25, EnvMask::NormalAlpha), true), None);
        // bumped: BaseAlpha, unmasked None, Separate, or differing masks -> none
        assert_eq!(blend_shine(sh(0.4, EnvMask::BaseAlpha), sh(0.3, EnvMask::BaseAlpha), true), None);
        assert_eq!(blend_shine(sh(0.4, EnvMask::BaseAlpha), None, true), None);
        assert_eq!(blend_shine(sh(0.5, EnvMask::None), sh(0.25, EnvMask::None), true), None);
        assert_eq!(blend_shine(sh(0.25, EnvMask::NormalAlpha), sh(0.25, EnvMask::BaseAlpha), true), None);
        assert_eq!(blend_shine(sh(0.25, EnvMask::Separate), None, true), None);
        assert_eq!(blend_shine(sh(0.25, EnvMask::Separate), sh(0.25, EnvMask::Separate), true), None);

        // VMT keys emitted only when BOTH bumped layers use normal-alpha envmap mask
        let mut a = BlendLayer::plain("nature/tile", "tile");
        a.bump = Some("nature/tile_n".into());
        a.shine = sh(0.25, EnvMask::NormalAlpha);
        let mut b_shiny = BlendLayer::plain("nature/stone", "rock");
        b_shiny.bump = Some("nature/stone_n".into());
        b_shiny.shine = sh(0.5, EnvMask::NormalAlpha);
        let both = blend_vmt_of(&a, &b_shiny, Some("rh_m/flat_normal"), Some("rh_m/b_pbr"));
        assert!(!both.uses_flat);
        assert!(both.text.contains("\"$envmap\" \"env_cubemap\"\r\n"), "{}", both.text);
        assert!(both.text.contains("\"$envmaptint\" \"[0.25 0.25 0.25]\"\r\n"), "{}", both.text);
        assert!(both.text.contains("\"$normalmapalphaenvmapmask\" \"1\"\r\n"), "{}", both.text);
        assert!(!both.text.contains("$basetexturenoenvmap") && !both.text.contains("$basetexture2noenvmap") && !both.text.contains("$basealphaenvmapmask"), "{}", both.text);

        // one shiny normal-alpha layer + plain matte layer (flat normal) -> bumped blend with NO $envmap keys
        let one_flat = blend_vmt_of(&a, &BlendLayer::plain("nature/grass", "grass"), Some("rh_m/flat_normal"), Some("rh_m/b_pbr"));
        assert!(one_flat.uses_flat && one_flat.text.contains("$bumpmap"));
        assert!(!one_flat.text.contains("$envmap") && !one_flat.text.contains("$normalmapalphaenvmapmask") && !one_flat.text.contains("$basetexture2noenvmap"), "{}", one_flat.text);

        // shiny normal-alpha layer + matte layer with its own bump -> bumped blend without $envmap
        let mut matte_b = BlendLayer::plain("nature/rock", "rock");
        matte_b.bump = Some("nature/rock_n".into());
        let no_env = blend_vmt_of(&a, &matte_b, Some("rh_m/flat_normal"), Some("rh_m/b_pbr"));
        assert!(!no_env.uses_flat && no_env.text.contains("$bumpmap") && !no_env.text.contains("$envmap"), "{}", no_env.text);
    }

    #[test]
    fn pbr_blend_writes_trailing_dx12_block_and_companion_pbr_brush_file() {
        let mut a = BlendLayer::plain("mine/stone", "rock");
        a.bump = Some("mine/stone_normal".into());
        a.pbr_bump = Some("mine/stone_normalh".into());
        a.mrao = Some("mine/stone_mrao".into());

        let mut b = BlendLayer::plain("mine/mud", "mud");
        b.bump = Some("mine/mud_normal".into());
        b.pbr_bump = Some("mine/mud_normal".into());
        b.mrao = Some("mine/mud_mrao".into());

        let block_tail = "\t\">=DX120\"\r\n\t{\r\n\t\t\"$fallbackmaterial\" \"rh_m/blend_a_b_pbr\"\r\n\t}\r\n}\r\n";

        // both bases PBR
        let both = blend_vmt_of(&a, &b, Some("rh_m/flat_normal"), Some("rh_m/blend_a_b_pbr"));
        assert!(!both.uses_flat);
        assert!(both.text.ends_with(block_tail), "{}", both.text);
        assert!(!both.text.contains("$mraotexture"), "{}", both.text);
        let p = both.pbr.as_deref().unwrap();
        assert!(p.starts_with("\"PBR_Brush\"\r\n{\r\n"), "{p}");
        assert!(p.contains("\t\"$basetexture\" \"mine/stone\"\r\n"), "{p}");
        assert!(p.contains("\t\"$surfaceprop\" \"rock\"\r\n"), "{p}");
        assert!(p.contains("\t\"$basetexture2\" \"mine/mud\"\r\n"), "{p}");
        assert!(p.contains("\t\"$surfaceprop2\" \"mud\"\r\n"), "{p}");
        assert!(p.contains("\t\"$bumpmap\" \"mine/stone_normalh\"\r\n"), "{p}");
        assert!(p.contains("\t\"$bumpmap2\" \"mine/mud_normal\"\r\n"), "{p}");
        assert!(p.contains("\t\"$mraotexture\" \"mine/stone_mrao\"\r\n"), "{p}");
        assert!(p.contains("\t\"$mraotexture2\" \"mine/mud_mrao\"\r\n"), "{p}");
        assert!(p.contains("\t\"$envmap\" \"env_cubemap\"\r\n"), "{p}");
        assert!(!p.contains("$parallax"), "{p}");

        // first-only PBR, second plain (no normal -> flat map, default MRAO)
        let plain_b = BlendLayer::plain("nature/grass", "grass");
        let first_plain = blend_vmt_of(&a, &plain_b, Some("rh_m/flat_normal"), Some("rh_m/blend_a_b_pbr"));
        assert!(first_plain.uses_flat);
        assert!(first_plain.text.ends_with(block_tail), "{}", first_plain.text);
        assert!(!first_plain.text.contains("$mraotexture"), "{}", first_plain.text);
        let p = first_plain.pbr.as_deref().unwrap();
        assert!(p.contains("\t\"$bumpmap\" \"mine/stone_normalh\"\r\n"), "{p}");
        assert!(p.contains("\t\"$bumpmap2\" \"rh_m/flat_normal\"\r\n"), "{p}");
        assert!(p.contains("\t\"$mraotexture\" \"mine/stone_mrao\"\r\n"), "{p}");
        assert!(p.contains("\t\"$mraotexture2\" \"dev/default_mrao\"\r\n"), "{p}");

        // first-only PBR, second has stock normal -> keeps stock normal, no flat map, default MRAO
        let mut stock_b = BlendLayer::plain("nature/dirt", "dirt");
        stock_b.bump = Some("nature/dirt_n".into());
        let first_stock = blend_vmt_of(&a, &stock_b, Some("rh_m/flat_normal"), Some("rh_m/blend_a_b_pbr"));
        assert!(!first_stock.uses_flat);
        let p = first_stock.pbr.as_deref().unwrap();
        assert!(p.contains("\t\"$bumpmap\" \"mine/stone_normalh\"\r\n"), "{p}");
        assert!(p.contains("\t\"$bumpmap2\" \"nature/dirt_n\"\r\n"), "{p}");
        assert!(p.contains("\t\"$mraotexture\" \"mine/stone_mrao\"\r\n"), "{p}");
        assert!(p.contains("\t\"$mraotexture2\" \"dev/default_mrao\"\r\n"), "{p}");

        // second-only PBR, first plain (flat normal, default MRAO)
        let plain_a = BlendLayer::plain("nature/grass", "grass");
        let second_plain = blend_vmt_of(&plain_a, &b, Some("rh_m/flat_normal"), Some("rh_m/blend_a_b_pbr"));
        assert!(second_plain.uses_flat);
        assert!(second_plain.text.ends_with(block_tail), "{}", second_plain.text);
        let p = second_plain.pbr.as_deref().unwrap();
        assert!(p.contains("\t\"$bumpmap\" \"rh_m/flat_normal\"\r\n"), "{p}");
        assert!(p.contains("\t\"$bumpmap2\" \"mine/mud_normal\"\r\n"), "{p}");
        assert!(p.contains("\t\"$mraotexture\" \"dev/default_mrao\"\r\n"), "{p}");
        assert!(p.contains("\t\"$mraotexture2\" \"mine/mud_mrao\"\r\n"), "{p}");

        // second-only PBR, first has stock normal -> uses stock normal for first
        let mut stock_a = BlendLayer::plain("nature/dirt", "dirt");
        stock_a.bump = Some("nature/dirt_n".into());
        let second_stock = blend_vmt_of(&stock_a, &b, Some("rh_m/flat_normal"), Some("rh_m/blend_a_b_pbr"));
        assert!(!second_stock.uses_flat);
        let p = second_stock.pbr.as_deref().unwrap();
        assert!(p.contains("\t\"$bumpmap\" \"nature/dirt_n\"\r\n"), "{p}");
        assert!(p.contains("\t\"$bumpmap2\" \"mine/mud_normal\"\r\n"), "{p}");
        assert!(p.contains("\t\"$mraotexture\" \"dev/default_mrao\"\r\n"), "{p}");
        assert!(p.contains("\t\"$mraotexture2\" \"mine/mud_mrao\"\r\n"), "{p}");

        // neither PBR -> no block, no _pbr file
        let no_pbr = blend_vmt_of(&stock_a, &plain_b, Some("rh_m/flat_normal"), Some("rh_m/blend_a_b_pbr"));
        assert!(no_pbr.pbr.is_none());
        assert!(!no_pbr.text.contains("DX120") && !no_pbr.text.contains("$fallbackmaterial"), "{}", no_pbr.text);

        // when only _pbr needs flat_normal (stock blend has no bumps), uses_flat is still true
        let mut mrao_only = BlendLayer::plain("mine/m", "rock");
        mrao_only.mrao = Some("mine/m_mrao".into());
        let pbr_flat = blend_vmt_of(&mrao_only, &plain_b, Some("rh_m/flat_normal"), Some("rh_m/blend_a_b_pbr"));
        assert!(pbr_flat.uses_flat);
        assert!(!pbr_flat.text.contains("$bumpmap"), "{}", pbr_flat.text);
        let p = pbr_flat.pbr.as_deref().unwrap();
        assert!(p.contains("\t\"$bumpmap\" \"rh_m/flat_normal\"\r\n") && p.contains("\t\"$bumpmap2\" \"rh_m/flat_normal\"\r\n"), "{p}");
    }

    #[test]
    fn flat_normal_vtf_is_4x4_bgra8888_zero_alpha_normal_pointing_straight_out() {
        let bytes = flat_normal_vtf();
        let flags = u32::from_le_bytes(bytes[20..24].try_into().unwrap());
        let fmt = u32::from_le_bytes(bytes[52..56].try_into().unwrap());
        // FLAG_NORMAL (0x80) | FLAG_EIGHTBITALPHA (0x2000), BGRA8888 (12)
        assert_eq!((flags & 0x2080, fmt), (0x2080, 12));
        let (w, h, px) = crate::texture::load_rgba(&bytes).unwrap();
        assert_eq!((w, h), (4, 4));
        assert!(px.chunks_exact(4).all(|p| p == [128, 128, 255, 0]), "{:?}", &px[..16]);
    }

    #[test]
    fn read_layer_resolves_patches_fallbacks_and_filters_missing_vtfs() {
        let dir = std::env::temp_dir().join(format!("rh_paint_read_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let write = |rel: &str, data: &[u8]| {
            let p = dir.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, data).unwrap();
        };
        let vtf = flat_normal_vtf();
        write("materials/t/a.vtf", &vtf);
        write("materials/t/a_n.vtf", &vtf);
        write("materials/t/a_normalh.vtf", &vtf);
        write("materials/t/a_mrao.vtf", &vtf);
        write("materials/t/b_n.vtf", &vtf);
        write(
            "materials/t/base_pbr.vmt",
            b"\"PBR_Brush\"\n{\n\t\"$basetexture\" \"t/a\"\n\t\"$bumpmap\" \"t/a_normalh\"\n\t\"$mraotexture\" \"t/a_mrao\"\n\t\"$envmap\" \"env_cubemap\"\n}\n",
        );
        write(
            "materials/t/base.vmt",
            b"\"LightmappedGeneric\"\n{\n\t\"$basetexture\" \"t/a\"\n\t\"$surfaceprop\" \"rock\"\n\t\"$normalmap\" \"t/a_n\"\n\t\"$envmap\" \"env_cubemap\"\n\t\"$envmaptint\" \"[.4 .4 .4]\"\n\t\"$normalmapalphaenvmapmask\" \"1\"\n\t\">=DX120\"\n\t{\n\t\t\"$fallbackmaterial\" \"t/base_pbr\"\n\t}\n}\n",
        );
        write("materials/t/patched.vmt", b"\"patch\"\n{\n\t\"include\" \"materials/t/base.vmt\"\n\t\"insert\"\n\t{\n\t\t\"$surfaceprop\" \"concrete\"\n\t}\n}\n");
        write(
            "materials/t/eq120.vmt",
            b"\"LightmappedGeneric\"\n{\n\t\"$basetexture\" \"t/a\"\n\t\"==dx120\"\n\t{\n\t\t\"$fallbackmaterial\" \"t/base_pbr\"\n\t}\n}\n",
        );
        write(
            "materials/t/ge110.vmt",
            b"\"LightmappedGeneric\"\n{\n\t\"$basetexture\" \"t/a\"\n\t\">=dx110\"\n\t{\n\t\t\"$fallbackmaterial\" \"t/base_pbr\"\n\t}\n}\n",
        );
        write(
            "materials/t/wrong_shader_pbr.vmt",
            b"\"LightmappedGeneric\"\n{\n\t\"$basetexture\" \"t/a\"\n\t\"$bumpmap\" \"t/a_normalh\"\n\t\"$mraotexture\" \"t/a_mrao\"\n}\n",
        );
        write(
            "materials/t/wrong_shader.vmt",
            b"\"LightmappedGeneric\"\n{\n\t\"$basetexture\" \"t/a\"\n\t\">=DX120\"\n\t{\n\t\t\"$fallbackmaterial\" \"t/wrong_shader_pbr\"\n\t}\n}\n",
        );
        write(
            "materials/t/missing_pbr_vtfs_pbr.vmt",
            b"\"PBR_Brush\"\n{\n\t\"$basetexture\" \"t/a\"\n\t\"$bumpmap\" \"t/no_normalh\"\n\t\"$mraotexture\" \"t/no_mrao\"\n}\n",
        );
        write(
            "materials/t/missing_bump.vmt",
            b"\"LightmappedGeneric\"\n{\n\t\"$basetexture\" \"t/a\"\n\t\"$bumpmap\" \"t/does_not_exist\"\n\t\"$mraotexture\" \"t/a_mrao\"\n\t\">=DX120\"\n\t{\n\t\t\"$fallbackmaterial\" \"t/missing_pbr_vtfs_pbr\"\n\t}\n}\n",
        );
        write(
            "materials/t/unlit.vmt",
            b"\"UnlitGeneric\"\n{\n\t\"$basetexture\" \"t/a\"\n\t\"$bumpmap\" \"t/a_n\"\n\t\"$envmap\" \"env_cubemap\"\n}\n",
        );
        write(
            "materials/t/blend_base.vmt",
            b"\"WorldVertexTransition\"\n{\n\t\"$basetexture\" \"t/a\"\n\t\"$surfaceprop\" \"dirt\"\n\t\"$bumpmap\" \"t/a_n\"\n\t\"$basetexture2\" \"t/b\"\n\t\"$bumpmap2\" \"t/b_n\"\n\t\"$basetexturenoenvmap\" \"1\"\n\t\"$envmap\" \"env_cubemap\"\n}\n",
        );

        let vfs = crate::vfs::Vfs::build(&[crate::vfs::Source::Folder(dir.clone())]);

        // patch keeps >=DX120 block and reads PBR_Brush normal + MRAO through it
        let p = read_layer(&vfs, "t/patched").unwrap();
        assert_eq!(p.tex, "t/a");
        assert_eq!(p.surface, "concrete");
        assert_eq!(p.bump.as_deref(), Some("t/a_n"));
        assert!(!p.ssbump);
        assert_eq!(p.shine, Some(Shine { tint: [0.4; 3], mask: EnvMask::NormalAlpha }));
        assert_eq!(p.pbr_bump.as_deref(), Some("t/a_normalh"));
        assert_eq!(p.mrao.as_deref(), Some("t/a_mrao"));

        // ==DX120 and >=DX110 (case-insensitive) are accepted too
        for m in ["t/eq120", "t/ge110"] {
            let l = read_layer(&vfs, m).unwrap();
            assert_eq!(l.pbr_bump.as_deref(), Some("t/a_normalh"), "{m}");
            assert_eq!(l.mrao.as_deref(), Some("t/a_mrao"), "{m}");
        }

        // fallback with a shader other than PBR_Brush is ignored
        let ws = read_layer(&vfs, "t/wrong_shader").unwrap();
        assert_eq!(ws.pbr_bump, None);
        assert_eq!(ws.mrao, None);

        // missing .vtf files are filtered out, and stray root $mraotexture on LightmappedGeneric is ignored
        let mb = read_layer(&vfs, "t/missing_bump").unwrap();
        assert_eq!(mb.bump, None);
        assert_eq!(mb.pbr_bump, None);
        assert_eq!(mb.mrao, None);

        let ul = read_layer(&vfs, "t/unlit").unwrap();
        assert_eq!(ul.bump, None);
        assert_eq!(ul.shine, None);
        assert_eq!(ul.pbr_bump, None);
        assert_eq!(ul.mrao, None);

        // a blend used as a base contributes its layer-one keys (and respects $basetexturenoenvmap)
        let bb = read_layer(&vfs, "t/blend_base").unwrap();
        assert_eq!(bb.bump.as_deref(), Some("t/a_n"));
        assert_eq!(bb.shine, None);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn upgrade_stale_blend_never_rewrites_or_deletes_existing_files_and_skips_hand_made() {
        let dir = std::env::temp_dir().join(format!("rh_paint_upgrade_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let game = dir.join("game");
        let proj = dir.join("proj");
        let root = proj.join("content");
        let write = |p: std::path::PathBuf, data: &[u8]| {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, data).unwrap();
        };
        let vtf = flat_normal_vtf();
        write(game.join("materials/nature/grass.vtf"), &vtf);
        write(game.join("materials/nature/grass.vmt"), b"\"LightmappedGeneric\"\n{\n\t\"$basetexture\" \"nature/grass\"\n\t\"$surfaceprop\" \"grass\"\n}\n");
        write(game.join("materials/mine/brick.vtf"), &vtf);
        write(game.join("materials/mine/brick_normal.vtf"), &vtf);
        write(game.join("materials/mine/brick_normalh.vtf"), &vtf);
        write(game.join("materials/mine/brick_mrao.vtf"), &vtf);
        write(
            game.join("materials/mine/brick_pbr.vmt"),
            b"\"PBR_Brush\"\n{\n\t\"$basetexture\" \"mine/brick\"\n\t\"$surfaceprop\" \"brick\"\n\t\"$bumpmap\" \"mine/brick_normalh\"\n\t\"$mraotexture\" \"mine/brick_mrao\"\n\t\"$envmap\" \"env_cubemap\"\n}\n",
        );
        let brick_with_pbr = b"\"LightmappedGeneric\"\n{\n\t\"$basetexture\" \"mine/brick\"\n\t\"$surfaceprop\" \"brick\"\n\t\"$bumpmap\" \"mine/brick_normal\"\n\t\">=DX120\"\n\t{\n\t\t\"$fallbackmaterial\" \"mine/brick_pbr\"\n\t}\n}\n";
        let brick_without_pbr = b"\"LightmappedGeneric\"\n{\n\t\"$basetexture\" \"mine/brick\"\n\t\"$surfaceprop\" \"brick\"\n\t\"$bumpmap\" \"mine/brick_normal\"\n}\n";
        write(game.join("materials/mine/brick.vmt"), brick_with_pbr);
        write(proj.join("demo.rhproj"), b"{\"name\":\"demo\"}\n");

        let old_mat = "rh_demo/blend_grass_brick_001122";
        let old_path = root.join(format!("materials/{old_mat}.vmt"));
        let old_pbr_path = root.join(format!("materials/{old_mat}_pbr.vmt"));
        let old_col = blend_vmt("nature/grass", "grass", "mine/brick", "brick");
        let unlinked_pbr = pbr_blend_vmt("nature/grass", "grass", "mine/brick", "brick", None, None, Some("rh_demo/flat_normal"), Some("mine/brick_normal"), DEFAULT_MRAO, "mine/other_mrao", None);
        write(old_path.clone(), old_col.as_bytes());
        write(old_pbr_path.clone(), unlinked_pbr.as_bytes());

        let map_path = proj.join("test.vmf");
        let vmf = "world\n{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n}\n".to_string();
        write(map_path.clone(), vmf.as_bytes());
        let vfs = crate::vfs::Vfs::build(&[crate::vfs::Source::Folder(game.clone())]);
        vfs.set_project(Some(root.clone()));
        let mut world = test_world(map_path.clone(), vmf.clone(), vfs);
        world.init_resource::<Palette>();

        // stale colour-only blend -> writes a NEW file pair, leaving old stock file AND unlinked _pbr untouched
        let new_mat = upgrade_stale_blend(&mut world, old_mat).unwrap().expect("expected new blend");
        assert_ne!(new_mat.to_ascii_lowercase(), old_mat);
        assert_eq!(std::fs::read_to_string(&old_path).unwrap(), old_col);
        assert_eq!(std::fs::read_to_string(&old_pbr_path).unwrap(), unlinked_pbr);
        let new_norm = new_mat.to_ascii_lowercase();
        let new_stock = std::fs::read_to_string(root.join(format!("materials/{new_norm}.vmt"))).unwrap();
        let new_pbr_path = root.join(format!("materials/{new_norm}_pbr.vmt"));
        assert!(new_stock.contains("\"$bumpmap\" \"rh_demo/flat_normal\"\r\n"), "{new_stock}");
        assert!(new_stock.contains("\"$bumpmap2\" \"mine/brick_normal\"\r\n"), "{new_stock}");
        assert!(new_stock.contains(&format!("\"$fallbackmaterial\" \"{new_norm}_pbr\"")), "{new_stock}");
        assert!(new_pbr_path.is_file());
        let new_pbr_bytes = std::fs::read_to_string(&new_pbr_path).unwrap();

        // already up-to-date blend -> returns None and touches nothing
        assert_eq!(upgrade_stale_blend(&mut world, &new_norm).unwrap(), None);
        // _pbr companion itself is always ignored
        assert_eq!(upgrade_stale_blend(&mut world, &format!("{new_norm}_pbr")).unwrap(), None);

        // when base loses PBR, upgrading writes a new stock-only blend and NEVER rewrites or deletes old files
        write(game.join("materials/mine/brick.vmt"), brick_without_pbr);
        let vfs_no_pbr = crate::vfs::Vfs::build(&[crate::vfs::Source::Folder(game.clone())]);
        vfs_no_pbr.set_project(Some(root.clone()));
        let mut world2 = test_world(map_path, vmf, vfs_no_pbr);
        world2.init_resource::<Palette>();
        let stock_only_mat = upgrade_stale_blend(&mut world2, &new_norm).unwrap().expect("expected stock-only blend");
        assert_ne!(stock_only_mat.to_ascii_lowercase(), new_norm);
        assert_eq!(std::fs::read_to_string(root.join(format!("materials/{new_norm}.vmt"))).unwrap(), new_stock);
        assert_eq!(std::fs::read_to_string(&new_pbr_path).unwrap(), new_pbr_bytes, "old companion must not be deleted");
        let stock_only_text = std::fs::read_to_string(root.join(format!("materials/{}.vmt", stock_only_mat.to_ascii_lowercase()))).unwrap();
        assert!(!stock_only_text.contains("DX120") && stock_only_text.contains("\"$bumpmap2\" \"mine/brick_normal\"\r\n"), "{stock_only_text}");

        // hand-made blends and blends outside rh_<map> are skipped and left byte-for-byte
        let hand_cases = [
            ("rh_demo/hand_detail", "\"WorldVertexTransition\"\r\n{\r\n\t\"$basetexture\" \"nature/grass\"\r\n\t\"$surfaceprop\" \"grass\"\r\n\t\"$basetexture2\" \"mine/brick\"\r\n\t\"$surfaceprop2\" \"brick\"\r\n\t\"$detail\" \"detail/custom\"\r\n}\r\n"),
            ("rh_demo/hand_ssbump", "\"WorldVertexTransition\"\r\n{\r\n\t\"$basetexture\" \"nature/grass\"\r\n\t\"$surfaceprop\" \"grass\"\r\n\t\"$basetexture2\" \"mine/brick\"\r\n\t\"$surfaceprop2\" \"brick\"\r\n\t\"$bumpmap\" \"mine/brick_normal\"\r\n\t\"$bumpmap2\" \"mine/brick_normal\"\r\n\t\"$ssbump\" \"1\"\r\n}\r\n"),
            ("rh_demo/hand_basealpha", "\"WorldVertexTransition\"\r\n{\r\n\t\"$basetexture\" \"nature/grass\"\r\n\t\"$surfaceprop\" \"grass\"\r\n\t\"$basetexture2\" \"mine/brick\"\r\n\t\"$surfaceprop2\" \"brick\"\r\n\t\"$bumpmap\" \"mine/brick_normal\"\r\n\t\"$bumpmap2\" \"mine/brick_normal\"\r\n\t\"$envmap\" \"env_cubemap\"\r\n\t\"$envmaptint\" \"[0.5 0.5 0.5]\"\r\n\t\"$basealphaenvmapmask\" \"1\"\r\n}\r\n"),
            ("rh_demo/hand_reordered", "\"WorldVertexTransition\"\r\n{\r\n\t\"$basetexture\" \"nature/grass\"\r\n\t\"$surfaceprop\" \"grass\"\r\n\t\"$basetexture2\" \"mine/brick\"\r\n\t\"$surfaceprop2\" \"brick\"\r\n\t\"$bumpmap2\" \"mine/brick_normal\"\r\n\t\"$bumpmap\" \"mine/brick_normal\"\r\n}\r\n"),
            ("other/blend_grass_brick", &old_col),
        ];
        for (mat, text) in hand_cases {
            let p = root.join(format!("materials/{mat}.vmt"));
            write(p.clone(), text.as_bytes());
            assert_eq!(upgrade_stale_blend(&mut world2, mat).unwrap(), None, "{mat}");
            assert_eq!(std::fs::read_to_string(&p).unwrap(), text, "{mat}");
        }

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn one_short_dab_on_stale_blend_swaps_and_paints_and_undo_restores_both() {
        let dir = std::env::temp_dir().join(format!("rh_paint_dab_stale_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let game = dir.join("game");
        let proj = dir.join("proj");
        let root = proj.join("content");
        let write = |p: std::path::PathBuf, data: &[u8]| {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, data).unwrap();
        };
        let vtf = flat_normal_vtf();
        write(game.join("materials/nature/grass.vtf"), &vtf);
        write(game.join("materials/nature/grass.vmt"), b"\"LightmappedGeneric\"\n{\n\t\"$basetexture\" \"nature/grass\"\n\t\"$surfaceprop\" \"grass\"\n}\n");
        write(game.join("materials/mine/brick.vtf"), &vtf);
        write(game.join("materials/mine/brick_n.vtf"), &vtf);
        write(game.join("materials/mine/brick.vmt"), b"\"LightmappedGeneric\"\n{\n\t\"$basetexture\" \"mine/brick\"\n\t\"$surfaceprop\" \"brick\"\n\t\"$bumpmap\" \"mine/brick_n\"\n}\n");
        write(proj.join("demo.rhproj"), b"{\"name\":\"demo\"}\n");

        let stale_mat = "rh_demo/blend_grass_brick_112233";
        let stale_path = root.join(format!("materials/{stale_mat}.vmt"));
        let stale_text = blend_vmt("nature/grass", "grass", "mine/brick", "brick");
        write(stale_path.clone(), stale_text.as_bytes());

        // two ground squares on the stale blend: solid 10 under the brush, solid 20 far away
        let box1 = crate::water::box_text(10, &[11, 12, 13, 14, 15, 16], [0.0, 0.0, -64.0], [512.0, 512.0, 0.0], stale_mat, "\n");
        let disp1 = crate::disp_make::with_disp_rows(&box1, 0, 2, None).unwrap();
        let box2 = crate::water::box_text(20, &[21, 22, 23, 24, 25, 26], [2048.0, 0.0, -64.0], [2560.0, 512.0, 0.0], stale_mat, "\n");
        let disp2 = crate::disp_make::with_disp_rows(&box2, 0, 2, None).unwrap();
        let vmf = format!("world\n{{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n{disp1}{disp2}}}\n");
        let map_path = proj.join("test.vmf");
        write(map_path.clone(), vmf.as_bytes());

        let vfs = crate::vfs::Vfs::build(&[crate::vfs::Source::Folder(game)]);
        vfs.set_project(Some(root.clone()));
        let mut world = test_world(map_path, vmf, vfs);
        let terrain = crate::terrain::Terrain::build(&world.resource::<crate::editor::Editor>().doc);
        let p10 = terrain.patches.iter().position(|p| p.solid == 10).unwrap();
        world.insert_resource(terrain);
        world.init_resource::<Palette>();
        let mut ui = crate::ui::UiState::test_new();
        ui.terrain.brush = crate::sculpt::Brush::Paint;
        ui.terrain.swatch = Some("mine/brick".into());
        ui.terrain.radius = 256.0;
        ui.terrain.strength = 35.0;
        world.insert_resource(ui);
        let mut stroke = crate::sculpt::Stroke::default();
        stroke.id = Some(42);
        world.insert_resource(stroke);

        // one short dab on solid 10: must swap solid 10 to a new bumped blend AND land its painted alpha
        crate::sculpt::dab(&mut world, p10, [256.0, 256.0, 0.0], 0.05);

        assert_eq!(std::fs::read_to_string(&stale_path).unwrap(), stale_text, "stale file must stay untouched");
        assert_eq!(world.resource::<crate::editor::History>().undo.len(), 1);
        let after = crate::terrain::Terrain::build(&world.resource::<crate::editor::Editor>().doc);
        let s10 = after.patches.iter().find(|p| p.solid == 10).unwrap();
        let s20 = after.patches.iter().find(|p| p.solid == 20).unwrap();
        assert!(!s10.material.eq_ignore_ascii_case(stale_mat), "touched side must move to new blend: {}", s10.material);
        let max_alpha = s10.alpha.iter().copied().fold(0.0f64, f64::max);
        assert!(max_alpha > 5.0, "triggering dab must paint alpha, got max {max_alpha}");
        let new_text = std::fs::read_to_string(root.join(format!("materials/{}.vmt", s10.material.to_ascii_lowercase()))).unwrap();
        assert!(new_text.contains("\"$bumpmap\" \"rh_demo/flat_normal\"\r\n") && new_text.contains("\"$bumpmap2\" \"mine/brick_n\"\r\n"), "{new_text}");
        // untouched far side keeps the old blend and zero alpha
        assert!(s20.material.eq_ignore_ascii_case(stale_mat), "untouched side changed: {}", s20.material);
        assert!(s20.alpha.iter().all(|&a| a == 0.0));

        // single undo restores BOTH old material and old alpha on solid 10
        assert!(crate::editor::undo(&mut world, false).is_some());
        let undone = crate::terrain::Terrain::build(&world.resource::<crate::editor::Editor>().doc);
        let u10 = undone.patches.iter().find(|p| p.solid == 10).unwrap();
        assert!(u10.material.eq_ignore_ascii_case(stale_mat), "undo must restore old material: {}", u10.material);
        assert!(u10.alpha.iter().all(|&a| a == 0.0), "undo must restore old alpha: {:?}", u10.alpha);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn build_prep_leaves_clean_map_with_stale_blend_unchanged_and_restores_missing_assets() {
        let dir = std::env::temp_dir().join(format!("rh_paint_build_prep_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let game = dir.join("game");
        let proj = dir.join("proj");
        let root = proj.join("content");
        let write = |p: std::path::PathBuf, data: &[u8]| {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, data).unwrap();
        };
        let vtf = flat_normal_vtf();
        write(game.join("materials/nature/grass.vtf"), &vtf);
        write(game.join("materials/nature/grass.vmt"), b"\"LightmappedGeneric\"\n{\n\t\"$basetexture\" \"nature/grass\"\n\t\"$surfaceprop\" \"grass\"\n}\n");
        write(game.join("materials/mine/brick.vtf"), &vtf);
        write(game.join("materials/mine/brick_n.vtf"), &vtf);
        write(game.join("materials/mine/brick_nh.vtf"), &vtf);
        write(game.join("materials/mine/brick_mrao.vtf"), &vtf);
        write(game.join("materials/mine/brick_pbr.vmt"), b"\"PBR_Brush\"\n{\n\t\"$basetexture\" \"mine/brick\"\n\t\"$bumpmap\" \"mine/brick_nh\"\n\t\"$mraotexture\" \"mine/brick_mrao\"\n\t\"$envmap\" \"env_cubemap\"\n}\n");
        write(game.join("materials/mine/brick.vmt"), b"\"LightmappedGeneric\"\n{\n\t\"$basetexture\" \"mine/brick\"\n\t\"$surfaceprop\" \"brick\"\n\t\"$bumpmap\" \"mine/brick_n\"\n\t\">=DX120\"\n\t{\n\t\t\"$fallbackmaterial\" \"mine/brick_pbr\"\n\t}\n}\n");
        write(proj.join("demo.rhproj"), b"{\"name\":\"demo\"}\n");

        // 1) clean map with a stale colour-only ground blend: build prep touches NOTHING
        let ground_blend_old = root.join("materials/rh_demo/blend_ground_444444.vmt");
        let old_col = blend_vmt("nature/grass", "grass", "mine/brick", "brick");
        write(ground_blend_old.clone(), old_col.as_bytes());

        let disp_box = crate::water::box_text(20, &[21, 22, 23, 24, 25, 26], [0.0, 0.0, -64.0], [512.0, 512.0, 0.0], "rh_demo/blend_ground_444444", "\n");
        let disp_solid = crate::disp_make::with_disp_rows(&disp_box, 0, 2, None).unwrap();
        let vmf = format!("world\n{{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n{disp_solid}}}\n");
        let map_path = proj.join("test.vmf");
        write(map_path.clone(), vmf.as_bytes());
        let vfs = crate::vfs::Vfs::build(&[crate::vfs::Source::Folder(game.clone())]);
        vfs.set_project(Some(root.clone()));
        let mut world = test_world(map_path.clone(), vmf, vfs);
        world.resource_mut::<crate::editor::History>().redo.push(crate::editor::Group::default());

        ensure_map_blend_files(&mut world);

        {
            let ed = world.resource::<crate::editor::Editor>();
            assert_eq!(ed.revision, 0);
            assert!(!ed.doc.is_dirty());
            let mats = doc_ground_materials(&ed.doc);
            assert_eq!(mats.into_iter().collect::<Vec<_>>(), vec!["rh_demo/blend_ground_444444".to_string()]);
        }
        {
            let h = world.resource::<crate::editor::History>();
            assert!(h.undo.is_empty());
            assert_eq!(h.redo.len(), 1);
        }
        assert_eq!(std::fs::read_to_string(&ground_blend_old).unwrap(), old_col);

        // 2) clean map with a PBR blend whose flat_normal.vtf and _pbr.vmt were removed: build prep restores them without dirtying map
        let vfs2 = crate::vfs::Vfs::build(&[crate::vfs::Source::Folder(game)]);
        vfs2.set_project(Some(root.clone()));
        let la = read_layer(&vfs2, "nature/grass").unwrap();
        let lb = read_layer(&vfs2, "mine/brick").unwrap();
        let pbr_mat = "rh_demo/blend_pbr_555555";
        let out = blend_vmt_of(&la, &lb, Some("rh_demo/flat_normal"), Some(&format!("{pbr_mat}_pbr")));
        let pbr_stock_path = root.join(format!("materials/{pbr_mat}.vmt"));
        write(pbr_stock_path.clone(), out.text.as_bytes());
        let disp_box2 = crate::water::box_text(30, &[31, 32, 33, 34, 35, 36], [0.0, 0.0, -64.0], [512.0, 512.0, 0.0], pbr_mat, "\n");
        let disp_solid2 = crate::disp_make::with_disp_rows(&disp_box2, 0, 2, None).unwrap();
        let vmf2 = format!("world\n{{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n{disp_solid2}}}\n");
        let mut world2 = test_world(map_path, vmf2, vfs2);
        world2.resource_mut::<crate::editor::History>().redo.push(crate::editor::Group::default());

        ensure_map_blend_files(&mut world2);

        assert_eq!(world2.resource::<crate::editor::Editor>().revision, 0);
        assert!(!world2.resource::<crate::editor::Editor>().doc.is_dirty());
        assert_eq!(world2.resource::<crate::editor::History>().redo.len(), 1);
        assert_eq!(std::fs::read_to_string(&pbr_stock_path).unwrap(), out.text);
        assert_eq!(std::fs::read(root.join("materials/rh_demo/flat_normal.vtf")).unwrap(), flat_normal_vtf());
        assert_eq!(std::fs::read_to_string(root.join(format!("materials/{pbr_mat}_pbr.vmt"))).unwrap(), out.pbr.unwrap());

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn blends_does_not_list_pbr_companion_files() {
        let dir = std::env::temp_dir().join(format!("rh_paint_blends_pbr_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let root = dir.join("content");
        let write = |rel: &str, data: &[u8]| {
            let p = root.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, data).unwrap();
        };
        let stock = blend_vmt("nature/grass", "grass", "mine/brick", "brick");
        write("materials/rh_demo/blend_grass_brick_112233.vmt", stock.as_bytes());
        write(
            "materials/rh_demo/blend_grass_brick_112233_pbr.vmt",
            b"\"PBR_Brush\"\n{\n\t\"$basetexture\" \"nature/grass\"\n\t\"$basetexture2\" \"mine/brick\"\n\t\"$mraotexture\" \"dev/default_mrao\"\n\t\"$mraotexture2\" \"mine/brick_mrao\"\n}\n",
        );
        // even a _pbr file whose shader were WorldVertexTransition must never be listed as a blend
        write("materials/rh_demo/blend_fake_pbr.vmt", stock.as_bytes());

        let vfs = crate::vfs::Vfs::build(&[]);
        vfs.set_project(Some(root));
        let ps = blends(&vfs, &["RH_DEMO/BLEND_GRASS_BRICK_112233".into()]);
        assert_eq!(ps.len(), 1, "{ps:?}");
        assert_eq!(ps[0].mat, "RH_DEMO/BLEND_GRASS_BRICK_112233");
        assert!(ps.iter().all(|p| !p.mat.to_ascii_lowercase().ends_with("_pbr")), "{ps:?}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    fn test_world(map_path: std::path::PathBuf, vmf_text: String, vfs: crate::vfs::Vfs) -> World {
        let mut world = World::new();
        let bvh = std::sync::Arc::new(crate::pick::Bvh::new(Vec::new()));
        let doc = crate::doc::Doc::from_text(map_path, vmf_text).unwrap();
        world.insert_resource(crate::editor::Editor {
            doc,
            world_bvh: bvh.clone(),
            water_bvh: bvh,
            revision: 0,
            saved_revision: 0,
            touched: Default::default(),
            found: Default::default(),
        });
        world.init_resource::<crate::editor::Selection>();
        world.init_resource::<crate::editor::History>();
        world.insert_resource(crate::AppPaths(crate::scene::default_paths()));
        let mut images = Assets::<Image>::default();
        let mut meshes = Assets::<Mesh>::default();
        let mut mats = Assets::<crate::render::WfMaterial>::default();
        let lib = crate::assets::Lib::new(std::sync::Arc::new(vfs), &mut images, &mut meshes, &mut mats);
        world.insert_resource(lib);
        world
    }

    #[test]
    fn flat_normal_search_is_bounded_returns_fs_error_and_skips_room_collisions() {
        let dir = std::env::temp_dir().join(format!("rh_paint_flat_bound_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let root = dir.join("content");
        let mat_dir = root.join("materials/rh_demo");
        std::fs::create_dir_all(&mat_dir).unwrap();

        // 1) all 64 candidates occupied by foreign bytes -> bounded Err instead of spinning
        for k in 1..=FLAT_NORMAL_LIMIT {
            let leaf = if k == 1 { "flat_normal".to_string() } else { format!("flat_normal_{k}") };
            std::fs::write(mat_dir.join(format!("{leaf}.vtf")), b"FOREIGN").unwrap();
        }
        assert!(choose_flat_normal(&root, "rh_demo").is_err());

        // 2) non-NotFound filesystem error (a directory at flat_normal.vtf) returns Err immediately
        let dir_root = dir.join("dir_err");
        std::fs::create_dir_all(dir_root.join("materials/rh_demo/flat_normal.vtf")).unwrap();
        assert!(choose_flat_normal(&dir_root, "rh_demo").is_err());

        // 3) active room already serving different bytes at flat_normal.vtf -> skipped even when absent on local disk
        let room_root = dir.join("room");
        let mut world = World::new();
        crate::collab::content::insert_test_entry(&mut world, "materials/rh_demo/flat_normal.vtf", "0000000000000000000000000000000000000000000000000000000000000000");
        assert_eq!(choose_flat_normal_in(&world, &room_root, "rh_demo").unwrap(), "rh_demo/flat_normal_2");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn foreign_companion_advances_the_whole_pair_before_falling_back_to_stock_only() {
        let dir = std::env::temp_dir().join(format!("rh_paint_pair_advance_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let root = dir.join("content");
        let mat_dir = root.join("materials/rh_demo");
        std::fs::create_dir_all(&mat_dir).unwrap();

        let la = BlendLayer::plain("nature/grass", "grass");
        let mut lb = BlendLayer::plain("mine/brick", "brick");
        lb.bump = Some("mine/brick_n".into());
        lb.pbr_bump = Some("mine/brick_nh".into());
        lb.mrao = Some("mine/brick_mrao".into());

        let base_leaf = "blend_grass_brick_aabbcc";
        let foreign = b"\"UnlitGeneric\"\n{\n\t\"$basetexture\" \"x\"\n}\n";
        let foreign_pbr = mat_dir.join(format!("{base_leaf}_pbr.vmt"));
        std::fs::write(&foreign_pbr, foreign).unwrap();

        let world = World::new();
        // only the companion is taken -> advances the whole pair to _2 with its companion intact
        let (leaf, out) = pick_free_blend_leaf(&world, &root, "rh_demo", base_leaf, "", &la, &lb, "rh_demo/flat_normal").unwrap();
        assert_eq!(leaf, format!("{base_leaf}_2"));
        assert!(out.pbr.is_some());
        assert!(out.text.contains(&format!("\"$fallbackmaterial\" \"rh_demo/{base_leaf}_2_pbr\"")), "{}", out.text);
        assert_eq!(std::fs::read(&foreign_pbr).unwrap(), foreign);

        // when every pair candidate's companion is taken by foreign files, falls back to stock-only on the free stock leaf
        for k in 2..=BLEND_LEAF_LIMIT {
            std::fs::write(mat_dir.join(format!("{base_leaf}_{k}_pbr.vmt")), foreign).unwrap();
        }
        let (fallback_leaf, fallback_out) = pick_free_blend_leaf(&world, &root, "rh_demo", base_leaf, "", &la, &lb, "rh_demo/flat_normal").unwrap();
        assert_eq!(fallback_leaf, base_leaf);
        assert!(fallback_out.pbr.is_none());
        assert!(!fallback_out.text.contains("DX120"), "{}", fallback_out.text);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pbr_blend_with_custom_mrao_and_underscore_normal_packs_and_transfers() {
        let dir = std::env::temp_dir().join(format!("rh_paint_pack_mrao_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let root = dir.join("content");
        let write = |rel: &str, data: &[u8]| {
            let p = root.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, data).unwrap();
        };
        let vtf = flat_normal_vtf();
        write("materials/mine/a.vtf", &vtf);
        write("materials/mine/b.vtf", &vtf);
        write("materials/_terrain/cliff_n.vtf", &vtf);
        write("materials/mine/a_mrao.vtf", &vtf);
        write("materials/mine/b_mrao.vtf", &vtf);
        write("materials/rh_demo/flat_normal.vtf", &vtf);

        let mut la = BlendLayer::plain("mine/a", "rock");
        la.bump = Some("_terrain/cliff_n".into());
        la.pbr_bump = Some("_terrain/cliff_n".into());
        la.mrao = Some("mine/a_mrao".into());
        let mut lb = BlendLayer::plain("mine/b", "dirt");
        lb.mrao = Some("mine/b_mrao".into());
        let out = blend_vmt_of(&la, &lb, Some("rh_demo/flat_normal"), Some("rh_demo/blend_a_b_pbr"));
        write("materials/rh_demo/blend_a_b.vmt", out.text.as_bytes());
        write("materials/rh_demo/blend_a_b_pbr.vmt", out.pbr.as_deref().unwrap().as_bytes());

        let vfs = crate::vfs::Vfs::build(&[]);
        vfs.set_project(Some(root.clone()));

        let mut refs = crate::content::Refs::default();
        refs.materials.insert("rh_demo/blend_a_b".into(), vec![1]);
        let u = crate::content::usage(&vfs, &refs, &[]);
        let packed: BTreeSet<String> = u.pack.into_iter().map(|(r, _)| r).collect();
        let (items, missing) = crate::content::sendpack::closure(&vfs, &[], &["rh_demo/blend_a_b".into()], &[], None);
        let offered: BTreeSet<String> = items.into_iter().map(|i| i.rel).collect();
        assert!(missing.is_empty(), "{missing:?}");

        for rel in [
            "materials/rh_demo/blend_a_b.vmt",
            "materials/rh_demo/blend_a_b_pbr.vmt",
            "materials/mine/a.vtf",
            "materials/mine/b.vtf",
            "materials/_terrain/cliff_n.vtf",
            "materials/mine/a_mrao.vtf",
            "materials/mine/b_mrao.vtf",
            "materials/rh_demo/flat_normal.vtf",
        ] {
            assert!(packed.contains(rel), "BSP pack list missing {rel}: {packed:?}");
            assert!(offered.contains(rel), "online offer closure missing {rel}: {offered:?}");
        }
        // companion _pbr.vmt is recognised as an own part file by content::import
        assert!(crate::content::import::is_pbr_part("rh_demo/blend_a_b_pbr", |m| {
            std::fs::read_to_string(root.join(format!("materials/{m}.vmt"))).ok()
        }));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn blend_leaf_for_hashes_every_layer_input_and_source_material() {
        let mut a = BlendLayer::plain("mine/a", "rock");
        let mut b = BlendLayer::plain("mine/b", "dirt");
        let base = blend_leaf_for(&a, &b, "mine/mat_a1", "mine/mat_b", Some("rh_m/flat_normal"), true);
        // changing source material name changes leaf even with identical layer text
        assert_ne!(base, blend_leaf_for(&a, &b, "mine/mat_a2", "mine/mat_b", Some("rh_m/flat_normal"), true));
        // adding a normal changes leaf
        a.bump = Some("mine/a_n".into());
        let bumped = blend_leaf_for(&a, &b, "mine/mat_a1", "mine/mat_b", Some("rh_m/flat_normal"), true);
        assert_ne!(base, bumped);
        // adding a bump transform changes leaf
        a.bump_transform = Some("center .5 .5 scale 2 2 rotate 0 translate 0 0".into());
        let bxf = blend_leaf_for(&a, &b, "mine/mat_a1", "mine/mat_b", Some("rh_m/flat_normal"), true);
        assert_ne!(bumped, bxf);
        // adding shine on both bumped layers changes leaf
        b.bump = Some("mine/b_n".into());
        let both_bumped = blend_leaf_for(&a, &b, "mine/mat_a1", "mine/mat_b", Some("rh_m/flat_normal"), true);
        a.shine = Some(Shine { tint: [0.3; 3], mask: EnvMask::NormalAlpha });
        b.shine = Some(Shine { tint: [0.5; 3], mask: EnvMask::NormalAlpha });
        let shiny = blend_leaf_for(&a, &b, "mine/mat_a1", "mine/mat_b", Some("rh_m/flat_normal"), true);
        assert_ne!(both_bumped, shiny);
        // adding MRAO (companion on vs off) changes leaf
        a.mrao = Some("mine/a_mrao".into());
        let pbr_on = blend_leaf_for(&a, &b, "mine/mat_a1", "mine/mat_b", Some("rh_m/flat_normal"), true);
        let pbr_off = blend_leaf_for(&a, &b, "mine/mat_a1", "mine/mat_b", Some("rh_m/flat_normal"), false);
        assert_ne!(shiny, pbr_on);
        assert_ne!(pbr_on, pbr_off);
    }

    #[test]
    fn reserved_flat_normal_and_pbr_paths_never_overwrite_foreign_files() {
        let dir = std::env::temp_dir().join(format!("rh_paint_reserved_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let root = dir.join("content");
        let foreign_vtf = root.join("materials/rh_demo/flat_normal.vtf");
        std::fs::create_dir_all(foreign_vtf.parent().unwrap()).unwrap();
        std::fs::write(&foreign_vtf, b"FOREIGN_VTF_BYTES").unwrap();

        let flat = choose_flat_normal(&root, "rh_demo").unwrap();
        assert_eq!(flat, "rh_demo/flat_normal_2");
        assert!(ensure_flat_normal(&root, &flat).unwrap());
        assert_eq!(std::fs::read(&foreign_vtf).unwrap(), b"FOREIGN_VTF_BYTES");
        assert_eq!(std::fs::read(root.join("materials/rh_demo/flat_normal_2.vtf")).unwrap(), flat_normal_vtf());
        // choosing again reuses flat_normal_2 once it holds our exact bytes
        assert_eq!(choose_flat_normal(&root, "rh_demo").unwrap(), "rh_demo/flat_normal_2");

        let foreign_pbr = root.join("materials/rh_demo/blend_x_pbr.vmt");
        std::fs::write(&foreign_pbr, b"\"UnlitGeneric\"\n{\n\t\"$basetexture\" \"x\"\n}\n").unwrap();
        assert!(!can_use_pbr_path(&root, "rh_demo/blend_x_pbr"));
        let mut la = BlendLayer::plain("mine/a", "rock");
        la.mrao = Some("mine/a_mrao".into());
        let out = blend_vmt_of(&la, &BlendLayer::plain("mine/b", "dirt"), Some(&flat), None);
        assert!(out.pbr.is_none() && !out.text.contains("DX120"), "{}", out.text);
        assert_eq!(std::fs::read_to_string(&foreign_pbr).unwrap(), "\"UnlitGeneric\"\n{\n\t\"$basetexture\" \"x\"\n}\n");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn two_materials_sharing_one_albedo_stay_separate_in_extras_and_blends() {
        let dir = std::env::temp_dir().join(format!("rh_paint_same_albedo_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let game = dir.join("game");
        let proj = dir.join("proj");
        let root = proj.join("content");
        let write = |p: std::path::PathBuf, data: &[u8]| {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, data).unwrap();
        };
        let vtf = flat_normal_vtf();
        write(game.join("materials/nature/grass.vtf"), &vtf);
        write(game.join("materials/nature/grass.vmt"), b"\"LightmappedGeneric\"\n{\n\t\"$basetexture\" \"nature/grass\"\n\t\"$surfaceprop\" \"grass\"\n}\n");
        write(game.join("materials/mine/rock.vtf"), &vtf);
        write(game.join("materials/mine/dry_rock_n.vtf"), &vtf);
        write(game.join("materials/mine/wet_rock_n.vtf"), &vtf);
        write(game.join("materials/mine/wet_rock_mrao.vtf"), &vtf);
        write(game.join("materials/mine/dry_rock.vmt"), b"\"LightmappedGeneric\"\n{\n\t\"$basetexture\" \"mine/rock\"\n\t\"$surfaceprop\" \"rock\"\n}\n");
        write(game.join("materials/mine/wet_rock_pbr.vmt"), b"\"PBR_Brush\"\n{\n\t\"$basetexture\" \"mine/rock\"\n\t\"$bumpmap\" \"mine/wet_rock_n\"\n\t\"$mraotexture\" \"mine/wet_rock_mrao\"\n\t\"$envmap\" \"env_cubemap\"\n}\n");
        write(game.join("materials/mine/wet_rock.vmt"), b"\"LightmappedGeneric\"\n{\n\t\"$basetexture\" \"mine/rock\"\n\t\"$surfaceprop\" \"rock\"\n\t\"$bumpmap\" \"mine/wet_rock_n\"\n\t\">=DX120\"\n\t{\n\t\t\"$fallbackmaterial\" \"mine/wet_rock_pbr\"\n\t}\n}\n");
        write(proj.join("demo.rhproj"), b"{\"name\":\"demo\"}\n");

        let vfs = crate::vfs::Vfs::build(&[crate::vfs::Source::Folder(game.clone())]);
        vfs.set_project(Some(root.clone()));

        // both materials sharing mine/rock stay in extras
        let extras = extras_of(&vfs, "mine/wet_rock;mine/dry_rock");
        assert_eq!(extras, vec![("mine/rock".into(), "mine/wet_rock".into()), ("mine/rock".into(), "mine/dry_rock".into())]);

        let la = read_layer(&vfs, "nature/grass").unwrap();
        let lb_dry = read_layer(&vfs, "mine/dry_rock").unwrap();
        let lb_wet = read_layer(&vfs, "mine/wet_rock").unwrap();
        let leaf_dry = blend_leaf_for(&la, &lb_dry, "nature/grass", "mine/dry_rock", Some("rh_demo/flat_normal"), true);
        let leaf_wet = blend_leaf_for(&la, &lb_wet, "nature/grass", "mine/wet_rock", Some("rh_demo/flat_normal"), true);
        assert_ne!(leaf_dry, leaf_wet);

        let mat_dry = format!("rh_demo/{leaf_dry}");
        let mat_wet = format!("rh_demo/{leaf_wet}");
        let out_dry = blend_vmt_of(&la, &lb_dry, Some("rh_demo/flat_normal"), Some(&format!("{mat_dry}_pbr")));
        let out_wet = blend_vmt_of(&la, &lb_wet, Some("rh_demo/flat_normal"), Some(&format!("{mat_wet}_pbr")));
        write(root.join(format!("materials/{mat_dry}.vmt")), out_dry.text.as_bytes());
        write(root.join(format!("materials/{mat_wet}.vmt")), out_wet.text.as_bytes());
        write(root.join(format!("materials/{mat_wet}_pbr.vmt")), out_wet.pbr.as_deref().unwrap().as_bytes());
        vfs.rescan_project();

        let pair_dry = Pair { mat: mat_dry.to_ascii_uppercase(), a: "nature/grass".into(), b: "mine/rock".into() };
        let pair_wet = Pair { mat: mat_wet.to_ascii_uppercase(), a: "nature/grass".into(), b: "mine/rock".into() };
        let pairs = vec![pair_dry.clone(), pair_wet.clone()];
        assert!(slot_matches_material(&vfs, &pair_dry, true, "mine/dry_rock", &pairs, &extras, Some("rh_demo")));
        assert!(!slot_matches_material(&vfs, &pair_dry, true, "mine/wet_rock", &pairs, &extras, Some("rh_demo")));
        assert!(slot_matches_material(&vfs, &pair_wet, true, "mine/wet_rock", &pairs, &extras, Some("rh_demo")));
        assert!(!slot_matches_material(&vfs, &pair_wet, true, "mine/dry_rock", &pairs, &extras, Some("rh_demo")));

        // dry_rock gains its own normal: upgrading blend_dry writes a new blend with dry_rock_n (no PBR), leaving old dry untouched
        write(game.join("materials/mine/dry_rock.vmt"), b"\"LightmappedGeneric\"\n{\n\t\"$basetexture\" \"mine/rock\"\n\t\"$surfaceprop\" \"rock\"\n\t\"$bumpmap\" \"mine/dry_rock_n\"\n}\n");
        let vfs2 = crate::vfs::Vfs::build(&[crate::vfs::Source::Folder(game)]);
        vfs2.set_project(Some(root.clone()));
        let vmf = format!("world\n{{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n\t\"{KEY}\" \"mine/wet_rock;mine/dry_rock\"\n}}\n");
        let map_path = proj.join("test.vmf");
        write(map_path.clone(), vmf.as_bytes());
        let mut world = test_world(map_path, vmf, vfs2);
        world.init_resource::<Palette>();
        let new_dry = upgrade_stale_blend(&mut world, &mat_dry).unwrap().expect("expected upgraded dry blend");
        assert_ne!(new_dry.to_ascii_lowercase(), mat_dry);
        assert_eq!(std::fs::read_to_string(root.join(format!("materials/{mat_dry}.vmt"))).unwrap(), out_dry.text);
        let upgraded = std::fs::read_to_string(root.join(format!("materials/{}.vmt", new_dry.to_ascii_lowercase()))).unwrap();
        assert!(upgraded.contains("\"$bumpmap2\" \"mine/dry_rock_n\"\r\n"), "{upgraded}");
        assert!(!upgraded.contains("wet_rock") && !upgraded.contains("DX120"), "{upgraded}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn save_as_switches_project_root_before_resolving_layers() {
        let dir = std::env::temp_dir().join(format!("rh_paint_save_as_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let game = dir.join("game");
        let proj_a = dir.join("proj_a/content");
        let proj_b = dir.join("proj_b/content");
        let write = |p: std::path::PathBuf, data: &[u8]| {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, data).unwrap();
        };
        let vtf = flat_normal_vtf();
        write(game.join("materials/nature/sand.vtf"), &vtf);
        write(game.join("materials/nature/sand.vmt"), b"\"LightmappedGeneric\"\n{\n\t\"$basetexture\" \"nature/sand\"\n\t\"$surfaceprop\" \"sand\"\n}\n");
        write(proj_a.join("materials/proj_a/sand_n.vtf"), &vtf);
        write(proj_a.join("materials/nature/sand.vmt"), b"\"LightmappedGeneric\"\n{\n\t\"$basetexture\" \"nature/sand\"\n\t\"$surfaceprop\" \"sand\"\n\t\"$bumpmap\" \"proj_a/sand_n\"\n}\n");
        std::fs::create_dir_all(&proj_b).unwrap();

        let vfs = crate::vfs::Vfs::build(&[crate::vfs::Source::Folder(game)]);
        vfs.set_project(Some(proj_a.clone()));
        assert_eq!(read_layer(&vfs, "nature/sand").unwrap().bump.as_deref(), Some("proj_a/sand_n"));

        let mut world = test_world(dir.join("proj_b/m.vmf"), "world\n{\n\t\"id\" \"1\"\n}\n".into(), vfs);
        assert!(sync_project_root(&mut world, &proj_b));
        let vfs_after = world.resource::<crate::assets::Lib>().vfs.clone();
        assert_eq!(read_layer(&vfs_after, "nature/sand").unwrap().bump, None);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pbr_companion_requires_real_mrao_not_pbr_bump_alone() {
        let mut only_bump = BlendLayer::plain("mine/a", "rock");
        only_bump.pbr_bump = Some("mine/a_nh".into());
        assert!(!only_bump.has_pbr());
        let out = blend_vmt_of(&only_bump, &BlendLayer::plain("mine/b", "dirt"), Some("rh_m/flat_normal"), Some("rh_m/b_pbr"));
        assert!(out.pbr.is_none() && !out.text.contains("DX120"), "{}", out.text);

        let mut default_mrao = only_bump.clone();
        default_mrao.mrao = Some(DEFAULT_MRAO.into());
        assert!(!default_mrao.has_pbr());

        let dir = std::env::temp_dir().join(format!("rh_paint_pbr_mrao_only_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let write = |rel: &str, data: &[u8]| {
            let p = dir.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, data).unwrap();
        };
        let vtf = flat_normal_vtf();
        write("materials/t/a.vtf", &vtf);
        write("materials/t/a_nh.vtf", &vtf);
        write("materials/t/a_pbr.vmt", b"\"PBR_Brush\"\n{\n\t\"$basetexture\" \"t/a\"\n\t\"$bumpmap\" \"t/a_nh\"\n}\n");
        write("materials/t/a.vmt", b"\"LightmappedGeneric\"\n{\n\t\"$basetexture\" \"t/a\"\n\t\">=DX120\"\n\t{\n\t\t\"$fallbackmaterial\" \"t/a_pbr\"\n\t}\n}\n");
        let vfs = crate::vfs::Vfs::build(&[crate::vfs::Source::Folder(dir.clone())]);
        let l = read_layer(&vfs, "t/a").unwrap();
        assert_eq!(l.pbr_bump, None);
        assert_eq!(l.mrao, None);
        assert!(!l.has_pbr());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bump_transforms_pass_through_to_stock_blend_not_pbr_companion() {
        let dir = std::env::temp_dir().join(format!("rh_paint_bxf_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let write = |rel: &str, data: &[u8]| {
            let p = dir.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, data).unwrap();
        };
        let vtf = flat_normal_vtf();
        write("materials/t/a.vtf", &vtf);
        write("materials/t/a_n.vtf", &vtf);
        write("materials/t/a_mrao.vtf", &vtf);
        write("materials/t/a_pbr.vmt", b"\"PBR_Brush\"\n{\n\t\"$basetexture\" \"t/a\"\n\t\"$bumpmap\" \"t/a_n\"\n\t\"$mraotexture\" \"t/a_mrao\"\n\t\"$envmap\" \"env_cubemap\"\n}\n");
        write("materials/t/a.vmt", b"\"LightmappedGeneric\"\n{\n\t\"$basetexture\" \"t/a\"\n\t\"$surfaceprop\" \"rock\"\n\t\"$bumpmap\" \"t/a_n\"\n\t\"$bumptransform\" \"center .5 .5 scale 2 2 rotate 0 translate 0 0\"\n\t\">=DX120\"\n\t{\n\t\t\"$fallbackmaterial\" \"t/a_pbr\"\n\t}\n}\n");

        let vfs = crate::vfs::Vfs::build(&[crate::vfs::Source::Folder(dir.clone())]);
        let la = read_layer(&vfs, "t/a").unwrap();
        assert_eq!(la.bump_transform.as_deref(), Some("center .5 .5 scale 2 2 rotate 0 translate 0 0"));
        let out = blend_vmt_of(&la, &BlendLayer::plain("t/b", "dirt"), Some("rh_m/flat_normal"), Some("rh_m/b_pbr"));
        assert!(out.text.contains("\"$bumptransform\" \"center .5 .5 scale 2 2 rotate 0 translate 0 0\"\r\n"), "{}", out.text);
        assert!(!out.text.contains("$bumptransform2"), "{}", out.text);
        let pbr = out.pbr.as_deref().unwrap();
        assert!(!pbr.contains("$bumptransform"), "{pbr}");
        // regenerated stock text is recognised as editor-written by parse_own_blend
        assert!(parse_own_blend(&out.text, "rh_m/b_pbr").is_some());

        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Textures imported as «Стены и пол» (with and without light-and-relief maps), game textures and a model's
    /// material all go onto the ground through «Другая…»: each gives a layer, and any two make a blend.
    #[test]
    fn wall_textures_with_and_without_pbr_make_ground_blends() {
        let dir = std::env::temp_dir().join(format!("rh_paint_wallpbr_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let write = |rel: &str, data: &str| {
            let p = dir.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, data).unwrap();
        };
        let vtf = flat_normal_vtf();
        for t in ["mine/a", "mine/a_normal", "mine/a_mrao", "mine/b", "mine/b_normalh", "mine/b_mrao", "mine/plain", "nature/grass", "models/crate"] {
            let p = dir.join(format!("materials/{t}.vtf"));
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, &vtf).unwrap();
        }
        let own_pbr = |m: &str, bump: &str| {
            write(
                &format!("materials/{m}.vmt"),
                &format!("\"LightmappedGeneric\"\r\n{{\r\n\t\"$basetexture\" \"{m}\"\r\n\t\"$surfaceprop\" \"concrete\"\r\n\t\">=DX120\"\r\n\t{{\r\n\t\t\"$fallbackmaterial\" \"{m}_pbr\"\r\n\t}}\r\n}}\r\n"),
            );
            write(
                &format!("materials/{m}_pbr.vmt"),
                &format!("\"PBR_Brush\"\r\n{{\r\n\t\"$basetexture\" \"{m}\"\r\n\t\"$bumpmap\" \"{m}{bump}\"\r\n\t\"$mraotexture\" \"{m}_mrao\"\r\n\t\"$envmap\" \"env_cubemap\"\r\n\t\"$surfaceprop\" \"concrete\"\r\n}}\r\n"),
            );
        };
        own_pbr("mine/a", "_normal");
        own_pbr("mine/b", "_normalh");
        write("materials/mine/plain.vmt", "\"LightmappedGeneric\"\r\n{\r\n\t\"$basetexture\" \"mine/plain\"\r\n\t\"$surfaceprop\" \"dirt\"\r\n}\r\n");
        write("materials/nature/grass.vmt", "\"LightmappedGeneric\"\n{\n\t\"$basetexture\" \"nature/grass\"\n\t\"$surfaceprop\" \"grass\"\n}\n");
        write("materials/models/crate.vmt", "\"VertexLitGeneric\"\n{\n\t\"$basetexture\" \"models/crate\"\n}\n");
        let vfs = crate::vfs::Vfs::build(&[crate::vfs::Source::Folder(dir.clone())]);

        for m in ["mine/a", "mine/b", "mine/plain", "nature/grass", "models/crate"] {
            assert_eq!(texture_of(&vfs, m).as_deref(), Some(m), "{m} can go into the ground palette");
        }
        let a = read_layer(&vfs, "mine/a").unwrap();
        let b = read_layer(&vfs, "mine/b").unwrap();
        let plain = read_layer(&vfs, "mine/plain").unwrap();
        let grass = read_layer(&vfs, "nature/grass").unwrap();
        let crate_ = read_layer(&vfs, "models/crate").unwrap();
        assert!(a.has_pbr() && b.has_pbr() && !plain.has_pbr() && !grass.has_pbr() && !crate_.has_pbr());

        // light-and-relief with light-and-relief: both layers keep their maps in the companion
        let out = blend_vmt_of(&a, &b, Some("own/flat"), Some("own/blend_pbr"));
        let pbr = out.pbr.expect("PBR companion");
        assert!(pbr.contains("\"$mraotexture\" \"mine/a_mrao\"") && pbr.contains("\"$mraotexture2\" \"mine/b_mrao\""), "{pbr}");
        assert!(pbr.contains("\"$bumpmap\" \"mine/a_normal\"") && pbr.contains("\"$bumpmap2\" \"mine/b_normalh\""), "{pbr}");
        assert!(out.text.contains("$fallbackmaterial"));

        // with a game texture: the game one gets the default MRAO
        let out = blend_vmt_of(&grass, &a, Some("own/flat"), Some("own/blend_pbr"));
        let pbr = out.pbr.expect("PBR companion");
        assert!(pbr.contains(&format!("\"$mraotexture\" \"{DEFAULT_MRAO}\"")) && pbr.contains("\"$mraotexture2\" \"mine/a_mrao\""), "{pbr}");

        // plain own on game ground, and a model's material: an ordinary blend without a companion
        for (x, y) in [(&grass, &plain), (&grass, &crate_)] {
            let out = blend_vmt_of(x, y, Some("own/flat"), Some("own/blend_pbr"));
            assert!(out.pbr.is_none());
            assert!(out.text.starts_with("\"WorldVertexTransition\"") && out.text.contains(&format!("\"$basetexture2\" \"{}\"", y.tex)), "{}", out.text);
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn joint_mask_is_written_into_the_blend_and_read_back_as_own() {
        let mut a = BlendLayer::plain("mine/bricks", "rock");
        a.transform = Some("center .5 .5 scale 2 2 rotate 0 translate 0 0".into());
        a.modulate = Some("rh_m/seams_bricks_4_a1b2c3".into());
        let b = BlendLayer::plain("mine/moss", "dirt");
        let out = blend_vmt_of(&a, &b, None, None);
        assert!(out.text.contains("\t\"$blendmodulatetexture\" \"rh_m/seams_bricks_4_a1b2c3\"\r\n\t\"$blendmasktransform\" \"center .5 .5 scale 2 2 rotate 0 translate 0 0\"\r\n"), "{}", out.text);
        let parsed = parse_own_blend(&out.text, "rh_m/x_pbr").expect("own blend");
        assert_eq!(parsed.modulate.as_deref(), Some("rh_m/seams_bricks_4_a1b2c3"));
        // a mask tiled unlike the first texture is someone's own work
        let odd = out.text.replace("\"$blendmasktransform\" \"center .5 .5 scale 2 2", "\"$blendmasktransform\" \"center .5 .5 scale 3 3");
        assert!(parse_own_blend(&odd, "rh_m/x_pbr").is_none());
        // without a mask the text is as before
        a.modulate = None;
        assert!(!blend_vmt_of(&a, &b, None, None).text.contains("blendm"));
        // the name tells a masked blend apart from the smooth one
        let mut c = BlendLayer::plain("mine/bricks", "rock");
        let smooth = blend_leaf_for(&c, &b, "mine/bricks", "mine/moss", None, false);
        c.modulate = Some("rh_m/seams_bricks_4_a1b2c3".into());
        assert_ne!(smooth, blend_leaf_for(&c, &b, "mine/bricks", "mine/moss", None, false));
    }

    #[test]
    fn joint_mask_comes_from_the_height_in_the_pbr_normal_map() {
        let dir = std::env::temp_dir().join(format!("rh_paint_seams_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let src = dir.join("src");
        let root = dir.join("content");
        // 8×8 normal map whose alpha is a joint along the top two rows, stone elsewhere
        let mut img = image::RgbaImage::from_pixel(8, 8, image::Rgba([128, 128, 255, 230]));
        for x in 0..8 {
            for y in 0..2 {
                img.put_pixel(x, y, image::Rgba([128, 128, 255, 10]));
            }
        }
        let p = src.join("materials/mine/a_normalh.vtf");
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, crate::content::vtf::encode_same(&[img], true, 0)).unwrap();
        let vfs = crate::vfs::Vfs::build(&[crate::vfs::Source::Folder(src.clone())]);
        let mut layer = BlendLayer::plain("mine/a", "rock");
        layer.pbr_bump = Some("mine/a_normalh".into());
        layer.mrao = Some("mine/a_mrao".into());
        layer.parallax = Some(crate::material::Dx12Parallax { depth: 0.03, center: 0.5 });
        let world = World::new();
        let tex = ensure_seams_tex(&world, &root, "rh_m", &vfs, &layer, crate::heightmix::LEVELS).expect("mask made");
        assert!(tex.starts_with("rh_m/seams_a_4_"), "{tex}");
        assert_eq!(crate::heightmix::level_of(&tex), Some(4));
        let bytes = std::fs::read(root.join(format!("materials/{tex}.vtf"))).unwrap();
        let (w, h, rgba) = crate::texture::load_rgba(&bytes).unwrap();
        assert_eq!((w, h), (8, 8));
        let px = |x: usize, y: usize| [rgba[(y * 8 + x) * 4], rgba[(y * 8 + x) * 4 + 1]];
        assert_eq!(px(3, 0), [13, 13], "the joint turns first");
        assert_eq!(px(3, 5), [13, 242], "the stone turns last");
        // the same again finds the file there
        assert_eq!(ensure_seams_tex(&world, &root, "rh_m", &vfs, &layer, crate::heightmix::LEVELS).as_deref(), Some(tex.as_str()));
        // a level of its own gets a file of its own
        assert_ne!(ensure_seams_tex(&world, &root, "rh_m", &vfs, &layer, 1).as_deref(), Some(tex.as_str()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn height_layer(tex: &str, depth: f32, center: f32) -> BlendLayer {
        let mut l = BlendLayer::plain(tex, "concrete");
        l.bump = Some(format!("{tex}_normal"));
        l.pbr_bump = Some(format!("{tex}_normalh"));
        l.mrao = Some(format!("{tex}_mrao"));
        l.parallax = Some(crate::material::Dx12Parallax { depth, center });
        l
    }

    #[test]
    fn blend_of_two_height_layers_keeps_parallax_in_companion() {
        let a = height_layer("mine/tiles", 0.03, 0.5);
        let b = height_layer("mine/stones", 0.03, 0.5);
        let out = blend_vmt_of(&a, &b, Some("rh_m/flat_normal"), Some("rh_m/blend_pbr"));
        let p = out.pbr.expect("companion");
        assert!(p.ends_with("\t\"$envmap\" \"env_cubemap\"\r\n\t\"$parallax\" \"1\"\r\n\t\"$parallaxdepth\" \"0.03\"\r\n\t\"$parallaxcenter\" \"0.5\"\r\n}\r\n"), "{p}");
        assert!(!out.text.contains("$parallax"), "the stock blend has no height: {}", out.text);
        // the written companion reads back as the editor's own, and the preview takes both heights
        let parsed = parse_own_pbr_blend(&p).expect("own companion");
        assert_eq!((parsed.bump_a, parsed.bump_b), (Some("mine/tiles_normalh"), Some("mine/stones_normalh")));
        assert!(is_own_pbr_blend_for("rh_m/blend_pbr", &p, || Some(out.text.clone())));
        assert!(parse_own_pbr_blend(&p.replace("\"$parallaxcenter\" \"0.5\"\r\n", "")).is_none(), "a half-written height block is not ours");

        // different depths: the shallower layer's depth and center
        let deep = height_layer("mine/stones", 0.06, 0.3);
        let shallow = height_layer("mine/tiles", 0.02, 0.6);
        for (x, y) in [(&deep, &shallow), (&shallow, &deep)] {
            let p = blend_vmt_of(x, y, None, Some("rh_m/blend_pbr")).pbr.unwrap();
            assert!(p.contains("\t\"$parallaxdepth\" \"0.02\"\r\n\t\"$parallaxcenter\" \"0.6\"\r\n"), "{p}");
        }

        // one layer without its own height map (no $parallax, plain ground, or no PBR normal): no height at all
        let mut no_px = height_layer("mine/stones", 0.03, 0.5);
        no_px.parallax = None;
        let mut no_pbr_bump = height_layer("mine/stones", 0.03, 0.5);
        no_pbr_bump.pbr_bump = None;
        let grass = BlendLayer::plain("nature/grass", "grass");
        for other in [&no_px, &no_pbr_bump, &grass] {
            let p = blend_vmt_of(&a, other, Some("rh_m/flat_normal"), Some("rh_m/blend_pbr")).pbr.unwrap();
            assert!(!p.contains("$parallax"), "{p}");
            assert!(parse_own_pbr_blend(&p).is_some());
        }

        // height is part of the blend's name, so a blend written before it gets a new file
        assert_ne!(
            blend_leaf_for(&a, &b, "mine/tiles", "mine/stones", Some("rh_m/flat_normal"), true),
            blend_leaf_for(&a, &no_px, "mine/tiles", "mine/stones", Some("rh_m/flat_normal"), true)
        );
    }

    #[test]
    fn read_layer_takes_parallax_from_the_pbr_companion() {
        let dir = std::env::temp_dir().join(format!("rh_paint_readpx_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let write = |rel: &str, data: &str| {
            let p = dir.join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, data).unwrap();
        };
        let vtf = flat_normal_vtf();
        for t in ["mine/a", "mine/a_normalh", "mine/a_mrao"] {
            let p = dir.join(format!("materials/{t}.vtf"));
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, &vtf).unwrap();
        }
        let stock = |m: &str| format!("\"LightmappedGeneric\"\n{{\n\t\"$basetexture\" \"mine/a\"\n\t\">=DX120\"\n\t{{\n\t\t\"$fallbackmaterial\" \"{m}_pbr\"\n\t}}\n}}\n");
        let pbr = |extra: &str| format!("\"PBR_Brush\"\n{{\n\t\"$basetexture\" \"mine/a\"\n\t\"$bumpmap\" \"mine/a_normalh\"\n\t\"$mraotexture\" \"mine/a_mrao\"\n{extra}}}\n");
        write("materials/mine/px.vmt", &stock("mine/px"));
        write("materials/mine/px_pbr.vmt", &pbr("\t\"$parallax\" \"1\"\n\t\"$parallaxdepth\" \"0.04\"\n\t\"$parallaxcenter\" \"0.25\"\n"));
        write("materials/mine/def.vmt", &stock("mine/def"));
        write("materials/mine/def_pbr.vmt", &pbr("\t\"$parallax\" \"1\"\n"));
        write("materials/mine/flat.vmt", &stock("mine/flat"));
        write("materials/mine/flat_pbr.vmt", &pbr(""));
        write("materials/mine/bad.vmt", &stock("mine/bad"));
        write("materials/mine/bad_pbr.vmt", &pbr("\t\"$parallax\" \"1\"\n\t\"$parallaxdepth\" \"5\"\n"));
        let vfs = crate::vfs::Vfs::build(&[crate::vfs::Source::Folder(dir.clone())]);
        let px = |m: &str| read_layer(&vfs, m).unwrap().parallax;
        assert_eq!(px("mine/px"), Some(crate::material::Dx12Parallax { depth: 0.04, center: 0.25 }));
        assert_eq!(
            px("mine/def"),
            Some(crate::material::Dx12Parallax { depth: crate::material::DEFAULT_DX12_PARALLAX_DEPTH, center: crate::material::DEFAULT_DX12_PARALLAX_CENTER })
        );
        assert_eq!(px("mine/flat"), None);
        assert_eq!(px("mine/bad"), None, "an out-of-range depth is not carried into a blend");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn stale_blend_without_height_upgrades_to_one_with_parallax() {
        let dir = std::env::temp_dir().join(format!("rh_paint_upgrade_px_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let game = dir.join("game");
        let proj = dir.join("proj");
        let root = proj.join("content");
        let write = |p: std::path::PathBuf, data: &[u8]| {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, data).unwrap();
        };
        let vtf = flat_normal_vtf();
        for m in ["mine/tiles", "mine/stones"] {
            for t in ["", "_normal", "_normalh", "_mrao"] {
                write(game.join(format!("materials/{m}{t}.vtf")), &vtf);
            }
            write(
                game.join(format!("materials/{m}.vmt")),
                format!("\"LightmappedGeneric\"\n{{\n\t\"$basetexture\" \"{m}\"\n\t\"$surfaceprop\" \"concrete\"\n\t\"$bumpmap\" \"{m}_normal\"\n\t\">=DX120\"\n\t{{\n\t\t\"$fallbackmaterial\" \"{m}_pbr\"\n\t}}\n}}\n").as_bytes(),
            );
            write(
                game.join(format!("materials/{m}_pbr.vmt")),
                format!("\"PBR_Brush\"\n{{\n\t\"$basetexture\" \"{m}\"\n\t\"$bumpmap\" \"{m}_normalh\"\n\t\"$mraotexture\" \"{m}_mrao\"\n\t\"$envmap\" \"env_cubemap\"\n\t\"$parallax\" \"1\"\n\t\"$parallaxdepth\" \"0.03\"\n\t\"$parallaxcenter\" \"0.5\"\n}}\n").as_bytes(),
            );
        }
        write(proj.join("demo.rhproj"), b"{\"name\":\"demo\"}\n");
        let vfs = crate::vfs::Vfs::build(&[crate::vfs::Source::Folder(game.clone())]);
        let mut la = read_layer(&vfs, "mine/tiles").unwrap();
        let mut lb = read_layer(&vfs, "mine/stones").unwrap();
        assert!(la.parallax.is_some() && lb.parallax.is_some());
        la.parallax = None;
        lb.parallax = None;

        // a blend as the editor wrote it before heights went into blends
        let old_mat = "rh_demo/blend_tiles_stones_001122";
        let old_pbr_mat = format!("{old_mat}_pbr");
        let old = blend_vmt_of(&la, &lb, Some("rh_demo/flat_normal"), Some(&old_pbr_mat));
        let old_pbr = old.pbr.clone().unwrap();
        assert!(!old_pbr.contains("$parallax"));
        let old_path = root.join(format!("materials/{old_mat}.vmt"));
        let old_pbr_path = root.join(format!("materials/{old_pbr_mat}.vmt"));
        write(old_path.clone(), old.text.as_bytes());
        write(old_pbr_path.clone(), old_pbr.as_bytes());

        let map_path = proj.join("test.vmf");
        let vmf = "world\n{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n}\n".to_string();
        write(map_path.clone(), vmf.as_bytes());
        vfs.set_project(Some(root.clone()));
        let mut world = test_world(map_path, vmf, vfs);
        world.init_resource::<Palette>();

        let new_mat = upgrade_stale_blend(&mut world, old_mat).unwrap().expect("a blend without height is stale");
        let new_norm = new_mat.to_ascii_lowercase();
        assert_ne!(new_norm, old_mat);
        assert_eq!(std::fs::read_to_string(&old_path).unwrap(), old.text, "the old blend stays as it was");
        assert_eq!(std::fs::read_to_string(&old_pbr_path).unwrap(), old_pbr);
        let new_stock = std::fs::read_to_string(root.join(format!("materials/{new_norm}.vmt"))).unwrap();
        let new_pbr = std::fs::read_to_string(root.join(format!("materials/{new_norm}_pbr.vmt"))).unwrap();
        assert_eq!(new_stock.replace(&format!("{new_norm}_pbr"), "X"), old.text.replace(&old_pbr_mat, "X"), "only the companion changes");
        assert!(new_pbr.contains("\t\"$bumpmap\" \"mine/tiles_normalh\"\r\n") && new_pbr.contains("\t\"$bumpmap2\" \"mine/stones_normalh\"\r\n"), "{new_pbr}");
        assert!(new_pbr.contains("\t\"$parallax\" \"1\"\r\n\t\"$parallaxdepth\" \"0.03\"\r\n\t\"$parallaxcenter\" \"0.5\"\r\n"), "{new_pbr}");
        assert_eq!(upgrade_stale_blend(&mut world, &new_norm).unwrap(), None, "the new blend is up to date");
        let _ = std::fs::remove_dir_all(&dir);
    }
    /// Two squares of the hand-made grass + brick blend side by side with both textures showing, a rock + brick
    /// blend in the same folder, and a plain grass square beyond them.
    fn two_squares(tag: &str) -> (World, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("rh_paint_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let game = dir.join("game");
        let proj = dir.join("proj");
        let write = |p: std::path::PathBuf, data: &[u8]| {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, data).unwrap();
        };
        let vtf = flat_normal_vtf();
        for t in ["nature/grass", "mine/brick", "mine/rock"] {
            write(game.join(format!("materials/{t}.vtf")), &vtf);
            write(game.join(format!("materials/{t}.vmt")), format!("\"LightmappedGeneric\"\n{{\n\t\"$basetexture\" \"{t}\"\n}}\n").as_bytes());
        }
        let blend = |a: &str, b: &str| format!("\"WorldVertexTransition\"\n{{\n\t\"$basetexture\" \"{a}\"\n\t\"$basetexture2\" \"{b}\"\n}}\n");
        write(game.join("materials/mine/field_gb.vmt"), blend("nature/grass", "mine/brick").as_bytes());
        write(game.join("materials/mine/field_rb.vmt"), blend("mine/rock", "mine/brick").as_bytes());
        write(proj.join("demo.rhproj"), b"{\"name\":\"demo\"}\n");
        let sq = |id: u64, x: f64, mat: &str| {
            let b = crate::water::box_text(id, &[id + 1, id + 2, id + 3, id + 4, id + 5, id + 6], [x, 0.0, -64.0], [x + 512.0, 512.0, 0.0], mat, "\n");
            crate::disp_make::with_disp_rows(&b, 0, 2, None).unwrap()
        };
        let vmf = format!("world\n{{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n{}{}{}}}\n", sq(10, 0.0, "mine/field_gb"), sq(20, 512.0, "mine/field_gb"), sq(30, 1024.0, "nature/grass"));
        let map_path = proj.join("test.vmf");
        write(map_path.clone(), vmf.as_bytes());
        let vfs = crate::vfs::Vfs::build(&[crate::vfs::Source::Folder(game)]);
        vfs.set_project(Some(proj.join("content")));
        let mut world = test_world(map_path, vmf, vfs);
        let mut terrain = crate::terrain::Terrain::build(&world.resource::<crate::editor::Editor>().doc);
        // grass on the near half of the first two squares, brick on the far half
        for p in terrain.patches.iter_mut().filter(|p| p.solid != 30) {
            for (k, a) in p.alpha.iter_mut().enumerate() {
                *a = if k / p.n < p.n / 2 { 0.0 } else { 255.0 };
            }
        }
        let all: BTreeSet<usize> = (0..terrain.patches.len()).collect();
        world.insert_resource(terrain);
        world.init_resource::<Palette>();
        let mut ui = crate::ui::UiState::test_new();
        ui.terrain.brush = crate::sculpt::Brush::Paint;
        ui.terrain.radius = 128.0;
        world.insert_resource(ui);
        world.init_resource::<crate::sculpt::Stroke>();
        crate::sculpt::write_as(&mut world, &all, Some(1), "test");
        (world, dir)
    }

    fn on_map(world: &World, solid: u64) -> crate::terrain::Patch {
        let t = crate::terrain::Terrain::build(&world.resource::<crate::editor::Editor>().doc);
        t.patches.into_iter().find(|p| p.solid == solid).unwrap()
    }

    #[test]
    fn an_answer_replaces_on_the_square_asked_about_and_the_next_square_is_asked_again() {
        let (mut world, dir) = two_squares("ask_once");
        world.resource_mut::<crate::ui::UiState>().terrain.swatch = Some("mine/rock".into());
        let (p10, p20) = {
            let t = world.resource::<crate::terrain::Terrain>();
            (t.patches.iter().position(|p| p.solid == 10).unwrap(), t.patches.iter().position(|p| p.solid == 20).unwrap())
        };
        let undo0 = world.resource::<crate::editor::History>().undo.len();
        world.resource_mut::<crate::sculpt::Stroke>().id = Some(42);
        crate::sculpt::dab(&mut world, p10, [128.0, 256.0, 0.0], 0.05);
        let at = {
            let t = &world.resource::<crate::ui::UiState>().terrain;
            assert_eq!(t.ask, Some(("nature/grass".to_string(), "mine/brick".to_string())));
            t.ask_at.unwrap()
        };
        assert_eq!(at.0, 10);
        assert_eq!(world.resource::<crate::editor::History>().undo.len(), undo0, "a question paints nothing");
        // «Вместо травы»: the asked square only, at once, with the rock where the grass was
        world.resource_mut::<crate::sculpt::Stroke>().id = None;
        {
            let mut u = world.resource_mut::<crate::ui::UiState>();
            u.terrain.ask = None;
            u.terrain.square_do = Some((at, crate::seams::SquareOp::Replace { old: Some("nature/grass".into()), new: "mine/rock".into(), new_mat: None }));
        }
        let (before10, before20) = (on_map(&world, 10), on_map(&world, 20));
        crate::seams::requests(&mut world);
        let (after10, after20) = (on_map(&world, 10), on_map(&world, 20));
        assert!(after10.material.eq_ignore_ascii_case("mine/field_rb"), "{}", after10.material);
        assert_eq!(after10.alpha, before10.alpha, "rock lies where the grass was");
        assert_eq!((after20.material, after20.alpha), (before20.material, before20.alpha), "the other square is not touched");
        assert_eq!(world.resource::<crate::editor::History>().undo.len(), undo0 + 1);
        // the next square with both textures showing is asked about again, not changed
        world.resource_mut::<crate::sculpt::Stroke>().id = Some(43);
        crate::sculpt::dab(&mut world, p20, [512.0 + 256.0, 256.0, 0.0], 0.05);
        let t = &world.resource::<crate::ui::UiState>().terrain;
        assert_eq!(t.ask_at.map(|a| a.0), Some(20));
        assert!(on_map(&world, 20).material.eq_ignore_ascii_case("mine/field_gb"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_square_changed_from_the_card_keeps_its_alpha_and_is_one_undo_step() {
        let (mut world, dir) = two_squares("square_card");
        let undo0 = world.resource::<crate::editor::History>().undo.len();
        let before20 = on_map(&world, 20);
        let at = (10, on_map(&world, 10).side);
        let before = on_map(&world, 10);
        crate::seams::apply(&mut world, at, &crate::seams::SquareOp::Replace { old: Some("mine/brick".into()), new: "mine/rock".into(), new_mat: None });
        let after = on_map(&world, 10);
        // grass + rock is not on the map: it is made, with the grass kept where it was and rock for the brick
        let pal = world.resource::<Palette>().pairs.clone();
        let q = pair_of(&pal, &after.material).expect("the new blend is in the palette");
        let grass_first = q.a == "nature/grass";
        assert!((q.a == "nature/grass" && q.b == "mine/rock") || (q.b == "nature/grass" && q.a == "mine/rock"), "{q:?}");
        for (a, b) in before.alpha.iter().zip(&after.alpha) {
            assert!((if grass_first { *a } else { 255.0 - a } - b).abs() < 0.01);
        }
        let a20 = on_map(&world, 20);
        assert_eq!((a20.material, a20.alpha), (before20.material, before20.alpha));
        assert_eq!(world.resource::<crate::editor::History>().undo.len(), undo0 + 1);
        crate::seams::apply(&mut world, at, &crate::seams::SquareOp::Swap);
        assert_eq!(on_map(&world, 10).alpha, after.alpha.iter().map(|a| 255.0 - a).collect::<Vec<_>>());
        assert!(crate::editor::undo(&mut world, false).is_some());
        assert!(crate::editor::undo(&mut world, false).is_some());
        let back = on_map(&world, 10);
        assert_eq!((back.material, back.alpha), (before.material, before.alpha));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_stroke_ends_by_stitching_its_squares_in_its_own_undo_step() {
        let (mut world, dir) = two_squares("stroke_stitch");
        world.resource_mut::<crate::ui::UiState>().terrain.swatch = Some("nature/grass".into());
        let undo0 = world.resource::<crate::editor::History>().undo.len();
        let p20 = world.resource::<crate::terrain::Terrain>().patches.iter().position(|p| p.solid == 20).unwrap();
        world.resource_mut::<crate::sculpt::Stroke>().id = Some(77);
        world.resource_mut::<crate::terrain::Terrain>().busy = true;
        crate::sculpt::dab(&mut world, p20, [768.0, 256.0, 0.0], 0.05);
        assert_eq!(world.resource::<crate::editor::History>().undo.len(), undo0 + 1);
        crate::sculpt::finish(&mut world);
        // the plain square beside took the blend and the border of the painted one, in the stroke's step
        assert!(on_map(&world, 30).material.eq_ignore_ascii_case("mine/field_gb"));
        assert_eq!(world.resource::<crate::editor::History>().undo.len(), undo0 + 1);
        // switched off, a stroke leaves its neighbours alone
        assert!(crate::editor::undo(&mut world, false).is_some());
        world.insert_resource(crate::terrain::Terrain::build(&world.resource::<crate::editor::Editor>().doc));
        world.resource_mut::<crate::ui::UiState>().terrain.seams = false;
        let p20 = world.resource::<crate::terrain::Terrain>().patches.iter().position(|p| p.solid == 20).unwrap();
        world.resource_mut::<crate::sculpt::Stroke>().id = Some(78);
        crate::sculpt::dab(&mut world, p20, [768.0, 256.0, 0.0], 0.05);
        crate::sculpt::finish(&mut world);
        assert!(on_map(&world, 30).material.eq_ignore_ascii_case("nature/grass"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_stitch_makes_the_blend_it_needs_and_is_one_undo_step() {
        let (mut world, dir) = two_squares("stitch");
        let undo0 = world.resource::<crate::editor::History>().undo.len();
        // the plain grass square beyond: its border with the second square shows brick and grass there
        let (p20, p30) = {
            let t = world.resource::<crate::terrain::Terrain>();
            (t.patches.iter().position(|p| p.solid == 20).unwrap(), t.patches.iter().position(|p| p.solid == 30).unwrap())
        };
        let scope = BTreeSet::from([p20, p30]);
        crate::seams::run(&mut world, &scope, &scope, Some(crate::tools::seed_now()), "Сшить швы");
        let s30 = on_map(&world, 30);
        let pal = world.resource::<Palette>().pairs.clone();
        // the square had grass alone: it took the grass + brick blend, and along the border it shows what the
        // other square shows there
        assert!(s30.material.eq_ignore_ascii_case("mine/field_gb"), "{}", s30.material);
        let s20 = on_map(&world, 20);
        for k in 0..s30.n {
            let (left, right) = (s20.alpha[k * s20.n + s20.n - 1], s30.alpha[k * s30.n]);
            assert!((left - right).abs() < 0.01, "row {k}: {left} | {right}");
        }
        assert!(pair_of(&pal, &s30.material).is_some());
        assert_eq!(world.resource::<crate::editor::History>().undo.len(), undo0 + 1);
        assert!(world.resource::<crate::ui::UiState>().terrain.seam_open.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod auto_blend_tests {
    use super::*;

    fn disp_on(id: u64, material: &str) -> String {
        let b = crate::water::box_text(id, &[id + 1, id + 2, id + 3, id + 4, id + 5, id + 6], [0.0, 0.0, -64.0], [512.0, 512.0, 0.0], material, "\n");
        crate::disp_make::with_disp_rows(&b, 0, 2, None).unwrap()
    }

    #[test]
    fn unused_automatic_blends_go_and_used_hand_made_and_ready_grounds_stay() {
        let dir = std::env::temp_dir().join(format!("rh_paint_tidy_blends_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let root = dir.join("content");
        let own = root.join("materials/rh_demo");
        std::fs::create_dir_all(&own).unwrap();
        let w = |leaf: &str, text: &str| std::fs::write(own.join(format!("{leaf}.vmt")), text).unwrap();
        let used = "blend_used_111111";
        w(used, &blend_vmt("nature/grass", "grass", "mine/brick", "brick"));
        let unused = "blend_unused_222222";
        let mut la = BlendLayer::plain("nature/grass", "grass");
        la.modulate = Some("rh_demo/seams_grass_4_bbbbbb".into());
        let mut lb = BlendLayer::plain("mine/brick", "brick");
        lb.bump = Some("mine/brick_n".into());
        lb.pbr_bump = Some("mine/brick_nh".into());
        lb.mrao = Some("mine/brick_mrao".into());
        let out = blend_vmt_of(&la, &lb, Some("rh_demo/flat_normal"), Some(&format!("rh_demo/{unused}_pbr")));
        let pbr = out.pbr.clone().expect("a layer with MRAO gives a companion");
        w(unused, &out.text);
        w(&format!("{unused}_pbr"), &pbr);
        let old = "blend_old_333333";
        w(old, &blend_vmt("nature/grass", "grass", "nature/dirt", "dirt"));
        // the same text by hand, one key more: not the painter's
        let hand = "blend_hand_444444";
        w(hand, &blend_vmt("nature/grass", "grass", "nature/dirt", "dirt").replace("}\r\n", "\t\"$detail\" \"x\"\r\n\t\"$blendmodulatetexture\" \"rh_demo/seams_hand_2_dddddd\"\r\n}\r\n"));
        w("ground_sand", &blend_vmt("nature/sand", "sand", "nature/dirt", "dirt"));
        std::fs::write(own.join("flat_normal.vtf"), b"flat").unwrap();
        assert!(out.text.contains("rh_demo/seams_grass_4_bbbbbb"));
        // joint masks: of the blend that goes, of none, of a hand-made material, and a picture of someone's own
        for leaf in ["seams_grass_4_bbbbbb", "seams_grass_1_cccccc", "seams_hand_2_dddddd", "seamstress"] {
            std::fs::write(own.join(format!("{leaf}.vtf")), b"mask").unwrap();
        }

        let vmf = format!("world\n{{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n{}}}\n", disp_on(20, &format!("RH_DEMO/{}", used.to_ascii_uppercase())));
        let doc = crate::doc::Doc::from_text(dir.join("demo.vmf"), vmf).unwrap();

        assert!(is_auto_blend(&format!("rh_demo/{unused}"), |_| Some(out.text.clone())));
        assert!(!is_auto_blend("rh_demo/ground_sand", |_| std::fs::read_to_string(own.join("ground_sand.vmt")).ok()));
        assert!(!is_auto_blend(&format!("rh_demo/{hand}"), |_| std::fs::read_to_string(own.join(format!("{hand}.vmt"))).ok()));

        let files = unused_auto_blend_files(&root, "rh_demo", &doc);
        for p in &files {
            std::fs::remove_file(p).unwrap();
        }
        assert!(!own.join(format!("{unused}.vmt")).exists() && !own.join(format!("{unused}_pbr.vmt")).exists() && !own.join(format!("{old}.vmt")).exists(), "{files:?}");
        assert!(!own.join("seams_grass_4_bbbbbb.vtf").exists() && !own.join("seams_grass_1_cccccc.vtf").exists(), "{files:?}");
        for stays in [format!("{used}.vmt"), format!("{hand}.vmt"), "ground_sand.vmt".into(), "flat_normal.vtf".into(), "seams_hand_2_dddddd.vtf".into(), "seamstress.vtf".into()] {
            assert!(own.join(&stays).is_file(), "{stays} must stay");
        }
        assert!(unused_auto_blend_files(&root, "rh_demo", &doc).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

}
