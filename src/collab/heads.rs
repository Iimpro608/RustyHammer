//! The others in «Онлайн» as heads where their cameras are: the head turns where the person looks, blinks,
//! opens its mouth when a change of theirs comes in and sways a little. Everything comes from what the server
//! already sends (camera, changes arriving); which of the heads a person gets is worked out the same way in
//! every editor from their name and the server.
//!
//! The heads are `assets/heads/head_NN.glb` (glTF 2.0 written by `scripts/heads/build_heads.py`, textures in
//! `assets/heads/tex/`), read here without the asset server: only the parts that file uses. A head file is read
//! on a thread of its own the first time someone needs it. Without the folder, or with a broken file, the
//! person stays a coloured ball.
//!
//! The heads stand on a render layer only the main view draws: map shots, the minimap and catalogue pictures
//! never see them. They are not things of the map, so nothing picks, selects or saves them.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::mpsc::{self, Receiver, Sender};

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::RenderLayers;
use bevy::light::{NotShadowCaster, NotShadowReceiver};
use bevy::mesh::morph::{MeshMorphWeights, MorphAttributes};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy_egui::egui;
use serde_json::Value;

use super::client::{Collab, Phase};
use super::proto::Peer;

pub const LAYER: usize = 27;
/// Map units per metre of the head files: an ordinary head comes out about 36 units tall.
const SCALE: f32 = 150.0;
/// A far head is drawn bigger so it is never shorter than this on screen, logical pixels.
const MIN_PX: f32 = 28.0;
/// The mouth opens this long after a change of theirs comes in, seconds.
const TALK: f32 = 0.6;

// ---------------------------------------------------------------- which head

/// Who the person is on a server: the account where there are accounts, the shown name in a room.
pub fn person_key(p: &Peer) -> &str {
    if p.user.trim().is_empty() { &p.name } else { &p.user }
}

/// The head of a person on a server, out of `n`: the same in every editor, so everyone sees one face for them.
pub fn pick(person: &str, server: &str, n: usize) -> usize {
    if n == 0 {
        return 0;
    }
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in server.trim().to_lowercase().bytes().chain([0u8]).chain(person.trim().to_lowercase().bytes()) {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    // FNV leaves the low bits of short keys poorly mixed
    h ^= h >> 29;
    h = h.wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h ^= h >> 32;
    (h % n as u64) as usize
}

// ---------------------------------------------------------------- the file

/// One part of a head (skin, eyes, hair...) as the file has it: metres, +Y up, the face along +Z.
#[derive(Clone, Debug, Default)]
pub struct Part {
    pub name: String,
    pub pos: Vec<[f32; 3]>,
    pub nrm: Vec<[f32; 3]>,
    pub uv: Vec<[f32; 2]>,
    pub idx: Vec<u32>,
    /// Morph target name and the offset of every vertex.
    pub targets: Vec<(String, Vec<[f32; 3]>)>,
    /// The picture, relative to the head file.
    pub image: Option<String>,
    pub color: [f32; 4],
    pub cutout: bool,
}

#[derive(Clone, Debug, Default)]
pub struct HeadFile {
    pub parts: Vec<Part>,
}

fn field<'a>(v: &'a Value, k: &str) -> Result<&'a Value, String> {
    v.get(k).ok_or_else(|| format!("нет поля {k}"))
}

fn num(v: &Value, k: &str) -> Result<usize, String> {
    field(v, k)?.as_u64().map(|n| n as usize).ok_or_else(|| format!("поле {k} не число"))
}

fn item<'a>(j: &'a Value, list: &str, i: usize) -> Result<&'a Value, String> {
    j.get(list).and_then(|l| l.get(i)).ok_or_else(|| format!("нет {list}[{i}]"))
}

/// `len` bytes of a buffer view from `offset` on.
fn view<'a>(j: &Value, bin: &'a [u8], v: usize, offset: usize, len: usize) -> Result<&'a [u8], String> {
    let bv = item(j, "bufferViews", v)?;
    if bv.get("buffer").and_then(Value::as_u64).unwrap_or(0) != 0 {
        return Err("второй буфер не поддерживается".into());
    }
    let start = bv.get("byteOffset").and_then(Value::as_u64).unwrap_or(0) as usize;
    let size = num(bv, "byteLength")?;
    if offset.checked_add(len).is_none_or(|e| e > size) || start.checked_add(size).is_none_or(|e| e > bin.len()) {
        return Err(format!("bufferView {v} выходит за данные"));
    }
    Ok(&bin[start + offset..start + offset + len])
}

fn comps(kind: &str) -> Option<usize> {
    match kind {
        "SCALAR" => Some(1),
        "VEC2" => Some(2),
        "VEC3" => Some(3),
        "VEC4" => Some(4),
        _ => None,
    }
}

/// The most a head file may decode to, bytes of vertices, offsets and indices together; a shipped head is under
/// 2 MB of them.
const DECODE_MAX: usize = 48 << 20;
/// The most a head file or one of its pictures may weigh on disk.
const FILE_MAX: u64 = 32 << 20;
/// A head picture's longest side; a bigger one could pass the decoder and then close the editor at the GPU.
const PICTURE_MAX: u32 = 2048;

/// Takes `bytes` off what a head file may still decode to.
fn spend(budget: &mut usize, bytes: Option<usize>) -> Result<(), String> {
    match bytes {
        Some(b) if b <= *budget => {
            *budget -= b;
            Ok(())
        }
        _ => Err("слишком много данных для головы".into()),
    }
}

fn read_u32s(bytes: &[u8], ctype: u64, count: usize) -> Result<Vec<u32>, String> {
    if count.checked_mul(index_size(ctype)).is_none_or(|n| n > bytes.len()) {
        return Err("индексы обрезаны".into());
    }
    Ok(match ctype {
        5121 => bytes[..count].iter().map(|b| *b as u32).collect(),
        5123 => bytes[..count * 2].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]]) as u32).collect(),
        5125 => bytes[..count * 4].chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect(),
        _ => return Err(format!("тип индексов {ctype}")),
    })
}

fn index_size(ctype: u64) -> usize {
    match ctype {
        5121 => 1,
        5123 => 2,
        _ => 4,
    }
}

/// Float vectors of `n` components, sparse ones filled in.
fn floats(j: &Value, bin: &[u8], a: usize, n: usize, budget: &mut usize) -> Result<Vec<f32>, String> {
    let acc = item(j, "accessors", a)?;
    if acc.get("componentType").and_then(Value::as_u64) != Some(5126) || acc.get("type").and_then(Value::as_str).and_then(comps) != Some(n) {
        return Err(format!("accessor {a}: ждали float x{n}"));
    }
    let count = num(acc, "count")?;
    let dense = match acc.get("bufferView").and_then(Value::as_u64) {
        Some(v) => {
            let off = acc.get("byteOffset").and_then(Value::as_u64).unwrap_or(0) as usize;
            let stride = item(j, "bufferViews", v as usize)?.get("byteStride").and_then(Value::as_u64).map_or(n * 4, |s| s as usize);
            // glTF: a multiple of 4 from 4 to 252
            if stride < n * 4 || stride > 252 || stride % 4 != 0 {
                return Err(format!("accessor {a}: шаг {stride}"));
            }
            let len = match count {
                0 => Some(0),
                c => stride.checked_mul(c - 1).and_then(|l| l.checked_add(n * 4)),
            }
            .ok_or_else(|| format!("accessor {a}: слишком длинный"))?;
            Some((view(j, bin, v as usize, off, len)?, stride))
        }
        None => None,
    };
    // the data is checked to be there before anything is allocated for it
    spend(budget, count.checked_mul(n * 4))?;
    let mut out = vec![0.0f32; count * n];
    if let Some((b, stride)) = dense {
        for i in 0..count {
            for c in 0..n {
                let p = i * stride + c * 4;
                out[i * n + c] = f32::from_le_bytes([b[p], b[p + 1], b[p + 2], b[p + 3]]);
            }
        }
    }
    if let Some(sp) = acc.get("sparse") {
        let k = num(sp, "count")?;
        let ix = field(sp, "indices")?;
        let ctype = field(ix, "componentType")?.as_u64().unwrap_or(0);
        let ilen = k.checked_mul(index_size(ctype)).ok_or("разреженных слишком много")?;
        let ib = view(j, bin, num(ix, "bufferView")?, ix.get("byteOffset").and_then(Value::as_u64).unwrap_or(0) as usize, ilen)?;
        let vs = field(sp, "values")?;
        let vlen = k.checked_mul(n * 4).ok_or("разреженных слишком много")?;
        let vb = view(j, bin, num(vs, "bufferView")?, vs.get("byteOffset").and_then(Value::as_u64).unwrap_or(0) as usize, vlen)?;
        spend(budget, k.checked_mul(4))?;
        let at = read_u32s(ib, ctype, k)?;
        for (s, &i) in at.iter().enumerate() {
            let i = i as usize;
            if i >= count {
                return Err(format!("accessor {a}: разреженный индекс {i} за пределами"));
            }
            for c in 0..n {
                let p = (s * n + c) * 4;
                out[i * n + c] = f32::from_le_bytes([vb[p], vb[p + 1], vb[p + 2], vb[p + 3]]);
            }
        }
    }
    Ok(out)
}

