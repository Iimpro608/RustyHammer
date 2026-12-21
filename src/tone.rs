//! «Яркость и цвет» of block faces. The engine cannot tint a world texture per face, so a face with its own tone
//! names another material: `rh_tone/<settings>/<original>`. The name alone says what it is, so the editor can draw
//! it before its files exist (here, or at a teammate's who got the face first), and the files are made from the
//! original's: its material text with the colour pictures swapped for recoloured copies of the same size, every
//! other map (relief, shine, PBR maps) still the original's. They are written into the map's own resources folder,
//! which the build packs and «Онлайн» shares like any other own file.

use std::collections::{BTreeMap, BTreeSet, HashSet, VecDeque};
use std::ops::RangeInclusive;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bevy::prelude::*;
use serde::Deserialize;
use serde_json::json;

use crate::actions::ActionResult;
use crate::editor::Editor;
use crate::kv::Node;
use crate::vfs::{Vfs, normalize};

pub const ROOT: &str = "rh_tone";
pub const LIGHT: RangeInclusive<i32> = -50..=50;
pub const CONTRAST: RangeInclusive<i32> = -50..=50;
pub const SATURATION: RangeInclusive<i32> = -100..=100;
pub const TINT: RangeInclusive<i32> = 0..=100;
/// Coarse steps, so a few drags do not leave dozens of nearly equal copies.
pub const STEP: i32 = 5;
pub const HUE_STEP: i32 = 15;
/// Longest material name a variant may get: the BSP keeps texture names in 128 bytes.
const MAX_NAME: usize = 120;

/// Settings of a variant, in steps the sliders show: light, contrast and saturation in percent, the tint as a hue in
/// degrees with its strength in percent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct Tone {
    pub light: i32,
    pub contrast: i32,
    pub saturation: i32,
    pub hue: i32,
    pub tint: i32,
}

impl Tone {
    pub fn snapped(self) -> Tone {
        let s = |v: i32, r: RangeInclusive<i32>| (((v as f32) / STEP as f32).round() as i32 * STEP).clamp(*r.start(), *r.end());
        let tint = s(self.tint, TINT);
        let hue = if tint == 0 { 0 } else { (((self.hue as f32) / HUE_STEP as f32).round() as i32 * HUE_STEP).rem_euclid(360) };
        Tone { light: s(self.light, LIGHT), contrast: s(self.contrast, CONTRAST), saturation: s(self.saturation, SATURATION), hue, tint }
    }

    pub fn is_plain(&self) -> bool {
        self.snapped() == Tone::default()
    }

    /// `l-20c10s-30t30x25`: only the settings that are not zero, always in this order, so one look has one name.
    pub fn code(&self) -> String {
        let t = self.snapped();
        let mut c = String::new();
        for (k, v) in [('l', t.light), ('c', t.contrast), ('s', t.saturation)] {
            if v != 0 {
                c += &format!("{k}{v}");
            }
        }
        if t.tint != 0 {
            c += &format!("t{}x{}", t.hue, t.tint);
        }
        c
    }

    /// Back from [`Tone::code`]; anything not written exactly that way is not a variant's.
    pub fn parse(code: &str) -> Option<Tone> {
        let mut t = Tone::default();
        let mut rest = code;
        while !rest.is_empty() {
            let k = rest.chars().next()?;
            rest = &rest[k.len_utf8()..];
            let end = rest.find(|c: char| !(c.is_ascii_digit() || c == '-')).unwrap_or(rest.len());
            let n: i32 = rest[..end].parse().ok()?;
            rest = &rest[end..];
            match k {
                'l' => t.light = n,
                'c' => t.contrast = n,
                's' => t.saturation = n,
                't' => t.hue = n,
                'x' => t.tint = n,
                _ => return None,
            }
        }
        (!t.is_plain() && t.code() == code).then_some(t)
    }

