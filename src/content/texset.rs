//! Recognising a set of texture maps (colour, normal, roughness, AO, height, metalness, ARM) from one
//! picture path or a folder, using Poly Haven, ambientCG and short name endings.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::import;

/// Role of one picture in a texture set.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MapKind {
    Color,
    Normal,
    Roughness,
    Ao,
    Height,
    Metal,
    /// Poly Haven packed map: ambient occlusion in R, roughness in G, metalness in B.
    Arm,
}

/// Pictures found together as one texture set.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TexSet {
    /// Common stem without the map-kind ending or resolution token.
    pub base: String,
    pub color: Option<PathBuf>,
    pub normal: Option<PathBuf>,
    /// True when the chosen normal map is OpenGL (Y up, green channel must be flipped for DirectX / Source).
    pub normal_gl: bool,
    pub roughness: Option<PathBuf>,
    pub ao: Option<PathBuf>,
    pub height: Option<PathBuf>,
    pub metal: Option<PathBuf>,
    pub arm: Option<PathBuf>,
}

impl TexSet {
    /// True when at least one map beside the colour picture was found.
    pub fn has_extra(&self) -> bool {
        self.normal.is_some()
            || self.roughness.is_some()
            || self.ao.is_some()
            || self.height.is_some()
            || self.metal.is_some()
            || self.arm.is_some()
    }

    pub fn get(&self, kind: MapKind) -> Option<&PathBuf> {
        match kind {
            MapKind::Color => self.color.as_ref(),
            MapKind::Normal => self.normal.as_ref(),
            MapKind::Roughness => self.roughness.as_ref(),
            MapKind::Ao => self.ao.as_ref(),
            MapKind::Height => self.height.as_ref(),
            MapKind::Metal => self.metal.as_ref(),
            MapKind::Arm => self.arm.as_ref(),
        }
    }

    /// Extra maps beside the colour picture for [`import::MaterialJob`]; None when only a colour picture exists.
    pub fn to_maps(&self) -> Option<import::TexMaps> {
        self.has_extra().then(|| import::TexMaps {
            normal: self.normal.clone(),
            roughness: self.roughness.clone(),
            ao: self.ao.clone(),
            height: self.height.clone(),
            metal: self.metal.clone(),
            arm: self.arm.clone(),
            normal_gl: self.normal_gl,
        })
    }

