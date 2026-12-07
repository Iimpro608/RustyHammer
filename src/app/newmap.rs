//! «Новая карта»: a whole map made from nothing. Ground of displacement squares, a sealed sky box around it with
//! room above, sun, fog, shadows and a spawn on the ground; a project file beside it. The result is an ordinary
//! VMF, opened in the plain-map mode like any other file.

use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::{Value, json};

use crate::disp_make::TILE;

/// Ground squares at this power: 9×9 vertices each.
const POWER: u32 = 3;
/// Ground brushes run this far below the surface.
const GROUND_DEPTH: f64 = 64.0;
/// Thickness of the sky walls.
pub const WALL: f64 = 16.0;
pub const ENGINE_LIMIT: f64 = 16384.0;

pub struct SizePreset {
    pub key: &'static str,
    pub label: &'static str,
    pub about: &'static str,
    /// Side of the playable square.
    pub side: f64,
    /// Sky height above the ground.
    pub sky: f64,
}

pub const SIZES: [SizePreset; 3] = [
    SizePreset { key: "small", label: "Малая", about: "деревня, поляна", side: 4096.0, sky: 3072.0 },
    SizePreset { key: "medium", label: "Средняя", about: "пара мест, дороги", side: 8192.0, sky: 4096.0 },
    SizePreset { key: "large", label: "Большая", about: "целый край", side: 16384.0, sky: 6144.0 },
];

/// A size of one's own: width and length given separately.
pub const CUSTOM: &str = "custom";
/// Narrowest side of a map of one's own: two ground squares.
pub const MIN_SIDE: f64 = 2.0 * TILE;
/// Widest side: whole ground squares on the grid with the sky walls still inside the engine's ±16 384.
pub const MAX_SIDE: f64 = 2.0 * (((ENGINE_LIMIT - WALL) / TILE) as u64 as f64) * TILE;
/// More ground squares than «Большая» has: slower to open, build and light, so the card warns first.
pub const HEAVY_TILES: usize = 1024;

/// Lightmap density of the ground: one light point per this many units. A square of 512 at 16 has extents of 33 and
/// is lit with 34 × 34 samples of 4 bytes plus an average, 4 628 bytes; past «Большая» the ground alone would
/// outgrow the engine's 16 MB of lightmaps (62 × 62 squares need 106 %), so bigger grounds are lit at 32: 1 300 bytes.
pub fn light_scale(tiles: usize) -> u32 {
    if tiles > HEAVY_TILES { 32 } else { 16 }
}

/// A ground brush text with its lightmap density set to `scale`.
pub fn with_light_scale(text: &str, scale: u32) -> String {
    if scale == 16 { text.to_string() } else { text.replace("\"lightmapscale\" \"16\"", &format!("\"lightmapscale\" \"{scale}\"")) }
}

/// The lightmap density a ground brush is written with.
pub fn light_scale_of(text: &str) -> u32 {
    text.lines().find_map(|l| l.trim_start().strip_prefix("\"lightmapscale\" \"").and_then(|r| r.trim_end().strip_suffix('"')).and_then(|v| v.parse().ok())).unwrap_or(16)
}

/// A side as the ground grid takes it: whole squares, within the limits.
pub fn snap_side(units: f64) -> f64 {
    ((units / TILE).round() * TILE).clamp(MIN_SIDE, MAX_SIDE)
}

/// Sky height of a map of one's own: as the preset of the nearest size.
pub fn sky_for(width: f64, length: f64) -> f64 {
    let s = width.max(length);
    SIZES.iter().find(|p| s <= p.side).unwrap_or(&SIZES[SIZES.len() - 1]).sky
}

/// Metres as the card shows them: «78 м», «97,5 м».
pub fn metres(units: f64) -> String {
    let m = units / crate::build::UNITS_PER_M;
    // tenths only where they matter: «97,5 м», but «156 м», not «156,1 м»
    let t = if m >= 100.0 || (m - m.round()).abs() < 0.05 { format!("{m:.0}") } else { format!("{m:.1}") };
    format!("{} м", t.replace('.', ","))
}

/// «участок», «участка», «участков» after a count.
pub fn tiles_word(n: usize) -> &'static str {
    match (n % 10, n % 100) {
        (1, x) if x != 11 => "участок",
        (2..=4, x) if !(12..=14).contains(&x) => "участка",
        _ => "участков",
    }
}

pub struct GroundPreset {
    pub key: &'static str,
    pub label: &'static str,
    /// Stock material of the ground; empty when it is the map's own blend (own).
    pub material: &'static str,
    /// Blend alpha of a flat square: for a WorldVertexTransition material, which of its two textures shows
    /// (0 the first, 255 the second); 0 for a plain material.
    pub alpha: f64,
    /// Swatch colour in the wizard.
    pub rgb: [u8; 3],
    /// The game has no usable blend for this ground: the map gets its own small material of two stock textures in
    /// the project folder (packed into the BSP by the build), the ground at alpha 255 and a path under it.
    pub own: Option<OwnBlend>,
}

pub struct OwnBlend {
    /// $basetexture: what a path shows (alpha 0).
    pub path: &'static str,
    pub path_surface: &'static str,
    /// $basetexture2: the ground itself (alpha 255).
    pub ground: &'static str,
    pub surface: &'static str,
}

impl OwnBlend {
    /// Blend text using any normal, shine and PBR companion keys the two game materials carry in `vfs`.
    pub fn vmt_in(&self, vfs: Option<&crate::vfs::Vfs>, flat_normal: Option<&str>, pbr_mat: Option<&str>) -> crate::paint::BlendVmt {
        self.vmt_with(flat_normal, pbr_mat, |mat| vfs.and_then(|v| crate::paint::read_layer(v, mat)))
    }

    /// Like [`vmt_in`], skipping any project overlay mounted on `vfs` so another open map's project overrides
    /// never leak into a brand-new map's preset blend.
    pub fn vmt_in_without_project(&self, vfs: Option<&crate::vfs::Vfs>, flat_normal: Option<&str>, pbr_mat: Option<&str>) -> crate::paint::BlendVmt {
        self.vmt_with(flat_normal, pbr_mat, |mat| vfs.and_then(|v| crate::paint::read_layer_without_project(v, mat)))
    }