fn indices(j: &Value, bin: &[u8], a: usize, verts: usize, budget: &mut usize) -> Result<Vec<u32>, String> {
    let acc = item(j, "accessors", a)?;
    let count = num(acc, "count")?;
    let ctype = field(acc, "componentType")?.as_u64().unwrap_or(0);
    let off = acc.get("byteOffset").and_then(Value::as_u64).unwrap_or(0) as usize;
    let len = count.checked_mul(index_size(ctype)).ok_or_else(|| format!("accessor {a}: слишком длинный"))?;
    let b = view(j, bin, num(acc, "bufferView")?, off, len)?;
    spend(budget, count.checked_mul(4))?;
    let out = read_u32s(b, ctype, count)?;
    if count % 3 != 0 || out.iter().any(|&i| i as usize >= verts) {
        return Err(format!("accessor {a}: треугольники не сходятся"));
    }
    Ok(out)
}

fn vec3s(f: Vec<f32>) -> Vec<[f32; 3]> {
    f.chunks_exact(3).map(|c| [c[0], c[1], c[2]]).collect()
}

/// A picture path inside the heads folder: relative, no way up.
fn safe_uri(u: &str) -> bool {
    !u.is_empty() && !u.contains(':') && !u.starts_with('/') && !u.starts_with('\\') && u.split(['/', '\\']).all(|s| s != "..")
}

/// Reads a head file: GLB with one mesh primitive per node, unlit textured materials, morph targets named in
/// the mesh's `extras.targetNames`.
pub fn parse_glb(data: &[u8]) -> Result<HeadFile, String> {
    let word = |p: usize| data.get(p..p + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    if word(0) != Some(0x4654_6C67) || word(4) != Some(2) {
        return Err("не GLB 2.0".into());
    }
    let jlen = word(12).ok_or("обрезан")? as usize;
    if word(16) != Some(0x4E4F_534A) || data.len() < 20 + jlen {
        return Err("нет JSON".into());
    }
    let j: Value = serde_json::from_slice(&data[20..20 + jlen]).map_err(|e| format!("JSON: {e}"))?;
    let at = 20 + jlen;
    let bin: &[u8] = match (word(at), word(at + 4)) {
        (Some(len), Some(0x004E_4942)) if data.len() >= at + 8 + len as usize => &data[at + 8..at + 8 + len as usize],
        _ => &[],
    };
    let scene = j.get("scene").and_then(Value::as_u64).unwrap_or(0) as usize;
    let nodes: Vec<usize> = item(&j, "scenes", scene)?.get("nodes").and_then(Value::as_array).map(|a| a.iter().filter_map(|n| n.as_u64()).map(|n| n as usize).collect()).unwrap_or_default();
    let mut parts = Vec::new();
    let mut budget = DECODE_MAX;
    let budget = &mut budget;
    for n in nodes {
        let node = item(&j, "nodes", n)?;
        let Some(m) = node.get("mesh").and_then(Value::as_u64) else { continue };
        let mesh = item(&j, "meshes", m as usize)?;
        let prim = mesh.get("primitives").and_then(|p| p.get(0)).ok_or("пустой mesh")?;
        let attrs = field(prim, "attributes")?;
        let pos = vec3s(floats(&j, bin, num(attrs, "POSITION")?, 3, budget)?);
        let nrm = vec3s(floats(&j, bin, num(attrs, "NORMAL")?, 3, budget)?);
        let uv: Vec<[f32; 2]> = floats(&j, bin, num(attrs, "TEXCOORD_0")?, 2, budget)?.chunks_exact(2).map(|c| [c[0], c[1]]).collect();
        if nrm.len() != pos.len() || uv.len() != pos.len() {
            return Err(format!("{n}: разное число вершин"));
        }
        let idx = indices(&j, bin, num(prim, "indices")?, pos.len(), budget)?;
        let names: Vec<String> = mesh.get("extras").and_then(|e| e.get("targetNames")).and_then(Value::as_array).map(|a| a.iter().map(|s| s.as_str().unwrap_or("").to_string()).collect()).unwrap_or_default();
        let mut targets = Vec::new();
        for (k, t) in prim.get("targets").and_then(Value::as_array).into_iter().flatten().enumerate() {
            let a = num(t, "POSITION")?;
            if item(&j, "accessors", a)?.get("count").and_then(Value::as_u64) != Some(pos.len() as u64) {
                return Err(format!("{n}: цель {k} другой длины"));
            }
            let d = vec3s(floats(&j, bin, a, 3, budget)?);
            if d.len() != pos.len() {
                return Err(format!("{n}: цель {k} другой длины"));
            }
            targets.push((names.get(k).cloned().unwrap_or_default(), d));
        }
        let (mut image, mut color, mut cutout) = (None, [1.0; 4], false);
        if let Some(mi) = prim.get("material").and_then(Value::as_u64) {
            let mat = item(&j, "materials", mi as usize)?;
            let pbr = mat.get("pbrMetallicRoughness");
            if let Some(f) = pbr.and_then(|p| p.get("baseColorFactor")).and_then(Value::as_array) {
                for (c, v) in color.iter_mut().zip(f) {
                    *c = v.as_f64().unwrap_or(1.0) as f32;
                }
            }
            if let Some(t) = pbr.and_then(|p| p.get("baseColorTexture")).and_then(|t| t.get("index")).and_then(Value::as_u64) {
                let src = num(item(&j, "textures", t as usize)?, "source")?;
                let uri = item(&j, "images", src)?.get("uri").and_then(Value::as_str).unwrap_or("");
                if !safe_uri(uri) {
                    return Err(format!("картинка «{uri}» не в папке голов"));
                }
                image = Some(uri.to_string());
            }
            cutout = mat.get("alphaMode").and_then(Value::as_str) == Some("MASK");
        }
        let name = node.get("name").or_else(|| mesh.get("name")).and_then(Value::as_str).unwrap_or("").to_string();
        parts.push(Part { name, pos, nrm, uv, idx, targets, image, color, cutout });
    }
    if parts.is_empty() {
        return Err("в файле нет частей".into());
    }
    Ok(HeadFile { parts })
}

/// The head files listed in `heads.json` of the folder.
pub fn read_index(dir: &Path) -> Result<Vec<String>, String> {
    let text = std::fs::read_to_string(dir.join("heads.json")).map_err(|e| format!("heads.json: {e}"))?;
    let v: Value = serde_json::from_str(&text).map_err(|e| format!("heads.json: {e}"))?;
    let files: Vec<String> = v.get("heads").and_then(Value::as_array).into_iter().flatten().filter_map(|h| h.get("file").and_then(Value::as_str)).filter(|f| safe_uri(f)).map(String::from).collect();
    if files.is_empty() {
        return Err("heads.json: список голов пуст".into());
    }
    Ok(files)
}

struct Loaded {
    k: usize,
    /// Results of an earlier round (the heads turned off or the session left meanwhile) are dropped.
    round: u64,
    head: Result<Prepared, String>,
}

fn read_capped(path: &Path) -> Result<Vec<u8>, String> {
    let len = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if len > FILE_MAX {
        return Err(format!("файл {} МБ, больше {} МБ", len >> 20, FILE_MAX >> 20));
    }
    std::fs::read(path).map_err(|e| e.to_string())
}

/// A head picture, refused before decoding when it is larger than a head needs.
fn decode_picture(raw: &[u8]) -> Result<image::RgbaImage, String> {
    let mut r = image::ImageReader::new(std::io::Cursor::new(raw)).with_guessed_format().map_err(|e| e.to_string())?;
    let mut lim = image::Limits::default();
    lim.max_image_width = Some(PICTURE_MAX);
    lim.max_image_height = Some(PICTURE_MAX);
    lim.max_alloc = Some(64 << 20);
    r.limits(lim);
    let img = r.decode().map_err(|e| e.to_string())?.to_rgba8();
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 || w > PICTURE_MAX || h > PICTURE_MAX {
        return Err(format!("картинка {w}×{h}, а можно до {PICTURE_MAX}"));
    }
    Ok(img)
}

/// Reads a head, decodes its pictures and makes its meshes and textures; runs off the frame, so the frame only
/// hands the finished pieces to the renderer.
fn load(dir: &Path, file: &str) -> Result<Prepared, String> {
    let bytes = read_capped(&dir.join(file)).map_err(|e| format!("{file}: {e}"))?;
    let head = parse_glb(&bytes).map_err(|e| format!("{file}: {e}"))?;
    let mut pics = Vec::new();
    let mut seen = HashSet::new();
    for p in &head.parts {
        let Some(uri) = &p.image else { continue };
        if !seen.insert(uri.clone()) {
            continue;
        }
        let raw = read_capped(&dir.join(uri)).map_err(|e| format!("{uri}: {e}"))?;
        let img = decode_picture(&raw).map_err(|e| format!("{uri}: {e}"))?;
        pics.push((uri.clone(), picture(&img)));
    }
    Ok(prepare(head, pics))
}

/// `load` on a thread of its own; whatever happens there, a result comes back, so the head never waits forever.
fn load_apart(dir: PathBuf, file: String, k: usize, round: u64, tx: Sender<Loaded>) -> std::io::Result<()> {
    std::thread::Builder::new().name("head-load".into()).spawn(move || {
        let head = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| load(&dir, &file))).unwrap_or_else(|_| Err(format!("{file}: чтение прервалось")));
        let _ = tx.send(Loaded { k, round, head });
    })?;
    Ok(())
}

