//! What a dropped file becomes in the project's folder: Source files are copied to the path the game knows them
//! by, a plain picture becomes a material. Nothing outside the project's folder is ever written.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::vfs::{Vfs, normalize};

pub const IMAGE_EXT: &[&str] = &["png", "jpg", "jpeg", "tga", "bmp", "gif"];
pub const SOUND_EXT: &[&str] = &["wav", "mp3", "ogg"];
const TOPS: [&str; 3] = ["materials", "models", "sound"];
/// Files a compiled model is made of, beside the .mdl.
pub const MODEL_PARTS: &[&str] = &["vvd", "dx90.vtx", "dx80.vtx", "sw.vtx", "vtx", "phy", "ani"];

pub(crate) fn ext_of(p: &Path) -> String {
    let n = p.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    for e in ["dx90.vtx", "dx80.vtx", "sw.vtx"] {
        if n.ends_with(&format!(".{e}")) {
            return e.into();
        }
    }
    p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
}

/// Something the editor takes into the project (a map file is opened instead).
pub fn is_resource(p: &Path) -> bool {
    if p.is_dir() {
        return true;
    }
    let e = ext_of(p);
    IMAGE_EXT.contains(&e.as_str()) || SOUND_EXT.contains(&e.as_str()) || ["mdl", "vmt", "vtf"].contains(&e.as_str()) || MODEL_PARTS.contains(&e.as_str())
}

/// A file name in latin letters, digits and underscores.
pub fn slug(s: &str) -> String {
    const RU: [(&str, &str); 33] = [
        ("а", "a"), ("б", "b"), ("в", "v"), ("г", "g"), ("д", "d"), ("е", "e"), ("ё", "e"), ("ж", "zh"), ("з", "z"), ("и", "i"), ("й", "y"),
        ("к", "k"), ("л", "l"), ("м", "m"), ("н", "n"), ("о", "o"), ("п", "p"), ("р", "r"), ("с", "s"), ("т", "t"), ("у", "u"), ("ф", "f"),
        ("х", "h"), ("ц", "ts"), ("ч", "ch"), ("ш", "sh"), ("щ", "sch"), ("ъ", ""), ("ы", "y"), ("ь", ""), ("э", "e"), ("ю", "yu"), ("я", "ya"),
    ];
    let mut out = String::new();
    for c in s.to_lowercase().chars() {
        let cs = c.to_string();
        if let Some((_, l)) = RU.iter().find(|(r, _)| *r == cs) {
            out.push_str(l);
        } else if c.is_ascii_alphanumeric() {
            out.push(c);
        } else if !out.ends_with('_') {
            out.push('_');
        }
    }
    let t: String = out.trim_matches('_').chars().take(40).collect();
    if t.is_empty() { "material".into() } else { t }
}

/// Path inside the game from a path on disk: from its `materials`, `models` or `sound` folder on.
pub fn game_rel(p: &Path) -> Option<String> {
    let parts: Vec<String> = p.components().map(|c| c.as_os_str().to_string_lossy().to_string()).collect();
    let k = parts.iter().rposition(|c| TOPS.iter().any(|t| c.eq_ignore_ascii_case(t)))?;
    (k + 1 < parts.len()).then(|| normalize(&parts[k..].join("/")))
}

/// The folder a `materials`/`models`/`sound` folder sits in, when the file is under one.
fn source_root(p: &Path) -> Option<PathBuf> {
    let mut d = p.parent();
    while let Some(x) = d {
        if x.file_name().is_some_and(|n| TOPS.iter().any(|t| n.to_string_lossy().eq_ignore_ascii_case(t))) {
            return x.parent().map(Path::to_path_buf);
        }
        d = x.parent();
    }
    None
}

// ------------------------------------------------------------------------------------------ .mdl header

pub struct MdlHead {
    /// models/… as the engine names it.
    pub path: String,
    pub static_prop: bool,
    pub lo: [f32; 3],
    pub hi: [f32; 3],
    /// Candidate materials (paths under materials/, no extension), one list per texture.
    pub textures: Vec<Vec<String>>,
    /// The texture names as stored (lower case, forward slashes), in table order.
    pub names: Vec<String>,
}

fn cstr(b: &[u8], at: usize) -> String {
    let s = b.get(at..).unwrap_or(&[]);
    let end = s.iter().position(|&c| c == 0).unwrap_or(s.len().min(256));
    String::from_utf8_lossy(&s[..end]).into_owned()
}

