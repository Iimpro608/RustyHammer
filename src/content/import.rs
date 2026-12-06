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

/// Texture paths (under materials/, no extension) a .vmt names, and a material it includes (patch shader).
pub fn vmt_refs(text: &str) -> (Vec<String>, Option<String>) {
    let nodes = crate::kv::parse(text);
    let mut tex = Vec::new();
    let mut include = None;
    fn walk(n: &crate::kv::Node, tex: &mut Vec<String>, include: &mut Option<String>) {
        for c in n.children() {
            if let Some(v) = c.str() {
                let k = c.key.to_ascii_lowercase();
                // `$envmap env_cubemap` names no file: the map's reflection points stand in
                if TEX_KEYS.contains(&k.as_str()) && !v.trim().is_empty() && !v.starts_with('_') && !v.eq_ignore_ascii_case("env_cubemap") {
                    tex.push(normalize(v).trim_start_matches("materials/").trim_end_matches(".vtf").to_string());
                } else if k == "include" {
                    *include = Some(normalize(v).trim_start_matches("materials/").trim_end_matches(".vmt").to_string());
                }
            } else {
                walk(c, tex, include);
            }
        }
    }
    for n in &nodes {
        walk(n, &mut tex, &mut include);
    }
    (tex, include)
}

/// Other materials a .vmt names: the underside of a water, the overlay seen from under it, a fallback.
pub fn vmt_materials(text: &str) -> Vec<String> {
    fn walk(n: &crate::kv::Node, out: &mut Vec<String>) {
        for c in n.children() {
            match c.str() {
                Some(v) if ["$bottommaterial", "$underwateroverlay", "$fallbackmaterial"].iter().any(|k| c.key.eq_ignore_ascii_case(k)) && !v.trim().is_empty() => {
                    out.push(normalize(v.trim()).trim_start_matches("materials/").trim_end_matches(".vmt").to_string());
                }
                Some(_) => {}
                None => walk(c, out),
            }
        }
    }
    let mut out = Vec::new();
    for n in &crate::kv::parse(text) {
        walk(n, &mut out);
    }
    out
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
        if taken.insert(rel.clone()) {
            plan.copies.push(Copy { src, rel });
        }
    };
    // a material and the textures it names, found in the drop, beside the file or in the folder it came from
    let find_material = |m: &str, near: Option<&Path>, root: Option<&Path>| -> Option<Vec<(PathBuf, String)>> {
        let vmt_rel = format!("materials/{m}.vmt");
        let src = in_drop(&vmt_rel).or_else(|| root.map(|r| r.join(&vmt_rel)).filter(|p| p.is_file()));
        let Some(src) = src else { return vfs.exists(&vmt_rel).then(Vec::new) };
        let mut out = vec![(src.clone(), vmt_rel)];
        let text = std::fs::read_to_string(&src).unwrap_or_default();
        for t in vmt_refs(&text).0 {
            let rel = format!("materials/{t}.vtf");
            let stem = t.rsplit('/').next().unwrap_or(&t).to_string();
            let found = in_drop(&rel)
                .or_else(|| root.map(|r| r.join(&rel)).filter(|p| p.is_file()))
                .or_else(|| src.parent().map(|d| d.join(format!("{stem}.vtf"))).filter(|p| p.is_file()))
                .or_else(|| near.map(|d| d.join(format!("{stem}.vtf"))).filter(|p| p.is_file()));
            match found {
                Some(f) => out.push((f, rel)),
                None if vfs.exists(&rel) => {}
                None => return None,
            }
        }
        Some(out)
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
                    let got = cands.iter().find_map(|c| find_material(c, f.parent(), root.as_deref()));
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
                let (tex, _) = vmt_refs(&text);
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
                    let tstem = t.rsplit('/').next().unwrap_or(&t).to_string();
                    let found = in_drop(&trel).or_else(|| source_root(f).map(|r| r.join(&trel)).filter(|p| p.is_file())).or_else(|| f.parent().map(|d| d.join(format!("{tstem}.vtf"))).filter(|p| p.is_file()));
                    match found {
                        Some(s) => parts.push((s, trel)),
                        None if vfs.exists(&trel) => {}
                        None => missing.push(format!("{tstem}.vtf")),
                    }
                }
                if !missing.is_empty() {
                    plan.refused.push((name, format!("не хватает текстур: {}. Положите их рядом с материалом.", missing.join(", "))));
                    continue;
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
    let own_b = format!("{}_b", normalize(material));
    Look {
        usage,
        surface: get("$surfaceprop").unwrap_or_else(|| "rock".into()).to_ascii_lowercase(),
        clear,
        glow: on("$selfillum"),
        // the strength is not in the material: the middle of the slider
        relief: get("$bumpmap").map(|_| super::vtf::RELIEF_DEFAULT),
        shiny: get("$envmap").is_some(),
        grain: get("$detail").is_some(),
        motion: root.and_then(|r| r.children().iter().rev().find(|n| n.key.eq_ignore_ascii_case("proxies"))).and_then(crate::material::parse_motion).map(Motion::of).unwrap_or_default(),
        fps: root.and_then(|r| r.children().iter().rev().find(|n| n.key.eq_ignore_ascii_case("proxies"))).and_then(crate::material::parse_animation),
        more: None,
        second_texture: get("$basetexture2").map(|t| normalize(&t)).filter(|t| *t != own_b),
        copy_of: None,
        tone: None,
    }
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

/// [make_material] for a caller that holds the pack already.
pub fn make_held(root: &Path, job: &MaterialJob) -> Result<Vec<String>, String> {
    // the name was chosen before the lock: another editor on the same library may have taken it meanwhile
    let used = |m: &str| ["vmt", "vtf"].iter().any(|e| root.join(format!("materials/{m}.{e}")).exists());
    // both ways, as when the name was chosen: «kamen_normal» is where «kamen» puts its relief
    let taken = (job.usage == Use::Sky && SKY_SIDES.iter().any(|s| used(&format!("{}{s}", job.material))))
        || ["", "_normal", "_b"].iter().any(|p| used(&format!("{}{p}", job.material)))
        || ["_normal", "_b"].iter().any(|p| job.material.strip_suffix(p).is_some_and(|b| used(b)));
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
    let vmt = std::fs::read_to_string(stage.join(format!("materials/{}.vmt", job.material))).unwrap_or_default().to_ascii_lowercase();
    // parts of the old look the new one does not name, unless they are textures of their own
    let stale: Vec<String> = ["_normal", "_b"]
        .iter()
        .map(|p| format!("{}{p}", job.material))
        .filter(|n| !vmt.contains(&format!("\"{n}\"")) && owns(home, &job.material, n))
        .map(|n| format!("materials/{n}.vtf"))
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
    let _ = std::fs::remove_dir_all(&stage);
    let _ = std::fs::remove_dir(home.join(".remake"));
    r.map(|_| written)
}

/// The material as it is now names `part` (its relief map or second picture) and no texture of that name exists:
/// the file is this material's to replace or remove.
fn owns(home: &Path, material: &str, part: &str) -> bool {
    !home.join(format!("materials/{part}.vmt")).exists()
        && std::fs::read_to_string(home.join(format!("materials/{material}.vmt"))).is_ok_and(|t| t.to_ascii_lowercase().contains(&format!("\"{}\"", part.to_ascii_lowercase())))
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
    // the ground blends two pictures by painted alpha: it has no frames
    let frames = match job.anim.as_ref().filter(|_| job.usage != Use::Ground) {
        // a GIF of one frame, or «Одна анимация» with nothing after the picture, is a still picture
        Some(an) => Some(animation_frames(&job.image, &an.frames)?).filter(|f| f.len() > 1),
        None => None,
    };
    // the animation as it is written: its pace and the pictures kept after the first
    let anim = job.anim.as_ref().filter(|_| frames.is_some());
    let (img, a) = match frames {
        Some(frames) => {
            let a = super::vtf::encode_frames(&frames, job.glow);
            (frames.into_iter().next().unwrap(), a)
        }
        None => {
            let img = load_picture(&job.image)?;
            let a = super::vtf::encode_as(&img, job.glow && job.usage != Use::Ground);
            (img, a)
        }
    };
    let tex_a = job.material.clone();
    // a part file named like another texture of the pack, or a file this material did not make, is not overwritten
    let part_free = |t: &str| {
        if home.join(format!("materials/{t}.vmt")).exists() || (home.join(format!("materials/{t}.vtf")).exists() && !owns(home, &tex_a, t)) {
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
    // relief and shine are for walls and floors; grain suits the ground too
    let mut surface_extra = String::new();
    if job.usage == Use::Wall {
        if let Some(s) = job.relief {
            let n = super::vtf::encode_normal(&img, s);
            let t = format!("{tex_a}_normal");
            part_free(&t)?;
            write(&format!("materials/{t}.vtf"), &n.bytes)?;
            surface_extra += &format!("\t\"$bumpmap\" \"{t}\"\r\n");
        }
        if job.shiny {
            surface_extra += &format!("\t\"$envmap\" \"env_cubemap\"\r\n\t\"$envmaptint\" \"{SHINE_TINT}\"\r\n");
        }
    }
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
            let (vars, mut proxies) = job.motion.vmt(job.usage == Use::Wall && job.relief.is_some());
            extra += &vars;
            if let Some(an) = anim {
                extra += "\t\"$frame\" \"0\"\r\n";
                proxies += &format!("\t\t\"AnimatedTexture\"\r\n\t\t{{\r\n\t\t\t\"animatedtexturevar\" \"$basetexture\"\r\n\t\t\t\"animatedtextureframenumvar\" \"$frame\"\r\n\t\t\t\"animatedtextureframerate\" \"{:.2}\"\r\n\t\t}}\r\n", an.fps);
            }
            if !proxies.is_empty() {
                extra += &format!("\t\"Proxies\"\r\n\t{{\r\n{proxies}\t}}\r\n");
            }
            format!("\"LightmappedGeneric\"\r\n{{\r\n\t\"$basetexture\" \"{tex_a}\"\r\n\t\"$surfaceprop\" \"{}\"\r\n{extra}}}\r\n", job.surface)
        }
    };
    write(&format!("materials/{}.vmt", job.material), vmt.as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(dir: &Path, usage: Use) -> MaterialJob {
        let pic = dir.join("pic.png");
        image::RgbaImage::from_fn(96, 64, |x, y| image::Rgba([(x * 2) as u8, (y * 3) as u8, 60, 255])).save(&pic).unwrap();
        MaterialJob { image: pic.clone(), material: "mytex_t/stone".into(), usage, second: Some(Second::Image(pic)), surface: "rock".into(), clear: Clear::None, glow: false, relief: None, shiny: false, grain: false, motion: Motion::Still, sides: Vec::new(), anim: None, copy: None }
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
        assert_eq!(look_of_vmt(&plain, &j.material), Look { usage: Use::Wall, surface: "rock".into(), clear: Clear::None, glow: false, relief: None, shiny: false, grain: false, motion: Motion::Still, fps: None, more: None, second_texture: None, copy_of: None, tone: None });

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
}
