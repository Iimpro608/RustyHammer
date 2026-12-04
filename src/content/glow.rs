//! Own textures marked «Светится в темноте» light what is around them in the build, not only themselves: vrad reads
//! `<map>.rad` beside the map it lights (the game's vrad and vrad++ alike) and turns every face of a material listed
//! there into a light. `$selfillum` alone only brightens the face in the game, it casts nothing.

use std::collections::BTreeSet;
use std::path::Path;

use crate::vfs::{Vfs, normalize};

/// Light per unit of a face fully covered by its glowing part: a lit sign, not a lamp.
const BRIGHTNESS: f32 = 200.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Glow {
    pub material: String,
    pub rgb: [u8; 3],
    pub brightness: u32,
}

/// Materials on the faces of the map's blocks (overlays cast nothing in vrad). A name with a space is left out:
/// vrad reads a `.rad` line only to the first space.
pub fn face_materials(vmf: &str) -> BTreeSet<String> {
    fn walk(nodes: &[crate::kv::Node], out: &mut BTreeSet<String>) {
        for n in nodes {
            if n.key.eq_ignore_ascii_case("side") {
                if let Some(v) = n.get("material").map(|v| v.trim()).filter(|v| !v.is_empty() && !v.contains(char::is_whitespace)) {
                    out.insert(normalize(v).trim_start_matches("materials/").to_string());
                }
            } else if !n.children().is_empty() {
                walk(n.children(), out);
            }
        }
    }
    let mut out = BTreeSet::new();
    walk(&crate::kv::parse(vmf), &mut out);
    out
}
/// Where the map's reflection points stand, as vbsp writes them into the names of the materials it patches for them.
pub fn cubemaps(vmf: &str) -> Vec<[i64; 3]> {
    crate::kv::parse(vmf)
        .iter()
        .filter(|n| n.key.eq_ignore_ascii_case("entity") && n.get("classname").is_some_and(|c| c.trim().eq_ignore_ascii_case("env_cubemap")))
        .filter_map(|n| {
            let v: Vec<f64> = n.get("origin")?.split_whitespace().filter_map(|s| s.parse().ok()).collect();
            (v.len() == 3).then(|| [v[0].trunc() as i64, v[1].trunc() as i64, v[2].trunc() as i64])
        })
        .collect()
}

/// The light of one own glowing material: the mean colour of its glowing part (where the alpha is opaque), as bright
/// as that part is large.
pub fn of_material(vfs: &Vfs, material: &str) -> Option<Glow> {
    if !crate::material::is_own(vfs, material) {
        return None;
    }
    let d = crate::material::resolve(vfs, material);
    if !d.selfillum {
        return None;
    }
    let (_, _, px) = crate::texture::load_rgba(&vfs.read(d.base.as_ref()?)?)?;
    let (rgb, cover) = glow_colour(&px)?;
    Some(Glow { material: material.to_string(), rgb, brightness: (BRIGHTNESS * cover).round().max(10.0) as u32 })
}

/// Mean colour of the opaque part (scaled so its brightest channel is full) and the share of the picture it covers.
pub fn glow_colour(rgba: &[u8]) -> Option<([u8; 3], f32)> {
    let (mut s, mut w) = ([0.0f64; 3], 0.0f64);
    for p in rgba.chunks_exact(4) {
        let a = p[3] as f64 / 255.0;
        for k in 0..3 {
            s[k] += p[k] as f64 * a;
        }
        w += a;
    }
    let n = (rgba.len() / 4).max(1) as f64;
    if w < 1e-6 {
        return None;
    }
    let mean = s.map(|c| c / w);
    let top = mean.iter().cloned().fold(1.0, f64::max);
    Some((mean.map(|c| (c / top * 255.0).round().clamp(0.0, 255.0) as u8), (w / n) as f32))
}

