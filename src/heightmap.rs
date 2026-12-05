//! «Рельеф из карты высот»: a greyscale picture laid over the ground squares of a map as displacements,
//! light for high and dark for low, and the way back: the ground's heights saved as a 16-bit picture.
//!
//! The picture is sampled once into one grid of vertices for the whole ground, so neighbouring squares
//! share their edge heights exactly and the build stitches them.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use bevy::prelude::*;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::actions::{ActionResult, Actions};
use crate::bounds::{self, Found, InfoCache};
use crate::doc::SolidOwner;
use crate::editor::{self, Editor};

const TILE: f64 = crate::disp_make::TILE;
/// Displacements the engine takes (GMod; the Source SDK had 2048).
pub const DISP_LIMIT: usize = 16_384;
/// Free air kept between the highest peak and the sky.
const HEADROOM: f64 = 256.0;

/// «Высота гор» tiles: (code, label, units).
pub const HEIGHTS: [(&str, &str, f64); 3] = [("low", "Низкие", 256.0), ("mid", "Средние", 768.0), ("high", "Высокие", 2048.0)];
/// «Сгладить» tiles: (code, label, passes of a 3×3 blur over the vertex grid).
pub const SMOOTH: [(&str, &str, usize); 3] = [("none", "Нет", 0), ("some", "Немного", 2), ("much", "Сильно", 6)];

/// Heights 0..1, row 0 at the top of the picture (north).
#[derive(Clone, Debug)]
pub struct Heights {
    pub w: usize,
    pub h: usize,
    pub bits: u8,
    pub v: Vec<f32>,
    /// White in map units, when the picture was saved by «Сохранить высоты в картинку…».
    pub range: Option<f64>,
}

/// PNG text key that carries the height of white.
const RANGE_KEY: &str = "RustyHammer height";

fn crc32(data: &[u8]) -> u32 {
    let mut c = 0xFFFF_FFFFu32;
    for &b in data {
        c ^= b as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
    }
    !c
}

/// A tEXt chunk put right after IHDR.
fn with_text(png: &[u8], key: &str, value: &str) -> Option<Vec<u8>> {
    if png.len() < 33 || &png[12..16] != b"IHDR" {
        return None;
    }
    let mut body = b"tEXt".to_vec();
    body.extend_from_slice(key.as_bytes());
    body.push(0);
    body.extend_from_slice(value.as_bytes());
    let mut out = png[..33].to_vec();
    out.extend_from_slice(&((body.len() - 4) as u32).to_be_bytes());
    out.extend_from_slice(&body);
    out.extend_from_slice(&crc32(&body).to_be_bytes());
    out.extend_from_slice(&png[33..]);
    Some(out)
}

fn text_of(png: &[u8], key: &str) -> Option<String> {
    let mut pos = 8;
    while pos + 12 <= png.len() {
        let n = u32::from_be_bytes(png[pos..pos + 4].try_into().ok()?) as usize;
        let kind = &png[pos + 4..pos + 8];
        let body = png.get(pos + 8..pos + 8 + n)?;
        if kind == b"tEXt" {
            if let Some(z) = body.iter().position(|b| *b == 0) {
                if &body[..z] == key.as_bytes() {
                    return Some(String::from_utf8_lossy(&body[z + 1..]).into_owned());
                }
            }
        }
        if kind == b"IDAT" {
            return None;
        }
        pos += 12 + n;
    }
    None
}

impl Heights {
    /// Bilinear value at (u, v) in 0..1 across and down the picture.
    pub fn at(&self, u: f64, v: f64) -> f64 {
        let x = u.clamp(0.0, 1.0) * (self.w - 1) as f64;
        let y = v.clamp(0.0, 1.0) * (self.h - 1) as f64;
        let (x0, y0) = (x.floor() as usize, y.floor() as usize);
        let (x1, y1) = ((x0 + 1).min(self.w - 1), (y0 + 1).min(self.h - 1));
        let (fx, fy) = (x - x0 as f64, y - y0 as f64);
        let p = |x: usize, y: usize| self.v[y * self.w + x] as f64;
        let top = p(x0, y0) * (1.0 - fx) + p(x1, y0) * fx;
        let bot = p(x0, y1) * (1.0 - fx) + p(x1, y1) * fx;
        top * (1.0 - fy) + bot * fy
    }
}

