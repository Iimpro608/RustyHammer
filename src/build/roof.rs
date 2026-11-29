//! Roofs over a rectangular room: gable, hip, single-pitch and flat. Every slope is one convex prism
//! between its underside plane and that plane lifted by the thickness; slopes meet on vertical planes
//! over the ridge and the hips, where equal pitches make their surfaces meet exactly. The gables (the
//! wall between the wall tops and the underside) belong to the roof, as prisms over the walls' ring.

use super::geom::{self, Lab, Piece, SideSpec, V2, ZPlane, add2, dot2, len2, mul2, sub2, unit2};

pub const SHAPES: [(&str, &str); 4] = [("gable", "Двускатная"), ("hip", "Четырёхскатная"), ("shed", "Односкатная"), ("flat", "Плоская")];

#[derive(Clone, Debug, PartialEq)]
pub struct Roof {
    pub shape: String,
    /// Centrelines of the walls under it, counter-clockwise.
    pub rect: Vec<V2>,
    /// Gable and hip: the ridge runs along edge `side % 2`; single pitch: edge `side` is the low eave.
    pub side: usize,
    /// Top of the walls it stands on.
    pub zb: f64,
    pub pitch: f64,
    pub over: f64,
    pub thick: f64,
    /// Thickness of the walls under it, for the gables.
    pub wt: f64,
    pub fill: bool,
    /// Edges of `rect` (`i`: from point `i` to `i + 1`) over a wall shared with the next room's roof: no
    /// overhang there, the roof stops on the wall's centreline. Two overhangs crossing each other cost
    /// hundreds of t-junctions.
    pub stop: Vec<usize>,
    pub roof: String,
    pub under: String,
    pub edge: String,
    pub out: String,
    pub inn: String,
}

/// Local frame of a rectangle: centre, axis along the ridge, axis across, the two side lengths.
fn frame(r: &Roof) -> Result<(V2, V2, V2, f64, f64), String> {
    if r.rect.len() != 4 {
        return Err("крыша встаёт только на прямоугольную комнату".into());
    }
    let p = &r.rect;
    for i in 0..4 {
        let a = unit2(sub2(p[(i + 1) % 4], p[i]));
        let b = unit2(sub2(p[(i + 2) % 4], p[(i + 1) % 4]));
        if dot2(a, b).abs() > 0.01 {
            return Err("крыша встаёт только на прямоугольную комнату".into());
        }
    }
    let k = r.side % 4;
    let ex = unit2(sub2(p[(k + 1) % 4], p[k]));
    let ey = geom::left(ex);
    let c = mul2(p.iter().fold([0.0, 0.0], |a, q| add2(a, *q)), 0.25);
    let lx = len2(sub2(p[(k + 1) % 4], p[k]));
    let ly = len2(sub2(p[(k + 2) % 4], p[(k + 1) % 4]));
    Ok((c, ex, ey, lx, ly))
}

/// Underside plane of a slope falling towards `n`, at `zb` on the line `s0` out from the centre.
fn slope(c: V2, n: V2, s0: f64, zb: f64, tan: f64) -> ZPlane {
    // z = zb + (s0 - n·(p - c)) tan
    ZPlane { c: zb + (s0 + dot2(n, c)) * tan, g: mul2(n, -tan) }
}

fn lifted(z: ZPlane, d: f64) -> ZPlane {
    ZPlane { c: z.c + d, g: z.g }
}