fn i32_at(b: &[u8], at: usize) -> Option<i32> {
    Some(i32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

fn f32_at(b: &[u8], at: usize) -> Option<f32> {
    Some(f32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// The studiohdr_t fields an import needs: name, flags, boxes, textures and their folders.
pub fn mdl_head(b: &[u8]) -> Result<MdlHead, String> {
    if b.get(0..4) != Some(b"IDST") {
        return Err("это не модель Source (нет метки IDST)".into());
    }
    let mut name = cstr(b, 12);
    // a name longer than 64 characters is kept in the second header
    if let (Some(h2), true) = (i32_at(b, 400).filter(|&o| o > 0), name.len() >= 63) {
        if let Some(o) = i32_at(b, h2 as usize + 20).filter(|&o| o > 0) {
            name = cstr(b, h2 as usize + o as usize);
        }
    }
    let name = normalize(&name);
    let path = if name.starts_with("models/") { name } else { format!("models/{name}") };
    let v3 = |at: usize| -> [f32; 3] { [f32_at(b, at).unwrap_or(0.0), f32_at(b, at + 4).unwrap_or(0.0), f32_at(b, at + 8).unwrap_or(0.0)] };
    let (mut lo, mut hi) = (v3(128), v3(140));
    if lo == [0.0; 3] && hi == [0.0; 3] {
        (lo, hi) = (v3(104), v3(116));
    }
    let flags = i32_at(b, 152).unwrap_or(0);
    let (nt, ti, nc, ci) = (i32_at(b, 204).unwrap_or(0), i32_at(b, 208).unwrap_or(0), i32_at(b, 212).unwrap_or(0), i32_at(b, 216).unwrap_or(0));
    let mut dirs = Vec::new();
    for k in 0..nc.clamp(0, 64) as usize {
        if let Some(o) = i32_at(b, ci as usize + k * 4) {
            dirs.push(normalize(&cstr(b, o as usize)));
        }
    }
    if dirs.is_empty() {
        dirs.push(String::new());
    }
    let mut textures = Vec::new();
    let mut names = Vec::new();
    for k in 0..nt.clamp(0, 256) as usize {
        let at = ti as usize + k * 64;
        let Some(o) = i32_at(b, at) else { break };
        let t = normalize(&cstr(b, at + o as usize));
        names.push(t.clone());
        let t = t.trim_end_matches(".vmt").to_string();
        textures.push(dirs.iter().map(|d| if d.is_empty() || d.ends_with('/') { format!("{d}{t}") } else { format!("{d}/{t}") }).collect());
    }
    Ok(MdlHead { path, static_prop: flags & 0x10 != 0, lo, hi, textures, names })
}

// ------------------------------------------------------------------------------------------ .vmt textures

/// Keys of a material that name textures.
const TEX_KEYS: &[&str] = &[
    "$basetexture", "$basetexture2", "$bumpmap", "$bumpmap2", "$normalmap", "$envmapmask", "$detail", "$blendmodulatetexture", "$phongexponenttexture",
    "$lightwarptexture", "$selfillummask", "$texture2", "$basetexture3", "$basetexture4", "$iris", "$ambientoccltexture",
    "$detail2", "$dudvmap", "$normalmap2", "$corneatexture", "$phongwarptexture", "$tintmasktexture", "$flowmap", "$flow_noise_texture", "$envmap", "$hdrcompressedtexture", "$hdrbasetexture",
    "$emissiveblendtexture", "$emissiveblendbasetexture", "$emissiveblendflowtexture", "$bumpmask", "$refracttinttexture", "$fleshinteriortexture",
    "$fleshinteriornoisetexture", "$fleshbordertexture1d", "$fleshnormaltexture", "$fleshsubsurfacetexture", "$fleshcubetexture",
];

fn norm_tex(v: &str) -> String {
    normalize(v.trim()).trim_start_matches("materials/").trim_end_matches(".vtf").to_string()
}

/// Keys of a material whose string values never name a `.vtf` texture.
const NON_TEX_KEYS: &[&str] = &[
    "$surfaceprop", "$surfaceprop2",
    "$bottommaterial", "$underwateroverlay", "$crackmaterial", "$fallbackmaterial",
];

/// Keys emitted by [`dx12_pbr_vmt`] or the ground-blend writer for a generated `<material>_pbr.vmt`.
const OWN_PBR_KEYS: &[&str] = &[
    "$basetexture", "$bumpmap", "$mraotexture", "$envmap", "$surfaceprop",
    "$parallax", "$parallaxdepth", "$parallaxcenter",
    "$basetexture2", "$surfaceprop2", "$basetexturetransform", "$basetexturetransform2",
    "$bumpmap2", "$mraotexture2",
];

/// Render-target / procedural names such as `_rt_camera`: leading underscore with no folder slash.
fn is_render_target(v: &str) -> bool {
    let t = v.trim();
    t.starts_with('_') && !t.contains(['/', '\\'])
}

/// True when a raw path value from a `.vmt` is absolute, rooted, has a Windows drive letter, or contains `..`.
fn unsafe_vmt_path(raw: &str) -> bool {
    let t = raw.trim();
    if t.is_empty() {
        return false;
    }
    if t.starts_with(['/', '\\']) || Path::new(t).is_absolute() {
        return true;
    }
    if t.len() >= 2 && t.as_bytes()[0].is_ascii_alphabetic() && t.as_bytes()[1] == b':' {
        return true;
    }
    t.replace('\\', "/").split('/').any(|p| p == "..")
}

/// Values that cannot name a `.vtf` file (numbers, vectors, colour triplets, render targets, shader vars).
fn skip_tex_candidate(v: &str) -> bool {
    let t = v.trim();
    if t.is_empty() || is_render_target(t) || t.eq_ignore_ascii_case("env_cubemap") {
        return true;
    }
    if t.starts_with(['[', '{', '$', '%']) {
        return true;
    }
    if t.parse::<f32>().is_ok() || t.split_whitespace().all(|w| w.parse::<f32>().is_ok()) {
        return true;
    }
    t.to_ascii_lowercase().ends_with(".vmt")
}

/// True when `key` is a DirectX-level conditional block name (`>=DX120`, `==DX120`, `<dx90`, `>=dx90_20b`, ...).
fn is_dx_block(key: &str) -> bool {
    let k = key.trim().to_ascii_lowercase();
    let rest = ["<=", ">=", "==", "<", ">"].iter().find_map(|o| k.strip_prefix(o)).unwrap_or(k.as_str());
    let Some(digits) = rest.strip_prefix("dx") else {
        return false;
    };
    let num = digits.strip_suffix("_20b").unwrap_or(digits);
    !num.is_empty() && num.bytes().all(|b| b.is_ascii_digit())
}

/// True when `text` is a generated `<material>_pbr.vmt`: a single `PBR_Brush` block containing only the
/// keys [`dx12_pbr_vmt`] emits (with any string values). Hand-written companions return false.
pub fn is_own_pbr_vmt(text: &str) -> bool {
    let nodes = crate::kv::parse(text);
    let [root] = nodes.as_slice() else {
        return false;
    };
    if !root.key.eq_ignore_ascii_case("pbr_brush") || !matches!(root.value, crate::kv::Value::Block(_)) {
        return false;
    }
    let children = root.children();
    !children.is_empty()
        && children
            .iter()
            .all(|c| c.str().is_some() && OWN_PBR_KEYS.contains(&c.key.to_ascii_lowercase().as_str()))
}

/// Texture paths (under materials/, no extension) a .vmt names, and a material it includes (patch shader).
pub fn vmt_refs(text: &str) -> (Vec<String>, Option<String>) {
    vmt_refs_with(text, |_| false)
}

/// Like [`vmt_refs`], also taking every other key of the material whose value points to an existing
/// `materials/<value>.vtf` according to `exists` (so textures named by mod shaders such as `$mraotexture` are
/// packed too, while missing known keys under [`TEX_KEYS`] are still returned). Non-texture keys
/// (`$surfaceprop`, material keys, `%*` except `%tooltexture`, `Proxies`) are skipped; textures under known
/// keys inside conditional blocks (`>=DX120`, `<dx90`, ...) are included.
pub fn vmt_refs_with(text: &str, mut exists: impl FnMut(&str) -> bool) -> (Vec<String>, Option<String>) {
    let nodes = crate::kv::parse(text);
    let mut tex = Vec::new();
    let mut include = None;
    fn walk(n: &crate::kv::Node, tex: &mut Vec<String>, include: &mut Option<String>, exists: &mut impl FnMut(&str) -> bool) {
        for c in n.children() {
            if let Some(v) = c.str() {
                let k = c.key.to_ascii_lowercase();
                if k == "include" {
                    if !unsafe_vmt_path(v) {
                        let inc = normalize(v).trim_start_matches("materials/").trim_end_matches(".vmt").to_string();
                        if !inc.is_empty() && crate::vfs::safe_rel(&format!("materials/{inc}.vmt")) {
                            *include = Some(inc);
                        }
                    }
                } else if NON_TEX_KEYS.contains(&k.as_str()) || (k.starts_with('%') && k != "%tooltexture") {
                    continue;
                } else if TEX_KEYS.contains(&k.as_str()) {
                    // `$envmap env_cubemap` names no file: the map's reflection points stand in
                    if !v.trim().is_empty() && !is_render_target(v) && !v.trim().eq_ignore_ascii_case("env_cubemap") && !unsafe_vmt_path(v) {
                        let t = norm_tex(v);
                        if !t.is_empty() && crate::vfs::safe_rel(&format!("materials/{t}.vtf")) && !tex.contains(&t) {
                            tex.push(t);
                        }
                    }
                } else if !skip_tex_candidate(v) && !unsafe_vmt_path(v) {
                    let t = norm_tex(v);
                    if !t.is_empty() && crate::vfs::safe_rel(&format!("materials/{t}.vtf")) && !tex.contains(&t) && exists(&format!("materials/{t}.vtf")) {
                        tex.push(t);
                    }
                }
            } else if !c.key.eq_ignore_ascii_case("proxies") {
                walk(c, tex, include, exists);
            }
        }
    }
    for n in &nodes {
        walk(n, &mut tex, &mut include, &mut exists);
    }
    (tex, include)
}

/// Other materials a .vmt names: the underside of a water, the overlay seen from under it, a fallback.
pub fn vmt_materials(text: &str) -> Vec<String> {
    fn walk(n: &crate::kv::Node, out: &mut Vec<String>) {
        for c in n.children() {
            match c.str() {
                Some(v)
                    if ["$bottommaterial", "$underwateroverlay", "$crackmaterial", "$fallbackmaterial"]
                        .iter()
                        .any(|k| c.key.eq_ignore_ascii_case(k))
                        && !v.trim().is_empty()
                        && !unsafe_vmt_path(v) =>
                {
                    let m = normalize(v.trim()).trim_start_matches("materials/").trim_end_matches(".vmt").to_string();
                    if !m.is_empty() && crate::vfs::safe_rel(&format!("materials/{m}.vmt")) && !out.contains(&m) {
                        out.push(m);
                    }
                }
                Some(_) => {}
                None if !c.key.eq_ignore_ascii_case("proxies") => walk(c, out),
                None => {}
            }
        }
    }
    let mut out = Vec::new();
    for n in &crate::kv::parse(text) {
        walk(n, &mut out);
    }
    out
}

/// Materials named by `$fallbackmaterial` inside a DirectX-level conditional block of a `.vmt`.
pub fn vmt_dx_fallbacks(text: &str) -> Vec<String> {
    fn walk(n: &crate::kv::Node, in_dx: bool, out: &mut Vec<String>) {
        for c in n.children() {
            match c.str() {
                Some(v) if in_dx && c.key.eq_ignore_ascii_case("$fallbackmaterial") && !v.trim().is_empty() && !unsafe_vmt_path(v) => {
                    let m = normalize(v.trim()).trim_start_matches("materials/").trim_end_matches(".vmt").to_string();
                    if !m.is_empty() && crate::vfs::safe_rel(&format!("materials/{m}.vmt")) && !out.contains(&m) {
                        out.push(m);
                    }
                }
                Some(_) => {}
                None if !c.key.eq_ignore_ascii_case("proxies") => walk(c, in_dx || is_dx_block(&c.key), out),
                None => {}
            }
        }
    }
    let mut out = Vec::new();
    for n in &crate::kv::parse(text) {
        walk(n, false, &mut out);
    }
    out
}

/// Materials named by `$fallbackmaterial` anywhere in a `.vmt` (including inside conditional blocks).
pub fn vmt_fallbacks(text: &str) -> Vec<String> {
    fn walk(n: &crate::kv::Node, out: &mut Vec<String>) {
        for c in n.children() {
            match c.str() {
                Some(v) if c.key.eq_ignore_ascii_case("$fallbackmaterial") && !v.trim().is_empty() && !unsafe_vmt_path(v) => {
                    let m = normalize(v.trim()).trim_start_matches("materials/").trim_end_matches(".vmt").to_string();
                    if !m.is_empty() && crate::vfs::safe_rel(&format!("materials/{m}.vmt")) && !out.contains(&m) {
                        out.push(m);
                    }
                }
                Some(_) => {}
                None if !c.key.eq_ignore_ascii_case("proxies") => walk(c, out),
                None => {}
            }
        }
    }
    let mut out = Vec::new();
    for n in &crate::kv::parse(text) {
        walk(n, &mut out);
    }
    out
}

/// True when `material` (under `materials/`, no `.vmt`) is a generated companion `<base>_pbr` file whose
/// text matches [`is_own_pbr_vmt`] and whose base `<base>.vmt` names it in `$fallbackmaterial` inside a
/// DirectX-level conditional block. Such files are part files of their base material and must not be shown
/// to the user as materials of their own.
pub fn is_pbr_part(material: &str, mut read_vmt: impl FnMut(&str) -> Option<String>) -> bool {
    let m = normalize(material).trim_start_matches("materials/").trim_end_matches(".vmt").to_string();
    let Some(base) = m.strip_suffix("_pbr") else {
        return false;
    };
    if base.is_empty() {
        return false;
    }
    let Some(pbr_text) = read_vmt(&m) else {
        return false;
    };
    if !is_own_pbr_vmt(&pbr_text) {
        return false;
    }
    read_vmt(base).is_some_and(|text| vmt_dx_fallbacks(&text).iter().any(|f| f == &m))
}

// ------------------------------------------------------------------------------------------ the plan

/// One file to copy into the project.
#[derive(Clone, Debug)]
pub struct Copy {
    pub src: PathBuf,
    pub rel: String,
}

#[derive(Default, Debug)]
pub struct Plan {
    pub copies: Vec<Copy>,
    /// Pictures and loose textures that become materials through the card.
    pub images: Vec<PathBuf>,
    /// File name and the reason it was not taken, in plain words.
    pub refused: Vec<(String, String)>,
    pub notes: Vec<String>,
}

fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| p.display().to_string())
}

fn walk_files(p: &Path, out: &mut Vec<PathBuf>) {
    if p.is_dir() {
        if let Ok(rd) = std::fs::read_dir(p) {
            let mut v: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
            v.sort();
            for x in v {
                walk_files(&x, out);
            }
        }
    } else {
        out.push(p.to_path_buf());
    }
}

/// The sample rate and format of a WAV, when it is one the game cannot play.
fn wav_problem(b: &[u8]) -> Option<String> {
    if b.get(0..4) != Some(b"RIFF") || b.get(8..12) != Some(b"WAVE") {
        return Some("это не звук WAV".into());
    }
    let mut at = 12;
    while at + 8 <= b.len() {
        let id = &b[at..at + 4];
        let len = u32::from_le_bytes(b[at + 4..at + 8].try_into().unwrap()) as usize;
        if id == b"fmt " {
            let fmt = u16::from_le_bytes(b.get(at + 8..at + 10)?.try_into().unwrap());
            let rate = u32::from_le_bytes(b.get(at + 12..at + 16)?.try_into().unwrap());
            let bits = u16::from_le_bytes(b.get(at + 22..at + 24)?.try_into().unwrap());
            if ![11025, 22050, 44100].contains(&rate) {
                return Some(format!("частота {rate} Гц — игра правильно играет только 44100, 22050 или 11025 Гц; пересохраните звук с частотой 44100"));
            }
            if !(fmt == 1 && (bits == 16 || bits == 8) || fmt == 2) {
                return Some("формат звука не PCM 16 бит — пересохраните его как обычный WAV 16 бит".into());
            }
            return None;
        }
        at += 8 + len + (len & 1);
    }
    Some("в файле WAV нет описания формата".into())
}

/// Raw dependency paths in a `.vmt` that are absolute, rooted, have a drive letter, or contain `..`.
fn unsafe_vmt_deps(text: &str) -> Vec<String> {
    fn walk(n: &crate::kv::Node, out: &mut Vec<String>) {
        for c in n.children() {
            if let Some(v) = c.str() {
                let k = c.key.to_ascii_lowercase();
                let is_mat = k == "include"
                    || matches!(k.as_str(), "$bottommaterial" | "$underwateroverlay" | "$crackmaterial" | "$fallbackmaterial");
                let is_tex = TEX_KEYS.contains(&k.as_str())
                    || (!NON_TEX_KEYS.contains(&k.as_str())
                        && !(k.starts_with('%') && k != "%tooltexture")
                        && !skip_tex_candidate(v));
                if (is_mat || is_tex) && unsafe_vmt_path(v) {
                    let s = v.trim().to_string();
                    if !out.contains(&s) {
                        out.push(s);
                    }
                }
            } else if !c.key.eq_ignore_ascii_case("proxies") {
                walk(c, out);
            }
        }
    }
    let mut out = Vec::new();
    for n in &crate::kv::parse(text) {
        walk(n, &mut out);
    }
    out
}

/// Non-None when copying `src` to `rel` would overwrite an existing project or game file whose bytes differ.
fn dep_conflict(vfs: &Vfs, rel: &str, src: &Path) -> Option<String> {
    if vfs.is_project(rel) {
        let same = vfs.read(rel).zip(std::fs::read(src).ok()).is_some_and(|(a, b)| a == b);
        (!same).then(|| format!("файл {rel} уже есть в проекте с другим содержимым — оставлен прежний"))
    } else if vfs.game_has(rel) {
        let same = vfs.read(rel).zip(std::fs::read(src).ok()).is_some_and(|(a, b)| a == b);
        (!same).then(|| format!("файл {rel} уже есть в игре — у своего должно быть другое имя"))
    } else {
        None
    }
}

/// Works out where every dropped file goes. `own` names the project's folder inside materials/ and sound/ for files
/// that do not say where they belong.
pub fn plan(paths: &[PathBuf], vfs: &Vfs, own: &str) -> Plan {
    let mut files = Vec::new();
    for p in paths {
        walk_files(p, &mut files);
    }
    let mut plan = Plan::default();
    // every file of the drop by its game path, so a model finds its parts and materials among them
    let dropped: Vec<(PathBuf, Option<String>)> = files.iter().map(|f| (f.clone(), game_rel(f))).collect();
    let in_drop = |rel: &str| dropped.iter().find(|(_, r)| r.as_deref() == Some(rel)).map(|(p, _)| p.clone());
    let mut taken: BTreeSet<String> = BTreeSet::new();
    let mut push = |plan: &mut Plan, src: PathBuf, rel: String| {
        if crate::vfs::safe_rel(&rel) && taken.insert(rel.clone()) {
            plan.copies.push(Copy { src, rel });
        }
    };
    // a material and the textures (plus fallback/companion materials) it names, found in the drop, beside the file or in the folder it came from
    #[allow(clippy::too_many_arguments)]
    fn find_material_rec(
        m: &str,
        near: Option<&Path>,
        root: Option<&Path>,
        depth: u32,
        dropped: &[(PathBuf, Option<String>)],
        vfs: &Vfs,
        seen: &mut BTreeSet<String>,
        refused: &mut Vec<(String, String)>,
    ) -> Option<Vec<(PathBuf, String)>> {
        let vmt_rel = format!("materials/{m}.vmt");
        if !crate::vfs::safe_rel(&vmt_rel) {
            refused.push((format!("{m}.vmt"), format!("недопустимый путь «{m}» в материале")));
            return Some(Vec::new());
        }
        if depth > 4 || !seen.insert(vmt_rel.clone()) {
            return Some(Vec::new());
        }
        let in_drop = |rel: &str| dropped.iter().find(|(_, r)| r.as_deref() == Some(rel)).map(|(p, _)| p.clone());
        let m_stem = m.rsplit('/').next().unwrap_or(m);
        let src = in_drop(&vmt_rel)
            .or_else(|| root.map(|r| r.join(&vmt_rel)).filter(|p| p.is_file()))
            .or_else(|| (depth > 0).then(|| near.map(|d| d.join(format!("{m_stem}.vmt"))).filter(|p| p.is_file())).flatten());
        let Some(src) = src else { return vfs.exists(&vmt_rel).then(Vec::new) };
        if depth > 0 {
            if let Some(why) = dep_conflict(vfs, &vmt_rel, &src) {
                refused.push((file_name(&src), why));
                return Some(Vec::new());
            }
        }
        let mut out = vec![(src.clone(), vmt_rel)];
        let text = std::fs::read_to_string(&src).unwrap_or_default();
        for bad in unsafe_vmt_deps(&text) {
            refused.push((file_name(&src), format!("недопустимый путь «{bad}» в материале")));
        }
        let has_vtf = |rel: &str| {
            if !crate::vfs::safe_rel(rel) {
                return false;
            }
            let stem = rel.rsplit('/').next().unwrap_or(rel);
            in_drop(rel).is_some()
                || root.is_some_and(|r| r.join(rel).is_file())
                || src.parent().is_some_and(|d| d.join(stem).is_file())
                || near.is_some_and(|d| d.join(stem).is_file())
                || vfs.exists(rel)
        };
        for t in vmt_refs_with(&text, has_vtf).0 {
            let rel = format!("materials/{t}.vtf");
            if !crate::vfs::safe_rel(&rel) {
                refused.push((file_name(&src), format!("недопустимый путь «{t}» в материале")));
                continue;
            }
            let stem = t.rsplit('/').next().unwrap_or(&t).to_string();
            let found = in_drop(&rel)
                .or_else(|| root.map(|r| r.join(&rel)).filter(|p| p.is_file()))
                .or_else(|| src.parent().map(|d| d.join(format!("{stem}.vtf"))).filter(|p| p.is_file()))
                .or_else(|| near.map(|d| d.join(format!("{stem}.vtf"))).filter(|p| p.is_file()));
            match found {
                Some(f) => {
                    if let Some(why) = dep_conflict(vfs, &rel, &f) {
                        refused.push((file_name(&f), why));
                    } else {
                        out.push((f, rel));
                    }
                }
                None if vfs.exists(&rel) => {}
                None => return None,
            }
        }
        for sub in vmt_materials(&text) {
            if let Some(extra) = find_material_rec(&sub, src.parent().or(near), root, depth + 1, dropped, vfs, seen, refused) {
                out.extend(extra);
            }
        }
        Some(out)
    }
    let find_material = |m: &str, near: Option<&Path>, root: Option<&Path>, refused: &mut Vec<(String, String)>| -> Option<Vec<(PathBuf, String)>> {
        let mut seen = BTreeSet::new();
        find_material_rec(m, near, root, 0, &dropped, vfs, &mut seen, refused)
    };
    for f in &files {
        let e = ext_of(f);
        let name = file_name(f);
        match e.as_str() {
            "mdl" => {
                let b = match std::fs::read(f) {
                    Ok(b) => b,
                    Err(err) => {
                        plan.refused.push((name, format!("не читается: {err}")));
                        continue;
                    }
                };
                let h = match mdl_head(&b) {
                    Ok(h) => h,
                    Err(err) => {
                        plan.refused.push((name, err));
                        continue;
                    }
                };
                let stem = f.with_extension("");
                let base = h.path.trim_end_matches(".mdl").to_string();
                let part = |p: &str| PathBuf::from(format!("{}.{p}", stem.display()));
                let mut missing = Vec::new();
                if !part("vvd").is_file() {
                    missing.push(format!("{}.vvd", file_name(&stem)));
                }
                if !["dx90.vtx", "vtx", "dx80.vtx", "sw.vtx"].iter().any(|p| part(p).is_file()) {
                    missing.push(format!("{}.dx90.vtx", file_name(&stem)));
                }
                let root = source_root(f);
                let mut mats = Vec::new();
                for cands in &h.textures {
                    let got = cands.iter().find_map(|c| find_material(c, f.parent(), root.as_deref(), &mut plan.refused));
                    match got {
                        Some(v) => mats.extend(v),
                        None => missing.push(format!("материал {}", cands.first().cloned().unwrap_or_default())),
                    }
                }
                if !missing.is_empty() {
                    plan.refused.push((name, format!("не хватает файлов: {}. Перетащите их вместе с моделью (или всю папку с models и materials).", missing.join(", "))));
                    continue;
                }
                if vfs.game_has(&h.path) && !vfs.is_project(&h.path) {
                    plan.refused.push((name, format!("модель {} уже есть в игре — у своей должно быть другое имя", h.path)));
                    continue;
                }
                push(&mut plan, f.clone(), h.path.clone());
                for p in MODEL_PARTS {
                    if part(p).is_file() {
                        push(&mut plan, part(p), format!("{base}.{p}"));
                    }
                }
                for (s, r) in mats {
                    push(&mut plan, s, r);
                }
            }
            p if MODEL_PARTS.contains(&p) => {
                // taken with its .mdl; alone it is no use
                let _ = p;
                let base = |x: &Path| x.file_name().map(|n| n.to_string_lossy().to_ascii_lowercase()).and_then(|n| n.split('.').next().map(String::from));
                if !files.iter().any(|x| ext_of(x) == "mdl" && x.parent() == f.parent() && base(x) == base(f)) {
                    plan.refused.push((name, "это часть модели — перетащите её вместе с файлом .mdl".into()));
                }
            }
            "vmt" => {
                let text = std::fs::read_to_string(f).unwrap_or_default();
                for bad in unsafe_vmt_deps(&text) {
                    plan.refused.push((name.clone(), format!("недопустимый путь «{bad}» в материале")));
                }
                let has_vtf = |rel: &str| {
                    if !crate::vfs::safe_rel(rel) {
                        return false;
                    }
                    let stem = rel.rsplit('/').next().unwrap_or(rel);
                    in_drop(rel).is_some()
                        || source_root(f).is_some_and(|r| r.join(rel).is_file())
                        || f.parent().is_some_and(|d| d.join(stem).is_file())
                        || vfs.exists(rel)
                };
                let (tex, _) = vmt_refs_with(&text, has_vtf);
                let stem = f.file_stem().map(|s| s.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
                let rel = game_rel(f).unwrap_or_else(|| {
                    let dir = tex.first().and_then(|t| t.rsplit_once('/')).map(|(d, _)| d.to_string()).unwrap_or_else(|| own.to_string());
                    format!("materials/{dir}/{stem}.vmt")
                });
                let m = rel.trim_start_matches("materials/").trim_end_matches(".vmt").to_string();
                if vfs.game_has(&rel) && !vfs.is_project(&rel) {
                    plan.refused.push((name, format!("материал {m} уже есть в игре — у своего должно быть другое имя")));
                    continue;
                }
                let mut missing = Vec::new();
                let mut parts = Vec::new();
                for t in tex {
                    let trel = format!("materials/{t}.vtf");
                    if !crate::vfs::safe_rel(&trel) {
                        plan.refused.push((name.clone(), format!("недопустимый путь «{t}» в материале")));
                        continue;
                    }
                    let tstem = t.rsplit('/').next().unwrap_or(&t).to_string();
                    let found = in_drop(&trel).or_else(|| source_root(f).map(|r| r.join(&trel)).filter(|p| p.is_file())).or_else(|| f.parent().map(|d| d.join(format!("{tstem}.vtf"))).filter(|p| p.is_file()));
                    match found {
                        Some(s) => {
                            if let Some(why) = dep_conflict(vfs, &trel, &s) {
                                plan.refused.push((file_name(&s), why));
                            } else {
                                parts.push((s, trel));
                            }
                        }
                        None if vfs.exists(&trel) => {}
                        None => missing.push(format!("{tstem}.vtf")),
                    }
                }
                if !missing.is_empty() {
                    plan.refused.push((name, format!("не хватает текстур: {}. Положите их рядом с материалом.", missing.join(", "))));
                    continue;
                }
                let mut seen = BTreeSet::from([rel.clone()]);
                for sub in vmt_materials(&text) {
                    if let Some(extra) = find_material_rec(&sub, f.parent(), source_root(f).as_deref(), 1, &dropped, vfs, &mut seen, &mut plan.refused) {
                        parts.extend(extra);
                    }
                }
                push(&mut plan, f.clone(), rel);
                for (s, r) in parts {
                    push(&mut plan, s, r);
                }
            }
            "vtf" => match game_rel(f) {
                Some(rel) => push(&mut plan, f.clone(), rel),
                None => {
                    // a texture that is not part of a material set: it is taken like a picture
                    let named = files.iter().any(|x| ext_of(x) == "vmt");
                    if !named {
                        plan.images.push(f.clone());
                    }
                }
            },
            s if SOUND_EXT.contains(&s) => {
                if s == "wav" {
                    if let Some(why) = std::fs::read(f).ok().and_then(|b| wav_problem(&b)) {
                        plan.refused.push((name, why));
                        continue;
                    }
                }
                let rel = game_rel(f).unwrap_or_else(|| format!("sound/{own}/{}", slug(&f.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default()) + "." + s));
                if vfs.game_has(&rel) && !vfs.is_project(&rel) {
                    plan.refused.push((name, format!("звук {rel} уже есть в игре — у своего должно быть другое имя")));
                    continue;
                }
                push(&mut plan, f.clone(), rel);
            }
            i if IMAGE_EXT.contains(&i) => plan.images.push(f.clone()),
            _ => plan.refused.push((name, "такие файлы карте не нужны: подходят картинки, модели (.mdl), материалы (.vmt, .vtf) и звуки (.wav, .mp3)".into())),
        }
    }
    plan
}

/// Copies the planned files; a file already there with the same bytes is left alone.
pub fn copy_all(root: &Path, plan: &Plan) -> Result<Vec<String>, String> {
    let mut done = Vec::new();
    for c in &plan.copies {
        if !crate::vfs::safe_rel(&c.rel) {
            return Err(format!("недопустимый путь: {}", c.rel));
        }
        let dst = root.join(&c.rel);
        let same = std::fs::read(&dst).ok().zip(std::fs::read(&c.src).ok()).is_some_and(|(a, b)| a == b);
        if !same {
            if let Some(d) = dst.parent() {
                std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
            }
            std::fs::copy(&c.src, &dst).map_err(|e| format!("{} → {}: {e}", c.src.display(), dst.display()))?;
        }
        done.push(c.rel.clone());
    }
    Ok(done)
}

// ------------------------------------------------------------------------------------------ pictures

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Use {
    /// LightmappedGeneric: walls, floors, roofs.
    Wall,
    /// WorldVertexTransition: two textures for terrain painting.
    Ground,
    /// An overlay picture laid on a wall without cutting it: a window, a sign, a stain.
    Sticker,
    /// The sky round the whole map: six faces under materials/skybox, from a panorama or six pictures.
    Sky,
}

/// Sky faces in the order the editor writes them, as the engine names them: rt is +X, ft -Y, lf -X, bk +Y.
pub const SKY_SIDES: [&str; 6] = ["rt", "ft", "lf", "bk", "up", "dn"];

/// Which sky face a picture is by the end of its name: «nebo_ft», «sky-front», «небо верх».
pub fn side_of(stem: &str) -> Option<usize> {
    let s = stem.trim().to_lowercase();
    let last = s.rsplit(|c: char| !c.is_alphanumeric()).next().unwrap_or(&s);
    const WORDS: [&[&str]; 6] = [
        &["rt", "right", "право", "справа"],
        &["ft", "front", "перед", "спереди"],
        &["lf", "left", "лево", "слева"],
        &["bk", "back", "зад", "сзади"],
        &["up", "top", "верх", "сверху"],
        &["dn", "down", "bottom", "низ", "снизу"],
    ];
    if let Some(k) = WORDS.iter().position(|w| w.contains(&last)) {
        return Some(k);
    }
    // «skyrt»: the engine's own way, the side glued to the name
    (last.len() > 2).then(|| SKY_SIDES.iter().position(|x| last.ends_with(x))).flatten()
}

/// A panorama shot all round (twice as wide as high: the middle of the picture straight ahead, its top straight up)
/// cut into the six faces, `side` points square, in [`SKY_SIDES`] order. Each face is seen from inside the sky:
/// the right side faces run on into each other the way the picture runs on to its right.
pub fn sky_faces(pano: &image::RgbaImage, side: u32) -> Vec<image::RgbaImage> {
    let (w, h) = (pano.width() as f32, pano.height() as f32);
    let dir = |face: usize, a: f32, b: f32| -> [f32; 3] {
        // a runs right across the face, b down it
        match face {
            0 => [1.0, -a, -b],
            1 => [-a, -1.0, -b],
            2 => [-1.0, a, -b],
            3 => [a, 1.0, -b],
            4 => [b, -a, 1.0],
            _ => [-b, -a, -1.0],
        }
    };
    let sample = |u: f32, v: f32| -> [f32; 4] {
        // bilinear, wrapping round the circle and held at the poles
        let x = u * w - 0.5;
        let y = (v * h - 0.5).clamp(0.0, h - 1.0);
        let (x0, y0) = (x.floor(), y.floor());
        let (fx, fy) = (x - x0, y - y0);
        let px = |xi: f32, yi: f32| pano.get_pixel((xi.rem_euclid(w)) as u32 % pano.width(), (yi.min(h - 1.0)) as u32).0;
        let (p00, p10, p01, p11) = (px(x0, y0), px(x0 + 1.0, y0), px(x0, y0 + 1.0), px(x0 + 1.0, y0 + 1.0));
        let mut out = [0.0; 4];
        for c in 0..4 {
            let top = p00[c] as f32 * (1.0 - fx) + p10[c] as f32 * fx;
            let bot = p01[c] as f32 * (1.0 - fx) + p11[c] as f32 * fx;
            out[c] = top * (1.0 - fy) + bot * fy;
        }
        out
    };
    (0..6)
        .map(|face| {
            image::RgbaImage::from_fn(side, side, |i, j| {
                let a = (i as f32 + 0.5) / side as f32 * 2.0 - 1.0;
                let b = (j as f32 + 0.5) / side as f32 * 2.0 - 1.0;
                let d = dir(face, a, b);
                let len = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
                // straight ahead (+X) is the middle of the picture; turning right (towards -Y) goes right in it
                let lon = d[1].atan2(d[0]);
                let lat = (d[2] / len).asin();
                let u = 0.5 - lon / std::f32::consts::TAU;
                let v = 0.5 - lat / std::f32::consts::PI;
                let c = sample(u.rem_euclid(1.0), v.clamp(0.0, 1.0));
                image::Rgba([c[0].round() as u8, c[1].round() as u8, c[2].round() as u8, 255])
            })
        })
        .collect()
}

/// The sky files: six faces, each a VTF and an UnlitGeneric material that fog passes by. The panorama is kept.
fn write_sky(home: &Path, job: &MaterialJob, write: &mut impl FnMut(&str, &[u8]) -> Result<(), String>) -> Result<(), String> {
    let faces = if job.sides.len() == 6 {
        let pics: Vec<image::RgbaImage> = job.sides.iter().map(|p| load_picture(p)).collect::<Result<_, _>>()?;
        let side = super::vtf::target_side(pics[0].width().max(pics[0].height()));
        pics.into_iter().map(|p| if p.dimensions() == (side, side) { p } else { image::imageops::resize(&p, side, side, image::imageops::FilterType::Lanczos3) }).collect()
    } else {
        let pano = load_picture(&job.image)?;
        // a quarter of the way round is one face
        let side = super::vtf::target_side(pano.width() / 4).max(64);
        sky_faces(&pano, side)
    };
    for (img, suf) in faces.iter().zip(SKY_SIDES) {
        let m = format!("{}{suf}", job.material);
        write(&format!("materials/{m}.vtf"), &super::vtf::encode_sky(img))?;
        let vmt = format!("\"UnlitGeneric\"\r\n{{\r\n\t\"$basetexture\" \"{m}\"\r\n\t\"$nofog\" \"1\"\r\n\t\"$ignorez\" \"1\"\r\n}}\r\n");
        write(&format!("materials/{m}.vmt"), vmt.as_bytes())?;
    }
    if job.sides.is_empty() {
        keep_source(home, &job.image, &job.material, write)?;
    }
    Ok(())
}

/// What the transparent parts of a picture do.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Clear {
    /// Drawn as they are: the picture's colour, no holes.
    #[default]
    None,
    /// Holes with sharp edges (`$alphatest`): leaves, fences, grates. Cheap and sorts right.
    Cut,
    /// See-through by the amount of transparency (`$translucent`): glass, smoke.
    Soft,
}

/// Footstep and impact sound of a material, in the words on the card.
pub const SURFACES: &[(&str, &str)] = &[
    ("brick", "кирпич"),
    ("concrete", "бетон"),
    ("wood", "дерево"),
    ("metal", "металл"),
    ("glass", "стекло"),
    ("plaster", "штукатурка"),
    ("rock", "камень"),
    ("tile", "плитка"),
    ("dirt", "земля"),
    ("grass", "трава"),
    ("gravel", "гравий"),
    ("sand", "песок"),
    ("snow", "снег"),
    ("mud", "грязь"),
];

/// A guess from the file name; stone when nothing matches.
pub fn guess_surface(name: &str, usage: Use) -> &'static str {
    let n = name.to_lowercase();
    for (k, words) in [
        ("glass", &["glass", "window", "стекл", "окн"][..]),
        ("brick", &["brick", "кирпич"][..]),
        ("concrete", &["concrete", "бетон"][..]),
        ("plaster", &["plaster", "штукатур", "побел"][..]),
        ("tile", &["tile", "плитк", "кафел"][..]),
        ("wood", &["wood", "plank", "board", "дерев", "доск", "брус"][..]),
        ("grass", &["grass", "трав", "moss", "мох"][..]),
        ("gravel", &["gravel", "гравий", "pebble", "галь"][..]),
        ("sand", &["sand", "песок", "песк"][..]),
        ("mud", &["mud", "грязь"][..]),
        ("snow", &["snow", "снег"][..]),
        ("metal", &["metal", "iron", "желез", "метал"][..]),
        ("dirt", &["dirt", "soil", "ground", "земл", "почв"][..]),
    ] {
        if words.iter().any(|w| n.contains(w)) {
            return k;
        }
    }
    if usage == Use::Ground { "dirt" } else { "rock" }
}

/// Where the second texture of a ground blend comes from.
#[derive(Clone, Debug, PartialEq)]
pub enum Second {
    Image(PathBuf),
    /// A texture the game or project already has (path under materials/, no extension).
    Texture(String),
}

/// Extra maps of a texture set beside the colour picture (`MaterialJob::image`).
#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct TexMaps {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normal: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roughness: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ao: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metal: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arm: Option<PathBuf>,
    /// True when the normal map is OpenGL (Y up, green channel flipped to DirectX on encode).
    #[serde(default)]
    pub normal_gl: bool,
}