/// PNG (8 or 16 bit, colour is taken as grey) or raw little-endian 16-bit (.r16/.raw, square).
pub fn load(path: &Path) -> Result<Heights, String> {
    let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let bytes = std::fs::read(path).map_err(|e| format!("файл не читается: {e}"))?;
    if ext == "r16" || ext == "raw" {
        if bytes.len() < 8 || bytes.len() % 2 != 0 {
            return Err("в файле RAW не 16-битные высоты".into());
        }
        let n = bytes.len() / 2;
        let side = (n as f64).sqrt().round() as usize;
        if side * side != n {
            return Err("картинка RAW должна быть квадратной (сторона × сторона по 2 байта)".into());
        }
        let v = bytes.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]]) as f32 / 65535.0).collect();
        return Ok(Heights { w: side, h: side, bits: 16, v, range: None });
    }
    let img = image::load_from_memory(&bytes).map_err(|_| "это не картинка PNG".to_string())?;
    let bits = if img.color().bytes_per_pixel() / img.color().channel_count().max(1) >= 2 { 16 } else { 8 };
    let g = img.to_luma16();
    let (w, h) = (g.width() as usize, g.height() as usize);
    if w < 2 || h < 2 {
        return Err("картинка слишком маленькая".into());
    }
    let range = text_of(&bytes, RANGE_KEY).and_then(|t| t.trim().parse::<f64>().ok()).filter(|r| *r > 0.0);
    Ok(Heights { w, h, bits, v: g.into_raw().into_iter().map(|x| x as f32 / 65535.0).collect(), range })
}

/// The ground the picture goes onto: the map's ground squares, which must fill a rectangle.
#[derive(Clone, Debug)]
pub struct Area {
    pub lo: [f64; 2],
    pub hi: [f64; 2],
    /// Top of the ground squares and their bottom.
    pub z0: f64,
    pub z_lo: f64,
    pub material: String,
    pub tiles: Vec<u64>,
    /// Highest a peak may reach above `z0`.
    pub max_height: f64,
    /// Displacements of the map that are not ground squares.
    pub others: usize,
}

impl Area {
    pub fn across(&self) -> (usize, usize) {
        (((self.hi[0] - self.lo[0]) / TILE).round() as usize, ((self.hi[1] - self.lo[1]) / TILE).round() as usize)
    }
}

pub fn area(doc: &crate::doc::Doc, f: &Found) -> Result<Area, String> {
    if f.tiles.is_empty() {
        return Err("На карте нет квадратов земли «Новой карты»: картинка ложится только на них.".into());
    }
    let mut lo = [f64::MAX; 2];
    let mut hi = [f64::MIN; 2];
    for t in &f.tiles {
        for k in 0..2 {
            lo[k] = lo[k].min(t.lo[k]);
            hi[k] = hi[k].max(t.hi[k]);
        }
    }
    let a = Area {
        lo,
        hi,
        z0: f.tiles[0].hi[2],
        z_lo: f.tiles[0].lo[2],
        material: f.material.clone(),
        tiles: f.tiles.iter().map(|t| t.id).collect(),
        max_height: 0.0,
        others: 0,
    };
    // ground on two heights (a tier over another) would fill the count with squares of another tier
    if f.tiles.iter().any(|t| (t.hi[2] - a.z0).abs() > 0.5 || (t.lo[2] - a.z_lo).abs() > 0.5) {
        return Err("Земля лежит на разной высоте или ярусами: картинка ложится только на одну ровную землю на одной высоте.".into());
    }
    let cells: std::collections::HashSet<(i64, i64)> = f.tiles.iter().map(|t| ((t.lo[0] / TILE).round() as i64, (t.lo[1] / TILE).round() as i64)).collect();
    let (nx, ny) = a.across();
    if nx * ny != f.tiles.len() || cells.len() != f.tiles.len() {
        return Err("Квадраты земли не складываются в прямоугольник: картинка ложится только на сплошную землю.".into());
    }
    let top = f.shell.as_ref().map(|s| s.hi[2]).unwrap_or(a.z0 + 4096.0 + HEADROOM);
    let ids: std::collections::HashSet<u64> = a.tiles.iter().copied().collect();
    let others = doc.solids().filter(|(id, _)| !ids.contains(id)).filter(|(id, _)| doc.solid(*id).is_some_and(crate::brushedit::has_disp)).count();
    Ok(Area { max_height: (top - a.z0 - HEADROOM).max(64.0), others, ..a })
}