// ---------------------------------------------------------------- building

/// Soft light baked into the vertex colour, from above, in front and a little to one side of the face: the
/// heads are unlit, so they read the same on a night map, in even light and as in the game.
fn shade(n: [f32; 3]) -> f32 {
    let l = Vec3::new(-0.35, 0.75, 0.55).normalize();
    let w = Vec3::from_array(n).dot(l) * 0.5 + 0.5;
    (0.58 + 0.5 * w.powf(1.2)).min(1.05)
}

fn mesh_of(p: &Part) -> Mesh {
    let col: Vec<[f32; 4]> = p.nrm.iter().map(|n| {
        let s = shade(*n);
        [s, s, s, 1.0]
    }).collect();
    let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD);
    m.insert_attribute(Mesh::ATTRIBUTE_POSITION, p.pos.clone());
    m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, p.nrm.clone());
    m.insert_attribute(Mesh::ATTRIBUTE_UV_0, p.uv.clone());
    m.insert_attribute(Mesh::ATTRIBUTE_COLOR, col);
    m.insert_indices(Indices::U32(p.idx.clone()));
    if !p.targets.is_empty() {
        let morph: Vec<MorphAttributes> = p.targets.iter().flat_map(|(_, d)| d.iter().map(|v| MorphAttributes::new(Vec3::from_array(*v), Vec3::ZERO, Vec3::ZERO))).collect();
        m.set_morph_targets(morph);
        m.set_morph_target_names(p.targets.iter().map(|t| t.0.clone()).collect());
    }
    m
}

/// RGBA8 with a box-filtered mip chain, so a far head does not sparkle.
fn picture(img: &image::RgbaImage) -> Image {
    let (mut w, mut h) = img.dimensions();
    let (w0, h0) = (w, h);
    let mut level = img.as_raw().clone();
    let mut data = level.clone();
    let mut mips = 1;
    while w > 1 || h > 1 {
        let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
        let mut next = vec![0u8; (nw * nh * 4) as usize];
        for y in 0..nh {
            for x in 0..nw {
                for c in 0..4 {
                    let mut s = 0u32;
                    for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                        let sx = (x * 2 + dx).min(w - 1);
                        let sy = (y * 2 + dy).min(h - 1);
                        s += level[((sy * w + sx) * 4 + c) as usize] as u32;
                    }
                    next[((y * nw + x) * 4 + c) as usize] = ((s + 2) / 4) as u8;
                }
            }
        }
        data.extend_from_slice(&next);
        level = next;
        w = nw;
        h = nh;
        mips += 1;
    }
    let mut i = Image::new_uninit(Extent3d { width: w0, height: h0, depth_or_array_layers: 1 }, TextureDimension::D2, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::RENDER_WORLD);
    i.texture_descriptor.mip_level_count = mips;
    i.data = Some(data);
    i.sampler = crate::render::sampler();
    i
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Morph {
    Blink,
    Open,
    Smile,
    Other,
}

struct PartAsset {
    mesh: Handle<Mesh>,
    mat: Handle<StandardMaterial>,
    morphs: Vec<Morph>,
}

struct HeadAsset {
    parts: Vec<PartAsset>,
    /// The top of the skin and hair over the eyes, metres.
    top: f32,
    /// Skin from chin to crown, metres.
    height: f32,
}

/// A head made into renderer pieces, not yet handed over.
struct Prepared {
    parts: Vec<(Mesh, StandardMaterial, Option<String>, Vec<Morph>)>,
    pics: Vec<(String, Image)>,
    top: f32,
    height: f32,
}

fn prepare(head: HeadFile, pics: Vec<(String, Image)>) -> Prepared {
    let ys = |p: &Part| p.pos.iter().map(|v| v[1]).fold((f32::MAX, f32::MIN), |(a, b), y| (a.min(y), b.max(y)));
    let skin = head.parts.iter().find(|p| p.name == "skin").map(ys).unwrap_or((-0.12, 0.12));
    let top = head.parts.iter().filter(|p| p.name == "skin" || p.name == "hair").map(|p| ys(p).1).fold(skin.1, f32::max);
    let parts = head
        .parts
        .iter()
        .map(|p| {
            let c = p.color;
            let mat = StandardMaterial {
                base_color: Color::linear_rgba(c[0], c[1], c[2], c[3]),
                unlit: true,
                fog_enabled: false,
                cull_mode: None,
                double_sided: true,
                alpha_mode: if p.cutout { AlphaMode::Mask(0.5) } else { AlphaMode::Opaque },
                ..default()
            };
            let morphs = p.targets.iter().map(|(n, _)| match n.as_str() {
                "blink" => Morph::Blink,
                "open" => Morph::Open,
                "smile" => Morph::Smile,
                _ => Morph::Other,
            }).collect();
            (mesh_of(p), mat, p.image.clone(), morphs)
        })
        .collect();
    Prepared { parts, pics, top, height: (skin.1 - skin.0).max(0.05) }
}

/// Hands a prepared head to the renderer: only adding finished pieces, cheap enough for the frame.
fn register(world: &mut World, head: Prepared, textures: &mut HashMap<String, Handle<Image>>) -> HeadAsset {
    {
        let mut images = world.resource_mut::<Assets<Image>>();
        for (uri, img) in head.pics {
            if !textures.contains_key(&uri) {
                textures.insert(uri, images.add(img));
            }
        }
    }
    let mut parts = Vec::new();
    for (mesh, mut mat, image, morphs) in head.parts {
        mat.base_color_texture = image.and_then(|u| textures.get(&u).cloned());
        let mesh = world.resource_mut::<Assets<Mesh>>().add(mesh);
        let mat = world.resource_mut::<Assets<StandardMaterial>>().add(mat);
        parts.push(PartAsset { mesh, mat, morphs });
    }
    HeadAsset { parts, top: head.top, height: head.height }
}

// ---------------------------------------------------------------- life

/// Exponential follow: a step of `dt` towards the target with time constant `tau`, never past it.
pub fn follow(cur: f32, target: f32, dt: f32, tau: f32) -> f32 {
    cur + (target - cur) * gain(dt, tau)
}

fn gain(dt: f32, tau: f32) -> f32 {
    if tau <= 0.0 { 1.0 } else { 1.0 - (-dt.max(0.0) / tau).exp() }
}

pub fn follow_pos(cur: Vec3, target: Vec3, dt: f32) -> Vec3 {
    // a jump across the map (teleport to a place, the map reopened) is not flown through
    if cur.distance(target) > 3000.0 { target } else { cur.lerp(target, gain(dt, 0.14)) }
}

/// Lid closing over time since a blink began: shut fast, open slower; 0 outside the blink.
pub fn blink_amount(since: f32) -> f32 {
    const DOWN: f32 = 0.07;
    const UP: f32 = 0.13;
    if !(0.0..=DOWN + UP).contains(&since) {
        0.0
    } else if since < DOWN {
        since / DOWN
    } else {
        1.0 - (since - DOWN) / UP
    }
}

