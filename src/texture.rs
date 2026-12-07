//! VTF to GPU-ready pixel data. Block-compressed formats go to the GPU as they are;
//! everything else is expanded to RGBA8 on the CPU.

use source_vtf::{ImageFormat, Vtf};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum GpuFormat {
    Bc1,
    Bc2,
    Bc3,
    Bc4,
    Bc5,
    Rgba8,
}

pub struct TexData {
    pub width: u32,
    pub height: u32,
    /// Size of the full-resolution image in the file, used for brush texture mapping.
    pub src_width: u32,
    pub src_height: u32,
    pub format: GpuFormat,
    pub mip_count: u32,
    /// Mips from largest to smallest, tightly packed (wgpu mip-major order).
    pub data: Vec<u8>,
    pub src_format: ImageFormat,
    /// Data, not colour (a relief map): uploaded without the sRGB curve.
    pub linear: bool,
}

/// Largest mip uploaded; bigger images drop their top levels.
const MAX_DIM: u32 = 2048;

#[derive(Debug)]
pub enum TexError {
    Parse(String),
    Unsupported(ImageFormat),
}

pub fn header_size(bytes: &[u8]) -> Option<(u32, u32)> {
    let v = Vtf::from_bytes(bytes).ok()?;
    Some((v.header.width as u32, v.header.height as u32))
}

pub fn load(bytes: &[u8]) -> Result<TexData, TexError> {
    load_max(bytes, MAX_DIM)
}

/// Decodes a VTF skipping mip levels larger than `max_dim` without reading or decoding them.
pub fn load_max(bytes: &[u8], max_dim: u32) -> Result<TexData, TexError> {
    let vtf = Vtf::from_bytes(bytes).map_err(|e| TexError::Parse(e.to_string()))?;
    let h = &vtf.header;
    let fmt = h.image_format;
    let mip_count = h.mip_count.max(1);
    let src_w = h.width as u32;
    let src_h = h.height as u32;

    let gpu = match fmt {
        ImageFormat::Dxt1 | ImageFormat::Dxt1OneBitAlpha => Some(GpuFormat::Bc1),
        ImageFormat::Dxt3 => Some(GpuFormat::Bc2),
        ImageFormat::Dxt5 => Some(GpuFormat::Bc3),
        ImageFormat::Ati1n => Some(GpuFormat::Bc4),
        ImageFormat::Ati2n => Some(GpuFormat::Bc5),
        _ => None,
    };

    let limit = max_dim.max(1);
    let mut first = 0u8;
    while first + 1 < mip_count {
        let (w, hh, _) = h.mip_dimensions(first);
        if (w as u32) <= limit && (hh as u32) <= limit {
            break;
        }
        first += 1;
    }

    let (w0, h0, _) = h.mip_dimensions(first);
    if (w0 as u32) > limit || (h0 as u32) > limit {
        // File has too few mips to satisfy the cap: decode the smallest stored mip and box-halve on CPU.
        let img = vtf.subresource(first, 0, 0, 0).map_err(|e| TexError::Parse(e.to_string()))?;
        let mut w = img.width as u32;
        let mut hh = img.height as u32;
        let mut rgba = to_rgba(fmt, w as usize, hh as usize, img.data)
            .ok_or(TexError::Unsupported(fmt))?;
        while w > limit || hh > limit {
            (w, hh, rgba) = half_rgba(w, hh, &rgba);
        }
        let (out_w, out_h) = (w, hh);
        let mut data = rgba;
        let mut levels = 1u32;
        let mut cur_w = out_w;
        let mut cur_h = out_h;
        let mut prev_start = 0usize;
        while cur_w > 1 || cur_h > 1 {
            let (nw, nh, next) = half_rgba(cur_w, cur_h, &data[prev_start..]);
            prev_start = data.len();
            data.extend_from_slice(&next);
            cur_w = nw;
            cur_h = nh;
            levels += 1;
        }
        return Ok(TexData {
            width: out_w,
            height: out_h,
            src_width: src_w,
            src_height: src_h,
            format: GpuFormat::Rgba8,
            mip_count: levels,
            data,
            src_format: fmt,
            linear: false,
        });
    }
    let block_ok = w0 % 4 == 0 && h0 % 4 == 0;

    let mut data = Vec::new();
    let mut levels = 0u32;
    match gpu {
        Some(g) if block_ok => {
            for m in first..mip_count {
                let img = vtf.subresource(m, 0, 0, 0).map_err(|e| TexError::Parse(e.to_string()))?;
                data.extend_from_slice(img.data);
                levels += 1;
            }
            Ok(TexData {
                width: w0 as u32,
                height: h0 as u32,
                src_width: src_w,
                src_height: src_h,
                format: g,
                mip_count: levels,
                data,
                src_format: fmt,
                linear: false,
            })
        }
        _ => {
            for m in first..mip_count {
                let img = vtf.subresource(m, 0, 0, 0).map_err(|e| TexError::Parse(e.to_string()))?;
                let rgba = to_rgba(fmt, img.width as usize, img.height as usize, img.data)
                    .ok_or(TexError::Unsupported(fmt))?;
                data.extend_from_slice(&rgba);
                levels += 1;
            }
            Ok(TexData {
                width: w0 as u32,
                height: h0 as u32,
                src_width: src_w,
                src_height: src_h,
                format: GpuFormat::Rgba8,
                mip_count: levels,
                data,
                src_format: fmt,
                linear: false,
            })
        }
    }
}