#[derive(Clone, Copy, Debug, serde::Serialize)]
pub struct Plan {
    pub power: u32,
    /// Vertices across x and y of the whole ground.
    pub nx: usize,
    pub ny: usize,
    /// Displacements after: the new squares and the map's other ones.
    pub total: usize,
    pub fits: bool,
}

/// The finest power the picture has detail for (2..4); the squares stay the map's, so the count does not change
/// with it.
pub fn plan(a: &Area, h: &Heights) -> Plan {
    let (tx, ty) = a.across();
    let side = tx.max(ty);
    let res = h.w.max(h.h);
    let power = (2..=4).find(|p| side * (1usize << p) + 1 >= res).unwrap_or(4);
    let total = tx * ty + a.others;
    Plan { power, nx: tx * (1 << power) + 1, ny: ty * (1 << power) + 1, total, fits: total <= DISP_LIMIT }
}

/// Heights above `z0` for every vertex of the ground, row-major from the south-west corner (index j*nx + i).
pub fn grid(a: &Area, p: &Plan, h: &Heights, height: f64, smooth: usize) -> Vec<f64> {
    let (nx, ny) = (p.nx, p.ny);
    let mut g: Vec<f64> = (0..nx * ny).map(|k| h.at((k % nx) as f64 / (nx - 1) as f64, 1.0 - (k / nx) as f64 / (ny - 1) as f64)).collect();
    for _ in 0..smooth {
        let src = g.clone();
        for j in 0..ny {
            for i in 0..nx {
                let (mut s, mut c) = (0.0, 0.0);
                for dj in -1i64..=1 {
                    for di in -1i64..=1 {
                        let (x, y) = (i as i64 + di, j as i64 + dj);
                        if x >= 0 && y >= 0 && (x as usize) < nx && (y as usize) < ny {
                            s += src[y as usize * nx + x as usize];
                            c += 1.0;
                        }
                    }
                }
                g[j * nx + i] = s / c;
            }
        }
    }
    let _ = a;
    g.into_iter().map(|v| (v * height * 10.0).round() / 10.0).collect()
}

/// The ground squares again, displaced to the grid; the old ones go.
pub fn solids(doc: &mut crate::doc::Doc, a: &Area, p: &Plan, g: &[f64]) -> Result<Vec<(u64, Option<String>, SolidOwner)>, String> {
    let nl = doc.line_break();
    let step = TILE / (1u32 << p.power) as f64;
    let mut out: Vec<(u64, Option<String>, SolidOwner)> = a.tiles.iter().map(|id| (*id, None, SolidOwner::World)).collect();
    let (tx, ty) = a.across();
    // the blend the ground shows (grass is the second texture of its material) stays on the new squares
    let alpha = a.tiles.first().and_then(|id| doc.solid(*id)).and_then(crate::disp_make::main_alpha).unwrap_or(0.0);
    for ti in 0..tx {
        for tj in 0..ty {
            let x0 = a.lo[0] + ti as f64 * TILE;
            let y0 = a.lo[1] + tj as f64 * TILE;
            let sid = doc.alloc_id();
            let sides: Vec<u64> = (0..6).map(|_| doc.alloc_id()).collect();
            let t = crate::water::box_text(sid, &sides, [x0, y0, a.z_lo], [x0 + TILE, y0 + TILE, a.z0], &a.material, nl);
            // where each vertex of this square lies, as the editor and the build read it
            let flat = crate::disp_make::with_disp_rows(&t, 0, p.power, None)?;
            let patch = crate::terrain::patches_of(sid, &flat).into_iter().next().ok_or("квадрат земли не читается")?;
            let n = patch.n;
            let dist: Vec<f64> = patch
                .pos
                .iter()
                .map(|q| {
                    let i = ((q[0] - a.lo[0]) / step).round().clamp(0.0, (p.nx - 1) as f64) as usize;
                    let j = ((q[1] - a.lo[1]) / step).round().clamp(0.0, (p.ny - 1) as f64) as usize;
                    g[j * p.nx + i]
                })
                .collect();
            let rows: Vec<Vec<f64>> = dist.chunks(n).map(|r| r.to_vec()).collect();
            let d = crate::disp_make::with_disp_rows(&t, 0, p.power, Some(&rows))?;
            out.push((sid, Some(if alpha != 0.0 { crate::disp_make::set_alphas(&d, alpha) } else { d }), SolidOwner::World));
        }
    }
    Ok(out)
}

