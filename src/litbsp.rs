//! Reader for the parts of a compiled Source BSP (v19–21, as Garry's Mod loads it) that hold light:
//! faces and their lightmaps, displacements, leaf ambient cubes, world lights, static props, the
//! entity text and the sp_*.vhv files in the pak. Lumps packed by bspzip -compress are LZMA.

use std::collections::HashMap;
use std::io::{Cursor, Read, Seek, SeekFrom};
use std::path::Path;

pub const LUMP_ENTITIES: usize = 0;
pub const LUMP_PLANES: usize = 1;
pub const LUMP_TEXDATA: usize = 2;
pub const LUMP_VERTEXES: usize = 3;
pub const LUMP_NODES: usize = 5;
pub const LUMP_TEXINFO: usize = 6;
pub const LUMP_FACES: usize = 7;
pub const LUMP_LIGHTING: usize = 8;
pub const LUMP_LEAFS: usize = 10;
pub const LUMP_EDGES: usize = 12;
pub const LUMP_SURFEDGES: usize = 13;
pub const LUMP_MODELS: usize = 14;
pub const LUMP_WORLDLIGHTS: usize = 15;
pub const LUMP_DISPINFO: usize = 26;
pub const LUMP_DISP_VERTS: usize = 33;
pub const LUMP_GAME: usize = 35;
pub const LUMP_PAKFILE: usize = 40;
pub const LUMP_TEXDATA_STRING_DATA: usize = 43;
pub const LUMP_TEXDATA_STRING_TABLE: usize = 44;
pub const LUMP_LEAF_AMBIENT_INDEX_HDR: usize = 51;
pub const LUMP_LEAF_AMBIENT_INDEX: usize = 52;
pub const LUMP_LIGHTING_HDR: usize = 53;
pub const LUMP_WORLDLIGHTS_HDR: usize = 54;
pub const LUMP_LEAF_AMBIENT_LIGHTING_HDR: usize = 55;
pub const LUMP_LEAF_AMBIENT_LIGHTING: usize = 56;
pub const LUMP_FACES_HDR: usize = 58;
pub const LUMP_MAP_FLAGS: usize = 59;

/// dflagslump_t: vrad baked vertex light of static props for LDR / HDR.
pub const LVLFLAGS_BAKED_STATIC_PROP_LIGHTING_NONHDR: u32 = 0x1;
pub const LVLFLAGS_BAKED_STATIC_PROP_LIGHTING_HDR: u32 = 0x2;

pub const SURF_SKY2D: i32 = 0x2;
pub const SURF_SKY: i32 = 0x4;
pub const SURF_WARP: i32 = 0x8;
pub const SURF_NOLIGHT: i32 = 0x400;
pub const SURF_BUMPLIGHT: i32 = 0x800;
pub const SURF_NODRAW: i32 = 0x80;

fn f32_at(b: &[u8], o: usize) -> f32 {
    f32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}
fn i32_at(b: &[u8], o: usize) -> i32 {
    i32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}
fn u32_at(b: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([b[o], b[o + 1], b[o + 2], b[o + 3]])
}
fn i16_at(b: &[u8], o: usize) -> i16 {
    i16::from_le_bytes([b[o], b[o + 1]])
}
fn u16_at(b: &[u8], o: usize) -> u16 {
    u16::from_le_bytes([b[o], b[o + 1]])
}
fn v3_at(b: &[u8], o: usize) -> [f32; 3] {
    [f32_at(b, o), f32_at(b, o + 4), f32_at(b, o + 8)]
}

/// ColorRGBExp32 to linear light (1.0 = full white of the 0..255 range).
pub fn rgbe(c: &[u8]) -> [f32; 3] {
    let k = 2f32.powi(c[3] as i8 as i32) / 255.0;
    [c[0] as f32 * k, c[1] as f32 * k, c[2] as f32 * k]
}

