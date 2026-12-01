//! Pictures into VTF 7.2 for the game: power-of-two size, a full mip chain, DXT1 (or DXT5 when the picture has
//! alpha). The block coder is a plain bounding-box one with the diagonal picked by covariance; good enough
//! for ground and wall textures, and it keeps the file small.

/// Biggest side a material gets: larger pictures are scaled down, so a dropped photo does not cost the players
/// a 20 MB download.
pub const MAX_SIDE: u32 = 1024;

const FMT_DXT1: u32 = 13;
const FMT_DXT5: u32 = 15;
const FLAG_EIGHTBITALPHA: u32 = 0x2000;

pub struct Encoded {
    pub bytes: Vec<u8>,
    pub w: u32,
    pub h: u32,
    pub alpha: bool,
}

/// The largest power of two not above `v`, at least 4.
fn pow2_floor(v: u32) -> u32 {
    let mut p = 4;
    while p <= v / 2 {
        p *= 2;
    }
    p
}

/// Side for a picture side: the nearest power of two (rounding 0.75 up), capped.
pub fn target_side(v: u32) -> u32 {
    let v = v.clamp(4, MAX_SIDE * 2);
    let lo = pow2_floor(v);
    let s = if (v as f32) >= lo as f32 * 1.5 { lo * 2 } else { lo };
    s.min(MAX_SIDE)
}

/// RGBA8 picture of any size into a VTF.
pub fn encode(rgba: &image::RgbaImage) -> Encoded {
    let (w, h) = (target_side(rgba.width()), target_side(rgba.height()));
    // judged on the picture itself: scaling down can blur a grate's thin holes away
    let alpha = rgba.pixels().any(|p| p.0[3] < 250);
    // a big photo is halved first, so the fine filter only ever spans a few source pixels
    let mut src = std::borrow::Cow::Borrowed(rgba);
    while src.width() >= w * 4 && src.height() >= h * 4 {
        src = std::borrow::Cow::Owned(half(&src));
    }
    let img = if (w, h) == src.dimensions() { src.into_owned() } else { image::imageops::resize(src.as_ref(), w, h, image::imageops::FilterType::Lanczos3) };
    let mut mips: Vec<image::RgbaImage> = vec![img];
    while {
        let l = mips.last().unwrap();
        l.width() > 1 || l.height() > 1
    } {
        let l = mips.last().unwrap();
        mips.push(half(l));
    }
    let mut bytes = header(w, h, alpha, mips.len() as u8, reflectivity(&mips[mips.len().saturating_sub(4).min(mips.len() - 1)]));
    for m in mips.iter().rev() {
        bytes.extend(compress(m, alpha));
    }
    Encoded { bytes, w, h, alpha }
}

fn half(src: &image::RgbaImage) -> image::RgbaImage {
    let (w, h) = ((src.width() / 2).max(1), (src.height() / 2).max(1));
    let mut out = image::RgbaImage::new(w, h);
    for y in 0..h {
        for x in 0..w {
            let mut acc = [0u32; 4];
            let mut n = 0;
            for dy in 0..2 {
                for dx in 0..2 {
                    let (sx, sy) = ((x * 2 + dx).min(src.width() - 1), (y * 2 + dy).min(src.height() - 1));
                    let p = src.get_pixel(sx, sy).0;
                    for k in 0..4 {
                        acc[k] += p[k] as u32;
                    }
                    n += 1;
                }
            }
            out.put_pixel(x, y, image::Rgba([(acc[0] / n) as u8, (acc[1] / n) as u8, (acc[2] / n) as u8, (acc[3] / n) as u8]));
        }
    }
    out
}

/// Mean colour in linear light, as vrad bounces it.
fn reflectivity(img: &image::RgbaImage) -> [f32; 3] {
    let mut m = [0.0f64; 3];
    let n = (img.width() * img.height()).max(1) as f64;
    for p in img.pixels() {
        for k in 0..3 {
            m[k] += (p.0[k] as f64 / 255.0).powf(2.2) / n;
        }
    }
    [m[0] as f32, m[1] as f32, m[2] as f32]
}