fn expand565(v: u16) -> [u8; 3] {
    let r = ((v >> 11) & 31) as u8;
    let g = ((v >> 5) & 63) as u8;
    let b = (v & 31) as u8;
    [(r << 3) | (r >> 2), (g << 2) | (g >> 4), (b << 3) | (b >> 2)]
}

fn bc_decode(fmt: ImageFormat, w: usize, h: usize, d: &[u8]) -> Option<Vec<u8>> {
    let mut px = vec![0u32; w * h];
    let r = match fmt {
        ImageFormat::Dxt1 => texture2ddecoder::decode_bc1(d, w, h, &mut px),
        ImageFormat::Dxt1OneBitAlpha => texture2ddecoder::decode_bc1a(d, w, h, &mut px),
        ImageFormat::Dxt3 => texture2ddecoder::decode_bc2(d, w, h, &mut px),
        ImageFormat::Dxt5 => texture2ddecoder::decode_bc3(d, w, h, &mut px),
        ImageFormat::Ati1n => texture2ddecoder::decode_bc4(d, w, h, &mut px),
        ImageFormat::Ati2n => texture2ddecoder::decode_bc5(d, w, h, &mut px),
        _ => return None,
    };
    r.ok()?;
    let mut out = Vec::with_capacity(w * h * 4);
    for p in px {
        let [b, g, r, a] = p.to_le_bytes();
        out.extend_from_slice(&[r, g, b, a]);
    }
    Some(out)
}

