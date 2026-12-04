//! Files packed into a compiled map (the BSP pak lump, a plain stored zip), so players who download the map
//! get the project's own models, materials and sounds with it.

use std::path::Path;

const PAK_LUMP: usize = 40;

fn crc32(data: &[u8]) -> u32 {
    static TABLE: std::sync::OnceLock<[u32; 256]> = std::sync::OnceLock::new();
    let t = TABLE.get_or_init(|| {
        let mut t = [0u32; 256];
        for (i, e) in t.iter_mut().enumerate() {
            let mut c = i as u32;
            for _ in 0..8 {
                c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
            }
            *e = c;
        }
        t
    });
    let mut c = !0u32;
    for &b in data {
        c = t[((c ^ b as u32) & 0xff) as usize] ^ (c >> 8);
    }
    !c
}

fn u16_at(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(b.get(at..at + 2)?.try_into().ok()?))
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?))
}

/// One entry of the zip already in the map: its name, the local record as it is and its central record.
struct Old {
    name: String,
    local: Vec<u8>,
    central: Vec<u8>,
}

fn read_zip(z: &[u8]) -> Result<Vec<Old>, String> {
    if z.is_empty() {
        return Ok(Vec::new());
    }
    let eocd = (0..z.len().saturating_sub(21)).rev().find(|&i| u32_at(z, i) == Some(0x0605_4b50)).ok_or("в упаковке карты нет оглавления")?;
    let n = u16_at(z, eocd + 10).ok_or("оглавление обрывается")? as usize;
    let mut at = u32_at(z, eocd + 16).ok_or("оглавление обрывается")? as usize;
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        if u32_at(z, at) != Some(0x0201_4b50) {
            return Err("оглавление упаковки повреждено".into());
        }
        let cut = "оглавление обрывается";
        let csize = u32_at(z, at + 20).ok_or(cut)? as usize;
        let (nl, el, cl) = (u16_at(z, at + 28).ok_or(cut)? as usize, u16_at(z, at + 30).ok_or(cut)? as usize, u16_at(z, at + 32).ok_or(cut)? as usize);
        let lofs = u32_at(z, at + 42).ok_or(cut)? as usize;
        let name = String::from_utf8_lossy(z.get(at + 46..at + 46 + nl).ok_or(cut)?).into_owned();
        let central = z.get(at..at + 46 + nl + el + cl).ok_or(cut)?.to_vec();
        let (lnl, lel) = (u16_at(z, lofs + 26).ok_or("запись обрывается")? as usize, u16_at(z, lofs + 28).ok_or("запись обрывается")? as usize);
        let mut end = lofs + 30 + lnl + lel + csize;
        // sizes after the data (flag bit 3): the descriptor goes with the record, with or without its signature
        if u16_at(z, lofs + 6).is_some_and(|f| f & 8 != 0) {
            end += if u32_at(z, end) == Some(0x0807_4b50) { 16 } else { 12 };
        }
        let local = z.get(lofs..end).ok_or("запись упаковки обрывается")?.to_vec();
        out.push(Old { name, local, central });
        at += 46 + nl + el + cl;
    }
    Ok(out)
}

