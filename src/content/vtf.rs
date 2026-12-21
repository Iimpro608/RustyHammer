//! Pictures into VTF 7.2 for the game: power-of-two size, a full mip chain, DXT1 (or DXT5 when the picture has
//! alpha). The block coder is a plain bounding-box one with the diagonal picked by covariance; good enough
//! for ground and wall textures, and it keeps the file small.

/// Biggest side a material gets: larger pictures are scaled down, so a dropped photo does not cost the players
/// a 20 MB download.
pub const MAX_SIDE: u32 = 1024;

const FMT_DXT1: u32 = 13;
const FMT_DXT5: u32 = 15;
const FMT_BGR888: u32 = 3;
const FMT_BGRA8888: u32 = 12;
const FLAG_EIGHTBITALPHA: u32 = 0x2000;
const FLAG_NORMAL: u32 = 0x80;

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
/// [`encode_as`] with the alpha channel only when the picture has see-through places.
pub fn encode(rgba: &image::RgbaImage) -> Encoded {
    encode_as(rgba, false)
}

/// Scales a colour picture to `(w, h)` right away, halving first when shrinking far, so a full-size source
/// can be dropped before other maps are decoded.
pub fn fit_color(mut src: image::RgbaImage, w: u32, h: u32) -> image::RgbaImage {
    if src.dimensions() == (w, h) {
        return src;
    }
    while src.width() >= w * 4 && src.height() >= h * 4 {
        src = half(&src);
    }
    if (w, h) == src.dimensions() {
        src
    } else {
        image::imageops::resize(&src, w, h, image::imageops::FilterType::Lanczos3)
    }
}

/// Encodes a colour picture already brought to power-of-two size `(w, h)` by [`fit_color`], using `alpha`
/// measured on the original picture before downsizing.
pub fn encode_fitted(rgba: &image::RgbaImage, alpha: bool, with_alpha: bool) -> Encoded {
    let (w, h) = rgba.dimensions();
    let mut mips: Vec<image::RgbaImage> = vec![rgba.clone()];
    while {
        let l = mips.last().unwrap();
        l.width() > 1 || l.height() > 1
    } {
        let l = mips.last().unwrap();
        mips.push(half(l));
    }
    let dxt5 = alpha || with_alpha;
    let mut bytes = header(w, h, dxt5, mips.len() as u8, reflectivity(&mips[mips.len().saturating_sub(4).min(mips.len() - 1)]));
    for m in mips.iter().rev() {
        bytes.extend(compress(m, dxt5));
    }
    Encoded { bytes, w, h, alpha }
}

/// `with_alpha` keeps an alpha channel even for an opaque picture: `$selfillum` reads its mask from it, and the
/// game turns the glow off for a texture that has none.
pub fn encode_as(rgba: &image::RgbaImage, with_alpha: bool) -> Encoded {
    let (w, h) = (target_side(rgba.width()), target_side(rgba.height()));
    // judged on the picture itself: scaling down can blur a grate's thin holes away
    let alpha = rgba.pixels().any(|p| p.0[3] < 250);
    // a big photo is halved first, so the fine filter only ever spans a few source pixels
    let mut src = std::borrow::Cow::Borrowed(rgba);
    while src.width() >= w * 4 && src.height() >= h * 4 {
        src = std::borrow::Cow::Owned(half(&src));
    }
    let img = if (w, h) == src.dimensions() { src.into_owned() } else { image::imageops::resize(src.as_ref(), w, h, image::imageops::FilterType::Lanczos3) };
    encode_fitted(&img, alpha, with_alpha)
}

/// One sky face, square and a power of two: DXT1 without smaller copies (the sky is always far, the engine
/// never steps down), clamped at the edges so the faces meet without a seam.
pub fn encode_sky(img: &image::RgbaImage) -> Vec<u8> {
    const CLAMP_S: u32 = 0x4;
    const CLAMP_T: u32 = 0x8;
    const NO_MIP: u32 = 0x100;
    const NO_LOD: u32 = 0x200;
    let (w, h) = img.dimensions();
    let mut b = header_of(w, h, CLAMP_S | CLAMP_T | NO_MIP | NO_LOD, FMT_DXT1, 1, 1, reflectivity(img));
    b.extend(compress(img, false));
    b
}

