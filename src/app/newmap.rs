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
const WALL: f64 = 16.0;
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
    SizePreset { key: "small", label: "Малая", about: "4096 × 4096 · деревня или поляна", side: 4096.0, sky: 3072.0 },
    SizePreset { key: "medium", label: "Средняя", about: "8192 × 8192 · несколько мест и дороги", side: 8192.0, sky: 4096.0 },
    SizePreset { key: "large", label: "Большая", about: "16384 × 16384 · целый край", side: 16384.0, sky: 6144.0 },
];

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
    pub fn vmt(&self) -> String {
        format!(
            "\"WorldVertexTransition\"\r\n{{\r\n\t\"$basetexture\" \"{}\"\r\n\t\"$surfaceprop\" \"{}\"\r\n\t\"$basetexture2\" \"{}\"\r\n\t\"$surfaceprop2\" \"{}\"\r\n}}\r\n",
            self.path, self.path_surface, self.ground, self.surface
        )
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
    /// small, medium, large
    #[serde(default)]
    pub size: Option<String>,
    /// grass, dirt, mud, sand, rock, snow
    #[serde(default)]
    pub ground: Option<String>,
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

pub struct Spec<'a> {
    pub size: &'a SizePreset,
    pub ground: &'a GroundPreset,
    pub time: &'a TimePreset,
    pub name: String,
    /// What the ground squares are written with: the preset's material, or the map's own blend.
    pub material: String,
}

impl<'a> Spec<'a> {
    pub fn of(r: &NewMapReq) -> Result<Spec<'static>, String> {
        let size = pick(&SIZES, r.size.as_deref(), |s| s.key, "size")?;
        let ground = pick(&GROUNDS, r.ground.as_deref(), |g| g.key, "ground")?;
        let time = pick(&TIMES, r.time.as_deref(), |t| t.key, "time")?;
        let name = if r.name.trim().is_empty() { "Новая карта".to_string() } else { r.name.trim().to_string() };
        let material = if ground.own.is_some() { own_material(&name, ground.key) } else { ground.material.to_string() };
        Ok(Spec { size, ground, time, name, material })
    }

    pub fn tiles(&self) -> usize {
        let n = (self.size.side / TILE).ceil() as usize;
        n * n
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
    let h = spec.size.side / 2.0;
    if h + WALL > ENGINE_LIMIT {
        return Err("карта больше предела движка".into());
    }
    let mut ids = Ids(1);
    let mut world = String::new();
    // ground: squares of TILE, corners shared exactly, so neighbouring displacements stitch
    let n = (spec.size.side / TILE).ceil() as usize;
    let cut = |i: usize| -h + spec.size.side * i as f64 / n as f64;
    for i in 0..n {
        for j in 0..n {
            let sid = ids.next();
            let sides = ids.six();
            let t = crate::water::box_text(sid, &sides, [cut(i), cut(j), -GROUND_DEPTH], [cut(i + 1), cut(j + 1), 0.0], &spec.material, nl);
            let d = crate::disp_make::with_disp_rows(&t, 0, POWER, None)?;
            world.push_str(&if spec.ground.alpha != 0.0 { crate::disp_make::set_alphas(&d, spec.ground.alpha) } else { d });
        }
    }
    let (lo, hi) = ([-h, -h, -GROUND_DEPTH], [h, h, spec.size.sky]);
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
    let above = format!("0 0 {}", (spec.size.sky * 0.5).round());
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
        ("origin", format!("-64 0 {}", (spec.size.sky * 0.5).round())),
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
        ("origin", format!("-128 0 {}", (spec.size.sky * 0.5).round())),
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
        ("origin", format!("64 0 {}", (spec.size.sky * 0.5).round())),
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
fn write_own(folder: &Path, spec: &Spec) -> Result<(), String> {
    let Some(own) = &spec.ground.own else { return Ok(()) };
    let root = folder.join("content");
    let rel = format!("materials/{}.vmt", spec.material);
    let file = root.join(&rel);
    if let Some(d) = file.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("не создать папку {}: {e}", d.display()))?;
    }
    crate::doc::write_atomic(&file, &own.vmt(), None)?;
    crate::content::set_title(&root, &rel, spec.ground.label);
    Ok(())
}

/// Writes the map and its project; the caller opens it.
pub fn make(r: &NewMapReq) -> Result<(PathBuf, Value), String> {
    let spec = Spec::of(r)?;
    let dir = r.dir.clone().unwrap_or_else(maps_dir);
    let name = spec.name.clone();
    let path = target(&dir, &name);
    let info = json!({
        "path": path.display().to_string(), "size": spec.size.key, "side": spec.size.side, "sky": spec.size.sky,
        "ground": spec.ground.key, "material": spec.material, "own_material": spec.ground.own.is_some(), "time": spec.time.key,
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
    write_own(folder, &spec)?;
    // the first view: from above a corner, the whole ground in sight
    let h = spec.size.side / 2.0;
    let view = ([(-h * 0.62) as f32, (-h * 0.62) as f32, (h * 0.42).min(spec.size.sky * 0.8) as f32], [28.0, 45.0]);
    super::recent::touch(super::recent::Entry {
        path: path.clone(),
        opened: super::time::unix(std::time::SystemTime::now()),
        bytes: text.len() as u64,
        mode: super::MapMode::Plain.code().into(),
        view: Some(view),
        ..Default::default()
    });
    crate::wlog!("новая карта {}: {} × {}, {}, {}", path.display(), spec.size.side, spec.size.side, spec.ground.label, spec.time.label);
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
            let v = own.vmt();
            assert!(v.starts_with("\"WorldVertexTransition\""));
            assert!(v.contains(&format!("\"$basetexture2\" \"{}\"", own.ground)) && v.contains(&format!("\"$basetexture\" \"{}\"", own.path)));
            // only the game's own textures: nothing to ship but this file
            assert!(own.ground.starts_with("nature/") && own.path.starts_with("nature/"));
            let spec = Spec::of(&NewMapReq { name: "Зима у реки".into(), ground: Some(g.key.into()), ..Default::default() }).unwrap();
            assert_eq!(spec.material, format!("rh_zima_u_reki/ground_{}", g.key));
            let folder = std::env::temp_dir().join(format!("nm_own_{}_{}", g.key, std::process::id()));
            let _ = std::fs::remove_dir_all(&folder);
            write_own(&folder, &spec).unwrap();
            let file = folder.join(format!("content/materials/rh_zima_u_reki/ground_{}.vmt", g.key));
            assert_eq!(std::fs::read_to_string(&file).unwrap(), v);
            let names = std::fs::read_to_string(folder.join("content/names.json")).unwrap();
            assert!(names.contains(g.label), "{names}");
            assert!(vmf_text(&spec).unwrap().contains(&format!("\"material\" \"rh_zima_u_reki/ground_{}\"", g.key)));
            let _ = std::fs::remove_dir_all(&folder);
        }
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
}