impl TexMaps {
    pub fn is_empty(&self) -> bool {
        self.normal.is_none()
            && self.roughness.is_none()
            && self.ao.is_none()
            && self.height.is_none()
            && self.metal.is_none()
            && self.arm.is_none()
    }
}

#[derive(Clone, Debug)]
pub struct MaterialJob {
    pub image: PathBuf,
    /// Under materials/, no extension: rh_<project>/<name>.
    pub material: String,
    pub usage: Use,
    pub second: Option<Second>,
    pub surface: String,
    pub clear: Clear,
    /// Lit by itself in the dark (`$selfillum`; the opaque parts glow when the picture has transparent ones).
    pub glow: bool,
    /// «Объёмная поверхность»: a relief map made from the picture, at this strength.
    pub relief: Option<f32>,
    /// «Блестит»: reflects the nearest reflection point (`$envmap env_cubemap`).
    pub shiny: bool,
    /// «Зернистость вблизи»: the game's own fine noise over the picture up close (`$detail`).
    pub grain: bool,
    /// «Движется»: the picture flows or turns on its face.
    pub motion: Motion,
    /// The sky's six pictures in [`SKY_SIDES`] order; empty: `image` is a panorama.
    pub sides: Vec<PathBuf>,
    /// «Одна анимация»: frames a second, with the frames after the picture's own (a GIF has them inside).
    pub anim: Option<Anim>,
    /// A copy of a game material: its material text with this picture in place of its own, and the colour turned.
    pub copy: Option<CopyJob>,
    /// Extra maps of a texture set (`Use::Wall` only): normal, roughness, AO, height, metalness, ARM.
    pub set: Option<TexMaps>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Anim {
    pub fps: f32,
    /// Pictures that follow the first one, each a frame.
    pub frames: Vec<PathBuf>,
}

#[derive(Clone, Debug)]
pub struct CopyJob {
    /// The material text; None keeps the copy's own, read when the pack is held (the game it came from may be off).
    pub vmt: Option<String>,
    pub tone: super::recolor::Tone,
}

/// How a picture moves on its face, the way the game's material proxies move it.
#[derive(Clone, Copy, Debug, PartialEq, Default, serde::Serialize, serde::Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Motion {
    #[default]
    Still,
    /// TextureScroll: `angle` in degrees of the texture's own axes (0 = along u), `speed` in picture widths a second.
    Flow { angle: f32, speed: f32 },
    /// LinearRamp into TextureTransform: degrees a second about the picture's middle.
    Spin { speed: f32 },
}

impl Motion {
    /// Back from the movement a material makes ([`crate::material::parse_motion`]).
    pub fn of(m: [f32; 3]) -> Motion {
        if m[2] != 0.0 {
            Motion::Spin { speed: m[2] }
        } else {
            Motion::Flow { angle: m[1].atan2(m[0]).to_degrees().rem_euclid(360.0), speed: m[0].hypot(m[1]) }
        }
    }

    /// The material lines and the proxies that move the picture (and its relief map with it).
    fn vmt(&self, relief: bool) -> (String, String) {
        let vars: &[&str] = if relief { &["$basetexturetransform", "$bumptransform"] } else { &["$basetexturetransform"] };
        match *self {
            Motion::Still => (String::new(), String::new()),
            Motion::Flow { angle, speed } => {
                let mut p = String::new();
                for v in vars {
                    p += &format!("\t\t\"TextureScroll\"\r\n\t\t{{\r\n\t\t\t\"texturescrollvar\" \"{v}\"\r\n\t\t\t\"texturescrollrate\" \"{speed:.3}\"\r\n\t\t\t\"texturescrollangle\" \"{angle:.1}\"\r\n\t\t}}\r\n");
                }
                (String::new(), p)
            }
            Motion::Spin { speed } => {
                let mut p = format!("\t\t\"LinearRamp\"\r\n\t\t{{\r\n\t\t\t\"rate\" \"{speed:.2}\"\r\n\t\t\t\"initialValue\" \"0\"\r\n\t\t\t\"resultVar\" \"$rh_angle\"\r\n\t\t}}\r\n");
                for v in vars {
                    p += &format!("\t\t\"TextureTransform\"\r\n\t\t{{\r\n\t\t\t\"rotateVar\" \"$rh_angle\"\r\n\t\t\t\"resultVar\" \"{v}\"\r\n\t\t}}\r\n");
                }
                ("\t\"$rh_angle\" \"0\"\r\n".to_string(), p)
            }
        }
    }
}

/// What the card of an own texture was set to, kept in the pack so the card opens again the same.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Look {
    pub usage: Use,
    #[serde(default)]
    pub surface: String,
    #[serde(default)]
    pub clear: Clear,
    #[serde(default)]
    pub glow: bool,
    #[serde(default)]
    pub relief: Option<f32>,
    #[serde(default)]
    pub shiny: bool,
    #[serde(default)]
    pub grain: bool,
    #[serde(default)]
    pub motion: Motion,
    /// Frames a second of an animation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fps: Option<f32>,
    /// Pictures kept after the first one: fewer in the pack means some went missing.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub more: Option<u32>,
    /// The ground's second texture when it is one of the game or the map rather than a picture of its own.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub second_texture: Option<String>,
    /// The game material this texture is a recoloured copy of, and the colour.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub copy_of: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tone: Option<super::recolor::Tone>,
    /// Wall was made from a texture set whose extra pictures are kept under `sources/<material>.set/`.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub has_set: bool,
}

/// Folder of a pack that keeps the pictures its textures were made from. Outside materials/: never mounted for the
/// game, never packed into a map.
pub const SOURCES: &str = "sources";

/// The card's choices read back from the material itself, for a texture made before the pack remembered them.
pub fn look_of_vmt(text: &str, material: &str) -> Look {
    let nodes = crate::kv::parse(text);
    let root = nodes.iter().find(|n| matches!(n.value, crate::kv::Value::Block(_)));
    let shader = root.map(|r| r.key.to_ascii_lowercase()).unwrap_or_default();
    let get = |k: &str| root.and_then(|r| r.children().iter().rev().find(|n| n.key.eq_ignore_ascii_case(k)).and_then(|n| n.str()).map(|s| s.trim().to_string()));
    let on = |k: &str| get(k).is_some_and(|v| v != "0" && !v.is_empty());
    let usage = if shader.contains("worldvertextransition") {
        Use::Ground
    } else if on("$decal") {
        Use::Sticker
    } else {
        Use::Wall
    };
    let clear = if on("$alphatest") {
        Clear::Cut
    } else if on("$translucent") {
        Clear::Soft
    } else {
        Clear::None
    };
    let mat_norm = normalize(material);
    let own_b = format!("{mat_norm}_b");
    let own_pbr = format!("{mat_norm}_pbr");
    let has_set = usage == Use::Wall && vmt_dx_fallbacks(text).iter().any(|f| f == &own_pbr);
    let mask_shine = has_set && on("$normalmapalphaenvmapmask");
    Look {
        usage,
        surface: get("$surfaceprop").unwrap_or_else(|| "rock".into()).to_ascii_lowercase(),
        clear,
        glow: on("$selfillum"),
        // the strength is not in the material: the middle of the slider
        relief: (!has_set).then(|| get("$bumpmap").map(|_| super::vtf::RELIEF_DEFAULT)).flatten(),
        shiny: !mask_shine && get("$envmap").is_some(),
        grain: get("$detail").is_some(),
        motion: root.and_then(|r| r.children().iter().rev().find(|n| n.key.eq_ignore_ascii_case("proxies"))).and_then(crate::material::parse_motion).map(Motion::of).unwrap_or_default(),
        fps: root.and_then(|r| r.children().iter().rev().find(|n| n.key.eq_ignore_ascii_case("proxies"))).and_then(crate::material::parse_animation),
        more: None,
        second_texture: get("$basetexture2").map(|t| normalize(&t)).filter(|t| *t != own_b),
        copy_of: None,
        tone: None,
        has_set,
    }
}

/// Like [`look_of_vmt`], also checking the pack's kept set sources so a material whose `$bumpmap` names
/// `<material>_normal` or whose `>=DX120` block names `<material>_pbr` opens back as a texture set.
pub fn look_of_material(root: &Path, text: &str, material: &str) -> Look {
    let mut look = look_of_vmt(text, material);
    if look.usage != Use::Wall {
        return look;
    }
    let Some(kept) = kept_set(root, material) else {
        if look.has_set && !has_own_set_files(root, material) {
            look.has_set = false;
        }
        return look;
    };
    let nodes = crate::kv::parse(text);
    let top = nodes.iter().find(|n| matches!(n.value, crate::kv::Value::Block(_)));
    let get = |k: &str| top.and_then(|r| r.children().iter().rev().find(|n| n.key.eq_ignore_ascii_case(k)).and_then(|n| n.str()).map(|s| normalize(s.trim())));
    let mat_norm = normalize(material);
    let own_normal = format!("{mat_norm}_normal");
    let own_pbr = format!("{mat_norm}_pbr");
    if get("$bumpmap").as_deref() == Some(own_normal.as_str()) || vmt_dx_fallbacks(text).iter().any(|f| f == &own_pbr) {
        look.has_set = true;
        if kept.normal.is_some() || kept.height.is_some() {
            look.relief = None;
        }
    }
    look
}

/// Where the picture a texture was made from is kept in its pack.
pub fn source_rel(material: &str, picture: &Path) -> String {
    let ext = ext_of(picture);
    let ext = if IMAGE_EXT.contains(&ext.as_str()) || ext == "vtf" { ext } else { "png".to_string() };
    format!("{SOURCES}/{material}.{ext}")
}

/// The kept picture of a material in a pack, whatever its extension.
pub fn kept_source(root: &Path, material: &str) -> Option<PathBuf> {
    let base = root.join(SOURCES).join(material);
    let dir = base.parent()?;
    let stem = base.file_name()?.to_os_string();
    std::fs::read_dir(dir).ok()?.flatten().map(|e| e.path()).find(|p| p.is_file() && p.file_stem() == Some(stem.as_os_str()))
}

/// Folder of a pack where the frames after the first picture of an animation are kept, in order.
pub fn frames_rel(material: &str) -> String {
    format!("{SOURCES}/{material}.frames")
}

/// The kept frames of an animation after its first picture, in order.
pub fn kept_frames(root: &Path, material: &str) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(root.join(frames_rel(material))).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
    v.sort();
    v
}

/// Folder of a pack where the extra maps of a texture set are kept, beside the colour source.
pub fn set_rel(material: &str) -> String {
    format!("{SOURCES}/{material}.set")
}

/// Kept extra maps of a texture set in a pack, if any.
pub fn kept_set(root: &Path, material: &str) -> Option<TexMaps> {
    let mut maps = TexMaps::default();
    let mut files: Vec<PathBuf> = std::fs::read_dir(root.join(set_rel(material))).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_file()).collect();
    files.sort();
    for p in files {
        let stem = p.file_stem().map(|s| s.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
        match stem.as_str() {
            "normal_gl" => {
                maps.normal = Some(p);
                maps.normal_gl = true;
            }
            "normal" => {
                maps.normal = Some(p);
                maps.normal_gl = false;
            }
            "roughness" => maps.roughness = Some(p),
            "ao" => maps.ao = Some(p),
            "height" => maps.height = Some(p),
            "metal" => maps.metal = Some(p),
            "arm" => maps.arm = Some(p),
            _ => {}
        }
    }
    (!maps.is_empty()).then_some(maps)
}

/// The picture that makes `material` again: the kept one, else the texture itself (made before pictures were kept).
pub fn remake_source(root: &Path, material: &str) -> Option<PathBuf> {
    kept_source(root, material).or_else(|| Some(root.join(format!("materials/{material}.vtf"))).filter(|p| p.is_file()))
}

/// The game's own grey noise for `$detail`: every player has it, so nothing extra goes into the map.
pub const GRAIN_TEXTURE: &str = "detail/noise_detail_01";
/// Reflection strength of «Блестит»: polished tile, not a mirror.
const SHINE_TINT: &str = "[.25 .25 .25]";

/// Longest side of an overlay picture at its natural size, in units (1,8 m).
const STICKER_LONG: f64 = 96.0;

/// The frames of a picture file and what the card needs to know of them.
pub struct Frames {
    /// A GIF's or an animated VTF's frames in order, already at the animation's size; one for anything else, as it is.
    pub frames: Vec<image::RgbaImage>,
    /// The GIF's own pace, frames a second.
    pub fps: Option<f32>,
    /// The picture's size as the file has it.
    pub size: (u32, u32),
}

