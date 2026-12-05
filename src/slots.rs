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

use std::collections::BTreeMap;
use std::path::Path;

use crate::doc::Ent;
use crate::vfs::{Vfs, normalize, safe_rel};

pub const KEY: &str = "rh_mat";
/// Where the copies and their materials go, under models/ and materials/models/.
pub const DIR: &str = "models/rh_slots";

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
    s.starts_with("lightmapped") || s.starts_with("worldvertextransition") || s == "worldtwotextureblend" || s == "lightmappedreflective"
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

/// The text of the material that stands for `mat` in a copy's folder: the material's own file when it is made for
/// models (its paths are all from materials/, so it reads the same from another folder), or a VertexLitGeneric with
/// its pictures when it is made for brushes. Err with a plain reason when `mat` cannot go on a model.
pub fn stand_in(vfs: &Vfs, mat: &str) -> Result<(Vec<u8>, bool), String> {
    let Some((shader, params)) = crate::material::shader_params(vfs, mat) else { return Err(format!("материал {mat} не найден")) };
    if let Some(why) = refused(mat, &shader) {
        return Err(why.into());
    }
    if !brush_shader(&shader) {
        return vfs.read(&crate::material::vmt_path(mat)).map(|b| (b, false)).ok_or_else(|| format!("материал {mat} не найден"));
    }
    // an SSBump picture is not a normal map: a model would light it wrong, so it is left off
    let ssbump = params.iter().any(|(k, v)| k == "$ssbump" && v.trim() != "0");
    let mut out = String::from("\"VertexLitGeneric\"\n{\n");
    let mut have = Vec::new();
    for (k, v) in &params {
        // a brush's normal map is $bumpmap or, in newer games, $normalmap; models read $bumpmap
        let k = if k == "$normalmap" { "$bumpmap" } else { k.as_str() };
        // a model tints with $color2; $color on a model tints its lighting too
        let k = if k == "$color" { "$color2" } else { k };
        if !KEEP.contains(&k) && k != "$color2" || have.contains(&k.to_string()) || (ssbump && (k == "$bumpmap" || k == "$bumptransform")) {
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
    out.push_str("}\n");
    Ok((out.into_bytes(), true))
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
        match stand_in(vfs, &s.mat) {
            Ok((text, _)) => {
                good.push(s.clone());
                mats.push((file, text));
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
    for (file, text) in mats {
        files.push((format!("materials/{dir}{file}.vmt"), text));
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
                let m = match make_copy(vfs, &src, &sw, &mut notes) {
                    Ok(Some(c)) => {
                        let m = c.model.clone();
                        copies.entry(m.clone()).or_insert(c);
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
}