/// How far the mouth opens `ago` seconds after a change came in: once, open and shut.
pub fn talk(ago: f32) -> f32 {
    if (0.0..TALK).contains(&ago) { 0.85 * (std::f32::consts::PI * ago / TALK).sin() } else { 0.0 }
}

fn ease_out_back(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    let (c1, c3) = (1.7, 2.7);
    1.0 + c3 * (x - 1.0).powi(3) + c1 * (x - 1.0).powi(2)
}

/// Head turn for a look: the head takes most of the pitch, so looking straight down does not show the crown.
pub fn head_turn(ang: [f32; 2]) -> Quat {
    turn_to(crate::scene::view_dir(ang[0] * 0.6, ang[1]))
}

/// The turn that points the face (local +Z) along `d`.
fn turn_to(d: Vec3) -> Quat {
    let d = d.normalize_or(Vec3::NEG_Z);
    let up = if d.y.abs() > 0.995 { Vec3::Z } else { Vec3::Y };
    Transform::IDENTITY.looking_to(-d, up).rotation
}

/// xorshift: blinks and smiles need no more.
fn next(s: &mut u64) -> f32 {
    *s ^= *s << 13;
    *s ^= *s >> 7;
    *s ^= *s << 17;
    (*s >> 40) as f32 / (1u64 << 24) as f32
}

/// One head's state between frames. Times are seconds of the app clock.
#[derive(Clone, Debug)]
pub struct Life {
    pub pos: Vec3,
    pub rot: Quat,
    target_pos: Vec3,
    target_rot: Quat,
    heard: Option<([f32; 3], [f32; 2])>,
    pub appear: f32,
    pub leaving: Option<f32>,
    blink_at: f32,
    blink_twice: bool,
    smile_at: f32,
    smile_until: f32,
    pub open: f32,
    pub smile: f32,
    rng: u64,
    phase: f32,
}

/// What a frame draws of a head.
#[derive(Clone, Copy, Debug)]
pub struct Pose {
    pub pos: Vec3,
    pub rot: Quat,
    pub scale: f32,
    pub sway: Transform,
    pub blink: f32,
    pub open: f32,
    pub smile: f32,
}

impl Life {
    pub fn new(id: u32, now: f32, look: ([f32; 3], [f32; 2])) -> Self {
        let pos = Vec3::from_array(crate::scene::to_bevy32(look.0));
        let rot = head_turn(look.1);
        let mut rng = (id as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
        let r0 = next(&mut rng);
        let r1 = next(&mut rng);
        let r2 = next(&mut rng);
        Life {
            pos,
            rot,
            target_pos: pos,
            target_rot: rot,
            heard: Some(look),
            appear: 0.0,
            leaving: None,
            blink_at: now + 0.8 + r0 * 2.5,
            blink_twice: false,
            smile_at: now + 6.0 + r2 * 14.0,
            smile_until: 0.0,
            open: 0.0,
            smile: 0.0,
            rng,
            phase: r1 * std::f32::consts::TAU,
        }
    }

    pub fn hear(&mut self, look: ([f32; 3], [f32; 2])) {
        if self.heard == Some(look) {
            return;
        }
        self.heard = Some(look);
        self.target_pos = Vec3::from_array(crate::scene::to_bevy32(look.0));
        self.target_rot = head_turn(look.1);
    }

    /// One frame; `edited_ago`: seconds since a change of theirs came in (infinite if none).
    pub fn step(&mut self, dt: f32, now: f32, edited_ago: f32) -> Pose {
        self.pos = follow_pos(self.pos, self.target_pos, dt);
        self.rot = self.rot.slerp(self.target_rot, gain(dt, 0.18)).normalize();
        match &mut self.leaving {
            Some(l) => *l = (*l + dt / 0.25).min(1.0),
            None => self.appear = (self.appear + dt / 0.4).min(1.0),
        }
        let scale = match self.leaving {
            Some(l) => ease_out_back(self.appear) * (1.0 - l) * (1.0 - l),
            None => ease_out_back(self.appear),
        };
        // every few seconds, each head on its own beat, now and then twice
        if now >= self.blink_at + 0.25 {
            if self.blink_twice {
                self.blink_twice = false;
                self.blink_at = now + 0.06;
            } else {
                self.blink_twice = next(&mut self.rng) < 0.2;
                self.blink_at = now + 2.0 + next(&mut self.rng) * 4.0;
            }
        }
        let blink = blink_amount(now - self.blink_at);
        // a short smile after a change, and now and then for nothing
        if edited_ago < 0.05 {
            self.smile_until = self.smile_until.max(now + 1.6);
        }
        if now >= self.smile_at {
            self.smile_until = self.smile_until.max(now + 1.2 + next(&mut self.rng));
            self.smile_at = now + 12.0 + next(&mut self.rng) * 20.0;
        }
        let smile = if now < self.smile_until { 0.7 } else { 0.0 };
        self.smile = follow(self.smile, smile, dt, 0.18);
        self.open = follow(self.open, talk(edited_ago), dt, 0.04);
        let t = now + self.phase;
        let sway = Transform::from_xyz(0.0, (t * 1.7).sin() * 0.004, 0.0).with_rotation(Quat::from_rotation_z((t * 1.1).sin() * 0.05) * Quat::from_rotation_x((t * 0.7).sin() * 0.035));
        Pose { pos: self.pos, rot: self.rot, scale, sway, blink, open: self.open, smile: self.smile }
    }
}

// ---------------------------------------------------------------- systems

enum Slot {
    Idle,
    Loading,
    Ready(HeadAsset),
    Failed,
}

enum Library {
    Unknown,
    Missing,
    Ready { dir: PathBuf, files: Vec<String>, slots: Vec<Slot> },
}

struct Inst {
    k: usize,
    root: Entity,
    pivot: Entity,
    parts: Vec<(Entity, Vec<Morph>)>,
    life: Life,
}

#[derive(Resource)]
pub struct Heads {
    lib: Library,
    textures: HashMap<String, Handle<Image>>,
    live: HashMap<u32, Inst>,
    tx: Sender<Loaded>,
    rx: Mutex<Receiver<Loaded>>,
    /// Bumped whenever the loaded heads are let go; loads of an older round are dropped on arrival.
    round: u64,
    /// People who have a head on the map this frame, seen or hidden by a close camera (no ball for them).
    drawn: HashSet<u32>,
    /// Of those, the heads actually seen this frame.
    visible: HashSet<u32>,
    /// Where each name goes this frame: over the head (or the ball), name, colour.
    pub spots: Vec<(Vec3, String, [u8; 3])>,
    /// For checks: the last frames' lengths, ms, real time.
    frames: std::collections::VecDeque<f32>,
}

impl Default for Heads {
    fn default() -> Self {
        let (tx, rx) = mpsc::channel();
        Heads {
            lib: Library::Unknown,
            textures: HashMap::new(),
            live: HashMap::new(),
            tx,
            rx: Mutex::new(rx),
            round: 0,
            drawn: HashSet::new(),
            visible: HashSet::new(),
            spots: Vec::new(),
            frames: Default::default(),
        }
    }
}

impl Heads {
    /// This person has a head now, not a ball (even while a close camera hides it).
    pub fn shows(&self, peer: u32) -> bool {
        self.drawn.contains(&peer)
    }

