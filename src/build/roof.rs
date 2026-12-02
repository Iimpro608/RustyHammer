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
    /// What is under it, a code of `attic::ATTICS`.
    pub attic: String,
}

/// Local frame of a rectangle: centre, axis along the ridge, axis across, the two side lengths.
fn frame(r: &Roof) -> Result<(V2, V2, V2, f64, f64), String> {
    if r.rect.len() != 4 {
        return Err(NOT_RECT.into());
    }
    let p = &r.rect;
    for i in 0..4 {
        let a = unit2(sub2(p[(i + 1) % 4], p[i]));
        let b = unit2(sub2(p[(i + 2) % 4], p[(i + 1) % 4]));
        if dot2(a, b).abs() > 0.01 {
            return Err(NOT_RECT.into());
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

pub const NOT_RECT: &str = "крыша встаёт на прямоугольную комнату или на дом из двух комнат буквой Г или Т";

type Slope = (Vec<(V2, Lab)>, ZPlane);

/// Counter-clockwise rectangle, labels of the bottom, right, top and left edges.
fn rect_poly(at: &dyn Fn(f64, f64) -> V2, xa: f64, xb: f64, ya: f64, yb: f64, l: [Lab; 4]) -> Vec<(V2, Lab)> {
    vec![(at(xa, ya), l[0]), (at(xb, ya), l[1]), (at(xb, yb), l[2]), (at(xa, yb), l[3])]
}

/// Keeps the part of `p` where plane `a` is not below plane `b`; the new edge is a seam.
fn above(p: &[(V2, Lab)], a: ZPlane, b: ZPlane) -> Vec<(V2, Lab)> {
    let g = sub2(a.g, b.g);
    let gg = dot2(g, g);
    if gg < 1e-12 {
        return if a.c >= b.c { p.to_vec() } else { Vec::new() };
    }
    let q = mul2(g, -(a.c - b.c) / gg);
    geom::clip_poly(p, q, mul2(g, -1.0), Lab::End { contact: true })
}

/// An L-shaped outline: the wider wing's roof runs its full length, the other wing's roof runs into it
/// and ends where its slopes go under the wider wing's slope, along the two valleys. With one pitch every
/// seam is a vertical plane over a straight line in plan, as on a hip.
fn l_slopes(r: &Roof, tan: f64) -> Result<Vec<Slope>, String> {
    let p = &r.rect;
    let n = p.len();
    for i in 0..n {
        let a = unit2(sub2(p[(i + 1) % n], p[i]));
        let b = unit2(sub2(p[(i + 2) % n], p[(i + 1) % n]));
        if dot2(a, b).abs() > 0.01 {
            return Err(NOT_RECT.into());
        }
    }
    let reflex: Vec<usize> = (0..n).filter(|&i| geom::cross2(sub2(p[i], p[(i + n - 1) % n]), sub2(p[(i + 1) % n], p[i])) < 0.0).collect();
    let &[k] = reflex.as_slice() else { return Err(NOT_RECT.into()) };
    // local axes with the missing corner of the bounding box towards +x +y
    let ex = mul2(unit2(sub2(p[k], p[(k + n - 1) % n])), -1.0);
    let ey = geom::left(ex);
    let loc: Vec<V2> = p.iter().map(|q| [dot2(*q, ex), dot2(*q, ey)]).collect();
    let x0 = loc.iter().map(|q| q[0]).fold(f64::MAX, f64::min);
    let x1 = loc.iter().map(|q| q[0]).fold(f64::MIN, f64::max);
    let y0 = loc.iter().map(|q| q[1]).fold(f64::MAX, f64::min);
    let y1 = loc.iter().map(|q| q[1]).fold(f64::MIN, f64::max);
    let [cx, cy] = loc[k];
    let at = move |x: f64, y: f64| add2(mul2(ex, x), mul2(ey, y));
    let world = |c: f64, gx: f64, gy: f64| ZPlane { c, g: add2(mul2(ex, gx), mul2(ey, gy)) };
    let (h, o) = (r.wt / 2.0, r.over);
    let (rim, cut) = (Lab::Rim, Lab::End { contact: true });
    // the wing along x is [x0, x1] × [y0, cy]; the one along y is [x0, cx] × [y0, y1]
    let along_x = match (cy - y0) - (cx - x0) {
        d if d > 0.5 => true,
        d if d < -0.5 => false,
        _ => r.side % 2 == 0,
    };
    if r.shape == "flat" {
        let f = ZPlane::flat(r.zb);
        let (main, wing) = if along_x {
            (
                rect_poly(&at, x0 - h - o, x1 + h + o, y0 - h - o, cy + h + o, [rim, rim, rim, rim]),
                rect_poly(&at, x0 - h - o, cx + h + o, cy + h + o, y1 + h + o, [cut, rim, rim, rim]),
            )
        } else {
            (
                rect_poly(&at, x0 - h - o, cx + h + o, y0 - h - o, y1 + h + o, [rim, rim, rim, rim]),
                rect_poly(&at, cx + h + o, x1 + h + o, y0 - h - o, cy + h + o, [rim, rim, rim, cut]),
            )
        };
        return Ok(vec![(main, f), (wing, f)]);
    }
    if r.shape != "gable" {
        return Err("на дом буквой Г встаёт двускатная или плоская крыша".into());
    }
    let z = r.zb;
    // (the slope facing the other wing, the far slope) of the wider wing, then the other wing's two slopes
    let (face, back, s1, s2) = if along_x {
        let (ym, xm) = ((y0 + cy) / 2.0, (x0 + cx) / 2.0);
        let (yt, yb) = (cy + h, y0 - h);
        let (xl, xr) = (x0 - h, cx + h);
        (
            (rect_poly(&at, x0 - h - o, x1 + h + o, ym, yt + o, [cut, rim, rim, rim]), world(z + yt * tan, 0.0, -tan)),
            (rect_poly(&at, x0 - h - o, x1 + h + o, yb - o, ym, [rim, rim, cut, rim]), world(z - yb * tan, 0.0, tan)),
            (rect_poly(&at, xl - o, xm, ym, y1 + h + o, [rim, cut, rim, rim]), world(z - xl * tan, tan, 0.0)),
            (rect_poly(&at, xm, xr + o, ym, y1 + h + o, [rim, rim, rim, cut]), world(z + xr * tan, -tan, 0.0)),
        )
    } else {
        let (xm, ym) = ((x0 + cx) / 2.0, (y0 + cy) / 2.0);
        let (xr, xl) = (cx + h, x0 - h);
        let (yb, yt) = (y0 - h, cy + h);
        (
            (rect_poly(&at, xm, xr + o, y0 - h - o, y1 + h + o, [rim, rim, rim, cut]), world(z + xr * tan, -tan, 0.0)),
            (rect_poly(&at, xl - o, xm, y0 - h - o, y1 + h + o, [rim, cut, rim, rim]), world(z - xl * tan, tan, 0.0)),
            (rect_poly(&at, xm, x1 + h + o, yb - o, ym, [rim, rim, cut, rim]), world(z - yb * tan, 0.0, tan)),
            (rect_poly(&at, xm, x1 + h + o, ym, yt + o, [cut, rim, rim, rim]), world(z + yt * tan, 0.0, -tan)),
        )
    };
    let (fp, fz) = face;
    let (p1, z1) = s1;
    let (p2, z2) = s2;
    let mut out = vec![back];
    out.push((above(&fp, fz, z1), fz));
    out.push((above(&above(&fp, z1, fz), fz, z2), fz));
    out.push((above(&p1, z1, fz), z1));
    out.push((above(&p2, z2, fz), z2));
    Ok(out)
}

/// A T: the crossbar [x0, x1] × [y0, cy] and the stem [sx0, sx1] × [cy, y1] in local axes `ex`, `ey`, the
/// stem standing towards +y off the middle of the crossbar's side.
struct Tee {
    ex: V2,
    ey: V2,
    x0: f64,
    x1: f64,
    y0: f64,
    cy: f64,
    y1: f64,
    sx0: f64,
    sx1: f64,
}

/// An eight-corner outline when it is a T: right angles, two reflex corners on one line with the stem's
/// two far corners between them.
fn tee(p: &[V2]) -> Option<Tee> {
    let n = p.len();
    if n != 8 {
        return None;
    }
    for i in 0..n {
        let a = unit2(sub2(p[(i + 1) % n], p[i]));
        let b = unit2(sub2(p[(i + 2) % n], p[(i + 1) % n]));
        if dot2(a, b).abs() > 0.01 {
            return None;
        }
    }
    let reflex: Vec<usize> = (0..n).filter(|&i| geom::cross2(sub2(p[i], p[(i + n - 1) % n]), sub2(p[(i + 1) % n], p[i])) < 0.0).collect();
    let &[k1, k2] = reflex.as_slice() else { return None };
    let (a, b) = match ((k2 + n - k1) % n, (k1 + n - k2) % n) {
        (3, _) => (k1, k2),
        (_, 3) => (k2, k1),
        _ => return None,
    };
    let ey = unit2(sub2(p[(a + 1) % n], p[a]));
    let ex = [ey[1], -ey[0]];
    let loc: Vec<V2> = p.iter().map(|q| [dot2(*q, ex), dot2(*q, ey)]).collect();
    let f = |k: usize, mx: bool| loc.iter().map(|q| q[k]).fold(if mx { f64::MIN } else { f64::MAX }, if mx { f64::max } else { f64::min });
    let t = Tee { ex, ey, x0: f(0, false), x1: f(0, true), y0: f(1, false), cy: loc[a][1], y1: f(1, true), sx0: loc[b][0], sx1: loc[a][0] };
    let ok = (loc[b][1] - t.cy).abs() < 0.01 && t.x0 < t.sx0 - 0.5 && t.sx1 < t.x1 - 0.5 && t.y0 < t.cy - 0.5 && t.cy < t.y1 - 0.5;
    ok.then_some(t)
}

/// Whether one roof can stand on this outline: a rectangle, an L or a T.
pub fn fits(p: &[V2]) -> bool {
    match p.len() {
        4 | 6 => true,
        8 => tee(p).is_some(),
        _ => false,
    }
}

/// A T-shaped outline, as an L: the wing whose ridge stands higher runs its full length (the crossbar, or
/// the stem carried on through it when the stem is the wider), the other wings run into its slopes and end
/// along the valleys where their slopes go under its slope.
fn t_slopes(r: &Roof, tan: f64) -> Result<Vec<Slope>, String> {
    let t = tee(&r.rect).ok_or(NOT_RECT)?;
    let (ex, ey) = (t.ex, t.ey);
    let at = move |x: f64, y: f64| add2(mul2(ex, x), mul2(ey, y));
    let world = |c: f64, gx: f64, gy: f64| ZPlane { c, g: add2(mul2(ex, gx), mul2(ey, gy)) };
    let (h, o) = (r.wt / 2.0, r.over);
    let (rim, cut) = (Lab::Rim, Lab::End { contact: true });
    if r.shape == "flat" {
        let f = ZPlane::flat(r.zb);
        return Ok(vec![
            (rect_poly(&at, t.x0 - h - o, t.x1 + h + o, t.y0 - h - o, t.cy + h + o, [rim, rim, rim, rim]), f),
            (rect_poly(&at, t.sx0 - h - o, t.sx1 + h + o, t.cy + h + o, t.y1 + h + o, [cut, rim, rim, rim]), f),
        ]);
    }
    if r.shape != "gable" {
        return Err("на дом из двух комнат встаёт двускатная или плоская крыша".into());
    }
    let z = r.zb;
    // one face of the wing that runs through, cut where it goes under a wing running into it (planes `w1`,
    // `w2`, the wing's surface is the lower of them)
    let face = |fp: Vec<(V2, Lab)>, fz: ZPlane, w1: ZPlane, w2: ZPlane| vec![(above(&fp, fz, w1), fz), (above(&above(&fp, w1, fz), fz, w2), fz)];
    let mut out = Vec::new();
    if t.sx1 - t.sx0 <= t.cy - t.y0 + 0.5 {
        let (ym, xm) = ((t.y0 + t.cy) / 2.0, (t.sx0 + t.sx1) / 2.0);
        let (yt, yb, xl, xr) = (t.cy + h, t.y0 - h, t.sx0 - h, t.sx1 + h);
        let (s1, s2) = (world(z - xl * tan, tan, 0.0), world(z + xr * tan, -tan, 0.0));
        let fz = world(z + yt * tan, 0.0, -tan);
        out.push((rect_poly(&at, t.x0 - h - o, t.x1 + h + o, yb - o, ym, [rim, rim, cut, rim]), world(z - yb * tan, 0.0, tan)));
        out.extend(face(rect_poly(&at, t.x0 - h - o, t.x1 + h + o, ym, yt + o, [cut, rim, rim, rim]), fz, s1, s2));
        out.push((above(&rect_poly(&at, xl - o, xm, ym, t.y1 + h + o, [rim, cut, rim, rim]), s1, fz), s1));
        out.push((above(&rect_poly(&at, xm, xr + o, ym, t.y1 + h + o, [rim, rim, rim, cut]), s2, fz), s2));
    } else {
        let (xm, ym) = ((t.sx0 + t.sx1) / 2.0, (t.y0 + t.cy) / 2.0);
        let (xl, xr, yb, yt) = (t.sx0 - h, t.sx1 + h, t.y0 - h, t.cy + h);
        let (lz, rz) = (world(z - xl * tan, tan, 0.0), world(z + xr * tan, -tan, 0.0));
        let (bz, tz) = (world(z - yb * tan, 0.0, tan), world(z + yt * tan, 0.0, -tan));
        let (ya, yz) = (yb - o, t.y1 + h + o);
        out.extend(face(rect_poly(&at, xl - o, xm, ya, yz, [rim, cut, rim, rim]), lz, bz, tz));
        out.extend(face(rect_poly(&at, xm, xr + o, ya, yz, [rim, rim, rim, cut]), rz, bz, tz));
        for (xa, xb, fz) in [(t.x0 - h - o, xm, lz), (xm, t.x1 + h + o, rz)] {
            out.push((above(&rect_poly(&at, xa, xb, yb - o, ym, [rim, rim, cut, rim]), bz, fz), bz));
            out.push((above(&rect_poly(&at, xa, xb, ym, yt + o, [cut, rim, rim, rim]), tz, fz), tz));
        }
    }
    Ok(out)
}

/// Each wall's band between its outer and inner faces, mitred at the corners, from corner `start` on.
fn ring(p: &[V2], h: f64, start: usize) -> Vec<Vec<(V2, Lab)>> {
    let n = p.len();
    let out_n = |i: usize| {
        let d = unit2(sub2(p[(i + 1) % n], p[i]));
        [d[1], -d[0]]
    };
    let off = |i: usize, s: f64| add2(p[i], mul2(add2(out_n((i + n - 1) % n), out_n(i)), s));
    let e = Lab::End { contact: true };
    (0..n)
        .map(|j| {
            let i = (start + j) % n;
            let i2 = (i + 1) % n;
            vec![(off(i, h), Lab::Outer), (off(i2, h), e), (off(i2, -h), Lab::Inner), (off(i, -h), e)]
        })
        .collect()
}

/// Sides of the brushes of a roof, each brush pruned of sides that touch it only along an edge.
pub fn roof_brushes(r: &Roof) -> Result<Vec<Vec<SideSpec>>, String> {
    if !(0.0..=70.0).contains(&r.pitch) {
        return Err("уклон крыши — от 0 до 70°".into());
    }
    let tan = r.pitch.to_radians().tan();
    let lift = r.thick / r.pitch.to_radians().cos();
    if r.rect.len() == 6 {
        return pieces(r, l_slopes(r, tan)?, lift, 0);
    }
    if r.rect.len() == 8 {
        return pieces(r, t_slopes(r, tan)?, lift, 0);
    }
    let (c, ex, ey, lx, ly) = frame(r)?;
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
    pieces(r, slopes, lift, r.side % 4)
}

/// Slabs over the slopes and, with gables on, the fill between the wall tops and the underside.
fn pieces(r: &Roof, slopes: Vec<Slope>, lift: f64, start: usize) -> Result<Vec<Vec<SideSpec>>, String> {
    let stops: Vec<(V2, V2)> = r
        .stop
        .iter()
        .filter(|&&i| i < 4 && r.rect.len() == 4)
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
    let rim = Lab::Rim;
    let mut out = Vec::new();
    let flat = r.shape == "flat";
    let (under_mat, inn_mat) = super::attic::inside_mats(r);
    for (poly, under) in &slopes {
        let poly = stopped(poly.clone(), rim);
        if poly.len() < 3 || area(&poly) < 1.0 {
            continue;
        }
        let pc = Piece {
            poly,
            lo: *under,
            hi: lifted(*under, if flat { r.thick } else { lift }),
            lo_mat: under_mat.clone(),
            hi_mat: r.roof.clone(),
        };
        let edge = r.edge.clone();
        let sides = geom::piece_sides(&pc, &move |l| if matches!(l, Lab::End { contact: true }) { geom::NODRAW.into() } else { edge.clone() }, &|_, _| None);
        out.push(prune(sides)?);
    }
    if r.fill && !flat {
        let o = Lab::Outer;
        let e = Lab::End { contact: true };
        for q in &ring(&r.rect, r.wt / 2.0, start) {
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
                let (mo, mi) = (r.out.clone(), inn_mat.clone());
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
    let solid = crate::brushedit::parse(&text).ok_or("крыша: блок не читается")?;
    let (faces, _) = crate::brush::solid_faces(&solid);
    let keep: Vec<SideSpec> = sides
        .into_iter()
        .enumerate()
        .filter(|(i, _)| faces.iter().any(|f| f.side_index == *i && face_area(&f.verts) > 0.25))
        .map(|x| x.1)
        .collect();
    if keep.len() < 4 {
        return Err("крыша: вырожденный блок".into());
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
            attic: String::new(),
        }
    }

    #[test]
    fn a_shut_attic_draws_nothing_inside() {
        let mut r = roof("gable");
        r.attic = "shut".into();
        let b = roof_brushes(&r).unwrap();
        let mats: Vec<&str> = b.iter().flatten().map(|s| s.mat.as_str()).collect();
        assert!(mats.contains(&"R") && mats.contains(&"O"), "{mats:?}");
        assert!(!mats.contains(&"U") && !mats.contains(&"I"), "{mats:?}");
        // the same blocks as an attic one walks in: only materials differ
        r.attic = String::new();
        assert_eq!(roof_brushes(&r).unwrap().len(), b.len());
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

    fn inside_convex(p: &[(V2, Lab)], q: V2) -> Option<f64> {
        let n = p.len();
        let mut m = f64::MAX;
        for i in 0..n {
            let (a, b) = (p[i].0, p[(i + 1) % n].0);
            let d = geom::cross2(sub2(b, a), sub2(q, a)) / len2(sub2(b, a));
            m = m.min(d);
        }
        Some(m).filter(|m| *m > 0.0)
    }

    #[test]
    fn l_roof_covers_once_and_meets_at_seams() {
        // wings 256 and 192 wide, both ways round, and equal wings with either one leading
        let ls = [
            vec![[0.0, 0.0], [640.0, 0.0], [640.0, 256.0], [192.0, 256.0], [192.0, 576.0], [0.0, 576.0]],
            vec![[0.0, 0.0], [640.0, 0.0], [640.0, 192.0], [256.0, 192.0], [256.0, 576.0], [0.0, 576.0]],
            vec![[0.0, 0.0], [512.0, 0.0], [512.0, 512.0], [256.0, 512.0], [256.0, 256.0], [0.0, 256.0]],
            vec![[0.0, 0.0], [512.0, 0.0], [512.0, 256.0], [256.0, 256.0], [256.0, 512.0], [0.0, 512.0]],
        ];
        for (li, l) in ls.iter().enumerate() {
            for side in 0..2 {
                let mut r = roof("gable");
                r.rect = l.clone();
                r.side = side;
                let tan = r.pitch.to_radians().tan();
                let s = l_slopes(&r, tan).unwrap();
                let b = roof_brushes(&r).unwrap();
                parse_all(&b);
                // the eave outline
                let eave: Vec<V2> = ring(l, r.wt / 2.0 + r.over, 0).iter().map(|q| q[0].0).collect();
                let under = |q: V2| super::super::room::inside(&eave, q) && (0..6).all(|i| seg(q, eave[i], eave[(i + 1) % 6]).0 > 1.0);
                let mut tops: Vec<(V2, f64)> = Vec::new();
                for x in (-40..=680).step_by(7) {
                    for y in (-40..=620).step_by(7) {
                        let q = [x as f64 + 0.31, y as f64 + 0.17];
                        let hit: Vec<f64> = s.iter().filter(|(p, _)| p.len() >= 3 && inside_convex(p, q).is_some_and(|m| m > 1e-3)).map(|(_, z)| z.at(q)).collect();
                        if under(q) {
                            assert!(hit.len() == 1, "L{li} side {side}: {} slopes over {q:?}", hit.len());
                            tops.push((q, hit[0]));
                        } else {
                            assert!(hit.len() <= 1, "L{li} side {side}: {} slopes over {q:?}", hit.len());
                        }
                    }
                }
                // neighbouring samples never jump: the surface is continuous over the seams
                for (q, z) in &tops {
                    for (q2, z2) in &tops {
                        if len2(sub2(*q, *q2)) < 7.5 {
                            assert!((z - z2).abs() < 7.5 * tan + 0.01, "L{li} side {side}: step at {q:?}");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn t_roof_covers_once_and_meets_at_seams() {
        // a narrow stem into a long crossbar, the same turned round, a stem wider than the crossbar is deep,
        // and one as wide as it is deep
        let ts = [
            vec![[0.0, 0.0], [640.0, 0.0], [640.0, 256.0], [416.0, 256.0], [416.0, 512.0], [224.0, 512.0], [224.0, 256.0], [0.0, 256.0]],
            vec![[0.0, 0.0], [256.0, 0.0], [256.0, 224.0], [512.0, 224.0], [512.0, 416.0], [256.0, 416.0], [256.0, 640.0], [0.0, 640.0]],
            vec![[0.0, 0.0], [640.0, 0.0], [640.0, 192.0], [480.0, 192.0], [480.0, 576.0], [160.0, 576.0], [160.0, 192.0], [0.0, 192.0]],
            vec![[0.0, 0.0], [640.0, 0.0], [640.0, 256.0], [448.0, 256.0], [448.0, 512.0], [192.0, 512.0], [192.0, 256.0], [0.0, 256.0]],
        ];
        for (ti, l) in ts.iter().enumerate() {
            for shape in ["gable", "flat"] {
                let mut r = roof(shape);
                r.rect = l.clone();
                let tan = r.pitch.to_radians().tan();
                let s = t_slopes(&r, tan).unwrap();
                let b = roof_brushes(&r).unwrap();
                parse_all(&b);
                let eave: Vec<V2> = ring(l, r.wt / 2.0 + r.over, 0).iter().map(|q| q[0].0).collect();
                let under = |q: V2| super::super::room::inside(&eave, q) && (0..8).all(|i| seg(q, eave[i], eave[(i + 1) % 8]).0 > 1.0);
                let mut tops: Vec<(V2, f64)> = Vec::new();
                for x in (-40..=680).step_by(7) {
                    for y in (-40..=680).step_by(7) {
                        let q = [x as f64 + 0.31, y as f64 + 0.17];
                        let hit: Vec<f64> = s.iter().filter(|(p, _)| p.len() >= 3 && inside_convex(p, q).is_some_and(|m| m > 1e-3)).map(|(_, z)| z.at(q)).collect();
                        if under(q) {
                            assert!(hit.len() == 1, "T{ti} {shape}: {} slopes over {q:?}", hit.len());
                            tops.push((q, hit[0]));
                            // over a room the underside never comes down below the wall tops
                            if super::super::room::inside(l, q) {
                                assert!(hit[0] >= r.zb - 1e-6, "T{ti} {shape}: underside {} inside the room at {q:?}", hit[0]);
                            }
                        } else {
                            assert!(hit.len() <= 1 && (hit.is_empty() || super::super::room::inside(&eave, q) || (0..8).any(|i| seg(q, eave[i], eave[(i + 1) % 8]).0 <= 1.0)), "T{ti} {shape}: a slope out past the eaves at {q:?}");
                        }
                    }
                }
                for (q, z) in &tops {
                    for (q2, z2) in &tops {
                        if len2(sub2(*q, *q2)) < 7.5 {
                            assert!((z - z2).abs() < 7.5 * tan + 0.01, "T{ti} {shape}: step at {q:?}");
                        }
                    }
                }
            }
        }
        // a step, two rooms offset along their shared wall, takes no one roof
        assert!(!fits(&[[0.0, 0.0], [256.0, 0.0], [256.0, 128.0], [512.0, 128.0], [512.0, 384.0], [256.0, 384.0], [256.0, 256.0], [0.0, 256.0]]));
    }

    fn seg(q: V2, a: V2, b: V2) -> (f64, f64) {
        let d = sub2(b, a);
        let t = dot2(sub2(q, a), d) / dot2(d, d);
        let p = add2(a, mul2(d, t.clamp(0.0, 1.0)));
        (len2(sub2(q, p)), t)
    }

    #[test]
    fn square_hip_is_a_pyramid() {
        let mut r = roof("hip");
        r.rect = vec![[0.0, 0.0], [256.0, 0.0], [256.0, 256.0], [0.0, 256.0]];
        let b = roof_brushes(&r).unwrap();
        parse_all(&b);
    }
}