pub fn load_frames(p: &Path) -> Result<Frames, String> {
    match ext_of(p).as_str() {
        "gif" => {
            use image::AnimationDecoder;
            let f = std::fs::File::open(p).map_err(|e| format!("картинка не читается: {e}"))?;
            let d = image::codecs::gif::GifDecoder::new(std::io::BufReader::new(f)).map_err(|e| format!("картинка не читается: {e}"))?;
            let mut frames = Vec::new();
            let mut size = (0, 0);
            let mut ms = 0.0f32;
            // a GIF of thousands of frames stops at what a texture can hold
            for fr in d.into_frames().take(super::vtf::MAX_FRAMES + 1) {
                let fr = fr.map_err(|e| format!("картинка не читается: {e}"))?;
                let (n, dd) = fr.delay().numer_denom_ms();
                ms += n as f32 / dd.max(1) as f32;
                let img = fr.into_buffer();
                size = img.dimensions();
                frames.push(super::vtf::fit_frame(img));
            }
            if frames.is_empty() {
                return Err("в картинке нет кадров".into());
            }
            // browsers show a delay under 20 ms as 100 ms
            let per = ms / frames.len() as f32;
            let fps = if per < 20.0 { 10.0 } else { (1000.0 / per).clamp(1.0, 30.0) };
            Ok(Frames { fps: (frames.len() > 1).then_some(fps), frames, size })
        }
        "vtf" => {
            let b = std::fs::read(p).map_err(|e| e.to_string())?;
            let n = crate::texture::frame_count(&b).min(super::vtf::MAX_FRAMES as u32 + 1);
            let mut frames = Vec::new();
            for k in 0..n {
                let img = crate::texture::frame_rgba(&b, k as u16).and_then(|(w, h, px)| image::RgbaImage::from_raw(w, h, px)).ok_or("эта текстура VTF не читается")?;
                frames.push(if n > 1 { super::vtf::fit_frame(img) } else { img });
            }
            let size = crate::texture::vtf_size(&b).unwrap_or_default();
            Ok(Frames { frames, fps: None, size })
        }
        _ => {
            let img = load_picture(p)?;
            Ok(Frames { size: img.dimensions(), frames: vec![img], fps: None })
        }
    }
}

/// The frames of an animation: the first picture's own, then one from each picture after it, at the animation's
/// size. All must be one size in their files.
pub fn animation_frames(first: &Path, rest: &[PathBuf]) -> Result<Vec<image::RgbaImage>, String> {
    let f = load_frames(first)?;
    let size = f.size;
    let mut frames: Vec<image::RgbaImage> = f.frames.into_iter().map(super::vtf::fit_frame).collect();
    for (k, p) in rest.iter().enumerate() {
        if frames.len() >= super::vtf::MAX_FRAMES {
            return Err(format!("кадров {}, а можно не больше {}: каждый кадр — целая текстура в карте", frames.len() + rest.len() - k, super::vtf::MAX_FRAMES));
        }
        let img = load_picture(p)?;
        if img.dimensions() != size {
            let (w, h) = img.dimensions();
            return Err(format!("кадр {} размером {w}×{h}, а первый {}×{}: все картинки анимации должны быть одного размера", frames.len() + 1, size.0, size.1));
        }
        frames.push(super::vtf::fit_frame(img));
    }
    if frames.len() > super::vtf::MAX_FRAMES {
        return Err(format!("кадров {}, а можно не больше {}: каждый кадр — целая текстура в карте", frames.len(), super::vtf::MAX_FRAMES));
    }
    Ok(frames)
}
/// A picture file as RGBA; a loose VTF is read with the editor's own reader.
pub fn load_picture(p: &Path) -> Result<image::RgbaImage, String> {
    if ext_of(p) == "vtf" {
        let b = std::fs::read(p).map_err(|e| e.to_string())?;
        let (w, h, px) = crate::texture::load_rgba(&b).ok_or("эта текстура VTF не читается")?;
        return image::RgbaImage::from_raw(w, h, px).ok_or_else(|| "эта текстура VTF не читается".to_string());
    }
    // a photo of 16000×16000 still opens; a crafted file that claims more is refused before memory is taken
    let mut r = image::ImageReader::open(p).map_err(|e| format!("картинка не читается: {e}"))?.with_guessed_format().map_err(|e| format!("картинка не читается: {e}"))?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(16384);
    limits.max_image_height = Some(16384);
    limits.max_alloc = Some(1 << 30);
    r.limits(limits);
    let img = r.decode().map_err(|e| format!("картинка не читается: {e}"))?;
    Ok(img.to_rgba8())
}

/// The material's files in the project folder. Returns the paths written.
pub fn make_material(root: &Path, job: &MaterialJob) -> Result<Vec<String>, String> {
    let _lock = super::library::lock(root)?;
    make_held(root, job)
}

/// Part file suffixes owned by a material beside `<name>.vtf`.
pub(crate) const PART_SUFFIXES: [&str; 5] = ["_normal", "_normalh", "_mrao", "_pbr", "_b"];

/// Soft AO bake into `$basetexture`: VRAD lightmaps already shade macro forms, so 50% AO adds fine crevice
/// contrast for stock players without crushing shadows or over-darkening when the DX12 mod reads full AO from
/// `$mraotexture`.
const AO_BAKE_STRENGTH: f32 = 0.5;
/// Default roughness (0.8 = matte) packed into `_mrao.vtf` G channel when no roughness or ARM map is supplied.
const DEFAULT_ROUGHNESS: u8 = 204;

/// [make_material] for a caller that holds the pack already.
pub fn make_held(root: &Path, job: &MaterialJob) -> Result<Vec<String>, String> {
    // the name was chosen before the lock: another editor on the same library may have taken it meanwhile
    let used = |m: &str| ["vmt", "vtf"].iter().any(|e| root.join(format!("materials/{m}.{e}")).exists());
    // both ways, as when the name was chosen: «kamen_normal» is where «kamen» puts its relief
    let taken = (job.usage == Use::Sky && SKY_SIDES.iter().any(|s| used(&format!("{}{s}", job.material))))
        || std::iter::once("").chain(PART_SUFFIXES).any(|p| used(&format!("{}{p}", job.material)))
        || PART_SUFFIXES.iter().any(|p| job.material.strip_suffix(p).is_some_and(|b| used(b)));
    if taken {
        return Err("это имя только что заняло другое окно редактора — нажмите «Создать» ещё раз".into());
    }
    make_in(root, root, job)
}

/// Writes into `root`; `home` is the pack the files end up in, where the kept pictures are looked for.
fn make_in(root: &Path, home: &Path, job: &MaterialJob) -> Result<Vec<String>, String> {
    let mut written = Vec::new();
    let r = write_material(root, home, job, &mut written);
    if r.is_err() {
        // a material half made (the disk filled up, the second picture did not open) leaves nothing behind
        for rel in &written {
            let _ = std::fs::remove_file(root.join(rel));
        }
    }
    r.map(|_| written)
}

/// Makes an existing material again under the same name. Everything is written aside first and then put in place
/// with the old files kept until all of it is there: a picture that does not open or a file Windows will not replace
/// leaves the old texture as it was. Part files the new look no longer names (relief turned off) go.
pub fn remake_material(home: &Path, job: &MaterialJob) -> Result<Vec<String>, String> {
    // another editor on the same library waits: its files and these never mix
    let _lock = super::library::lock(home)?;
    remake_held(home, job)
}

/// [remake_material] for a caller that holds the pack already.
pub fn remake_held(home: &Path, job: &MaterialJob) -> Result<Vec<String>, String> {
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    // one folder per job: two editors on one library never share it
    let stage = home.join(".remake").join(format!("{}-{}-{nanos}", job.material.replace('/', "_"), std::process::id()));
    let old = stage.join(".old");
    let written = match make_in(&stage, home, job) {
        Ok(w) => w,
        Err(e) => {
            let _ = std::fs::remove_dir_all(&stage);
            let _ = std::fs::remove_dir(home.join(".remake"));
            return Err(e);
        }
    };
    let vmt = std::fs::read_to_string(stage.join(format!("materials/{}.vmt", job.material))).unwrap_or_default();
    let pbr_vmt = std::fs::read_to_string(stage.join(format!("materials/{}_pbr.vmt", job.material))).unwrap_or_default();
    let owns_old_pbr = owns_pbr_companion(home, &job.material);
    let shared_tex = textures_used_by_other_vmts(home, &job.material, owns_old_pbr);
    // parts of the old look the new one does not name, unless they are textures of their own or shared
    let stale: Vec<String> = PART_SUFFIXES
        .iter()
        .map(|p| (*p, format!("{}{p}", job.material)))
        .filter(|(p, n)| {
            let n_norm = normalize(n);
            let still_used = if *p == "_pbr" {
                vmt_dx_fallbacks(&vmt).iter().any(|f| f == &n_norm)
            } else {
                vmt_names_tex(&vmt, &n_norm) || vmt_names_tex(&pbr_vmt, &n_norm) || shared_tex.contains(&n_norm)
            };
            !still_used && owns(home, &job.material, n)
        })
        .map(|(p, n)| if p == "_pbr" { format!("materials/{n}.vmt") } else { format!("materials/{n}.vtf") })
        .filter(|r| home.join(r).is_file() && !written.contains(r))
        .collect();
    // a kept picture of another kind (.jpg replaced by .png) would be the one found next time
    let mut others: Vec<String> = Vec::new();
    for rel in written.iter().filter(|r| r.starts_with(SOURCES)) {
        let dst = home.join(rel);
        let stem = dst.file_stem().map(|s| s.to_os_string());
        if let (Some(dir), Some(stem)) = (dst.parent(), stem) {
            for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                if e.path() != dst && e.path().is_file() && e.path().file_stem() == Some(stem.as_os_str()) {
                    if let Ok(r) = e.path().strip_prefix(home) {
                        others.push(r.to_string_lossy().replace('\\', "/"));
                    }
                }
            }
        }
    }
    // kept frames of the old animation the new one does not have (fewer frames, or none)
    for e in std::fs::read_dir(home.join(frames_rel(&job.material))).into_iter().flatten().flatten() {
        if let Ok(r) = e.path().strip_prefix(home) {
            let r = r.to_string_lossy().replace('\\', "/");
            if e.path().is_file() && !written.contains(&r) {
                others.push(r);
            }
        }
    }
    // kept maps of an old texture set the new look no longer has
    for e in std::fs::read_dir(home.join(set_rel(&job.material))).into_iter().flatten().flatten() {
        if let Ok(r) = e.path().strip_prefix(home) {
            let r = r.to_string_lossy().replace('\\', "/");
            if e.path().is_file() && !written.contains(&r) {
                others.push(r);
            }
        }
    }
    // the old files step aside, the new ones come in; on any refusal everything goes back
    let mut aside: Vec<String> = Vec::new();
    let mut placed: Vec<String> = Vec::new();
    let mut step = || -> Result<(), String> {
        for rel in written.iter().chain(&stale).chain(&others) {
            let cur = home.join(rel);
            if cur.is_file() {
                let to = old.join(rel);
                if let Some(d) = to.parent() {
                    std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
                }
                std::fs::rename(&cur, &to).map_err(|e| format!("{}: {e}", cur.display()))?;
                aside.push(rel.clone());
            }
        }
        for rel in &written {
            let dst = home.join(rel);
            if let Some(d) = dst.parent() {
                std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
            }
            std::fs::rename(stage.join(rel), &dst).map_err(|e| format!("{}: {e}", dst.display()))?;
            placed.push(rel.clone());
        }
        Ok(())
    };
    let r = step();
    if let Err(e) = &r {
        for rel in &placed {
            let _ = std::fs::remove_file(home.join(rel));
        }
        let stuck: Vec<&String> = aside.iter().filter(|rel| std::fs::rename(old.join(rel), home.join(rel)).is_err()).collect();
        if !stuck.is_empty() {
            // the old files stay where they are rather than go with the folder
            return Err(format!("{e}; прежние файлы текстуры не вернулись на место и лежат в {}", old.display()));
        }
    }
    if r.is_ok() {
        let _ = std::fs::remove_dir(home.join(set_rel(&job.material)));
        let _ = std::fs::remove_dir(home.join(frames_rel(&job.material)));
    }
    let _ = std::fs::remove_dir_all(&stage);
    let _ = std::fs::remove_dir(home.join(".remake"));
    r.map(|_| written)
}

/// True when the parsed `.vmt` names `target` (normalised, under `materials/`, no `.vtf`) as a real key value.
fn vmt_names_tex(text: &str, target: &str) -> bool {
    let want = format!("materials/{target}.vtf");
    vmt_refs_with(text, |r| r == want).0.iter().any(|t| t == target)
}

/// True when `home` has our generated `<material>_pbr.vmt` (matching [`is_own_pbr_vmt`]) and `<material>.vmt`
/// points to it through a DirectX-level conditional block.
pub fn has_own_set_files(home: &Path, material: &str) -> bool {
    owns_pbr_companion(home, material)
}

fn owns_pbr_companion(home: &Path, material: &str) -> bool {
    let mat_norm = normalize(material);
    let pbr_name = format!("{mat_norm}_pbr");
    let Some(base_text) = std::fs::read_to_string(home.join(format!("materials/{material}.vmt"))).ok() else {
        return false;
    };
    if !vmt_dx_fallbacks(&base_text).iter().any(|f| f == &pbr_name) {
        return false;
    }
    std::fs::read_to_string(home.join(format!("materials/{material}_pbr.vmt")))
        .ok()
        .is_some_and(|t| is_own_pbr_vmt(&t))
}

/// Every texture (normalised, under `materials/`, no `.vtf`) named by any `.vmt` in `home/materials/` other
/// than `material` (and, when `skip_own_pbr` is true, its own `<material>_pbr.vmt`).
fn textures_used_by_other_vmts(home: &Path, material: &str, skip_own_pbr: bool) -> BTreeSet<String> {
    let mat_dir = home.join("materials");
    let mut files = Vec::new();
    walk_files(&mat_dir, &mut files);
    let mat_norm = normalize(material);
    let pbr_norm = format!("{mat_norm}_pbr");
    let mut out = BTreeSet::new();
    for f in files {
        if ext_of(&f) != "vmt" {
            continue;
        }
        let Ok(rel) = f.strip_prefix(&mat_dir) else { continue };
        let name = normalize(&rel.to_string_lossy()).trim_end_matches(".vmt").to_string();
        if name == mat_norm || (skip_own_pbr && name == pbr_norm) {
            continue;
        }
        if let Ok(text) = std::fs::read_to_string(&f) {
            for t in vmt_refs_with(&text, |r| home.join(r).is_file()).0 {
                out.insert(t);
            }
        }
    }
    out
}

/// The material as it is now names `part` (its relief, PBR companion, MRAO, normal+height or second picture)
/// as a parsed key value and no separate texture of that name exists: the file is this material's to replace
/// or remove. For `<material>_pbr.vmt`, it also requires the companion file to be ours ([`is_own_pbr_vmt`]).
fn owns(home: &Path, material: &str, part: &str) -> bool {
    let mat_norm = normalize(material);
    let part_norm = normalize(part);
    let pbr_name = format!("{mat_norm}_pbr");
    let owns_pbr = owns_pbr_companion(home, material);
    if part_norm == pbr_name {
        return owns_pbr && !home.join(format!("materials/{part}.vtf")).exists();
    }
    if home.join(format!("materials/{part}.vmt")).exists() {
        return false;
    }
    let base_text = std::fs::read_to_string(home.join(format!("materials/{material}.vmt"))).ok();
    if base_text.as_deref().is_some_and(|t| vmt_names_tex(t, &part_norm)) {
        return true;
    }
    owns_pbr
        && std::fs::read_to_string(home.join(format!("materials/{material}_pbr.vmt")))
            .is_ok_and(|t| vmt_names_tex(&t, &part_norm))
}

struct SurfaceNames {
    normal: Option<String>,
}

struct SurfaceStats {
    /// True when the set supplied roughness, metalness or ARM so shine comes from the maps.
    from_maps: bool,
    avg_gloss: f32,
    avg_metal: f32,
    avg_color: [f32; 3],
}

fn luma_u8(p: [u8; 4]) -> u8 {
    (0.299 * p[0] as f32 + 0.587 * p[1] as f32 + 0.114 * p[2] as f32).round().clamp(0.0, 255.0) as u8
}

fn mean_rgb(img: &image::RgbaImage) -> [f32; 3] {
    let mut s = [0.0f64; 3];
    let n = (img.width() as f64 * img.height() as f64).max(1.0);
    for p in img.pixels() {
        for c in 0..3 {
            s[c] += p.0[c] as f64 / 255.0;
        }
    }
    [(s[0] / n) as f32, (s[1] / n) as f32, (s[2] / n) as f32]
}

/// Multiplies ambient occlusion softly into the RGB channels of `img` in place; alpha stays untouched.
fn apply_ao(img: &mut image::RgbaImage, ao_src: &image::RgbaImage, from_arm: bool) {
    let (iw, ih) = img.dimensions();
    let (aw, ah) = ao_src.dimensions();
    if iw == 0 || ih == 0 || aw == 0 || ah == 0 {
        return;
    }
    for (x, y, p) in img.enumerate_pixels_mut() {
        let ax = (x as u64 * aw as u64 / iw as u64).min(aw as u64 - 1) as u32;
        let ay = (y as u64 * ah as u64 / ih as u64).min(ah as u64 - 1) as u32;
        let ap = ao_src.get_pixel(ax, ay).0;
        let ao = if from_arm { ap[0] } else { luma_u8(ap) } as f32 / 255.0;
        let k = 1.0 - AO_BAKE_STRENGTH * (1.0 - ao);
        for c in 0..3 {
            p.0[c] = (p.0[c] as f32 * k).round().clamp(0.0, 255.0) as u8;
        }
    }
}

/// Derives `$envmaptint` from average gloss, metalness and albedo colour.
/// Dielectric surfaces stay matte at high roughness (~0.06 for stone at gloss 0.15) and reach ~0.50 when polished;
/// metallic surfaces reflect more strongly (up to ~0.85) and tint reflections by the base colour.
fn envmap_tint(s: &SurfaceStats) -> [f32; 3] {
    let gloss = s.avg_gloss.clamp(0.0, 1.0);
    let metal = s.avg_metal.clamp(0.0, 1.0);
    let dielectric = 0.04 + 0.46 * gloss.powf(1.5);
    let metallic = 0.15 + 0.70 * gloss;
    let strength = dielectric * (1.0 - metal) + metallic * metal;
    [0, 1, 2].map(|c| {
        let col = (1.0 - metal) + s.avg_color[c].clamp(0.15, 1.0) * metal;
        (strength * col).clamp(0.03, 0.90)
    })
}

/// Writes stock surface keys of a wall material (`$bumpmap`, `$normalmapalphaenvmapmask`, `$envmap`,
/// `$envmaptint`). Never writes mod-only keys into the stock material.
fn surface_keys(job: &MaterialJob, names: &SurfaceNames, stats: Option<&SurfaceStats>) -> String {
    let mut out = String::new();
    if let Some(normal) = &names.normal {
        out += &format!("\t\"$bumpmap\" \"{normal}\"\r\n");
    }
    match stats {
        Some(s) if s.from_maps => {
            if names.normal.is_some() {
                out += "\t\"$normalmapalphaenvmapmask\" \"1\"\r\n";
            }
            let tint = envmap_tint(s);
            out += &format!("\t\"$envmap\" \"env_cubemap\"\r\n\t\"$envmaptint\" \"[{:.2} {:.2} {:.2}]\"\r\n", tint[0], tint[1], tint[2]);
        }
        _ if job.shiny => {
            out += &format!("\t\"$envmap\" \"env_cubemap\"\r\n\t\"$envmaptint\" \"{SHINE_TINT}\"\r\n");
        }
        _ => {}
    }
    out
}