/// The ground's heights as a 16-bit grey picture, top row north, `z0` black and the highest point white.
/// Returns (width, height, range in units).
pub fn export(t: &crate::terrain::Terrain, a: &Area, path: &Path) -> Result<(usize, usize, f64), String> {
    let ids: std::collections::HashSet<u64> = a.tiles.iter().copied().collect();
    let power = t.patches.iter().filter(|p| ids.contains(&p.solid)).map(|p| p.power).max().ok_or("земля карты не прочитана")?;
    let (tx, ty) = a.across();
    let (nx, ny) = (tx * (1 << power) + 1, ty * (1 << power) + 1);
    let step = TILE / (1u32 << power) as f64;
    let mut z = vec![0.0f64; nx * ny];
    for j in 0..ny {
        for i in 0..nx {
            // a hair inside at the outer edge, where only one square covers the point
            let x = (a.lo[0] + i as f64 * step).clamp(a.lo[0] + 0.01, a.hi[0] - 0.01);
            let y = (a.lo[1] + j as f64 * step).clamp(a.lo[1] + 0.01, a.hi[1] - 0.01);
            z[j * nx + i] = t.height_at(x, y, 1.0e6).map(|h| (h - a.z0).max(0.0)).unwrap_or(0.0);
        }
    }
    let range = z.iter().cloned().fold(0.0f64, f64::max).max(1.0);
    let mut px = vec![0u16; nx * ny];
    for j in 0..ny {
        for i in 0..nx {
            // picture rows run north to south
            px[(ny - 1 - j) * nx + i] = ((z[j * nx + i] / range) * 65535.0).round().clamp(0.0, 65535.0) as u16;
        }
    }
    let img = image::ImageBuffer::<image::Luma<u16>, Vec<u16>>::from_raw(nx as u32, ny as u32, px).ok_or("картинка не собралась")?;
    let mut png = std::io::Cursor::new(Vec::new());
    img.write_to(&mut png, image::ImageFormat::Png).map_err(|e| format!("картинка не собралась: {e}"))?;
    let range = (range * 10.0).round() / 10.0;
    let png = png.into_inner();
    let bytes = with_text(&png, RANGE_KEY, &range.to_string()).unwrap_or(png);
    // a file beside it first: a failed write never leaves half a picture in place of the old one
    let part = path.with_extension("png.rh_part");
    let r = std::fs::write(&part, bytes).and_then(|_| std::fs::rename(&part, path));
    if let Err(e) = r {
        let _ = std::fs::remove_file(&part);
        return Err(format!("картинка не записалась: {e}"));
    }
    Ok((nx, ny, range))
}

// ------------------------------------------------------------------------------------------------ state

#[derive(Resource)]
pub struct HeightmapState {
    pub open: bool,
    pub img: Option<(PathBuf, Heights)>,
    pub height: f64,
    pub smooth: usize,
    /// What the last «Создать» or «Сохранить» said.
    pub note: Option<(String, bool)>,
    /// The ground was just made from the picture: «Авто-краска» is offered next.
    pub made: bool,
    pub yaw: f32,
    cache: InfoCache,
    key: Option<(u64, u64)>,
    pub area: Option<Result<Area, String>>,
}

impl Default for HeightmapState {
    fn default() -> Self {
        Self { open: false, img: None, height: HEIGHTS[1].2, smooth: 1, note: None, made: false, yaw: 0.6, cache: InfoCache::default(), key: None, area: None }
    }
}