    /// Lets go of every loaded head, its meshes and pictures; loads still on the way are dropped when they come.
    fn release(&mut self, world: &mut World) {
        despawn_all(world, self);
        if let Library::Ready { slots, .. } = &mut self.lib {
            if slots.iter().all(|s| matches!(s, Slot::Idle)) && self.textures.is_empty() {
                return;
            }
            slots.iter_mut().for_each(|s| *s = Slot::Idle);
        }
        self.textures.clear();
        self.round += 1;
        if let Ok(rx) = self.rx.lock() {
            rx.try_iter().for_each(drop);
        }
    }
}

pub fn add(app: &mut App) {
    app.init_resource::<Heads>().add_systems(Update, update.after(super::client::pump));
}

/// The heads folder: WF_HEADS, else `assets/heads` beside the program.
fn folder() -> Option<PathBuf> {
    match std::env::var_os("WF_HEADS") {
        Some(d) => Some(PathBuf::from(d)),
        None => crate::app::resource_dir("assets/heads", "heads.json").map(PathBuf::from),
    }
}

/// For checks: which head the person gets (from 1), whether it is made (`ready`, no ball) and seen (`shown`).
pub fn status(world: &World, peer: &Peer) -> Value {
    let server = world.get_resource::<Collab>().map(Collab::server_key).unwrap_or_default();
    let h = world.get_resource::<Heads>();
    let (n, lib) = match h.map(|h| &h.lib) {
        Some(Library::Ready { files, .. }) => (files.len(), "ready"),
        Some(Library::Missing) => (0, "missing"),
        _ => (0, "unknown"),
    };
    serde_json::json!({
        "pick": (n > 0).then(|| pick(person_key(peer), &server, n) + 1),
        "ready": h.is_some_and(|h| h.shows(peer.id)),
        "shown": h.is_some_and(|h| h.visible.contains(&peer.id)),
        "lib": lib,
    })
}

/// For checks: what the heads hold now and the longest of the last frames.
pub fn summary(world: &World) -> Value {
    let Some(h) = world.get_resource::<Heads>() else { return Value::Null };
    let (ready, loading) = match &h.lib {
        Library::Ready { slots, .. } => (slots.iter().filter(|s| matches!(s, Slot::Ready(_))).count(), slots.iter().filter(|s| matches!(s, Slot::Loading)).count()),
        _ => (0, 0),
    };
    serde_json::json!({
        "ready": ready,
        "loading": loading,
        "textures": h.textures.len(),
        "live": h.live.len(),
        "worst_frame_ms": h.frames.iter().copied().fold(0.0f32, f32::max),
    })
}

pub fn on(world: &World) -> bool {
    world.get_resource::<crate::settings::Settings>().is_none_or(|s| s.peer_heads)
}

struct Seen {
    id: u32,
    look: ([f32; 3], [f32; 2]),
    edited_ago: f32,
    name: String,
    color: [u8; 3],
    person: String,
}

fn despawn_all(world: &mut World, heads: &mut Heads) {
    for (_, h) in heads.live.drain() {
        if let Ok(e) = world.get_entity_mut(h.root) {
            e.despawn();
        }
    }
}

fn spawn(world: &mut World, a: &HeadAsset, k: usize, life: Life) -> Inst {
    let root = world.spawn((Transform::from_scale(Vec3::ZERO), Visibility::Visible, RenderLayers::layer(LAYER))).id();
    let pivot = world.spawn((Transform::IDENTITY, Visibility::Inherited, ChildOf(root))).id();
    let mut parts = Vec::new();
    for p in &a.parts {
        let mut e = world.spawn((Mesh3d(p.mesh.clone()), MeshMaterial3d(p.mat.clone()), Transform::IDENTITY, Visibility::Inherited, RenderLayers::layer(LAYER), NotShadowCaster, NotShadowReceiver, ChildOf(pivot)));
        if !p.morphs.is_empty() {
            e.insert(MeshMorphWeights::Value { weights: vec![0.0; p.morphs.len()] });
        }
        parts.push((e.id(), p.morphs.clone()));
    }
    Inst { k, root, pivot, parts, life }
}

fn update(world: &mut World) {
    if world.get_resource::<Assets<Mesh>>().is_none() || world.get_resource::<Assets<StandardMaterial>>().is_none() {
        return;
    }
    let heads_on = on(world);
    let server = world.resource::<Collab>().server_key();
    let (in_session, here) = {
        let c = world.resource::<Collab>();
        // a map reopening inside the session keeps what is loaded; leaving the session lets it go
        (!matches!(c.phase, Phase::Off | Phase::Refused), matches!(c.phase, Phase::Live | Phase::Lost) && !c.away())
    };
    let real_ms = world.resource::<Time<Real>>().delta_secs() * 1000.0;
    let seen: Vec<Seen> = {
        let c = world.resource::<Collab>();
        if !here {
            Vec::new()
        } else {
            c.peers
                .values()
                .filter_map(|p| {
                    let look = p.look?;
                    Some(Seen {
                        id: p.peer.id,
                        look,
                        edited_ago: p.edited.map_or(f32::INFINITY, |t| t.elapsed().as_secs_f32()),
                        name: p.peer.name.clone(),
                        color: p.peer.color,
                        person: person_key(&p.peer).to_string(),
                    })
                })
                .collect()
        }
    };
    let (dt, now) = {
        let t = world.resource::<Time>();
        (t.delta_secs().min(0.1), t.elapsed_secs())
    };
    let cam = world
        .query_filtered::<(&GlobalTransform, &Camera, &Projection), With<crate::MainCam>>()
        .iter(world)
        .next()
        .map(|(g, c, p)| {
            let fov = match p {
                Projection::Perspective(pp) => Some(pp.fov),
                _ => None,
            };
            (g.translation(), fov, c.logical_viewport_size().map_or(900.0, |s| s.y.max(1.0)))
        });

    world.resource_scope(|world, mut heads: Mut<Heads>| {
        let heads = &mut *heads;
        heads.spots.clear();
        heads.drawn.clear();
        heads.visible.clear();
        if heads.frames.len() >= 180 {
            heads.frames.pop_front();
        }
        heads.frames.push_back(real_ms);
        let ball = |s: &Seen| (Vec3::from_array(crate::scene::to_bevy32(s.look.0)) + Vec3::Y * 22.0, s.name.clone(), s.color);
        if !heads_on || !in_session {
            heads.release(world);
            heads.spots.extend(seen.iter().map(ball));
            return;
        }
        // another tab or a map being opened: the heads go at once; only a person leaving the room is seen off
        if !here || seen.is_empty() && heads.live.is_empty() {
            despawn_all(world, heads);
            return;
        }
        if matches!(heads.lib, Library::Unknown) {
            heads.lib = match folder().ok_or_else(|| "папка assets/heads не найдена".to_string()).and_then(|d| read_index(&d).map(|f| (d, f))) {
                Ok((dir, files)) => Library::Ready { slots: files.iter().map(|_| Slot::Idle).collect(), dir, files },
                Err(e) => {
                    bevy::log::warn!("heads of the others are off, balls instead: {e}");
                    Library::Missing
                }
            };
        }
        // one finished load a frame: the rest wait in the channel for the next frames
        let done: Option<Loaded> = heads.rx.lock().ok().and_then(|rx| rx.try_iter().find(|l| l.round == heads.round));
        for l in done {
            let Library::Ready { slots, .. } = &mut heads.lib else { continue };
            let slot = match l.head {
                Ok(p) => Slot::Ready(register(world, p, &mut heads.textures)),
                Err(e) => {
                    bevy::log::warn!("head {} not loaded, a ball instead: {e}", l.k + 1);
                    Slot::Failed
                }
            };
            if let Some(s) = slots.get_mut(l.k) {
                *s = slot;
            }
        }
        let n = match &heads.lib {
            Library::Ready { slots, .. } => slots.len(),
            _ => 0,
        };
        for s in &seen {
            if n == 0 {
                break;
            }
            let k = pick(&s.person, &server, n);
            let Library::Ready { dir, files, slots } = &mut heads.lib else { break };
            if matches!(slots[k], Slot::Idle) {
                slots[k] = Slot::Loading;
                if load_apart(dir.clone(), files[k].clone(), k, heads.round, heads.tx.clone()).is_err() {
                    slots[k] = Slot::Failed;
                }
            }
            let Slot::Ready(asset) = &slots[k] else { continue };
            let swap = heads.live.get(&s.id).is_some_and(|h| h.k != k);
            if swap {
                if let Some(h) = heads.live.remove(&s.id) {
                    world.despawn(h.root);
                }
            }
            let h = match heads.live.entry(s.id) {
                std::collections::hash_map::Entry::Occupied(o) => o.into_mut(),
                std::collections::hash_map::Entry::Vacant(v) => v.insert(spawn(world, asset, k, Life::new(s.id, now, s.look))),
            };
            h.life.leaving = None;
            h.life.hear(s.look);
        }
        let mut gone = Vec::new();
        for (id, h) in heads.live.iter_mut() {
            let s = seen.iter().find(|s| s.id == *id);
            if s.is_none() && h.life.leaving.is_none() {
                h.life.leaving = Some(0.0);
            }
            let Library::Ready { slots, .. } = &heads.lib else { continue };
            let Some(Slot::Ready(asset)) = slots.get(h.k) else { continue };
            let pose = h.life.step(dt, now, s.map_or(f32::INFINITY, |s| s.edited_ago));
            let mut size = SCALE;
            let mut near = false;
            if let Some((cp, fov, vh)) = cam {
                let dist = cp.distance(pose.pos);
                near = dist < asset.height * SCALE * 0.75;
                if let Some(fov) = fov {
                    // the scale at which the head is MIN_PX tall on screen
                    let least = MIN_PX * dist * 2.0 * (fov * 0.5).tan() / (asset.height * vh);
                    size = size.max(least);
                }
            }
            let scale = if near { 0.0 } else { pose.scale * size };
            if let Some(mut t) = world.get_mut::<Transform>(h.root) {
                *t = Transform::from_translation(pose.pos).with_rotation(pose.rot).with_scale(Vec3::splat(scale.max(1e-4)));
            }
            if let Some(mut v) = world.get_mut::<Visibility>(h.root) {
                let want = if scale > 1e-3 { Visibility::Visible } else { Visibility::Hidden };
                if *v != want {
                    *v = want;
                }
            }
            if let Some(mut t) = world.get_mut::<Transform>(h.pivot) {
                *t = pose.sway;
            }
            for (e, morphs) in &h.parts {
                if morphs.is_empty() {
                    continue;
                }
                if let Some(mut w) = world.get_mut::<MeshMorphWeights>(*e) {
                    if let MeshMorphWeights::Value { weights } = &mut *w {
                        for (x, m) in weights.iter_mut().zip(morphs) {
                            *x = match m {
                                Morph::Blink => pose.blink,
                                Morph::Open => pose.open,
                                Morph::Smile => pose.smile,
                                Morph::Other => 0.0,
                            };
                        }
                    }
                }
            }
            if h.life.leaving.is_some_and(|l| l >= 1.0) {
                gone.push(*id);
            } else if let Some(s) = s {
                heads.drawn.insert(*id);
                if scale > 1e-3 {
                    heads.visible.insert(*id);
                }
                if !near {
                    heads.spots.push((pose.pos + Vec3::Y * (asset.top * scale.max(SCALE * 0.3) + 6.0), s.name.clone(), s.color));
                }
            }
        }
        for id in gone {
            if let Some(h) = heads.live.remove(&id) {
                world.despawn(h.root);
            }
        }
        // still loading, or no heads at all: the ball and its name as before
        for s in &seen {
            if !heads.drawn.contains(&s.id) {
                heads.spots.push(ball(s));
            }
        }
    });
}

/// Names over the heads (or the balls), as the «занято» notes are drawn.
pub fn name_labels(world: &mut World, ctx: &egui::Context) {
    let Some(view) = world.get_resource::<crate::ui::UiState>().and_then(|u| u.view_rect) else { return };
    let spots = match world.get_resource::<Heads>() {
        Some(h) if !h.spots.is_empty() => h.spots.clone(),
        _ => return,
    };
    let Some((cam, gt)) = world.query_filtered::<(&Camera, &GlobalTransform), With<crate::MainCam>>().iter(world).next().map(|(c, g)| (c.clone(), *g)) else { return };
    let zoom = ctx.zoom_factor();
    let view = egui::Rect::from_min_max((view.min.to_vec2() / zoom).to_pos2(), (view.max.to_vec2() / zoom).to_pos2()).shrink(4.0);
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Background, egui::Id::new("together_names"))).with_clip_rect(view);
    let font = egui::FontId::proportional(12.5);
    for (k, (at, name, col)) in spots.iter().enumerate() {
        let Ok(s) = cam.world_to_viewport(&gt, *at) else { continue };
        let p = egui::pos2(s.x / zoom, s.y / zoom - 10.0);
        if !view.contains(p) {
            continue;
        }
        let gal = painter.layout_no_wrap(name.clone(), font.clone(), egui::Color32::WHITE);
        let r = egui::Rect::from_center_size(p, gal.size()).expand2(egui::vec2(6.0, 2.0));
        painter.rect_filled(r, 8, egui::Color32::from_black_alpha(150));
        painter.rect_stroke(r, 8, egui::Stroke::new(1.5, egui::Color32::from_rgb(col[0], col[1], col[2])), egui::StrokeKind::Outside);
        painter.galley(r.min + egui::vec2(6.0, 2.0), gal, egui::Color32::WHITE);
        crate::ui::theme::mark(ctx, format!("together:name:{k}"), r);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peer(name: &str, user: &str) -> Peer {
        Peer { id: 1, name: name.into(), color: [200, 90, 60], user: user.into(), role: Default::default() }
    }

    #[test]
    fn one_person_one_head_on_a_server() {
        let srv = "ab12cd34ef56ab12";
        let a = pick(person_key(&peer("Хозяин", "")), srv, 20);
        assert_eq!(a, pick(person_key(&peer("  хозяин ", "")), srv, 20));
        assert_eq!(a, pick("ХОЗЯИН", " AB12CD34EF56AB12 ", 20));
        // on a server with accounts the account decides, whatever name is shown
        assert_eq!(pick(person_key(&peer("Гость", "acc7")), srv, 20), pick(person_key(&peer("Другое имя", "acc7")), srv, 20));
        // fixed values: every editor, every build must agree
        assert_eq!(pick("Хозяин", "", 20), pick("Хозяин", "", 20));
        assert_eq!([pick("anna", "srv", 20), pick("boris", "srv", 20), pick("Хозяин", "", 20)], [PICKED[0], PICKED[1], PICKED[2]]);
        let names = ["Хозяин", "Гость", "Аня", "Боря", "Вика", "Гена", "Даша", "Егор", "Женя", "Зоя", "Игорь", "Катя", "Лёва", "Маша", "Ника", "Олег"];
        let kinds: HashSet<usize> = names.iter().map(|n| pick(n, srv, 20)).collect();
        assert!(kinds.len() >= 9, "{kinds:?}");
        assert!(names.iter().all(|n| pick(n, srv, 20) < 20));
        // another server deals the faces anew
        let other: Vec<usize> = names.iter().map(|n| pick(n, "другой", 20)).collect();
        assert_ne!(other, names.iter().map(|n| pick(n, srv, 20)).collect::<Vec<_>>());
        assert_eq!(pick("x", "y", 0), 0);
    }

    const PICKED: [usize; 3] = [13, 17, 9];

    /// A small GLB as build_heads.py writes it: one node, sparse morph target, unlit cut-out material.
    fn tiny_glb(uri: &str) -> Vec<u8> {
        tiny_glb_with(uri, |_| {})
    }

    /// The same with its JSON changed by `edit`.
    fn tiny_glb_with(uri: &str, edit: impl FnOnce(&mut Value)) -> Vec<u8> {
        let mut bin = Vec::new();
        let f = |v: &[f32], b: &mut Vec<u8>| v.iter().for_each(|x| b.extend_from_slice(&x.to_le_bytes()));
        f(&[0., 0., 0., 1., 0., 0., 0., 1., 0.], &mut bin); // 0..36 positions
        f(&[0., 0., 1., 0., 0., 1., 0., 0., 1.], &mut bin); // 36..72 normals
        f(&[0., 0., 1., 0., 0., 1.], &mut bin); // 72..96 uv
        for i in [0u16, 1, 2, 0] {
            bin.extend_from_slice(&i.to_le_bytes()); // 96..104 (one u16 of padding)
        }
        bin.extend_from_slice(&2u32.to_le_bytes()); // 104..108 sparse index
        f(&[0., 0.5, 0.], &mut bin); // 108..120 sparse value
        let mut j = serde_json::json!({
            "asset": {"version": "2.0"}, "scene": 0, "scenes": [{"nodes": [0]}],
            "nodes": [{"name": "skin", "mesh": 0}],
            "meshes": [{"primitives": [{"attributes": {"POSITION": 0, "NORMAL": 1, "TEXCOORD_0": 2}, "indices": 3, "material": 0, "targets": [{"POSITION": 4}]}], "extras": {"targetNames": ["open"]}}],
            "materials": [{"pbrMetallicRoughness": {"baseColorTexture": {"index": 0}, "baseColorFactor": [0.5, 0.25, 1.0, 1.0]}, "alphaMode": "MASK", "extensions": {"KHR_materials_unlit": {}}}],
            "textures": [{"source": 0}], "images": [{"uri": uri}],
            "accessors": [
                {"bufferView": 0, "componentType": 5126, "count": 3, "type": "VEC3"},
                {"bufferView": 1, "componentType": 5126, "count": 3, "type": "VEC3"},
                {"bufferView": 2, "componentType": 5126, "count": 3, "type": "VEC2"},
                {"bufferView": 3, "componentType": 5123, "count": 3, "type": "SCALAR"},
                {"componentType": 5126, "count": 3, "type": "VEC3", "sparse": {"count": 1, "indices": {"bufferView": 4, "componentType": 5125}, "values": {"bufferView": 5}}}
            ],
            "bufferViews": [
                {"buffer": 0, "byteOffset": 0, "byteLength": 36}, {"buffer": 0, "byteOffset": 36, "byteLength": 36},
                {"buffer": 0, "byteOffset": 72, "byteLength": 24}, {"buffer": 0, "byteOffset": 96, "byteLength": 6},
                {"buffer": 0, "byteOffset": 104, "byteLength": 4}, {"buffer": 0, "byteOffset": 108, "byteLength": 12}
            ],
            "buffers": [{"byteLength": bin.len()}]
        });
        edit(&mut j);
        let mut js = serde_json::to_vec(&j).unwrap();
        while js.len() % 4 != 0 {
            js.push(b' ');
        }
        let mut out = Vec::new();
        out.extend_from_slice(&0x4654_6C67u32.to_le_bytes());
        out.extend_from_slice(&2u32.to_le_bytes());
        out.extend_from_slice(&((12 + 8 + js.len() + 8 + bin.len()) as u32).to_le_bytes());
        out.extend_from_slice(&(js.len() as u32).to_le_bytes());
        out.extend_from_slice(&0x4E4F_534Au32.to_le_bytes());
        out.extend_from_slice(&js);
        out.extend_from_slice(&(bin.len() as u32).to_le_bytes());
        out.extend_from_slice(&0x004E_4942u32.to_le_bytes());
        out.extend_from_slice(&bin);
        out
    }

    #[test]
    fn a_head_file_reads_back() {
        let h = parse_glb(&tiny_glb("tex/a.png")).unwrap();
        assert_eq!(h.parts.len(), 1);
        let p = &h.parts[0];
        assert_eq!(p.name, "skin");
        assert_eq!(p.pos, vec![[0., 0., 0.], [1., 0., 0.], [0., 1., 0.]]);
        assert_eq!(p.idx, vec![0, 1, 2]);
        assert_eq!(p.uv[1], [1., 0.]);
        assert_eq!(p.targets.len(), 1);
        assert_eq!(p.targets[0].0, "open");
        assert_eq!(p.targets[0].1, vec![[0., 0., 0.], [0., 0., 0.], [0., 0.5, 0.]]);
        assert_eq!(p.image.as_deref(), Some("tex/a.png"));
        assert_eq!(p.color, [0.5, 0.25, 1.0, 1.0]);
        assert!(p.cutout);
        // the mesh for the engine keeps the target
        let m = mesh_of(p);
        assert_eq!(m.count_vertices(), 3);
        assert!(m.has_morph_targets());
    }

    #[test]
    fn broken_head_files_are_refused_not_crashed_on() {
        let good = tiny_glb("tex/a.png");
        assert!(parse_glb(&[]).is_err());
        assert!(parse_glb(b"glTF").is_err());
        for cut in [12, 20, 40, good.len() - 30, good.len() - 1] {
            let _ = parse_glb(&good[..cut]);
        }
        assert!(parse_glb(&good[..good.len() - 30]).is_err());
        // cut anywhere, or with its length words lying, a file is refused and nothing panics
        for cut in 0..good.len() {
            assert!(parse_glb(&good[..cut]).is_err(), "cut at {cut}");
        }
        let mut lying = good.clone();
        lying[12..16].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(parse_glb(&lying).is_err());
        // a picture outside the heads folder is not read
        assert!(parse_glb(&tiny_glb("../a.png")).is_err_and(|e| e.contains("../a.png")));
        assert!(!safe_uri("C:/x.png") && !safe_uri("/x.png") && !safe_uri("a/../../x") && safe_uri("tex/ab.jpg"));
    }

    #[test]
    fn numbers_a_file_cannot_back_are_refused_before_memory_is_taken() {
        let set = |path: &'static [&'static str], v: Value| {
            tiny_glb_with("tex/a.png", move |j| {
                let mut at = &mut *j;
                for k in path {
                    at = match k.parse::<usize>() {
                        Ok(i) => &mut at[i],
                        Err(_) => &mut at[*k],
                    };
                }
                *at = v;
            })
        };
        let refused = |glb: Vec<u8>, what: &str| assert!(parse_glb(&glb).is_err(), "{what} let through");
        // a count far past the data, dense and sparse-only (that one has no data to check against)
        refused(set(&["accessors", "0", "count"], Value::from(1u64 << 60)), "huge count");
        refused(set(&["accessors", "0", "count"], Value::from(u64::MAX)), "count overflowing");
        refused(set(&["accessors", "4", "count"], Value::from(1u64 << 40)), "huge sparse-only count");
        refused(set(&["accessors", "3", "count"], Value::from(1u64 << 62)), "huge index count");
        refused(set(&["accessors", "4", "sparse", "count"], Value::from(1u64 << 61)), "huge sparse count");
        // strides: none, not a multiple of 4, past the glTF limit, absurd
        for s in [0u64, 6, 256, 1 << 62] {
            refused(set(&["bufferViews", "0", "byteStride"], Value::from(s)), &format!("stride {s}"));
        }
        // a view or an offset past the end of the data
        refused(set(&["bufferViews", "1", "byteLength"], Value::from(u64::MAX)), "view length");
        refused(set(&["bufferViews", "1", "byteOffset"], Value::from(u64::MAX - 8)), "view offset");
        refused(set(&["accessors", "1", "byteOffset"], Value::from(u64::MAX - 2)), "accessor offset");
        // the good stride still reads
        assert!(parse_glb(&set(&["bufferViews", "0", "byteStride"], Value::from(12u64))).is_ok());
        // many targets add up: the whole head has a ceiling
        let mut budget = 100;
        assert!(spend(&mut budget, Some(60)).is_ok() && spend(&mut budget, Some(60)).is_err() && spend(&mut budget, None).is_err());
    }

    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut out = std::io::Cursor::new(Vec::new());
        image::RgbaImage::new(w, h).write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn a_picture_larger_than_a_head_needs_is_refused_not_sent_to_the_gpu() {
        assert!(decode_picture(&png(16, 8)).is_ok());
        assert!(decode_picture(&png(PICTURE_MAX, 1)).is_ok());
        assert!(decode_picture(&png(9000, 1)).is_err());
        assert!(decode_picture(&png(1, PICTURE_MAX + 1)).is_err());
        assert!(decode_picture(b"not a picture").is_err());
        // and the head with such a picture stays a ball
        let dir = std::env::temp_dir().join(format!("rh_big_pic_{}", std::process::id()));
        std::fs::create_dir_all(dir.join("tex")).unwrap();
        std::fs::write(dir.join("h.glb"), tiny_glb("tex/a.png")).unwrap();
        std::fs::write(dir.join("tex/a.png"), png(9000, 1)).unwrap();
        assert!(load(&dir, "h.glb").is_err());
        std::fs::write(dir.join("tex/a.png"), png(4, 4)).unwrap();
        assert!(load(&dir, "h.glb").is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_load_always_answers_and_late_answers_are_dropped() {
        let (tx, rx) = mpsc::channel();
        load_apart(PathBuf::from("Z:/no/such/heads"), "head_01.glb".into(), 4, 7, tx).unwrap();
        let l = rx.recv_timeout(std::time::Duration::from_secs(10)).unwrap();
        assert!(l.k == 4 && l.round == 7 && l.head.is_err());

        let mut world = World::new();
        world.init_resource::<Assets<Mesh>>();
        world.init_resource::<Assets<Image>>();
        world.init_resource::<Assets<StandardMaterial>>();
        let mut h = Heads { lib: Library::Ready { dir: PathBuf::new(), files: vec!["a".into(), "b".into()], slots: vec![Slot::Loading, Slot::Idle] }, ..Default::default() };
        let old = h.round;
        h.tx.send(Loaded { k: 0, round: old, head: Err("x".into()) }).unwrap();
        h.release(&mut world);
        assert!(h.round > old);
        let Library::Ready { slots, .. } = &h.lib else { panic!() };
        assert!(slots.iter().all(|s| matches!(s, Slot::Idle)));
        // a load started before letting go comes in afterwards: it is not taken
        h.tx.send(Loaded { k: 0, round: old, head: Err("x".into()) }).unwrap();
        let taken = h.rx.lock().unwrap().try_iter().find(|l| l.round == h.round);
        assert!(taken.is_none());
    }

    /// The frame's share of a head coming in, before (everything built on the frame, all heads that came in
    /// together) and now (finished pieces handed over, one head a frame). Run by hand: timings, not a verdict.
    #[test]
    #[ignore]
    fn handing_heads_over_costs_the_frame_little() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/heads");
        let files: Vec<String> = read_index(&dir).unwrap().into_iter().take(8).collect();
        let mut world = World::new();
        world.init_resource::<Assets<Mesh>>();
        world.init_resource::<Assets<Image>>();
        world.init_resource::<Assets<StandardMaterial>>();
        // before: mip chains, meshes and morphs made on the frame, for all eight in one frame
        let raw: Vec<(HeadFile, Vec<(String, image::RgbaImage)>)> = files
            .iter()
            .map(|f| {
                let h = parse_glb(&std::fs::read(dir.join(f)).unwrap()).unwrap();
                let mut seen = HashSet::new();
                let pics = h.parts.iter().filter_map(|p| p.image.clone()).filter(|u| seen.insert(u.clone())).map(|u| {
                    let img = decode_picture(&std::fs::read(dir.join(&u)).unwrap()).unwrap();
                    (u, img)
                }).collect();
                (h, pics)
            })
            .collect();
        let t = std::time::Instant::now();
        let mut textures = HashMap::new();
        for (h, pics) in raw {
            let pics = pics.iter().map(|(u, i)| (u.clone(), picture(i))).collect();
            register(&mut world, prepare(h, pics), &mut textures);
        }
        let before = t.elapsed().as_secs_f64() * 1000.0;
        // now: the worst single head handed over
        let ready: Vec<Prepared> = files.iter().map(|f| load(&dir, f).unwrap()).collect();
        let mut textures = HashMap::new();
        let mut worst = 0.0f64;
        for p in ready {
            let t = std::time::Instant::now();
            register(&mut world, p, &mut textures);
            worst = worst.max(t.elapsed().as_secs_f64() * 1000.0);
        }
        println!("frame share: before {before:.1} ms for eight heads in one frame; now at most {worst:.2} ms a frame");
    }

    #[test]
    fn the_shipped_heads_read() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/heads");
        let files = read_index(&dir).unwrap();
        assert_eq!(files.len(), 20);
        let mut textures = HashSet::new();
        for f in &files {
            let h = parse_glb(&std::fs::read(dir.join(f)).unwrap()).unwrap();
            let pics = load(&dir, f).unwrap().pics;
            let names: HashSet<&str> = h.parts.iter().map(|p| p.name.as_str()).collect();
            assert!(names.contains("skin") && names.contains("eyes"), "{f}: {names:?}");
            let skin = h.parts.iter().find(|p| p.name == "skin").unwrap();
            let t: HashSet<&str> = skin.targets.iter().map(|t| t.0.as_str()).collect();
            assert!(t.contains("blink") && t.contains("open"), "{f}: {t:?}");
            // eyes between the ears, the face towards +Z, about a head tall
            let ys = skin.pos.iter().map(|p| p[1]);
            let h_m = ys.clone().fold(f32::MIN, f32::max) - ys.fold(f32::MAX, f32::min);
            assert!((0.12..0.4).contains(&h_m), "{f}: {h_m}");
            let front = skin.pos.iter().map(|p| p[2]).fold(f32::MIN, f32::max);
            let back = skin.pos.iter().map(|p| p[2]).fold(f32::MAX, f32::min);
            assert!(front > 0.0 && back < -0.1 && front < -back, "{f}: {front} {back}");
            textures.extend(pics.into_iter().map(|p| p.0));
        }
        // the eyes, teeth and such are shared, not one set per head
        assert!(textures.len() < files.len() * 3, "{}", textures.len());
    }

    #[test]
    fn without_the_folder_there_is_no_list() {
        let dir = std::env::temp_dir().join(format!("rh_no_heads_{}", std::process::id()));
        assert!(read_index(&dir).is_err());
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("heads.json"), r#"{"heads": []}"#).unwrap();
        assert!(read_index(&dir).is_err());
        std::fs::write(dir.join("heads.json"), r#"{"heads": [{"file": "head_01.glb"}]}"#).unwrap();
        assert_eq!(read_index(&dir).unwrap(), vec!["head_01.glb".to_string()]);
        assert!(load(&dir, "head_01.glb").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn following_is_smooth_and_never_overshoots() {
        let mut x = 0.0;
        let mut last = 0.0;
        for _ in 0..30 {
            x = follow(x, 10.0, 1.0 / 60.0, 0.14);
            assert!(x > last && x <= 10.0);
            last = x;
        }
        assert!(x > 9.0, "{x}");
        let p = follow_pos(Vec3::ZERO, Vec3::new(100.0, 0.0, 0.0), 0.016);
        assert!(p.x > 0.0 && p.x < 20.0);
        assert_eq!(follow_pos(Vec3::ZERO, Vec3::new(9000.0, 0.0, 0.0), 0.016).x, 9000.0);
    }

    fn run(l: &mut Life, from: f32, to: f32, edited_at: Option<f32>) -> Vec<Pose> {
        let mut out = Vec::new();
        let mut t = from;
        while t < to {
            t += 1.0 / 60.0;
            out.push(l.step(1.0 / 60.0, t, edited_at.map_or(f32::INFINITY, |e| t - e)));
        }
        out
    }

    #[test]
    fn a_head_turns_where_the_person_looks() {
        let mut l = Life::new(3, 0.0, ([0.0, 0.0, 0.0], [0.0, 0.0]));
        l.hear(([100.0, 0.0, 0.0], [0.0, 90.0]));
        let p = run(&mut l, 0.0, 1.5, None);
        assert!(p.windows(2).take(10).all(|w| w[1].pos.x > w[0].pos.x));
        let face = l.rot * Vec3::Z;
        assert!(face.dot(crate::scene::view_dir(0.0, 90.0)) > 0.98, "{face}");
        // looking down tips the head, but not all the way
        l.hear(([100.0, 0.0, 0.0], [80.0, 90.0]));
        run(&mut l, 1.5, 4.0, None);
        let face = l.rot * Vec3::Z;
        assert!(face.y < -0.5 && face.y > -0.95, "{face}");
    }

    #[test]
    fn eyes_blink_now_and_then_and_each_head_on_its_own_beat() {
        let mut a = Life::new(9, 0.0, ([0.0, 0.0, 0.0], [0.0, 0.0]));
        let mut b = Life::new(10, 0.0, ([0.0, 0.0, 0.0], [0.0, 0.0]));
        let pa = run(&mut a, 0.0, 20.0, None);
        let pb = run(&mut b, 0.0, 20.0, None);
        let shut = |p: &[Pose]| p.windows(2).filter(|w| w[0].blink < 0.9 && w[1].blink >= 0.9).count();
        assert!((3..=12).contains(&shut(&pa)), "{}", shut(&pa));
        let open = pa.iter().filter(|p| p.blink < 0.05).count() as f32 / pa.len() as f32;
        assert!(open > 0.85, "{open}");
        let together = pa.iter().zip(&pb).filter(|(x, y)| x.blink > 0.5 && y.blink > 0.5).count();
        assert!(together < pa.iter().filter(|p| p.blink > 0.5).count());
    }

    #[test]
    fn the_mouth_opens_briefly_after_a_change() {
        let mut l = Life::new(5, 0.0, ([0.0, 0.0, 0.0], [0.0, 0.0]));
        let quiet = run(&mut l, 0.0, 2.0, None);
        assert!(quiet.iter().all(|p| p.open < 0.01));
        let talk_p = run(&mut l, 2.0, 2.0 + TALK, Some(2.0));
        assert!(talk_p.iter().any(|p| p.open > 0.5), "{:?}", talk_p.iter().map(|p| p.open).fold(0.0, f32::max));
        let after = run(&mut l, 2.0 + TALK, 3.5, Some(2.0));
        assert!(after.last().unwrap().open < 0.05);
        assert_eq!(talk(-1.0), 0.0);
        assert_eq!(talk(TALK + 0.1), 0.0);
    }

    #[test]
    fn heads_pop_in_and_shrink_away() {
        let mut l = Life::new(4, 0.0, ([0.0, 0.0, 0.0], [0.0, 0.0]));
        let p = run(&mut l, 0.0, 0.6, None);
        assert!(p[0].scale < 0.2);
        assert!((p.last().unwrap().scale - 1.0).abs() < 1e-3);
        l.leaving = Some(0.0);
        let p = run(&mut l, 0.6, 0.9, None);
        assert!(p.last().unwrap().scale < 1e-3);
    }

    #[test]
    fn mips_go_down_to_one_pixel() {
        let img = image::RgbaImage::from_pixel(8, 4, image::Rgba([200, 100, 50, 255]));
        let i = picture(&img);
        assert_eq!(i.texture_descriptor.mip_level_count, 4);
        assert_eq!(i.data.as_ref().unwrap().len(), (32 + 8 + 2 + 1) * 4);
        assert_eq!(&i.data.as_ref().unwrap()[i.data.as_ref().unwrap().len() - 4..], &[200, 100, 50, 255]);
    }
}