/// Everything written for the shaderapidx12 mod:
/// - `(0)` the `>=DX120` block appended as the last entry inside the stock material's braces, and
/// - `(1)` the full text of `<material>_pbr.vmt` using `PBR_Brush`.
fn dx12_pbr_vmt(
    material: &str,
    surface: &str,
    normal: &str,
    mrao: &str,
    normal_with_height: Option<&str>,
) -> (String, String) {
    let pbr_mat = format!("{material}_pbr");
    let block = format!("\t\">=DX120\"\r\n\t{{\r\n\t\t\"$fallbackmaterial\" \"{pbr_mat}\"\r\n\t}}\r\n");
    let (bump, parallax) = match normal_with_height {
        Some(nh) => (
            nh,
            "\t\"$parallax\" \"1\"\r\n\t\"$parallaxdepth\" \"0.03\"\r\n\t\"$parallaxcenter\" \"0.5\"\r\n",
        ),
        None => (normal, ""),
    };
    let vmt = format!(
        "\"PBR_Brush\"\r\n{{\r\n\t\"$basetexture\" \"{material}\"\r\n\t\"$bumpmap\" \"{bump}\"\r\n\t\"$mraotexture\" \"{mrao}\"\r\n\t\"$envmap\" \"env_cubemap\"\r\n\t\"$surfaceprop\" \"{surface}\"\r\n{parallax}}}\r\n"
    );
    (block, vmt)
}

/// Preserves the stock surface keys, `>=DX120` fallback block and `<material>_pbr.vmt` (with `$surfaceprop`
/// updated to `surface`) when remaking a set material whose source pictures in `sources/<material>.set/`
/// are missing on this computer. Returns `(surface_extra, normal_name, dx12_block, pbr_vmt)`.
fn preserved_set_vmt(home: &Path, material: &str, surface: &str) -> Option<(String, Option<String>, String, String)> {
    let base_text = std::fs::read_to_string(home.join(format!("materials/{material}.vmt"))).ok()?;
    let pbr_text = std::fs::read_to_string(home.join(format!("materials/{material}_pbr.vmt"))).ok()?;
    if !is_own_pbr_vmt(&pbr_text) {
        return None;
    }
    let mat_norm = normalize(material);
    let pbr_norm = format!("{mat_norm}_pbr");
    if !vmt_dx_fallbacks(&base_text).iter().any(|f| f == &pbr_norm) {
        return None;
    }
    let base_nodes = crate::kv::parse(&base_text);
    let base_root = base_nodes.iter().find(|n| matches!(n.value, crate::kv::Value::Block(_)))?;
    let mut surface_extra = String::new();
    let mut normal_name = None;
    for k in ["$bumpmap", "$normalmapalphaenvmapmask", "$envmap", "$envmaptint"] {
        if let Some(v) = base_root.children().iter().rev().find(|n| n.key.eq_ignore_ascii_case(k)).and_then(|n| n.str()) {
            let v = v.trim();
            if k == "$bumpmap" && !v.is_empty() {
                normal_name = Some(v.to_string());
            }
            surface_extra += &format!("\t\"{k}\" \"{v}\"\r\n");
        }
    }
    let block = format!("\t\">=DX120\"\r\n\t{{\r\n\t\t\"$fallbackmaterial\" \"{material}_pbr\"\r\n\t}}\r\n");
    let pbr_nodes = crate::kv::parse(&pbr_text);
    let pbr_root = pbr_nodes.iter().find(|n| matches!(n.value, crate::kv::Value::Block(_)))?;
    let mut pbr_out = String::from("\"PBR_Brush\"\r\n{\r\n");
    let mut had_surface = false;
    for c in pbr_root.children() {
        let Some(v) = c.str() else { continue };
        if c.key.eq_ignore_ascii_case("$surfaceprop") {
            pbr_out += &format!("\t\"$surfaceprop\" \"{surface}\"\r\n");
            had_surface = true;
        } else {
            pbr_out += &format!("\t\"{}\" \"{}\"\r\n", c.key, v);
        }
    }
    if !had_surface {
        pbr_out += &format!("\t\"$surfaceprop\" \"{surface}\"\r\n");
    }
    pbr_out += "}\r\n";
    Some((surface_extra, normal_name, block, pbr_out))
}

/// Copies the picture a texture is made from into the pack, unless it is already the kept one or the texture itself
/// (a texture made before pictures were kept is made again from its own VTF: nothing better to keep).
fn keep_source(home: &Path, picture: &Path, material: &str, write: &mut impl FnMut(&str, &[u8]) -> Result<(), String>) -> Result<(), String> {
    let rel = source_rel(material, picture);
    let same = |a: &Path, b: &Path| a.canonicalize().ok().zip(b.canonicalize().ok()).is_some_and(|(a, b)| a == b);
    if same(&home.join(&rel), picture) || same(&home.join(format!("materials/{material}.vtf")), picture) {
        return Ok(());
    }
    let bytes = std::fs::read(picture).map_err(|e| format!("{}: {e}", picture.display()))?;
    write(&rel, &bytes)
}
/// Decodes one map and immediately brings it to `(w, h)` so full-size pictures are never held side by side.
fn load_fitted(p: &Path, w: u32, h: u32) -> Result<image::RgbaImage, String> {
    let full = load_picture(p)?;
    Ok(super::vtf::fit_to(&full, w, h).0)
}

/// Decodes a normal map and brings it to at most `(cw, ch)` and `SET_NORMAL_MAX_SIDE` right away.
fn load_normal_fitted(p: &Path, cw: u32, ch: u32) -> Result<image::RgbaImage, String> {
    let full = load_picture(p)?;
    let nw = cw.min(super::vtf::normal_set_side(full.width()));
    let nh = ch.min(super::vtf::normal_set_side(full.height()));
    Ok(super::vtf::fit_to(&full, nw, nh).0)
}