    fn vmt_with(&self, flat_normal: Option<&str>, pbr_mat: Option<&str>, read: impl Fn(&str) -> Option<crate::paint::BlendLayer>) -> crate::paint::BlendVmt {
        let layer = |mat: &str, surf: &str| {
            let mut l = read(mat).unwrap_or_else(|| crate::paint::BlendLayer::plain(mat, surf));
            l.tex = mat.to_string();
            l.surface = surf.to_string();
            l
        };
        crate::paint::blend_vmt_of(&layer(self.path, self.path_surface), &layer(self.ground, self.surface), flat_normal, pbr_mat)
    }
}

/// Materials of Garry's Mod's own content (hl2_misc), so a new map needs nothing mounted. Snow has no blend there
/// whose textures exist (ground/blenddirtsnow01 wants ground/snow01.vtf, not shipped); the sand blend pairs sand
/// with grass, so a path on it shows nothing like a path.
pub const GROUNDS: [GroundPreset; 6] = [
    GroundPreset { key: "grass", label: "Трава", material: "NATURE/BLENDDIRTGRASS001A", alpha: 255.0, rgb: [88, 104, 58], own: None },
    GroundPreset { key: "dirt", label: "Земля", material: "NATURE/BLENDDIRTDIRT001A", alpha: 0.0, rgb: [112, 86, 60], own: None },
    GroundPreset { key: "mud", label: "Грязь", material: "NATURE/BLENDMUDMUD001A", alpha: 0.0, rgb: [78, 64, 48], own: None },
    GroundPreset {
        key: "sand",
        label: "Песок",
        material: "",
        alpha: 255.0,
        rgb: [176, 152, 108],
        own: Some(OwnBlend { path: "nature/dirtfloor004a", path_surface: "dirt", ground: "nature/sandfloor009a", surface: "sand" }),
    },
    GroundPreset { key: "rock", label: "Камень", material: "NATURE/BLENDROCKDIRT008C", alpha: 255.0, rgb: [110, 106, 98], own: None },
    GroundPreset {
        key: "snow",
        label: "Снег",
        material: "",
        alpha: 255.0,
        rgb: [206, 210, 214],
        own: Some(OwnBlend { path: "nature/dirtfloor012a", path_surface: "dirt", ground: "nature/snowfloor001a", surface: "snow" }),
    },
];

/// Where a ground's own blend goes, under materials/ without extension: the project's folder, as resources
/// imported into it.
pub fn own_material(map_name: &str, key: &str) -> String {
    format!("rh_{}/ground_{key}", crate::content::import::slug(map_name))
}

/// The light, fog and shadow come from the «Мир» window's weather of the same name, so a new map starts
/// on one of its tiles.
pub struct TimePreset {
    pub key: &'static str,
    pub label: &'static str,
    pub sky: &'static str,
    /// `crate::world::PRESETS` code.
    pub weather: &'static str,
    pub rgb: [u8; 3],
}

pub const TIMES: [TimePreset; 3] = [
    TimePreset { key: "night", label: "Ночь", sky: "sky_borealis01", weather: "moon_night", rgb: [34, 40, 70] },
    TimePreset { key: "dusk", label: "Сумерки", sky: "sky_day02_09", weather: "dusk", rgb: [168, 96, 70] },
    TimePreset { key: "day", label: "День", sky: "sky_day01_01", weather: "day", rgb: [140, 176, 210] },
];

impl TimePreset {
    pub fn weather(&self) -> &'static crate::world::Preset {
        crate::world::PRESETS.iter().find(|p| p.code == self.weather).expect("weather preset")
    }
}

#[derive(Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(deny_unknown_fields)]
pub struct NewMapReq {
    #[serde(default)]
    pub name: String,
    /// small, medium, large, custom
    #[serde(default)]
    pub size: Option<String>,
    /// A size of one's own (size `custom`, or implied): east-west and north-south, in units, rounded to whole
    /// ground squares.
    #[serde(default)]
    pub width: Option<f64>,
    #[serde(default)]
    pub length: Option<f64>,
    /// grass, dirt, mud, sand, rock, snow, custom
    #[serde(default)]
    pub ground: Option<String>,
    /// The ground of one's own (ground `custom`, or implied): any material of the game or a pack.
    #[serde(default)]
    pub material: Option<String>,
    /// night, dusk, day
    #[serde(default)]
    pub time: Option<String>,
    /// flat, image: «image» opens «Рельеф из карты высот» once the map is up.
    #[serde(default)]
    pub relief: Option<String>,
    /// Folder the map's own folder goes into; default: [`maps_dir`].
    #[serde(default)]
    pub dir: Option<PathBuf>,
    /// Drop unsaved changes of the open map instead of asking.
    #[serde(default)]
    pub force: bool,
    /// Only what would be made: file, counts.
    #[serde(default)]
    pub dry: bool,
}

/// Where new maps go: WF_MAPS_DIR, else Documents/RustyHammer/maps.
pub fn maps_dir() -> PathBuf {
    if let Some(d) = std::env::var_os("WF_MAPS_DIR") {
        return PathBuf::from(d);
    }
    let home = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_else(|| super::data::dir());
    home.join("Documents").join("RustyHammer").join("maps")
}

/// The content a new map is read with, as its project will have it: the game and the packs, no own resources yet.
/// The card's material window lists exactly what the map will find.
pub fn content_vfs() -> Result<crate::vfs::Vfs, String> {
    use super::project::{Kind, Located, Project, build_vfs, content};
    let l = Located { file: maps_dir().join("new_map.rhproj"), kind: Kind::Private, exists: false, proj: Project::default() };
    build_vfs(&content(&l))
}

/// A map name as the engine takes it: latin lower case, digits, `_`.
pub fn file_stem(name: &str) -> String {
    const RU: [(char, &str); 33] = [
        ('а', "a"), ('б', "b"), ('в', "v"), ('г', "g"), ('д', "d"), ('е', "e"), ('ё', "e"), ('ж', "zh"), ('з', "z"), ('и', "i"), ('й', "y"),
        ('к', "k"), ('л', "l"), ('м', "m"), ('н', "n"), ('о', "o"), ('п', "p"), ('р', "r"), ('с', "s"), ('т', "t"), ('у', "u"), ('ф', "f"),
        ('х', "h"), ('ц', "ts"), ('ч', "ch"), ('ш', "sh"), ('щ', "sch"), ('ъ', ""), ('ы', "y"), ('ь', ""), ('э', "e"), ('ю', "yu"), ('я', "ya"),
    ];
    let mut out = String::new();
    for c in name.trim().to_lowercase().chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if let Some((_, t)) = RU.iter().find(|(r, _)| *r == c) {
            out.push_str(t);
        } else if !out.ends_with('_') && !out.is_empty() {
            out.push('_');
        }
    }
    let out = out.trim_matches('_').chars().take(48).collect::<String>();
    if out.is_empty() { "new_map".into() } else { out }
}

