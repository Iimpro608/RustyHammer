//! Paint that grows from the joints: the second texture of a two-texture blend comes first into the low places of
//! the first (the joints of a wall, the cracks of a rock) and covers the stones only with more paint, with a sharp
//! edge instead of a see-through film.
//!
//! In the game this is `$blendmodulatetexture` of WorldVertexTransition (LightmappedGeneric in DX9, and its port in
//! the DX12 mod, which lists the same parameter). Per pixel the shader does
//!     minb = saturate(m.g - m.r); maxb = saturate(m.g + m.r); blend = smoothstep(minb, maxb, vertex alpha)
//! with `m` read at the base texture's own coordinates passed through `$blendmasktransform`, without the sRGB
//! curve: green is the paint at which a texel turns, red half the width of the turn. The DX12 mod's `PBR_Brush`
//! has no such parameter, so a blend drawn through its PBR companion stays smooth. wf.wgsl repeats [`weight`].

/// Steps of the «Переход» slider; 0 is the smooth blend, without a modulation texture.
pub const LEVELS: u8 = 4;

/// Half the width of the turn at level 1..=LEVELS; None at 0.
pub fn half_width(level: u8) -> Option<f32> {
    const HALF: [f32; LEVELS as usize] = [0.3, 0.18, 0.1, 0.05];
    (level > 0).then(|| HALF[(level.min(LEVELS) - 1) as usize])
}

/// Red and green of a texel at height `h` (0 the bottom of a joint, 1 the top of a stone), turn half-width `r`.
/// The turn stays inside paint 0..1: unpainted is all the first texture, full paint all the second.
pub fn texel(h: f32, r: f32) -> [u8; 2] {
    let r = r.clamp(0.0, 0.5);
    let g = r + h.clamp(0.0, 1.0) * (1.0 - 2.0 * r);
    [(r * 255.0).round() as u8, (g * 255.0).round() as u8]
}