    fn count(&self) -> usize {
        [
            self.color.is_some(),
            self.normal.is_some(),
            self.roughness.is_some(),
            self.ao.is_some(),
            self.height.is_some(),
            self.metal.is_some(),
            self.arm.is_some(),
        ]
        .into_iter()
        .filter(|b| *b)
        .count()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Parsed {
    base: String,
    kind: MapKind,
    normal_gl: bool,
    explicit_kind: bool,
}

fn is_resolution(tok: &str) -> bool {
    matches!(tok, "1k" | "2k" | "4k" | "8k")
}

fn is_readable_image(p: &Path) -> bool {
    p.is_file() && import::IMAGE_EXT.contains(&import::ext_of(p).as_str())
}

/// Splits a file stem into its common base name and map kind. Resolution tokens (1k..8k) anywhere after the
/// first token are ignored so files of different resolutions still group together.
fn parse_stem(stem: &str) -> Parsed {
    let raw: Vec<String> = stem
        .split(|c: char| matches!(c, '_' | '-' | ' '))
        .filter(|s| !s.is_empty())
        .map(|s| s.to_ascii_lowercase())
        .collect();
    if raw.is_empty() {
        return Parsed { base: String::new(), kind: MapKind::Color, normal_gl: false, explicit_kind: false };
    }
    let mut toks = Vec::with_capacity(raw.len());
    for (i, t) in raw.into_iter().enumerate() {
        if i > 0 && is_resolution(&t) {
            continue;
        }
        toks.push(t);
    }
    let n = toks.len();
    let (kind, normal_gl, explicit_kind, take) = if n >= 2 {
        match (toks[n - 2].as_str(), toks[n - 1].as_str()) {
            ("nor" | "normal" | "n", "dx" | "directx") | ("dx" | "directx", "nor" | "normal" | "n") => (MapKind::Normal, false, true, 2),
            ("nor" | "normal" | "n", "gl" | "opengl") | ("gl" | "opengl", "nor" | "normal" | "n") => (MapKind::Normal, true, true, 2),
            ("base", "color") => (MapKind::Color, false, true, 2),
            ("ambient", "occlusion") => (MapKind::Ao, false, true, 2),
            _ => match_last(&toks),
        }
    } else {
        match_last(&toks)
    };
    let base = toks[..n - take].join("_");
    Parsed { base, kind, normal_gl, explicit_kind }
}

fn match_last(toks: &[String]) -> (MapKind, bool, bool, usize) {
    let n = toks.len();
    let last = toks[n - 1].as_str();
    let rest_has_gl = toks[..n - 1].iter().any(|t| t == "gl" || t == "opengl");
    match last {
        "diff" | "diffuse" | "col" | "color" | "albedo" | "basecolor" => (MapKind::Color, false, true, 1),
        "d" if n >= 2 => (MapKind::Color, false, true, 1),
        "normaldx" | "nordx" | "normaldirectx" | "nordirectx" => (MapKind::Normal, false, true, 1),
        "normalgl" | "norgl" | "normalopengl" | "noropengl" => (MapKind::Normal, true, true, 1),
        "nor" | "normal" => (MapKind::Normal, rest_has_gl, true, 1),
        "n" if n >= 2 => (MapKind::Normal, rest_has_gl, true, 1),
        "rough" | "roughness" => (MapKind::Roughness, false, true, 1),
        "r" if n >= 2 => (MapKind::Roughness, false, true, 1),
        "ao" | "ambientocclusion" => (MapKind::Ao, false, true, 1),
        "disp" | "height" | "displacement" => (MapKind::Height, false, true, 1),
        "h" if n >= 2 => (MapKind::Height, false, true, 1),
        "metal" | "metallic" | "metalness" => (MapKind::Metal, false, true, 1),
        "m" if n >= 2 => (MapKind::Metal, false, true, 1),
        "arm" => (MapKind::Arm, false, true, 1),
        _ => (MapKind::Color, false, false, 0),
    }
}

fn parse_path(p: &Path) -> Parsed {
    let stem = p.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    parse_stem(&stem)
}

#[derive(Default)]
struct Builder {
    set: TexSet,
    color_explicit: bool,
    color_locked: bool,
}

impl Builder {
    fn new(base: String) -> Self {
        Self { set: TexSet { base, ..Default::default() }, color_explicit: false, color_locked: false }
    }

    fn insert(&mut self, path: PathBuf, parsed: &Parsed, picked: bool) {
        match parsed.kind {
            MapKind::Color => {
                if picked {
                    self.set.color = Some(path);
                    self.color_explicit = parsed.explicit_kind;
                    self.color_locked = true;
                } else if self.set.color.is_none() || (!self.color_locked && !self.color_explicit && parsed.explicit_kind) {
                    self.set.color = Some(path);
                    self.color_explicit = parsed.explicit_kind;
                }
            }
            MapKind::Normal => {
                // DirectX is Source's native normal format: prefer it over OpenGL when both exist.
                if self.set.normal.is_none() || (self.set.normal_gl && !parsed.normal_gl) {
                    self.set.normal = Some(path);
                    self.set.normal_gl = parsed.normal_gl;
                }
            }
            MapKind::Roughness => {
                if picked || self.set.roughness.is_none() {
                    self.set.roughness = Some(path);
                }
            }
            MapKind::Ao => {
                if picked || self.set.ao.is_none() {
                    self.set.ao = Some(path);
                }
            }
            MapKind::Height => {
                if picked || self.set.height.is_none() {
                    self.set.height = Some(path);
                }
            }
            MapKind::Metal => {
                if picked || self.set.metal.is_none() {
                    self.set.metal = Some(path);
                }
            }
            MapKind::Arm => {
                if picked || self.set.arm.is_none() {
                    self.set.arm = Some(path);
                }
            }
        }
    }
}

fn dir_images(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| is_readable_image(p))
        .collect();
    files.sort();
    files
}

/// True when a file name marks an OpenGL normal map (Y up, green channel must be flipped for Source).
pub fn is_normal_gl(path: &Path) -> bool {
    let p = parse_path(path);
    if p.kind == MapKind::Normal {
        return p.normal_gl;
    }
    let stem = path.file_stem().map(|s| s.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    stem.split(|c: char| matches!(c, '_' | '-' | ' ')).any(|t| matches!(t, "gl" | "opengl"))
}

/// Groups dropped or picked picture paths into cards, running [`discover`] for each set so dropping several maps
/// of one set (or a whole folder of sets) produces one card per set rather than one per map.
/// Each input is `(path, from_dir)` where `from_dir` is true when `path` came from a dropped folder.
/// Returns `(colour_image, extra_maps, optional_base_title)`.
pub fn collect_cards(images: &[(PathBuf, bool)]) -> Vec<(PathBuf, Option<import::TexMaps>, Option<String>)> {
    let mut out = Vec::new();
    let mut seen_sets: std::collections::BTreeSet<(PathBuf, String)> = std::collections::BTreeSet::new();
    // All colour-kind images present in this drop by (dir, base)
    let mut drop_colors: std::collections::BTreeSet<(PathBuf, String)> = std::collections::BTreeSet::new();
    for (p, _) in images {
        if is_readable_image(p) {
            let parsed = parse_path(p);
            if parsed.kind == MapKind::Color {
                let dir = p.parent().map(Path::to_path_buf).unwrap_or_default();
                drop_colors.insert((dir, parsed.base));
            }
        }
    }
    for (p, from_dir) in images {
        if !is_readable_image(p) {
            out.push((p.clone(), None, None));
            continue;
        }
        let parsed = parse_path(p);
        let dir = p.parent().map(Path::to_path_buf).unwrap_or_default();
        if parsed.kind != MapKind::Color {
            let s = discover(p);
            // A non-colour map whose colour is in the drop or lies beside it never gets a card of its own;
            // inside a dropped folder only sets with a colour map produce cards.
            if *from_dir || s.color.is_some() || drop_colors.contains(&(dir, parsed.base)) {
                continue;
            }
            out.push((p.clone(), None, None));
            continue;
        }
        let s = discover(p);
        if s.has_extra() || parsed.explicit_kind {
            if !seen_sets.insert((dir, parsed.base.clone())) {
                continue;
            }
        }
        let title = (s.has_extra() && !s.base.is_empty()).then(|| s.base.replace('_', " "));
        let color = s.color.clone().unwrap_or_else(|| p.clone());
        out.push((color, s.to_maps(), title));
    }
    out
}

/// Finds a texture set from one picture path (scanning its folder for sibling maps under the same base name)
/// or from a folder (picking the fullest set inside it). Files in unreadable formats such as `.exr` and `.hdr`
/// are skipped.
pub fn discover(path: &Path) -> TexSet {
    if path.is_dir() {
        let mut by_base: BTreeMap<String, Builder> = BTreeMap::new();
        for f in dir_images(path) {
            let parsed = parse_path(&f);
            by_base.entry(parsed.base.clone()).or_insert_with(|| Builder::new(parsed.base.clone())).insert(f, &parsed, false);
        }
        return by_base
            .into_values()
            .map(|b| b.set)
            .max_by(|a, b| a.color.is_some().cmp(&b.color.is_some()).then_with(|| a.count().cmp(&b.count())).then_with(|| b.base.cmp(&a.base)))
            .unwrap_or_default();
    }
    if !is_readable_image(path) {
        return TexSet::default();
    }
    let picked = parse_path(path);
    let mut b = Builder::new(picked.base.clone());
    b.insert(path.to_path_buf(), &picked, true);
    if let Some(dir) = path.parent() {
        for f in dir_images(dir) {
            if f == path {
                continue;
            }
            let parsed = parse_path(&f);
            if parsed.base == picked.base {
                b.insert(f, &parsed, false);
            }
        }
    }
    b.set
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rh_texset_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn touch(dir: &Path, name: &str) -> PathBuf {
        let p = dir.join(name);
        std::fs::write(&p, b"x").unwrap();
        p
    }

    #[test]
    fn poly_haven_names_group_into_one_set_and_skip_exr() {
        let d = tmp("polyhaven");
        let diff = touch(&d, "rock_wall_diff_1k.png");
        let nor = touch(&d, "rock_wall_nor_gl_1k.png");
        let arm = touch(&d, "rock_wall_arm_1k.png");
        let disp = touch(&d, "rock_wall_disp_1k.png");
        // unreadable HDR/EXR variants beside the PNGs are skipped
        touch(&d, "rock_wall_nor_dx_1k.exr");
        touch(&d, "rock_wall_diff_1k.hdr");

        let s = discover(&diff);
        assert_eq!(s.base, "rock_wall");
        assert_eq!(s.color.as_ref(), Some(&diff));
        assert_eq!(s.normal.as_ref(), Some(&nor));
        assert!(s.normal_gl);
        assert_eq!(s.arm.as_ref(), Some(&arm));
        assert_eq!(s.height.as_ref(), Some(&disp));
        assert!(s.roughness.is_none() && s.ao.is_none() && s.metal.is_none());

        // passing the folder gives the same set
        assert_eq!(discover(&d), s);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn ambientcg_names_prefer_directx_normal_over_opengl() {
        let d = tmp("ambientcg");
        let col = touch(&d, "Bricks076_1K-PNG_Color.png");
        let ngl = touch(&d, "Bricks076_1K-PNG_NormalGL.png");
        let ndx = touch(&d, "Bricks076_1K-PNG_NormalDX.png");
        let rgh = touch(&d, "Bricks076_1K-PNG_Roughness.png");
        let ao = touch(&d, "Bricks076_1K-PNG_AmbientOcclusion.png");
        let disp = touch(&d, "Bricks076_1K-PNG_Displacement.png");
        let met = touch(&d, "Bricks076_1K-PNG_Metalness.png");

        let s = discover(&col);
        assert_eq!(s.color.as_ref(), Some(&col));
        assert_eq!(s.normal.as_ref(), Some(&ndx));
        assert!(!s.normal_gl);
        assert_eq!(s.roughness.as_ref(), Some(&rgh));
        assert_eq!(s.ao.as_ref(), Some(&ao));
        assert_eq!(s.height.as_ref(), Some(&disp));
        assert_eq!(s.metal.as_ref(), Some(&met));

        // even when the GL normal itself was picked, the sibling DX normal wins
        let from_gl = discover(&ngl);
        assert_eq!(from_gl.normal.as_ref(), Some(&ndx));
        assert!(!from_gl.normal_gl);
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn own_short_names_and_unmarked_normal_default_to_directx() {
        let d = tmp("short");
        let col = touch(&d, "plaster_d.png");
        let nor = touch(&d, "plaster_n.png");
        let rgh = touch(&d, "plaster_r.png");
        let ao = touch(&d, "plaster_ao.png");
        let hgt = touch(&d, "plaster_h.png");
        let met = touch(&d, "plaster_m.png");

        let s = discover(&col);
        assert_eq!(s.base, "plaster");
        assert_eq!(s.color.as_ref(), Some(&col));
        assert_eq!(s.normal.as_ref(), Some(&nor));
        assert!(!s.normal_gl);
        assert_eq!(s.roughness.as_ref(), Some(&rgh));
        assert_eq!(s.ao.as_ref(), Some(&ao));
        assert_eq!(s.height.as_ref(), Some(&hgt));
        assert_eq!(s.metal.as_ref(), Some(&met));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn lone_picture_is_colour_and_two_sets_in_one_folder_stay_separate() {
        let d = tmp("two");
        let lone = touch(&d, "plain_photo.jpg");
        let s_lone = discover(&lone);
        assert_eq!(s_lone.color.as_ref(), Some(&lone));
        assert!(!s_lone.has_extra());

        let a_col = touch(&d, "stone_color_2k.png");
        let a_nor = touch(&d, "stone_normal_2k.png");
        let b_col = touch(&d, "wood_albedo_4k.png");
        let b_nor = touch(&d, "wood_normal_opengl_4k.png");
        let b_rgh = touch(&d, "wood_rough_4k.png");

        let sa = discover(&a_col);
        assert_eq!(sa.color.as_ref(), Some(&a_col));
        assert_eq!(sa.normal.as_ref(), Some(&a_nor));
        assert!(!sa.normal_gl);
        assert!(sa.roughness.is_none());

        let sb = discover(&b_col);
        assert_eq!(sb.color.as_ref(), Some(&b_col));
        assert_eq!(sb.normal.as_ref(), Some(&b_nor));
        assert!(sb.normal_gl);
        assert_eq!(sb.roughness.as_ref(), Some(&b_rgh));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn dropping_a_set_or_folder_makes_one_card_per_set() {
        let d = tmp("collect");
        let a_col = touch(&d, "brick_diff.png");
        let a_nor = touch(&d, "brick_nor_gl.png");
        let a_rgh = touch(&d, "brick_rough.png");
        let b_col = touch(&d, "metal_Color.png");
        let b_nor = touch(&d, "metal_NormalDX.png");
        let orphan_nor = touch(&d, "stray_NormalDX.png");

        // Dropping all files of one set makes one card
        let got = collect_cards(&[(a_col.clone(), false), (a_nor.clone(), false), (a_rgh.clone(), false)]);
        assert_eq!(got.len(), 1);
        assert_eq!(got[0].0, a_col);
        assert_eq!(got[0].2.as_deref(), Some("brick"));
        let maps = got[0].1.as_ref().unwrap();
        assert_eq!(maps.normal.as_ref(), Some(&a_nor));
        assert!(maps.normal_gl);
        assert_eq!(maps.roughness.as_ref(), Some(&a_rgh));

        // Dropping only a non-colour map whose colour lies beside it makes no card
        assert!(collect_cards(&[(a_nor.clone(), false)]).is_empty());

        // Dropping a folder makes one card per set with a colour map (orphan normal skipped)
        let dir_files: Vec<(PathBuf, bool)> = vec![a_col.clone(), a_nor, a_rgh, b_col.clone(), b_nor.clone(), orphan_nor]
            .into_iter()
            .map(|p| (p, true))
            .collect();
        let from_dir = collect_cards(&dir_files);
        assert_eq!(from_dir.len(), 2);
        assert_eq!(from_dir[0].0, a_col);
        assert_eq!(from_dir[1].0, b_col);
        assert_eq!(from_dir[1].1.as_ref().and_then(|m| m.normal.as_ref()), Some(&b_nor));
        assert!(!from_dir[1].1.as_ref().unwrap().normal_gl);
        let _ = std::fs::remove_dir_all(d);
    }
}