/// The map's file: `<dir>/<stem>/<stem>.vmf`, with `_2`, `_3`… when that folder is taken.
pub fn target(dir: &Path, name: &str) -> PathBuf {
    let stem = file_stem(name);
    for k in 1.. {
        let s = if k == 1 { stem.clone() } else { format!("{stem}_{k}") };
        let folder = dir.join(&s);
        if !folder.exists() {
            return folder.join(format!("{s}.vmf"));
        }
    }
    unreachable!()
}

fn pick<'a, T>(list: &'a [T], key: Option<&str>, k: impl Fn(&T) -> &str, what: &str) -> Result<&'a T, String> {
    match key {
        None => Ok(&list[0]),
        Some(want) => list.iter().find(|x| k(x) == want).ok_or_else(|| format!("{what}: {} (not {want})", list.iter().map(&k).collect::<Vec<_>>().join(", "))),
    }
}

pub struct Spec {
    /// A preset's key or [`CUSTOM`].
    pub size_key: &'static str,
    /// Playable ground east-west (x) and north-south (y), and the sky above it.
    pub width: f64,
    pub length: f64,
    pub sky: f64,
    /// The preset, None for a ground of one's own.
    pub ground: Option<&'static GroundPreset>,
    pub time: &'static TimePreset,
    pub name: String,
    /// What the ground squares are written with: the preset's material, the map's own blend, or the one chosen.
    pub material: String,
}

/// Why a material cannot be the ground, in words for the card.
pub fn ground_refusal(material: &str) -> Option<&'static str> {
    let m = material.trim().replace('\\', "/").to_ascii_lowercase();
    if m.is_empty() {
        Some("Выберите материал земли")
    } else if m.starts_with("tools/") {
        Some("Служебный материал (невидимый, небо, зажим) не годится для земли — выберите другой")
    } else {
        None
    }
}

/// The squares of one side: as many whole ones as fit, cut evenly so the corners meet exactly.
fn squares(side: f64) -> usize {
    ((side / TILE).ceil() as usize).max(1)
}

impl Spec {
    pub fn of(r: &NewMapReq) -> Result<Spec, String> {
        let custom_size = r.size.as_deref() == Some(CUSTOM) || (r.size.is_none() && (r.width.is_some() || r.length.is_some()));
        let (size_key, width, length, sky) = if custom_size {
            let (Some(w), Some(l)) = (r.width, r.length) else { return Err("size custom: width and length".into()) };
            if !(w.is_finite() && l.is_finite()) {
                return Err("size custom: width and length".into());
            }
            let (w, l) = (snap_side(w), snap_side(l));
            (CUSTOM, w, l, sky_for(w, l))
        } else {
            let s = pick(&SIZES, r.size.as_deref(), |s| s.key, "size")?;
            (s.key, s.side, s.side, s.sky)
        };
        let custom_ground = r.ground.as_deref() == Some(CUSTOM) || (r.ground.is_none() && r.material.is_some());
        let ground = if custom_ground { None } else { Some(pick(&GROUNDS, r.ground.as_deref(), |g| g.key, "ground")?) };
        let time = pick(&TIMES, r.time.as_deref(), |t| t.key, "time")?;
        let name = if r.name.trim().is_empty() { "Новая карта".to_string() } else { r.name.trim().to_string() };
        let material = match ground {
            Some(g) if g.own.is_some() => own_material(&name, g.key),
            Some(g) => g.material.to_string(),
            None => {
                let m = r.material.clone().unwrap_or_default();
                if let Some(why) = ground_refusal(&m) {
                    return Err(why.into());
                }
                crate::vfs::normalize(m.trim()).trim_start_matches("materials/").trim_end_matches(".vmt").to_string()
            }
        };
        Ok(Spec { size_key, width, length, sky, ground, time, name, material })
    }

    pub fn tiles(&self) -> usize {
        squares(self.width) * squares(self.length)
    }

    /// The ground's low and high corners. Squares lie on the world's grid of TILE, as «Границы мира» looks
    /// for them, so an odd count leaves the centre half a square off 0.
    pub fn span(&self) -> ([f64; 2], [f64; 2]) {
        let lo = |side: f64| -((squares(side) / 2) as f64) * TILE;
        let (x, y) = (lo(self.width), lo(self.length));
        ([x, y], [x + squares(self.width) as f64 * TILE, y + squares(self.length) as f64 * TILE])
    }

    pub fn ground_key(&self) -> &'static str {
        self.ground.map_or(CUSTOM, |g| g.key)
    }

    pub fn ground_label(&self) -> String {
        self.ground.map_or_else(|| crate::ui::matrow::short(&self.material), |g| g.label.to_string())
    }

    /// Blend alpha of a flat square: the preset's, 0 for a material of one's own, so a blend shows the texture
    /// its picture in the material window shows.
    pub fn alpha(&self) -> f64 {
        self.ground.map_or(0.0, |g| g.alpha)
    }
}

struct Ids(u64);

impl Ids {
    fn next(&mut self) -> u64 {
        self.0 += 1;
        self.0
    }
    fn six(&mut self) -> Vec<u64> {
        (0..6).map(|_| self.next()).collect()
    }
}

fn kv_block(name: &str, kv: &[(&str, String)], nl: &str, depth: usize) -> String {
    let t = "\t".repeat(depth);
    let mut s = format!("{t}{name}{nl}{t}{{{nl}");
    for (k, v) in kv {
        s.push_str(&format!("{t}\t\"{k}\" \"{v}\"{nl}"));
    }
    s.push_str(&format!("{t}}}{nl}"));
    s
}

