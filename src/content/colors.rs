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
    RgbaImage::from_pixel(16, 16, Rgba([p.rgb[0], p.rgb[1], p.rgb[2], 255]))
}

pub fn vmt(texture: &str) -> String {
    format!("\"LightmappedGeneric\"\r\n{{\r\n\t\"$basetexture\" \"{texture}\"\r\n\t\"$surfaceprop\" \"plastic\"\r\n}}\r\n")
}

/// Writes the paints that are not there yet into `dir` (the pack folder); returns all their materials.
pub fn ensure(dir: &Path, folder: &str) -> Result<Vec<(String, &'static Paint)>, String> {
    let mut out = Vec::new();
    for p in PAINTS {
        let m = material(folder, p);
        let vtf = dir.join(format!("materials/{m}.vtf"));
        let vmt_p = dir.join(format!("materials/{m}.vmt"));
        if !vtf.is_file() || !vmt_p.is_file() {
            if let Some(d) = vtf.parent() {
                std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
            }
            let e = super::vtf::encode(&draw(p));
            for (path, b) in [(&vtf, e.bytes), (&vmt_p, vmt(&m).into_bytes())] {
                let part = path.with_extension("rh_part");
                std::fs::write(&part, &b).and_then(|_| std::fs::rename(&part, path)).map_err(|e| {
                    let _ = std::fs::remove_file(&part);
                    format!("{}: {e}", path.display())
                })?;
            }
        }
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
    }
}