/// Valve's LZMA lump header: "LZMA", actual size, lzma size, 5 property bytes, then the raw stream.
fn unlzma(b: &[u8]) -> Result<Vec<u8>, String> {
    if b.len() < 17 || &b[0..4] != b"LZMA" {
        return Err("compressed lump without LZMA header".into());
    }
    let actual = u32_at(b, 4) as u64;
    let mut hdr = Vec::with_capacity(13 + b.len());
    hdr.extend_from_slice(&b[12..17]);
    hdr.extend_from_slice(&actual.to_le_bytes());
    hdr.extend_from_slice(&b[17..]);
    let mut out = Vec::with_capacity(actual as usize);
    lzma_rs::lzma_decompress(&mut std::io::Cursor::new(hdr), &mut out).map_err(|e| format!("lzma: {e}"))?;
    Ok(out)
}

#[derive(Clone, Copy, Debug)]
pub struct Plane {
    pub n: [f32; 3],
    pub d: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct TexInfo {
    /// texels per world unit, xyz + offset
    pub tex: [[f32; 4]; 2],
    /// luxels per world unit, xyz + offset
    pub lm: [[f32; 4]; 2],
    pub flags: i32,
    pub texdata: i32,
}

#[derive(Clone, Copy, Debug)]
pub struct Face {
    pub plane: u16,
    pub side: u8,
    pub first_edge: i32,
    pub num_edges: i16,
    pub texinfo: i16,
    pub disp: i16,
    pub styles: [u8; 4],
    pub light_ofs: i32,
    pub lm_mins: [i32; 2],
    pub lm_size: [i32; 2],
    pub orig_face: i32,
}

#[derive(Clone, Copy, Debug)]
pub struct DispInfo {
    pub start: [f32; 3],
    pub vert_start: i32,
    pub power: i32,
    pub map_face: u16,
}

#[derive(Clone, Copy, Debug)]
pub struct DispVert {
    pub vec: [f32; 3],
    pub dist: f32,
    pub alpha: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Model {
    pub mins: [f32; 3],
    pub maxs: [f32; 3],
    pub origin: [f32; 3],
    pub head_node: i32,
    pub first_face: i32,
    pub num_faces: i32,
}

#[derive(Clone, Copy, Debug)]
pub struct Node {
    pub plane: i32,
    pub children: [i32; 2],
}

#[derive(Clone, Copy, Debug)]
pub struct Leaf {
    pub contents: i32,
    pub cluster: i16,
    pub mins: [i16; 3],
    pub maxs: [i16; 3],
}

#[derive(Clone, Copy, Debug)]
pub struct AmbientSample {
    pub cube: [[f32; 3]; 6],
    /// position in the leaf box, 0..255 per axis
    pub pos: [u8; 3],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LightType {
    Surface,
    Point,
    Spot,
    Sky,
    QuakeLight,
    SkyAmbient,
    Other(i32),
}

#[derive(Clone, Copy, Debug)]
pub struct WorldLight {
    pub origin: [f32; 3],
    /// linear, already scaled by vrad so that 1/(c + l·d + q·d²) applies directly
    pub intensity: [f32; 3],
    pub normal: [f32; 3],
    pub cluster: i32,
    pub kind: LightType,
    pub style: i32,
    pub stopdot: f32,
    pub stopdot2: f32,
    pub exponent: f32,
    pub radius: f32,
    pub constant: f32,
    pub linear: f32,
    pub quadratic: f32,
    pub flags: i32,
}

#[derive(Clone, Debug)]
pub struct StaticProp {
    pub model: String,
    pub origin: [f32; 3],
    pub angles: [f32; 3],
    pub skin: i32,
    pub flags: u8,
    pub lighting_origin: [f32; 3],
}

pub type Kv = Vec<(String, String)>;

pub fn kv_get<'a>(e: &'a Kv, k: &str) -> Option<&'a str> {
    e.iter().find(|(a, _)| a.eq_ignore_ascii_case(k)).map(|(_, v)| v.as_str())
}

/// Lighting data of one set (LDR or HDR).
pub struct LightSet {
    pub faces: Vec<Face>,
    pub lighting: Vec<u8>,
    pub worldlights: Vec<WorldLight>,
    pub leaf_ambient_index: Vec<(u16, u16)>,
    pub ambient: Vec<AmbientSample>,
}

pub struct Bsp {
    pub version: i32,
    pub map_revision: i32,
    pub flags: u32,
    pub planes: Vec<Plane>,
    pub texinfo: Vec<TexInfo>,
    /// material name per texdata
    pub texdata: Vec<String>,
    pub verts: Vec<[f32; 3]>,
    pub edges: Vec<[u16; 2]>,
    pub surfedges: Vec<i32>,
    pub disps: Vec<DispInfo>,
    pub disp_verts: Vec<DispVert>,
    pub models: Vec<Model>,
    pub nodes: Vec<Node>,
    pub leafs: Vec<Leaf>,
    pub ldr: Option<LightSet>,
    pub hdr: Option<LightSet>,
    pub entities: Vec<Kv>,
    pub static_props: Vec<StaticProp>,
    /// sp_N.vhv / sp_hdr_N.vhv files of the pak, by lower-case name
    pub vhv: HashMap<String, Vec<u8>>,
}

struct Raw<'a> {
    data: &'a [u8],
}

