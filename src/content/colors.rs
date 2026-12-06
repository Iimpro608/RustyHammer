//! Plain paints for letters and plates: one flat colour each, written once into «Мои текстуры» as wall
//! materials, the way the window shelf is (`windows`). The game has no plain colours of its own that light
//! the way a wall does.

use std::path::Path;

use image::{Rgba, RgbaImage};

pub struct Paint {
    pub file: &'static str,
    pub title: &'static str,
    pub rgb: [u8; 3],
}

pub const PAINTS: &[Paint] = &[
    Paint { file: "cvet_belyi", title: "Белый", rgb: [236, 234, 228] },
    Paint { file: "cvet_seryi", title: "Серый", rgb: [150, 150, 146] },
    Paint { file: "cvet_temnyi", title: "Тёмно-серый", rgb: [70, 70, 68] },
    Paint { file: "cvet_chernyi", title: "Чёрный", rgb: [22, 22, 22] },
    Paint { file: "cvet_krasnyi", title: "Красный", rgb: [190, 36, 32] },
    Paint { file: "cvet_oranzhevyi", title: "Оранжевый", rgb: [232, 120, 28] },
    Paint { file: "cvet_zheltyi", title: "Жёлтый", rgb: [236, 196, 40] },
    Paint { file: "cvet_zelenyi", title: "Зелёный", rgb: [52, 140, 60] },
    Paint { file: "cvet_sinii", title: "Синий", rgb: [36, 76, 170] },
    Paint { file: "cvet_goluboi", title: "Голубой", rgb: [90, 170, 220] },
    Paint { file: "cvet_korichnevyi", title: "Коричневый", rgb: [112, 72, 40] },
];

/// The paint's material in the pack folder `folder`.
pub fn material(folder: &str, p: &Paint) -> String {
    format!("{folder}/{}", p.file)
}

/// The paint a material is, if it is one of these.
pub fn of(material: &str) -> Option<&'static Paint> {
    let m = material.to_ascii_lowercase();
    let (dir, file) = m.rsplit_once('/')?;
    (dir.starts_with("mytex_") && !dir.contains('/')).then(|| PAINTS.iter().find(|p| p.file == file)).flatten()
}

pub fn draw(p: &Paint) -> RgbaImage {
    flat(p.rgb)
}

fn flat(rgb: [u8; 3]) -> RgbaImage {
    RgbaImage::from_pixel(16, 16, Rgba([rgb[0], rgb[1], rgb[2], 255]))
}

/// The file of a colour picked by hand: `cvet_` and its hex.
pub fn own_file(rgb: [u8; 3]) -> String {
    format!("cvet_{:02x}{:02x}{:02x}", rgb[0], rgb[1], rgb[2])
}

/// `#rrggbb` or `rrggbb`.
pub fn hex(s: &str) -> Option<[u8; 3]> {
    let h = s.strip_prefix('#').unwrap_or(s);
    (h.len() == 6 && h.is_ascii()).then(|| [0, 2, 4].map(|k| u8::from_str_radix(&h[k..k + 2], 16).ok())).and_then(|[r, g, b]| Some([r?, g?, b?]))
}

/// The colour of a paint's material, from the palette or picked by hand.
pub fn rgb_of(material: &str) -> Option<[u8; 3]> {
    if let Some(p) = of(material) {
        return Some(p.rgb);
    }
    let m = material.to_ascii_lowercase();
    let (dir, file) = m.rsplit_once('/')?;
    (dir.starts_with("mytex_") && !dir.contains('/')).then(|| file.strip_prefix("cvet_").and_then(hex)).flatten()
}

fn write(dir: &Path, m: &str, img: &RgbaImage) -> Result<(), String> {
    let vtf = dir.join(format!("materials/{m}.vtf"));
    let vmt_p = dir.join(format!("materials/{m}.vmt"));
    if vtf.is_file() && vmt_p.is_file() {
        return Ok(());
    }
    if let Some(d) = vtf.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    let e = super::vtf::encode(img);
    for (path, b) in [(&vtf, e.bytes), (&vmt_p, vmt(m).into_bytes())] {
        let part = path.with_extension("rh_part");
        std::fs::write(&part, &b).and_then(|_| std::fs::rename(&part, path)).map_err(|e| {
            let _ = std::fs::remove_file(&part);
            format!("{}: {e}", path.display())
        })?;
    }
    Ok(())
}

/// Writes one colour picked by hand into `dir`; returns its material.
pub fn ensure_own(dir: &Path, folder: &str, rgb: [u8; 3]) -> Result<String, String> {
    let m = format!("{folder}/{}", own_file(rgb));
    write(dir, &m, &flat(rgb))?;
    Ok(m)
}

pub fn vmt(texture: &str) -> String {
    format!("\"LightmappedGeneric\"\r\n{{\r\n\t\"$basetexture\" \"{texture}\"\r\n\t\"$surfaceprop\" \"plastic\"\r\n}}\r\n")
}

/// Writes the paints that are not there yet into `dir` (the pack folder); returns all their materials.
pub fn ensure(dir: &Path, folder: &str) -> Result<Vec<(String, &'static Paint)>, String> {
    let mut out = Vec::new();
    for p in PAINTS {
        let m = material(folder, p);
        write(dir, &m, &draw(p))?;
        out.push((m, p));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_paint_is_known_by_its_material() {
        let m = material("mytex_ab12cd", &PAINTS[4]);
        assert_eq!(of(&m).map(|p| p.title), Some("Красный"));
        assert!(of("brick/brickwall001a").is_none());
        assert!(of("mytex_ab12cd/okno_svet").is_none());
        assert_eq!(draw(&PAINTS[0]).get_pixel(3, 3).0, [236, 234, 228, 255]);
        assert_eq!(rgb_of("mytex_ab12cd/cvet_1a2b3c"), Some([0x1a, 0x2b, 0x3c]));
        assert_eq!(rgb_of(&m), Some([190, 36, 32]));
        assert!(rgb_of("mytex_ab12cd/cvet_1a2b3").is_none() && hex("#zz0000").is_none());
    }
}