/// The sides of a box, all of one material.
fn box_of(ids: &mut Ids, lo: [f64; 3], hi: [f64; 3], mat: &str, nl: &str) -> String {
    let sid = ids.next();
    let sides = ids.six();
    crate::water::box_text(sid, &sides, lo, hi, mat, nl).replace("TOOLS/TOOLSNODRAW", mat)
}

/// The sky shell's six slabs around the inside box `lo`..`hi`; the floor is nodraw under the ground.
pub fn shell_boxes(lo: [f64; 3], hi: [f64; 3]) -> Vec<([f64; 3], [f64; 3], &'static str)> {
    let w = WALL;
    let sky = "TOOLS/TOOLSSKYBOX";
    vec![
        ([lo[0] - w, lo[1] - w, hi[2]], [hi[0] + w, hi[1] + w, hi[2] + w], sky),
        ([lo[0] - w, lo[1] - w, lo[2] - w], [hi[0] + w, hi[1] + w, lo[2]], "TOOLS/TOOLSNODRAW"),
        ([lo[0] - w, lo[1] - w, lo[2]], [lo[0], hi[1] + w, hi[2]], sky),
        ([hi[0], lo[1] - w, lo[2]], [hi[0] + w, hi[1] + w, hi[2]], sky),
        ([lo[0], lo[1] - w, lo[2]], [hi[0], lo[1], hi[2]], sky),
        ([lo[0], hi[1], lo[2]], [hi[0], hi[1] + w, hi[2]], sky),
    ]
}

/// The whole VMF of a new map.
pub fn vmf_text(spec: &Spec) -> Result<String, String> {
    let nl = "\r\n";
    let (lo2, hi2) = spec.span();
    if lo2.iter().chain(&hi2).any(|v| v.abs() + WALL > ENGINE_LIMIT) || spec.sky + WALL > ENGINE_LIMIT {
        return Err("карта больше предела движка".into());
    }
    let mut ids = Ids(1);
    let mut world = String::new();
    // ground: squares of TILE, corners shared exactly, so neighbouring displacements stitch
    let (nx, ny) = (squares(spec.width), squares(spec.length));
    let cut_x = |i: usize| lo2[0] + (hi2[0] - lo2[0]) * i as f64 / nx as f64;
    let cut_y = |j: usize| lo2[1] + (hi2[1] - lo2[1]) * j as f64 / ny as f64;
    let alpha = spec.alpha();
    let scale = light_scale(nx * ny);
    for i in 0..nx {
        for j in 0..ny {
            let sid = ids.next();
            let sides = ids.six();
            let t = crate::water::box_text(sid, &sides, [cut_x(i), cut_y(j), -GROUND_DEPTH], [cut_x(i + 1), cut_y(j + 1), 0.0], &spec.material, nl);
            let t = with_light_scale(&t, scale);
            let d = crate::disp_make::with_disp_rows(&t, 0, POWER, None)?;
            world.push_str(&if alpha != 0.0 { crate::disp_make::set_alphas(&d, alpha) } else { d });
        }
    }
    let (lo, hi) = ([lo2[0], lo2[1], -GROUND_DEPTH], [hi2[0], hi2[1], spec.sky]);
    for (a, b, mat) in shell_boxes(lo, hi) {
        world.push_str(&box_of(&mut ids, a, b, mat, nl));
    }
    let t = spec.time.weather();
    let num = |v: f32| if v.fract() == 0.0 { format!("{v:.0}") } else { format!("{v}") };
    let fog = format!("{} {} {}", t.fog[0], t.fog[1], t.fog[2]);
    let mut out = String::new();
    out.push_str(&kv_block("versioninfo", &[("editorversion", "400".into()), ("editorbuild", "8456".into()), ("mapversion", "1".into()), ("formatversion", "100".into()), ("prefab", "0".into())], nl, 0));
    out.push_str(&format!("visgroups{nl}{{{nl}}}{nl}"));
    out.push_str(&kv_block("viewsettings", &[("bSnapToGrid", "1".into()), ("bShowGrid", "1".into()), ("bShowLogicalGrid", "0".into()), ("nGridSpacing", "64".into()), ("bShow3DGrid", "0".into())], nl, 0));
    out.push_str(&format!(
        "world{nl}{{{nl}\t\"id\" \"1\"{nl}\t\"mapversion\" \"1\"{nl}\t\"classname\" \"worldspawn\"{nl}\t\"skyname\" \"{}\"{nl}\t\"maxpropscreenwidth\" \"-1\"{nl}\t\"detailvbsp\" \"detail.vbsp\"{nl}\t\"detailmaterial\" \"detail/detailsprites\"{nl}{world}}}{nl}",
        spec.time.sky
    ));
    let mut ent = |kv: Vec<(&str, String)>| {
        let id = ids.next();
        let mut all = vec![("id", id.to_string())];
        all.extend(kv);
        out.push_str(&kv_block("entity", &all, nl, 0));
    };
    let above = format!("0 0 {}", (spec.sky * 0.5).round());
    ent(vec![("classname", "info_player_start".into()), ("angles", "0 0 0".into()), ("spawnflags", "0".into()), ("origin", "0 0 8".into())]);
    ent(vec![
        ("classname", "light_environment".into()),
        ("_ambient", t.ambient.into()),
        ("_ambientHDR", "-1 -1 -1 1".into()),
        ("_AmbientScaleHDR", "1".into()),
        ("_light", t.moon.into()),
        ("_lightHDR", "-1 -1 -1 1".into()),
        ("_lightscaleHDR", "1".into()),
        ("angles", "0 35 0".into()),
        ("pitch", num(-t.height)),
        ("SunSpreadAngle", "5".into()),
        ("origin", format!("-64 0 {}", (spec.sky * 0.5).round())),
    ]);
    // the disc in the sky, where the light comes from, as «Мир» adds it
    ent(vec![
        ("classname", "env_sun".into()),
        ("use_angles", "1".into()),
        ("angles", "0 35 0".into()),
        ("pitch", num(-t.height)),
        ("rendercolor", t.disc.into()),
        ("size", "15".into()),
        ("overlaymaterial", "sprites/light_glow02_add_noz".into()),
        ("overlaysize", "6".into()),
        ("overlaycolor", t.glow.into()),
        ("HDRColorScale", "1".into()),
        ("origin", format!("-128 0 {}", (spec.sky * 0.5).round())),
    ]);
    ent(vec![
        ("classname", "env_fog_controller".into()),
        ("angles", "0 0 0".into()),
        // as «Мир» sets it: the world ends a little past the solid fog
        ("farz", num(((t.fog_end * 1.23) / 100.0).round() * 100.0)),
        ("fogblend", "0".into()),
        ("fogcolor", fog.clone()),
        ("fogcolor2", fog),
        ("fogdir", "1 0 0".into()),
        ("fogenable", "1".into()),
        ("fogstart", num(t.fog_start)),
        ("fogend", num(t.fog_end)),
        ("fogmaxdensity", num(t.fog_density)),
        ("foglerptime", "0".into()),
        ("maxdxlevel", "0".into()),
        ("mindxlevel", "0".into()),
        ("spawnflags", "1".into()),
        ("use_angles", "0".into()),
        ("origin", above.clone()),
    ]);
    ent(vec![
        ("classname", "shadow_control".into()),
        ("angles", "80 35 0".into()),
        ("color", t.shadow.into()),
        ("distance", "75".into()),
        ("disableallshadows", "0".into()),
        ("origin", format!("64 0 {}", (spec.sky * 0.5).round())),
    ]);
    out.push_str(&kv_block("cameras", &[("activecamera", "-1".into())], nl, 0));
    out.push_str(&kv_block("cordons", &[("active", "0".into())], nl, 0));
    Ok(out)
}