/// Most frames an animation takes: every frame is a whole texture in the map.
pub const MAX_FRAMES: usize = 64;
/// Biggest side of an animation's frame: 64 frames at 1024 would add some 40 MB to the map.
pub const ANIM_MAX_SIDE: u32 = 512;

/// Side of an animation's frame for a picture side.
pub fn anim_side(v: u32) -> u32 {
    target_side(v).min(ANIM_MAX_SIDE)
}

/// A frame scaled to the size the animation stores, as soon as it is read: a long GIF of big frames is never all
/// in memory at full size.
pub fn fit_frame(img: image::RgbaImage) -> image::RgbaImage {
    let (w, h) = (anim_side(img.width()), anim_side(img.height()));
    if img.dimensions() == (w, h) {
        return img;
    }
    let mut src = img;
    while src.width() >= w * 4 && src.height() >= h * 4 {
        src = half(&src);
    }
    image::imageops::resize(&src, w, h, image::imageops::FilterType::Lanczos3)
}

/// Several pictures as the frames of one VTF, for the game's AnimatedTexture. Every frame takes the first one's size;
/// the data runs mip by mip from the smallest, each mip holding all frames in turn, as the engine reads it.
pub fn encode_frames(frames: &[image::RgbaImage], with_alpha: bool) -> Encoded {
    let Some(first) = frames.first() else { return encode_as(&image::RgbaImage::new(4, 4), with_alpha) };
    if frames.len() == 1 {
        return encode_as(first, with_alpha);
    }
    let frames = &frames[..frames.len().min(MAX_FRAMES)];
    let (w, h) = (target_side(first.width()), target_side(first.height()));
    let alpha = frames.iter().any(|f| f.pixels().any(|p| p.0[3] < 250));
    let chains: Vec<Vec<image::RgbaImage>> = frames
        .iter()
        .map(|f| {
            let mut src = std::borrow::Cow::Borrowed(f);
            while src.width() >= w * 4 && src.height() >= h * 4 {
                src = std::borrow::Cow::Owned(half(&src));
            }
            let img = if (w, h) == src.dimensions() { src.into_owned() } else { image::imageops::resize(src.as_ref(), w, h, image::imageops::FilterType::Lanczos3) };
            let mut mips = vec![img];
            while mips.last().is_some_and(|l| l.width() > 1 || l.height() > 1) {
                let next = half(mips.last().unwrap());
                mips.push(next);
            }
            mips
        })
        .collect();
    let dxt5 = alpha || with_alpha;
    let n = chains[0].len();
    let mut bytes = header_of(w, h, if dxt5 { FLAG_EIGHTBITALPHA } else { 0 }, if dxt5 { FMT_DXT5 } else { FMT_DXT1 }, n as u8, frames.len() as u16, reflectivity(&chains[0][n.saturating_sub(4).min(n - 1)]));
    for m in (0..n).rev() {
        for c in &chains {
            bytes.extend(compress(&c[m], dxt5));
        }
    }
    Encoded { bytes, w, h, alpha }
}

/// Sampling and clamping flags a recoloured copy keeps from its original.
pub const KEPT_FLAGS: u32 = 0x1 | 0x2 | 0x4 | 0x8 | 0x10 | 0x100 | 0x200 | 0x400;

/// Frames of a picture into a VTF of exactly their size (faces map a texture by its pixel size, so a copy must not
/// be rescaled): DXT5 when `alpha`, else DXT1, the full mip chain unless `flags` say NOMIP.
pub fn encode_same(frames: &[image::RgbaImage], alpha: bool, flags: u32) -> Vec<u8> {
    let Some(first) = frames.first() else { return encode_same(&[image::RgbaImage::new(4, 4)], alpha, flags) };
    let (w, h) = first.dimensions();
    let flags = flags & KEPT_FLAGS;
    let chains: Vec<Vec<image::RgbaImage>> = frames
        .iter()
        .map(|f| {
            let mut mips = vec![f.clone()];
            while flags & 0x100 == 0 && mips.last().is_some_and(|l| l.width() > 1 || l.height() > 1) {
                let next = half(mips.last().unwrap());
                mips.push(next);
            }
            mips
        })
        .collect();
    let n = chains[0].len();
    let fmt = if alpha { FMT_DXT5 } else { FMT_DXT1 };
    let mut bytes = header_of(w, h, flags | if alpha { FLAG_EIGHTBITALPHA } else { 0 }, fmt, n as u8, frames.len() as u16, reflectivity(&chains[0][n.saturating_sub(4).min(n - 1)]));
    for m in (0..n).rev() {
        for c in &chains {
            bytes.extend(compress(&c[m], alpha));
        }
    }
    bytes
}