/// Sides of the brushes of a roof, each brush pruned of sides that touch it only along an edge.
pub fn roof_brushes(r: &Roof) -> Result<Vec<Vec<SideSpec>>, String> {
    let (c, ex, ey, lx, ly) = frame(r)?;
    if !(0.0..=70.0).contains(&r.pitch) {
        return Err("уклон крыши — от 0 до 70°".into());
    }
    let tan = r.pitch.to_radians().tan();
    let lift = r.thick / r.pitch.to_radians().cos();
    // outer faces of the walls, and the eaves
    let (hx, hy) = (lx / 2.0 + r.wt / 2.0, ly / 2.0 + r.wt / 2.0);
    let (ox, oy) = (hx + r.over, hy + r.over);
    let at = |x: f64, y: f64| add2(add2(c, mul2(ex, x)), mul2(ey, y));
    let rim = Lab::Rim;
    let cut = Lab::End { contact: true };
    // (plan polygon with edge labels, underside plane)
    let mut slopes: Vec<(Vec<(V2, Lab)>, ZPlane)> = Vec::new();
    match r.shape.as_str() {
        "gable" => {
            // each point carries the label of the edge leaving it: the ridge edge is the cut
            slopes.push((vec![(at(ox, 0.0), rim), (at(ox, oy), rim), (at(-ox, oy), rim), (at(-ox, 0.0), cut)], slope(c, ey, hy, r.zb, tan)));
            slopes.push((vec![(at(-ox, 0.0), rim), (at(-ox, -oy), rim), (at(ox, -oy), rim), (at(ox, 0.0), cut)], slope(c, mul2(ey, -1.0), hy, r.zb, tan)));
        }
        "hip" => {
            // ridge from -rx to rx along x; a square roof comes to a point
            let rx = (hx - hy).max(0.0);
            let ry = (hy - hx).max(0.0);
            let tri = |a: V2, b: V2, m: V2| vec![(a, rim), (b, cut), (m, cut)];
            let quad = |a: V2, b: V2, m1: V2, m2: V2| vec![(a, rim), (b, cut), (m1, cut), (m2, cut)];
            let lx_ = |s: f64| if rx > 0.0 { quad(at(-ox * s, -oy * s), at(ox * s, -oy * s), at(rx * s, 0.0), at(-rx * s, 0.0)) } else { tri(at(-ox * s, -oy * s), at(ox * s, -oy * s), at(0.0, -ry * s)) };
            let ly_ = |s: f64| if ry > 0.0 { quad(at(ox * s, -oy * s), at(ox * s, oy * s), at(0.0, ry * s), at(0.0, -ry * s)) } else { tri(at(ox * s, -oy * s), at(ox * s, oy * s), at(rx * s, 0.0)) };
            slopes.push((lx_(1.0), slope(c, mul2(ey, -1.0), hy, r.zb, tan)));
            slopes.push((lx_(-1.0), slope(c, ey, hy, r.zb, tan)));
            slopes.push((ly_(1.0), slope(c, ex, hx, r.zb, tan)));
            slopes.push((ly_(-1.0), slope(c, mul2(ex, -1.0), hx, r.zb, tan)));
        }
        "shed" => {
            // low eave on edge `side` (y = -hy), rising across
            slopes.push((vec![(at(-ox, -oy), rim), (at(ox, -oy), rim), (at(ox, oy), rim), (at(-ox, oy), rim)], slope(c, mul2(ey, -1.0), hy, r.zb, tan)));
        }
        "flat" => {
            slopes.push((vec![(at(-ox, -oy), rim), (at(ox, -oy), rim), (at(ox, oy), rim), (at(-ox, oy), rim)], ZPlane::flat(r.zb)));
        }
        s => return Err(format!("{s}: неизвестная крыша")),
    }
    let stops: Vec<(V2, V2)> = r
        .stop
        .iter()
        .filter(|&&i| i < 4)
        .map(|&i| {
            let d = sub2(r.rect[(i + 1) % 4], r.rect[i]);
            (r.rect[i], [d[1], -d[0]])
        })
        .collect();
    let stopped = |mut p: Vec<(V2, Lab)>, lab: Lab| {
        for (a, n) in &stops {
            p = geom::clip_poly(&p, *a, *n, lab);
        }
        p
    };
    let mut out = Vec::new();
    let flat = r.shape == "flat";
    for (poly, under) in &slopes {
        let poly = stopped(poly.clone(), rim);
        if poly.len() < 3 || area(&poly) < 1.0 {
            continue;
        }
        let pc = Piece {
            poly,
            lo: *under,
            hi: lifted(*under, if flat { r.thick } else { lift }),
            lo_mat: r.under.clone(),
            hi_mat: r.roof.clone(),
        };
        let edge = r.edge.clone();
        let sides = geom::piece_sides(&pc, &move |l| if matches!(l, Lab::End { contact: true }) { geom::NODRAW.into() } else { edge.clone() }, &|_, _| None);
        out.push(prune(sides)?);
    }
    if r.fill && !flat {
        // the walls' ring between their outer and inner faces, four quads without overlap
        let (ix, iy) = (hx - r.wt, hy - r.wt);
        let o = Lab::Outer;
        let i_ = Lab::Inner;
        let e = Lab::End { contact: true };
        let ring = [
            vec![(at(-hx, -hy), o), (at(hx, -hy), e), (at(ix, -iy), i_), (at(-ix, -iy), e)],
            vec![(at(hx, -hy), o), (at(hx, hy), e), (at(ix, iy), i_), (at(ix, -iy), e)],
            vec![(at(hx, hy), o), (at(-hx, hy), e), (at(-ix, iy), i_), (at(ix, iy), e)],
            vec![(at(-hx, hy), o), (at(-hx, -hy), e), (at(-ix, -iy), i_), (at(-ix, iy), e)],
        ];
        for q in &ring {
            for (poly, under) in &slopes {
                let mut p = stopped(q.clone(), o);
                let n = poly.len();
                for k in 0..n {
                    let (a, b) = (poly[k].0, poly[(k + 1) % n].0);
                    let d = sub2(b, a);
                    // keep the inside of a counter-clockwise polygon
                    p = geom::clip_poly(&p, a, [d[1], -d[0]], e);
                    if p.len() < 3 {
                        break;
                    }
                }
                if p.len() < 3 || area(&p) < 1.0 {
                    continue;
                }
                let rise = p.iter().map(|(v, _)| under.at(*v) - r.zb).fold(f64::MIN, f64::max);
                if rise < 1.0 {
                    continue;
                }
                // an eave wedge (its outer edge on the eave line) would only fill a hidden sliver over the
                // wall top, and its corners would cost t-junctions
                let (oa, ob) = (q[0].0, q[1].0);
                let ol = geom::len2(sub2(ob, oa));
                let outer_rise = p
                    .iter()
                    .filter(|(v, _)| (geom::cross2(sub2(ob, oa), sub2(*v, oa)) / ol).abs() < 0.01)
                    .map(|(v, _)| under.at(*v) - r.zb)
                    .fold(0.0, f64::max);
                if outer_rise < 1.0 {
                    continue;
                }
                let pc = Piece { poly: p, lo: ZPlane::flat(r.zb), hi: *under, lo_mat: geom::NODRAW.into(), hi_mat: geom::NODRAW.into() };
                let (mo, mi) = (r.out.clone(), r.inn.clone());
                let sides = geom::piece_sides(&pc, &move |l| match l {
                    Lab::Outer => mo.clone(),
                    Lab::Inner => mi.clone(),
                    _ => geom::NODRAW.into(),
                }, &|_, _| None);
                out.push(prune(sides)?);
            }
        }
    }
    Ok(out)
}