/// A project beside the map: the game found through Steam, its own content, compiled maps into `out`.
fn project_text(name: &str) -> Result<String, String> {
    let p = super::project::Project { name: name.to_string(), output: "out".into(), ..Default::default() };
    serde_json::to_string_pretty(&p).map(|t| t + "\n").map_err(|e| e.to_string())
}

/// The ground's own blend into the project's content folder (as content_dir() finds it for a project with no
/// `content` set), named by the ground's label.
fn write_own_in(folder: &Path, spec: &Spec, vfs: Option<&crate::vfs::Vfs>) -> Result<(), String> {
    let Some(g) = spec.ground.filter(|g| g.own.is_some()) else { return Ok(()) };
    ensure_own_in(&folder.join("content"), &spec.material, g, vfs).map(|_| ())
}

/// A ground's own blend as `materials/<material>.vmt` in the content folder `root`, named by the ground's label,
/// reading normal, shine and PBR keys of the base materials from `vfs` when present. A file already there is kept
/// as it is. Skips `vfs`'s project overlay when it belongs to another project so a previously open map's overrides
/// never leak into a new map. True when it was written now.
pub fn ensure_own_in(root: &Path, material: &str, g: &GroundPreset, vfs: Option<&crate::vfs::Vfs>) -> Result<bool, String> {
    let Some(own) = &g.own else { return Ok(false) };
    if root.join(format!("materials/{material}.vmt")).exists() {
        return Ok(false);
    }
    let flat = material.rsplit_once('/').map(|(d, _)| crate::paint::choose_flat_normal(root, d)).transpose()?;
    let pbr_mat = format!("{material}_pbr");
    let pbr_ok = crate::paint::can_use_pbr_path(root, &pbr_mat);
    let foreign_proj = vfs.and_then(|v| v.project_root()).is_some_and(|p| {
        let n = |x: &Path| crate::vfs::normalize(&x.to_string_lossy()).trim_end_matches('/').to_string();
        n(&p) != n(root)
    });
    let out = if foreign_proj {
        own.vmt_in_without_project(vfs, flat.as_deref(), pbr_ok.then_some(pbr_mat.as_str()))
    } else {
        own.vmt_in(vfs, flat.as_deref(), pbr_ok.then_some(pbr_mat.as_str()))
    };
    if out.uses_flat {
        if let Some(f) = out.flat_tex.as_deref().or(flat.as_deref()) {
            crate::paint::ensure_flat_normal(root, f)?;
        }
    }
    if let Some(pbr) = &out.pbr {
        crate::paint::ensure_pbr_vmt(root, &pbr_mat, pbr)?;
    }
    ensure_vmt(root, material, &out.text, g.label)
}

/// `text` as `materials/<material>.vmt` in the content folder `root`, titled `title`. A file already there is kept
/// as it is. True when it was written now.
pub fn ensure_vmt(root: &Path, material: &str, text: &str, title: &str) -> Result<bool, String> {
    let rel = format!("materials/{material}.vmt");
    let file = root.join(&rel);
    if file.exists() {
        return Ok(false);
    }
    if let Some(d) = file.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("не создать папку {}: {e}", d.display()))?;
    }
    // created only if absent, so a file that appears meanwhile (another editor, the owner) is never replaced
    let mut f = match std::fs::OpenOptions::new().write(true).create_new(true).open(&file) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => return Ok(false),
        Err(e) => return Err(format!("не записать {}: {e}", file.display())),
    };
    use std::io::Write;
    if let Err(e) = f.write_all(text.as_bytes()).and_then(|_| f.sync_all()) {
        drop(f);
        let _ = std::fs::remove_file(&file);
        return Err(format!("не записать {}: {e}", file.display()));
    }
    crate::content::set_title(root, &rel, title);
    Ok(true)
}

/// The ready ground a material is: a stock one by name, an own blend by its `rh_<map>/ground_<key>` name.
pub fn preset_of(material: &str) -> Option<&'static GroundPreset> {
    let m = crate::vfs::normalize(material.trim()).trim_start_matches("materials/").trim_end_matches(".vmt").to_string();
    GROUNDS.iter().find(|g| match &g.own {
        None => g.material.eq_ignore_ascii_case(&m),
        Some(_) => m.starts_with("rh_") && m.rsplit_once('/').is_some_and(|(d, f)| !d.contains('/') && f == format!("ground_{}", g.key)),
    })
}