fn to_rgba(fmt: ImageFormat, w: usize, h: usize, d: &[u8]) -> Option<Vec<u8>> {
    let n = w * h;
    let mut out = Vec::with_capacity(n * 4);
    let need = |bpp: usize| d.len() >= n * bpp;
    use ImageFormat as F;
    match fmt {
        F::Dxt1 | F::Dxt1OneBitAlpha | F::Dxt3 | F::Dxt5 | F::Ati1n | F::Ati2n => {
            return bc_decode(fmt, w, h, d);
        }
        F::Rgba8888 if need(4) => out.extend_from_slice(&d[..n * 4]),
        F::Bgra8888 if need(4) => {
            for c in d[..n * 4].chunks_exact(4) {
                out.extend_from_slice(&[c[2], c[1], c[0], c[3]]);
            }
        }
        F::Bgrx8888 if need(4) => {
            for c in d[..n * 4].chunks_exact(4) {
                out.extend_from_slice(&[c[2], c[1], c[0], 255]);
            }
        }
        F::Rgbx8888 if need(4) => {
            for c in d[..n * 4].chunks_exact(4) {
                out.extend_from_slice(&[c[0], c[1], c[2], 255]);
            }
        }
        F::Abgr8888 if need(4) => {
            for c in d[..n * 4].chunks_exact(4) {
                out.extend_from_slice(&[c[3], c[2], c[1], c[0]]);
            }
        }
        F::Argb8888 if need(4) => {
            for c in d[..n * 4].chunks_exact(4) {
                out.extend_from_slice(&[c[1], c[2], c[3], c[0]]);
            }
        }
        F::Rgb888 | F::Rgb888Bluescreen if need(3) => {
            for c in d[..n * 3].chunks_exact(3) {
                let a = if fmt == F::Rgb888Bluescreen && c == [0, 0, 255] { 0 } else { 255 };
                out.extend_from_slice(&[c[0], c[1], c[2], a]);
            }
        }
        F::Bgr888 | F::Bgr888Bluescreen if need(3) => {
            for c in d[..n * 3].chunks_exact(3) {
                let a = if fmt == F::Bgr888Bluescreen && c == [255, 0, 0] { 0 } else { 255 };
                out.extend_from_slice(&[c[2], c[1], c[0], a]);
            }
        }
        F::I8 if need(1) => {
            for &v in &d[..n] {
                out.extend_from_slice(&[v, v, v, 255]);
            }
        }
        F::Ia88 if need(2) => {
            for c in d[..n * 2].chunks_exact(2) {
                out.extend_from_slice(&[c[0], c[0], c[0], c[1]]);
            }
        }
        F::A8 if need(1) => {
            for &v in &d[..n] {
                out.extend_from_slice(&[255, 255, 255, v]);
            }
        }
        F::Rgb565 if need(2) => {
            for c in d[..n * 2].chunks_exact(2) {
                let [r, g, b] = expand565(u16::from_le_bytes([c[0], c[1]]));
                out.extend_from_slice(&[r, g, b, 255]);
            }
        }
        F::Bgr565 if need(2) => {
            for c in d[..n * 2].chunks_exact(2) {
                let [b, g, r] = expand565(u16::from_le_bytes([c[0], c[1]]));
                out.extend_from_slice(&[r, g, b, 255]);
            }
        }
        F::Bgra4444 if need(2) => {
            for c in d[..n * 2].chunks_exact(2) {
                let v = u16::from_le_bytes([c[0], c[1]]);
                let e = |x: u16| ((x & 15) as u8) * 17;
                out.extend_from_slice(&[e(v >> 8), e(v >> 4), e(v), e(v >> 12)]);
            }
        }
        F::Bgra5551 | F::Bgrx5551 if need(2) => {
            for c in d[..n * 2].chunks_exact(2) {
                let v = u16::from_le_bytes([c[0], c[1]]);
                let e = |x: u16| {
                    let x = (x & 31) as u8;
                    (x << 3) | (x >> 2)
                };
                let a = if fmt == F::Bgrx5551 || v & 0x8000 != 0 { 255 } else { 0 };
                out.extend_from_slice(&[e(v >> 10), e(v >> 5), e(v), a]);
            }
        }
        _ => return None,
    }
    Some(out)
}

/// Largest mip as RGBA8, whatever the stored format.
pub fn load_rgba(bytes: &[u8]) -> Option<(u32, u32, Vec<u8>)> {
    let vtf = Vtf::from_bytes(bytes).ok()?;
    let img = vtf.subresource(0, 0, 0, 0).ok()?;
    let (w, h) = (img.width as usize, img.height as usize);
    let rgba = to_rgba(vtf.header.image_format, w, h, img.data)?;
    Some((w as u32, h as u32, rgba))
}

/// Frames of an animated texture (1 for a still one).
pub fn frame_count(bytes: &[u8]) -> u32 {
    Vtf::from_bytes(bytes).map(|v| v.header.frame_count.max(1) as u32).unwrap_or(1)
}

/// One frame's largest mip as RGBA8.
pub fn frame_rgba(bytes: &[u8], frame: u16) -> Option<(u32, u32, Vec<u8>)> {
    let vtf = Vtf::from_bytes(bytes).ok()?;
    let img = vtf.subresource(0, frame, 0, 0).ok()?;
    let (w, h) = (img.width as usize, img.height as usize);
    let rgba = to_rgba(vtf.header.image_format, w, h, img.data)?;
    Some((w as u32, h as u32, rgba))
}