/// Biggest side of a generated relief map: it is stored uncompressed (DXT blocks break up the slopes into steps),
/// and at half the colour's detail nobody sees the difference in the game.
pub const NORMAL_MAX_SIDE: u32 = 512;
/// Biggest side of a normal map supplied in a texture set.
pub const SET_NORMAL_MAX_SIDE: u32 = 1024;

/// Power-of-two side for a texture-set normal map: capped at [`SET_NORMAL_MAX_SIDE`], never upscaled above the
/// source picture (aside from tiny pictures under 4 px).
pub fn normal_set_side(v: u32) -> u32 {
    pow2_floor(v.min(SET_NORMAL_MAX_SIDE))
}

/// Brings a picture to `(w, h)`, halving first when shrinking far. Reports whether the size had to change.
pub fn fit_to(rgba: &image::RgbaImage, w: u32, h: u32) -> (image::RgbaImage, bool) {
    if rgba.dimensions() == (w, h) {
        return (rgba.clone(), false);
    }
    let mut src = std::borrow::Cow::Borrowed(rgba);
    while src.width() >= w * 4 && src.height() >= h * 4 {
        src = std::borrow::Cow::Owned(half(&src));
    }
    let img = if (w, h) == src.dimensions() {
        src.into_owned()
    } else {
        image::imageops::resize(src.as_ref(), w, h, image::imageops::FilterType::Triangle)
    };
    (img, true)
}

/// Relief strength the card starts at, and its range: how steep a full black-to-white step in the picture is.
pub const RELIEF_DEFAULT: f32 = 2.0;
pub const RELIEF_RANGE: std::ops::RangeInclusive<f32> = 0.5..=6.0;

/// A tangent-space normal map from the picture's brightness: light parts stand out, dark ones (mortar, cracks) sink.
/// Stored the way the game's own maps are (checked against the stock HL2 bricks and concrete): red leans to the
/// picture's right, green to the picture's bottom, BGR888 with every mip, the normal-map flag set.
pub fn encode_normal(rgba: &image::RgbaImage, strength: f32) -> Encoded {
    encode_normal_with_alpha(rgba, strength, None)
}

/// [`encode_normal`] with an optional 8-bit gloss mask in the alpha channel (BGRA8888 + `EIGHTBITALPHA`).
pub fn encode_normal_with_alpha(rgba: &image::RgbaImage, strength: f32, alpha: Option<&image::RgbaImage>) -> Encoded {
    let (w, h) = (target_side(rgba.width()).min(NORMAL_MAX_SIDE), target_side(rgba.height()).min(NORMAL_MAX_SIDE));
    let img = fit_to(rgba, w, h).0;
    let fitted_alpha = alpha.map(|a| fit_to(a, w, h).0);
    let n0: Vec<([f32; 3], u8)> = match &fitted_alpha {
        Some(a) => normals(&img, strength).into_iter().zip(a.pixels()).map(|(v, p)| (v, p.0[0])).collect(),
        None => normals(&img, strength).into_iter().map(|v| (v, 255)).collect(),
    };
    encode_normal_mips(w, h, n0, fitted_alpha.is_some())
}

/// A tangent-space normal map from a real normal picture: optional green flip (OpenGL -> DirectX),
/// renormalised per pixel after resizing and at every mip level. With `alpha` (an 8-bit gloss mask matching
/// `rgba`'s dimensions) stored as BGRA8888 with `EIGHTBITALPHA`; without it, BGR888. Size is power of two,
/// at most [`SET_NORMAL_MAX_SIDE`], never upscaled above the picture.
pub fn encode_normal_map(rgba: &image::RgbaImage, flip_y: bool, alpha: Option<&[u8]>) -> Encoded {
    let (w, h) = (normal_set_side(rgba.width()), normal_set_side(rgba.height()));
    let with_alpha = alpha.is_some();
    let prepared = match alpha {
        Some(a) => {
            let mut img = rgba.clone();
            for (p, &v) in img.pixels_mut().zip(a.iter()) {
                p.0[3] = v;
            }
            std::borrow::Cow::Owned(img)
        }
        None => std::borrow::Cow::Borrowed(rgba),
    };
    let resized = if prepared.dimensions() == (w, h) {
        prepared
    } else {
        std::borrow::Cow::Owned(fit_to(prepared.as_ref(), w, h).0)
    };
    let n0: Vec<([f32; 3], u8)> = resized
        .pixels()
        .map(|p| {
            let x = p.0[0] as f32 / 255.0 * 2.0 - 1.0;
            let gy = if flip_y { 255 - p.0[1] } else { p.0[1] };
            let y = gy as f32 / 255.0 * 2.0 - 1.0;
            let z = p.0[2] as f32 / 255.0 * 2.0 - 1.0;
            (unit([x, y, z]), p.0[3])
        })
        .collect();
    encode_normal_mips(w, h, n0, with_alpha)
}