impl<'a> Raw<'a> {
    fn dir(&self, i: usize) -> (usize, usize, i32, u32) {
        let o = 8 + i * 16;
        (i32_at(self.data, o) as usize, i32_at(self.data, o + 4) as usize, i32_at(self.data, o + 8), u32_at(self.data, o + 12))
    }

    fn lump(&self, i: usize) -> Result<Vec<u8>, String> {
        let (off, len, _, fourcc) = self.dir(i);
        if len == 0 {
            return Ok(Vec::new());
        }
        let b = self.data.get(off..off.saturating_add(len)).ok_or_else(|| format!("lump {i} out of file"))?;
        if fourcc != 0 { unlzma(b) } else { Ok(b.to_vec()) }
    }

    fn version(&self, i: usize) -> i32 {
        self.dir(i).2
    }
}

fn recs<T>(b: &[u8], size: usize, f: impl Fn(&[u8]) -> T) -> Vec<T> {
    b.chunks_exact(size).map(f).collect()
}

fn read_faces(b: &[u8]) -> Vec<Face> {
    recs(b, 56, |r| Face {
        plane: u16_at(r, 0),
        side: r[2],
        first_edge: i32_at(r, 4),
        num_edges: i16_at(r, 8),
        texinfo: i16_at(r, 10),
        disp: i16_at(r, 12),
        styles: [r[16], r[17], r[18], r[19]],
        light_ofs: i32_at(r, 20),
        lm_mins: [i32_at(r, 28), i32_at(r, 32)],
        lm_size: [i32_at(r, 36), i32_at(r, 40)],
        orig_face: i32_at(r, 44),
    })
}

fn read_worldlights(b: &[u8], version: i32) -> Vec<WorldLight> {
    // version 1 (CS:GO-era) adds shadow_cast_offset after the normal
    let (size, extra) = if version >= 1 { (100, 12) } else { (88, 0) };
    recs(b, size, |r| {
        let o = 36 + extra;
        let kind = match i32_at(r, o + 4) {
            0 => LightType::Surface,
            1 => LightType::Point,
            2 => LightType::Spot,
            3 => LightType::Sky,
            4 => LightType::QuakeLight,
            5 => LightType::SkyAmbient,
            k => LightType::Other(k),
        };
        WorldLight {
            origin: v3_at(r, 0),
            intensity: v3_at(r, 12),
            normal: v3_at(r, 24),
            cluster: i32_at(r, o),
            kind,
            style: i32_at(r, o + 8),
            stopdot: f32_at(r, o + 12),
            stopdot2: f32_at(r, o + 16),
            exponent: f32_at(r, o + 20),
            radius: f32_at(r, o + 24),
            constant: f32_at(r, o + 28),
            linear: f32_at(r, o + 32),
            quadratic: f32_at(r, o + 36),
            flags: i32_at(r, o + 40),
        }
    })
}

fn read_ambient(b: &[u8]) -> Vec<AmbientSample> {
    recs(b, 28, |r| {
        let mut cube = [[0.0; 3]; 6];
        for (k, c) in cube.iter_mut().enumerate() {
            // ambient cubes keep c·2^e in worldlight units; only lightmap luxels carry the extra /255
            let v = rgbe(&r[k * 4..k * 4 + 4]);
            *c = [v[0] * 255.0, v[1] * 255.0, v[2] * 255.0];
        }
        AmbientSample { cube, pos: [r[24], r[25], r[26]] }
    })
}

