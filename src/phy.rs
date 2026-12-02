//! Collision shapes of studio models from their .phy files: the convex pieces (IVP compact ledges) of a
//! single-body model and its mass. Points come out in the model's own frame in Bevy axes and metres, the frame
//! the physics drop works in.

/// One body made of convex pieces.
#[derive(Clone, Debug, Default)]
pub struct Shape {
    pub hulls: Vec<Vec<[f32; 3]>>,
    /// Kilograms, from the text after the bodies; 0 when it does not say.
    pub mass: f32,
}

fn i32_at(b: &[u8], at: usize) -> Option<i32> {
    b.get(at..at + 4).map(|s| i32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn u32_at(b: &[u8], at: usize) -> Option<u32> {
    i32_at(b, at).map(|v| v as u32)
}

fn i16_at(b: &[u8], at: usize) -> Option<i16> {
    b.get(at..at + 2).map(|s| i16::from_le_bytes([s[0], s[1]]))
}

fn f32_at(b: &[u8], at: usize) -> Option<f32> {
    u32_at(b, at).map(f32::from_bits)
}

const SURFACE: usize = 48;
const NODE: usize = 28;
const LEDGE: usize = 16;
const TRI: usize = 16;
/// Most convex pieces and points one model may have; more is not a real model.
const MAX_HULLS: usize = 1024;
const MAX_POINTS: usize = 65_536;

/// The points of one ledge, IVP metres turned into Bevy axes: IVP's y points down and its z is Source's y.
fn ledge_points(b: &[u8], at: usize) -> Option<Vec<[f32; 3]>> {
    let points = at.checked_add_signed(i32_at(b, at)? as isize)?;
    let n = i16_at(b, at + 12)?;
    if n <= 0 || n > 4096 {
        return None;
    }
    let mut idx: Vec<u32> = Vec::new();
    for t in 0..n as usize {
        for e in 0..3 {
            let edge = u32_at(b, at + LEDGE + t * TRI + 4 + e * 4)?;
            idx.push(edge & 0xffff);
        }
    }
    idx.sort_unstable();
    idx.dedup();
    let mut out = Vec::with_capacity(idx.len());
    for i in idx {
        let p = points + i as usize * 16;
        let (x, y, z) = (f32_at(b, p)?, f32_at(b, p + 4)?, f32_at(b, p + 8)?);
        if !(x.is_finite() && y.is_finite() && z.is_finite()) || x.abs() > 1e4 || y.abs() > 1e4 || z.abs() > 1e4 {
            return None;
        }
        out.push([x, -y, -z]);
    }
    (out.len() >= 4).then_some(out)
}

/// The leaf ledges of a compact surface starting at `s`, by its ledge tree; a ledge two leaves point at is read once.
fn surface_hulls(b: &[u8], s: usize) -> Option<Vec<Vec<[f32; 3]>>> {
    if b.get(s + 44..s + 48) != Some(b"IVPS".as_slice()) {
        return None;
    }
    let root = s.checked_add_signed(i32_at(b, s + 32)? as isize)?;
    let mut out: Vec<Vec<[f32; 3]>> = Vec::new();
    let mut ledges = std::collections::HashSet::new();
    let mut points = 0;
    let mut stack = vec![root];
    let mut seen = 0;
    while let Some(node) = stack.pop() {
        seen += 1;
        if seen > 100_000 || node + NODE > b.len() {
            return None;
        }
        let right = i32_at(b, node)?;
        if right == 0 {
            let ledge = node.checked_add_signed(i32_at(b, node + 4)? as isize)?;
            if ledges.insert(ledge) {
                let pts = ledge_points(b, ledge)?;
                points += pts.len();
                if out.len() >= MAX_HULLS || points > MAX_POINTS {
                    return None;
                }
                out.push(pts);
            }
        } else {
            stack.push(node.checked_add_signed(right as isize)?);
            stack.push(node + NODE);
        }
    }
    Some(out)
}

/// The shape of a model with one body; None for a ragdoll (several bodies, each on its own bone), an unknown
/// layout or broken data.
pub fn parse(bytes: &[u8]) -> Option<Shape> {
    let head = i32_at(bytes, 0)? as usize;
    let count = i32_at(bytes, 8)?;
    if count != 1 || head < 16 {
        return None;
    }
    let size = i32_at(bytes, head)? as usize;
    let body = head + 4;
    let data = bytes.get(body..body.checked_add(size)?)?;
    let surface = if data.get(0..4) == Some(b"VPHY".as_slice()) {
        // modelType 0 is the compact surface; anything else is not read
        if i16_at(data, 6)? != 0 {
            return None;
        }
        28
    } else {
        0
    };
    if data.len() < surface + SURFACE {
        return None;
    }
    let hulls = surface_hulls(data, surface)?;
    if hulls.is_empty() {
        return None;
    }
    let text = String::from_utf8_lossy(&bytes[body + size..]);
    Some(Shape { hulls, mass: mass_of(&text) })
}

fn mass_of(text: &str) -> f32 {
    let mut m = 0.0;
    let mut rest = text;
    while let Some(i) = rest.find("\"mass\"") {
        rest = &rest[i + 6..];
        let v: String = rest.trim_start().trim_start_matches('"').chars().take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '-').collect();
        m += v.parse::<f32>().unwrap_or(0.0);
    }
    m
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A .phy of one box `half` metres each way, as studiomdl lays it out: header, VPHY, compact surface, the
    /// ledge with its twelve triangles, its eight points, one tree node, then the text.
    pub fn box_phy(half: [f32; 3], mass: f32, vphy: bool) -> Vec<u8> {
        let mut s: Vec<u8> = Vec::new();
        let tris: [[u32; 3]; 12] = [[0, 1, 2], [1, 3, 2], [4, 6, 5], [5, 6, 7], [0, 4, 1], [1, 4, 5], [2, 3, 6], [3, 7, 6], [0, 2, 4], [2, 6, 4], [1, 5, 3], [3, 5, 7]];
        let ledge_at = SURFACE;
        let points_at = ledge_at + LEDGE + tris.len() * TRI;
        let node_at = points_at + 8 * 16;
        s.extend([0u8; SURFACE]);
        s[32..36].copy_from_slice(&(node_at as i32).to_le_bytes());
        s[44..48].copy_from_slice(b"IVPS");
        s.extend(((points_at - ledge_at) as i32).to_le_bytes());
        s.extend(0i32.to_le_bytes());
        s.extend(0u32.to_le_bytes());
        s.extend((tris.len() as i16).to_le_bytes());
        s.extend(0i16.to_le_bytes());
        for t in tris {
            s.extend(0u32.to_le_bytes());
            for p in t {
                s.extend(p.to_le_bytes());
            }
        }
        for i in 0..8 {
            let c = |k: usize, bit: usize| if i & bit != 0 { half[k] } else { -half[k] };
            for v in [c(0, 1), c(1, 2), c(2, 4), 0.0] {
                s.extend(v.to_le_bytes());
            }
        }
        s.extend(0i32.to_le_bytes());
        s.extend(((ledge_at as i64 - node_at as i64) as i32).to_le_bytes());
        s.extend([0u8; NODE - 8]);
        let mut solid = Vec::new();
        if vphy {
            solid.extend(b"VPHY");
            solid.extend(0x100i16.to_le_bytes());
            solid.extend(0i16.to_le_bytes());
            solid.extend((s.len() as i32).to_le_bytes());
            solid.extend([0u8; 16]);
        }
        solid.extend(s);
        let mut out = Vec::new();
        out.extend(16i32.to_le_bytes());
        out.extend(0i32.to_le_bytes());
        out.extend(1i32.to_le_bytes());
        out.extend(0i32.to_le_bytes());
        out.extend((solid.len() as i32).to_le_bytes());
        out.extend(solid);
        out.extend(format!("solid {{\n\"index\" \"0\"\n\"mass\" \"{mass:.6}\"\n}}\n").as_bytes());
        out
    }

    #[test]
    fn a_box_reads_back_in_bevy_axes() {
        for vphy in [true, false] {
            let s = parse(&box_phy([0.5, 0.25, 1.0], 40.0, vphy)).unwrap();
            assert_eq!(s.hulls.len(), 1);
            assert_eq!(s.hulls[0].len(), 8);
            assert!((s.mass - 40.0).abs() < 1e-4);
            let hi = |k: usize| s.hulls[0].iter().map(|p| p[k]).fold(f32::MIN, f32::max);
            // IVP x, y, z = 0.5, 0.25, 1.0 is Bevy 0.5 across, 0.25 up, 1.0 along z
            assert_eq!([hi(0), hi(1), hi(2)], [0.5, 0.25, 1.0]);
        }
        assert!(parse(&[0u8; 10]).is_none());
        // a tree of thousands of leaves that all point at one ledge: read once, not once per leaf
        let phy = box_phy([0.5; 3], 1.0, false);
        let mut surf = phy[20..20 + SURFACE + LEDGE + 12 * TRI + 8 * 16 + NODE].to_vec();
        let tree = surf.len();
        let n = 3000;
        for k in 0..n {
            let at = surf.len();
            let leaf_at = |at: usize| (SURFACE as i64 - at as i64) as i32;
            if k + 1 == n {
                surf.extend(0i32.to_le_bytes());
                surf.extend(leaf_at(at).to_le_bytes());
                surf.extend([0u8; NODE - 8]);
            } else {
                surf.extend(((NODE * 2) as i32).to_le_bytes());
                surf.extend([0u8; NODE - 4]);
                surf.extend(0i32.to_le_bytes());
                surf.extend(leaf_at(at + NODE).to_le_bytes());
                surf.extend([0u8; NODE - 8]);
            }
        }
        surf[32..36].copy_from_slice(&(tree as i32).to_le_bytes());
        assert_eq!(surface_hulls(&surf, 0).map(|h| h.len()), Some(1));        let mut broken = box_phy([1.0; 3], 1.0, true);
        broken.truncate(120);
        assert!(parse(&broken).is_none());
    }
}