fn encode_normal_mips(w: u32, h: u32, n0: Vec<([f32; 3], u8)>, with_alpha: bool) -> Encoded {
    let mut mips = vec![(w, h, n0)];
    while {
        let l = mips.last().unwrap();
        l.0 > 1 || l.1 > 1
    } {
        let (lw, lh, l) = mips.last().unwrap();
        let (nw, nh) = ((lw / 2).max(1), (lh / 2).max(1));
        let mut out = Vec::with_capacity((nw * nh) as usize);
        for y in 0..nh {
            for x in 0..nw {
                let mut s = [0.0f32; 3];
                let mut a = 0u32;
                for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                    let (sx, sy) = ((x * 2 + dx).min(lw - 1), (y * 2 + dy).min(lh - 1));
                    let (v, av) = l[(sy * lw + sx) as usize];
                    for k in 0..3 {
                        s[k] += v[k];
                    }
                    a += av as u32;
                }
                out.push((unit(s), ((a + 2) / 4) as u8));
            }
        }
        mips.push((nw, nh, out));
    }
    let flags = if with_alpha { FLAG_NORMAL | FLAG_EIGHTBITALPHA } else { FLAG_NORMAL };
    let fmt = if with_alpha { FMT_BGRA8888 } else { FMT_BGR888 };
    let mut bytes = header_of(w, h, flags, fmt, mips.len() as u8, 1, [0.5; 3]);
    for (_, _, m) in mips.iter().rev() {
        for (v, a) in m {
            let b = |c: f32| ((c * 0.5 + 0.5) * 255.0).round().clamp(0.0, 255.0) as u8;
            if with_alpha {
                bytes.extend([b(v[2]), b(v[1]), b(v[0]), *a]);
            } else {
                bytes.extend([b(v[2]), b(v[1]), b(v[0])]);
            }
        }
    }
    Encoded { bytes, w, h, alpha: with_alpha }
}

/// Biggest side of an uncompressed MRAO map: 512×512 BGR888 with mips stays ~1 MB while keeping the three
/// independent channels (metalness, roughness, ambient occlusion) free of DXT1 colour-line bleed.
pub const MRAO_MAX_SIDE: u32 = 512;

/// Multi-channel data map (MRAO: metalness in R, roughness in G, ambient occlusion in B) into an uncompressed
/// BGR888 VTF with a full mip chain. Size is power of two, at most [`MRAO_MAX_SIDE`], never upscaled above
/// the picture (aside from tiny pictures under 4 px).
pub fn encode_data(rgba: &image::RgbaImage) -> Encoded {
    let (w, h) = (pow2_floor(rgba.width().min(MRAO_MAX_SIDE)), pow2_floor(rgba.height().min(MRAO_MAX_SIDE)));
    let img = fit_to(rgba, w, h).0;
    let mut mips: Vec<image::RgbaImage> = vec![img];
    while {
        let l = mips.last().unwrap();
        l.width() > 1 || l.height() > 1
    } {
        let l = mips.last().unwrap();
        mips.push(half(l));
    }
    let refl = reflectivity(&mips[mips.len().saturating_sub(4).min(mips.len() - 1)]);
    let mut bytes = header_of(w, h, 0, FMT_BGR888, mips.len() as u8, 1, refl);
    for m in mips.iter().rev() {
        for p in m.pixels() {
            bytes.extend([p.0[2], p.0[1], p.0[0]]);
        }
    }
    Encoded { bytes, w, h, alpha: false }
}

fn unit(v: [f32; 3]) -> [f32; 3] {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l < 1e-6 { [0.0, 0.0, 1.0] } else { [v[0] / l, v[1] / l, v[2] / l] }
}