fn write_zip(old: Vec<Old>, add: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut z = Vec::new();
    let mut cd = Vec::new();
    let mut count = 0u16;
    // the game looks names up without case and with either slash
    let key = |n: &str| n.replace('\\', "/").to_ascii_lowercase();
    let replaced = |n: &str| add.iter().any(|(a, _)| key(a) == key(n));
    for o in old.into_iter().filter(|o| !replaced(&o.name)) {
        let mut c = o.central;
        c[42..46].copy_from_slice(&(z.len() as u32).to_le_bytes());
        z.extend(o.local);
        cd.extend(c);
        count += 1;
    }
    for (name, data) in add {
        let crc = crc32(data);
        let ofs = z.len() as u32;
        let n = name.as_bytes();
        let mut l = Vec::with_capacity(30 + n.len());
        l.extend(0x0403_4b50u32.to_le_bytes());
        l.extend(10u16.to_le_bytes());
        l.extend([0u8; 4]); // flags, stored
        l.extend([0u8; 4]); // time, date
        l.extend(crc.to_le_bytes());
        l.extend((data.len() as u32).to_le_bytes());
        l.extend((data.len() as u32).to_le_bytes());
        l.extend((n.len() as u16).to_le_bytes());
        l.extend(0u16.to_le_bytes());
        l.extend(n);
        z.extend(l);
        z.extend(data);
        cd.extend(0x0201_4b50u32.to_le_bytes());
        cd.extend(20u16.to_le_bytes());
        cd.extend(10u16.to_le_bytes());
        cd.extend([0u8; 8]); // flags, method, time, date
        cd.extend(crc.to_le_bytes());
        cd.extend((data.len() as u32).to_le_bytes());
        cd.extend((data.len() as u32).to_le_bytes());
        cd.extend((n.len() as u16).to_le_bytes());
        cd.extend([0u8; 12]); // extra, comment, disk, internal and external attributes
        cd.extend(ofs.to_le_bytes());
        cd.extend(n);
        count += 1;
    }
    let cd_ofs = z.len() as u32;
    let cd_len = cd.len() as u32;
    z.extend(cd);
    z.extend(0x0605_4b50u32.to_le_bytes());
    z.extend([0u8; 4]);
    z.extend(count.to_le_bytes());
    z.extend(count.to_le_bytes());
    z.extend(cd_len.to_le_bytes());
    z.extend(cd_ofs.to_le_bytes());
    z.extend(0u16.to_le_bytes());
    z
}

/// Names packed in a map now.
pub fn list(bsp: &Path) -> Result<Vec<String>, String> {
    let b = std::fs::read(bsp).map_err(|e| format!("{}: {e}", bsp.display()))?;
    let (ofs, len) = lump(&b, PAK_LUMP)?;
    Ok(read_zip(&b[ofs..ofs + len])?.into_iter().map(|o| o.name).collect())
}

/// Packed files whose name passes `want`, with their bytes. vbsp and this editor store entries as they are, the
/// game's repack uses LZMA; an entry in any other method comes back as None, not as empty bytes.
pub fn read(bsp: &Path, want: impl Fn(&str) -> bool) -> Result<Vec<(String, Option<Vec<u8>>)>, String> {
    let b = std::fs::read(bsp).map_err(|e| format!("{}: {e}", bsp.display()))?;
    let (ofs, len) = lump(&b, PAK_LUMP)?;
    Ok(read_zip(&b[ofs..ofs + len])?
        .into_iter()
        .filter(|o| want(&o.name))
        .map(|o| {
            let skip = 30 + u16_at(&o.local, 26).unwrap_or(0) as usize + u16_at(&o.local, 28).unwrap_or(0) as usize;
            let csize = u32_at(&o.central, 20).unwrap_or(0) as usize;
            let size = u32_at(&o.central, 24).unwrap_or(0) as usize;
            let body = o.local.get(skip..skip + csize).unwrap_or_default();
            let data = match u16_at(&o.central, 10) {
                Some(0) => Some(body.to_vec()),
                // zip LZMA: version (2), props size (2), props (5), stream
                Some(14) if body.len() > 9 => {
                    let mut hdr = Vec::with_capacity(13 + body.len());
                    hdr.extend_from_slice(&body[4..9]);
                    hdr.extend_from_slice(&(size as u64).to_le_bytes());
                    hdr.extend_from_slice(&body[9..]);
                    let mut v = Vec::with_capacity(size);
                    lzma_rs::lzma_decompress(&mut std::io::Cursor::new(hdr), &mut v).ok().map(|_| v)
                }
                _ => None,
            };
            (o.name, data)
        })
        .collect())
}