/// Writes the map and its project, reusing an already loaded `vfs` for ready ground blends; the caller opens it.
pub fn make_with(r: &NewMapReq, vfs: Option<&crate::vfs::Vfs>) -> Result<(PathBuf, Value), String> {
    let spec = Spec::of(r)?;
    let dir = r.dir.clone().unwrap_or_else(maps_dir);
    let name = spec.name.clone();
    let path = target(&dir, &name);
    let info = json!({
        "path": path.display().to_string(), "size": spec.size_key, "width": spec.width, "length": spec.length, "sky": spec.sky,
        "ground": spec.ground_key(), "material": spec.material, "own_material": spec.ground.is_some_and(|g| g.own.is_some()), "time": spec.time.key,
        "skyname": spec.time.sky, "tiles": spec.tiles(),
    });
    if r.dry {
        return Ok((path, info));
    }
    let text = vmf_text(&spec)?;
    let folder = path.parent().ok_or("нет папки")?;
    std::fs::create_dir_all(folder).map_err(|e| format!("не создать папку {}: {e}", folder.display()))?;
    crate::doc::write_atomic(&path, &text, None)?;
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    crate::doc::write_atomic(&folder.join(format!("{stem}.{}", super::project::EXT)), &project_text(&name)?, None)?;
    let loaded_vfs;
    let vfs = match vfs {
        Some(v) => Some(v),
        None if spec.ground.is_some_and(|g| g.own.is_some()) => {
            loaded_vfs = content_vfs().ok();
            loaded_vfs.as_ref()
        }
        None => None,
    };
    write_own_in(folder, &spec, vfs)?;
    // the first view: from above a corner, the whole ground in sight
    let (lo, hi) = spec.span();
    let (hx, hy) = (spec.width / 2.0, spec.length / 2.0);
    let (cx, cy) = ((lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0);
    // along the diagonal to the centre, so a long map is seen along its length
    let yaw = hy.atan2(hx).to_degrees() as f32;
    let view = ([(cx - hx * 0.62) as f32, (cy - hy * 0.62) as f32, (hx.max(hy) * 0.42).min(spec.sky * 0.8) as f32], [28.0, yaw]);
    super::recent::touch(super::recent::Entry {
        path: path.clone(),
        opened: super::time::unix(std::time::SystemTime::now()),
        bytes: text.len() as u64,
        mode: super::MapMode::Plain.code().into(),
        view: Some(view),
        ..Default::default()
    });
    crate::wlog!("новая карта {}: {} × {}, {}, {}", path.display(), spec.width, spec.length, spec.ground_label(), spec.time.label);
    Ok((path, info))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stems() {
        assert_eq!(file_stem("Тёмный лес"), "temnyy_les");
        assert_eq!(file_stem("  "), "new_map");
        assert_eq!(file_stem("rp_Field-2"), "rp_field_2");
    }

    #[test]
    fn small_map_parses() {
        let spec = Spec::of(&NewMapReq::default()).unwrap();
        let t = vmf_text(&spec).unwrap();
        let d = crate::doc::Doc::from_text(PathBuf::from("x.vmf"), t.clone()).unwrap();
        assert_eq!(t.matches("dispinfo").count(), spec.tiles());
        assert_eq!(t.matches("TOOLS/TOOLSSKYBOX").count(), 5 * 6);
        assert!(d.points().any(|(_, e)| e.get("classname") == Some("info_player_start")));
    }

    #[test]
    fn grass_shows_the_second_texture() {
        for g in &GROUNDS {
            let spec = Spec::of(&NewMapReq { ground: Some(g.key.into()), ..Default::default() }).unwrap();
            let t = vmf_text(&spec).unwrap();
            let first = t.split("dispinfo").nth(1).unwrap();
            assert_eq!(crate::disp_make::main_alpha(first), Some(g.alpha), "{}", g.key);
            let n = (1usize << POWER) + 1;
            let alphas = first.split("alphas").nth(1).unwrap().split('}').next().unwrap();
            assert_eq!(alphas.matches("\"row").count(), n, "{}", g.key);
        }
        assert_eq!(GROUNDS.iter().find(|g| g.key == "grass").unwrap().alpha, 255.0);
    }

    #[test]
    fn own_blends_are_written_beside_the_project() {
        for g in GROUNDS.iter().filter(|g| g.own.is_some()) {
            let own = g.own.as_ref().unwrap();
            assert!(g.material.is_empty(), "{}", g.key);
            let v = own.vmt_in(None, None, None).text;
            assert!(v.starts_with("\"WorldVertexTransition\""));
            assert!(v.contains(&format!("\"$basetexture2\" \"{}\"", own.ground)) && v.contains(&format!("\"$basetexture\" \"{}\"", own.path)));
            // only the game's own textures: nothing to ship but this file
            assert!(own.ground.starts_with("nature/") && own.path.starts_with("nature/"));
            let spec = Spec::of(&NewMapReq { name: "Зима у реки".into(), ground: Some(g.key.into()), ..Default::default() }).unwrap();
            assert_eq!(spec.material, format!("rh_zima_u_reki/ground_{}", g.key));
            let folder = std::env::temp_dir().join(format!("nm_own_{}_{}", g.key, std::process::id()));
            let _ = std::fs::remove_dir_all(&folder);
            write_own_in(&folder, &spec, None).unwrap();
            let file = folder.join(format!("content/materials/rh_zima_u_reki/ground_{}.vmt", g.key));
            assert_eq!(std::fs::read_to_string(&file).unwrap(), v);
            let names = std::fs::read_to_string(folder.join("content/names.json")).unwrap();
            assert!(names.contains(g.label), "{names}");
            assert!(vmf_text(&spec).unwrap().contains(&format!("\"material\" \"rh_zima_u_reki/ground_{}\"", g.key)));
            let _ = std::fs::remove_dir_all(&folder);
        }
    }

    #[test]
    fn own_blend_is_written_once_and_known_by_name() {
        let g = GROUNDS.iter().find(|g| g.key == "snow").unwrap();
        let root = std::env::temp_dir().join(format!("nm_ensure_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let m = own_material("Старая карта", "snow");
        assert!(ensure_own_in(&root, &m, g, None).unwrap());
        let file = root.join(format!("materials/{m}.vmt"));
        std::fs::write(&file, "kept").unwrap();
        assert!(!ensure_own_in(&root, &m, g, None).unwrap());
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "kept");
        assert_eq!(std::fs::read_dir(file.parent().unwrap()).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(preset_of(&m).map(|g| g.key), Some("snow"));
        assert_eq!(preset_of("nature/blendrockdirt008c").map(|g| g.key), Some("rock"));
        assert!(preset_of("rh_x/ground_lava").is_none() && preset_of("nature/ground_snow").is_none() && preset_of("").is_none());
    }

    #[test]
    fn names_file_is_kept_when_unreadable() {
        let g = GROUNDS.iter().find(|g| g.key == "sand").unwrap();
        let root = std::env::temp_dir().join(format!("nm_names_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let names = root.join("names.json");
        std::fs::write(&names, "{ broken").unwrap();
        assert!(ensure_own_in(&root, "rh_a/ground_sand", g, None).unwrap());
        assert!(root.join("materials/rh_a/ground_sand.vmt").is_file());
        assert_eq!(std::fs::read_to_string(&names).unwrap(), "{ broken");
        std::fs::write(&names, "{\"materials/x.vmt\": \"Икс\"}").unwrap();
        assert!(ensure_own_in(&root, "rh_b/ground_sand", g, None).unwrap());
        let t = std::fs::read_to_string(&names).unwrap();
        assert!(t.contains("Икс") && t.contains("materials/rh_b/ground_sand.vmt") && t.contains(g.label), "{t}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn own_size_and_ground() {
        let r = NewMapReq { size: Some(CUSTOM.into()), width: Some(5300.0), length: Some(2000.0), material: Some("Nature/GrassFloor002a".into()), ..Default::default() };
        let spec = Spec::of(&r).unwrap();
        // whole squares: 5300 → 10, 2000 → 4
        assert_eq!((spec.width, spec.length, spec.tiles()), (5120.0, 2048.0, 40));
        assert_eq!((spec.ground_key(), spec.material.as_str(), spec.alpha()), (CUSTOM, "nature/grassfloor002a", 0.0));
        let t = vmf_text(&spec).unwrap();
        assert_eq!(t.matches("dispinfo").count(), 40);
        // the top of each square; its other sides are nodraw
        assert_eq!(t.matches("\"material\" \"nature/grassfloor002a\"").count(), 40);
        let d = crate::doc::Doc::from_text(PathBuf::from("x.vmf"), t.clone()).unwrap();
        let (mut lo, mut hi) = ([f64::MAX; 3], [f64::MIN; 3]);
        for l in t.lines().filter(|l| l.contains("\"plane\"")) {
            for v in l.split(['(', ')']).skip(1).step_by(2) {
                let p: Vec<f64> = v.split_whitespace().map(|x| x.parse().unwrap()).collect();
                for k in 0..3 {
                    lo[k] = lo[k].min(p[k]);
                    hi[k] = hi[k].max(p[k]);
                }
            }
        }
        // the sky shell's outside: the ground plus the walls
        assert_eq!(lo, [-2560.0 - WALL, -1024.0 - WALL, -GROUND_DEPTH - WALL]);
        assert_eq!(hi, [2560.0 + WALL, 1024.0 + WALL, sky_for(5120.0, 2048.0) + WALL]);
        assert!(d.points().any(|(_, e)| e.get("classname") == Some("info_player_start")));
        // a material of one's own and nothing written beside the project
        let folder = std::env::temp_dir().join(format!("nm_custom_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        write_own_in(&folder, &spec, None).unwrap();
        assert!(!folder.exists());
    }

    /// An odd number of squares lies on the grid, so «Границы мира» finds every square and the shell.
    #[test]
    fn odd_size_is_found_by_the_bounds() {
        let spec = Spec::of(&NewMapReq { width: Some(3.0 * TILE), length: Some(6.0 * TILE), ..Default::default() }).unwrap();
        assert_eq!(spec.span(), ([-TILE, -3.0 * TILE], [2.0 * TILE, 3.0 * TILE]));
        let d = crate::doc::Doc::from_text(PathBuf::from("x.vmf"), vmf_text(&spec).unwrap()).unwrap();
        let f = crate::bounds::find(&d, &mut Default::default());
        assert_eq!(f.tiles.len(), 18);
        let s = f.shell.unwrap();
        assert_eq!((s.lo[0], s.lo[1], s.hi[0], s.hi[1]), (-TILE, -3.0 * TILE, 2.0 * TILE, 3.0 * TILE));
    }

    #[test]
    fn own_size_limits() {
        assert_eq!(MAX_SIDE, 31744.0);
        assert!(MAX_SIDE / 2.0 + WALL <= ENGINE_LIMIT);
        // odd counts too stay inside the limit on the grid
        let odd = Spec::of(&NewMapReq { width: Some(MAX_SIDE - TILE), length: Some(MAX_SIDE), ..Default::default() }).unwrap();
        let (lo, hi) = odd.span();
        assert!(lo.iter().chain(&hi).all(|v| v.abs() + WALL <= ENGINE_LIMIT), "{lo:?} {hi:?}");
        assert!(vmf_text(&odd).is_ok());
        assert_eq!(snap_side(10.0), MIN_SIDE);
        assert_eq!(snap_side(1e9), MAX_SIDE);
        let big = Spec::of(&NewMapReq { width: Some(1e9), length: Some(1e9), ..Default::default() }).unwrap();
        assert!(vmf_text(&big).is_ok());
        assert!(big.tiles() > HEAVY_TILES && big.tiles() <= 16_384, "{}", big.tiles());
        assert!(Spec::of(&NewMapReq { size: Some(CUSTOM.into()), width: Some(4096.0), ..Default::default() }).is_err());
        assert!(Spec::of(&NewMapReq { ground: Some(CUSTOM.into()), ..Default::default() }).is_err());
        assert!(Spec::of(&NewMapReq { material: Some("TOOLS/TOOLSNODRAW".into()), ..Default::default() }).is_err());
        let large = Spec::of(&NewMapReq { size: Some("large".into()), ..Default::default() }).unwrap();
        assert_eq!(large.tiles(), HEAVY_TILES);
    }

    #[test]
    fn card_words() {
        assert_eq!(metres(4096.0), "78 м");
        assert_eq!(metres(5120.0), "97,5 м");
        assert_eq!(metres(8192.0), "156 м");
        assert_eq!([1, 2, 5, 11, 22, 64, 1024].map(|n| tiles_word(n)), ["участок", "участка", "участков", "участков", "участка", "участка", "участка"]);
    }

    #[test]
    fn set_alphas_keeps_the_rest() {
        let spec = Spec::of(&NewMapReq::default()).unwrap();
        let t = vmf_text(&spec).unwrap();
        let first = &t[t.find("\tsolid").unwrap()..];
        let first = &first[..first.find("\n\t}").unwrap() + 3];
        let s = crate::disp_make::set_alphas(first, 128.0);
        assert_eq!(crate::disp_make::main_alpha(&s), Some(128.0));
        let strip = |x: &str| x.lines().filter(|l| !l.trim_start().starts_with("\"row")).collect::<Vec<_>>().join("\n");
        assert_eq!(strip(&s), strip(first));
        assert_eq!(s.lines().count(), first.lines().count());
    }

    #[test]
    fn starter_knows_every_made_entity() {
        let spec = Spec::of(&NewMapReq::default()).unwrap();
        let d = crate::doc::Doc::from_text(PathBuf::from("x.vmf"), vmf_text(&spec).unwrap()).unwrap();
        for (_, e) in d.points() {
            let c = e.class().to_ascii_lowercase();
            assert!(crate::ui::starter::MADE.contains(&c.as_str()), "{c} makes the new map look edited to the starter tiles");
        }
    }

    #[test]
    fn times_are_world_weathers() {
        for time in &TIMES {
            let spec = Spec::of(&NewMapReq { time: Some(time.key.into()), ..Default::default() }).unwrap();
            let d = crate::doc::Doc::from_text(PathBuf::from("x.vmf"), vmf_text(&spec).unwrap()).unwrap();
            let w = time.weather();
            if !w.sky.is_empty() {
                assert_eq!(time.sky, w.sky, "{}", time.key);
            }
            let of =|c: &str| d.points().find(|(_, e)| e.get("classname") == Some(c)).map(|(_, e)| e.clone()).unwrap();
            let sun = of("light_environment");
            assert_eq!(sun.get("_light"), Some(w.moon));
            assert_eq!(sun.get("_ambient"), Some(w.ambient));
            assert_eq!(sun.get("pitch").and_then(|v| v.parse::<f32>().ok()), Some(-w.height));
            let disc = of("env_sun");
            assert_eq!(disc.get("rendercolor"), Some(w.disc));
            assert_eq!(disc.get("overlaycolor"), Some(w.glow));
            assert_eq!(disc.get("pitch"), sun.get("pitch"));
            assert_eq!(disc.get("angles"), sun.get("angles"));
            let fog = of("env_fog_controller");
            assert_eq!(fog.get("fogcolor"), Some(format!("{} {} {}", w.fog[0], w.fog[1], w.fog[2]).as_str()));
            assert_eq!(fog.get("fogend").and_then(|v| v.parse::<f32>().ok()), Some(w.fog_end));
            assert_eq!(of("shadow_control").get("color"), Some(w.shadow));
        }
    }

    #[test]
    fn own_blend_picks_up_normals_from_game_materials() {
        let g = GROUNDS.iter().find(|g| g.key == "sand").unwrap();
        let own = g.own.as_ref().unwrap();
        let dir = std::env::temp_dir().join(format!("nm_own_bump_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let game = dir.join("game");
        let root = dir.join("content");
        let write = |p: PathBuf, b: &[u8]| {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, b).unwrap();
        };
        let vtf = crate::paint::flat_normal_vtf();
        write(game.join("materials/nature/sand_n.vtf"), &vtf);
        write(
            game.join(format!("materials/{}.vmt", own.ground)),
            format!("\"LightmappedGeneric\"\n{{\n\t\"$basetexture\" \"{}\"\n\t\"$bumpmap\" \"nature/sand_n\"\n}}\n", own.ground).as_bytes(),
        );
        write(
            game.join(format!("materials/{}.vmt", own.path)),
            format!("\"LightmappedGeneric\"\n{{\n\t\"$basetexture\" \"{}\"\n}}\n", own.path).as_bytes(),
        );
        let vfs = crate::vfs::Vfs::build(&[crate::vfs::Source::Folder(game)]);
        let m = own_material("Пляж", "sand");
        assert!(ensure_own_in(&root, &m, g, Some(&vfs)).unwrap());
        let text = std::fs::read_to_string(root.join(format!("materials/{m}.vmt"))).unwrap();
        assert!(text.contains("\"$bumpmap\" \"rh_plyazh/flat_normal\"\r\n"), "{text}");
        assert!(text.contains("\"$bumpmap2\" \"nature/sand_n\"\r\n"), "{text}");
        assert!(root.join("materials/rh_plyazh/flat_normal.vtf").is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn new_map_ignores_open_projects_material_overrides() {
        let g = GROUNDS.iter().find(|g| g.key == "sand").unwrap();
        let own = g.own.as_ref().unwrap();
        let dir = std::env::temp_dir().join(format!("nm_proj_iso_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let game = dir.join("game");
        let old_proj = dir.join("old_proj/content");
        let new_root = dir.join("new_map/content");
        let write = |p: PathBuf, b: &[u8]| {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, b).unwrap();
        };
        let vtf = crate::paint::flat_normal_vtf();
        write(game.join(format!("materials/{}.vtf", own.ground)), &vtf);
        write(game.join(format!("materials/{}.vtf", own.path)), &vtf);
        write(
            game.join(format!("materials/{}.vmt", own.ground)),
            format!("\"LightmappedGeneric\"\n{{\n\t\"$basetexture\" \"{}\"\n}}\n", own.ground).as_bytes(),
        );
        write(
            game.join(format!("materials/{}.vmt", own.path)),
            format!("\"LightmappedGeneric\"\n{{\n\t\"$basetexture\" \"{}\"\n}}\n", own.path).as_bytes(),
        );
        // previous open project overrides the stock sand material with a project-local normal
        write(old_proj.join("materials/old_only/sand_n.vtf"), &vtf);
        write(
            old_proj.join(format!("materials/{}.vmt", own.ground)),
            format!("\"LightmappedGeneric\"\n{{\n\t\"$basetexture\" \"{}\"\n\t\"$bumpmap\" \"old_only/sand_n\"\n}}\n", own.ground).as_bytes(),
        );

        let vfs = crate::vfs::Vfs::build(&[crate::vfs::Source::Folder(game)]);
        vfs.set_project(Some(old_proj));
        let m = own_material("Чистая", "sand");
        assert!(ensure_own_in(&new_root, &m, g, Some(&vfs)).unwrap());
        let text = std::fs::read_to_string(new_root.join(format!("materials/{m}.vmt"))).unwrap();
        assert!(!text.contains("old_only/sand_n") && !text.contains("$bumpmap"), "{text}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