fn header(w: u32, h: u32, alpha: bool, mips: u8, refl: [f32; 3]) -> Vec<u8> {
    let mut b = vec![0u8; 80];
    b[0..4].copy_from_slice(b"VTF\0");
    b[4..8].copy_from_slice(&7u32.to_le_bytes());
    b[8..12].copy_from_slice(&2u32.to_le_bytes());
    b[12..16].copy_from_slice(&80u32.to_le_bytes());
    b[16..18].copy_from_slice(&(w as u16).to_le_bytes());
    b[18..20].copy_from_slice(&(h as u16).to_le_bytes());
    b[20..24].copy_from_slice(&(if alpha { FLAG_EIGHTBITALPHA } else { 0 }).to_le_bytes());
    b[24..26].copy_from_slice(&1u16.to_le_bytes());
    for k in 0..3 {
        b[32 + k * 4..36 + k * 4].copy_from_slice(&refl[k].to_le_bytes());
    }
    b[48..52].copy_from_slice(&1.0f32.to_le_bytes());
    b[52..56].copy_from_slice(&(if alpha { FMT_DXT5 } else { FMT_DXT1 }).to_le_bytes());
    b[56] = mips;
    // no low-res thumbnail: the engine takes format -1 with size 0
    b[57..61].copy_from_slice(&u32::MAX.to_le_bytes());
    b[63..65].copy_from_slice(&1u16.to_le_bytes());
    b
}

fn to565(c: [f32; 3]) -> u16 {
    let r = (c[0].clamp(0.0, 255.0) * 31.0 / 255.0).round() as u16;
    let g = (c[1].clamp(0.0, 255.0) * 63.0 / 255.0).round() as u16;
    let b = (c[2].clamp(0.0, 255.0) * 31.0 / 255.0).round() as u16;
    (r << 11) | (g << 5) | b
}

fn from565(v: u16) -> [f32; 3] {
    let r = ((v >> 11) & 31) as f32;
    let g = ((v >> 5) & 63) as f32;
    let b = (v & 31) as f32;
    [r * 255.0 / 31.0, g * 255.0 / 63.0, b * 255.0 / 31.0]
}

fn dist(a: [f32; 3], b: [f32; 3]) -> f32 {
    (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)
}

/// One 4×4 block of colour into DXT1 colour bits (always the four-colour mode).
fn color_block(px: &[[u8; 4]; 16]) -> [u8; 8] {
    let c: Vec<[f32; 3]> = px.iter().map(|p| [p[0] as f32, p[1] as f32, p[2] as f32]).collect();
    let mut lo = [255.0f32; 3];
    let mut hi = [0.0f32; 3];
    let mut mean = [0.0f32; 3];
    for p in &c {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
            mean[k] += p[k] / 16.0;
        }
    }
    // the box diagonal that follows the colours: flip green and blue against red when they run the other way
    let (mut crg, mut crb) = (0.0f32, 0.0f32);
    for p in &c {
        crg += (p[0] - mean[0]) * (p[1] - mean[1]);
        crb += (p[0] - mean[0]) * (p[2] - mean[2]);
    }
    let mut a = hi;
    let mut b = lo;
    if crg < 0.0 {
        std::mem::swap(&mut a[1], &mut b[1]);
    }
    if crb < 0.0 {
        std::mem::swap(&mut a[2], &mut b[2]);
    }
    // pull the ends in a little: the extremes are rarely the best palette ends
    for k in 0..3 {
        let inset = (a[k] - b[k]) / 16.0;
        a[k] -= inset;
        b[k] += inset;
    }
    let (mut c0, mut c1) = (to565(a), to565(b));
    if c0 < c1 {
        std::mem::swap(&mut c0, &mut c1);
    }
    let mut out = [0u8; 8];
    out[0..2].copy_from_slice(&c0.to_le_bytes());
    out[2..4].copy_from_slice(&c1.to_le_bytes());
    if c0 == c1 {
        return out;
    }
    let (e0, e1) = (from565(c0), from565(c1));
    let pal = [e0, e1, [(2.0 * e0[0] + e1[0]) / 3.0, (2.0 * e0[1] + e1[1]) / 3.0, (2.0 * e0[2] + e1[2]) / 3.0], [(e0[0] + 2.0 * e1[0]) / 3.0, (e0[1] + 2.0 * e1[1]) / 3.0, (e0[2] + 2.0 * e1[2]) / 3.0]];
    let mut bits: u32 = 0;
    for (i, p) in c.iter().enumerate() {
        let best = (0..4).min_by(|x, y| dist(*p, pal[*x]).total_cmp(&dist(*p, pal[*y]))).unwrap() as u32;
        bits |= best << (i * 2);
    }
    out[4..8].copy_from_slice(&bits.to_le_bytes());
    out
}