/// How much of the second texture shows at vertex paint `alpha` (0..1) over a texel of `red`, `green` (0..1): what
/// the game's shader and wf.wgsl do, kept here to test the texels against.
#[cfg(test)]
pub fn weight(alpha: f32, red: f32, green: f32) -> f32 {
    let lo = (green - red).clamp(0.0, 1.0);
    let hi = (green + red).clamp(0.0, 1.0);
    if hi - lo < 1e-4 {
        return if alpha >= hi { 1.0 } else { 0.0 };
    }
    let t = ((alpha - lo) / (hi - lo)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Heights 0..1 of an RGBA picture: its alpha when that is a height map, else its brightness (joints lie in shade).
/// Stretched so the lowest and the highest 2 % reach 0 and 1: pictures that use a narrow band behave the same.
pub fn heights(rgba: &[u8], from_alpha: bool) -> Vec<f32> {
    let raw: Vec<u8> = rgba
        .chunks_exact(4)
        .map(|p| if from_alpha { p[3] } else { ((p[0] as u32 * 77 + p[1] as u32 * 150 + p[2] as u32 * 29) >> 8) as u8 })
        .collect();
    let mut hist = [0usize; 256];
    for v in &raw {
        hist[*v as usize] += 1;
    }
    let cut = raw.len() / 50;
    let at = |from_top: bool| {
        let mut n = 0;
        let order: Box<dyn Iterator<Item = usize>> = if from_top { Box::new((0..256).rev()) } else { Box::new(0..256) };
        for i in order {
            n += hist[i];
            if n > cut {
                return i as f32;
            }
        }
        if from_top { 255.0 } else { 0.0 }
    };
    let (lo, hi) = (at(false), at(true));
    let span = (hi - lo).max(1.0);
    raw.iter().map(|v| ((*v as f32 - lo) / span).clamp(0.0, 1.0)).collect()
}

/// The modulation picture of `heights` (`w` × `h`) at `level`, blue left empty.
pub fn picture(w: u32, h: u32, heights: &[f32], level: u8) -> image::RgbaImage {
    let r = half_width(level).unwrap_or(0.5);
    let mut img = image::RgbaImage::new(w, h);
    for (p, v) in img.pixels_mut().zip(heights) {
        let [red, green] = texel(*v, r);
        *p = image::Rgba([red, green, 0, 255]);
    }
    img
}

/// The VTF of [`picture`]: uncompressed, since block compression smears thin joints, at most 512 across, with mips.
pub fn vtf(w: u32, h: u32, heights: &[f32], level: u8) -> Vec<u8> {
    crate::content::vtf::encode_data(&picture(w, h, heights, level)).bytes
}

/// The level written into the name of a modulation texture this editor made (`…/seams_<name>_<level>_<hash>`).
pub fn level_of(tex: &str) -> Option<u8> {
    let leaf = tex.rsplit('/').next()?;
    let leaf = leaf.strip_suffix(".vtf").unwrap_or(leaf);
    let rest = leaf.strip_prefix("seams_")?;
    let mut parts = rest.rsplitn(3, '_');
    let hash = parts.next()?;
    let level = parts.next()?;
    parts.next()?;
    (hash.len() == 6 && hash.bytes().all(|b| b.is_ascii_hexdigit())).then_some(())?;
    level.parse::<u8>().ok().filter(|l| (1..=LEVELS).contains(l))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texels_put_the_turn_inside_the_paint() {
        let r = half_width(LEVELS).unwrap();
        assert_eq!(texel(0.0, r), [13, 13]);
        assert_eq!(texel(1.0, r), [13, 242]);
        assert_eq!(texel(0.5, r), [13, 128]);
        // the smoothest level still turns within 0..1
        let soft = half_width(1).unwrap();
        assert_eq!(texel(0.0, soft), [77, 77]);
        assert_eq!(texel(1.0, soft), [77, 179]);
        assert_eq!(half_width(0), None);
    }

    fn at(alpha: f32, h: f32, level: u8) -> f32 {
        let [r, g] = texel(h, half_width(level).unwrap());
        weight(alpha, r as f32 / 255.0, g as f32 / 255.0)
    }

    #[test]
    fn joints_take_paint_first_and_stones_last() {
        for level in 1..=LEVELS {
            for h in [0.0, 0.3, 0.7, 1.0] {
                assert_eq!(at(0.0, h, level), 0.0, "no paint, no moss (level {level}, h {h})");
                assert!(at(1.0, h, level) > 0.999, "full paint covers all (level {level}, h {h})");
            }
        }
        // a third of the paint: joints full, stone tops bare, and sharp
        assert!(at(0.3, 0.0, LEVELS) > 0.99);
        assert!(at(0.3, 0.1, LEVELS) > 0.99);
        assert!(at(0.3, 0.8, LEVELS) < 0.01);
        assert!(at(0.6, 0.4, LEVELS) > 0.99 && at(0.6, 0.9, LEVELS) < 0.01);
        // more paint never shows less
        for h in [0.1, 0.5, 0.9] {
            let mut last = 0.0;
            for k in 0..=20 {
                let w = at(k as f32 / 20.0, h, 2);
                assert!(w + 1e-6 >= last);
                last = w;
            }
        }
    }

    #[test]
    fn equal_edges_step_instead_of_dividing_by_nothing() {
        assert_eq!(weight(0.4, 0.0, 0.5), 0.0);
        assert_eq!(weight(0.6, 0.0, 0.5), 1.0);
    }

    #[test]
    fn heights_come_from_alpha_or_brightness_and_fill_the_range() {
        let mut px = Vec::new();
        for k in 0..100u32 {
            let v = 60 + k as u8;
            px.extend([v, v, v, 255 - v]);
        }
        let by_alpha = heights(&px, true);
        let by_light = heights(&px, false);
        assert!(by_alpha[0] > 0.99 && by_alpha[99] < 0.01, "alpha high where it is high");
        assert!(by_light[0] < 0.01 && by_light[99] > 0.99, "dark is low");
        let img = picture(10, 10, &by_light, LEVELS);
        assert_eq!(img.get_pixel(0, 0).0, [13, 13, 0, 255]);
        let v = vtf(10, 10, &by_light, LEVELS);
        assert_eq!(&v[..4], b"VTF\0");
    }

    #[test]
    fn the_shader_repeats_the_same_turn() {
        let wgsl = include_str!("wf.wgsl");
        assert!(wgsl.contains("let bm_lo = clamp(bm.g - bm.r, 0.0, 1.0);"), "wf.wgsl blend turn");
        assert!(wgsl.contains("let bm_hi = clamp(bm.g + bm.r, 0.0, 1.0);"), "wf.wgsl blend turn");
    }

    #[test]
    fn levels_read_back_from_names() {
        assert_eq!(level_of("rh_map/seams_bricks_3_a1b2c3"), Some(3));
        assert_eq!(level_of("rh_map/seams_old_brick_wall_4_00ff00"), Some(4));
        assert_eq!(level_of("materials/rh_map/seams_bricks_2_a1b2c3.vtf"), Some(2));
        assert_eq!(level_of("rh_map/seams_bricks_9_a1b2c3"), None);
        assert_eq!(level_of("rh_map/blend_a_b_a1b2c3"), None);
    }
}
