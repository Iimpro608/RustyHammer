//! Lump sizes and the few records the limits panel needs from a compiled BSP (version 20).
//! A compressed lump (LZMA, bspzip -compress) reports its real size in the header's fourCC
//! field, so counts stay right; the game lumps and the entity text of such a lump are skipped.

use std::collections::HashMap;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

pub const HEADER_LUMPS: usize = 64;

#[derive(Clone, Copy, Debug, Default)]
pub struct Lump {
    pub off: usize,
    pub len: usize,
    pub ver: i32,
    /// Uncompressed size of an LZMA lump, 0 for a plain one.
    pub raw_len: usize,
}

impl Lump {
    pub fn size(&self) -> usize {
        if self.raw_len > 0 { self.raw_len } else { self.len }
    }
    pub fn plain(&self) -> bool {
        self.raw_len == 0
    }
}

pub struct Bsp {
    pub data: Vec<u8>,
    pub lumps: [Lump; HEADER_LUMPS],
    // Game sub-lumps use absolute file offsets, even when only selected lumps are in memory.
    game_offset: usize,
}

fn i32_at(b: &[u8], o: usize) -> Option<i32> {
    b.get(o..o + 4).map(|s| i32::from_le_bytes(s.try_into().unwrap()))
}

fn u16_at(b: &[u8], o: usize) -> Option<u16> {
    b.get(o..o + 2).map(|s| u16::from_le_bytes(s.try_into().unwrap()))
}

fn f32_at(b: &[u8], o: usize) -> Option<f32> {
    b.get(o..o + 4).map(|s| f32::from_le_bytes(s.try_into().unwrap()))
}

/// One static prop record read from the `sprp` game lump.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StaticProp {
    pub model: usize,
    pub origin: [f32; 3],
    /// Uniform scale stored in `sprp` v11 (stride 80, final float of the record).
    pub scale: Option<f32>,
}

/// What a static or detail prop lump holds: model names and how many props use each.
#[derive(Clone, Debug, Default)]
pub struct PropLump {
    pub names: Vec<String>,
    pub per_model: Vec<usize>,
    pub count: usize,
    pub version: i32,
    pub stride: usize,
    pub props: Vec<StaticProp>,
}

impl Bsp {
    pub fn read(path: &Path) -> Result<Bsp, String> {
        let data = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Bsp::parse(data)
    }

    pub fn parse(data: Vec<u8>) -> Result<Bsp, String> {
        let lumps = Self::header(&data, data.len())?;
        Ok(Bsp { data, game_offset: lumps[35].off, lumps })
    }

    fn header(data: &[u8], file_len: usize) -> Result<[Lump; HEADER_LUMPS], String> {
        if data.len() < 8 + 16 * HEADER_LUMPS || &data[0..4] != b"VBSP" {
            return Err("не файл BSP".into());
        }
        let mut lumps = [Lump::default(); HEADER_LUMPS];
        for (i, l) in lumps.iter_mut().enumerate() {
            let o = 8 + 16 * i;
            let off = i32_at(&data, o).unwrap_or(0).max(0) as usize;
            let len = i32_at(&data, o + 4).unwrap_or(0).max(0) as usize;
            let ver = i32_at(&data, o + 8).unwrap_or(0);
            let raw = i32_at(&data, o + 12).unwrap_or(0).max(0) as usize;
            // a lump past the end of the file reads as empty
            let (off, len) = if off.checked_add(len).is_some_and(|e| e <= file_len) { (off, len) } else { (0, 0) };
            *l = Lump { off, len, ver, raw_len: raw };
        }
        Ok(lumps)
    }

    /// The limits window needs sizes from the header, entities, model bounds and prop counts.
    /// Packed textures and models alone can be gigabytes.
    pub fn read_limits(path: &Path, sizes_only: bool) -> Result<Bsp, String> {
        let err = |e: std::io::Error| format!("{}: {e}", path.display());
        let mut file = std::fs::File::open(path).map_err(err)?;
        let len = file.metadata().map_err(err)?.len() as usize;
        Self::summary(&mut file, len, sizes_only)
    }