fn area(p: &[(V2, Lab)]) -> f64 {
    let n = p.len();
    (0..n).map(|i| geom::cross2(p[i].0, p[(i + 1) % n].0)).sum::<f64>() / 2.0
}

/// Drops sides that only touch the brush along an edge or a point (a slope meeting its wall plate at the
/// eave line): Source wants every side to be a face.
fn prune(sides: Vec<SideSpec>) -> Result<Vec<SideSpec>, String> {
    let (_, text) = geom::solid_text(&sides, "\n", &mut {
        let mut n = 0;
        move || {
            n += 1;
            n
        }
    });
    let solid = crate::brushedit::parse(&text).ok_or("крыша: брашь не читается")?;
    let (faces, _) = crate::brush::solid_faces(&solid);
    let keep: Vec<SideSpec> = sides
        .into_iter()
        .enumerate()
        .filter(|(i, _)| faces.iter().any(|f| f.side_index == *i && face_area(&f.verts) > 0.25))
        .map(|x| x.1)
        .collect();
    if keep.len() < 4 {
        return Err("крыша: вырожденный брашь".into());
    }
    Ok(keep)
}

fn face_area(v: &[[f64; 3]]) -> f64 {
    let mut s = [0.0; 3];
    for i in 1..v.len().saturating_sub(1) {
        let a = [v[i][0] - v[0][0], v[i][1] - v[0][1], v[i][2] - v[0][2]];
        let b = [v[i + 1][0] - v[0][0], v[i + 1][1] - v[0][1], v[i + 1][2] - v[0][2]];
        s[0] += a[1] * b[2] - a[2] * b[1];
        s[1] += a[2] * b[0] - a[0] * b[2];
        s[2] += a[0] * b[1] - a[1] * b[0];
    }
    (s[0] * s[0] + s[1] * s[1] + s[2] * s[2]).sqrt() / 2.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn roof(shape: &str) -> Roof {
        Roof {
            shape: shape.into(),
            rect: vec![[0.0, 0.0], [384.0, 0.0], [384.0, 256.0], [0.0, 256.0]],
            side: 0,
            zb: 144.0,
            pitch: 35.0,
            over: 16.0,
            thick: 8.0,
            wt: 12.0,
            fill: true,
            stop: Vec::new(),
            roof: "R".into(),
            under: "U".into(),
            edge: "E".into(),
            out: "O".into(),
            inn: "I".into(),
        }
    }

    fn parse_all(b: &[Vec<SideSpec>]) {
        for s in b {
            let (_, t) = geom::solid_text(s, "\n", &mut {
                let mut n = 0;
                move || {
                    n += 1;
                    n
                }
            });
            let solid = crate::brushedit::parse(&t).expect("parses");
            let (faces, _) = crate::brush::solid_faces(&solid);
            assert_eq!(faces.len(), s.len(), "every side is a face");
        }
    }

    #[test]
    fn every_shape_makes_valid_brushes() {
        for (shape, slopes, fills) in [("gable", 2, 2), ("hip", 4, 0), ("shed", 1, 2), ("flat", 1, 0)] {
            let b = roof_brushes(&roof(shape)).unwrap();
            assert!(b.len() >= slopes + fills, "{shape}: {} brushes", b.len());
            parse_all(&b);
        }
    }

    #[test]
    fn gable_ridge_height() {
        let r = roof("gable");
        let b = roof_brushes(&r).unwrap();
        // outer half-width 134, rise 134·tan35 = 93.8, plus the lifted top
        let top = b.iter().flat_map(|s| s.iter().flat_map(|x| x.pts.iter().map(|p| p[2]))).fold(f64::MIN, f64::max);
        assert!(top > 144.0 + 93.0 && top < 144.0 + 94.5 + 8.0 / 35f64.to_radians().cos() + 0.5, "{top}");
    }

    #[test]
    fn square_hip_is_a_pyramid() {
        let mut r = roof("hip");
        r.rect = vec![[0.0, 0.0], [256.0, 0.0], [256.0, 256.0], [0.0, 256.0]];
        let b = roof_brushes(&r).unwrap();
        parse_all(&b);
    }
}
