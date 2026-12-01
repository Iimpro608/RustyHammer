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
        let csize = u32_at(z, at + 20).unwrap() as usize;
        let (nl, el, cl) = (u16_at(z, at + 28).unwrap() as usize, u16_at(z, at + 30).unwrap() as usize, u16_at(z, at + 32).unwrap() as usize);
        let lofs = u32_at(z, at + 42).unwrap() as usize;
        let name = String::from_utf8_lossy(z.get(at + 46..at + 46 + nl).ok_or("оглавление обрывается")?).into_owned();
        let central = z[at..at + 46 + nl + el + cl].to_vec();
        let (lnl, lel) = (u16_at(z, lofs + 26).ok_or("запись обрывается")? as usize, u16_at(z, lofs + 28).ok_or("запись обрывается")? as usize);
        let end = lofs + 30 + lnl + lel + csize;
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
    let replaced = |n: &str| add.iter().any(|(a, _)| a.eq_ignore_ascii_case(n));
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

/// Packed files whose name passes `want`, with their bytes. vbsp and this editor store entries as they are; an
/// entry another tool compressed comes back as None, not as empty bytes.
pub fn read(bsp: &Path, want: impl Fn(&str) -> bool) -> Result<Vec<(String, Option<Vec<u8>>)>, String> {
    let b = std::fs::read(bsp).map_err(|e| format!("{}: {e}", bsp.display()))?;
    let (ofs, len) = lump(&b, PAK_LUMP)?;
    Ok(read_zip(&b[ofs..ofs + len])?
        .into_iter()
        .filter(|o| want(&o.name))
        .map(|o| {
            let stored = u16_at(&o.local, 8) == Some(0);
            let skip = 30 + u16_at(&o.local, 26).unwrap_or(0) as usize + u16_at(&o.local, 28).unwrap_or(0) as usize;
            let data = stored.then(|| o.local.get(skip..).unwrap_or_default().to_vec());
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
    let zip = write_zip(old, files);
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