/// The lines of `<map>.rad`.
pub fn rad_text(glows: &[Glow]) -> String {
    // no comment line: not every vrad skips one
    let mut t = String::new();
    for g in glows {
        t += &format!("{} {} {} {} {}\r\n", g.material, g.rgb[0], g.rgb[1], g.rgb[2], g.brightness);
    }
    t
}

/// Writes `<base>.rad` for the map at `<base>.vmf` when an own glowing texture is on its faces; removes a stale one
/// otherwise. Returns what glows.
pub fn write_beside(base: &Path, vfs: &Vfs) -> Result<Vec<Glow>, String> {
    let vmf = std::fs::read_to_string(base.with_extension("vmf")).map_err(|e| format!("{}: {e}", base.display()))?;
    let mut glows: Vec<Glow> = face_materials(&vmf).iter().filter_map(|m| of_material(vfs, m)).collect();
    // a shiny face gets vbsp's copy of its material for the nearest reflection point, and the game's vrad looks
    // the light up by that copy's name: one line per point, the ones no face got are never asked for
    let map = base.file_stem().map(|s| s.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    let points = cubemaps(&vmf);
    for g in glows.clone() {
        if crate::material::resolve(vfs, &g.material).shine > 0.0 {
            for p in &points {
                glows.push(Glow { material: format!("maps/{map}/{}_{}_{}_{}", g.material, p[0], p[1], p[2]), ..g.clone() });
            }
        }
    }
    let rad = base.with_extension("rad");
    if glows.is_empty() {
        let _ = std::fs::remove_file(&rad);
    } else {
        std::fs::write(&rad, rad_text(&glows)).map_err(|e| format!("{}: {e}", rad.display()))?;
    }
    Ok(glows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_faces_materials_and_not_the_rest() {
        let vmf = "world\n{\n\t\"classname\" \"worldspawn\"\n\tsolid\n\t{\n\t\tside {\n\t\t\t\"id\" \"1\"\n\t\t\t\"material\" \"MYTEX_A/Sign\"\n\t\t\tdispinfo\n\t\t\t{\n\t\t\t\t\"material\" \"no/such\"\n\t\t\t}\n\t\t}\n\t\tside\n\t\t{\n\t\t\t\"material\" \"brick/brickwall001a\" // the old wall\n\t\t}\n\t\tside\n\t\t{\n\t\t\t\"material\" \"my tex/with space\"\n\t\t}\n\t}\n}\nentity\n{\n\t\"classname\" \"info_overlay\"\n\t\"material\" \"overlays/x\"\n}\n";
        let m: Vec<String> = face_materials(vmf).into_iter().collect();
        assert_eq!(m, vec!["brick/brickwall001a", "mytex_a/sign"]);
    }

    #[test]
    fn reflection_points_as_vbsp_names_them() {
        let vmf = "entity\n{\n\t\"classname\" \"env_cubemap\"\n\t\"origin\" \"256 -12.5 128\"\n}\nentity\n{\n\t\"classname\" \"light\"\n\t\"origin\" \"1 2 3\"\n}\n";
        assert_eq!(cubemaps(vmf), vec![[256, -12, 128]]);
    }

    #[test]
    fn the_glowing_part_gives_the_colour_and_the_strength() {
        // a quarter is an opaque orange sign, the rest transparent
        let mut px = Vec::new();
        for i in 0..16 {
            px.extend_from_slice(if i < 4 { &[200, 100, 0, 255] } else { &[0, 0, 255, 0] });
        }
        let (rgb, cover) = glow_colour(&px).unwrap();
        assert_eq!(rgb, [255, 128, 0]);
        assert!((cover - 0.25).abs() < 1e-6);
        assert!(glow_colour(&[10, 10, 10, 0]).is_none());
        let t = rad_text(&[Glow { material: "mytex_a/sign".into(), rgb, brightness: 50 }]);
        assert!(t.lines().any(|l| l == "mytex_a/sign 255 128 0 50"), "{t}");
    }
}
