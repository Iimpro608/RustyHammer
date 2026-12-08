//! «Материалы модели»: a placed model with some of its textures swapped for other materials.
//!
//! In the map file a swap is a key of the prop, one per texture: `"rh_mat3" "metal_barrel01>brick/brickwall001"` —
//! the index in the model's texture table, the texture's name as the MDL had it when the swap was made (so a model
//! changed since then is caught rather than painted wrong), and the material, a path under materials/. The prop's
//! own `model` stays the original, so any other editor opens the map as it was.
//!
//! A build gives such a prop a copy of its model whose first `$cdmaterials` folder is a folder of its own, holding a
//! material under the swapped texture's name. The engine takes the first folder that has a texture's material, so
//! the swapped ones come from there and the rest as before. Only the folder list of the MDL changes: VVD, VTX and
//! PHY share its checksum and are copied as they are.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::doc::Ent;
use crate::vfs::{Vfs, normalize, safe_rel};

pub const KEY: &str = "rh_mat";
/// Where the copies and their materials go, under models/ and materials/models/.
pub const DIR: &str = "models/rh_slots";
/// Dedicated namespace under `materials/models/rh_slots/` for generated `PBR_Model` DX12 companions.
/// Kept disjoint from per-copy `<stem>_<12hex>/` folders so a companion never collides with any
/// model texture slot (such as `foo_pbr` or an alias basename) and stays short for Windows staging.
const DX12_DIR: &str = "models/rh_slots/_dx12";

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Swap {
    pub index: usize,
    /// The texture's name in the MDL, lower case with forward slashes.
    pub orig: String,
    /// The material put in its place, under materials/, no extension.
    pub mat: String,
}

pub fn key(index: usize) -> String {
    format!("{KEY}{index}")
}

pub fn value(orig: &str, mat: &str) -> String {
    format!("{}>{}", normalize(orig), mat)
}

/// The index of a swap key, `rh_mat<k>`.
pub fn index_of(k: &str) -> Option<usize> {
    let d = k.get(..KEY.len()).filter(|p| p.eq_ignore_ascii_case(KEY)).map(|_| &k[KEY.len()..])?;
    if d.is_empty() || d.len() > 4 || !d.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    d.parse().ok()
}

/// A material name as a swap may hold it: under materials/, no extension, lower case, a plain relative path. None
/// for anything else (a path out of the folder, a name with quotes or the separator of the value).
pub fn clean_material(m: &str) -> Option<String> {
    let n = normalize(m.trim());
    let n = n.strip_prefix("materials/").unwrap_or(&n);
    let n = n.strip_suffix(".vmt").unwrap_or(n);
    (n.len() <= 200 && safe_rel(n) && !n.contains(['>', '"', '{', '}'])).then(|| n.to_string())
}

/// The swaps of a prop, by texture index; keys that do not read as one are left out.
pub fn swaps(e: &Ent) -> Vec<Swap> {
    let mut out: BTreeMap<usize, Swap> = BTreeMap::new();
    for (k, v) in &e.kv {
        let Some(index) = index_of(k) else { continue };
        let Some((orig, mat)) = v.split_once('>') else { continue };
        let (Some(mat), orig) = (clean_material(mat), normalize(orig.trim())) else { continue };
        if orig.is_empty() {
            continue;
        }
        // the engine keeps the last of keys written twice
        out.insert(index, Swap { index, orig, mat });
    }
    out.into_values().collect()
}

/// The swap keys of a prop, as written.
pub fn keys_of(e: &Ent) -> Vec<String> {
    e.kv.iter().filter(|(k, _)| index_of(k).is_some()).map(|(k, _)| k.clone()).collect()
}

/// What a swap meets in the model it is drawn on: its index must still name the texture it was made for.
pub fn fits(s: &Swap, textures: &[(String, String)]) -> bool {
    textures.get(s.index).is_some_and(|(n, _)| normalize(n) == s.orig)
}