    fn summary(file: &mut (impl Read + Seek), len: usize, sizes_only: bool) -> Result<Bsp, String> {
        let mut header = [0; 8 + 16 * HEADER_LUMPS];
        file.read_exact(&mut header).map_err(|_| "не файл BSP")?;
        let mut lumps = Self::header(&header, len)?;
        let game_offset = lumps[35].off;
        let mut data = Vec::new();
        for (i, lump) in lumps.iter_mut().enumerate() {
            let off = lump.off;
            lump.off = usize::MAX;
            if sizes_only || !matches!(i, 0 | 14 | 35) || !lump.plain() || lump.len == 0 {
                continue;
            }
            file.seek(SeekFrom::Start(off as u64)).map_err(|e| e.to_string())?;
            lump.off = data.len();
            data.try_reserve_exact(lump.len).map_err(|e| e.to_string())?;
            data.resize(lump.off + lump.len, 0);
            file.read_exact(&mut data[lump.off..]).map_err(|e| e.to_string())?;
        }
        Ok(Bsp { data, lumps, game_offset })
    }

    pub fn bytes(&self, i: usize) -> &[u8] {
        let l = self.lumps[i];
        self.data.get(l.off..l.off.saturating_add(l.len)).unwrap_or_default()
    }

    /// Records in a lump of fixed-size records.
    pub fn count(&self, i: usize, stride: usize) -> usize {
        self.lumps[i].size() / stride
    }

    pub fn leaf_count(&self) -> usize {
        // leaf version 0 carries the ambient cube inline
        let stride = if self.lumps[10].ver == 0 { 56 } else { 32 };
        self.count(10, stride)
    }

    /// Boxes of the water brushes no leaf of water holds: the compilers found them outside the sealed map (under its
    /// floor, past its walls), so the game makes no water there and nothing floats in it. None: lumps it cannot read.
    pub fn dry_water(&self) -> Option<Vec<([f32; 3], [f32; 3])>> {
        const WATER: i32 = 0x20;
        if ![1, 10, 17, 18, 19].iter().all(|&i| self.lumps[i].plain()) {
            return None;
        }
        // leaf versions 0 (ambient cube inline) and 1; leaf brushes are u16, so no brush past 65535 is ever held
        let stride = match self.lumps[10].ver {
            0 => 56,
            1 => 32,
            _ => return None,
        };
        let (leaves, held, brushes, sides, planes) = (self.bytes(10), self.bytes(17), self.bytes(18), self.bytes(19), self.bytes(1));
        // a lump cut short by the file's end reads as empty: then nothing is known, not «all of it dry»
        if [leaves, held, brushes, sides, planes].iter().any(|l| l.is_empty()) || leaves.len() % stride != 0 || held.len() % 2 != 0 || brushes.len() % 12 != 0 || sides.len() % 8 != 0 || planes.len() % 20 != 0 || brushes.len() / 12 > 1 << 16 {
            return None;
        }
        let mut wet = std::collections::HashSet::new();
        for o in (0..leaves.len() / stride).map(|k| k * stride) {
            if i32_at(leaves, o)? & WATER == 0 {
                continue;
            }
            let (first, n) = (u16_at(leaves, o + 24)? as usize, u16_at(leaves, o + 26)? as usize);
            for k in first..first + n {
                wet.insert(u16_at(held, k * 2)? as usize);
            }
        }
        let mut out = Vec::new();
        for b in 0..brushes.len() / 12 {
            let o = b * 12;
            if i32_at(brushes, o + 8)? & WATER == 0 || wet.contains(&b) {
                continue;
            }
            let (first, n) = (usize::try_from(i32_at(brushes, o)?).ok()?, usize::try_from(i32_at(brushes, o + 4)?).ok()?);
            let (mut lo, mut hi) = ([f32::MIN; 3], [f32::MAX; 3]);
            for s in first..first + n {
                let p = u16_at(sides, s * 8)? as usize * 20;
                let (nrm, d) = ([f32_at(planes, p)?, f32_at(planes, p + 4)?, f32_at(planes, p + 8)?], f32_at(planes, p + 12)?);
                // the compilers add every axial bevel, written exactly: those six bound the brush
                for ax in 0..3 {
                    let axial = (0..3).all(|o| o == ax || nrm[o] == 0.0);
                    if axial && nrm[ax] == 1.0 {
                        hi[ax] = hi[ax].min(d);
                    } else if axial && nrm[ax] == -1.0 {
                        lo[ax] = lo[ax].max(-d);
                    }
                }
            }
            if (0..3).all(|ax| lo[ax] > f32::MIN && hi[ax] < f32::MAX && lo[ax].is_finite() && hi[ax].is_finite() && lo[ax] <= hi[ax]) {
                out.push((lo, hi));
            }
        }
        Some(out)
    }