fn alpha_block(px: &[[u8; 4]; 16]) -> [u8; 8] {
    let a0 = px.iter().map(|p| p[3]).max().unwrap();
    let a1 = px.iter().map(|p| p[3]).min().unwrap();
    let mut out = [0u8; 8];
    out[0] = a0;
    out[1] = a1;
    if a0 == a1 {
        return out;
    }
    let pal: Vec<f32> = (0..8)
        .map(|i| match i {
            0 => a0 as f32,
            1 => a1 as f32,
            k => ((8 - k) as f32 * a0 as f32 + (k - 1) as f32 * a1 as f32) / 7.0,
        })
        .collect();
    let mut bits: u64 = 0;
    for (i, p) in px.iter().enumerate() {
        let a = p[3] as f32;
        let best = (0..8).min_by(|x, y| (a - pal[*x]).abs().total_cmp(&(a - pal[*y]).abs())).unwrap() as u64;
        bits |= best << (i * 3);
    }
    out[2..8].copy_from_slice(&bits.to_le_bytes()[..6]);
    out
}

fn compress(img: &image::RgbaImage, alpha: bool) -> Vec<u8> {
    let (w, h) = (img.width(), img.height());
    let (bw, bh) = (w.div_ceil(4), h.div_ceil(4));
    let mut out = Vec::with_capacity((bw * bh * if alpha { 16 } else { 8 }) as usize);
    for by in 0..bh {
        for bx in 0..bw {
            let mut px = [[0u8; 4]; 16];
            for y in 0..4 {
                for x in 0..4 {
                    // small mips repeat their pixels to fill the block
                    let (sx, sy) = ((bx * 4 + x).min(w - 1), (by * 4 + y).min(h - 1));
                    px[(y * 4 + x) as usize] = img.get_pixel(sx, sy).0;
                }
            }
            if alpha {
                out.extend(alpha_block(&px));
            }
            out.extend(color_block(&px));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sides() {
        assert_eq!(target_side(1000), 1024);
        assert_eq!(target_side(700), 512);
        assert_eq!(target_side(4000), 1024);
        assert_eq!(target_side(3), 4);
        assert_eq!(target_side(256), 256);
        assert_eq!(target_side(u32::MAX), 1024);
        assert_eq!(target_side(1), 4);
    }

    #[test]
    fn edge_sizes() {
        // 1×1, a thin strip, and a grate whose one-pixel holes a downscale would blur away
        for (w, h) in [(1, 1), (1, 300), (5, 3)] {
            let e = encode(&image::RgbaImage::from_pixel(w, h, image::Rgba([10, 200, 30, 255])));
            assert!(!e.alpha && e.w >= 4 && e.h >= 4 && e.w.is_power_of_two() && e.h.is_power_of_two(), "{w}×{h}");
            let (rw, rh, px) = crate::texture::load_rgba(&e.bytes).unwrap();
            assert_eq!((rw, rh), (e.w, e.h));
            assert!(px.chunks(4).all(|p| p[1] > 180), "{w}×{h}");
        }
        let grate = image::RgbaImage::from_fn(4000, 4000, |x, y| image::Rgba([90, 90, 90, if x % 9 == 0 && y % 9 == 0 { 0 } else { 255 }]));
        let e = encode(&grate);
        assert!(e.alpha && e.w == 1024);
    }

    #[test]
    fn reads_back() {
        let mut img = image::RgbaImage::new(300, 130);
        for (x, y, p) in img.enumerate_pixels_mut() {
            *p = image::Rgba([(x % 256) as u8, (y * 2) as u8, 90, 255]);
        }
        let e = encode(&img);
        assert_eq!((e.w, e.h), (256, 128));
        assert!(!e.alpha);
        let (w, h, px) = crate::texture::load_rgba(&e.bytes).expect("own VTF reads back");
        assert_eq!((w, h), (256, 128));
        // the colour survives the block coder within a few steps
        let at = |x: u32, y: u32| &px[((y * w + x) * 4) as usize..((y * w + x) * 4 + 4) as usize];
        let p = at(100, 40);
        assert!((p[2] as i32 - 90).abs() < 12, "{p:?}");
        assert!((p[1] as i32 - 80 * 130 / 128).abs() < 24, "{p:?}");
    }

    #[test]
    fn alpha_goes_dxt5() {
        let mut img = image::RgbaImage::new(64, 64);
        for (x, _, p) in img.enumerate_pixels_mut() {
            *p = image::Rgba([200, 100, 50, if x < 32 { 0 } else { 255 }]);
        }
        let e = encode(&img);
        assert!(e.alpha);
        let (_, _, px) = crate::texture::load_rgba(&e.bytes).unwrap();
        assert!(px[3] < 10 && px[(40 * 4 + 3) as usize] > 245);
    }
}
