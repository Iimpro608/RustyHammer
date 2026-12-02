//! The starter «Окна» shelf: window pictures drawn by code (frame, panes, glass; a lit variant for the night),
//! written once into «Мои текстуры» as overlay materials, so a house needs no window openings.

use std::path::Path;

use image::{Rgba, RgbaImage};

/// One window of the shelf: file name, title, picture size, panes across and down, lit at night.
pub struct Kind {
    pub file: &'static str,
    pub title: &'static str,
    w: u32,
    h: u32,
    cols: u32,
    rows: u32,
    pub lit: bool,
}

pub const KINDS: &[Kind] = &[
    Kind { file: "okno_temnoe", title: "Окно тёмное", w: 128, h: 256, cols: 2, rows: 3, lit: false },
    Kind { file: "okno_svet", title: "Окно светится", w: 128, h: 256, cols: 2, rows: 3, lit: true },
    Kind { file: "okno_shirokoe", title: "Окно широкое", w: 256, h: 256, cols: 3, rows: 2, lit: false },
    Kind { file: "okno_shirokoe_svet", title: "Окно широкое, светится", w: 256, h: 256, cols: 3, rows: 2, lit: true },
];

/// Size in the world at the natural size: 0,9 × 1,8 m and 1,8 × 1,8 m.
const LONG: f64 = 96.0;

fn mix(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t, a[2] + (b[2] - a[2]) * t]
}

/// The picture. Alpha is the glow mask: 255 on lit glass, 0 elsewhere (and everywhere on a dark window).
pub fn draw(k: &Kind) -> RgbaImage {
    let (w, h) = (k.w, k.h);
    let mut img = RgbaImage::new(w, h);
    let frame = (w.min(h) as f32 * 0.07).round() as u32;
    let bar = (frame as f32 * 0.55).round().max(2.0) as u32;
    let sill = (h as f32 * 0.05).round() as u32;
    let paint = [222.0, 218.0, 206.0];
    let shade = [150.0, 146.0, 136.0];
    for y in 0..h {
        for x in 0..w {
            let (fx, fy) = (x as f32 / w as f32, y as f32 / h as f32);
            let inner_w = w - 2 * frame;
            let inner_h = h - 2 * frame - sill;
            let (ix, iy) = (x as i64 - frame as i64, y as i64 - frame as i64);
            let in_glass_box = ix >= 0 && iy >= 0 && (ix as u32) < inner_w && (iy as u32) < inner_h;
            let px: [f32; 3];
            let mut glow = 0u8;
            if y >= h - sill {
                // the sill: lighter on top, a shadow line under it
                let t = (y - (h - sill)) as f32 / sill.max(1) as f32;
                px = mix([235.0, 232.0, 222.0], shade, t);
            } else if !in_glass_box {
                // the frame, with a darker inner edge
                let edge = x < frame / 3 || y < frame / 3 || x >= w - frame / 3;
                px = if edge { mix(paint, shade, 0.5) } else { paint };
            } else {
                let (gx, gy) = (ix as u32, iy as u32);
                let cell_w = inner_w as f32 / k.cols as f32;
                let cell_h = inner_h as f32 / k.rows as f32;
                let near_bar = |p: u32, cell: f32, n: u32| (1..n).any(|i| ((p as f32) - cell * i as f32).abs() < bar as f32 / 2.0);
                if near_bar(gx, cell_w, k.cols) || near_bar(gy, cell_h, k.rows) {
                    px = mix(paint, shade, 0.2);
                } else if k.lit {
                    // warm light, brighter low in the window, with a curtain edge on both sides
                    let curtain = fx < 0.22 || fx > 0.78;
                    let base = mix([255.0, 214.0, 140.0], [255.0, 168.0, 80.0], fy);
                    px = if curtain { mix(base, [190.0, 96.0, 60.0], 0.55) } else { base };
                    glow = 255;
                } else {
                    // dark glass with a faint sky reflection running across
                    let refl = ((fx * 1.3 - fy * 0.9 + 0.2).sin() * 0.5 + 0.5).powf(3.0) * 0.35;
                    px = mix([22.0, 28.0, 36.0], [92.0, 112.0, 132.0], refl);
                }
            }
            img.put_pixel(x, y, Rgba([px[0].clamp(0.0, 255.0) as u8, px[1].clamp(0.0, 255.0) as u8, px[2].clamp(0.0, 255.0) as u8, glow]));
        }
    }
    if !k.lit {
        // a dark window must not come out as DXT5 with a mask of nothing: alpha is plain opaque
        for p in img.pixels_mut() {
            p.0[3] = 255;
        }
    }
    img
}

/// The overlay material of a window.
pub fn vmt(texture: &str, k: &Kind) -> String {
    let scale = LONG / k.w.max(k.h) as f64;
    let glow = if k.lit { "\t\"$selfillum\" \"1\"\r\n" } else { "" };
    format!("\"LightmappedGeneric\"\r\n{{\r\n\t\"$basetexture\" \"{texture}\"\r\n\t\"$surfaceprop\" \"glass\"\r\n\t\"$decal\" \"1\"\r\n\t\"$decalscale\" \"{scale:.4}\"\r\n{glow}}}\r\n")
}

/// Writes the shelf's windows that are not there yet into `dir` (the pack folder); returns all their materials.
pub fn ensure(dir: &Path, folder: &str) -> Result<Vec<(String, &'static Kind)>, String> {
    let mut out = Vec::new();
    for k in KINDS {
        let m = format!("overlays/{folder}/{}", k.file);
        let vtf = dir.join(format!("materials/{m}.vtf"));
        let vmt_p = dir.join(format!("materials/{m}.vmt"));
        if !vtf.is_file() || !vmt_p.is_file() {
            if let Some(d) = vtf.parent() {
                std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
            }
            // the material file goes last and both under a temporary name first: a write cut short leaves no
            // half file that would count as done next time
            let e = super::vtf::encode(&draw(k));
            for (p, b) in [(&vtf, e.bytes), (&vmt_p, vmt(&m, k).into_bytes())] {
                let part = p.with_extension("rh_part");
                std::fs::write(&part, &b).and_then(|_| std::fs::rename(&part, p)).map_err(|e| {
                    let _ = std::fs::remove_file(&part);
                    format!("{}: {e}", p.display())
                })?;
            }
        }
        out.push((m, k));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lit_glass_glows_and_frame_does_not() {
        let img = draw(&KINDS[1]);
        let mid = img.get_pixel(40, 60).0;
        assert_eq!(mid[3], 255, "lit glass is in the glow mask: {mid:?}");
        assert!(mid[0] > 200, "{mid:?}");
        assert_eq!(img.get_pixel(1, 1).0[3], 0, "the frame stays dark at night");
        let dark = draw(&KINDS[0]);
        assert!(dark.pixels().all(|p| p.0[3] == 255));
        assert!(dark.get_pixel(40, 60).0[0] < 120);
    }
}