impl HeightmapState {
    /// The ground of the open map, worked out again when the map changed.
    pub fn refresh(&mut self, ed: &Editor) {
        let key = (ed.doc.epoch, ed.revision);
        if self.key == Some(key) {
            return;
        }
        let f = bounds::find(&ed.doc, &mut self.cache);
        self.area = Some(area(&ed.doc, &f));
        self.key = Some(key);
        if let Some(Ok(a)) = &self.area {
            self.height = self.height.min(a.max_height);
        }
    }

    pub fn plan(&self) -> Option<Plan> {
        match (&self.area, &self.img) {
            (Some(Ok(a)), Some((_, h))) => Some(plan(a, h)),
            _ => None,
        }
    }
}

/// Opens the window once the map just made by «Новая карта» is up.
static OPEN_AFTER_LOAD: Mutex<bool> = Mutex::new(false);

pub fn open_after_load() {
    *OPEN_AFTER_LOAD.lock().unwrap() = true;
}

static PICKED: Mutex<Option<(String, Option<PathBuf>)>> = Mutex::new(None);

/// The native file dialog; its answer comes back as `pick_result`.
pub fn pick(what: &str, start: Option<PathBuf>) {
    let w = what.to_string();
    crate::bg::spawn(move || {
        let mut d = rfd::FileDialog::new();
        if let Some(s) = start {
            d = d.set_directory(s);
        }
        let r = if w == "export" {
            d.set_title(crate::lang::tr("Сохранить высоты в картинку")).add_filter(crate::lang::tr("Картинка PNG, 16 бит"), &["png"]).set_file_name("heights.png").save_file()
        } else {
            d.set_title(crate::lang::tr("Картинка высот")).add_filter(crate::lang::tr("Картинка высот (PNG, RAW 16 бит)"), &["png", "r16", "raw"]).pick_file()
        };
        *PICKED.lock().unwrap() = Some((w, r));
    });
}

fn poll(mut actions: ResMut<Actions>, ed: Option<Res<Editor>>, s: Res<crate::app::Session>, mut st: ResMut<HeightmapState>) {
    if let Some((what, path)) = PICKED.lock().unwrap().take() {
        actions.push(crate::actions::Action::Heightmap(HeightmapReq { op: "pick_result".into(), what: Some(what), path, ..Default::default() }));
    }
    if ed.is_some() && !s.start {
        let mut want = OPEN_AFTER_LOAD.lock().unwrap();
        if *want {
            *want = false;
            st.open = true;
            st.made = false;
            st.note = None;
        }
    }
}

pub fn add(app: &mut App) {
    app.init_resource::<HeightmapState>();
    app.add_systems(Update, poll);
}

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(deny_unknown_fields)]
pub struct HeightmapReq {
    /// info (default), show, load, set, create, export, sample, pick, pick_result
    #[serde(default)]
    pub op: String,
    #[serde(default)]
    pub on: Option<bool>,
    #[serde(default)]
    pub path: Option<PathBuf>,
    /// «Высота гор» in units, or one of the tile codes in `preset`.
    #[serde(default)]
    pub height: Option<f64>,
    #[serde(default)]
    pub preset: Option<String>,
    /// none, some, much
    #[serde(default)]
    pub smooth: Option<String>,
    /// pick / pick_result: "image" or "export".
    #[serde(default)]
    pub what: Option<String>,
    /// sample: Source x, y.
    #[serde(default)]
    pub at: Option<Vec<[f64; 2]>>,
    /// export: an existing file may be replaced (the save dialog has asked).
    #[serde(default)]
    pub replace: bool,
}

/// Where an export may write: a .png (added when the name has none), never the map or its project, and an
/// existing file only when replacing it was agreed to.
pub fn export_target(path: &Path, map: Option<&Path>, replace: bool) -> Result<PathBuf, String> {
    if path.is_dir() {
        return Err("Это папка: выберите имя файла картинки.".into());
    }
    let p = match path.extension() {
        None => path.with_extension("png"),
        Some(e) if e.eq_ignore_ascii_case("png") => path.to_path_buf(),
        Some(_) => return Err("Высоты сохраняются только в картинку PNG: выберите имя файла с окончанием .png.".into()),
    };
    if let Some(m) = map {
        let same = |a: &Path, b: &Path| std::path::absolute(a).ok().zip(std::path::absolute(b).ok()).is_some_and(|(a, b)| a.to_string_lossy().eq_ignore_ascii_case(&b.to_string_lossy()));
        if same(&p, m) || same(&p, &m.with_extension(crate::app::project::EXT)) {
            return Err("Это файл самой карты: выберите для картинки другое имя.".into());
        }
    }
    if p.is_dir() {
        return Err("Это папка: выберите имя файла картинки.".into());
    }
    if p.exists() && !replace {
        return Err(format!("Файл {} уже есть. Выберите другое имя или подтвердите замену в окне сохранения.", p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default()));
    }
    Ok(p)
}