/// Quoted-pair entity text: { "k" "v" ... } blocks.
pub fn parse_entities(text: &str) -> Vec<Kv> {
    let mut out = Vec::new();
    let mut cur: Option<Kv> = None;
    let mut pending: Option<String> = None;
    let mut it = text.char_indices().peekable();
    while let Some((_, c)) = it.next() {
        match c {
            '{' => cur = Some(Vec::new()),
            '}' => {
                if let Some(e) = cur.take() {
                    out.push(e);
                }
                pending = None;
            }
            '"' => {
                let mut s = String::new();
                for (_, c2) in it.by_ref() {
                    if c2 == '"' {
                        break;
                    }
                    s.push(c2);
                }
                match pending.take() {
                    None => pending = Some(s),
                    Some(k) => {
                        if let Some(e) = cur.as_mut() {
                            e.push((k, s));
                        }
                    }
                }
            }
            _ => {}
        }
    }
    out
}

fn read_static_props(raw: &Raw, out: &mut Vec<StaticProp>) -> Result<(), String> {
    let (off, len, _, _) = raw.dir(LUMP_GAME);
    if len < 4 {
        return Ok(());
    }
    let d = raw.data;
    let n = i32_at(d, off) as usize;
    for k in 0..n {
        let o = off + 4 + k * 16;
        let id = u32_at(d, o);
        let flags = u16_at(d, o + 4);
        let version = u16_at(d, o + 6) as i32;
        let fo = i32_at(d, o + 8) as usize;
        let fl = i32_at(d, o + 12) as usize;
        if id != u32::from_be_bytes(*b"sprp") {
            continue;
        }
        let b = d.get(fo..fo + fl).ok_or("sprp out of file")?;
        let b = if flags & 1 != 0 { unlzma(b)? } else { b.to_vec() };
        let nd = i32_at(&b, 0) as usize;
        let mut names = Vec::with_capacity(nd);
        for j in 0..nd {
            let s = &b[4 + j * 128..4 + (j + 1) * 128];
            let end = s.iter().position(|&c| c == 0).unwrap_or(128);
            names.push(String::from_utf8_lossy(&s[..end]).replace('\\', "/").to_ascii_lowercase());
        }
        let mut p = 4 + nd * 128;
        let nl = i32_at(&b, p) as usize;
        p += 4 + nl * 2;
        let np = i32_at(&b, p) as usize;
        p += 4;
        if np == 0 {
            return Ok(());
        }
        let stride = (b.len() - p) / np;
        if stride < 56 {
            return Err(format!("sprp v{version}: {stride} bytes per prop"));
        }
        for j in 0..np {
            let r = &b[p + j * stride..p + (j + 1) * stride];
            let ti = u16_at(r, 24) as usize;
            out.push(StaticProp {
                model: names.get(ti).cloned().unwrap_or_default(),
                origin: v3_at(r, 0),
                angles: v3_at(r, 12),
                skin: i32_at(r, 32),
                flags: r[31],
                lighting_origin: v3_at(r, 44),
            });
        }
    }
    Ok(())
}