    pub fn entity_text(&self) -> Option<String> {
        self.lumps[0].plain().then(|| String::from_utf8_lossy(self.bytes(0)).into_owned())
    }

    /// Entity count and classes, from the entity lump.
    pub fn entities(&self) -> Option<(usize, HashMap<String, usize>)> {
        let text = self.entity_text()?;
        let mut n = 0;
        let mut classes: HashMap<String, usize> = HashMap::new();
        for block in text.split('{').skip(1) {
            n += 1;
            let block = block.split('}').next().unwrap_or("");
            if let Some(i) = block.find("\"classname\"") {
                let rest = &block[i + 11..];
                if let Some(a) = rest.find('"') {
                    if let Some(b) = rest[a + 1..].find('"') {
                        *classes.entry(rest[a + 1..a + 1 + b].to_string()).or_default() += 1;
                    }
                }
            }
        }
        Some((n, classes))
    }

    fn game_lump(&self, tag: &[u8; 4]) -> Option<(i32, &[u8])> {
        let l = self.lumps[35];
        if !l.plain() {
            return None;
        }
        let b = self.bytes(35);
        let n = i32_at(b, 0)?.max(0) as usize;
        for k in 0..n {
            let o = 4 + 16 * k;
            let id = b.get(o..o + 4)?;
            let flags = u16_at(b, o + 4)?;
            let ver = u16_at(b, o + 6)? as i32;
            let fo = i32_at(b, o + 8)?.max(0) as usize;
            let fl = i32_at(b, o + 12)?.max(0) as usize;
            // the id is stored as a little-endian int of the big-endian tag
            let mut rev = [0u8; 4];
            rev.copy_from_slice(id);
            rev.reverse();
            if &rev == tag {
                if flags & 1 != 0 {
                    return None;
                }
                let at = fo.checked_sub(self.game_offset)?;
                return b.get(at..at.checked_add(fl)?).map(|d| (ver, d));
            }
        }
        None
    }

    fn names(d: &[u8], n: usize, at: usize) -> Vec<String> {
        (0..n)
            .map(|i| {
                let s = d.get(at + 128 * i..at + 128 * (i + 1)).unwrap_or(&[]);
                let end = s.iter().position(|&c| c == 0).unwrap_or(s.len());
                String::from_utf8_lossy(&s[..end]).to_ascii_lowercase().replace('\\', "/")
            })
            .collect()
    }

    pub fn static_props(&self) -> Option<PropLump> {
        let (version, d) = self.game_lump(b"sprp")?;
        let nd = i32_at(d, 0)?.max(0) as usize;
        let names = Self::names(d, nd, 4);
        let mut p = 4usize.checked_add(128usize.checked_mul(nd)?)?;
        let nl = i32_at(d, p)?.max(0) as usize;
        p = p.checked_add(4)?.checked_add(2usize.checked_mul(nl)?)?;
        let count = i32_at(d, p)?.max(0) as usize;
        p = p.checked_add(4)?;
        if p > d.len() {
            return None;
        }
        let mut per_model = vec![0; nd];
        let mut stride = 0usize;
        let mut props = Vec::with_capacity(count);
        if count > 0 {
            stride = (d.len() - p) / count;
            let has_scale = version == 11 && stride == 80;
            // origin, angles, then the model's dictionary index; v11 stride 80 ends with uniformscale
            for k in 0..count {
                let rec = p + k * stride;
                if let Some(m) = u16_at(d, rec + 24) {
                    if let Some(c) = per_model.get_mut(m as usize) {
                        *c += 1;
                    }
                    let origin = [f32_at(d, rec).unwrap_or(0.0), f32_at(d, rec + 4).unwrap_or(0.0), f32_at(d, rec + 8).unwrap_or(0.0)];
                    let scale = if has_scale { f32_at(d, rec + 76) } else { None };
                    props.push(StaticProp { model: m as usize, origin, scale });
                }
            }
        }
        Some(PropLump { names, per_model, count, version, stride, props })
    }