    /// Recolours RGBA pixels in place, alpha kept. The steps work on the stored (sRGB) values, the way a picture
    /// editor does: tint, then saturation, then contrast about the middle grey, then light.
    pub fn apply(&self, px: &mut [u8]) {
        let t = self.snapped();
        if t == Tone::default() {
            return;
        }
        let luma = |c: [f32; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        // a tint is coloured light: the colour at half saturation, scaled to keep the brightness
        let tint = if t.tint > 0 {
            let c = hsv(t.hue as f32, 0.5, 1.0);
            let l = luma(c);
            let k = t.tint as f32 / 100.0;
            [1.0 + (c[0] / l - 1.0) * k, 1.0 + (c[1] / l - 1.0) * k, 1.0 + (c[2] / l - 1.0) * k]
        } else {
            [1.0; 3]
        };
        let sat = 1.0 + t.saturation as f32 / 100.0;
        let contrast = 2f32.powf(t.contrast as f32 / 50.0);
        let light = 2f32.powf(t.light as f32 / 50.0);
        for p in px.chunks_exact_mut(4) {
            let mut c = [p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0];
            for i in 0..3 {
                c[i] = (c[i] * tint[i]).min(1.0);
            }
            let l = luma(c);
            for v in c.iter_mut() {
                *v = l + (*v - l) * sat;
                *v = (0.5 + (*v - 0.5) * contrast) * light;
            }
            for i in 0..3 {
                p[i] = (c[i].clamp(0.0, 1.0) * 255.0).round() as u8;
            }
        }
    }
}

/// Colour of a hue in degrees at saturation `s` and value `v`.
pub fn hsv(h: f32, s: f32, v: f32) -> [f32; 3] {
    let h = h.rem_euclid(360.0) / 60.0;
    let c = v * s;
    let x = c * (1.0 - (h.rem_euclid(2.0) - 1.0).abs());
    let (r, g, b) = match h as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    [r + m, g + m, b + m]
}

/// The material a face gets for `src` (or a variant of it) with tone `t`: the original itself when `t` is plain.
pub fn variant(src: &str, t: Tone) -> String {
    let src = source(src);
    if t.is_plain() { src } else { format!("{ROOT}/{}/{src}", t.code()) }
}

/// The original and the tone of a variant's name; None for any other material.
pub fn split(name: &str) -> Option<(String, Tone)> {
    let n = normalize(name);
    let n = n.trim_start_matches("materials/");
    let (code, src) = n.strip_prefix(ROOT)?.strip_prefix('/')?.split_once('/')?;
    if src.is_empty() || is_variant(src) {
        return None;
    }
    Some((src.to_string(), Tone::parse(code)?))
}

/// The original of a variant, or the material itself.
pub fn source(name: &str) -> String {
    split(name).map(|s| s.0).unwrap_or_else(|| normalize(name).trim_start_matches("materials/").to_string())
}

pub fn tone_of(name: &str) -> Tone {
    split(name).map(|s| s.1).unwrap_or_default()
}

/// The name is under the variants' folder (cheap enough for every tile of the material browser).
pub fn is_variant(name: &str) -> bool {
    let n = name.trim_start_matches(['/', '\\']);
    let n = n.get(..10).filter(|p| p.eq_ignore_ascii_case("materials/")).map_or(n, |_| &n[10..]);
    let b = n.as_bytes();
    b.len() > ROOT.len() && b[..ROOT.len()].eq_ignore_ascii_case(ROOT.as_bytes()) && matches!(b[ROOT.len()], b'/' | b'\\')
}

/// Keys whose value is a colour picture the tone goes into. A blend's second picture is colour too.
const TEX_KEYS: [&str; 2] = ["$basetexture", "$basetexture2"];
/// A material named for a newer DirectX: the PBR companion of an own texture. Its variant takes the same tone.
const MAT_KEYS: [&str; 1] = ["$fallbackmaterial"];

fn toned_ref(v: &str, t: Tone) -> Option<String> {
    let r = normalize(v.trim());
    let r = r.trim_start_matches("materials/");
    let r = r.strip_suffix(".vtf").or_else(|| r.strip_suffix(".vmt")).unwrap_or(r);
    (!r.is_empty() && !is_variant(r)).then(|| variant(r, t))
}

/// The variant's material text: the original as written (patches applied, blocks for other DirectX levels kept),
/// its colour pictures and its DX12 companion swapped for their variants.
pub fn vmt_text(shader: &str, params: &[Node], t: Tone) -> String {
    let mut out = format!("\"{shader}\"\r\n{{\r\n");
    for n in params {
        write_node(&mut out, n, 1, t);
    }
    out + "}\r\n"
}

fn write_node(out: &mut String, n: &Node, depth: usize, t: Tone) {
    let tabs = "\t".repeat(depth);
    let q = |s: &str| s.replace('"', "'");
    match &n.value {
        crate::kv::Value::Str(s) => {
            let k = n.key.to_ascii_lowercase();
            let swapped = if TEX_KEYS.contains(&k.as_str()) || MAT_KEYS.contains(&k.as_str()) { toned_ref(s, t) } else { None };
            *out += &format!("{tabs}\"{}\" \"{}\"\r\n", q(&n.key), q(swapped.as_deref().unwrap_or(s)));
        }
        crate::kv::Value::Block(c) => {
            *out += &format!("{tabs}\"{}\"\r\n{tabs}{{\r\n", q(&n.key));
            for k in c {
                write_node(out, k, depth + 1, t);
            }
            *out += &format!("{tabs}}}\r\n");
        }
    }
}

/// The original's picture recoloured, at its own size, every frame of an animated one. None for what is not a
/// plain picture (a cubemap) or does not decode.
pub fn toned_vtf(bytes: &[u8], t: Tone) -> Option<Vec<u8>> {
    let v = source_vtf::Vtf::from_bytes(bytes).ok()?;
    let flags = v.header.flags.bits();
    // a cubemap or a volume is not a face's picture
    if flags & 0x4000 != 0 || v.header.depth > 1 {
        return None;
    }
    let frames = v.header.frame_count.clamp(1, crate::content::vtf::MAX_FRAMES as u16);
    let mut alpha = flags & 0x3000 != 0;
    let mut imgs = Vec::with_capacity(frames as usize);
    for k in 0..frames {
        let (w, h, mut px) = crate::texture::frame_rgba(bytes, k)?;
        alpha |= px.chunks_exact(4).any(|p| p[3] < 250);
        t.apply(&mut px);
        imgs.push(image::RgbaImage::from_raw(w, h, px)?);
    }
    Some(crate::content::vtf::encode_same(&imgs, alpha, flags))
}

/// A variant's file asked for by its game path: the original, its tone and the kind of file.
fn virtual_key(key: &str) -> Option<(String, Tone, &'static str)> {
    let rest = key.strip_prefix("materials/")?;
    if !is_variant(rest) {
        return None;
    }
    let (name, ext) = if let Some(n) = rest.strip_suffix(".vmt") {
        (n, "vmt")
    } else if let Some(n) = rest.strip_suffix(".vtf") {
        (n, "vtf")
    } else {
        return None;
    };
    let (src, t) = split(name)?;
    Some((src, t, ext))
}

/// A variant's file that is nowhere on disk yet can still be made from its original.
pub fn virtual_exists(vfs: &Vfs, key: &str) -> bool {
    virtual_key(key).is_some_and(|(src, _, ext)| vfs.exists(&format!("materials/{src}.{ext}")))
}

static CACHE: Mutex<(VecDeque<(String, Arc<Vec<u8>>)>, usize)> = Mutex::new((VecDeque::new(), 0));
const CACHE_BYTES: usize = 96 << 20;

/// A variant's file made from its original when no folder has it: what the view draws before the files are written,
/// or at a teammate's before they arrive.
pub fn virtual_read(vfs: &Vfs, key: &str) -> Option<Vec<u8>> {
    let (src, t, ext) = virtual_key(key)?;
    if ext == "vmt" {
        let (shader, params) = crate::material::as_written(vfs, &src)?;
        return Some(vmt_text(&shader, &params, t).into_bytes());
    }
    if let Some(b) = CACHE.lock().unwrap().0.iter().find(|(k, _)| k == key).map(|(_, b)| b.clone()) {
        return Some((*b).clone());
    }
    let bytes = vfs.read(&format!("materials/{src}.vtf"))?;
    let out = toned_vtf(&bytes, t)?;
    let mut c = CACHE.lock().unwrap();
    c.1 += out.len();
    c.0.push_back((key.to_string(), Arc::new(out.clone())));
    while c.1 > CACHE_BYTES && c.0.len() > 1 {
        if let Some((_, b)) = c.0.pop_front() {
            c.1 -= b.len();
        }
    }
    Some(out)
}

/// Game paths of the files a variant material is made of: its text, the copies of its pictures, and its companion's.
pub fn files_of(vfs: &Vfs, material: &str) -> Vec<String> {
    fn walk(n: &Node, tex: &mut Vec<String>, mats: &mut Vec<String>) {
        match &n.value {
            crate::kv::Value::Str(s) => {
                let k = n.key.to_ascii_lowercase();
                let v = normalize(s.trim());
                if is_variant(&v) {
                    if TEX_KEYS.contains(&k.as_str()) {
                        tex.push(crate::material::vtf_path(&v));
                    } else if MAT_KEYS.contains(&k.as_str()) {
                        mats.push(v);
                    }
                }
            }
            crate::kv::Value::Block(c) => c.iter().for_each(|k| walk(k, tex, mats)),
        }
    }
    let mut out = Vec::new();
    let mut todo = vec![source_name(material)];
    let mut seen = HashSet::new();
    while let Some(m) = todo.pop() {
        if !is_variant(&m) || !seen.insert(m.clone()) || seen.len() > 8 {
            continue;
        }
        let rel = crate::material::vmt_path(&m);
        let Some(text) = vfs.read(&rel) else { continue };
        out.push(rel);
        let mut mats = Vec::new();
        for n in crate::kv::parse(&String::from_utf8_lossy(&text)) {
            walk(&n, &mut out, &mut mats);
        }
        todo.extend(mats);
    }
    out.sort();
    out.dedup();
    out
}

fn source_name(material: &str) -> String {
    normalize(material).trim_start_matches("materials/").trim_end_matches(".vmt").to_string()
}

/// Writes one file of a variant into the resources folder `root` unless it is there; its size.
fn bake_file(vfs: &Vfs, root: &Path, rel: &str) -> Result<u64, String> {
    let path = root.join(rel);
    if let Ok(m) = std::fs::metadata(&path) {
        if m.is_file() {
            return Ok(m.len());
        }
    }
    let data = vfs.read(rel).ok_or_else(|| format!("{rel}: исходный материал не читается"))?;
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, &data).map_err(|e| format!("{}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, &path).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(data.len() as u64)
}

/// Variant materials the map's faces name.
pub fn used(doc: &crate::doc::Doc) -> Vec<String> {
    crate::content::refs(doc).materials.into_keys().filter(|m| split(m).is_some()).collect()
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Outcome {
    /// Variant materials on the map.
    pub count: usize,
    /// Bytes their files take (or would take, with no resources folder to write them to).
    pub bytes: u64,
    /// Files written now.
    pub wrote: usize,
}

/// Makes the files of `used` that `root` lacks. With `tidy`, files of variants nothing names any more go.
pub fn bake_all(vfs: &Vfs, root: Option<&Path>, used: &[String], tidy: bool) -> (Outcome, Vec<String>) {
    let mut files: BTreeSet<String> = BTreeSet::new();
    for m in used {
        files.extend(files_of(vfs, m));
    }
    let mut o = Outcome { count: used.len(), ..Default::default() };
    let mut errors = Vec::new();
    for rel in &files {
        match root {
            Some(r) => {
                let had = r.join(rel).is_file();
                match bake_file(vfs, r, rel) {
                    Ok(n) => {
                        o.bytes += n;
                        o.wrote += usize::from(!had);
                    }
                    Err(e) => errors.push(e),
                }
            }
            None => o.bytes += vfs.read(rel).map_or(0, |b| b.len() as u64),
        }
    }
    if let (true, Some(r)) = (tidy, root) {
        let dir = r.join("materials").join(ROOT);
        let keep: HashSet<PathBuf> = files.iter().map(|f| r.join(f)).collect();
        remove_unused(&dir, &keep);
    }
    (o, errors)
}

fn remove_unused(dir: &Path, keep: &HashSet<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            remove_unused(&p, keep);
            let _ = std::fs::remove_dir(&p);
        } else if !keep.contains(&p) {
            let _ = std::fs::remove_file(&p);
        }
    }
}

/// Before a build: every variant the map names has its files in the resources folder, and the files of variants
/// it does not name any more are gone.
pub fn bake_map(world: &mut World) -> Result<Outcome, String> {
    let Some(vfs) = world.get_resource::<crate::assets::Lib>().map(|l| l.vfs.clone()) else { return Ok(Outcome::default()) };
    let used = world.get_resource::<Editor>().map(|e| used(&e.doc)).unwrap_or_default();
    let root = vfs.project_root();
    if used.is_empty() && root.as_ref().is_none_or(|r| !r.join("materials").join(ROOT).is_dir()) {
        return Ok(Outcome::default());
    }
    let (o, errors) = bake_all(&vfs, root.as_deref(), &used, true);
    vfs.rescan_project();
    *STATS.lock().unwrap() = (o.count, o.bytes);
    if root.is_none() && !used.is_empty() {
        return Err("У карты нет папки своих ресурсов: сохраните карту в файл, тогда перекрашенные материалы попадут в сборку".into());
    }
    match errors.first() {
        Some(e) => Err(format!("Не все перекрашенные материалы сделаны: {e}")),
        None => Ok(o),
    }
}

/// What the «Яркость и цвет» section shows of the whole map: variants and their bytes.
pub static STATS: Mutex<(usize, u64)> = Mutex::new((0, 0));
static DONE: Mutex<Option<Outcome>> = Mutex::new(None);
/// Whether a material can take a tone, by original.
static TONABLE: Mutex<BTreeMap<String, bool>> = Mutex::new(BTreeMap::new());

#[derive(Resource, Default)]
struct Watch {
    key: Option<(u64, u64)>,
    changed: Option<Instant>,
    running: bool,
    /// The map had variants when last looked at, or a tone was put on since: a big map without any is not read
    /// through after every edit.
    any: bool,
}

/// A tone was put on faces since the map was last looked at.
static TOUCHED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Quiet after a change before the variants on the map are looked at and their files made.
const SETTLE: Duration = Duration::from_millis(500);

pub fn add(app: &mut App) {
    app.init_resource::<Watch>().add_systems(Update, drive);
}

/// Keeps the files of the map's variants made in the background while the map is worked on, so «Онлайн» has them
/// to share and the build finds them ready.
fn drive(world: &mut World) {
    let Some(key) = world.get_resource::<Editor>().map(|e| (e.doc.epoch, e.revision)) else { return };
    let done = DONE.lock().unwrap().take();
    if let Some(o) = done {
        world.resource_mut::<Watch>().running = false;
        *STATS.lock().unwrap() = (o.count, o.bytes);
        if o.wrote > 0 {
            if let Some(l) = world.get_resource::<crate::assets::Lib>() {
                l.vfs.rescan_project();
            }
            crate::collab::content::look_again(world);
        }
    }
    let mut w = world.resource_mut::<Watch>();
    if w.key != Some(key) {
        // another map: looked through once
        w.any |= w.key.is_none_or(|k| k.0 != key.0);
        w.key = Some(key);
        w.changed = Some(Instant::now());
    }
    w.any |= TOUCHED.swap(false, std::sync::atomic::Ordering::Relaxed);
    if w.running || w.changed.is_none_or(|t| t.elapsed() < SETTLE) {
        return;
    }
    w.changed = None;
    if !w.any {
        return;
    }
    let Some(vfs) = world.get_resource::<crate::assets::Lib>().map(|l| l.vfs.clone()) else { return };
    let used = used(&world.resource::<Editor>().doc);
    world.resource_mut::<Watch>().any = !used.is_empty();
    if used.is_empty() {
        *STATS.lock().unwrap() = (0, 0);
        return;
    }
    world.resource_mut::<Watch>().running = true;
    let root = vfs.project_root();
    crate::bg::spawn(move || {
        let (o, errors) = bake_all(&vfs, root.as_deref(), &used, false);
        for e in errors {
            crate::wlog!("яркость и цвет: {e}");
        }
        *DONE.lock().unwrap() = Some(o);
    });
}

/// The original has a picture a tone can go into.
pub fn tonable(vfs: &Vfs, material: &str) -> bool {
    let src = source(material);
    if let Some(b) = TONABLE.lock().unwrap().get(&src) {
        return *b;
    }
    let d = crate::material::resolve(vfs, &src);
    let ok = !src.starts_with("tools/") && d.found && d.base.is_some() && d.shader != "water" && vfs.read(d.base.as_deref().unwrap_or("")).is_some_and(|b| {
        source_vtf::Vtf::from_bytes(&b).is_ok_and(|v| v.header.flags.bits() & 0x4000 == 0 && v.header.depth <= 1)
    });
    TONABLE.lock().unwrap().insert(src, ok);
    ok
}

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct ToneReq {
    /// set, reset, everywhere, info, bake.
    pub op: String,
    /// Settings that change; the others stay as each face has them.
    #[serde(default)]
    pub light: Option<i32>,
    #[serde(default)]
    pub contrast: Option<i32>,
    #[serde(default)]
    pub saturation: Option<i32>,
    #[serde(default)]
    pub hue: Option<i32>,
    #[serde(default)]
    pub tint: Option<i32>,
    /// Changes with the same stroke are one undo step (a dragged slider).
    #[serde(default)]
    pub stroke: Option<u64>,
    /// everywhere: the material whose original is replaced on the whole map (default: the selected faces' one).
    #[serde(default)]
    pub material: Option<String>,
}

impl ToneReq {
    fn over(&self, cur: Tone) -> Tone {
        Tone {
            light: self.light.unwrap_or(cur.light),
            contrast: self.contrast.unwrap_or(cur.contrast),
            saturation: self.saturation.unwrap_or(cur.saturation),
            hue: self.hue.unwrap_or(cur.hue),
            tint: self.tint.unwrap_or(cur.tint),
        }
        .snapped()
    }
}

fn side_material(kv: &[(String, String)]) -> String {
    normalize(kv.iter().find(|(k, _)| k.eq_ignore_ascii_case("material")).map(|(_, v)| v.as_str()).unwrap_or(""))
}

/// The selected faces, or every side of the selected blocks but their tool sides when no face is selected.
fn picked(world: &World) -> Vec<(u64, usize)> {
    let faces = &world.resource::<crate::faces::FaceSel>().faces;
    if !faces.is_empty() {
        return faces.iter().copied().collect();
    }
    let ed = world.resource::<Editor>();
    let ids: Vec<u64> = world.get_resource::<crate::brushes::BrushSel>().map(|b| b.ids.iter().copied().collect()).unwrap_or_default();
    let mut out = Vec::new();
    for id in ids {
        let Some(text) = ed.doc.solid(id) else { continue };
        for (s, kv) in crate::brushedit::side_kvs(text).iter().enumerate() {
            if !side_material(kv).starts_with("tools/") {
                out.push((id, s));
            }
        }
    }
    out
}

/// Every face of the given blocks whose material is `src` or a variant of it; ground is left alone.
fn faces_of(texts: &[(u64, String)], src: &str) -> Vec<(u64, usize)> {
    let mut out = Vec::new();
    for (id, text) in texts {
        if crate::brushedit::has_disp(text) || !text.to_ascii_lowercase().contains(src) {
            continue;
        }
        for (s, kv) in crate::brushedit::side_kvs(text).iter().enumerate() {
            if source(&side_material(kv)) == src {
                out.push((*id, s));
            }
        }
    }
    out
}

/// What a change of tone does to the blocks: their new texts and the materials they name.
#[derive(Default)]
struct Plan {
    solids: Vec<(u64, String)>,
    names: BTreeSet<String>,
    faces: usize,
    skipped: usize,
    long: bool,
}

/// Puts on each of `faces` the material `to` gives for the one it has. Faces of ground and faces whose material
/// cannot take a tone are left as they are.
fn plan(texts: &[(u64, String)], faces: &[(u64, usize)], tonable: &dyn Fn(&str) -> bool, to: &dyn Fn(&str) -> Tone) -> Plan {
    let mut by: BTreeMap<u64, Vec<usize>> = BTreeMap::new();
    for (id, s) in faces {
        by.entry(*id).or_default().push(*s);
    }
    let mut p = Plan::default();
    for (id, text) in texts {
        let Some(sides) = by.get(id) else { continue };
        if crate::brushedit::has_disp(text) {
            p.skipped += sides.len();
            continue;
        }
        let kvs = crate::brushedit::side_kvs(text);
        let mut t = text.clone();
        for s in sides {
            let Some(kv) = kvs.get(*s) else { continue };
            let now = side_material(kv);
            if now.is_empty() || !tonable(&now) {
                p.skipped += 1;
                continue;
            }
            let next = variant(&now, to(&now));
            if next.len() > MAX_NAME {
                p.long = true;
                continue;
            }
            if next != now {
                t = crate::brushedit::set_side(&t, *s, &[("material", next.to_ascii_uppercase())]);
                p.names.insert(next);
                p.faces += 1;
            }
        }
        if t != *text {
            p.solids.push((*id, t));
        }
    }
    p
}

/// [`plan`] on the map as one undo step, joined to the last one of the same stroke.
fn retone(world: &mut World, label: &str, faces: Vec<(u64, usize)>, stroke: Option<u64>, to: &dyn Fn(&str) -> Tone) -> ActionResult {
    if faces.is_empty() {
        return Err("Выберите грани или блоки".into());
    }
    let vfs = world.get_resource::<crate::assets::Lib>().map(|l| l.vfs.clone()).ok_or("Содержимое игры ещё не прочитано")?;
    let texts: Vec<(u64, String)> = {
        let ed = world.resource::<Editor>();
        let ids: BTreeSet<u64> = faces.iter().map(|f| f.0).collect();
        ids.into_iter().filter_map(|id| ed.doc.solid(id).map(|t| (id, t.to_string()))).collect()
    };
    let p = plan(&texts, &faces, &|m: &str| tonable(&vfs, m), to);
    if p.solids.is_empty() {
        return if p.long {
            Err("У этого материала слишком длинное имя для перекрашенной копии".into())
        } else if p.faces == 0 && p.skipped > 0 {
            Err("У этих граней нет картинки, которую можно перекрасить (служебные, вода, земля)".into())
        } else {
            Ok(json!({"faces": 0}))
        };
    }
    for n in &p.names {
        if !crate::brushes::ensure_material(world, n) {
            return Err(format!("Не получилось сделать материал {n}"));
        }
    }
    let solids: Vec<_> = {
        let ed = world.resource::<Editor>();
        p.solids.into_iter().filter_map(|(id, t)| ed.doc.solid_owner(id).map(|o| (id, Some(t), o.clone()))).collect()
    };
    crate::editor::apply_mixed_stroke(world, label, vec![], solids, stroke)?;
    TOUCHED.store(true, std::sync::atomic::Ordering::Relaxed);
    Ok(json!({"faces": p.faces, "skipped": p.skipped, "materials": p.names.into_iter().collect::<Vec<_>>()}))
}

pub fn op(world: &mut World, r: ToneReq) -> ActionResult {
    if !world.contains_resource::<crate::brushes::Brushes>() {
        return Err("Карта ещё не открыта".into());
    }
    match r.op.as_str() {
        "set" | "reset" => {
            let r = if r.op == "reset" { ToneReq { light: Some(0), contrast: Some(0), saturation: Some(0), hue: Some(0), tint: Some(0), ..r } } else { r };
            let faces = picked(world);
            let label = if r.op == "reset" { "Цвет как было" } else { "Яркость и цвет" };
            retone(world, label, faces, r.stroke, &|m: &str| r.over(tone_of(m)))
        }
        "everywhere" => {
            let m = r.material.clone().map(|m| source_name(&m)).or_else(|| world.get_resource::<crate::faces::FaceView>().and_then(|v| v.material.clone())).ok_or("Выберите грани с одним материалом")?;
            let t = r.over(tone_of(&m));
            let src = source(&m);
            let texts: Vec<(u64, String)> = {
                let ed = world.resource::<Editor>();
                ed.doc.solids().map(|(id, _)| id).collect::<Vec<_>>().into_iter().filter_map(|id| ed.doc.solid(id).map(|t| (id, t.to_string()))).collect()
            };
            let faces = faces_of(&texts, &src);
            retone(world, "Яркость и цвет везде", faces, None, &|_: &str| t)
        }
        "info" => {
            let v = world.get_resource::<crate::faces::FaceView>().cloned().unwrap_or_default();
            let m = v.material.clone();
            let (count, bytes) = *STATS.lock().unwrap();
            Ok(json!({
                "material": m,
                "source": m.as_deref().map(source),
                "tone": m.as_deref().map(|m| { let t = tone_of(m); json!({"light": t.light, "contrast": t.contrast, "saturation": t.saturation, "hue": t.hue, "tint": t.tint}) }),
                "variants": count,
                "bytes": bytes,
            }))
        }
        "bake" => {
            let o = bake_map(world)?;
            Ok(json!({"variants": o.count, "bytes": o.bytes, "wrote": o.wrote, "root": world.get_resource::<crate::assets::Lib>().and_then(|l| l.vfs.project_root())}))
        }
        other => Err(format!("tone: set, reset, everywhere, info, bake (not {other})")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_and_its_settings_go_both_ways() {
        let t = Tone { light: -20, contrast: 10, saturation: -30, hue: 30, tint: 25 };
        let n = variant("Brick/BrickWall001a", t);
        assert_eq!(n, "rh_tone/l-20c10s-30t30x25/brick/brickwall001a");
        assert_eq!(split(&n), Some(("brick/brickwall001a".to_string(), t)));
        assert_eq!(split(&format!("materials/{}.vmt", n).trim_end_matches(".vmt")), Some(("brick/brickwall001a".to_string(), t)));
        assert!(is_variant(&n) && is_variant("RH_TONE\\x/y") && !is_variant("rh_tones/a") && !is_variant("brick/x"));
        // only the tint: the hue goes with it
        let t = Tone { hue: 210, tint: 40, ..Default::default() };
        assert_eq!(split(&variant("a/b", t)).unwrap().1, t);
        // not written the one way a variant is: not a variant
        for bad in ["rh_tone/l0/a/b", "rh_tone/c10l-20/a/b", "rh_tone/l-21/a/b", "rh_tone/l-20/", "rh_tone/l-20/rh_tone/l5/a", "rh_tone/q5/a", "rh_tone//a"] {
            assert_eq!(split(bad), None, "{bad}");
        }
    }

    #[test]
    fn the_same_look_has_one_name_and_none_is_the_original() {
        let a = Tone { light: 21, saturation: -9, ..Default::default() };
        let b = Tone { light: 19, saturation: -11, hue: 100, ..Default::default() };
        assert_eq!(variant("a/b", a), variant("a/b", b));
        assert_eq!(variant("a/b", Tone::default()), "a/b");
        assert_eq!(variant("a/b", Tone { light: 2, hue: 90, ..Default::default() }), "a/b");
        // a variant's look is counted from the original, never stacked on the variant
        let v = variant("a/b", Tone { light: -20, ..Default::default() });
        assert_eq!(variant(&v, Tone { light: 10, ..Default::default() }), "rh_tone/l10/a/b");
        assert_eq!(variant(&v, Tone::default()), "a/b");
        let r = ToneReq { contrast: Some(15), ..Default::default() };
        assert_eq!(r.over(tone_of(&v)), Tone { light: -20, contrast: 15, ..Default::default() });
        assert_eq!(Tone { light: 400, saturation: -400, hue: 370, tint: 7, contrast: 0 }.snapped(), Tone { light: 50, saturation: -100, hue: 15, tint: 5, contrast: 0 });
    }

    #[test]
    fn pixels_take_the_tone() {
        let px0 = vec![200u8, 100, 50, 255, 128, 128, 128, 77, 0, 0, 0, 255, 255, 255, 255, 10];
        let run = |t: Tone| {
            let mut p = px0.clone();
            t.apply(&mut p);
            p
        };
        assert_eq!(run(Tone::default()), px0);
        // a full step darker is half the value; alpha never changes
        let p = run(Tone { light: -50, ..Default::default() });
        assert_eq!(&p[..8], &[100, 50, 25, 255, 64, 64, 64, 77]);
        assert_eq!(p[15], 10);
        let p = run(Tone { light: 50, ..Default::default() });
        assert_eq!(&p[..7], &[255, 200, 100, 255, 255, 255, 255]);
        // no saturation leaves grey of the same luma
        let p = run(Tone { saturation: -100, ..Default::default() });
        assert!(p[0] == p[1] && p[1] == p[2] && (p[0] as i32 - 118).abs() <= 1, "{:?}", &p[..4]);
        // more contrast pushes away from the middle grey, black and white stay
        let p = run(Tone { contrast: 50, ..Default::default() });
        assert!(p[0] == 255 && (72..=73).contains(&p[1]) && p[2] == 0, "{:?}", &p[..4]);
        assert!(p[4..7].iter().all(|v| (128..=129).contains(v)), "{:?}", &p[4..8]);
        assert_eq!(&p[8..11], &[0, 0, 0]);
        // a cold tint makes grey bluish and keeps it about as bright
        let p = run(Tone { hue: 210, tint: 50, ..Default::default() });
        assert!(p[6] > p[4] && p[5] > p[4], "{:?}", &p[4..8]);
        let l = |q: &[u8]| 0.2126 * q[0] as f32 + 0.7152 * q[1] as f32 + 0.0722 * q[2] as f32;
        assert!((l(&p[4..7]) - 128.0).abs() < 4.0, "{:?}", &p[4..8]);
    }

    #[test]
    fn the_variant_material_keeps_everything_but_its_colour() {
        let t = Tone { light: -20, ..Default::default() };
        let plain = crate::kv::parse("\"LightmappedGeneric\"\n{\n\"$basetexture\" \"Brick/BrickWall001a\"\n\"$bumpmap\" \"brick/brickwall001a_normal\"\n\"$surfaceprop\" \"brick\"\n\"<dx90\" { \"$basetexture\" \"brick/b_dx8\" }\n}\n");
        let text = vmt_text("LightmappedGeneric", plain[0].children(), t);
        let back = crate::kv::parse(&text);
        assert_eq!(back[0].key, "LightmappedGeneric");
        assert_eq!(back[0].get("$basetexture"), Some("rh_tone/l-20/brick/brickwall001a"));
        assert_eq!(back[0].get("$bumpmap"), Some("brick/brickwall001a_normal"));
        assert_eq!(back[0].get("$surfaceprop"), Some("brick"));
        assert_eq!(back[0].block("<dx90").and_then(|b| b.get("$basetexture")), Some("rh_tone/l-20/brick/b_dx8"));
        // an own texture with its PBR companion for DX12: the companion becomes its variant too
        let own = crate::kv::parse("\"LightmappedGeneric\"\n{\n\"$basetexture\" \"mytex_1/boat\"\n\"$bumpmap\" \"mytex_1/boat_normal\"\n\">=DX120\"\n{\n\"$fallbackmaterial\" \"mytex_1/boat_pbr\"\n}\n}\n");
        let back = crate::kv::parse(&vmt_text("LightmappedGeneric", own[0].children(), t));
        assert_eq!(back[0].block(">=dx120").and_then(|b| b.get("$fallbackmaterial")), Some("rh_tone/l-20/mytex_1/boat_pbr"));
        let pbr = crate::kv::parse("\"PBR_Brush\"\n{\n\"$basetexture\" \"mytex_1/boat\"\n\"$bumpmap\" \"mytex_1/boat_normalh\"\n\"$mraotexture\" \"mytex_1/boat_mrao\"\n\"$parallax\" \"1\"\n}\n");
        let back = crate::kv::parse(&vmt_text("PBR_Brush", pbr[0].children(), t));
        assert_eq!(back[0].get("$basetexture"), Some("rh_tone/l-20/mytex_1/boat"));
        assert_eq!(back[0].get("$mraotexture"), Some("mytex_1/boat_mrao"));
        assert_eq!(back[0].get("$bumpmap"), Some("mytex_1/boat_normalh"));
        // a blend: both pictures are colour
        let wvt = crate::kv::parse("\"WorldVertexTransition\"\n{\n\"$basetexture\" \"nature/dirt\"\n\"$basetexture2\" \"nature/grass\"\n\"$blendmodulatetexture\" \"nature/mask\"\n}\n");
        let back = crate::kv::parse(&vmt_text("WorldVertexTransition", wvt[0].children(), t));
        assert_eq!(back[0].get("$basetexture"), Some("rh_tone/l-20/nature/dirt"));
        assert_eq!(back[0].get("$basetexture2"), Some("rh_tone/l-20/nature/grass"));
        assert_eq!(back[0].get("$blendmodulatetexture"), Some("nature/mask"));
    }

    /// A block whose six sides carry the given materials.
    fn block(id: u64, mats: [&str; 6]) -> (u64, String) {
        let mut t = format!("\tsolid\n\t{{\n\t\t\"id\" \"{id}\"\n");
        for (k, m) in mats.iter().enumerate() {
            t += &format!(
                "\t\tside\n\t\t{{\n\t\t\t\"id\" \"{}\"\n\t\t\t\"plane\" \"(0 0 {k}) (1 0 {k}) (1 1 {k})\"\n\t\t\t\"material\" \"{}\"\n\t\t\t\"uaxis\" \"[1 0 0 0] 0.25\"\n\t\t\t\"vaxis\" \"[0 -1 0 0] 0.25\"\n\t\t}}\n",
                id * 10 + k as u64,
                m.to_ascii_uppercase()
            );
        }
        (id, t + "\t}\n")
    }

    fn mats(text: &str) -> Vec<String> {
        crate::brushedit::side_kvs(text).iter().map(|kv| side_material(kv)).collect()
    }

    #[test]
    fn a_change_counts_from_the_original_and_keeps_the_rest() {
        let dark = variant("brick/a", Tone { light: -20, ..Default::default() });
        let texts = vec![block(1, ["brick/a", &dark, "tools/toolsnodraw", "brick/a", "brick/b", "brick/a"])];
        let tonable = |m: &str| !m.starts_with("tools/");
        // more contrast on three picked faces: the dark one stays dark, the plain ones get contrast only
        let r = ToneReq { contrast: Some(20), ..Default::default() };
        let p = plan(&texts, &[(1, 0), (1, 1), (1, 2)], &tonable, &|m: &str| r.over(tone_of(m)));
        assert_eq!((p.faces, p.skipped), (2, 1));
        let m = mats(&p.solids[0].1);
        assert_eq!(m[0], "rh_tone/c20/brick/a");
        assert_eq!(m[1], "rh_tone/l-20c20/brick/a");
        assert_eq!(&m[2..], &["tools/toolsnodraw", "brick/a", "brick/b", "brick/a"]);
        // «Как было» goes back to the original, and only the material key changes
        let back = plan(&[(1, p.solids[0].1.clone())], &[(1, 0), (1, 1)], &tonable, &|_: &str| Tone::default());
        let m = mats(&back.solids[0].1);
        assert_eq!(&m[..2], &["brick/a", "brick/a"]);
        assert_eq!(back.solids[0].1, block(1, ["brick/a", "brick/a", "tools/toolsnodraw", "brick/a", "brick/b", "brick/a"]).1);
    }

    #[test]
    fn everywhere_is_one_step_over_every_block_with_that_original() {
        let warm = variant("brick/a", Tone { hue: 30, tint: 20, ..Default::default() });
        let texts = vec![
            block(1, ["brick/a", "brick/b", "brick/a", "brick/a", "brick/a", "brick/a"]),
            block(2, [&warm, &warm, "brick/b", "brick/b", "brick/b", "brick/b"]),
            block(3, ["brick/b"; 6]),
        ];
        let faces = faces_of(&texts, "brick/a");
        assert_eq!(faces.len(), 7);
        let t = Tone { light: 10, ..Default::default() };
        let p = plan(&texts, &faces, &|_: &str| true, &|_: &str| t);
        // both blocks in one plan: one call to apply, one undo step
        assert_eq!(p.solids.iter().map(|s| s.0).collect::<Vec<_>>(), vec![1, 2]);
        assert_eq!(p.faces, 7);
        assert_eq!(p.names.iter().cloned().collect::<Vec<_>>(), vec!["rh_tone/l10/brick/a".to_string()]);
        assert_eq!(mats(&p.solids[1].1)[2], "brick/b");
        assert!(mats(&p.solids[0].1).iter().filter(|m| *m != "brick/b").all(|m| m == "rh_tone/l10/brick/a"));
    }

    fn sandbox(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rh_tone_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn files_are_made_from_the_original_and_match_what_is_drawn() {
        let game = sandbox("game");
        let own = sandbox("own");
        std::fs::create_dir_all(game.join("materials/my")).unwrap();
        let img = image::RgbaImage::from_fn(64, 32, |x, y| image::Rgba([(x * 4) as u8, (y * 8) as u8, 120, 255]));
        std::fs::write(game.join("materials/my/wall.vtf"), crate::content::vtf::encode_same(&[img], false, 0)).unwrap();
        std::fs::write(game.join("materials/my/wall.vmt"), "\"LightmappedGeneric\"\n{\n\"$basetexture\" \"my/wall\"\n\"$bumpmap\" \"my/wall_normal\"\n\">=DX120\"\n{\n\"$fallbackmaterial\" \"my/wall_pbr\"\n}\n}\n").unwrap();
        std::fs::write(game.join("materials/my/wall_pbr.vmt"), "\"PBR_Brush\"\n{\n\"$basetexture\" \"my/wall\"\n\"$mraotexture\" \"my/wall_mrao\"\n}\n").unwrap();
        let vfs = Vfs::build(&[crate::vfs::Source::Folder(game.clone())]);
        vfs.set_project(Some(own.clone()));
        let t = Tone { light: -30, ..Default::default() };
        let m = variant("my/wall", t);
        // drawn before any file exists
        assert!(vfs.exists(&format!("materials/{m}.vmt")));
        let d = crate::material::resolve(&vfs, &m);
        assert_eq!(d.base.as_deref(), Some("materials/rh_tone/l-30/my/wall.vtf"));
        let drawn = vfs.read(d.base.as_deref().unwrap()).unwrap();
        assert_eq!(crate::texture::vtf_size(&drawn), Some((64, 32)));
        assert!(!vfs.exists("materials/rh_tone/l-30/my/nothing.vtf"));
        let files = files_of(&vfs, &m);
        assert_eq!(files, vec!["materials/rh_tone/l-30/my/wall.vmt", "materials/rh_tone/l-30/my/wall.vtf", "materials/rh_tone/l-30/my/wall_pbr.vmt"]);
        let (o, errors) = bake_all(&vfs, Some(&own), &[m.clone()], false);
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!((o.count, o.wrote), (1, 3));
        vfs.rescan_project();
        assert!(vfs.is_project(&format!("materials/{m}.vmt")));
        // the file is what the view drew, darker than the original by the same step
        let baked = std::fs::read(own.join("materials/rh_tone/l-30/my/wall.vtf")).unwrap();
        assert_eq!(baked, drawn);
        let mean = |b: &[u8]| {
            let (_, _, px) = crate::texture::load_rgba(b).unwrap();
            px.chunks(4).map(|p| p[0] as f64 + p[1] as f64 + p[2] as f64).sum::<f64>() / (px.len() / 4) as f64
        };
        let orig = std::fs::read(game.join("materials/my/wall.vtf")).unwrap();
        let ratio = mean(&baked) / mean(&orig);
        assert!((ratio - 2f64.powf(-30.0 / 50.0)).abs() < 0.03, "{ratio}");
        // a variant no face names any more is tidied away
        let (o, _) = bake_all(&vfs, Some(&own), &[], true);
        assert_eq!(o.count, 0);
        assert!(!own.join("materials/rh_tone/l-30/my/wall.vtf").exists());
        let _ = std::fs::remove_dir_all(&game);
        let _ = std::fs::remove_dir_all(&own);
    }
}