/// Minimal zip reader for the pak lump: central directory, stored and LZMA (method 14) entries.
fn read_pak_vhv(file: &mut (impl Read + Seek), base: usize, len: usize) -> Result<HashMap<String, Vec<u8>>, String> {
    let mut out = HashMap::new();
    if len < 22 {
        return Ok(out);
    }
    let mut read = |off: usize, n: usize| -> Result<Vec<u8>, String> {
        if off > len || n > len - off {
            return Err("pak: range outside archive".into());
        }
        let pos = base.checked_add(off).ok_or("pak: offset overflow")?;
        file.seek(SeekFrom::Start(pos as u64)).map_err(|e| e.to_string())?;
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(n).map_err(|e| e.to_string())?;
        bytes.resize(n, 0);
        file.read_exact(&mut bytes).map_err(|e| e.to_string())?;
        Ok(bytes)
    };
    let tail = read(len.saturating_sub(65_557), len.min(65_557))?;
    let eocd = (0..=tail.len() - 22).rev().find(|&i| u32_at(&tail, i) == 0x0605_4b50).ok_or("pak: no end record")?;
    let count = u16_at(&tail, eocd + 10) as usize;
    let start = u32_at(&tail, eocd + 16) as usize;
    let dir = read(start, u32_at(&tail, eocd + 12) as usize)?;
    let pak = dir.as_slice();
    let mut p = 0;
    for _ in 0..count {
        if p + 46 > pak.len() || u32_at(pak, p) != 0x0201_4b50 {
            return Err("pak: bad central directory".into());
        }
        let method = u16_at(pak, p + 10);
        let csize = u32_at(pak, p + 20) as usize;
        let usize_ = u32_at(pak, p + 24) as usize;
        let nlen = u16_at(pak, p + 28) as usize;
        let xlen = u16_at(pak, p + 30) as usize;
        let clen = u16_at(pak, p + 32) as usize;
        let local = u32_at(pak, p + 42) as usize;
        let name = String::from_utf8_lossy(pak.get(p + 46..p + 46 + nlen).ok_or("pak: bad name")?).to_ascii_lowercase().replace('\\', "/");
        p += 46 + nlen + xlen + clen;
        if !(name.starts_with("sp_") && name.ends_with(".vhv")) {
            continue;
        }
        let header = read(local, 30)?;
        let lnl = u16_at(&header, 26) as usize;
        let lxl = u16_at(&header, 28) as usize;
        let data = read(local + 30 + lnl + lxl, csize)?;
        let body = match method {
            0 => data,
            14 => {
                // zip LZMA: version (2), props size (2), props (5), stream
                if data.len() < 9 {
                    return Err(format!("{name}: short LZMA header"));
                }
                let mut hdr = Vec::with_capacity(13 + data.len());
                hdr.extend_from_slice(&data[4..9]);
                hdr.extend_from_slice(&(usize_ as u64).to_le_bytes());
                hdr.extend_from_slice(&data[9..]);
                let mut v = Vec::with_capacity(usize_);
                lzma_rs::lzma_decompress(&mut std::io::Cursor::new(hdr), &mut v).map_err(|e| format!("{name}: {e}"))?;
                v
            }
            m => return Err(format!("{name}: zip method {m}")),
        };
        out.insert(name, body);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vertex_lighting_uses_archive_relative_offsets() {
        let name = b"sp_42.vhv";
        let mut pak = vec![0u8; 30];
        pak[..4].copy_from_slice(b"PK\x03\x04");
        pak[26..28].copy_from_slice(&(name.len() as u16).to_le_bytes());
        pak.extend_from_slice(name);
        pak.extend_from_slice(b"light");
        let start = pak.len();
        pak.resize(start + 46, 0);
        pak[start..start + 4].copy_from_slice(b"PK\x01\x02");
        pak[start + 20..start + 24].copy_from_slice(&5u32.to_le_bytes());
        pak[start + 28..start + 30].copy_from_slice(&(name.len() as u16).to_le_bytes());
        pak.extend_from_slice(name);
        let end = pak.len();
        pak.resize(end + 22, 0);
        pak[end..end + 4].copy_from_slice(b"PK\x05\x06");
        pak[end + 10..end + 12].copy_from_slice(&1u16.to_le_bytes());
        pak[end + 12..end + 16].copy_from_slice(&((end - start) as u32).to_le_bytes());
        pak[end + 16..end + 20].copy_from_slice(&(start as u32).to_le_bytes());
        let mut file = vec![0; 1036];
        file.extend_from_slice(&pak);
        let mut cur = Cursor::new(file);
        assert_eq!(read_pak_vhv(&mut cur, 1036, pak.len()).unwrap()["sp_42.vhv"], b"light");
        assert!(read_pak_vhv(&mut cur, 1036, pak.len() - 1).is_err());
    }
}

impl Bsp {
    pub fn open(path: &Path) -> Result<Bsp, String> {
        let err = |e: std::io::Error| format!("{}: {e}", path.display());
        let mut file = std::io::BufReader::with_capacity(128 * 1024, std::fs::File::open(path).map_err(err)?);
        let len = file.get_ref().metadata().map_err(err)?.len() as usize;
        let mut data = vec![0; 1036];
        file.read_exact(&mut data).map_err(err)?;
        if &data[..4] != b"VBSP" {
            return Err("not a VBSP file".into());
        }
        // Keep absolute offsets for game lumps. When the archive is last, leave it on disk.
        let raw = Raw { data: &data };
        let (po, pl, _, _) = raw.dir(LUMP_PAKFILE);
        if pl > 0 && po.checked_add(pl).is_none_or(|end| end > len) {
            return Err("pak out of file".into());
        }
        let last = pl > 0 && po >= data.len() && (0..64).filter(|i| *i != LUMP_PAKFILE).all(|i| {
            let (o, n, _, _) = raw.dir(i);
            n == 0 || o.checked_add(n).is_some_and(|end| end <= po)
        });
        data.resize(if last { po } else { len }, 0);
        file.read_exact(&mut data[1036..]).map_err(err)?;
        if last { Self::parse_with_pak(&data, &mut file) } else { Self::parse(&data) }
    }

    pub fn parse(data: &[u8]) -> Result<Bsp, String> {
        Self::parse_with_pak(data, &mut Cursor::new(data))
    }

    fn parse_with_pak(data: &[u8], file: &mut (impl Read + Seek)) -> Result<Bsp, String> {
        if data.len() < 1036 || &data[0..4] != b"VBSP" {
            return Err("not a VBSP file".into());
        }
        let raw = Raw { data };
        let version = i32_at(data, 4);
        if !(19..=21).contains(&version) {
            return Err(format!("BSP version {version}"));
        }
        let map_revision = i32_at(data, 8 + 64 * 16);
        let flags = raw.lump(LUMP_MAP_FLAGS)?.get(0..4).map(|b| u32_at(b, 0)).unwrap_or(0);
        let planes = recs(&raw.lump(LUMP_PLANES)?, 20, |r| Plane { n: v3_at(r, 0), d: f32_at(r, 12) });
        let texinfo = recs(&raw.lump(LUMP_TEXINFO)?, 72, |r| {
            let row = |o: usize| [f32_at(r, o), f32_at(r, o + 4), f32_at(r, o + 8), f32_at(r, o + 12)];
            TexInfo { tex: [row(0), row(16)], lm: [row(32), row(48)], flags: i32_at(r, 64), texdata: i32_at(r, 68) }
        });
        let sdata = raw.lump(LUMP_TEXDATA_STRING_DATA)?;
        let stab: Vec<i32> = recs(&raw.lump(LUMP_TEXDATA_STRING_TABLE)?, 4, |r| i32_at(r, 0));
        let texdata = recs(&raw.lump(LUMP_TEXDATA)?, 32, |r| {
            let si = i32_at(r, 12) as usize;
            let o = stab.get(si).copied().unwrap_or(0).max(0) as usize;
            let end = sdata[o.min(sdata.len())..].iter().position(|&c| c == 0).map(|e| o + e).unwrap_or(sdata.len());
            String::from_utf8_lossy(&sdata[o.min(end)..end]).replace('\\', "/").to_ascii_lowercase()
        });
        let verts = recs(&raw.lump(LUMP_VERTEXES)?, 12, |r| v3_at(r, 0));
        let edges = recs(&raw.lump(LUMP_EDGES)?, 4, |r| [u16_at(r, 0), u16_at(r, 2)]);
        let surfedges = recs(&raw.lump(LUMP_SURFEDGES)?, 4, |r| i32_at(r, 0));
        let disps = recs(&raw.lump(LUMP_DISPINFO)?, 176, |r| DispInfo {
            start: v3_at(r, 0),
            vert_start: i32_at(r, 12),
            power: i32_at(r, 20),
            map_face: u16_at(r, 36),
        });
        let disp_verts = recs(&raw.lump(LUMP_DISP_VERTS)?, 20, |r| DispVert { vec: v3_at(r, 0), dist: f32_at(r, 12), alpha: f32_at(r, 16) });
        let models = recs(&raw.lump(LUMP_MODELS)?, 48, |r| Model {
            mins: v3_at(r, 0),
            maxs: v3_at(r, 12),
            origin: v3_at(r, 24),
            head_node: i32_at(r, 36),
            first_face: i32_at(r, 40),
            num_faces: i32_at(r, 44),
        });
        let nodes = recs(&raw.lump(LUMP_NODES)?, 32, |r| Node { plane: i32_at(r, 0), children: [i32_at(r, 4), i32_at(r, 8)] });
        let leaf_size = if raw.version(LUMP_LEAFS) == 0 { 56 } else { 32 };
        let leafs = recs(&raw.lump(LUMP_LEAFS)?, leaf_size, |r| Leaf {
            contents: i32_at(r, 0),
            cluster: i16_at(r, 4),
            mins: [i16_at(r, 8), i16_at(r, 10), i16_at(r, 12)],
            maxs: [i16_at(r, 14), i16_at(r, 16), i16_at(r, 18)],
        });
        let set = |faces: usize, light: usize, wl: usize, idx: usize, amb: usize| -> Result<Option<LightSet>, String> {
            let lighting = raw.lump(light)?;
            let f = raw.lump(faces)?;
            if lighting.is_empty() || f.is_empty() {
                return Ok(None);
            }
            Ok(Some(LightSet {
                faces: read_faces(&f),
                lighting,
                worldlights: read_worldlights(&raw.lump(wl)?, raw.version(wl)),
                leaf_ambient_index: recs(&raw.lump(idx)?, 4, |r| (u16_at(r, 0), u16_at(r, 2))),
                ambient: read_ambient(&raw.lump(amb)?),
            }))
        };
        let ldr = set(LUMP_FACES, LUMP_LIGHTING, LUMP_WORLDLIGHTS, LUMP_LEAF_AMBIENT_INDEX, LUMP_LEAF_AMBIENT_LIGHTING)?;
        let hdr = set(LUMP_FACES_HDR, LUMP_LIGHTING_HDR, LUMP_WORLDLIGHTS_HDR, LUMP_LEAF_AMBIENT_INDEX_HDR, LUMP_LEAF_AMBIENT_LIGHTING_HDR)?;
        let ent_text = raw.lump(LUMP_ENTITIES)?;
        let entities = parse_entities(&String::from_utf8_lossy(&ent_text));
        let mut static_props = Vec::new();
        read_static_props(&raw, &mut static_props)?;
        let (po, pl, _, _) = raw.dir(LUMP_PAKFILE);
        let vhv = read_pak_vhv(file, po, pl)?;
        Ok(Bsp {
            version,
            map_revision,
            flags,
            planes,
            texinfo,
            texdata,
            verts,
            edges,
            surfedges,
            disps,
            disp_verts,
            models,
            nodes,
            leafs,
            ldr,
            hdr,
            entities,
            static_props,
            vhv,
        })
    }

    /// Corner positions of a face, in edge order.
    pub fn face_verts(&self, f: &Face) -> Vec<[f32; 3]> {
        (0..f.num_edges.max(0) as i32)
            .filter_map(|k| {
                let se = *self.surfedges.get((f.first_edge + k) as usize)?;
                let e = self.edges.get(se.unsigned_abs() as usize)?;
                let vi = if se >= 0 { e[0] } else { e[1] };
                self.verts.get(vi as usize).copied()
            })
            .collect()
    }

    pub fn material(&self, f: &Face) -> &str {
        self.texinfo
            .get(f.texinfo as usize)
            .and_then(|t| self.texdata.get(t.texdata as usize))
            .map(|s| s.as_str())
            .unwrap_or("")
    }

    /// Leaf index holding a point (model 0 tree).
    pub fn leaf_at(&self, p: [f32; 3]) -> usize {
        let mut n = self.models.first().map(|m| m.head_node).unwrap_or(0);
        let mut guard = 0;
        while n >= 0 && guard < 4096 {
            guard += 1;
            let Some(node) = self.nodes.get(n as usize) else { return 0 };
            let pl = self.planes[node.plane as usize];
            let d = pl.n[0] * p[0] + pl.n[1] * p[1] + pl.n[2] * p[2] - pl.d;
            n = if d >= 0.0 { node.children[0] } else { node.children[1] };
        }
        (-1 - n).max(0) as usize
    }

    /// The light set the game uses: LDR unless only HDR was baked.
    pub fn set(&self, hdr: bool) -> Option<&LightSet> {
        if hdr { self.hdr.as_ref().or(self.ldr.as_ref()) } else { self.ldr.as_ref().or(self.hdr.as_ref()) }
    }

    /// Engine Mod_LeafAmbientColorAtPos: the leaf's samples weighted by 1 / (dist² + 1).
    pub fn ambient_cube(&self, set: &LightSet, p: [f32; 3]) -> Option<[[f32; 3]; 6]> {
        let li = self.leaf_at(p);
        let leaf = self.leafs.get(li)?;
        let (n, first) = *set.leaf_ambient_index.get(li)?;
        if n == 0 {
            return None;
        }
        let mut cube = [[0.0f32; 3]; 6];
        let mut total = 0.0f32;
        for s in set.ambient.get(first as usize..first as usize + n as usize)? {
            let mut q = [0.0f32; 3];
            for k in 0..3 {
                let lo = leaf.mins[k] as f32;
                let hi = leaf.maxs[k] as f32;
                q[k] = lo + (hi - lo) * s.pos[k] as f32 / 255.0;
            }
            let d2 = (q[0] - p[0]).powi(2) + (q[1] - p[1]).powi(2) + (q[2] - p[2]).powi(2);
            let w = 1.0 / (d2 + 1.0);
            total += w;
            for (c, sc) in cube.iter_mut().zip(s.cube.iter()) {
                for k in 0..3 {
                    c[k] += w * sc[k];
                }
            }
        }
        if total > 0.0 {
            for c in cube.iter_mut() {
                for v in c.iter_mut() {
                    *v /= total;
                }
            }
        }
        Some(cube)
    }

    /// Luxel colour (linear) of style 0 of a face; bump faces keep the flat lightmap first.
    pub fn luxel(&self, set: &LightSet, f: &Face, s: i32, t: i32) -> Option<[f32; 3]> {
        if f.light_ofs < 0 {
            return None;
        }
        let w = f.lm_size[0] + 1;
        let h = f.lm_size[1] + 1;
        let s = s.clamp(0, w - 1);
        let t = t.clamp(0, h - 1);
        let o = f.light_ofs as usize + ((t * w + s) as usize) * 4;
        set.lighting.get(o..o + 4).map(rgbe)
    }
}

/// Engine LightIntensityAndDirectionAtPoint without the occlusion trace: the share of a world light that
/// reaches a point, and the unit vector toward the light.
pub fn light_at(l: &WorldLight, p: [f32; 3]) -> Option<(f32, [f32; 3])> {
    match l.kind {
        LightType::Sky => Some((1.0, [-l.normal[0], -l.normal[1], -l.normal[2]])),
        LightType::Point | LightType::Spot | LightType::Surface => {
            let d = [l.origin[0] - p[0], l.origin[1] - p[1], l.origin[2] - p[2]];
            let dist2 = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
            let dist = dist2.sqrt().max(1e-3);
            if l.radius > 0.0 && dist > l.radius {
                return None;
            }
            let dir = [d[0] / dist, d[1] / dist, d[2] / dist];
            let mut ratio = match l.kind {
                LightType::Surface => {
                    let dot = -(dir[0] * l.normal[0] + dir[1] * l.normal[1] + dir[2] * l.normal[2]);
                    if dot <= 0.0 {
                        return None;
                    }
                    dot / dist2.max(1.0)
                }
                _ => 1.0 / (l.constant + l.linear * dist + l.quadratic * dist2).max(1e-6),
            };
            if l.kind == LightType::Spot {
                let dot = -(dir[0] * l.normal[0] + dir[1] * l.normal[1] + dir[2] * l.normal[2]);
                if dot <= l.stopdot2 {
                    return None;
                }
                if dot < l.stopdot {
                    // between the inner and outer cone
                    let mut f = (dot - l.stopdot2) / (l.stopdot - l.stopdot2);
                    if l.exponent != 0.0 && l.exponent != 1.0 {
                        f = f.powf(l.exponent);
                    }
                    ratio *= f;
                }
            }
            Some((ratio, dir))
        }
        _ => None,
    }
}