    pub fn detail_props(&self) -> Option<PropLump> {
        let (version, d) = self.game_lump(b"dprp")?;
        let nd = i32_at(d, 0)?.max(0) as usize;
        let names = Self::names(d, nd, 4);
        let mut p = 4usize.checked_add(128usize.checked_mul(nd)?)?;
        let ns = i32_at(d, p)?.max(0) as usize;
        p = p.checked_add(4)?.checked_add(32usize.checked_mul(ns)?)?;
        let count = i32_at(d, p)?.max(0) as usize;
        p = p.checked_add(4)?;
        if p > d.len() {
            return None;
        }
        let mut per_model = vec![0; nd];
        let mut stride = 0usize;
        if count > 0 {
            stride = (d.len() - p) / count;
            // origin, angles, then the model index; sprites share index 0
            for k in 0..count {
                if let Some(m) = u16_at(d, p + k * stride + 24) {
                    if let Some(c) = per_model.get_mut(m as usize) {
                        *c += 1;
                    }
                }
            }
        }
        Some(PropLump { names, per_model, count, version, stride, props: Vec::new() })
    }

    /// Bounds of the world model (model 0).
    pub fn world_bounds(&self) -> Option<([f32; 3], [f32; 3])> {
        let b = self.bytes(14);
        let v = |i: usize| f32_at(b, 4 * i);
        Some(([v(0)?, v(1)?, v(2)?], [v(3)?, v(4)?, v(5)?]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn header() -> Vec<u8> {
        let mut b = vec![0u8; 8 + 16 * HEADER_LUMPS + 4];
        b[0..4].copy_from_slice(b"VBSP");
        b[4..8].copy_from_slice(&20i32.to_le_bytes());
        b
    }

    fn set_lump(b: &mut Vec<u8>, i: usize, data: &[u8], raw: i32) {
        let off = b.len();
        b.extend_from_slice(data);
        let o = 8 + 16 * i;
        b[o..o + 4].copy_from_slice(&(off as i32).to_le_bytes());
        b[o + 4..o + 8].copy_from_slice(&(data.len() as i32).to_le_bytes());
        b[o + 12..o + 16].copy_from_slice(&raw.to_le_bytes());
    }

    #[test]
    fn counts_and_entities() {
        let mut b = header();
        set_lump(&mut b, 1, &[0u8; 20 * 7], 0);
        set_lump(&mut b, 3, &[0u8; 12], 12 * 100);
        set_lump(&mut b, 0, b"{\n\"classname\" \"worldspawn\"\n}\n{\n\"classname\" \"light\"\n}\n{\n\"classname\" \"light\"\n}\n\0", 0);
        let bsp = Bsp::parse(b).unwrap();
        assert_eq!(bsp.count(1, 20), 7);
        assert_eq!(bsp.count(3, 12), 100, "compressed lump counts by its raw size");
        let (n, c) = bsp.entities().unwrap();
        assert_eq!(n, 3);
        assert_eq!(c["light"], 2);
    }

    #[test]
    fn static_prop_lump() {
        let mut sp = Vec::new();
        sp.extend_from_slice(&2i32.to_le_bytes());
        for n in ["models/a.mdl", "models/b.mdl"] {
            let mut s = [0u8; 128];
            s[..n.len()].copy_from_slice(n.as_bytes());
            sp.extend_from_slice(&s);
        }
        sp.extend_from_slice(&0i32.to_le_bytes());
        sp.extend_from_slice(&3i32.to_le_bytes());
        for m in [1u16, 1, 0] {
            let mut r = [0u8; 76];
            r[24..26].copy_from_slice(&m.to_le_bytes());
            sp.extend_from_slice(&r);
        }
        let mut b = header();
        set_lump(&mut b, 40, &[0; 8192], 0);
        let dir_at = b.len();
        let mut gl = Vec::new();
        gl.extend_from_slice(&1i32.to_le_bytes());
        let mut id = *b"sprp";
        id.reverse();
        gl.extend_from_slice(&id);
        gl.extend_from_slice(&0u16.to_le_bytes());
        gl.extend_from_slice(&10u16.to_le_bytes());
        let data_off = dir_at + gl.len() + 8;
        gl.extend_from_slice(&(data_off as i32).to_le_bytes());
        gl.extend_from_slice(&(sp.len() as i32).to_le_bytes());
        gl.extend_from_slice(&sp);
        set_lump(&mut b, 35, &gl, 0);
        let summary = Bsp::summary(&mut std::io::Cursor::new(&b), b.len(), false).unwrap();
        assert_eq!(summary.data.len(), gl.len());
        assert!(summary.bytes(40).is_empty());
        assert_eq!(summary.lumps[40].size(), 8192);
        assert_eq!(summary.static_props().unwrap().count, 3);
        let sizes = Bsp::summary(&mut std::io::Cursor::new(&b), b.len(), true).unwrap();
        assert!(sizes.data.is_empty());
        assert_eq!(sizes.lumps[40].size(), 8192);
        let bsp = Bsp::parse(b).unwrap();
        let p = bsp.static_props().unwrap();
        assert_eq!(p.count, 3);
        assert_eq!(p.per_model, vec![1, 2]);
        assert_eq!(p.names[1], "models/b.mdl");
        assert_eq!(p.version, 10);
        assert_eq!(p.stride, 76);
        assert!(p.props.iter().all(|r| r.scale.is_none()));
    }

    #[test]
    fn static_prop_lump_v11_stride_80_scales() {
        let mut sp = Vec::new();
        sp.extend_from_slice(&1i32.to_le_bytes());
        let mut name = [0u8; 128];
        let mdl = b"models/props_debris/concrete_section128wall002a.mdl";
        name[..mdl.len()].copy_from_slice(mdl);
        sp.extend_from_slice(&name);
        sp.extend_from_slice(&0i32.to_le_bytes());
        sp.extend_from_slice(&3i32.to_le_bytes());
        for (x, sc) in [(120.0f32, 0.5f32), (256.0, 1.0), (390.0, 1.75)] {
            let mut r = [0u8; 80];
            r[0..4].copy_from_slice(&x.to_le_bytes());
            r[4..8].copy_from_slice(&128.0f32.to_le_bytes());
            r[8..12].copy_from_slice(&64.0f32.to_le_bytes());
            r[24..26].copy_from_slice(&0u16.to_le_bytes());
            r[76..80].copy_from_slice(&sc.to_le_bytes());
            sp.extend_from_slice(&r);
        }
        let mut b = header();
        let dir_at = b.len();
        let mut gl = Vec::new();
        gl.extend_from_slice(&1i32.to_le_bytes());
        let mut id = *b"sprp";
        id.reverse();
        gl.extend_from_slice(&id);
        gl.extend_from_slice(&0u16.to_le_bytes());
        gl.extend_from_slice(&11u16.to_le_bytes());
        let data_off = dir_at + gl.len() + 8;
        gl.extend_from_slice(&(data_off as i32).to_le_bytes());
        gl.extend_from_slice(&(sp.len() as i32).to_le_bytes());
        gl.extend_from_slice(&sp);
        set_lump(&mut b, 35, &gl, 0);
        let bsp = Bsp::parse(b).unwrap();
        let p = bsp.static_props().unwrap();
        assert_eq!(p.version, 11);
        assert_eq!(p.stride, 80);
        assert_eq!(p.count, 3);
        assert_eq!(p.per_model, vec![3]);
        assert_eq!(p.props.len(), 3);
        assert_eq!(p.props[0], StaticProp { model: 0, origin: [120.0, 128.0, 64.0], scale: Some(0.5) });
        assert_eq!(p.props[1], StaticProp { model: 0, origin: [256.0, 128.0, 64.0], scale: Some(1.0) });
        assert_eq!(p.props[2], StaticProp { model: 0, origin: [390.0, 128.0, 64.0], scale: Some(1.75) });
    }
}