pub fn state_json(st: &HeightmapState) -> Value {
    let area = match &st.area {
        Some(Ok(a)) => json!({ "lo": a.lo, "hi": a.hi, "z0": a.z0, "tiles": a.tiles.len(), "others": a.others, "max_height": a.max_height }),
        Some(Err(e)) => json!({ "error": e }),
        None => Value::Null,
    };
    json!({
        "open": st.open,
        "image": st.img.as_ref().map(|(p, h)| json!({ "path": p, "w": h.w, "h": h.h, "bits": h.bits })),
        "height": st.height,
        "smooth": SMOOTH[st.smooth].0,
        "area": area,
        "plan": st.plan(),
        "limit": DISP_LIMIT,
        "note": st.note.as_ref().map(|n| &n.0),
        "made": st.made,
        "yaw": st.yaw,
    })
}

fn take_image(st: &mut HeightmapState, path: PathBuf) -> Result<(), String> {
    let h = load(&path)?;
    st.note = None;
    // a picture this editor saved knows how high white is
    if let Some(r) = h.range {
        st.height = r.max(16.0);
        st.note = Some((format!("Высота гор взята из картинки: {} единиц.", r.round()), false));
    }
    st.img = Some((path, h));
    st.made = false;
    Ok(())
}

pub fn create(world: &mut World) -> ActionResult {
    let (a, p, g) = {
        let st = world.resource::<HeightmapState>();
        let Some((_, h)) = &st.img else { return Err("Сначала выберите картинку высот.".into()) };
        let a = match &st.area {
            Some(Ok(a)) => a.clone(),
            Some(Err(e)) => return Err(e.clone()),
            None => return Err("карта не прочитана".into()),
        };
        let p = plan(&a, h);
        if !p.fits {
            return Err(format!("Участков рельефа будет {} из {DISP_LIMIT}: столько движок не соберёт.", p.total));
        }
        let g = grid(&a, &p, h, st.height.min(a.max_height), SMOOTH[st.smooth].2);
        (a, p, g)
    };
    let solids = solids(&mut world.resource_mut::<Editor>().doc, &a, &p, &g)?;
    editor::apply_mixed_stroke(world, "Рельеф из картинки", vec![], solids, None)?;
    let mut st = world.resource_mut::<HeightmapState>();
    st.made = true;
    st.note = Some((format!("Готово: {} участков рельефа. Отменить — {}.", a.tiles.len(), crate::cmds::kt(crate::cmds::Cmd::Undo)), false));
    Ok(json!({ "tiles": a.tiles.len(), "plan": p }))
}

/// The queries that only read the ground: answered as they are, the panel left alone.
    fn read(world: &World, r: &HeightmapReq) -> Option<ActionResult> {
    match r.op.as_str() {
        "sample" => {
        let t = world.resource::<crate::terrain::Terrain>();
        let pts: Vec<Value> = r.at.clone().unwrap_or_default().iter().map(|p| json!(t.height_at(p[0], p[1], 1.0e6))).collect();
        Some(Ok(json!({ "z": pts })))
    }
    "paint" => {
        // per point: the ground's material, the blend of its nearest vertex as the paint brush leaves it, and
            // which square it is (brush and side)
        let t = world.resource::<crate::terrain::Terrain>();
        let pts: Vec<Value> = r
            .at
            .clone()
            .unwrap_or_default()
            .iter()
            .map(|q| {
                let hit = t.patches.iter().filter_map(|p| p.height_at(q[0], q[1], 1.0e6).map(|z| (p, z))).max_by(|a, b| a.1.total_cmp(&b.1));
                hit.and_then(|(p, _)| {
                    let k = (0..p.pos.len()).min_by(|a, b| ((p.pos[*a][0] - q[0]).hypot(p.pos[*a][1] - q[1])).total_cmp(&(p.pos[*b][0] - q[0]).hypot(p.pos[*b][1] - q[1])))?;
                    Some(json!([p.material, p.alpha.get(k).copied().unwrap_or(0.0), format!("{}:{}", p.solid, p.side)]))
                })
                .unwrap_or(Value::Null)
            })
            .collect();
        Some(Ok(json!({ "paint": pts })))
    }
        _ => None,
    }
}