fn fnv(s: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// The copy of `model` with `swaps`: its path (models/…mdl) and its material folder (under materials/, ending in
/// a slash). The same model with the same swaps always gets the same copy, so props alike share one.
pub fn copy_name(model: &str, swaps: &[Swap]) -> (String, String) {
    let m = normalize(model);
    let mut key = m.clone();
    for s in swaps {
        key.push_str(&format!("|{}={}>{}", s.index, s.orig, s.mat));
    }
    let stem: String = m.rsplit('/').next().unwrap_or(&m).trim_end_matches(".mdl").chars().filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-').take(40).collect();
    let stem = if stem.is_empty() { "model".to_string() } else { stem };
    let name = format!("{stem}_{:012x}", fnv(&key) & 0xffff_ffff_ffff);
    (format!("{DIR}/{name}.mdl"), format!("{DIR}/{name}/"))
}

fn i32_at(b: &[u8], at: usize) -> Option<i32> {
    Some(i32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

fn put(b: &mut [u8], at: usize, v: i32) {
    b[at..at + 4].copy_from_slice(&v.to_le_bytes());
}

/// studiohdr_t: length at 76, texture count and offset at 204/208, $cdmaterials count and offset at 212/216.
const LENGTH: usize = 76;
const CD_COUNT: usize = 212;
const CD_INDEX: usize = 216;

/// `mdl` with `dir` put first among its `$cdmaterials` folders. The old list and the folder's name go to the end
/// of the file (the old strings stay where they were), and the header gets the new count, offset and length.
pub fn first_dir(mdl: &[u8], dir: &str) -> Result<Vec<u8>, String> {
    if mdl.get(0..4) != Some(b"IDST") {
        return Err("это не модель Source".into());
    }
    let version = i32_at(mdl, 4).unwrap_or(0);
    if !(44..=49).contains(&version) {
        return Err(format!("модель версии {version}, а редактор знает 44–49"));
    }
    if i32_at(mdl, LENGTH).and_then(|l| usize::try_from(l).ok()) != Some(mdl.len()) {
        return Err("длина модели в её заголовке не сходится с файлом".into());
    }
    if !dir.is_ascii() || dir.contains('\0') || dir.is_empty() {
        return Err("папка материалов с недопустимым именем".into());
    }
    let (nc, ci) = (i32_at(mdl, CD_COUNT).unwrap_or(-1), i32_at(mdl, CD_INDEX).unwrap_or(-1));
    let (Ok(nc), Ok(ci)) = (usize::try_from(nc), usize::try_from(ci)) else { return Err("у модели испорчен список папок материалов".into()) };
    if nc > 64 || (nc > 0 && ci.checked_add(nc * 4).is_none_or(|end| end > mdl.len())) {
        return Err("у модели испорчен список папок материалов".into());
    }
    let old: Vec<i32> = (0..nc).map(|k| i32_at(mdl, ci + k * 4).unwrap_or(0)).collect();
    if old.iter().any(|o| usize::try_from(*o).map_or(true, |o| o >= mdl.len())) {
        return Err("у модели испорчен список папок материалов".into());
    }
    let mut b = mdl.to_vec();
    let pad = |b: &mut Vec<u8>| {
        while b.len() % 4 != 0 {
            b.push(0);
        }
    };
    pad(&mut b);
    let arr = b.len();
    let s = arr + (nc + 1) * 4;
    b.resize(s, 0);
    b.extend_from_slice(dir.as_bytes());
    b.push(0);
    pad(&mut b);
    if b.len() > i32::MAX as usize {
        return Err("модель слишком велика".into());
    }
    put(&mut b, arr, s as i32);
    for (k, o) in old.iter().enumerate() {
        put(&mut b, arr + 4 + k * 4, *o);
    }
    put(&mut b, CD_COUNT, nc as i32 + 1);
    put(&mut b, CD_INDEX, arr as i32);
    let len = b.len() as i32;
    put(&mut b, LENGTH, len);
    Ok(b)
}

/// Shaders made for brushes: on a model they want a lightmap the model does not have and draw wrong.
pub fn brush_shader(shader: &str) -> bool {
    let s = shader.to_ascii_lowercase();
    s.starts_with("lightmapped")
        || s.starts_with("worldvertextransition")
        || s == "worldtwotextureblend"
        || s == "lightmappedreflective"
        || s == "pbr_brush"
}

/// Materials that never go on a model: water, the sky, see-through glass that bends the view, the tool textures.
pub fn refused(name: &str, shader: &str) -> Option<&'static str> {
    let s = shader.to_ascii_lowercase();
    if name.starts_with("tools/") {
        Some("это служебная текстура, на модели её не видно")
    } else if s == "water" {
        Some("это вода, на модель она не ложится")
    } else if s == "sky" || name.starts_with("skybox/") {
        Some("это небо, на модель оно не ложится")
    } else if s.contains("refract") {
        Some("это стекло с преломлением, на модели оно не работает")
    } else {
        None
    }
}

/// Parameters a brush material keeps when it is made over for a model; the rest are about lightmaps and blending
/// of brushes.
const KEEP: &[&str] = &[
    "$basetexture", "$basetexturetransform", "$bumpmap", "$bumptransform", "$surfaceprop", "$alphatest", "$alphatestreference", "$translucent", "$additive", "$alpha",
    "$nocull", "$envmap", "$envmapmask", "$envmaptint", "$envmapcontrast", "$envmapsaturation", "$basealphaenvmapmask", "$normalmapalphaenvmapmask", "$selfillum",
    "$selfillumtint", "$detail", "$detailscale", "$detailblendmode", "$detailblendfactor", "$nodecal", "$color",
];

fn is_true(v: Option<&str>) -> bool {
    match v {
        Some(s) => {
            let s = s.trim();
            s == "1" || s.eq_ignore_ascii_case("true") || s.parse::<f32>().map(|f| f != 0.0).unwrap_or(false)
        }
        None => false,
    }
}

fn is_translucent_alpha(v: Option<&str>) -> bool {
    let Some(s) = v.map(str::trim).filter(|s| !s.is_empty()) else {
        return false;
    };
    s.parse::<f32>().map_or(true, |a| !a.is_finite() || a < 1.0)
}

fn clean_vmt_val(v: &str) -> Option<&str> {
    let t = v.trim();
    (!t.is_empty() && !t.chars().any(|c| c == '"' || c.is_control())).then_some(t)
}

fn has_nonempty<'a>(get: impl Fn(&str) -> Option<&'a str>, keys: &[&str]) -> bool {
    keys.iter().any(|k| get(k).is_some_and(|v| !v.trim().is_empty()))
}

/// Builds a validated `PBR_Model` companion VMT for a single-layer lit brush material that already
/// has a verified DX12 PBR companion (or is itself a single-layer `PBR_Brush`). Fails closed (`None`)
/// on missing/unsafe VTFs, two-layer blends, alpha-blended/additive/refractive surfaces, cycles,
/// broken patches, or unsupported companion shaders so the ordinary converted `VertexLitGeneric`
/// stays intact without any dangling `$fallbackmaterial`.
///
/// Any retained normal/height map VTF (preferring `$bumpmap`, then deprecated `$normaltexture`, then
/// `$normalmap`) is emitted via modern `$bumpmap`. Already-authored enabled `$parallax` and finite
/// `$parallaxdepth` / `$parallaxcenter` scalars are preserved only when that single-layer normal/height
/// VTF is retained and valid; parallax is never invented when unauthored or without a valid normal map.
fn build_dx12_pbr_model(vfs: &Vfs, mat: &str, base_params: &[(String, String)]) -> Option<Vec<u8>> {
    let base_get = |k: &str| {
        base_params
            .iter()
            .rev()
            .find(|(a, _)| a.as_str() == k)
            .map(|(_, v)| v.as_str())
    };
    const BASE_MULTI_KEYS: &[&str] = &[
        "$basetexture2",
        "$basetexture3",
        "$basetexture4",
        "$blendmodulatetexture",
    ];
    if has_nonempty(&base_get, BASE_MULTI_KEYS)
        || is_true(base_get("$translucent"))
        || is_true(base_get("$additive"))
        || is_translucent_alpha(base_get("$alpha"))
        || has_nonempty(&base_get, &["$refractamount", "$refracttint"])
    {
        return None;
    }

    let raw = crate::material::load_dx12_companion(vfs, mat)?;
    let single_lit_brush = raw.base_shader == "lightmappedgeneric"
        || raw.base_shader.starts_with("lightmappedgeneric_")
        || raw.base_shader == "pbr_brush";
    if !single_lit_brush {
        return None;
    }

    let get = |k: &str| {
        raw.params
            .iter()
            .rev()
            .find(|n| n.key.eq_ignore_ascii_case(k))
            .and_then(|n| n.str())
    };
    const COMP_MULTI_KEYS: &[&str] = &[
        "$basetexture2",
        "$basetexture3",
        "$basetexture4",
        "$bumpmap2",
        "$bumpmap3",
        "$bumpmap4",
        "$mraotexture2",
        "$mraotexture3",
        "$mraotexture4",
        "$blendmodulatetexture",
    ];
    if has_nonempty(&get, COMP_MULTI_KEYS)
        || is_true(get("$translucent"))
        || is_true(get("$additive"))
        || is_translucent_alpha(get("$alpha"))
        || has_nonempty(&get, &["$refractamount", "$refracttint"])
    {
        return None;
    }

    let base_rel = crate::material::safe_rel_ref(get("$basetexture")?, ".vtf")?;
    if base_rel == "_rt_camera"
        || base_rel == "engine/camerarendertarget"
        || !vfs.exists(&format!("materials/{base_rel}.vtf"))
    {
        return None;
    }

    let raw_xf = get("$basetexturetransform").and_then(clean_vmt_val);
    let parsed_xf = raw_xf.and_then(crate::material::parse_transform);
    let base_xf = parsed_xf.and(raw_xf);

    let proxies = raw
        .params
        .iter()
        .rev()
        .find(|n| n.key.eq_ignore_ascii_case("proxies"));
    let ssbump = is_true(get("$ssbump"));
    let bump_mismatch = crate::material::transform_differs(get("$bumptransform"), parsed_xf)
        || crate::material::nonzero_frame(get("$bumpframe"), proxies, "$bumpframe");
    let raw_norm = get("$bumpmap")
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or_else(|| get("$normaltexture").map(str::trim).filter(|s| !s.is_empty()))
        .or_else(|| get("$normalmap").map(str::trim).filter(|s| !s.is_empty()));
    let normal = if !ssbump && !bump_mismatch {
        match raw_norm {
            Some(v) => {
                let rel = crate::material::safe_rel_ref(v, ".vtf")?;
                if !vfs.exists(&format!("materials/{rel}.vtf")) {
                    return None;
                }
                Some(rel)
            }
            None => None,
        }
    } else {
        None
    };

    let parallax = normal.is_some()
        && get("$parallax").is_some_and(|v| {
            let s = v.trim();
            s == "1"
                || s.eq_ignore_ascii_case("true")
                || s.parse::<f32>().is_ok_and(|f| f.is_finite() && f != 0.0)
        });
    let parallax_depth = if parallax {
        get("$parallaxdepth")
            .and_then(clean_vmt_val)
            .filter(|v| v.parse::<f32>().is_ok_and(|f| f.is_finite()))
    } else {
        None
    };
    let parallax_center = if parallax {
        get("$parallaxcenter")
            .and_then(clean_vmt_val)
            .filter(|v| v.parse::<f32>().is_ok_and(|f| f.is_finite()))
    } else {
        None
    };

    let mrao = match get("$mraotexture").map(str::trim).filter(|s| !s.is_empty()) {
        Some(v) => {
            let rel = crate::material::safe_rel_ref(v, ".vtf")?;
            if rel.eq_ignore_ascii_case(crate::material::DEFAULT_MRAO) {
                Some(crate::material::DEFAULT_MRAO.to_string())
            } else {
                if !vfs.exists(&format!("materials/{rel}.vtf")) {
                    return None;
                }
                Some(rel)
            }
        }
        None => None,
    };

    let envmap = get("$envmap").and_then(clean_vmt_val).and_then(|v| {
        if v.eq_ignore_ascii_case("env_cubemap") {
            Some("env_cubemap".to_string())
        } else {
            let rel = crate::material::safe_rel_ref(v, ".vtf")?;
            vfs.exists(&format!("materials/{rel}.vtf")).then_some(rel)
        }
    });

    let surfaceprop = get("$surfaceprop")
        .or_else(|| base_get("$surfaceprop"))
        .and_then(clean_vmt_val);

    let (alphatest, raw_aref) = match get("$alphatest") {
        Some(v) => (is_true(Some(v)), get("$alphatestreference")),
        None => (is_true(base_get("$alphatest")), base_get("$alphatestreference")),
    };
    let alphatest_ref = if alphatest {
        raw_aref.and_then(clean_vmt_val).filter(|v| {
            v.parse::<f32>()
                .is_ok_and(|f| f.is_finite() && f > 0.0 && f < 1.0)
        })
    } else {
        None
    };

    let nocull = match get("$nocull") {
        Some(v) => is_true(Some(v)),
        None => is_true(base_get("$nocull")),
    };
    let nofog = is_true(get("$nofog"));
    let nodecal = is_true(get("$nodecal"));

    let raw_tint = if raw.shader == "pbr_model" {
        get("$color2").or_else(|| get("$color"))
    } else {
        get("$color")
    };
    let color2 = raw_tint
        .and_then(clean_vmt_val)
        .filter(|v| crate::material::parse_color(v).is_some());

    let mut out = String::from("\"PBR_Model\"\n{\n");
    out.push_str(&format!("\t\"$basetexture\"\t\"{base_rel}\"\n"));
    if let Some(xf) = base_xf {
        out.push_str(&format!("\t\"$basetexturetransform\"\t\"{xf}\"\n"));
    }
    if let Some(norm) = normal {
        out.push_str(&format!("\t\"$bumpmap\"\t\"{norm}\"\n"));
    }
    if let Some(m) = mrao {
        out.push_str(&format!("\t\"$mraotexture\"\t\"{m}\"\n"));
    }
    if let Some(env) = envmap {
        out.push_str(&format!("\t\"$envmap\"\t\"{env}\"\n"));
    }
    if let Some(sp) = surfaceprop {
        out.push_str(&format!("\t\"$surfaceprop\"\t\"{sp}\"\n"));
    }
    if alphatest {
        out.push_str("\t\"$alphatest\"\t\"1\"\n");
        if let Some(r) = alphatest_ref {
            out.push_str(&format!("\t\"$alphatestreference\"\t\"{r}\"\n"));
        }
    }
    if nocull {
        out.push_str("\t\"$nocull\"\t\"1\"\n");
    }
    if nofog {
        out.push_str("\t\"$nofog\"\t\"1\"\n");
    }
    if nodecal {
        out.push_str("\t\"$nodecal\"\t\"1\"\n");
    }
    if let Some(tint) = color2 {
        out.push_str(&format!("\t\"$color2\"\t\"{tint}\"\n"));
    }
    if parallax {
        out.push_str("\t\"$parallax\"\t\"1\"\n");
        if let Some(d) = parallax_depth {
            out.push_str(&format!("\t\"$parallaxdepth\"\t\"{d}\"\n"));
        }
        if let Some(c) = parallax_center {
            out.push_str(&format!("\t\"$parallaxcenter\"\t\"{c}\"\n"));
        }
    }
    out.push_str("}\n");
    Some(out.into_bytes())
}

enum PreparedStandIn {
    Copied(Vec<u8>),
    Converted {
        base_body: String,
        pbr_model: Option<Vec<u8>>,
    },
}

fn stand_in_prepared(vfs: &Vfs, mat: &str) -> Result<PreparedStandIn, String> {
    let Some((shader, params)) = crate::material::shader_params(vfs, mat) else {
        return Err(format!("материал {mat} не найден"));
    };
    if let Some(why) = refused(mat, &shader) {
        return Err(why.into());
    }
    if !brush_shader(&shader) {
        return vfs
            .read(&crate::material::vmt_path(mat))
            .map(PreparedStandIn::Copied)
            .ok_or_else(|| format!("материал {mat} не найден"));
    }
    // an SSBump picture is not a normal map: a model would light it wrong, so it is left off
    let ssbump = params.iter().any(|(k, v)| k == "$ssbump" && v.trim() != "0");
    let mut out = String::from("\"VertexLitGeneric\"\n{\n");
    let mut have = Vec::new();
    for (k, v) in &params {
        // a brush's normal map is $bumpmap or, in newer games, $normalmap (or $normaltexture on PBR_Brush);
        // models read $bumpmap
        let k = if k == "$normalmap" || (shader == "pbr_brush" && k == "$normaltexture") {
            "$bumpmap"
        } else {
            k.as_str()
        };
        // a model tints with $color2; $color on a model tints its lighting too
        let k = if k == "$color" { "$color2" } else { k };
        if !KEEP.contains(&k) && k != "$color2"
            || have.contains(&k.to_string())
            || (ssbump && (k == "$bumpmap" || k == "$bumptransform"))
        {
            continue;
        }
        if v.contains(['"', '\n', '\r']) {
            continue;
        }
        out.push_str(&format!("\t\"{k}\"\t\"{v}\"\n"));
        have.push(k.to_string());
    }
    if !have.iter().any(|k| k == "$basetexture") {
        return Err("у материала нет картинки".into());
    }
    let pbr_model = build_dx12_pbr_model(vfs, mat, &params);
    Ok(PreparedStandIn::Converted { base_body: out, pbr_model })
}

fn finish_converted(mut base_body: String, fallback_mat: Option<&str>) -> Vec<u8> {
    if let Some(fb) = fallback_mat {
        base_body.push_str(&format!("\t\">=DX120\"\n\t{{\n\t\t\"$fallbackmaterial\"\t\"{fb}\"\n\t}}\n"));
    }
    base_body.push_str("}\n");
    base_body.into_bytes()
}

/// Deterministic, short, collision-free material name and `materials/...vmt` path for a generated
/// `PBR_Model` DX12 companion. Never collides with any slot path, model texture, existing VFS file,
/// or other generated file in the build.
fn pick_companion_name(
    vfs: &Vfs,
    model: &str,
    s: &Swap,
    local_used: &BTreeSet<String>,
    external_used: &BTreeSet<String>,
) -> Option<(String, String)> {
    let key = format!("{model}\0{}\0{}\0{}", s.index, s.orig, s.mat);
    let hash = format!("{:016x}", fnv(&key));
    for n in 0..64u32 {
        let stem = if n == 0 {
            hash.clone()
        } else {
            format!("{hash}_{n}")
        };
        let mat = format!("{DX12_DIR}/{stem}");
        let rel = format!("materials/{mat}.vmt");
        if safe_rel(&rel) && !local_used.contains(&rel) && !external_used.contains(&rel) && !vfs.exists(&rel) {
            return Some((mat, rel));
        }
    }
    None
}

/// The text of the material that stands for `mat` in a copy's folder: the material's own file when it is made for
/// models (its paths are all from materials/, so it reads the same from another folder), or a VertexLitGeneric with
/// its pictures when it is made for brushes. Err with a plain reason when `mat` cannot go on a model.
pub fn stand_in(vfs: &Vfs, mat: &str) -> Result<(Vec<u8>, bool), String> {
    match stand_in_prepared(vfs, mat)? {
        PreparedStandIn::Copied(b) => Ok((b, false)),
        PreparedStandIn::Converted { base_body, .. } => Ok((finish_converted(base_body, None), true)),
    }
}

/// One model copy a build makes: its files by path in the game and the original it stands for.
pub struct Copy {
    pub model: String,
    pub src: String,
    pub files: Vec<(String, Vec<u8>)>,
}

/// The copy of `src` with `swaps` read through `vfs`. Swaps that no longer fit the model or name a material that
/// cannot go on it are left out and said in `notes`; with none left there is no copy, the notes still are.
pub fn make_copy(vfs: &Vfs, src: &str, swaps: &[Swap], notes: &mut Vec<String>) -> Result<Option<Copy>, String> {
    make_copy_in(vfs, src, swaps, notes, &BTreeSet::new())
}

fn make_copy_in(
    vfs: &Vfs,
    src: &str,
    swaps: &[Swap],
    notes: &mut Vec<String>,
    external_used: &BTreeSet<String>,
) -> Result<Option<Copy>, String> {
    let src = normalize(src);
    let mdl = vfs.read(&src).ok_or_else(|| format!("модель {src} не найдена"))?;
    let head = crate::content::import::mdl_head(&mdl)?;
    let textures: Vec<(String, String)> = head.names.iter().map(|n| (n.clone(), String::new())).collect();
    let from = src.trim_end_matches(".mdl");
    // without its vertices and one strip file the copy would be an ERROR in the game
    let has = |p: &str| vfs.exists(&format!("{from}.{p}"));
    if !has("vvd") || !["dx90.vtx", "dx80.vtx", "sw.vtx", "vtx"].iter().any(|p| has(p)) {
        return Err("у модели нет всех её файлов".into());
    }
    let mut good = Vec::new();
    let mut mats = Vec::new();
    for s in swaps {
        // the material file is named by the texture: a name that is no plain file name cannot carry a swap
        let file = s.orig.strip_suffix(".vmt").unwrap_or(&s.orig).to_string();
        if !fits(s, &textures) {
            notes.push(format!("{src}: материал «{}» у модели теперь другой, замена на {} пропущена", s.orig, s.mat));
            continue;
        }
        if file.is_empty() || file.len() > 120 || !safe_rel(&format!("materials/{file}.vmt")) {
            notes.push(format!("{src}: {} не встал вместо «{}» — {}", s.mat, s.orig, "у этой части модели имя, которое нельзя заменить"));
            continue;
        }
        match stand_in_prepared(vfs, &s.mat) {
            Ok(prepared) => {
                good.push(s.clone());
                mats.push((s.clone(), file, prepared));
            }
            Err(e) => notes.push(format!("{src}: {} не встал вместо «{}» — {e}", s.mat, s.orig)),
        }
    }
    if good.is_empty() {
        return Ok(None);
    }
    let (model, dir) = copy_name(&src, &good);
    let mut files = vec![(model.clone(), first_dir(&mdl, &dir)?)];
    let to = model.trim_end_matches(".mdl");
    for p in crate::content::import::MODEL_PARTS.iter().filter(|p| **p != "ani") {
        if let Some(b) = vfs.read(&format!("{from}.{p}")) {
            files.push((format!("{to}.{p}"), b));
        }
    }
    let mut local_used: BTreeSet<String> = files.iter().map(|(rel, _)| rel.clone()).collect();
    for t in &head.names {
        let f = t.strip_suffix(".vmt").unwrap_or(t);
        if !f.is_empty() {
            local_used.insert(format!("materials/{dir}{f}.vmt"));
        }
    }
    for (_, file, _) in &mats {
        local_used.insert(format!("materials/{dir}{file}.vmt"));
    }
    for (s, file, prepared) in mats {
        let slot_rel = format!("materials/{dir}{file}.vmt");
        match prepared {
            PreparedStandIn::Copied(bytes) => {
                files.push((slot_rel, bytes));
            }
            PreparedStandIn::Converted { base_body, pbr_model } => {
                if let Some(pbr_bytes) = pbr_model {
                    if let Some((comp_mat, comp_rel)) = pick_companion_name(vfs, &model, &s, &local_used, external_used) {
                        local_used.insert(comp_rel.clone());
                        files.push((slot_rel, finish_converted(base_body, Some(&comp_mat))));
                        files.push((comp_rel, pbr_bytes));
                        continue;
                    }
                }
                files.push((slot_rel, finish_converted(base_body, None)));
            }
        }
    }
    Ok(Some(Copy { model, src, files }))
}

/// Writes a build's copies under `root` (a folder the compilers search); a file already there is the same copy.
pub fn write(root: &Path, copies: &[Copy]) -> Result<(), String> {
    for c in copies {
        for (rel, b) in &c.files {
            if !safe_rel(rel) {
                return Err(format!("недопустимое имя файла {rel}"));
            }
            let f = root.join(rel);
            if let Some(p) = f.parent() {
                std::fs::create_dir_all(p).map_err(|e| format!("{}: {e}", p.display()))?;
            }
            std::fs::write(&f, b).map_err(|e| format!("{}: {e}", f.display()))?;
        }
    }
    Ok(())
}

/// The copies of every prop of `ents` with swaps, one per model and set of swaps, and the props pointed at them
/// (their swap keys gone) for the compilers' copy of the map.
pub fn for_build(vfs: &Vfs, ents: &[(u64, Ent)]) -> (Vec<Copy>, Vec<(u64, Ent)>, Vec<String>) {
    let mut copies: BTreeMap<String, Copy> = BTreeMap::new();
    let mut used_paths: BTreeSet<String> = BTreeSet::new();
    let mut changed = Vec::new();
    let mut notes = Vec::new();
    // what each asked set of swaps came to: the copy is named by the swaps that took, which may be fewer than asked
    let mut asked: BTreeMap<(String, Vec<Swap>), Option<String>> = BTreeMap::new();
    for (id, e) in ents {
        let keys = keys_of(e);
        if keys.is_empty() {
            continue;
        }
        // keys that do not read as a swap go too: the compilers' map gets none of the editor's own
        let sw = swaps(e);
        let mut ne = e.clone();
        for k in keys {
            ne.remove(&k);
        }
        let Some(src) = e.get("model").map(normalize).filter(|m| m.ends_with(".mdl") && !sw.is_empty()) else {
            changed.push((*id, ne));
            continue;
        };
        let made = match asked.get(&(src.clone(), sw.clone())) {
            Some(m) => m.clone(),
            None => {
                let m = match make_copy_in(vfs, &src, &sw, &mut notes, &used_paths) {
                    Ok(Some(c)) => {
                        let m = c.model.clone();
                        if !copies.contains_key(&m) {
                            for (rel, _) in &c.files {
                                used_paths.insert(rel.clone());
                            }
                            copies.insert(m.clone(), c);
                        }
                        Some(m)
                    }
                    Ok(None) => None,
                    Err(e) => {
                        notes.push(format!("{src}: материалы не заменены — {e}"));
                        None
                    }
                };
                asked.insert((src.clone(), sw.clone()), m.clone());
                m
            }
        };
        if let Some(m) = made {
            ne.set("model", m);
        }
        changed.push((*id, ne));
    }
    notes.dedup();
    (copies.into_values().collect(), changed, notes)
}

/// The compilers' copy of the map with `changed` props written over: read again as a document so only those
/// entities' text changes.
pub fn retarget(path: &Path, text: String, changed: &[(u64, Ent)]) -> Result<String, String> {
    if changed.is_empty() {
        return Ok(text);
    }
    let mut d = crate::doc::Doc::from_text(path.to_path_buf(), text)?;
    for (id, e) in changed {
        d.put(*id, Some(e.clone()))?;
    }
    Ok(d.render())
}

#[cfg(test)]
mod tests {
    use super::*;
    use source_mdl::{GeometryOptions, StudioModel};

    fn ent(kv: &[(&str, &str)]) -> Ent {
        Ent { kv: kv.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(), subs: String::new() }
    }

    #[test]
    fn swap_keys_read_and_refuse_what_is_not_one() {
        let e = ent(&[("rh_mat2", "Metal\\Barrel01>Brick/BrickWall001"), ("rh_mat", "x>y"), ("rh_matx", "a>b"), ("rh_mat5", "a>../../evil"), ("rh_mat7", "a"), ("RH_MAT0", "a>b.vmt")]);
        let s = swaps(&e);
        assert_eq!(s, vec![Swap { index: 0, orig: "a".into(), mat: "b".into() }, Swap { index: 2, orig: "metal/barrel01".into(), mat: "brick/brickwall001".into() }]);
        assert_eq!(clean_material("materials/Foo/Bar.vmt").as_deref(), Some("foo/bar"));
        for bad in ["", "../x", "a/../b", "c:/x", "a>b", "a\"b", "/"] {
            assert!(clean_material(bad).is_none(), "{bad}");
        }
        // rh_mat2, rh_mat5, rh_mat7 and RH_MAT0: the ones that do not read still go when the swaps are cleared
        assert_eq!(keys_of(&e).len(), 4);
    }

    #[test]
    fn props_alike_share_a_copy_and_others_do_not() {
        let a = vec![Swap { index: 1, orig: "x".into(), mat: "brick/a".into() }];
        let b = vec![Swap { index: 1, orig: "x".into(), mat: "brick/b".into() }];
        assert_eq!(copy_name("models/props/Barrel.mdl", &a), copy_name("models/props/barrel.mdl", &a));
        assert_ne!(copy_name("models/props/barrel.mdl", &a).0, copy_name("models/props/barrel.mdl", &b).0);
        assert_ne!(copy_name("models/props/barrel.mdl", &a).0, copy_name("models/other/barrel.mdl", &a).0);
        let (m, d) = copy_name("models/props/barrel.mdl", &a);
        assert!(m.starts_with("models/rh_slots/barrel_") && m.ends_with(".mdl") && d.ends_with('/') && m.len() < 128);
        assert_eq!(&m[..m.len() - 4], d.trim_end_matches('/'));
    }

    fn walk(d: &Path, out: &mut Vec<std::path::PathBuf>) {
        let Ok(rd) = std::fs::read_dir(d) else { return };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                walk(&p, out);
            } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("mdl")) {
                out.push(p);
            }
        }
    }

    /// Real models from the map sources on this machine: the copy reads with its old VVD and VTX, every part of every
    /// skin looks in the new folder first and then where it looked before, checksum and texture indices unchanged.
    #[test]
    fn copies_of_real_models_read_and_look_in_their_folder_first() {
        let roots = ["C:/Users/user/Desktop/gmod-server/maps_src", "C:/Program Files (x86)/Steam/steamapps/common/GarrysMod/garrysmod/addons"];
        let mut all = Vec::new();
        for r in roots {
            walk(Path::new(r), &mut all);
        }
        if all.is_empty() {
            eprintln!("no loose models on this machine: not checked");
            return;
        }
        let (mut ok, mut skins, mut dirs) = (0, 0, 0);
        let dir = "models/rh_slots/test_0123456789ab/";
        for p in all.iter().take(4000) {
            let base = p.with_extension("");
            let rd = |e: &str| std::fs::read(format!("{}.{e}", base.display())).ok();
            let (Some(mdl), Some(vvd)) = (rd("mdl"), rd("vvd")) else { continue };
            let Some(vtx) = ["dx90.vtx", "vtx", "dx80.vtx", "sw.vtx"].iter().find_map(|e| rd(e)) else { continue };
            let Ok(a) = StudioModel::from_bytes(&mdl, &vvd, &vtx) else { continue };
            let patched = first_dir(&mdl, dir).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
            let b = StudioModel::from_bytes(&patched, &vvd, &vtx).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
            assert_eq!(a.mdl().header.checksum, b.mdl().header.checksum);
            assert_eq!(b.mdl().material_directories[0], dir);
            assert_eq!(&b.mdl().material_directories[1..], &a.mdl().material_directories[..]);
            for s in 0..a.mdl().skins.len().max(1) {
                let o = GeometryOptions { skin: s, ..Default::default() };
                let (ra, rb) = (a.material_references(&o).unwrap(), b.material_references(&o).unwrap());
                assert_eq!(ra.len(), rb.len());
                for (x, y) in ra.iter().zip(&rb) {
                    assert_eq!(x.index, y.index);
                    // a VTX replacement names its material whole, past every folder
                    if x.path_candidates.len() == 1 && x.path_candidates == y.path_candidates {
                        continue;
                    }
                    let name = normalize(&a.mdl().materials[x.index].name);
                    assert_eq!(y.path_candidates[0], format!("{dir}{name}"), "{}", p.display());
                    assert_eq!(&y.path_candidates[1..], &x.path_candidates[..]);
                }
            }
            // the editor's own header reader sees the same
            let h = crate::content::import::mdl_head(&patched).unwrap();
            assert!(h.textures.iter().all(|c| c[0].starts_with(dir)));
            skins += (a.mdl().skins.len() > 1) as usize;
            dirs += (a.mdl().material_directories.len() > 1) as usize;
            ok += 1;
        }
        eprintln!("{ok} models, {skins} with several skins, {dirs} with several folders");
        assert!(ok > 0);
    }

    #[test]
    fn a_broken_header_is_refused() {
        let mut m = vec![0u8; 408];
        assert!(first_dir(&m, "x/").is_err());
        m[0..4].copy_from_slice(b"IDST");
        m[4..8].copy_from_slice(&48i32.to_le_bytes());
        assert!(first_dir(&m, "x/").is_err(), "length not set");
        m[76..80].copy_from_slice(&408i32.to_le_bytes());
        m[212..216].copy_from_slice(&3i32.to_le_bytes());
        m[216..220].copy_from_slice(&400i32.to_le_bytes());
        assert!(first_dir(&m, "x/").is_err(), "list past the end");
        m[212..216].copy_from_slice(&0i32.to_le_bytes());
        let b = first_dir(&m, "x/").unwrap();
        assert_eq!(i32_at(&b, 212), Some(1));
        assert_eq!(i32_at(&b, 76), Some(b.len() as i32));
        assert_eq!(b.len() % 4, 0);
    }

    #[test]
    fn a_brush_material_is_made_over_for_a_model() {
        let root = std::env::temp_dir().join(format!("rh_slots_vmt_{}", std::process::id()));
        let m = root.join("materials");
        std::fs::create_dir_all(m.join("brick")).unwrap();
        std::fs::create_dir_all(m.join("models/x")).unwrap();
        std::fs::create_dir_all(m.join("nature")).unwrap();
        std::fs::write(m.join("brick/wall.vmt"), "\"LightmappedGeneric\"\n{\n\"$basetexture\" \"brick/wall\"\n\"$normalmap\" \"brick/wall_n\"\n\"$surfaceprop\" \"brick\"\n\"$color\" \"[1 .5 .5]\"\n\"%keywords\" \"x\"\n\"$seamless_scale\" \"1\"\n}\n").unwrap();
        std::fs::write(m.join("brick/ss.vmt"), "\"LightmappedGeneric\"\n{\n\"$basetexture\" \"brick/ss_base\"\n\"$bumpmap\" \"brick/ss_bump\"\n\"$ssbump\" \"1\"\n}\n").unwrap();
        std::fs::write(m.join("models/x/metal.vmt"), "\"VertexLitGeneric\"\n{\n\"$basetexture\" \"models/x/metal\"\n\"$phong\" \"1\"\n}\n").unwrap();
        std::fs::write(m.join("nature/water.vmt"), "\"Water\"\n{\n\"$normalmap\" \"x\"\n}\n").unwrap();
        let vfs = Vfs::build(&[crate::vfs::Source::Folder(root.clone())]);
        let (t, conv) = stand_in(&vfs, "brick/wall").unwrap();
        assert!(conv);
        let t = String::from_utf8(t).unwrap();
        let n = crate::kv::parse(&t);
        assert_eq!(n[0].key, "VertexLitGeneric");
        assert_eq!(n[0].get("$basetexture"), Some("brick/wall"));
        assert_eq!(n[0].get("$bumpmap"), Some("brick/wall_n"));
        assert_eq!(n[0].get("$color2"), Some("[1 .5 .5]"));
        assert!(n[0].get("$seamless_scale").is_none() && n[0].get("%keywords").is_none());
        let (t, _) = stand_in(&vfs, "brick/ss").unwrap();
        let t = String::from_utf8(t).unwrap();
        assert!(!t.contains("$bumpmap") && t.contains("brick/ss_base"), "{t}");
        let (t, conv) = stand_in(&vfs, "models/x/metal").unwrap();
        assert!(!conv && t == std::fs::read(m.join("models/x/metal.vmt")).unwrap());
        assert!(stand_in(&vfs, "nature/water").is_err());
        assert!(stand_in(&vfs, "no/such").is_err());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn retarget_changes_only_the_swapped_prop() {
        let text = "world\n{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n}\nentity\n{\n\t\"id\" \"2\"\n\t\"classname\" \"prop_static\"\n\t\"model\" \"models/a.mdl\"\n\t\"rh_mat0\" \"x>brick/b\"\n}\nentity\n{\n\t\"id\" \"3\"\n\t\"classname\" \"prop_static\"\n\t\"model\" \"models/a.mdl\"\n}\n";
        let e = ent(&[("id", "2"), ("classname", "prop_static"), ("model", "models/a.mdl"), ("rh_mat0", "x>brick/b")]);
        let mut ne = e.clone();
        ne.remove("rh_mat0");
        ne.set("model", "models/rh_slots/a_1.mdl");
        let out = retarget(Path::new("t.vmf"), text.to_string(), &[(2, ne)]).unwrap();
        assert!(out.contains("\"model\" \"models/rh_slots/a_1.mdl\""));
        assert!(!out.contains("rh_mat0"));
        assert_eq!(out.matches("\"model\" \"models/a.mdl\"").count(), 1);
    }

    fn temp_root(tag: &str) -> std::path::PathBuf {
        use std::sync::atomic::{AtomicU64, Ordering};
        static SEQ: AtomicU64 = AtomicU64::new(1);
        let id = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("rh_slots_{tag}_{}_{}", std::process::id(), id));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn put_file(root: &Path, rel: &str, bytes: &[u8]) {
        let p = root.join(rel);
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(p, bytes).unwrap();
    }

    fn synth_mdl(name: &str, dir: &str, textures: &[&str]) -> Vec<u8> {
        let mut b = vec![0u8; 408];
        b[0..4].copy_from_slice(b"IDST");
        b[4..8].copy_from_slice(&48i32.to_le_bytes());
        let nb = name.as_bytes();
        let nlen = nb.len().min(63);
        b[12..12 + nlen].copy_from_slice(&nb[..nlen]);
        let ti = b.len();
        b.resize(ti + 64 * textures.len(), 0);
        let ci = b.len();
        b.resize(ci + 4, 0);
        let mut names = Vec::new();
        for (k, t) in textures.iter().enumerate() {
            let at = ti + k * 64;
            let o = b.len() + names.len() - at;
            b[at..at + 4].copy_from_slice(&(o as i32).to_le_bytes());
            names.extend(t.as_bytes());
            names.push(0);
        }
        b.extend(names);
        let d = b.len();
        b.extend(dir.as_bytes());
        b.push(0);
        while b.len() % 4 != 0 {
            b.push(0);
        }
        b[ci..ci + 4].copy_from_slice(&(d as i32).to_le_bytes());
        b[204..208].copy_from_slice(&(textures.len() as i32).to_le_bytes());
        b[208..212].copy_from_slice(&(ti as i32).to_le_bytes());
        b[212..216].copy_from_slice(&1i32.to_le_bytes());
        b[216..220].copy_from_slice(&(ci as i32).to_le_bytes());
        let len = b.len() as i32;
        b[76..80].copy_from_slice(&len.to_le_bytes());
        b
    }

    fn put_model(root: &Path, rel_mdl: &str, mat_dir: &str, textures: &[&str]) {
        let stem = rel_mdl.trim_end_matches(".mdl");
        put_file(root, rel_mdl, &synth_mdl(rel_mdl, mat_dir, textures));
        put_file(root, &format!("{stem}.vvd"), b"IDSV_stub");
        put_file(root, &format!("{stem}.dx90.vtx"), b"vtx_stub");
        put_file(root, &format!("{stem}.phy"), b"phy_stub");
    }

    fn synth_bsp(path: &Path, entities: &str) {
        let mut b = vec![0u8; 1036];
        b[0..4].copy_from_slice(b"VBSP");
        b[4..8].copy_from_slice(&20i32.to_le_bytes());
        let at = b.len() as u32;
        let ent_bytes = entities.as_bytes();
        b.extend(ent_bytes);
        b[8..12].copy_from_slice(&at.to_le_bytes());
        b[12..16].copy_from_slice(&(ent_bytes.len() as u32).to_le_bytes());
        std::fs::write(path, b).unwrap();
    }

    fn find_file<'a>(copy: &'a Copy, rel: &str) -> Option<&'a [u8]> {
        copy.files.iter().find(|(p, _)| p == rel).map(|(_, b)| b.as_slice())
    }

    #[test]
    fn brush_with_verified_pbr_companion_generates_pbr_model_and_dx12_fallback() {
        let root = temp_root("pbr_ok");
        let vtf = b"VTF\0stub";
        put_model(&root, "models/props/barrel.mdl", "models/props/", &["body"]);
        for t in [
            "materials/my/brick.vtf",
            "materials/my/brick_normal.vtf",
            "materials/my/brick_normalh.vtf",
            "materials/my/brick_mrao.vtf",
            "materials/my/other.vtf",
        ] {
            put_file(&root, t, vtf);
        }
        put_file(
            &root,
            "materials/my/brick.vmt",
            b"\"LightmappedGeneric\"\n{\n\t\"$basetexture\" \"my/brick\"\n\t\"$bumpmap\" \"my/brick_normal\"\n\t\"$envmap\" \"env_cubemap\"\n\t\"$surfaceprop\" \"brick\"\n\t\">=DX120\"\n\t{\n\t\t\"$fallbackmaterial\" \"my/brick_pbr\"\n\t}\n}\n",
        );
        put_file(
            &root,
            "materials/my/brick_pbr.vmt",
            b"\"PBR_Brush\"\n{\n\t\"$basetexture\" \"my/brick\"\n\t\"$basetexturetransform\" \"center .5 .5 scale 2 2 rotate 0 translate 0 0\"\n\t\"$bumpmap\" \"my/brick_normalh\"\n\t\"$mraotexture\" \"my/brick_mrao\"\n\t\"$envmap\" \"env_cubemap\"\n\t\"$surfaceprop\" \"brick\"\n\t\"$alphatest\" \"1\"\n\t\"$alphatestreference\" \"0.4\"\n\t\"$nocull\" \"1\"\n\t\"$color\" \"[.9 .8 .7]\"\n\t\"$parallax\" \"1\"\n\t\"$parallaxdepth\" \"0.03\"\n\t\"$parallaxcenter\" \"0.5\"\n}\n",
        );
        // Patch inheriting DX12 (surfaceprop only) vs Patch overriding $basetexture without its own DX12 branch
        put_file(
            &root,
            "materials/my/brick_patch_ok.vmt",
            b"\"Patch\"\n{\n\t\"include\" \"materials/my/brick.vmt\"\n\t\"insert\"\n\t{\n\t\t\"$surfaceprop\" \"concrete\"\n\t}\n}\n",
        );
        put_file(
            &root,
            "materials/my/brick_patch_recolor.vmt",
            b"\"Patch\"\n{\n\t\"include\" \"materials/my/brick.vmt\"\n\t\"replace\"\n\t{\n\t\t\"$basetexture\" \"my/other\"\n\t}\n}\n",
        );
        // Direct PBR_Brush source material (must convert to VertexLitGeneric + PBR_Model, never emit PBR_Brush)
        put_file(
            &root,
            "materials/my/direct_pbr.vmt",
            b"\"PBR_Brush\"\n{\n\t\"$basetexture\" \"my/brick\"\n\t\"$bumpmap\" \"my/brick_normal\"\n\t\"$mraotexture\" \"my/brick_mrao\"\n\t\"$surfaceprop\" \"brick\"\n}\n",
        );
        // ==DX120 source block with shaderapidx12's dev/default_mrao sentinel
        put_file(
            &root,
            "materials/my/default_mrao_wall.vmt",
            b"\"LightmappedGeneric\"\n{\n\t\"$basetexture\" \"my/brick\"\n\t\"==DX120\"\n\t{\n\t\t\"$fallbackmaterial\" \"my/default_mrao_pbr\"\n\t}\n}\n",
        );
        put_file(
            &root,
            "materials/my/default_mrao_pbr.vmt",
            b"\"PBR_Brush\"\n{\n\t\"$basetexture\" \"my/brick\"\n\t\"$bumpmap\" \"my/brick_normal\"\n\t\"$mraotexture\" \"dev/default_mrao\"\n}\n",
        );
        // Normal map key precedence ($bumpmap > $normaltexture > $normalmap) and parallax guards
        put_file(
            &root,
            "materials/my/bump_precedence.vmt",
            b"\"PBR_Brush\"\n{\n\t\"$basetexture\" \"my/brick\"\n\t\"$bumpmap\" \"my/brick_normalh\"\n\t\"$normaltexture\" \"my/brick_normal\"\n\t\"$normalmap\" \"my/other\"\n\t\"$mraotexture\" \"my/brick_mrao\"\n}\n",
        );
        put_file(
            &root,
            "materials/my/legacy_normtex.vmt",
            b"\"PBR_Brush\"\n{\n\t\"$basetexture\" \"my/brick\"\n\t\"$normaltexture\" \"my/brick_normal\"\n\t\"$mraotexture\" \"my/brick_mrao\"\n}\n",
        );
        put_file(
            &root,
            "materials/my/synonym_normmap.vmt",
            b"\"PBR_Brush\"\n{\n\t\"$basetexture\" \"my/brick\"\n\t\"$normalmap\" \"my/brick_normal\"\n\t\"$mraotexture\" \"my/brick_mrao\"\n}\n",
        );
        put_file(
            &root,
            "materials/my/parallax_no_normal.vmt",
            b"\"PBR_Brush\"\n{\n\t\"$basetexture\" \"my/brick\"\n\t\"$mraotexture\" \"my/brick_mrao\"\n\t\"$parallax\" \"1\"\n\t\"$parallaxdepth\" \"0.03\"\n\t\"$parallaxcenter\" \"0.5\"\n}\n",
        );
        put_file(
            &root,
            "materials/my/parallax_disabled.vmt",
            b"\"PBR_Brush\"\n{\n\t\"$basetexture\" \"my/brick\"\n\t\"$bumpmap\" \"my/brick_normalh\"\n\t\"$mraotexture\" \"my/brick_mrao\"\n\t\"$parallax\" \"0\"\n\t\"$parallaxdepth\" \"0.03\"\n\t\"$parallaxcenter\" \"0.5\"\n}\n",
        );
        put_file(
            &root,
            "materials/my/parallax_nonfinite.vmt",
            b"\"PBR_Brush\"\n{\n\t\"$basetexture\" \"my/brick\"\n\t\"$bumpmap\" \"my/brick_normalh\"\n\t\"$mraotexture\" \"my/brick_mrao\"\n\t\"$parallax\" \"1\"\n\t\"$parallaxdepth\" \"NaN\"\n\t\"$parallaxcenter\" \"inf\"\n}\n",
        );

        let vfs = Vfs::build(&[crate::vfs::Source::Folder(root.clone())]);

        // 1. Standard LightmappedGeneric -> >=DX120 PBR_Brush wall material
        let mut notes = Vec::new();
        let sw = vec![Swap { index: 0, orig: "body".into(), mat: "my/brick".into() }];
        let copy = make_copy(&vfs, "models/props/barrel.mdl", &sw, &mut notes).unwrap().unwrap();
        assert!(notes.is_empty(), "{notes:?}");
        let (_, dir) = copy_name("models/props/barrel.mdl", &sw);
        let slot_rel = format!("materials/{dir}body.vmt");
        let slot_text = std::str::from_utf8(find_file(&copy, &slot_rel).unwrap()).unwrap();
        let slot_nodes = crate::kv::parse(slot_text);
        assert_eq!(slot_nodes[0].key, "VertexLitGeneric");
        assert_eq!(slot_nodes[0].get("$basetexture"), Some("my/brick"));
        assert_eq!(slot_nodes[0].get("$bumpmap"), Some("my/brick_normal"));
        assert_eq!(slot_nodes[0].get("$envmap"), Some("env_cubemap"));
        assert_eq!(slot_nodes[0].get("$surfaceprop"), Some("brick"));
        let dx12 = slot_nodes[0].block(">=DX120").expect("must emit >=DX120 block");
        let comp_mat = dx12.get("$fallbackmaterial").expect("must emit $fallbackmaterial");
        assert!(comp_mat.starts_with("models/rh_slots/_dx12/"), "{comp_mat}");
        assert_ne!(comp_mat, "my/brick_pbr");
        let comp_rel = format!("materials/{comp_mat}.vmt");
        let comp_text = std::str::from_utf8(find_file(&copy, &comp_rel).unwrap()).unwrap();
        let comp_nodes = crate::kv::parse(comp_text);
        assert_eq!(comp_nodes[0].key, "PBR_Model");
        assert!(!comp_text.to_ascii_lowercase().contains("pbr_brush"));
        assert_eq!(comp_nodes[0].get("$basetexture"), Some("my/brick"));
        assert_eq!(comp_nodes[0].get("$bumpmap"), Some("my/brick_normalh"));
        assert!(comp_nodes[0].get("$normaltexture").is_none());
        assert_eq!(comp_nodes[0].get("$mraotexture"), Some("my/brick_mrao"));
        assert_eq!(comp_nodes[0].get("$envmap"), Some("env_cubemap"));
        assert_eq!(comp_nodes[0].get("$surfaceprop"), Some("brick"));
        assert_eq!(comp_nodes[0].get("$basetexturetransform"), Some("center .5 .5 scale 2 2 rotate 0 translate 0 0"));
        assert_eq!(comp_nodes[0].get("$color2"), Some("[.9 .8 .7]"));
        assert_eq!(comp_nodes[0].get("$alphatest"), Some("1"));
        assert_eq!(comp_nodes[0].get("$alphatestreference"), Some("0.4"));
        assert_eq!(comp_nodes[0].get("$nocull"), Some("1"));
        assert_eq!(comp_nodes[0].get("$parallax"), Some("1"));
        assert_eq!(comp_nodes[0].get("$parallaxdepth"), Some("0.03"));
        assert_eq!(comp_nodes[0].get("$parallaxcenter"), Some("0.5"));

        // Round-trip through stock resolve and resolve_dx12 after staging
        let staged = temp_root("pbr_ok_stage");
        write(&staged, &[copy]).unwrap();
        let combined = Vfs::build(&[
            crate::vfs::Source::Folder(staged.clone()),
            crate::vfs::Source::Folder(root.clone()),
        ]);
        let slot_mat = format!("{dir}body");
        let stock = crate::material::resolve(&combined, &slot_mat);
        assert_eq!(stock.shader, "vertexlitgeneric");
        assert_eq!(stock.base.as_deref(), Some("materials/my/brick.vtf"));
        assert_eq!(stock.bump.as_deref(), Some("materials/my/brick_normal.vtf"));
        let dx = crate::material::resolve_dx12(&combined, &slot_mat).expect("generated slot material must resolve via resolve_dx12");
        assert_eq!(dx.shader, "pbr_model");
        assert_eq!(dx.base, "materials/my/brick.vtf");
        assert_eq!(dx.bump.as_deref(), Some("materials/my/brick_normalh.vtf"));
        assert_eq!(dx.mrao.as_deref(), Some("materials/my/brick_mrao.vtf"));
        assert_eq!(dx.alphatest, Some(0.4));
        assert!(dx.xf1.is_some_and(|xf| (xf[0] - 2.0).abs() < 1e-5));
        assert!((dx.tint[0] - 0.9).abs() < 1e-5);

        // 2. Patch inheriting DX12 generates PBR_Model; Patch changing $basetexture drops stale DX12
        let sw_patch_ok = vec![Swap { index: 0, orig: "body".into(), mat: "my/brick_patch_ok".into() }];
        let copy_patch_ok = make_copy(&vfs, "models/props/barrel.mdl", &sw_patch_ok, &mut notes).unwrap().unwrap();
        assert!(copy_patch_ok.files.iter().any(|(p, _)| p.starts_with("materials/models/rh_slots/_dx12/")));

        let sw_patch_recolor = vec![Swap { index: 0, orig: "body".into(), mat: "my/brick_patch_recolor".into() }];
        let copy_patch_recolor = make_copy(&vfs, "models/props/barrel.mdl", &sw_patch_recolor, &mut notes).unwrap().unwrap();
        assert!(!copy_patch_recolor.files.iter().any(|(p, _)| p.starts_with("materials/models/rh_slots/_dx12/")));
        let (_, dir_r) = copy_name("models/props/barrel.mdl", &sw_patch_recolor);
        let recolor_text = std::str::from_utf8(find_file(&copy_patch_recolor, &format!("materials/{dir_r}body.vmt")).unwrap()).unwrap();
        assert!(!recolor_text.contains("$fallbackmaterial"), "{recolor_text}");
        assert!(recolor_text.contains("my/other"), "{recolor_text}");

        // 3. Direct PBR_Brush converts to VertexLitGeneric + PBR_Model (never PBR_Brush)
        let sw_direct = vec![Swap { index: 0, orig: "body".into(), mat: "my/direct_pbr".into() }];
        let copy_direct = make_copy(&vfs, "models/props/barrel.mdl", &sw_direct, &mut notes).unwrap().unwrap();
        let (_, dir_d) = copy_name("models/props/barrel.mdl", &sw_direct);
        let direct_slot = std::str::from_utf8(find_file(&copy_direct, &format!("materials/{dir_d}body.vmt")).unwrap()).unwrap();
        let direct_nodes = crate::kv::parse(direct_slot);
        assert_eq!(direct_nodes[0].key, "VertexLitGeneric");
        let direct_fb = direct_nodes[0].block(">=DX120").and_then(|b| b.get("$fallbackmaterial")).unwrap();
        let direct_comp = std::str::from_utf8(find_file(&copy_direct, &format!("materials/{direct_fb}.vmt")).unwrap()).unwrap();
        let direct_comp_nodes = crate::kv::parse(direct_comp);
        assert_eq!(direct_comp_nodes[0].key, "PBR_Model");
        assert_eq!(direct_comp_nodes[0].get("$bumpmap"), Some("my/brick_normal"));
        assert!(direct_comp_nodes[0].get("$normaltexture").is_none());
        assert!(direct_comp_nodes[0].get("$parallax").is_none());
        assert!(direct_comp_nodes[0].get("$parallaxdepth").is_none());
        assert!(direct_comp_nodes[0].get("$parallaxcenter").is_none());

        // 4. ==DX120 with dev/default_mrao sentinel
        let sw_def = vec![Swap { index: 0, orig: "body".into(), mat: "my/default_mrao_wall".into() }];
        let copy_def = make_copy(&vfs, "models/props/barrel.mdl", &sw_def, &mut notes).unwrap().unwrap();
        let comp_def_bytes = copy_def.files.iter().find(|(p, _)| p.starts_with("materials/models/rh_slots/_dx12/")).unwrap().1.as_slice();
        let comp_def_nodes = crate::kv::parse(std::str::from_utf8(comp_def_bytes).unwrap());
        assert_eq!(comp_def_nodes[0].key, "PBR_Model");
        assert_eq!(comp_def_nodes[0].get("$bumpmap"), Some("my/brick_normal"));
        assert!(comp_def_nodes[0].get("$normaltexture").is_none());
        assert_eq!(comp_def_nodes[0].get("$mraotexture"), Some("dev/default_mrao"));
        assert!(comp_def_nodes[0].get("$parallax").is_none());

        // 5. Normal map key precedence ($bumpmap > $normaltexture > $normalmap) always emits $bumpmap
        let companion_text = |mat: &str| -> String {
            let mut local_notes = Vec::new();
            let sw = vec![Swap { index: 0, orig: "body".into(), mat: mat.into() }];
            let copy = make_copy(&vfs, "models/props/barrel.mdl", &sw, &mut local_notes).unwrap().unwrap();
            assert!(local_notes.is_empty(), "{mat}: {local_notes:?}");
            let comp_bytes = copy
                .files
                .iter()
                .find(|(p, _)| p.starts_with("materials/models/rh_slots/_dx12/"))
                .unwrap_or_else(|| panic!("{mat}: expected generated DX12 companion"))
                .1
                .as_slice();
            std::str::from_utf8(comp_bytes).unwrap().to_string()
        };
        for (mat, want_bump) in [
            ("my/bump_precedence", "my/brick_normalh"),
            ("my/legacy_normtex", "my/brick_normal"),
            ("my/synonym_normmap", "my/brick_normal"),
        ] {
            let text = companion_text(mat);
            let nodes = crate::kv::parse(&text);
            assert_eq!(nodes[0].key, "PBR_Model", "{mat}");
            assert_eq!(nodes[0].get("$bumpmap"), Some(want_bump), "{mat}");
            assert!(nodes[0].get("$normaltexture").is_none(), "{mat}");
            assert!(nodes[0].get("$normalmap").is_none(), "{mat}");
            assert!(nodes[0].get("$parallax").is_none(), "{mat}");
        }

        // 6. Parallax is never invented without a retained normal or enabled $parallax, and rejects non-finite scalars
        let no_norm_text = companion_text("my/parallax_no_normal");
        let no_norm_nodes = crate::kv::parse(&no_norm_text);
        assert!(no_norm_nodes[0].get("$bumpmap").is_none());
        assert!(no_norm_nodes[0].get("$parallax").is_none());
        assert!(no_norm_nodes[0].get("$parallaxdepth").is_none());
        assert!(no_norm_nodes[0].get("$parallaxcenter").is_none());

        let disabled_text = companion_text("my/parallax_disabled");
        let disabled_nodes = crate::kv::parse(&disabled_text);
        assert_eq!(disabled_nodes[0].get("$bumpmap"), Some("my/brick_normalh"));
        assert!(disabled_nodes[0].get("$parallax").is_none());
        assert!(disabled_nodes[0].get("$parallaxdepth").is_none());
        assert!(disabled_nodes[0].get("$parallaxcenter").is_none());

        let nonfinite_text = companion_text("my/parallax_nonfinite");
        let nonfinite_nodes = crate::kv::parse(&nonfinite_text);
        assert_eq!(nonfinite_nodes[0].get("$bumpmap"), Some("my/brick_normalh"));
        assert_eq!(nonfinite_nodes[0].get("$parallax"), Some("1"));
        assert!(nonfinite_nodes[0].get("$parallaxdepth").is_none());
        assert!(nonfinite_nodes[0].get("$parallaxcenter").is_none());

        let _ = std::fs::remove_dir_all(&staged);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn invalid_missing_and_unsupported_companions_fall_back_to_ordinary_vertexlit() {
        let root = temp_root("pbr_fail_closed");
        let vtf = b"VTF\0stub";
        put_model(&root, "models/props/crate.mdl", "models/props/", &["side"]);
        for t in [
            "materials/t/a.vtf",
            "materials/t/b.vtf",
            "materials/t/a_n.vtf",
            "materials/t/a_mrao.vtf",
        ] {
            put_file(&root, t, vtf);
        }
        let cases: &[(&str, &str)] = &[
            // Ordinary wall material without any DX12 block
            ("t/plain", "\"LightmappedGeneric\" { \"$basetexture\" \"t/a\" \"$bumpmap\" \"t/a_n\" }\n"),
            // Missing companion VMT
            ("t/missing_comp", "\"LightmappedGeneric\" { \"$basetexture\" \"t/a\" \">=DX120\" { \"$fallbackmaterial\" \"t/no_such_pbr\" } }\n"),
            // Missing companion base VTF
            ("t/missing_base", "\"LightmappedGeneric\" { \"$basetexture\" \"t/a\" \">=DX120\" { \"$fallbackmaterial\" \"t/missing_base_pbr\" } }\n"),
            // Missing companion normal VTF
            ("t/missing_norm", "\"LightmappedGeneric\" { \"$basetexture\" \"t/a\" \">=DX120\" { \"$fallbackmaterial\" \"t/missing_norm_pbr\" } }\n"),
            // Missing companion MRAO VTF
            ("t/missing_mrao", "\"LightmappedGeneric\" { \"$basetexture\" \"t/a\" \">=DX120\" { \"$fallbackmaterial\" \"t/missing_mrao_pbr\" } }\n"),
            // Unsafe traversal path
            ("t/unsafe_fb", "\"LightmappedGeneric\" { \"$basetexture\" \"t/a\" \">=DX120\" { \"$fallbackmaterial\" \"../outside\" } }\n"),
            // Self-cycle
            ("t/self_cycle", "\"LightmappedGeneric\" { \"$basetexture\" \"t/a\" \">=DX120\" { \"$fallbackmaterial\" \"t/self_cycle\" } }\n"),
            // Chained 2-hop fallback
            ("t/chain1", "\"LightmappedGeneric\" { \"$basetexture\" \"t/a\" \">=DX120\" { \"$fallbackmaterial\" \"t/chain2\" } }\n"),
            // Unsupported companion shader
            ("t/bad_shader", "\"LightmappedGeneric\" { \"$basetexture\" \"t/a\" \">=DX120\" { \"$fallbackmaterial\" \"t/unlit_comp\" } }\n"),
            // Two-layer ground blend (WorldVertexTransition)
            ("t/wvt", "\"WorldVertexTransition\" { \"$basetexture\" \"t/a\" \"$basetexture2\" \"t/b\" \">=DX120\" { \"$fallbackmaterial\" \"t/wvt_pbr\" } }\n"),
            // Translucent base
            ("t/translucent_base", "\"LightmappedGeneric\" { \"$basetexture\" \"t/a\" \"$translucent\" \"1\" \">=DX120\" { \"$fallbackmaterial\" \"t/valid_pbr\" } }\n"),
            // Alpha < 1 base
            ("t/alpha_base", "\"LightmappedGeneric\" { \"$basetexture\" \"t/a\" \"$alpha\" \"0.5\" \">=DX120\" { \"$fallbackmaterial\" \"t/valid_pbr\" } }\n"),
            // Additive base
            ("t/additive_base", "\"LightmappedGeneric\" { \"$basetexture\" \"t/a\" \"$additive\" \"1\" \">=DX120\" { \"$fallbackmaterial\" \"t/valid_pbr\" } }\n"),
            // Translucent companion
            ("t/translucent_comp", "\"LightmappedGeneric\" { \"$basetexture\" \"t/a\" \">=DX120\" { \"$fallbackmaterial\" \"t/trans_pbr\" } }\n"),
            // Additive companion
            ("t/additive_comp", "\"LightmappedGeneric\" { \"$basetexture\" \"t/a\" \">=DX120\" { \"$fallbackmaterial\" \"t/add_pbr\" } }\n"),
        ];
        for (mat, vmt) in cases {
            put_file(&root, &format!("materials/{mat}.vmt"), vmt.as_bytes());
        }
        put_file(&root, "materials/t/valid_pbr.vmt", b"\"PBR_Brush\" { \"$basetexture\" \"t/a\" \"$bumpmap\" \"t/a_n\" \"$mraotexture\" \"t/a_mrao\" }\n");
        put_file(&root, "materials/t/missing_base_pbr.vmt", b"\"PBR_Brush\" { \"$basetexture\" \"t/nope\" \"$mraotexture\" \"t/a_mrao\" }\n");
        put_file(&root, "materials/t/missing_norm_pbr.vmt", b"\"PBR_Brush\" { \"$basetexture\" \"t/a\" \"$bumpmap\" \"t/nope_n\" \"$mraotexture\" \"t/a_mrao\" }\n");
        put_file(&root, "materials/t/missing_mrao_pbr.vmt", b"\"PBR_Brush\" { \"$basetexture\" \"t/a\" \"$mraotexture\" \"t/nope_mrao\" }\n");
        put_file(&root, "materials/t/chain2.vmt", b"\"LightmappedGeneric\" { \"$basetexture\" \"t/a\" \">=DX120\" { \"$fallbackmaterial\" \"t/valid_pbr\" } }\n");
        put_file(&root, "materials/t/unlit_comp.vmt", b"\"UnlitGeneric\" { \"$basetexture\" \"t/a\" }\n");
        put_file(&root, "materials/t/wvt_pbr.vmt", b"\"PBR_Brush\" { \"$basetexture\" \"t/a\" \"$basetexture2\" \"t/b\" \"$mraotexture\" \"t/a_mrao\" \"$mraotexture2\" \"dev/default_mrao\" }\n");
        put_file(&root, "materials/t/trans_pbr.vmt", b"\"PBR_Brush\" { \"$basetexture\" \"t/a\" \"$translucent\" \"1\" \"$mraotexture\" \"t/a_mrao\" }\n");
        put_file(&root, "materials/t/add_pbr.vmt", b"\"PBR_Brush\" { \"$basetexture\" \"t/a\" \"$additive\" \"1\" \"$mraotexture\" \"t/a_mrao\" }\n");

        let vfs = Vfs::build(&[crate::vfs::Source::Folder(root.clone())]);
        for (mat, _) in cases {
            let mut notes = Vec::new();
            let sw = vec![Swap { index: 0, orig: "side".into(), mat: (*mat).into() }];
            let copy = make_copy(&vfs, "models/props/crate.mdl", &sw, &mut notes)
                .unwrap_or_else(|e| panic!("{mat}: {e}"))
                .unwrap_or_else(|| panic!("{mat}: expected ordinary converted copy"));
            assert!(notes.is_empty(), "{mat}: unexpected notes {notes:?}");
            assert!(
                !copy.files.iter().any(|(p, _)| p.starts_with("materials/models/rh_slots/_dx12/")),
                "{mat}: must not emit companion file"
            );
            let (_, dir) = copy_name("models/props/crate.mdl", &sw);
            let slot_bytes = find_file(&copy, &format!("materials/{dir}side.vmt")).unwrap();
            let slot_text = std::str::from_utf8(slot_bytes).unwrap();
            let nodes = crate::kv::parse(slot_text);
            assert_eq!(nodes[0].key, "VertexLitGeneric", "{mat}: {slot_text}");
            assert_eq!(nodes[0].get("$basetexture"), Some("t/a"), "{mat}: {slot_text}");
            assert!(!slot_text.contains("$fallbackmaterial"), "{mat}: must not have dangling fallback: {slot_text}");
            assert!(!slot_text.contains(">=DX120"), "{mat}: {slot_text}");
            let (plain_bytes, conv) = stand_in(&vfs, mat).unwrap();
            assert!(conv && plain_bytes == slot_bytes, "{mat}: must match ordinary stand_in");
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn proper_model_material_with_fallback_is_copied_verbatim() {
        let root = temp_root("model_verbatim");
        let vtf = b"VTF\0stub";
        put_model(&root, "models/props/barrel.mdl", "models/props/", &["body"]);
        for t in [
            "materials/models/my/prop.vtf",
            "materials/models/my/prop_n.vtf",
            "materials/models/my/prop_mrao.vtf",
        ] {
            put_file(&root, t, vtf);
        }
        let orig_vlg = b"// custom comment preserved\r\n\"VertexLitGeneric\"\r\n{\r\n\t\"$basetexture\" \"models/my/prop\"\r\n\t\"$phong\" \"1\"\r\n\t\">=DX120\"\r\n\t{\r\n\t\t\"$fallbackmaterial\" \"models/my/prop_pbr\"\r\n\t}\r\n}\r\n";
        let orig_pbr = b"// direct PBR_Model preserved\n\"PBR_Model\"\n{\n\t\"$basetexture\" \"models/my/prop\"\n\t\"$normaltexture\" \"models/my/prop_n\"\n\t\"$mraotexture\" \"models/my/prop_mrao\"\n}\n";
        put_file(&root, "materials/models/my/prop.vmt", orig_vlg);
        put_file(&root, "materials/models/my/prop_pbr.vmt", orig_pbr);

        let vfs = Vfs::build(&[crate::vfs::Source::Folder(root.clone())]);
        let mut notes = Vec::new();
        for (mat, want_bytes) in [
            ("models/my/prop", orig_vlg.as_slice()),
            ("models/my/prop_pbr", orig_pbr.as_slice()),
        ] {
            let sw = vec![Swap { index: 0, orig: "body".into(), mat: mat.into() }];
            let copy = make_copy(&vfs, "models/props/barrel.mdl", &sw, &mut notes).unwrap().unwrap();
            let (_, dir) = copy_name("models/props/barrel.mdl", &sw);
            assert_eq!(find_file(&copy, &format!("materials/{dir}body.vmt")), Some(want_bytes));
            assert!(
                !copy.files.iter().any(|(p, _)| p.starts_with("materials/models/rh_slots/_dx12/")),
                "{mat}: proper model material must not generate an extra companion"
            );
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn companion_names_are_deterministic_short_and_collision_free() {
        let root = temp_root("pbr_names");
        let vtf = b"VTF\0stub";
        // Model whose own texture slots include `foo`, `foo_pbr`, and `_dx12/x`
        put_model(&root, "models/props/multi.mdl", "models/props/", &["foo", "foo_pbr", "_dx12/x"]);
        for name in ["a", "b"] {
            put_file(&root, &format!("materials/w/{name}.vtf"), vtf);
            put_file(&root, &format!("materials/w/{name}_n.vtf"), vtf);
            put_file(&root, &format!("materials/w/{name}_mrao.vtf"), vtf);
            put_file(
                &root,
                &format!("materials/w/{name}.vmt"),
                format!("\"LightmappedGeneric\" {{ \"$basetexture\" \"w/{name}\" \">=DX120\" {{ \"$fallbackmaterial\" \"w/{name}_pbr\" }} }}\n").as_bytes(),
            );
            put_file(
                &root,
                &format!("materials/w/{name}_pbr.vmt"),
                format!("\"PBR_Brush\" {{ \"$basetexture\" \"w/{name}\" \"$bumpmap\" \"w/{name}_n\" \"$mraotexture\" \"w/{name}_mrao\" }}\n").as_bytes(),
            );
        }

        let vfs = Vfs::build(&[crate::vfs::Source::Folder(root.clone())]);

        // Swapping only `foo` must not touch or shadow unswapped `foo_pbr`
        let sw_one = vec![Swap { index: 0, orig: "foo".into(), mat: "w/a".into() }];
        let mut notes = Vec::new();
        let c1 = make_copy(&vfs, "models/props/multi.mdl", &sw_one, &mut notes).unwrap().unwrap();
        let c1_again = make_copy(&vfs, "models/props/multi.mdl", &sw_one, &mut notes).unwrap().unwrap();
        assert_eq!(c1.files, c1_again.files, "make_copy must be deterministic");
        let (_, dir1) = copy_name("models/props/multi.mdl", &sw_one);
        assert!(find_file(&c1, &format!("materials/{dir1}foo_pbr.vmt")).is_none());
        let comp1 = c1.files.iter().find(|(p, _)| p.starts_with("materials/models/rh_slots/_dx12/")).unwrap().0.clone();
        assert!(comp1.len() <= 60, "companion path must stay short: {comp1}");

        // Swapping both `foo` and `foo_pbr` produces distinct, collision-free companions
        let sw_both = vec![
            Swap { index: 0, orig: "foo".into(), mat: "w/a".into() },
            Swap { index: 1, orig: "foo_pbr".into(), mat: "w/b".into() },
        ];
        let c_both = make_copy(&vfs, "models/props/multi.mdl", &sw_both, &mut notes).unwrap().unwrap();
        let both_paths: Vec<&str> = c_both.files.iter().map(|(p, _)| p.as_str()).collect();
        let unique: BTreeSet<&str> = both_paths.iter().copied().collect();
        assert_eq!(both_paths.len(), unique.len(), "no duplicate file paths: {both_paths:?}");
        let comps: Vec<&str> = both_paths.iter().copied().filter(|p| p.starts_with("materials/models/rh_slots/_dx12/")).collect();
        assert_eq!(comps.len(), 2, "{comps:?}");

        // Existing VFS file occupying the default companion path must not be overwritten or collided with
        put_file(&root, &comp1, b"\"PBR_Model\" { \"$basetexture\" \"w/b\" }\n");
        let vfs_taken = Vfs::build(&[crate::vfs::Source::Folder(root.clone())]);
        let c_avoid = make_copy(&vfs_taken, "models/props/multi.mdl", &sw_one, &mut notes).unwrap().unwrap();
        let comp_avoid = c_avoid.files.iter().find(|(p, _)| p.starts_with("materials/models/rh_slots/_dx12/")).unwrap().0.as_str();
        assert_ne!(comp_avoid, comp1, "must advance past occupied VFS path");
        assert!(comp_avoid.ends_with("_1.vmt"), "{comp_avoid}");

        // for_build deduplicates identical props and keeps distinct swaps completely disjoint
        let e1 = ent(&[("classname", "prop_static"), ("model", "models/props/multi.mdl"), ("rh_mat0", "foo>w/a")]);
        let e2 = ent(&[("classname", "prop_static"), ("model", "models/props/multi.mdl"), ("rh_mat0", "foo>w/a")]);
        let e3 = ent(&[("classname", "prop_static"), ("model", "models/props/multi.mdl"), ("rh_mat0", "foo>w/b")]);
        let (copies, changed, build_notes) = for_build(&vfs, &[(1, e1), (2, e2), (3, e3)]);
        assert!(build_notes.is_empty(), "{build_notes:?}");
        assert_eq!(copies.len(), 2);
        assert_eq!(changed[0].1.get("model"), changed[1].1.get("model"));
        assert_ne!(changed[0].1.get("model"), changed[2].1.get("model"));
        let mut all_paths = BTreeSet::new();
        for c in &copies {
            for (rel, bytes) in &c.files {
                assert!(!bytes.is_empty(), "{rel}");
                assert_eq!(normalize(rel), *rel, "{rel}");
                assert!(safe_rel(rel), "{rel}");
                assert!(rel.starts_with("models/rh_slots/") || rel.starts_with("materials/models/rh_slots/"), "{rel}");
                assert!(all_paths.insert(rel.clone()), "collision across copies: {rel}");
            }
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn sendpack_reaches_generated_dx12_companion_and_packs_its_pbr_vtfs() {
        let root = temp_root("pbr_sendpack");
        let vtf = b"VTF\0stub_payload";
        put_model(&root, "models/props/box.mdl", "models/props/", &["mat0"]);
        for t in [
            "materials/my/brick.vtf",
            "materials/my/brick_normal.vtf",
            "materials/my/brick_normalh.vtf",
            "materials/my/brick_mrao.vtf",
            "materials/models/my/prop.vtf",
            "materials/models/my/prop_n.vtf",
            "materials/models/my/prop_mrao.vtf",
        ] {
            put_file(&root, t, vtf);
        }
        put_file(
            &root,
            "materials/my/brick.vmt",
            b"\"LightmappedGeneric\"\n{\n\t\"$basetexture\" \"my/brick\"\n\t\"$bumpmap\" \"my/brick_normal\"\n\t\"$envmap\" \"env_cubemap\"\n\t\">=DX120\"\n\t{\n\t\t\"$fallbackmaterial\" \"my/brick_pbr\"\n\t}\n}\n",
        );
        put_file(
            &root,
            "materials/my/brick_pbr.vmt",
            b"\"PBR_Brush\"\n{\n\t\"$basetexture\" \"my/brick\"\n\t\"$bumpmap\" \"my/brick_normalh\"\n\t\"$mraotexture\" \"my/brick_mrao\"\n\t\"$envmap\" \"env_cubemap\"\n}\n",
        );
        put_file(
            &root,
            "materials/models/my/prop.vmt",
            b"\"VertexLitGeneric\"\n{\n\t\"$basetexture\" \"models/my/prop\"\n\t\">=DX120\"\n\t{\n\t\t\"$fallbackmaterial\" \"models/my/prop_pbr\"\n\t}\n}\n",
        );
        put_file(
            &root,
            "materials/models/my/prop_pbr.vmt",
            b"\"PBR_Model\"\n{\n\t\"$basetexture\" \"models/my/prop\"\n\t\"$normaltexture\" \"models/my/prop_n\"\n\t\"$mraotexture\" \"models/my/prop_mrao\"\n}\n",
        );

        let vfs = Vfs::build(&[crate::vfs::Source::Folder(root.clone())]);
        let mut notes = Vec::new();
        let c_wall = make_copy(&vfs, "models/props/box.mdl", &[Swap { index: 0, orig: "mat0".into(), mat: "my/brick".into() }], &mut notes).unwrap().unwrap();
        let c_model = make_copy(&vfs, "models/props/box.mdl", &[Swap { index: 0, orig: "mat0".into(), mat: "models/my/prop".into() }], &mut notes).unwrap().unwrap();
        assert!(notes.is_empty(), "{notes:?}");

        let bsp = root.join("testmap.bsp");
        let ents = format!(
            "{{\n\"classname\" \"worldspawn\"\n}}\n{{\n\"classname\" \"prop_dynamic\"\n\"model\" \"{}\"\n}}\n{{\n\"classname\" \"prop_dynamic\"\n\"model\" \"{}\"\n}}\n",
            c_wall.model, c_model.model
        );
        synth_bsp(&bsp, &ents);
        let mut slot_files = c_wall.files.clone();
        slot_files.extend(c_model.files.clone());
        crate::content::pak::add(&bsp, &slot_files).unwrap();

        let plan = crate::content::sendpack::plan(&vfs, &bsp, "testmap").unwrap();
        assert!(plan.missing.is_empty(), "sendpack reported missing files: {:?}", plan.missing);
        let packed_items: BTreeSet<&str> = plan.items.iter().map(|i| i.rel.as_str()).collect();
        for want in [
            "materials/my/brick.vtf",
            "materials/my/brick_normal.vtf",
            "materials/my/brick_normalh.vtf",
            "materials/my/brick_mrao.vtf",
            "materials/models/my/prop_pbr.vmt",
            "materials/models/my/prop.vtf",
            "materials/models/my/prop_n.vtf",
            "materials/models/my/prop_mrao.vtf",
        ] {
            assert!(packed_items.contains(want), "sendpack must pack {want}, got: {packed_items:?}");
        }
        let _ = std::fs::remove_dir_all(&root);
    }
}