/// Per-pixel normals (x right, y down the picture, z out of the wall) from a Sobel slope of brightness. The
/// picture wraps at its edges, as it tiles on the wall.
fn normals(img: &image::RgbaImage, strength: f32) -> Vec<[f32; 3]> {
    let (w, h) = (img.width() as i64, img.height() as i64);
    let lum: Vec<f32> = img.pixels().map(|p| (0.299 * p.0[0] as f32 + 0.587 * p.0[1] as f32 + 0.114 * p.0[2] as f32) / 255.0).collect();
    let at = |x: i64, y: i64| lum[(y.rem_euclid(h) * w + x.rem_euclid(w)) as usize];
    // the slope per pixel scales with the picture's size; per texture width it does not, so a 128 and a 512
    // picture of the same wall get the same relief
    let k = strength * (w.max(h) as f32 / 256.0);
    let mut out = Vec::with_capacity((w * h) as usize);
    for y in 0..h {
        for x in 0..w {
            let dx = (at(x + 1, y - 1) + 2.0 * at(x + 1, y) + at(x + 1, y + 1) - at(x - 1, y - 1) - 2.0 * at(x - 1, y) - at(x - 1, y + 1)) / 8.0;
            let dy = (at(x - 1, y + 1) + 2.0 * at(x, y + 1) + at(x + 1, y + 1) - at(x - 1, y - 1) - 2.0 * at(x, y - 1) - at(x + 1, y - 1)) / 8.0;
            out.push(unit([-dx * k, -dy * k, 1.0]));
        }
    }
    out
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
    header_of(w, h, if alpha { FLAG_EIGHTBITALPHA } else { 0 }, if alpha { FMT_DXT5 } else { FMT_DXT1 }, mips, 1, refl)
}