fn write_material(root: &Path, home: &Path, job: &MaterialJob, written: &mut Vec<String>) -> Result<(), String> {
    if job.usage == Use::Ground && job.second.is_none() {
        return Err("для земли нужна вторая картинка: её смешивают с первой".into());
    }
    let mut write = |rel: &str, bytes: &[u8]| -> Result<(), String> {
        let dst = root.join(rel);
        if let Some(d) = dst.parent() {
            std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
        }
        let part = dst.with_extension("rh_part");
        std::fs::write(&part, bytes).and_then(|_| std::fs::rename(&part, &dst)).map_err(|e| {
            let _ = std::fs::remove_file(&part);
            format!("{}: {e}", dst.display())
        })?;
        written.push(rel.to_string());
        Ok(())
    };
    if job.usage == Use::Sky {
        return write_sky(home, job, &mut write);
    }
    if let Some(c) = &job.copy {
        let own = home.join(format!("materials/{}.vmt", job.material));
        let vmt = match &c.vmt {
            Some(v) => v.clone(),
            None => std::fs::read_to_string(&own).map_err(|e| format!("{}: {e}", own.display()))?,
        };
        let vtf =if c.tone.is_plain() && ext_of(&job.image) == "vtf" {
            // the colour as it was: the game's file itself, with its frames, sizes and flags
            std::fs::read(&job.image).map_err(|e| format!("{}: {e}", job.image.display()))?
        } else {
            // a turned colour is at most 1024 across; an animated game texture keeps its frames
            let mut frames = load_frames(&job.image)?.frames;
            frames.truncate(super::vtf::MAX_FRAMES);
            for f in frames.iter_mut() {
                c.tone.apply(f);
            }
            // an opaque alpha the material reads (glow mask, shine mask) still needs one in the file
            let v = vmt.to_ascii_lowercase();
            super::vtf::encode_frames(&frames, v.contains("$selfillum") || v.contains("alpha")).bytes
        };
        write(&format!("materials/{}.vtf", job.material), &vtf)?;
        // the game's own picture, so the colour can be chosen again from it
        keep_source(home, &job.image, &job.material, &mut write)?;
        return write(&format!("materials/{}.vmt", job.material), vmt.as_bytes());
    }
    let active_set = job.set.as_ref().filter(|s| job.usage == Use::Wall && !s.is_empty());
    // the ground blends two pictures by painted alpha: it has no frames
    let frames = match job.anim.as_ref().filter(|_| job.usage != Use::Ground) {
        // a GIF of one frame, or «Одна анимация» with nothing after the picture, is a still picture
        Some(an) => Some(animation_frames(&job.image, &an.frames)?).filter(|f| f.len() > 1),
        None => None,
    };
    // the animation as it is written: its pace and the pictures kept after the first
    let anim = job.anim.as_ref().filter(|_| frames.is_some());
    // Decode colour first and downsize immediately; then decode AO/ARM (if any) one map at a time at working size
    // so seven 8K maps never sit in memory together.
    let mut cached_ao: Option<image::RgbaImage> = None;
    let mut cached_arm: Option<image::RgbaImage> = None;
    let (img, a, avg_color) = match frames {
        Some(mut frames) => {
            let avg = mean_rgb(&frames[0]);
            let (cw, ch) = frames[0].dimensions();
            if let Some(s) = active_set {
                if let Some(p) = s.ao.as_deref() {
                    let ao_pic = load_fitted(p, cw, ch)?;
                    for f in &mut frames {
                        apply_ao(f, &ao_pic, false);
                    }
                    cached_ao = Some(ao_pic);
                } else if let Some(p) = s.arm.as_deref() {
                    let arm_pic = load_fitted(p, cw, ch)?;
                    for f in &mut frames {
                        apply_ao(f, &arm_pic, true);
                    }
                    cached_arm = Some(arm_pic);
                }
            }
            let a = super::vtf::encode_frames(&frames, job.glow);
            (frames.into_iter().next().unwrap(), a, avg)
        }
        None => {
            let full = load_picture(&job.image)?;
            let avg = mean_rgb(&full);
            let orig_alpha = full.pixels().any(|p| p.0[3] < 250);
            let (cw, ch) = (super::vtf::target_side(full.width()), super::vtf::target_side(full.height()));
            let mut img = super::vtf::fit_color(full, cw, ch);
            if let Some(s) = active_set {
                if let Some(p) = s.ao.as_deref() {
                    let ao_pic = load_fitted(p, cw, ch)?;
                    apply_ao(&mut img, &ao_pic, false);
                    cached_ao = Some(ao_pic);
                } else if let Some(p) = s.arm.as_deref() {
                    let arm_pic = load_fitted(p, cw, ch)?;
                    apply_ao(&mut img, &arm_pic, true);
                    cached_arm = Some(arm_pic);
                }
            }
            let a = super::vtf::encode_fitted(&img, orig_alpha, job.glow && job.usage != Use::Ground);
            (img, a, avg)
        }
    };
    let tex_a = job.material.clone();
    // a part file named like another texture of the pack, or a file this material did not make, is not overwritten
    let part_free = |t: &str| {
        let has_vmt = home.join(format!("materials/{t}.vmt")).exists();
        let has_vtf = home.join(format!("materials/{t}.vtf")).exists();
        let blocked = if t.eq_ignore_ascii_case(&format!("{tex_a}_pbr")) {
            has_vtf || (has_vmt && !owns(home, &tex_a, t))
        } else {
            has_vmt || (has_vtf && !owns(home, &tex_a, t))
        };
        if blocked {
            Err(format!("имя {t} занято другой текстурой — дайте этой другое название"))
        } else {
            Ok(())
        }
    };
    write(&format!("materials/{tex_a}.vtf"), &a.bytes)?;
    // the picture itself, so the card can make the texture again from it rather than from the compressed copy
    keep_source(home, &job.image, &tex_a, &mut write)?;
    // the frames after it, numbered in order; always written, so a remake never takes them for leftovers
    for (k, p) in anim.map(|a| a.frames.as_slice()).unwrap_or_default().iter().enumerate() {
        let bytes = std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))?;
        let ext = ext_of(p);
        let ext = if IMAGE_EXT.contains(&ext.as_str()) || ext == "vtf" { ext } else { "png".to_string() };
        write(&format!("{}/{k:03}.{ext}", frames_rel(&tex_a)), &bytes)?;
    }
    if let (Use::Ground, Some(Second::Image(p))) = (job.usage, &job.second) {
        keep_source(home, p, &format!("{tex_a}_b"), &mut write)?;
    }
    // relief, shine and texture sets are for walls and floors; grain suits the ground too
    let mut names = SurfaceNames { normal: None };
    let mut stats: Option<SurfaceStats> = None;
    let mut dx12: Option<(String, String)> = None;
    let mut preserved_surface: Option<String> = None;
    if job.usage == Use::Wall {
        if let Some(set_paths) = active_set {
            let (cw, ch) = (a.w, a.h);
            let has_mrao_maps = set_paths.roughness.is_some() || set_paths.ao.is_some() || set_paths.metal.is_some() || set_paths.arm.is_some();
            let from_maps = set_paths.roughness.is_some() || set_paths.metal.is_some() || set_paths.arm.is_some();
            // Sets with a normal, height (normal derived from height), roughness, metal or ARM map get the DX12 companion.
            let has_pbr = set_paths.normal.is_some() || set_paths.height.is_some() || from_maps;
            let (mw, mh) = if has_mrao_maps {
                (cw.min(super::vtf::MRAO_MAX_SIDE), ch.min(super::vtf::MRAO_MAX_SIDE))
            } else {
                (4, 4)
            };
            let arm_f = match cached_arm.take() {
                Some(i) => Some(super::vtf::fit_to(&i, mw, mh).0),
                None => set_paths.arm.as_deref().map(|p| load_fitted(p, mw, mh)).transpose()?,
            };
            let ao_f = match cached_ao.take() {
                Some(i) => Some(super::vtf::fit_to(&i, mw, mh).0),
                None => set_paths.ao.as_deref().map(|p| load_fitted(p, mw, mh)).transpose()?,
            };
            let rough_f = set_paths.roughness.as_deref().map(|p| load_fitted(p, mw, mh)).transpose()?;
            let metal_f = set_paths.metal.as_deref().map(|p| load_fitted(p, mw, mh)).transpose()?;

            let mut mrao = image::RgbaImage::new(mw, mh);
            let mut gloss_alpha = if from_maps { Vec::with_capacity((mw * mh) as usize) } else { Vec::new() };
            let (mut sum_gloss, mut sum_metal) = (0.0f64, 0.0f64);
            for y in 0..mh {
                for x in 0..mw {
                    let arm_px = arm_f.as_ref().map(|i| i.get_pixel(x, y).0);
                    let m = metal_f.as_ref().map(|i| luma_u8(i.get_pixel(x, y).0)).or_else(|| arm_px.map(|p| p[2])).unwrap_or(0);
                    let r = rough_f.as_ref().map(|i| luma_u8(i.get_pixel(x, y).0)).or_else(|| arm_px.map(|p| p[1])).unwrap_or(DEFAULT_ROUGHNESS);
                    let ao = ao_f.as_ref().map(|i| luma_u8(i.get_pixel(x, y).0)).or_else(|| arm_px.map(|p| p[0])).unwrap_or(255);
                    mrao.put_pixel(x, y, image::Rgba([m, r, ao, 255]));
                    let g = 255 - r;
                    sum_gloss += g as f64 / 255.0;
                    sum_metal += m as f64 / 255.0;
                    if from_maps {
                        gloss_alpha.push(g);
                    }
                }
            }
            drop((arm_f, ao_f, rough_f, metal_f));
            let npx = (mw as f64 * mh as f64).max(1.0);
            stats = Some(SurfaceStats {
                from_maps,
                avg_gloss: (sum_gloss / npx) as f32,
                avg_metal: (sum_metal / npx) as f32,
                avg_color,
            });

            let mrao_name = format!("{tex_a}_mrao");
            if has_pbr {
                part_free(&mrao_name)?;
                let mrao_enc = super::vtf::encode_data(&mrao);
                write(&format!("materials/{mrao_name}.vtf"), &mrao_enc.bytes)?;
            }
            drop(mrao);

            let gloss_img = || -> image::RgbaImage {
                image::RgbaImage::from_fn(mw, mh, |x, y| {
                    let v = gloss_alpha[(y * mw + x) as usize];
                    image::Rgba([v, v, v, 255])
                })
            };
            let mut nfit_for_height: Option<image::RgbaImage> = None;
            let mut hfit_for_norm: Option<image::RgbaImage> = None;
            if let Some(npath) = set_paths.normal.as_deref() {
                let nfit = load_normal_fitted(npath, cw, ch)?;
                let (nw, nh) = nfit.dimensions();
                let alpha_buf = if from_maps {
                    if (nw, nh) == (mw, mh) {
                        Some(gloss_alpha.clone())
                    } else {
                        let resized = super::vtf::fit_to(&gloss_img(), nw, nh).0;
                        Some(resized.pixels().map(|p| p.0[0]).collect())
                    }
                } else {
                    None
                };
                let n = super::vtf::encode_normal_map(&nfit, set_paths.normal_gl, alpha_buf.as_deref());
                let t = format!("{tex_a}_normal");
                part_free(&t)?;
                write(&format!("materials/{t}.vtf"), &n.bytes)?;
                names.normal = Some(t);
                nfit_for_height = Some(nfit);
            } else if let Some(hpath) = set_paths.height.as_deref() {
                // Colour + height without a normal map: derive normals from the height picture at default strength.
                let hw = cw.min(super::vtf::NORMAL_MAX_SIDE);
                let hh = ch.min(super::vtf::NORMAL_MAX_SIDE);
                let hfit = load_fitted(hpath, hw, hh)?;
                let gimg = from_maps.then(&gloss_img);
                let n = super::vtf::encode_normal_with_alpha(&hfit, super::vtf::RELIEF_DEFAULT, gimg.as_ref());
                let t = format!("{tex_a}_normal");
                part_free(&t)?;
                write(&format!("materials/{t}.vtf"), &n.bytes)?;
                names.normal = Some(t);
                hfit_for_norm = Some(hfit);
            } else if let Some(s) = job.relief {
                let gimg = from_maps.then(&gloss_img);
                let n = super::vtf::encode_normal_with_alpha(&img, s, gimg.as_ref());
                let t = format!("{tex_a}_normal");
                part_free(&t)?;
                write(&format!("materials/{t}.vtf"), &n.bytes)?;
                names.normal = Some(t);
            } else if from_maps {
                // Gloss mask needs a normal map alpha channel for `$normalmapalphaenvmapmask 1`.
                let flat = image::RgbaImage::from_pixel(mw, mh, image::Rgba([128, 128, 255, 255]));
                let n = super::vtf::encode_normal_map(&flat, false, Some(&gloss_alpha));
                let t = format!("{tex_a}_normal");
                part_free(&t)?;
                write(&format!("materials/{t}.vtf"), &n.bytes)?;
                names.normal = Some(t);
            }

            if has_pbr {
                let mut normalh_name: Option<String> = None;
                if let Some(hpath) = set_paths.height.as_deref() {
                    let nh_enc = if let Some(nfit) = &nfit_for_height {
                        let (nw, nh) = nfit.dimensions();
                        let hfit = load_fitted(hpath, nw, nh)?;
                        let halpha: Vec<u8> = hfit.pixels().map(|p| luma_u8(p.0)).collect();
                        super::vtf::encode_normal_map(nfit, set_paths.normal_gl, Some(&halpha))
                    } else if let Some(hfit) = &hfit_for_norm {
                        let hgray = image::RgbaImage::from_fn(hfit.width(), hfit.height(), |x, y| {
                            let v = luma_u8(hfit.get_pixel(x, y).0);
                            image::Rgba([v, v, v, 255])
                        });
                        super::vtf::encode_normal_with_alpha(hfit, super::vtf::RELIEF_DEFAULT, Some(&hgray))
                    } else {
                        let hfit = load_fitted(hpath, mw, mh)?;
                        let hgray = image::RgbaImage::from_fn(hfit.width(), hfit.height(), |x, y| {
                            let v = luma_u8(hfit.get_pixel(x, y).0);
                            image::Rgba([v, v, v, 255])
                        });
                        super::vtf::encode_normal_with_alpha(&hfit, super::vtf::RELIEF_DEFAULT, Some(&hgray))
                    };
                    let nh = format!("{tex_a}_normalh");
                    part_free(&nh)?;
                    write(&format!("materials/{nh}.vtf"), &nh_enc.bytes)?;
                    normalh_name = Some(nh);
                }

                let pbr_name = format!("{tex_a}_pbr");
                part_free(&pbr_name)?;
                let normal_ref = names.normal.as_deref().unwrap_or("");
                dx12 = Some(dx12_pbr_vmt(&tex_a, &job.surface, normal_ref, &mrao_name, normalh_name.as_deref()));
            }

            let normal_slot = if set_paths.normal_gl { "normal_gl" } else { "normal" };
            for (slot, path) in [
                (normal_slot, &set_paths.normal),
                ("roughness", &set_paths.roughness),
                ("ao", &set_paths.ao),
                ("height", &set_paths.height),
                ("metal", &set_paths.metal),
                ("arm", &set_paths.arm),
            ] {
                if let Some(p) = path {
                    let bytes = std::fs::read(p).map_err(|e| format!("{}: {e}", p.display()))?;
                    let ext = ext_of(p);
                    let ext = if IMAGE_EXT.contains(&ext.as_str()) || ext == "vtf" { ext } else { "png".to_string() };
                    write(&format!("{}/{slot}.{ext}", set_rel(&tex_a)), &bytes)?;
                }
            }
        } else if kept_set(home, &job.material).is_none() && has_own_set_files(home, &job.material) {
            if let Some((surf, norm, block, pbr_vmt)) = preserved_set_vmt(home, &job.material, &job.surface) {
                preserved_surface = Some(surf);
                names.normal = norm;
                dx12 = Some((block, pbr_vmt));
            }
        } else if let Some(s) = job.relief {
            let n = super::vtf::encode_normal(&img, s);
            let t = format!("{tex_a}_normal");
            part_free(&t)?;
            write(&format!("materials/{t}.vtf"), &n.bytes)?;
            names.normal = Some(t);
        }
    }
    let mut surface_extra = if job.usage == Use::Wall {
        preserved_surface.unwrap_or_else(|| surface_keys(job, &names, stats.as_ref()))
    } else {
        String::new()
    };
    if job.grain && job.usage != Use::Sticker {
        surface_extra += &format!("\t\"$detail\" \"{GRAIN_TEXTURE}\"\r\n\t\"$detailscale\" \"6\"\r\n\t\"$detailblendfactor\" \"0.65\"\r\n");
    }
    let vmt = match (job.usage, &job.second) {
        (Use::Ground, Some(second)) => {
            let tex_b = match second {
                Second::Texture(t) => t.clone(),
                Second::Image(p) => {
                    let b = super::vtf::encode(&load_picture(p)?);
                    let t = format!("{}_b", job.material);
                    part_free(&t)?;
                    write(&format!("materials/{t}.vtf"), &b.bytes)?;
                    t
                }
            };
            format!(
                "\"WorldVertexTransition\"\r\n{{\r\n\t\"$basetexture\" \"{tex_a}\"\r\n\t\"$surfaceprop\" \"{s}\"\r\n\t\"$basetexture2\" \"{tex_b}\"\r\n\t\"$surfaceprop2\" \"{s}\"\r\n{surface_extra}}}\r\n",
                s = job.surface
            )
        }
        (Use::Ground, None) => return Err("для земли нужна вторая картинка: её смешивают с первой".into()),
        (Use::Sky, _) => unreachable!("the sky is written by write_sky"),
        (Use::Wall | Use::Sticker, _) => {
            let mut extra = surface_extra;
            match (job.clear, a.alpha) {
                (Clear::Cut, true) => extra += "\t\"$alphatest\" \"1\"\r\n",
                (Clear::Soft, true) => extra += "\t\"$translucent\" \"1\"\r\n",
                _ => {}
            }
            if job.glow {
                extra += "\t\"$selfillum\" \"1\"\r\n";
            }
            if job.usage == Use::Sticker {
                // overlays sit on the wall's own surface: the offset keeps them from flickering into it
                let scale = STICKER_LONG / a.w.max(a.h).max(1) as f64;
                extra += &format!("\t\"$decal\" \"1\"\r\n\t\"$decalscale\" \"{scale:.4}\"\r\n");
            }
            // the ground blends by painted alpha and does not move; walls and stickers may
            let (vars, mut proxies) = job.motion.vmt(job.usage == Use::Wall && names.normal.is_some());
            extra += &vars;
            if let Some(an) = anim {
                extra += "\t\"$frame\" \"0\"\r\n";
                proxies += &format!("\t\t\"AnimatedTexture\"\r\n\t\t{{\r\n\t\t\t\"animatedtexturevar\" \"$basetexture\"\r\n\t\t\t\"animatedtextureframenumvar\" \"$frame\"\r\n\t\t\t\"animatedtextureframerate\" \"{:.2}\"\r\n\t\t}}\r\n", an.fps);
            }
            if !proxies.is_empty() {
                extra += &format!("\t\"Proxies\"\r\n\t{{\r\n{proxies}\t}}\r\n");
            }
            if let Some((block, _)) = &dx12 {
                extra += block;
            }
            format!("\"LightmappedGeneric\"\r\n{{\r\n\t\"$basetexture\" \"{tex_a}\"\r\n\t\"$surfaceprop\" \"{}\"\r\n{extra}}}\r\n", job.surface)
        }
    };
    write(&format!("materials/{}.vmt", job.material), vmt.as_bytes())?;
    if let Some((_, pbr_vmt)) = &dx12 {
        write(&format!("materials/{}_pbr.vmt", job.material), pbr_vmt.as_bytes())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(dir: &Path, usage: Use) -> MaterialJob {
        let pic = dir.join("pic.png");
        image::RgbaImage::from_fn(96, 64, |x, y| image::Rgba([(x * 2) as u8, (y * 3) as u8, 60, 255])).save(&pic).unwrap();
        MaterialJob { image: pic.clone(), material: "mytex_t/stone".into(), usage, second: Some(Second::Image(pic)), surface: "rock".into(), clear: Clear::None, glow: false, relief: None, shiny: false, grain: false, motion: Motion::Still, sides: Vec::new(), anim: None, copy: None, set: None }
    }

    #[test]
    fn a_panorama_becomes_six_sky_faces_that_run_on_into_each_other() {
        // the colour tells where in the panorama a point came from: red across, green down
        let pano = image::RgbaImage::from_fn(256, 128, |x, y| image::Rgba([(x * 255 / 255) as u8, (y * 2) as u8, 0, 255]));
        let faces = sky_faces(&pano, 32);
        let mid = |f: &image::RgbaImage| f.get_pixel(16, 16).0;
        let near = |c: [u8; 4], u: f32, v: f32| (c[0] as f32 - u * 255.0).abs() < 6.0 && (c[1] as f32 - v * 254.0).abs() < 6.0;
        // straight ahead (+X) is the middle, -Y a quarter to the right, +Y a quarter to the left
        assert!(near(mid(&faces[0]), 0.5, 0.5), "rt {:?}", mid(&faces[0]));
        assert!(near(mid(&faces[1]), 0.75, 0.5), "ft {:?}", mid(&faces[1]));
        assert!(near(mid(&faces[3]), 0.25, 0.5), "bk {:?}", mid(&faces[3]));
        assert!(mid(&faces[4])[1] < 8 && mid(&faces[5])[1] > 246, "up {:?} dn {:?}", mid(&faces[4]), mid(&faces[5]));
        // the right edge of rt is the left edge of ft
        let (a, b) = (faces[0].get_pixel(31, 16).0, faces[1].get_pixel(0, 16).0);
        assert!((a[0] as i32 - b[0] as i32).abs() < 8, "{a:?} {b:?}");
        // the top row of rt meets the bottom row of up
        let (a, b) = (faces[0].get_pixel(16, 0).0, faces[4].get_pixel(16, 31).0);
        assert!((a[0] as i32 - b[0] as i32).abs() < 8 && (a[1] as i32 - b[1] as i32).abs() < 8, "{a:?} {b:?}");

        assert_eq!(side_of("nebo_ft"), Some(1));
        assert_eq!(side_of("sky-Bottom"), Some(5));
        assert_eq!(side_of("небо верх"), Some(4));
        assert_eq!(side_of("skyrt"), Some(0));
        assert_eq!(side_of("brick"), None);

        let dir = std::env::temp_dir().join(format!("rh_import_sky_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("pano.png");
        pano.save(&p).unwrap();
        let mut j = job(&dir, Use::Sky);
        j.image = p;
        j.material = "skybox/mytex_t_nebo".into();
        let files = make_material(&dir, &j).unwrap();
        for s in SKY_SIDES {
            let vtf = std::fs::read(dir.join(format!("materials/skybox/mytex_t_nebo{s}.vtf"))).unwrap();
            // clamped, one level, 64 across (a quarter of 256)
            assert_eq!(crate::texture::vtf_size(&vtf), Some((64, 64)));
            assert_eq!(u32::from_le_bytes(vtf[20..24].try_into().unwrap()) & 0xC, 0xC);
            let vmt = std::fs::read_to_string(dir.join(format!("materials/skybox/mytex_t_nebo{s}.vmt"))).unwrap();
            assert!(vmt.contains(&format!("\"$basetexture\" \"skybox/mytex_t_nebo{s}\"")) && vmt.contains("\"$nofog\" \"1\""), "{vmt}");
        }
        assert!(files.iter().any(|f| f == "sources/skybox/mytex_t_nebo.png"));
        // the name is taken now
        assert!(make_material(&dir, &j).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn pictures_become_one_animated_texture_and_a_gif_brings_its_frames() {
        let dir = std::env::temp_dir().join(format!("rh_import_anim_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let pics: Vec<PathBuf> = (0..3)
            .map(|k| {
                let p = dir.join(format!("f{k}.png"));
                image::RgbaImage::from_pixel(32, 32, image::Rgba([80 * k as u8, 40, 200 - 80 * k as u8, 255])).save(&p).unwrap();
                p
            })
            .collect();
        let mut j = job(&dir, Use::Wall);
        j.image = pics[0].clone();
        j.anim = Some(Anim { fps: 6.0, frames: pics[1..].to_vec() });
        make_material(&dir, &j).unwrap();
        let vtf = std::fs::read(dir.join("materials/mytex_t/stone.vtf")).unwrap();
        assert_eq!(crate::texture::frame_count(&vtf), 3);
        let vmt = std::fs::read_to_string(dir.join("materials/mytex_t/stone.vmt")).unwrap();
        let root = crate::kv::parse(&vmt);
        let proxies = root[0].children().iter().find(|n| n.key.eq_ignore_ascii_case("proxies")).unwrap();
        assert_eq!(crate::material::parse_animation(proxies), Some(6.0));
        assert_eq!(look_of_vmt(&vmt, &j.material).fps, Some(6.0));
        // the frames after the first are kept in order, and a remake with fewer drops the rest
        let kept = kept_frames(&dir, "mytex_t/stone");
        assert_eq!(kept.len(), 2);
        assert_eq!(std::fs::read(&kept[1]).unwrap(), std::fs::read(&pics[2]).unwrap());
        j.image = remake_source(&dir, "mytex_t/stone").unwrap();
        j.anim = Some(Anim { fps: 6.0, frames: kept[..1].to_vec() });
        remake_material(&dir, &j).unwrap();
        assert_eq!(kept_frames(&dir, "mytex_t/stone").len(), 1);
        assert_eq!(crate::texture::frame_count(&std::fs::read(dir.join("materials/mytex_t/stone.vtf")).unwrap()), 2);
        // and a still remake none, the material without its proxy
        j.anim = None;
        remake_material(&dir, &j).unwrap();
        assert!(kept_frames(&dir, "mytex_t/stone").is_empty());
        assert!(!std::fs::read_to_string(dir.join("materials/mytex_t/stone.vmt")).unwrap().contains("AnimatedTexture"));

        // frames of another size are refused with the frame named
        let odd = dir.join("odd.png");
        image::RgbaImage::from_pixel(16, 32, image::Rgba([1, 2, 3, 255])).save(&odd).unwrap();
        let e = animation_frames(&pics[0], &[odd]).unwrap_err();
        assert!(e.contains("кадр 2") && e.contains("16×32"), "{e}");

        // a GIF: its frames and its pace
        let gif = dir.join("fire.gif");
        {
            let f = std::fs::File::create(&gif).unwrap();
            let mut enc = image::codecs::gif::GifEncoder::new(f);
            let frames = (0..4).map(|k| image::Frame::from_parts(image::RgbaImage::from_pixel(8, 8, image::Rgba([60 * k as u8, 0, 0, 255])), 0, 0, image::Delay::from_numer_denom_ms(200, 1)));
            enc.encode_frames(frames).unwrap();
        }
        let f = load_frames(&gif).unwrap();
        assert_eq!((f.frames.len(), f.size), (4, (8, 8)));
        assert_eq!(f.fps, Some(5.0));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_picture_inside_the_pack_is_still_kept_and_glow_gets_an_alpha() {
        let dir = std::env::temp_dir().join(format!("rh_import_keep_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("materials/mytex_t")).unwrap();
        let mut j = job(&dir, Use::Wall);
        let inside = dir.join("materials/mytex_t/photo.png");
        std::fs::copy(&j.image, &inside).unwrap();
        j.image = inside.clone();
        j.glow = true;
        make_material(&dir, &j).unwrap();
        assert_eq!(std::fs::read(dir.join("sources/mytex_t/stone.png")).unwrap(), std::fs::read(&inside).unwrap());
        let vtf = std::fs::read(dir.join("materials/mytex_t/stone.vtf")).unwrap();
        // DXT5: the game masks $selfillum by the alpha and drops the glow of a texture without one
        assert_eq!(u32::from_le_bytes(vtf[52..56].try_into().unwrap()), 15);

        // a stray relief map the material never named is not taken over
        std::fs::write(dir.join("materials/mytex_t/stone_normal.vtf"), b"not ours").unwrap();
        j.image = remake_source(&dir, "mytex_t/stone").unwrap();
        j.relief = Some(2.0);
        assert!(remake_material(&dir, &j).is_err());
        assert_eq!(std::fs::read(dir.join("materials/mytex_t/stone_normal.vtf")).unwrap(), b"not ours");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_copy_takes_the_game_material_and_turns_the_colour() {
        let dir = std::env::temp_dir().join(format!("rh_import_copy_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let stock = dir.join("brickwall.png");
        image::RgbaImage::from_pixel(16, 16, image::Rgba([200, 40, 40, 255])).save(&stock).unwrap();
        let mut j = job(&dir, Use::Wall);
        j.image = stock.clone();
        j.material = "mytex_t/brick_green".into();
        let vmt = "\"lightmappedgeneric\"\r\n{\r\n\t\"$basetexture\" \"mytex_t/brick_green\"\r\n\t\"$bumpmap\" \"brick/brickwall001a_normal\"\r\n}\r\n".to_string();
        j.copy = Some(CopyJob { vmt: Some(vmt.clone()), tone: super::super::recolor::Tone { hue: 120.0, saturation: 1.0, light: 1.0 } });
        make_material(&dir, &j).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("materials/mytex_t/brick_green.vmt")).unwrap(), vmt);
        let (_, _, px) = crate::texture::load_rgba(&std::fs::read(dir.join("materials/mytex_t/brick_green.vtf")).unwrap()).unwrap();
        // red turned a third of the way round: green
        assert!(px[1] > 150 && px[0] < 80, "{:?}", &px[..4]);
        assert_eq!(std::fs::read(dir.join("sources/mytex_t/brick_green.png")).unwrap(), std::fs::read(&stock).unwrap());

        // made again: its own material text stays; the colour as it was from a game VTF is that file itself
        std::fs::write(dir.join("materials/mytex_t/brick_green.vmt"), "\"lightmappedgeneric\" { \"$basetexture\" \"mytex_t/brick_green\" \"$own\" \"1\" }").unwrap();
        let game_vtf = dir.join("brick.vtf");
        std::fs::write(&game_vtf, super::super::vtf::encode(&image::RgbaImage::from_pixel(8, 8, image::Rgba([1, 2, 3, 255]))).bytes).unwrap();
        j.image = game_vtf.clone();
        j.copy = Some(CopyJob { vmt: None, tone: Default::default() });
        remake_material(&dir, &j).unwrap();
        assert!(std::fs::read_to_string(dir.join("materials/mytex_t/brick_green.vmt")).unwrap().contains("$own"));
        assert_eq!(std::fs::read(dir.join("materials/mytex_t/brick_green.vtf")).unwrap(), std::fs::read(&game_vtf).unwrap());
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_moving_picture_is_written_and_read_back() {
        let dir = std::env::temp_dir().join(format!("rh_import_motion_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut j = job(&dir, Use::Wall);
        j.relief = Some(2.0);
        j.motion = Motion::Flow { angle: 90.0, speed: 0.25 };
        make_material(&dir, &j).unwrap();
        let vmt = std::fs::read_to_string(dir.join("materials/mytex_t/stone.vmt")).unwrap();
        // the relief moves with the picture, or the bumps would slide off the bricks
        for v in ["$basetexturetransform", "$bumptransform"] {
            assert!(vmt.contains(&format!("\"texturescrollvar\" \"{v}\"")), "{vmt}");
        }
        let d = crate::kv::parse(&vmt);
        let m = crate::material::parse_motion(d[0].block("proxies").unwrap()).unwrap();
        assert!(m[0].abs() < 1e-4 && (m[1] - 0.25).abs() < 1e-4 && m[2] == 0.0, "{m:?}");
        let back = look_of_vmt(&vmt, &j.material).motion;
        let Motion::Flow { angle, speed } = back else { panic!("{back:?}") };
        assert!((angle - 90.0).abs() < 0.01 && (speed - 0.25).abs() < 1e-4);

        j.relief = None;
        j.motion = Motion::Spin { speed: -45.0 };
        // a name already made is refused by a new texture: the card makes it again
        assert!(make_material(&dir, &j).is_err());
        remake_material(&dir, &j).unwrap();
        let vmt = std::fs::read_to_string(dir.join("materials/mytex_t/stone.vmt")).unwrap();
        assert!(vmt.contains("\"$rh_angle\" \"0\"") && !vmt.contains("$bumptransform"), "{vmt}");
        assert_eq!(look_of_vmt(&vmt, &j.material).motion, Motion::Spin { speed: -45.0 });

        // the ground blends by painted alpha: it stays still whatever the job says
        let mut g = job(&dir, Use::Ground);
        g.material = "mytex_t/field".into();
        g.motion = Motion::Spin { speed: 30.0 };
        make_material(&dir, &g).unwrap();
        assert!(!std::fs::read_to_string(dir.join("materials/mytex_t/field.vmt")).unwrap().contains("Proxies"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn relief_shine_and_grain_go_into_the_material() {
        let dir = std::env::temp_dir().join(format!("rh_import_relief_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut j = job(&dir, Use::Wall);
        j.relief = Some(3.0);
        j.shiny = true;
        j.grain = true;
        let files = make_material(&dir, &j).unwrap();
        assert_eq!(files, vec!["materials/mytex_t/stone.vtf", "sources/mytex_t/stone.png", "materials/mytex_t/stone_normal.vtf", "materials/mytex_t/stone.vmt"]);
        let vmt = std::fs::read_to_string(dir.join("materials/mytex_t/stone.vmt")).unwrap();
        for k in ["\"$bumpmap\" \"mytex_t/stone_normal\"", "\"$envmap\" \"env_cubemap\"", "\"$envmaptint\"", &format!("\"$detail\" \"{GRAIN_TEXTURE}\""), "\"$detailscale\"", "\"$detailblendfactor\""] {
            assert!(vmt.contains(k), "{k} in {vmt}");
        }
        // the packing walk finds the relief map by the material
        assert_eq!(vmt_refs(&vmt).0, vec!["mytex_t/stone", "mytex_t/stone_normal", GRAIN_TEXTURE]);
        let n = std::fs::read(dir.join("materials/mytex_t/stone_normal.vtf")).unwrap();
        assert_eq!(u32::from_le_bytes(n[20..24].try_into().unwrap()) & 0x80, 0x80);

        // ground: grain only, the relief and shine choices of a wall do not apply
        let mut g = job(&dir, Use::Ground);
        g.material = "mytex_t/field".into();
        g.relief = Some(3.0);
        g.shiny = true;
        g.grain = true;
        make_material(&dir, &g).unwrap();
        let vmt = std::fs::read_to_string(dir.join("materials/mytex_t/field.vmt")).unwrap();
        assert!(vmt.starts_with("\"WorldVertexTransition\"") && vmt.contains("$detail") && !vmt.contains("$bumpmap") && !vmt.contains("$envmap"), "{vmt}");

        // a plain wall stays as it was
        let mut p = job(&dir, Use::Wall);
        p.material = "mytex_t/plain".into();
        make_material(&dir, &p).unwrap();
        let vmt = std::fs::read_to_string(dir.join("materials/mytex_t/plain.vmt")).unwrap();
        assert!(!vmt.contains("$bumpmap") && !vmt.contains("$detail") && !vmt.contains("$envmap"), "{vmt}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn texture_set_writes_stock_and_dx12_pbr_companion_flips_gl_and_cleans_up_on_remake() {
        let dir = std::env::temp_dir().join(format!("rh_import_texset_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let col = dir.join("brick_diff.png");
        let nor = dir.join("brick_nor_gl.png");
        let rgh = dir.join("brick_rough.png");
        let hgt = dir.join("brick_disp.png");
        image::RgbaImage::from_pixel(32, 32, image::Rgba([180, 100, 80, 255])).save(&col).unwrap();
        // OpenGL normal tilted upwards (green = 210 -> DirectX green ~ 45)
        image::RgbaImage::from_pixel(32, 32, image::Rgba([128, 210, 220, 255])).save(&nor).unwrap();
        // roughness = 180 -> gloss = 75
        image::RgbaImage::from_pixel(32, 32, image::Rgba([180, 180, 180, 255])).save(&rgh).unwrap();
        image::RgbaImage::from_pixel(32, 32, image::Rgba([90, 90, 90, 255])).save(&hgt).unwrap();

        let mut j = job(&dir, Use::Wall);
        j.image = col;
        j.material = "mytex_t/brick".into();
        j.relief = Some(4.0); // set's normal wins over generated relief
        j.set = Some(TexMaps {
            normal: Some(nor.clone()),
            roughness: Some(rgh.clone()),
            ao: None,
            height: Some(hgt),
            metal: None,
            arm: None,
            normal_gl: true,
        });
        make_material(&dir, &j).unwrap();

        // Stock .vmt holds no $mraotexture and ends with the >=DX120 fallback block
        let vmt = std::fs::read_to_string(dir.join("materials/mytex_t/brick.vmt")).unwrap();
        assert!(vmt.starts_with("\"LightmappedGeneric\""), "{vmt}");
        for k in [
            "\"$basetexture\" \"mytex_t/brick\"",
            "\"$bumpmap\" \"mytex_t/brick_normal\"",
            "\"$normalmapalphaenvmapmask\" \"1\"",
            "\"$envmap\" \"env_cubemap\"",
            "\"$envmaptint\"",
        ] {
            assert!(vmt.contains(k), "{k} in {vmt}");
        }
        assert!(!vmt.contains("$mraotexture"), "no $mraotexture in stock material: {vmt}");
        assert!(!vmt.contains("$parallax"), "no parallax keys in stock material: {vmt}");
        assert!(vmt.ends_with("\t\">=DX120\"\r\n\t{\r\n\t\t\"$fallbackmaterial\" \"mytex_t/brick_pbr\"\r\n\t}\r\n}\r\n"), "{vmt}");

        // Companion _pbr.vmt uses PBR_Brush with _normalh, _mrao and parallax keys
        let pbr_vmt = std::fs::read_to_string(dir.join("materials/mytex_t/brick_pbr.vmt")).unwrap();
        assert!(pbr_vmt.starts_with("\"PBR_Brush\""), "{pbr_vmt}");
        for k in [
            "\"$basetexture\" \"mytex_t/brick\"",
            "\"$bumpmap\" \"mytex_t/brick_normalh\"",
            "\"$mraotexture\" \"mytex_t/brick_mrao\"",
            "\"$envmap\" \"env_cubemap\"",
            "\"$surfaceprop\" \"rock\"",
            "\"$parallax\" \"1\"",
            "\"$parallaxdepth\" \"0.03\"",
            "\"$parallaxcenter\" \"0.5\"",
        ] {
            assert!(pbr_vmt.contains(k), "{k} in {pbr_vmt}");
        }
        assert!(is_pbr_part("mytex_t/brick_pbr", |b| match b {
            "mytex_t/brick" => Some(vmt.clone()),
            "mytex_t/brick_pbr" => Some(pbr_vmt.clone()),
            _ => None,
        }));
        assert!(!is_pbr_part("mytex_t/brick_pbr", |_| None));

        // normal VTF reads back with flipped green and gloss in alpha
        let nvtf = std::fs::read(dir.join("materials/mytex_t/brick_normal.vtf")).unwrap();
        let (nw, nh, npx) = crate::texture::load_rgba(&nvtf).expect("set normal reads back");
        assert_eq!((nw, nh), (32, 32));
        assert!(npx[1] < 80, "OpenGL green flipped for DirectX: {:?}", &npx[..4]);
        assert!((npx[3] as i32 - 75).abs() <= 2, "gloss alpha survived: {:?}", &npx[..4]);

        // normalh VTF reads back with flipped green and height in alpha (BGRA8888); no separate _height.vtf
        assert!(!dir.join("materials/mytex_t/brick_height.vtf").exists());
        let nhvtf = std::fs::read(dir.join("materials/mytex_t/brick_normalh.vtf")).unwrap();
        assert_eq!(u32::from_le_bytes(nhvtf[52..56].try_into().unwrap()), 12);
        let (nhw, nhh, nhpx) = crate::texture::load_rgba(&nhvtf).expect("normalh reads back");
        assert_eq!((nhw, nhh), (32, 32));
        assert!(nhpx[1] < 80 && (nhpx[3] as i32 - 90).abs() <= 2, "normalh green & height alpha: {:?}", &nhpx[..4]);

        // MRAO VTF reads back: R ~ 0 (metal), G ~ 180 (roughness), B ~ 255 (default AO)
        let mvtf = std::fs::read(dir.join("materials/mytex_t/brick_mrao.vtf")).unwrap();
        let (mw, mh, mpx) = crate::texture::load_rgba(&mvtf).expect("mrao reads back");
        assert_eq!((mw, mh), (32, 32));
        assert!(mpx[0] < 16 && (mpx[1] as i32 - 180).abs() < 16 && mpx[2] > 240, "{:?}", &mpx[..4]);

        let kept = kept_set(&dir, "mytex_t/brick").expect("set sources kept");
        assert!(kept.normal.is_some() && kept.normal_gl && kept.roughness.is_some() && kept.height.is_some());

        // look_of_vmt / look_of_material read the set back without being confused by >=DX120
        let look = look_of_material(&dir, &vmt, "mytex_t/brick");
        assert!(look.has_set && look.relief.is_none() && !look.shiny, "{look:?}");

        // Without height map: _pbr.vmt names _normal (not _normalh), has no $parallax, and _normalh.vtf is removed
        j.image = remake_source(&dir, "mytex_t/brick").unwrap();
        j.set = Some(TexMaps { normal: Some(nor.clone()), roughness: Some(rgh), normal_gl: true, ..Default::default() });
        remake_material(&dir, &j).unwrap();
        let pbr_no_h = std::fs::read_to_string(dir.join("materials/mytex_t/brick_pbr.vmt")).unwrap();
        assert!(pbr_no_h.contains("\"$bumpmap\" \"mytex_t/brick_normal\"") && !pbr_no_h.contains("$parallax"), "{pbr_no_h}");
        assert!(!dir.join("materials/mytex_t/brick_normalh.vtf").exists());

        // Remake without the set removes _normal, _mrao, _normalh, _pbr.vmt, kept set sources, and the >=DX120 block
        j.image = remake_source(&dir, "mytex_t/brick").unwrap();
        j.relief = None;
        j.set = None;
        remake_material(&dir, &j).unwrap();
        assert!(!dir.join("materials/mytex_t/brick_normal.vtf").exists());
        assert!(!dir.join("materials/mytex_t/brick_mrao.vtf").exists());
        assert!(!dir.join("materials/mytex_t/brick_normalh.vtf").exists());
        assert!(!dir.join("materials/mytex_t/brick_pbr.vmt").exists());
        assert!(kept_set(&dir, "mytex_t/brick").is_none());
        let plain_vmt = std::fs::read_to_string(dir.join("materials/mytex_t/brick.vmt")).unwrap();
        assert!(!plain_vmt.contains(">=DX120") && !plain_vmt.contains("$fallbackmaterial"), "{plain_vmt}");

        // Another texture named <name>_mrao or <name>_pbr is never overwritten
        std::fs::write(dir.join("materials/mytex_t/brick_mrao.vtf"), b"other texture").unwrap();
        j.set = Some(TexMaps { normal: Some(nor), ..Default::default() });
        assert!(remake_material(&dir, &j).is_err());
        assert_eq!(std::fs::read(dir.join("materials/mytex_t/brick_mrao.vtf")).unwrap(), b"other texture");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_texture_is_made_again_under_its_name() {
        let dir = std::env::temp_dir().join(format!("rh_import_remake_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut j = job(&dir, Use::Wall);
        make_material(&dir, &j).unwrap();
        // the card opens again from the kept picture, not from the compressed texture
        let src = remake_source(&dir, &j.material).unwrap();
        assert_eq!(src, dir.join("sources/mytex_t/stone.png"));
        assert_eq!(std::fs::read(&src).unwrap(), std::fs::read(dir.join("pic.png")).unwrap());
        let plain = std::fs::read_to_string(dir.join("materials/mytex_t/stone.vmt")).unwrap();
        assert_eq!(look_of_vmt(&plain, &j.material), Look { usage: Use::Wall, surface: "rock".into(), clear: Clear::None, glow: false, relief: None, shiny: false, grain: false, motion: Motion::Still, fps: None, more: None, second_texture: None, copy_of: None, tone: None, has_set: false });

        // relief and glow on, from the kept picture
        j.image = src.clone();
        j.relief = Some(4.0);
        j.glow = true;
        let files = remake_material(&dir, &j).unwrap();
        assert!(files.contains(&"materials/mytex_t/stone_normal.vtf".to_string()) && !files.iter().any(|f| f.starts_with("sources/")), "{files:?}");
        let vmt = std::fs::read_to_string(dir.join("materials/mytex_t/stone.vmt")).unwrap();
        let look = look_of_vmt(&vmt, &j.material);
        assert!(look.glow && look.relief.is_some(), "{vmt}");
        assert!(dir.join("materials/mytex_t/stone_normal.vtf").is_file() && src.is_file());
        assert!(!dir.join(".remake").exists(), "nothing staged is left behind");

        // relief off again: its map goes; a texture of its own that ends in _normal would stay
        j.relief = None;
        remake_material(&dir, &j).unwrap();
        assert!(!dir.join("materials/mytex_t/stone_normal.vtf").exists());
        assert!(!std::fs::read_to_string(dir.join("materials/mytex_t/stone.vmt")).unwrap().contains("$bumpmap"));

        // a picture that does not open leaves the old texture whole
        let before = std::fs::read(dir.join("materials/mytex_t/stone.vtf")).unwrap();
        j.image = dir.join("missing.png");
        assert!(remake_material(&dir, &j).is_err());
        assert_eq!(std::fs::read(dir.join("materials/mytex_t/stone.vtf")).unwrap(), before);
        assert!(std::fs::read_to_string(dir.join("materials/mytex_t/stone.vmt")).unwrap().contains("$selfillum"));

        // the ground's second picture kept beside it; a game texture as the second is remembered by name
        let g = job(&dir, Use::Ground);
        let mut g = MaterialJob { material: "mytex_t/field".into(), ..g };
        make_material(&dir, &g).unwrap();
        assert!(kept_source(&dir, "mytex_t/field_b").is_some());
        g.second = Some(Second::Texture("nature/grass01".into()));
        g.image = remake_source(&dir, "mytex_t/field").unwrap();
        remake_material(&dir, &g).unwrap();
        assert!(!dir.join("materials/mytex_t/field_b.vtf").exists());
        let look = look_of_vmt(&std::fs::read_to_string(dir.join("materials/mytex_t/field.vmt")).unwrap(), "mytex_t/field");
        assert_eq!((look.usage, look.second_texture.as_deref()), (Use::Ground, Some("nature/grass01")));

        // a texture of its own named where the relief map would go (one that came with a pack) is not overwritten
        let mut other = job(&dir, Use::Wall);
        other.material = "mytex_t/stone_normal".into();
        assert!(make_material(&dir, &other).is_err(), "a new texture does not take the relief map's name");
        make_in(&dir, &dir, &other).unwrap();
        let theirs = std::fs::read(dir.join("materials/mytex_t/stone_normal.vtf")).unwrap();
        j.image = remake_source(&dir, "mytex_t/stone").unwrap();
        j.relief = Some(2.0);
        assert!(remake_material(&dir, &j).is_err());
        assert_eq!(std::fs::read(dir.join("materials/mytex_t/stone_normal.vtf")).unwrap(), theirs);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn slugs() {
        assert_eq!(slug("Камень стены"), "kamen_steny");
        assert_eq!(slug("Old Bricks (2).png"), "old_bricks_2_png");
        assert_eq!(slug("…"), "material");
    }

    #[test]
    fn game_paths() {
        assert_eq!(game_rel(Path::new("C:/x/Mats/materials/Brick/A.vmt")).as_deref(), Some("materials/brick/a.vmt"));
        assert_eq!(game_rel(Path::new("C:/x/a.vmt")), None);
    }

    #[test]
    fn vmt_textures() {
        let (t, inc) = vmt_refs("\"LightmappedGeneric\"\n{\n\"$basetexture\" \"Brick\\Wall01\"\n\"$bumpmap\" \"brick/wall01_n.vtf\"\n\"$surfaceprop\" \"stone\"\n}\n");
        assert_eq!(t, vec!["brick/wall01", "brick/wall01_n"]);
        assert!(inc.is_none());
    }

    #[test]
    fn vmt_refs_with_finds_existing_textures_under_any_key_and_skips_non_paths() {
        let vmt = "\"LightmappedGeneric\"\n{\n\
            \t\"$basetexture\" \"my/rock\"\n\
            \t\"$mraotexture\" \"materials\\My\\Rock_mrao.vtf\"\n\
            \t\"$emissiontexture\" \"my/nowhere\"\n\
            \t\"$envmap\" \"env_cubemap\"\n\
            \t\"$envmaptint\" \"[0.15 0.15 0.15]\"\n\
            \t\"$normalmapalphaenvmapmask\" \"1\"\n\
            \t\"$customvec\" \"0 1 0\"\n\
            \t\"$rt\" \"_rt_Camera\"\n\
            \t\">=dx90\"\n\t{\n\t\t\"$custommap\" \"my/dx9_extra\"\n\t}\n\
            \t\"Proxies\"\n\t{\n\t\t\"TextureScroll\"\n\t\t{\n\t\t\t\"texturescrollvar\" \"$basetexturetransform\"\n\t\t\t\"texturescrollrate\" \"0.5\"\n\t\t}\n\t}\n\
            }\n";
        let mut asked = Vec::new();
        let (tex, inc) = vmt_refs_with(vmt, |rel| {
            asked.push(rel.to_string());
            rel == "materials/my/rock_mrao.vtf" || rel == "materials/my/dx9_extra.vtf"
        });
        assert!(inc.is_none());
        // known key `$basetexture` is kept even though the predicate returned false; unknown keys need to exist
        assert_eq!(tex, vec!["my/rock", "my/rock_mrao", "my/dx9_extra"]);
        // numbers, vectors, env_cubemap, _rt_* and $vars never even reach the predicate
        assert!(asked.iter().all(|r| !r.contains("env_cubemap") && !r.contains("[") && !r.contains("_rt_") && !r.contains("$") && !r.contains("0.5") && !r.contains("/1.")), "{asked:?}");
    }

    #[test]
    fn vmt_refs_with_allows_underscore_folders_skips_non_texture_keys_and_reads_dx12_known_keys() {
        let vmt = "\"LightmappedGeneric\"\n{\n\
            \t\"$basetexture\" \"_shared/base\"\n\
            \t\"$custommask\" \"_shared/mask\"\n\
            \t\"$rt\" \"_rt_camera\"\n\
            \t\"$surfaceprop\" \"metal\"\n\
            \t\"$surfaceprop2\" \"wood\"\n\
            \t\"%compileclip\" \"metal\"\n\
            \t\"%tooltexture\" \"my/tool\"\n\
            \t\">=DX120\"\n\t{\n\t\t\"$bumpmap\" \"my/dx12_bump\"\n\t\t\"$fallbackmaterial\" \"my/pbr\"\n\t}\n\
            \t\"Proxies\"\n\t{\n\t\t\"CustomProxy\"\n\t\t{\n\t\t\t\"param\" \"metal\"\n\t\t}\n\t}\n\
            }\n";
        let mut asked = Vec::new();
        let (tex, _) = vmt_refs_with(vmt, |rel| {
            asked.push(rel.to_string());
            // Pretend metal.vtf, wood.vtf, _shared/mask.vtf, my/tool.vtf all exist
            matches!(
                rel,
                "materials/metal.vtf" | "materials/wood.vtf" | "materials/_shared/mask.vtf" | "materials/my/tool.vtf"
            )
        });
        assert!(tex.contains(&"_shared/base".to_string()), "underscore folder under known key: {tex:?}");
        assert!(tex.contains(&"_shared/mask".to_string()), "underscore folder under any key: {tex:?}");
        assert!(tex.contains(&"my/tool".to_string()), "%tooltexture is allowed: {tex:?}");
        assert!(tex.contains(&"my/dx12_bump".to_string()), "known texture inside >=DX120 is listed: {tex:?}");
        assert!(!tex.contains(&"metal".to_string()), "$surfaceprop/%compile*/Proxies never claim metal.vtf: {tex:?}");
        assert!(!tex.contains(&"wood".to_string()), "$surfaceprop2 never claims wood.vtf: {tex:?}");
        assert!(!asked.iter().any(|r| r.contains("metal") || r.contains("wood") || r.contains("_rt_")), "{asked:?}");
    }

    #[test]
    fn ownership_protects_handwritten_pbr_comment_mentions_and_shared_vtfs() {
        let dir = std::env::temp_dir().join(format!("rh_import_own_rules_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("materials/mytex_t")).unwrap();

        let col = dir.join("col.png");
        let nor = dir.join("nor.png");
        image::RgbaImage::from_pixel(16, 16, image::Rgba([140, 120, 100, 255])).save(&col).unwrap();
        image::RgbaImage::from_pixel(16, 16, image::Rgba([128, 128, 255, 255])).save(&nor).unwrap();

        // (a) Hand-written <m>_pbr.vmt (extra key $emissiontexture) is NOT ours: never overwritten or deleted
        let mut j = job(&dir, Use::Wall);
        j.image = col.clone();
        j.material = "mytex_t/hand".into();
        make_material(&dir, &j).unwrap();
        let hand_base = "\"LightmappedGeneric\"\r\n{\r\n\t\"$basetexture\" \"mytex_t/hand\"\r\n\t\">=DX120\"\r\n\t{\r\n\t\t\"$fallbackmaterial\" \"mytex_t/hand_pbr\"\r\n\t}\r\n}\r\n";
        let hand_pbr = "\"PBR_Brush\"\r\n{\r\n\t\"$basetexture\" \"mytex_t/hand\"\r\n\t\"$mraotexture\" \"mytex_t/hand_mrao\"\r\n\t\"$emissiontexture\" \"mytex_t/hand_emit\"\r\n}\r\n";
        std::fs::write(dir.join("materials/mytex_t/hand.vmt"), hand_base).unwrap();
        std::fs::write(dir.join("materials/mytex_t/hand_pbr.vmt"), hand_pbr).unwrap();
        assert!(!is_own_pbr_vmt(hand_pbr));
        assert!(!owns(&dir, "mytex_t/hand", "mytex_t/hand_pbr"));
        assert!(!is_pbr_part("mytex_t/hand_pbr", |n| match n {
            "mytex_t/hand" => Some(hand_base.into()),
            "mytex_t/hand_pbr" => Some(hand_pbr.into()),
            _ => None,
        }));
        // Remake WITH a set must fail ("name is taken") and leave hand_pbr untouched
        j.image = remake_source(&dir, "mytex_t/hand").unwrap();
        j.set = Some(TexMaps { normal: Some(nor.clone()), ..Default::default() });
        assert!(remake_material(&dir, &j).is_err());
        assert_eq!(std::fs::read_to_string(dir.join("materials/mytex_t/hand_pbr.vmt")).unwrap(), hand_pbr);
        // Remake WITHOUT a set must NOT delete hand_pbr
        j.set = None;
        remake_material(&dir, &j).unwrap();
        assert_eq!(std::fs::read_to_string(dir.join("materials/mytex_t/hand_pbr.vmt")).unwrap(), hand_pbr);

        // (b) A .vtf only mentioned inside a // comment is NOT owned
        let mut c = job(&dir, Use::Wall);
        c.image = col.clone();
        c.material = "mytex_t/commented".into();
        make_material(&dir, &c).unwrap();
        std::fs::write(
            dir.join("materials/mytex_t/commented.vmt"),
            "\"LightmappedGeneric\"\r\n{\r\n\t\"$basetexture\" \"mytex_t/commented\"\r\n\t// \"$bumpmap\" \"mytex_t/commented_normal\"\r\n}\r\n",
        )
        .unwrap();
        std::fs::write(dir.join("materials/mytex_t/commented_normal.vtf"), b"keep me").unwrap();
        assert!(!owns(&dir, "mytex_t/commented", "mytex_t/commented_normal"));
        c.image = remake_source(&dir, "mytex_t/commented").unwrap();
        remake_material(&dir, &c).unwrap();
        assert_eq!(std::fs::read(dir.join("materials/mytex_t/commented_normal.vtf")).unwrap(), b"keep me");

        // (c) A part .vtf also named by ANOTHER material in the pack is shared: never deleted on remake
        let mut s = job(&dir, Use::Wall);
        s.image = col;
        s.material = "mytex_t/shared".into();
        s.set = Some(TexMaps { normal: Some(nor), ..Default::default() });
        make_material(&dir, &s).unwrap();
        std::fs::write(
            dir.join("materials/mytex_t/borrower.vmt"),
            "\"LightmappedGeneric\"\r\n{\r\n\t\"$basetexture\" \"mytex_t/shared\"\r\n\t\"$custommap\" \"mytex_t/shared_mrao\"\r\n}\r\n",
        )
        .unwrap();
        let mrao_bytes = std::fs::read(dir.join("materials/mytex_t/shared_mrao.vtf")).unwrap();
        s.image = remake_source(&dir, "mytex_t/shared").unwrap();
        s.set = None;
        remake_material(&dir, &s).unwrap();
        assert!(!dir.join("materials/mytex_t/shared_normal.vtf").exists(), "unshared _normal is removed");
        assert!(!dir.join("materials/mytex_t/shared_pbr.vmt").exists(), "unshared _pbr is removed");
        assert_eq!(std::fs::read(dir.join("materials/mytex_t/shared_mrao.vtf")).unwrap(), mrao_bytes, "shared _mrao stays");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn drop_plan_keeps_existing_project_files_and_refuses_unsafe_dependency_paths() {
        let dir = std::env::temp_dir().join(format!("rh_import_plan_safe_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let proj = dir.join("proj");
        let drop_dir = dir.join("drop");
        std::fs::create_dir_all(proj.join("materials/other")).unwrap();
        std::fs::create_dir_all(&drop_dir).unwrap();

        // Project already holds materials/other/existing.vmt with its own bytes
        std::fs::write(proj.join("materials/other/existing.vmt"), b"project copy").unwrap();
        let vfs = Vfs::build(&[]);
        vfs.set_project(Some(proj.clone()));

        // Dropped wall.vmt falls back to other/existing, and an unrelated existing.vmt lies beside it
        let wall_vmt = drop_dir.join("wall.vmt");
        std::fs::write(&wall_vmt, "\"LightmappedGeneric\"\n{\n\t\"$basetexture\" \"my/wall\"\n\t\">=DX120\"\n\t{\n\t\t\"$fallbackmaterial\" \"other/existing\"\n\t}\n}\n").unwrap();
        std::fs::write(drop_dir.join("wall.vtf"), b"walltex").unwrap();
        std::fs::write(drop_dir.join("existing.vmt"), b"dropped different copy").unwrap();

        let p = plan(&[wall_vmt], &vfs, "rh_test");
        assert!(!p.copies.iter().any(|c| c.rel == "materials/other/existing.vmt"), "must not overwrite project file: {:?}", p.copies);
        assert!(p.refused.iter().any(|(n, _)| n == "existing.vmt"), "conflict reported in refused: {:?}", p.refused);

        // Unsafe dependency paths (.. and absolute) in both $fallbackmaterial and any-key texture are refused
        let bad_dir = dir.join("bad");
        std::fs::create_dir_all(&bad_dir).unwrap();
        let bad_vmt = bad_dir.join("bad.vmt");
        std::fs::write(
            &bad_vmt,
            "\"LightmappedGeneric\"\n{\n\t\"$basetexture\" \"my/bad\"\n\t\"$customtex\" \"../escape/secret\"\n\t\"$abspic\" \"/abs/secret2\"\n\t\">=DX120\"\n\t{\n\t\t\"$fallbackmaterial\" \"../escape/evil_pbr\"\n\t}\n}\n",
        )
        .unwrap();
        std::fs::write(bad_dir.join("bad.vtf"), b"ok").unwrap();
        std::fs::write(bad_dir.join("secret.vtf"), b"s1").unwrap();
        std::fs::write(bad_dir.join("secret2.vtf"), b"s2").unwrap();
        std::fs::write(bad_dir.join("evil_pbr.vmt"), b"evil").unwrap();

        let p2 = plan(&[bad_vmt], &vfs, "rh_test");
        assert!(!p2.copies.iter().any(|c| c.rel.contains("escape") || c.rel.contains("evil") || c.rel.contains("secret")), "unsafe deps never copied: {:?}", p2.copies);
        assert!(p2.refused.len() >= 3, "all three unsafe paths refused: {:?}", p2.refused);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn remake_without_set_sources_preserves_maps_and_companion_while_updating_surfaceprop() {
        let dir = std::env::temp_dir().join(format!("rh_import_nosrc_set_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let col = dir.join("col.png");
        let nor = dir.join("nor.png");
        let rgh = dir.join("rgh.png");
        let hgt = dir.join("hgt.png");
        image::RgbaImage::from_pixel(16, 16, image::Rgba([160, 120, 100, 255])).save(&col).unwrap();
        image::RgbaImage::from_pixel(16, 16, image::Rgba([128, 128, 255, 255])).save(&nor).unwrap();
        image::RgbaImage::from_pixel(16, 16, image::Rgba([150, 150, 150, 255])).save(&rgh).unwrap();
        image::RgbaImage::from_pixel(16, 16, image::Rgba([100, 100, 100, 255])).save(&hgt).unwrap();

        let mut j = job(&dir, Use::Wall);
        j.image = col;
        j.material = "mytex_t/imported".into();
        j.surface = "rock".into();
        j.set = Some(TexMaps { normal: Some(nor), roughness: Some(rgh), height: Some(hgt), ..Default::default() });
        make_material(&dir, &j).unwrap();

        // Simulate pack arriving from another machine: sources/<m>.set/ is gone
        std::fs::remove_dir_all(dir.join(set_rel("mytex_t/imported"))).unwrap();
        let before_nor = std::fs::read(dir.join("materials/mytex_t/imported_normal.vtf")).unwrap();
        let before_mrao = std::fs::read(dir.join("materials/mytex_t/imported_mrao.vtf")).unwrap();
        let before_nh = std::fs::read(dir.join("materials/mytex_t/imported_normalh.vtf")).unwrap();

        assert!(has_own_set_files(&dir, "mytex_t/imported"));
        assert!(kept_set(&dir, "mytex_t/imported").is_none());

        // User opens card and only changes the footstep sound to "brick"
        j.image = remake_source(&dir, "mytex_t/imported").unwrap();
        j.surface = "brick".into();
        j.set = None;
        remake_material(&dir, &j).unwrap();

        // Part files stay untouched, surface keys and DX12 block stay, surfaceprop updates in both .vmt files
        assert_eq!(std::fs::read(dir.join("materials/mytex_t/imported_normal.vtf")).unwrap(), before_nor);
        assert_eq!(std::fs::read(dir.join("materials/mytex_t/imported_mrao.vtf")).unwrap(), before_mrao);
        assert_eq!(std::fs::read(dir.join("materials/mytex_t/imported_normalh.vtf")).unwrap(), before_nh);
        let vmt = std::fs::read_to_string(dir.join("materials/mytex_t/imported.vmt")).unwrap();
        let pbr = std::fs::read_to_string(dir.join("materials/mytex_t/imported_pbr.vmt")).unwrap();
        assert!(vmt.contains("\"$surfaceprop\" \"brick\"") && vmt.contains("\"$bumpmap\" \"mytex_t/imported_normal\"") && vmt.contains("\"$normalmapalphaenvmapmask\" \"1\"") && vmt.contains("\"$fallbackmaterial\" \"mytex_t/imported_pbr\""), "{vmt}");
        assert!(pbr.contains("\"$surfaceprop\" \"brick\"") && pbr.contains("\"$bumpmap\" \"mytex_t/imported_normalh\"") && pbr.contains("\"$parallax\" \"1\""), "{pbr}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn colour_plus_height_without_normal_derives_normal_and_normalh() {
        let dir = std::env::temp_dir().join(format!("rh_import_height_only_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let col = dir.join("col.png");
        let hgt = dir.join("hgt.png");
        image::RgbaImage::from_pixel(64, 64, image::Rgba([180, 140, 120, 255])).save(&col).unwrap();
        // Bright ridge band in the middle so derived normals have clear non-flat X slopes
        image::RgbaImage::from_fn(64, 64, |x, _| {
            let v = if (24..40).contains(&x) { 230 } else { 30 };
            image::Rgba([v, v, v, 255])
        })
        .save(&hgt)
        .unwrap();

        let mut j = job(&dir, Use::Wall);
        j.image = col;
        j.material = "mytex_t/ridge".into();
        j.set = Some(TexMaps { height: Some(hgt), ..Default::default() });
        make_material(&dir, &j).unwrap();

        let vmt = std::fs::read_to_string(dir.join("materials/mytex_t/ridge.vmt")).unwrap();
        let pbr = std::fs::read_to_string(dir.join("materials/mytex_t/ridge_pbr.vmt")).unwrap();
        assert!(vmt.contains("\"$bumpmap\" \"mytex_t/ridge_normal\"") && vmt.contains("\"$fallbackmaterial\" \"mytex_t/ridge_pbr\""), "{vmt}");
        assert!(pbr.contains("\"$bumpmap\" \"mytex_t/ridge_normalh\"") && pbr.contains("\"$parallax\" \"1\""), "{pbr}");

        // Stock _normal.vtf has non-flat slope derived from height
        let nvtf = std::fs::read(dir.join("materials/mytex_t/ridge_normal.vtf")).unwrap();
        let (nw, _, npx) = crate::texture::load_rgba(&nvtf).unwrap();
        let at_n = |x: u32, y: u32| &npx[((y * nw + x) * 4) as usize..((y * nw + x) * 4 + 4) as usize];
        assert!(at_n(23, 10)[0] < 110 && at_n(40, 10)[0] > 146, "normal slopes from height: {:?} {:?}", at_n(23, 10), at_n(40, 10));

        // Companion _normalh.vtf has non-flat slope AND height in alpha
        let nhvtf = std::fs::read(dir.join("materials/mytex_t/ridge_normalh.vtf")).unwrap();
        let (nhw, _, nhpx) = crate::texture::load_rgba(&nhvtf).unwrap();
        let at_nh = |x: u32, y: u32| &nhpx[((y * nhw + x) * 4) as usize..((y * nhw + x) * 4 + 4) as usize];
        assert!(at_nh(23, 10)[0] < 110 && at_nh(40, 10)[0] > 146, "normalh slopes: {:?} {:?}", at_nh(23, 10), at_nh(40, 10));
        assert!(at_nh(30, 10)[3] > 210 && at_nh(5, 10)[3] < 50, "height alpha in _normalh: {:?} {:?}", at_nh(30, 10), at_nh(5, 10));

        // MRAO is BGR888 (format 3)
        let mvtf = std::fs::read(dir.join("materials/mytex_t/ridge_mrao.vtf")).unwrap();
        assert_eq!(u32::from_le_bytes(mvtf[52..56].try_into().unwrap()), 3);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn large_set_maps_are_fitted_on_decode_and_mrao_is_capped_at_512() {
        let dir = std::env::temp_dir().join(format!("rh_import_fit_cap_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        let col = dir.join("big_col.png");
        let nor = dir.join("big_nor.png");
        let rgh = dir.join("big_rgh.png");
        image::RgbaImage::from_pixel(1024, 1024, image::Rgba([120, 100, 90, 255])).save(&col).unwrap();
        image::RgbaImage::from_pixel(1024, 1024, image::Rgba([128, 128, 255, 255])).save(&nor).unwrap();
        image::RgbaImage::from_pixel(1024, 1024, image::Rgba([140, 140, 140, 255])).save(&rgh).unwrap();

        let fitted = load_fitted(&rgh, 512, 512).unwrap();
        assert_eq!(fitted.dimensions(), (512, 512));

        let mut j = job(&dir, Use::Wall);
        j.image = col;
        j.material = "mytex_t/big".into();
        j.set = Some(TexMaps { normal: Some(nor), roughness: Some(rgh), ..Default::default() });
        make_material(&dir, &j).unwrap();

        assert_eq!(crate::texture::vtf_size(&std::fs::read(dir.join("materials/mytex_t/big.vtf")).unwrap()), Some((1024, 1024)));
        assert_eq!(crate::texture::vtf_size(&std::fs::read(dir.join("materials/mytex_t/big_normal.vtf")).unwrap()), Some((1024, 1024)));
        let mvtf = std::fs::read(dir.join("materials/mytex_t/big_mrao.vtf")).unwrap();
        assert_eq!(crate::texture::vtf_size(&mvtf), Some((512, 512)));
        assert_eq!(u32::from_le_bytes(mvtf[52..56].try_into().unwrap()), 3);
        let _ = std::fs::remove_dir_all(dir);
    }
}