fn lump(b: &[u8], i: usize) -> Result<(usize, usize), String> {
    if b.get(0..4) != Some(b"VBSP") {
        return Err("это не собранная карта (BSP)".into());
    }
    let ofs = u32_at(b, 8 + i * 16).ok_or("заголовок карты обрывается")? as usize;
    let len = u32_at(b, 12 + i * 16).ok_or("заголовок карты обрывается")? as usize;
    if ofs + len > b.len() {
        return Err("упаковка выходит за конец файла карты".into());
    }
    Ok((ofs, len))
}

/// Adds files (path inside the game, bytes) to the map's pak, replacing ones of the same name. Returns the bytes
/// added.
pub fn add(bsp: &Path, files: &[(String, Vec<u8>)]) -> Result<u64, String> {
    if files.is_empty() {
        return Ok(0);
    }
    let mut b = std::fs::read(bsp).map_err(|e| format!("{}: {e}", bsp.display()))?;
    let (ofs, len) = lump(&b, PAK_LUMP)?;
    let old = read_zip(&b[ofs..ofs + len])?;
    // the zip counts entries in 16 bits; the BSP header and the engine's seeks are signed 32-bit
    if old.len() + files.len() > u16::MAX as usize {
        return Err(format!("в карте было бы {} файлов, больше {} не помещается", old.len() + files.len(), u16::MAX));
    }
    let zip = write_zip(old, files);
    if b.len() as u64 + zip.len() as u64 > i32::MAX as u64 {
        return Err("карта стала бы больше 2 ГБ, игра такую не откроет".into());
    }
    // the pak is normally the last thing in the file; when something follows it the new one goes at the end
    let last = (0..64).filter(|&k| k != PAK_LUMP).filter_map(|k| lump(&b, k).ok()).all(|(o, l)| l == 0 || o + l <= ofs);
    let at = if last && ofs > 0 { ofs } else { b.len().div_ceil(4) * 4 };
    b.truncate(at.min(b.len()));
    b.resize(at, 0);
    b.extend(&zip);
    b[8 + PAK_LUMP * 16..12 + PAK_LUMP * 16].copy_from_slice(&(at as u32).to_le_bytes());
    b[12 + PAK_LUMP * 16..16 + PAK_LUMP * 16].copy_from_slice(&(zip.len() as u32).to_le_bytes());
    let tmp = bsp.with_extension("bsp.pak");
    std::fs::write(&tmp, &b).map_err(|e| format!("{}: {e}", tmp.display()))?;
    std::fs::rename(&tmp, bsp).map_err(|e| format!("{}: {e}", bsp.display()))?;
    Ok(files.iter().map(|f| f.1.len() as u64).sum())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crc_known() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }

    /// A one-entry zip as another tool writes it: `method`, and sizes after the data when `descriptor`.
    fn foreign_zip(name: &str, method: u16, body: &[u8], size: u32, crc: u32, descriptor: bool) -> Vec<u8> {
        let n = name.as_bytes();
        let flags: u16 = if descriptor { 8 } else { 0 };
        let mut z = Vec::new();
        z.extend(0x0403_4b50u32.to_le_bytes());
        z.extend(20u16.to_le_bytes());
        z.extend(flags.to_le_bytes());
        z.extend(method.to_le_bytes());
        z.extend([0u8; 4]);
        let (c, cs, us) = if descriptor { (0, 0, 0) } else { (crc, body.len() as u32, size) };
        z.extend(c.to_le_bytes());
        z.extend(cs.to_le_bytes());
        z.extend(us.to_le_bytes());
        z.extend((n.len() as u16).to_le_bytes());
        z.extend(0u16.to_le_bytes());
        z.extend(n);
        z.extend(body);
        if descriptor {
            z.extend(0x0807_4b50u32.to_le_bytes());
            z.extend(crc.to_le_bytes());
            z.extend((body.len() as u32).to_le_bytes());
            z.extend(size.to_le_bytes());
        }
        let cd = z.len() as u32;
        z.extend(0x0201_4b50u32.to_le_bytes());
        z.extend(20u16.to_le_bytes());
        z.extend(20u16.to_le_bytes());
        z.extend(flags.to_le_bytes());
        z.extend(method.to_le_bytes());
        z.extend([0u8; 4]);
        z.extend(crc.to_le_bytes());
        z.extend((body.len() as u32).to_le_bytes());
        z.extend(size.to_le_bytes());
        z.extend((n.len() as u16).to_le_bytes());
        z.extend([0u8; 12]);
        z.extend(0u32.to_le_bytes());
        z.extend(n);
        let cl = z.len() as u32 - cd;
        z.extend(0x0605_4b50u32.to_le_bytes());
        z.extend([0u8; 4]);
        z.extend(1u16.to_le_bytes());
        z.extend(1u16.to_le_bytes());
        z.extend(cl.to_le_bytes());
        z.extend(cd.to_le_bytes());
        z.extend(0u16.to_le_bytes());
        z
    }

    fn bsp_with(dir: &Path, zip: &[u8]) -> std::path::PathBuf {
        let f = dir.join("f.bsp");
        let mut b = vec![0u8; 1036];
        b[0..4].copy_from_slice(b"VBSP");
        b[8 + 40 * 16..12 + 40 * 16].copy_from_slice(&1036u32.to_le_bytes());
        b[12 + 40 * 16..16 + 40 * 16].copy_from_slice(&(zip.len() as u32).to_le_bytes());
        b.extend(zip);
        std::fs::write(&f, &b).unwrap();
        f
    }

    #[test]
    fn reads_lzma_and_keeps_descriptors() {
        let dir = std::env::temp_dir().join(format!("rh_pak_lz_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let plain = b"a picture the game took, not zeros".repeat(8);
        let mut lz = Vec::new();
        lzma_rs::lzma_compress(&mut std::io::Cursor::new(&plain), &mut lz).unwrap();
        // .lzma is props (5), size (8), stream; zip LZMA is version (2), props size (2), props (5), stream
        let mut body = vec![9, 20, 5, 0];
        body.extend(&lz[..5]);
        body.extend(&lz[13..]);
        let f = bsp_with(&dir, &foreign_zip("materials/maps/m/c0_0_0.vtf", 14, &body, plain.len() as u32, crc32(&plain), true));
        let got = read(&f, |_| true).unwrap();
        assert_eq!(got[0].1.as_deref(), Some(&plain[..]));
        add(&f, &[("materials/x.vmt".into(), b"x".to_vec())]).unwrap();
        let got = read(&f, |n| n.ends_with(".vtf")).unwrap();
        assert_eq!(got[0].1.as_deref(), Some(&plain[..]), "the old entry survives a rewrite with its descriptor");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn adds_and_keeps() {
        let dir = std::env::temp_dir().join(format!("rh_pak_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("t.bsp");
        // a header, one lump of data, then the pak with one file
        let first = write_zip(Vec::new(), &[("materials/a.vmt".into(), b"one".to_vec())]);
        let mut b = vec![0u8; 1036];
        b[0..4].copy_from_slice(b"VBSP");
        b.extend(b"lumpdata");
        b[8..12].copy_from_slice(&1036u32.to_le_bytes());
        b[12..16].copy_from_slice(&8u32.to_le_bytes());
        let at = b.len() as u32;
        b.extend(&first);
        b[8 + 40 * 16..12 + 40 * 16].copy_from_slice(&at.to_le_bytes());
        b[12 + 40 * 16..16 + 40 * 16].copy_from_slice(&(first.len() as u32).to_le_bytes());
        std::fs::write(&f, &b).unwrap();
        add(&f, &[("materials/b.vtf".into(), vec![7u8; 100]), ("materials/a.vmt".into(), b"two".to_vec())]).unwrap();
        let mut names = list(&f).unwrap();
        names.sort();
        assert_eq!(names, vec!["materials/a.vmt", "materials/b.vtf"]);
        let nb = std::fs::read(&f).unwrap();
        assert_eq!(&nb[1036..1044], b"lumpdata");
        let _ = std::fs::remove_dir_all(dir);
    }
}