/// Every frame of an animated texture stacked top to bottom in one picture, frame 0 on top: the view picks the frame
/// by where it reads. Only mips whose stack is exactly the halved one before go up, and for block formats only
/// whole blocks; a frame size that does not fit blocks goes up as RGBA8.
/// None for a still texture.
pub fn load_strip(bytes: &[u8]) -> Option<(TexData, u32)> {
    let vtf = Vtf::from_bytes(bytes).ok()?;
    let h = &vtf.header;
    let frames = h.frame_count.max(1);
    if frames < 2 {
        return None;
    }
    let fmt = h.image_format;
    let mut gpu = match fmt {
        ImageFormat::Dxt1 | ImageFormat::Dxt1OneBitAlpha => Some(GpuFormat::Bc1),
        ImageFormat::Dxt3 => Some(GpuFormat::Bc2),
        ImageFormat::Dxt5 => Some(GpuFormat::Bc3),
        _ => None,
    };
    let mip_count = h.mip_count.max(1);
    let mut first = 0u8;
    while first + 1 < mip_count {
        let (w, hh, _) = h.mip_dimensions(first);
        if (w as u32) <= MAX_DIM && (hh as u32) * frames as u32 <= MAX_DIM * 4 {
            break;
        }
        first += 1;
    }
    let (w0, h0, _) = h.mip_dimensions(first);
    let n = frames as u32;
    if w0 % 4 != 0 || h0 % 4 != 0 {
        gpu = None;
    }
    let mut data = Vec::new();
    let mut levels = 0u32;
    for m in first..mip_count {
        let (w, hh, _) = h.mip_dimensions(m);
        let l = (m - first) as u32;
        // the GPU halves the whole stack: each frame must be exactly its share of it
        let whole = w as u32 == (w0 as u32 >> l).max(1) && hh as u32 * n == ((h0 as u32 * n) >> l).max(1);
        let blocks = gpu.is_none() || (w % 4 == 0 && hh % 4 == 0);
        if !whole || !blocks || (gpu.is_some() && (w < 4 || hh < 4)) {
            break;
        }
        for f in 0..frames {
            let img = vtf.subresource(m, f, 0, 0).ok()?;
            match gpu {
                Some(_) => data.extend_from_slice(img.data),
                None => data.extend(to_rgba(fmt, img.width as usize, img.height as usize, img.data)?),
            }
        }
        levels += 1;
    }
    if levels == 0 {
        return None;
    }
    let t = TexData {
        width: w0 as u32,
        height: h0 as u32 * frames as u32,
        src_width: h.width as u32,
        src_height: h.height as u32,
        format: gpu.unwrap_or(GpuFormat::Rgba8),
        mip_count: levels,
        data,
        src_format: fmt,
        linear: false,
    };
    Some((t, frames as u32))
}

/// The first mip no larger than `max` across, as RGBA8, and the full size of the texture.
pub fn load_small_rgba(bytes: &[u8], max: u32) -> Option<(u32, u32, Vec<u8>, (u32, u32))> {
    let vtf = Vtf::from_bytes(bytes).ok()?;
    let h = &vtf.header;
    let mip_count = h.mip_count.max(1);
    let mut m = 0u8;
    while m + 1 < mip_count {
        let (w, hh, _) = h.mip_dimensions(m);
        if (w as u32) <= max && (hh as u32) <= max {
            break;
        }
        m += 1;
    }
    let img = vtf.subresource(m, 0, 0, 0).ok()?;
    let (w, hh) = (img.width as usize, img.height as usize);
    let rgba = to_rgba(h.image_format, w, hh, img.data)?;
    Some((w as u32, hh as u32, rgba, (h.width as u32, h.height as u32)))
}

/// Width and height from a VTF header, without decoding anything.
pub fn vtf_size(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 20 || &bytes[..4] != b"VTF\0" {
        return None;
    }
    let w = u16::from_le_bytes([bytes[16], bytes[17]]) as u32;
    let h = u16::from_le_bytes([bytes[18], bytes[19]]) as u32;
    (w > 0 && h > 0).then_some((w, h))
}