fn header_of(w: u32, h: u32, flags: u32, format: u32, mips: u8, frames: u16, refl: [f32; 3]) -> Vec<u8> {
    let mut b = vec![0u8; 80];
    b[0..4].copy_from_slice(b"VTF\0");
    b[4..8].copy_from_slice(&7u32.to_le_bytes());
    b[8..12].copy_from_slice(&2u32.to_le_bytes());
    b[12..16].copy_from_slice(&80u32.to_le_bytes());
    b[16..18].copy_from_slice(&(w as u16).to_le_bytes());
    b[18..20].copy_from_slice(&(h as u16).to_le_bytes());
    b[20..24].copy_from_slice(&flags.to_le_bytes());
    b[24..26].copy_from_slice(&frames.to_le_bytes());
    for k in 0..3 {
        b[32 + k * 4..36 + k * 4].copy_from_slice(&refl[k].to_le_bytes());
    }
    b[48..52].copy_from_slice(&1.0f32.to_le_bytes());
    b[52..56].copy_from_slice(&format.to_le_bytes());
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
    fn frames_go_into_one_file_and_come_back_in_order() {
        let colours = [[220u8, 20, 20, 255], [20, 220, 20, 255], [20, 20, 220, 255]];
        let frames: Vec<image::RgbaImage> = colours.iter().map(|c| image::RgbaImage::from_pixel(8, 8, image::Rgba(*c))).collect();
        let e = encode_frames(&frames, false);
        assert_eq!(crate::texture::frame_count(&e.bytes), 3);
        for (k, c) in colours.iter().enumerate() {
            let (w, h, px) = crate::texture::frame_rgba(&e.bytes, k as u16).unwrap();
            assert_eq!((w, h), (8, 8));
            let strongest = (0..3).max_by_key(|&i| px[i]).unwrap();
            assert_eq!(strongest, (0..3).max_by_key(|&i| c[i]).unwrap(), "frame {k}: {:?}", &px[..4]);
        }
        // the view's stack: three frames on top of each other, only mips that stay whole blocks
        let (t, n) = crate::texture::load_strip(&e.bytes).unwrap();
        assert_eq!((n, t.width, t.height, t.mip_count), (3, 8, 24, 2));
        assert_eq!(t.data.len(), (8 * 24 / 16 + 4 * 12 / 16) * 8);
        assert!(crate::texture::load_strip(&encode(&frames[0]).bytes).is_none());
    }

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
    fn relief_leans_away_from_the_slope() {
        // a bright vertical band in the middle of a dark picture, a bright horizontal band lower down
        let img = image::RgbaImage::from_fn(64, 64, |x, y| {
            let v = if (24..40).contains(&x) || (44..52).contains(&y) { 230 } else { 30 };
            image::Rgba([v, v, v, 255])
        });
        let e = encode_normal(&img, RELIEF_DEFAULT);
        assert_eq!((e.w, e.h), (64, 64));
        let flags = u32::from_le_bytes(e.bytes[20..24].try_into().unwrap());
        let fmt = u32::from_le_bytes(e.bytes[52..56].try_into().unwrap());
        assert_eq!((flags & FLAG_NORMAL, fmt), (FLAG_NORMAL, FMT_BGR888));
        assert_eq!(e.bytes.len(), 80 + (1..=64u32).filter(|s| s.is_power_of_two()).map(|s| (s * s * 3) as usize).sum::<usize>());
        let (w, _, px) = crate::texture::load_rgba(&e.bytes).expect("own relief map reads back");
        let at = |x: u32, y: u32| &px[((y * w + x) * 4) as usize..((y * w + x) * 4 + 3) as usize];
        // left edge of the band climbs to the right: the normal leans left (red low); right edge the other way
        assert!(at(23, 10)[0] < 110 && at(40, 10)[0] > 146, "{:?} {:?}", at(23, 10), at(40, 10));
        // top edge of the lower band climbs downwards: green (down the picture) low; bottom edge high
        assert!(at(10, 43)[1] < 110 && at(10, 52)[1] > 146, "{:?} {:?}", at(10, 43), at(10, 52));
        // flat parts face straight out
        let f = at(4, 20);
        assert!((f[0] as i32 - 128).abs() <= 2 && (f[1] as i32 - 128).abs() <= 2 && f[2] > 250, "{f:?}");
    }

    #[test]
    fn relief_stays_small_and_uncompressed() {
        let e = encode_normal(&image::RgbaImage::from_pixel(2000, 1000, image::Rgba([100, 100, 100, 255])), RELIEF_DEFAULT);
        assert_eq!((e.w, e.h), (512, 512));
        assert_eq!(u32::from_le_bytes(e.bytes[52..56].try_into().unwrap()), FMT_BGR888);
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

    #[test]
    fn normal_map_preserves_vectors_flips_opengl_green_and_keeps_alpha() {
        // unit vector (0.4, 0.6, sqrt(1 - 0.52)) encoded as RGB8
        let nz = (1.0f32 - 0.4 * 0.4 - 0.6 * 0.6).sqrt();
        let enc = |c: f32| ((c * 0.5 + 0.5) * 255.0).round() as u8;
        let (r, g, b) = (enc(0.4), enc(0.6), enc(nz));
        let src = image::RgbaImage::from_pixel(16, 16, image::Rgba([r, g, b, 255]));

        // DirectX without alpha: BGR888, NORMAL flag only, green unchanged
        let dx = encode_normal_map(&src, false, None);
        assert_eq!((dx.w, dx.h, dx.alpha), (16, 16, false));
        assert_eq!(u32::from_le_bytes(dx.bytes[20..24].try_into().unwrap()), FLAG_NORMAL);
        assert_eq!(u32::from_le_bytes(dx.bytes[52..56].try_into().unwrap()), FMT_BGR888);
        assert_eq!(dx.bytes[56], 5);
        let (w, h, px) = crate::texture::load_rgba(&dx.bytes).expect("BGR888 normal reads back");
        assert_eq!((w, h), (16, 16));
        assert!((px[0] as i32 - r as i32).abs() <= 1 && (px[1] as i32 - g as i32).abs() <= 1 && (px[2] as i32 - b as i32).abs() <= 1 && px[3] == 255, "{:?}", &px[..4]);
        let td = crate::texture::load(&dx.bytes).ok().expect("BGR888 normal loads for GPU");
        assert_eq!((td.width, td.height, td.mip_count), (16, 16, 5));

        // OpenGL with alpha gloss mask: BGRA8888, NORMAL | EIGHTBITALPHA, green flipped, alpha intact
        let mut mask = vec![0u8; 16 * 16];
        for y in 0..16 {
            for x in 0..16 {
                mask[y * 16 + x] = if x < 8 { 40 } else { 210 };
            }
        }
        let gl = encode_normal_map(&src, true, Some(&mask));
        assert_eq!((gl.w, gl.h, gl.alpha), (16, 16, true));
        assert_eq!(u32::from_le_bytes(gl.bytes[20..24].try_into().unwrap()), FLAG_NORMAL | FLAG_EIGHTBITALPHA);
        assert_eq!(u32::from_le_bytes(gl.bytes[52..56].try_into().unwrap()), FMT_BGRA8888);
        assert_eq!(gl.bytes[56], 5);
        let (w, h, px) = crate::texture::load_rgba(&gl.bytes).expect("BGRA8888 normal reads back");
        assert_eq!((w, h), (16, 16));
        let fg = 255 - g;
        let left = &px[0..4];
        let right = &px[10 * 4..10 * 4 + 4];
        assert!((left[0] as i32 - r as i32).abs() <= 1 && (left[1] as i32 - fg as i32).abs() <= 1 && (left[2] as i32 - b as i32).abs() <= 1 && left[3] == 40, "{left:?}");
        assert_eq!(right[3], 210, "{right:?}");
        let td = crate::texture::load(&gl.bytes).ok().expect("BGRA8888 normal loads for GPU");
        assert_eq!((td.width, td.height, td.mip_count), (16, 16, 5));
        assert!(td.src_format == source_vtf::ImageFormat::Bgra8888);
    }

    #[test]
    fn normal_map_non_power_of_two_never_upscales_and_has_right_mips() {
        let src = image::RgbaImage::from_pixel(300, 200, image::Rgba([128, 128, 255, 255]));
        let e = encode_normal_map(&src, false, None);
        assert_eq!((e.w, e.h), (256, 128));
        assert_eq!(e.bytes[56], 9);
        let td = crate::texture::load(&e.bytes).ok().expect("256x128 normal loads");
        assert_eq!((td.width, td.height, td.mip_count), (256, 128, 9));

        let (same, changed) = fit_to(&image::RgbaImage::new(64, 64), 64, 64);
        assert!(!changed && same.dimensions() == (64, 64));
        let (resized, changed) = fit_to(&src, 256, 128);
        assert!(changed && resized.dimensions() == (256, 128));

        let mrao = image::RgbaImage::from_pixel(32, 16, image::Rgba([200, 120, 240, 255]));
        let d = encode_data(&mrao);
        assert_eq!((d.w, d.h, d.alpha), (32, 16, false));
        assert_eq!(u32::from_le_bytes(d.bytes[52..56].try_into().unwrap()), FMT_BGR888);
        assert_eq!(d.bytes[56], 6);
        let (_, _, px) = crate::texture::load_rgba(&d.bytes).expect("BGR888 data map reads back");
        assert_eq!(&px[..4], &[200, 120, 240, 255]);
    }

    #[test]
    fn mrao_data_map_is_uncompressed_bgr888_capped_at_512_with_no_channel_bleed() {
        // One 4×4 block holding all four combinations of roughness 0/255 (G) and occlusion 0/255 (B):
        // DXT1 cannot represent all four corners of a 2D square on one line, so BGR888 must read back exactly.
        let combos: [[u8; 4]; 4] = [
            [0, 0, 0, 255],
            [64, 0, 255, 255],
            [128, 255, 0, 255],
            [255, 255, 255, 255],
        ];
        let block = image::RgbaImage::from_fn(4, 4, |x, y| image::Rgba(combos[((y % 2) * 2 + (x % 2)) as usize]));
        let enc = encode_data(&block);
        assert_eq!((enc.w, enc.h), (4, 4));
        assert_eq!(u32::from_le_bytes(enc.bytes[52..56].try_into().unwrap()), FMT_BGR888);
        assert_eq!(enc.bytes[56], 3);
        let (w, h, px) = crate::texture::load_rgba(&enc.bytes).expect("BGR888 MRAO reads back");
        assert_eq!((w, h), (4, 4));
        for y in 0..4 {
            for x in 0..4 {
                let o = ((y * 4 + x) * 4) as usize;
                let want = combos[((y % 2) * 2 + (x % 2)) as usize];
                assert_eq!(&px[o..o + 4], &want, "pixel ({x},{y})");
            }
        }
        // Larger inputs cap at 512 on a side
        let big = image::RgbaImage::from_pixel(1024, 1024, image::Rgba([10, 200, 250, 255]));
        let enc_big = encode_data(&big);
        assert_eq!((enc_big.w, enc_big.h), (512, 512));
        assert_eq!(u32::from_le_bytes(enc_big.bytes[52..56].try_into().unwrap()), FMT_BGR888);
    }
}
