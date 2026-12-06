//! «Сделать свою копию» of a game material: its picture taken out of the game files, its colour turned, and a
//! material of «Мои текстуры» that keeps every other line of the original (relief, shine, footsteps) and its
//! references to the game's other textures.

use crate::kv::{Node, Value};

/// Colour of a copy: hue turned by degrees, saturation and lightness as factors (1 = as it was).
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Tone {
    pub hue: f32,
    pub saturation: f32,
    pub light: f32,
}

impl Default for Tone {
    fn default() -> Self {
        Tone { hue: 0.0, saturation: 1.0, light: 1.0 }
    }
}

impl Tone {
    pub fn is_plain(&self) -> bool {
        *self == Tone::default()
    }

    /// Turns the colour of RGBA pixels in place; alpha stays.
    pub fn apply(&self, px: &mut [u8]) {
        if self.is_plain() {
            return;
        }
        for p in px.chunks_exact_mut(4) {
            let (h, s, v) = hsv([p[0] as f32 / 255.0, p[1] as f32 / 255.0, p[2] as f32 / 255.0]);
            let rgb = rgb((h + self.hue).rem_euclid(360.0), (s * self.saturation).clamp(0.0, 1.0), (v * self.light).clamp(0.0, 1.0));
            for i in 0..3 {
                p[i] = (rgb[i] * 255.0).round() as u8;
            }
        }
    }
}

fn hsv(c: [f32; 3]) -> (f32, f32, f32) {
    let max = c[0].max(c[1]).max(c[2]);
    let min = c[0].min(c[1]).min(c[2]);
    let d = max - min;
    let h = if d <= 0.0 {
        0.0
    } else if max == c[0] {
        60.0 * ((c[1] - c[2]) / d).rem_euclid(6.0)
    } else if max == c[1] {
        60.0 * ((c[2] - c[0]) / d + 2.0)
    } else {
        60.0 * ((c[0] - c[1]) / d + 4.0)
    };
    (h, if max > 0.0 { d / max } else { 0.0 }, max)
}

fn rgb(h: f32, s: f32, v: f32) -> [f32; 3] {
    let c = v * s;
    let x = c * (1.0 - ((h / 60.0).rem_euclid(2.0) - 1.0).abs());
    let m = v - c;
    let (r, g, b) = match (h / 60.0) as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    [r + m, g + m, b + m]
}

/// The original's text with its own picture in place of `$basetexture`, in its blocks for other DirectX levels too.
/// `shader` and `params` are the original with its patches applied ([`crate::material::as_written`]).
pub fn copy_vmt(shader: &str, params: &[Node], base: &str) -> String {
    let mut out = format!("\"{shader}\"\r\n{{\r\n");
    let mut put = false;
    for n in params {
        put |= n.key.eq_ignore_ascii_case("$basetexture");
        write_node(&mut out, n, 1, base);
    }
    if !put {
        out += &format!("\t\"$basetexture\" \"{base}\"\r\n");
    }
    out + "}\r\n"
}

fn write_node(out: &mut String, n: &Node, depth: usize, base: &str) {
    let tabs = "\t".repeat(depth);
    let q = |s: &str| s.replace('"', "'");
    match &n.value {
        Value::Str(_) if n.key.eq_ignore_ascii_case("$basetexture") => *out += &format!("{tabs}\"$basetexture\" \"{base}\"\r\n"),
        Value::Str(s) => *out += &format!("{tabs}\"{}\" \"{}\"\r\n", q(&n.key), q(s)),
        Value::Block(c) => {
            *out += &format!("{tabs}\"{}\"\r\n{tabs}{{\r\n", q(&n.key));
            for k in c {
                write_node(out, k, depth + 1, base);
            }
            *out += &format!("{tabs}}}\r\n");
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turned_colour_keeps_grey_and_alpha() {
        let mut px = vec![200, 40, 40, 255, 128, 128, 128, 77];
        Tone { hue: 120.0, saturation: 1.0, light: 1.0 }.apply(&mut px);
        // red turned a third of the way round is green; grey has no hue to turn
        assert_eq!(&px[..4], &[40, 200, 40, 255]);
        assert_eq!(&px[4..], &[128, 128, 128, 77]);
        let mut px = vec![200, 100, 50, 255];
        Tone { hue: 0.0, saturation: 0.0, light: 0.5 }.apply(&mut px);
        assert_eq!(px, vec![100, 100, 100, 255]);
    }

    #[test]
    fn the_copy_keeps_the_original_lines() {
        let nodes = crate::kv::parse("\"LightmappedGeneric\"\n{\n\"$basetexture\" \"brick/brickwall001a\"\n\"$bumpmap\" \"brick/brickwall001a_normal\"\n\"$surfaceprop\" \"brick\"\n\"Proxies\" { \"TextureScroll\" { \"texturescrollvar\" \"$basetexturetransform\" } }\n}\n");
        let root = &nodes[0];
        let t = copy_vmt("LightmappedGeneric", root.children(), "mytex_x/brick_red");
        let back = crate::kv::parse(&t);
        let r = &back[0];
        assert_eq!(r.get("$basetexture"), Some("mytex_x/brick_red"));
        assert_eq!(r.get("$bumpmap"), Some("brick/brickwall001a_normal"));
        assert_eq!(r.get("$surfaceprop"), Some("brick"));
        assert!(r.block("proxies").and_then(|p| p.block("texturescroll")).is_some(), "{t}");
        // a block for older cards keeps its lines, its picture is the copy too
        let nodes = crate::kv::parse("\"LightmappedGeneric\"\n{\n\"$basetexture\" \"a/b\"\n\"<dx90\" { \"$basetexture\" \"a/b_dx8\" \"$envmap\" \"env_cubemap\" }\n}\n");
        let t = copy_vmt("lightmappedgeneric", nodes[0].children(), "mytex_x/b");
        let back = crate::kv::parse(&t);
        let old = back[0].block("<dx90").expect(&t);
        assert_eq!(old.get("$basetexture"), Some("mytex_x/b"));
        assert_eq!(old.get("$envmap"), Some("env_cubemap"));
    }
}