fn half_rgba(w: u32, h: u32, src: &[u8]) -> (u32, u32, Vec<u8>) {
    let nw = (w / 2).max(1);
    let nh = (h / 2).max(1);
    let mut out = vec![0u8; (nw * nh * 4) as usize];
    let (w, h, nw_u, nh_u) = (w as usize, h as usize, nw as usize, nh as usize);
    for y in 0..nh_u {
        let y0 = (y * 2).min(h - 1);
        let y1 = (y * 2 + 1).min(h - 1);
        for x in 0..nw_u {
            let x0 = (x * 2).min(w - 1);
            let x1 = (x * 2 + 1).min(w - 1);
            let i00 = (y0 * w + x0) * 4;
            let i10 = (y0 * w + x1) * 4;
            let i01 = (y1 * w + x0) * 4;
            let i11 = (y1 * w + x1) * 4;
            let o = (y * nw_u + x) * 4;
            for c in 0..4 {
                let s = src[i00 + c] as u32 + src[i10 + c] as u32 + src[i01 + c] as u32 + src[i11 + c] as u32;
                out[o + c] = ((s + 2) >> 2) as u8;
            }
        }
    }
    (nw, nh, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn single_mip_rgba_vtf(w: u16, h: u16, px: &[u8]) -> Vec<u8> {
        let mut b = vec![0u8; 80];
        b[0..4].copy_from_slice(b"VTF\0");
        b[4..8].copy_from_slice(&7u32.to_le_bytes());
        b[8..12].copy_from_slice(&2u32.to_le_bytes());
        b[12..16].copy_from_slice(&80u32.to_le_bytes());
        b[16..18].copy_from_slice(&w.to_le_bytes());
        b[18..20].copy_from_slice(&h.to_le_bytes());
        b[24..26].copy_from_slice(&1u16.to_le_bytes());
        b[48..52].copy_from_slice(&1.0f32.to_le_bytes());
        // ImageFormat::Rgba8888 = 0
        b[52..56].copy_from_slice(&0u32.to_le_bytes());
        b[56] = 1;
        b[57..61].copy_from_slice(&u32::MAX.to_le_bytes());
        b[63..65].copy_from_slice(&1u16.to_le_bytes());
        b.extend_from_slice(px);
        b
    }

    #[test]
    fn load_max_downsizes_single_mip_textures_to_the_cap() {
        let mut px = Vec::with_capacity(512 * 512 * 4);
        for y in 0..512u32 {
            for x in 0..512u32 {
                let hi = (x + y) % 2 == 0;
                px.extend_from_slice(if hi { &[200, 100, 255, 200] } else { &[100, 200, 255, 100] });
            }
        }
        let vtf = single_mip_rgba_vtf(512, 512, &px);
        let t = load_max(&vtf, 256).ok().expect("1-mip RGBA VTF loads");
        assert_eq!((t.width, t.height), (256, 256));
        assert_eq!((t.src_width, t.src_height), (512, 512));
        assert_eq!(t.format, GpuFormat::Rgba8);
        assert_eq!(t.mip_count, 9);
        assert_eq!(&t.data[0..4], &[150, 150, 255, 150]);

        // Compressed 1-mip VTF (as sky faces are written) is also capped on CPU.
        let sky = crate::content::vtf::encode_sky(&image::RgbaImage::from_pixel(512, 512, image::Rgba([128, 128, 255, 255])));
        let ts = load_max(&sky, 256).ok().expect("1-mip DXT1 VTF loads");
        assert_eq!((ts.width, ts.height), (256, 256));
        assert_eq!((ts.src_width, ts.src_height), (512, 512));
        assert_eq!(ts.format, GpuFormat::Rgba8);

        // Full-mip VTF stays block-compressed without CPU decoding.
        let full = crate::content::vtf::encode_as(&image::RgbaImage::from_pixel(512, 512, image::Rgba([128, 128, 255, 255])), true).bytes;
        let tf = load_max(&full, 256).ok().expect("full-mip DXT5 VTF loads");
        assert_eq!((tf.width, tf.height), (256, 256));
        assert_eq!(tf.format, GpuFormat::Bc3);
    }
}