pub fn op(world: &mut World, r: HeightmapReq) -> ActionResult {
    if let Some(res) = read(world, &r) {
        return res;
    }
    if let Some(on) = r.on {
        world.resource_mut::<HeightmapState>().open = on;
    }
    if world.get_resource::<Editor>().is_none() {
        return Ok(state_json(world.resource::<HeightmapState>()));
    }
    world.resource_scope(|world, mut st: Mut<HeightmapState>| st.refresh(world.resource::<Editor>()));
    let st_note = |world: &mut World, e: &String| world.resource_mut::<HeightmapState>().note = Some((e.clone(), true));
    match r.op.as_str() {
        "" | "info" | "show" => {}
        "load" => {
            let path = r.path.clone().ok_or("path")?;
            take_image(&mut world.resource_mut::<HeightmapState>(), path)?;
        }
        "set" => {
            let mut st = world.resource_mut::<HeightmapState>();
            if let Some(code) = &r.preset {
                st.height = HEIGHTS.iter().find(|h| h.0 == code).ok_or("preset: low, mid, high")?.2;
            }
            if let Some(h) = r.height {
                st.height = h.max(16.0);
            }
            if let Some(code) = &r.smooth {
                st.smooth = SMOOTH.iter().position(|s| s.0 == code).ok_or("smooth: none, some, much")?;
            }
            if let Some(Ok(a)) = &st.area {
                let m = a.max_height;
                st.height = st.height.min(m);
            }
        }
        "create" => {
            if let Err(e) = create(world) {
                st_note(world, &e);
                return Err(e);
            }
            world.resource_scope(|world, mut st: Mut<HeightmapState>| st.refresh(world.resource::<Editor>()));
        }
        "export" => {
            let path = r.path.clone().ok_or("path")?;
            let map = world.get_resource::<Editor>().map(|e| e.doc.path.clone());
            let path = export_target(&path, map.as_deref(), r.replace)?;
            let a = match &world.resource::<HeightmapState>().area {
                Some(Ok(a)) => a.clone(),
                Some(Err(e)) => return Err(e.clone()),
                None => return Err("карта не прочитана".into()),
            };
            let (w, h, range) = export(world.resource::<crate::terrain::Terrain>(), &a, &path)?;
            world.resource_mut::<HeightmapState>().note =
                Some((format!("Сохранено: {w} × {h}, белое — {range:.0} единиц над землёй. С этой «высотой гор» картинка вернёт ту же землю.", range = range), false));
            let mut v = state_json(world.resource::<HeightmapState>());
            v["export"] = json!({ "path": path, "w": w, "h": h, "range": range });
            return Ok(v);
        }
        "pick" => {
            let start = world.resource::<Editor>().doc.path.parent().map(Path::to_path_buf);
            pick(r.what.as_deref().unwrap_or("image"), start);
        }
        "pick_result" => {
            let Some(path) = r.path.clone() else { return Ok(state_json(world.resource::<HeightmapState>())) };
            let res = if r.what.as_deref() == Some("export") {
                // the system's save dialog asks before it returns an existing file
                op(world, HeightmapReq { op: "export".into(), path: Some(path), replace: true, ..Default::default() })
            } else {
                take_image(&mut world.resource_mut::<HeightmapState>(), path).map(|_| state_json(world.resource::<HeightmapState>()))
            };
            if let Err(e) = &res {
                st_note(world, e);
            }
            return res;
        }
        o => return Err(format!("unknown op {o}")),
    }
    Ok(state_json(world.resource::<HeightmapState>()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn export_writes_only_a_png_it_may() {
        let d = std::env::temp_dir().join(format!("hm_target_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let map = d.join("castle.vmf");
        std::fs::write(&map, b"map").unwrap();
        assert!(export_target(&map, Some(&map), true).is_err());
        assert!(export_target(&d.join("castle.rhproj"), Some(&map), true).is_err());
        assert!(export_target(&d, Some(&map), true).is_err());
        assert_eq!(export_target(&d.join("h"), Some(&map), false).unwrap(), d.join("h.png"));
        let old = d.join("h.png");
        std::fs::write(&old, b"old").unwrap();
        assert!(export_target(&old, Some(&map), false).unwrap_err().contains("уже есть"));
        assert_eq!(export_target(&old, Some(&map), true).unwrap(), old);
        let _ = std::fs::remove_dir_all(&d);
    }
    use crate::app::newmap::{NewMapReq, Spec, vmf_text};

    fn ramp(w: usize, h: usize) -> Heights {
        Heights { w, h, bits: 16, v: (0..w * h).map(|k| (k % w) as f32 / (w - 1) as f32).collect(), range: None }
    }

    #[test]
    fn saved_picture_knows_its_height() {
        let img = image::ImageBuffer::<image::Luma<u16>, Vec<u16>>::from_raw(2, 2, vec![0, 65535, 0, 65535]).unwrap();
        let mut png = std::io::Cursor::new(Vec::new());
        img.write_to(&mut png, image::ImageFormat::Png).unwrap();
        let tagged = with_text(&png.into_inner(), RANGE_KEY, "731.5").unwrap();
        let p = std::env::temp_dir().join(format!("rh_hm_{}.png", std::process::id()));
        std::fs::write(&p, &tagged).unwrap();
        let h = load(&p).unwrap();
        let _ = std::fs::remove_file(&p);
        assert_eq!(h.range, Some(731.5));
        assert_eq!((h.w, h.bits), (2, 16));
        assert!((h.at(1.0, 0.0) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn bilinear_and_rows() {
        let h = Heights { w: 2, h: 2, bits: 8, v: vec![0.0, 1.0, 0.0, 1.0], range: None };
        assert!((h.at(0.25, 0.5) - 0.25).abs() < 1e-9);
        let h = Heights { w: 2, h: 2, bits: 8, v: vec![1.0, 1.0, 0.0, 0.0], range: None };
        // the top row is north: v = 0
        assert!((h.at(0.5, 0.0) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn ground_follows_the_picture() {
        let spec = Spec::of(&NewMapReq::default()).unwrap();
        let doc = crate::doc::Doc::from_text(PathBuf::from("x.vmf"), vmf_text(&spec).unwrap()).unwrap();
        let f = bounds::find(&doc, &mut InfoCache::default());
        let a = area(&doc, &f).unwrap();
        assert_eq!(a.across(), (8, 8));
        let h = ramp(257, 257);
        let p = plan(&a, &h);
        assert_eq!((p.power, p.nx), (4, 129));
        assert!(p.fits && p.total == 64);
        let g = grid(&a, &p, &h, 1000.0, 0);
        assert_eq!(g[0], 0.0);
        assert_eq!(g[p.nx - 1], 1000.0);
        let mut doc = doc;
        let out = solids(&mut doc, &a, &p, &g).unwrap();
        assert_eq!(out.iter().filter(|s| s.1.is_none()).count(), 64);
        let made: Vec<_> = out.iter().filter_map(|s| s.1.as_ref().map(|t| (s.0, t))).collect();
        assert_eq!(made.len(), 64);
        // every vertex at the ramp's height for its x
        for (id, t) in made {
            for patch in crate::terrain::patches_of(id, t) {
                assert_eq!(patch.power, 4);
                for q in &patch.pos {
                    let want = (q[0] - a.lo[0]) / (a.hi[0] - a.lo[0]) * 1000.0;
                    assert!((q[2] - want).abs() < 0.2, "{q:?} want {want}");
                }
            }
        }
    }

    #[test]
    fn too_many_is_refused() {
        let a = Area { lo: [0.0; 2], hi: [TILE * 8.0; 2], z0: 0.0, z_lo: -64.0, material: String::new(), tiles: vec![0; 64], max_height: 1000.0, others: DISP_LIMIT };
        assert!(!plan(&a, &ramp(16, 16)).fits);
    }
}
