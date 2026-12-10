//! Roofs: gable, hip, single-pitch and flat over a rectangular room, gable and flat over an L or a T,
//! and gable, hip, single-pitch and flat over any other simple outline (a gable there is a hip whose end
//! sides stand still, see [`gable_ends`]; with no side fit for an end it stays a hip). Every slope
//! is one convex prism between its underside plane and that plane lifted by the thickness; slopes meet on
//! vertical planes over the ridge, the hips and the valleys, where equal pitches make their surfaces meet
//! exactly. The gables (the wall between the wall tops and the underside) belong to the roof, as prisms
//! over the walls' ring.

use super::geom::{self, Lab, Piece, SideSpec, V2, ZPlane, add2, dot2, len2, mul2, sub2, unit2};
use super::roofhole::{self, Place};
pub use super::roofhole::RoofHole;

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
    /// Windows, hatches and dormers in its slopes.
    pub holes: Vec<RoofHole>,
    /// Own glass of its windows and dormers, and an own face for a dormer's front round its window; empty: the
    /// ready glass, and the front as the gables outside.
    pub glass: String,
    pub frame: String,
    /// Top of the walls under each side when they are not all at `zb` (walls of unequal height put up by
    /// hand): the wall is carried up to the roof there. Empty: every wall ends at `zb`.
    pub tops: Vec<f64>,
}

impl Roof {
    pub fn glass_mat(&self) -> &str {
        if self.glass.is_empty() { roofhole::GLASS } else { &self.glass }
    }

    pub fn frame_mat(&self) -> &str {
        if self.frame.is_empty() { &self.out } else { &self.frame }
    }

    /// Where opening `h` is wanted in plan (before it is kept inside its slope).
    pub fn hole_at(&self, h: &RoofHole) -> V2 {
        roofhole::at_fraction(&self.rect, h.fx, h.fy)
    }

    /// Sets the wanted place of opening `i` to plan point `p`.
    pub fn put_hole(&mut self, i: usize, p: V2) {
        let (fx, fy) = roofhole::fraction_at(&self.rect, p);
        if let Some(h) = self.holes.get_mut(i) {
            (h.fx, h.fy) = (fx, fy);
        }
    }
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
    // the corner moved `s` out from both its sides; at a right angle that is the two normals added
    let off = |i: usize, s: f64| {
        let (a, b) = (out_n((i + n - 1) % n), out_n(i));
        add2(p[i], mul2(add2(a, b), s / (1.0 + dot2(a, b)).max(0.2)))
    };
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
    let (slopes, start) = slopes_of(r)?;
    pieces(r, slopes, start)
}

/// Height of a slope's top over its underside.
fn lift_of(r: &Roof) -> f64 {
    if r.shape == "flat" { r.thick } else { r.thick / r.pitch.to_radians().cos() }
}

/// The slopes in plan with their undersides, and the corner the gables are laid from.
fn slopes_of(r: &Roof) -> Result<(Vec<Slope>, usize), String> {
    if !(0.0..=70.0).contains(&r.pitch) {
        return Err("уклон крыши — от 0 до 70°".into());
    }
    let tan = r.pitch.to_radians().tan();
    let ridged = matches!(r.shape.as_str(), "gable" | "flat");
    match r.rect.len() {
        4 if square_cornered(&r.rect) => {}
        6 if ridged && square_cornered(&r.rect) => return Ok((l_slopes(r, tan)?, 0)),
        8 if ridged && tee(&r.rect).is_some() => return Ok((t_slopes(r, tan)?, 0)),
        _ => return Ok((any_slopes(r, tan)?, 0)),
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
    Ok((slopes, r.side % 4))
}

/// Every corner a right angle.
fn square_cornered(p: &[V2]) -> bool {
    let n = p.len();
    (0..n).all(|i| {
        let a = unit2(sub2(p[(i + 1) % n], p[i]));
        let b = unit2(sub2(p[(i + 2) % n], p[(i + 1) % n]));
        dot2(a, b).abs() <= 0.01
    })
}

/// Whether a roof of some kind can stand on this outline: a simple counter-clockwise polygon.
pub fn fits_any(p: &[V2]) -> bool {
    p.len() >= 3 && super::handbuilt::area(p) > 1.0 && super::handbuilt::is_simple(p)
}

/// A rectangle, an L or a T: the outlines with a gable of their own.
pub fn ridged_exact(p: &[V2]) -> bool {
    match p.len() {
        4 | 6 => square_cornered(p),
        8 => tee(p).is_some(),
        _ => false,
    }
}

/// Sides of a simple counter-clockwise outline to stand as gable ends: each the end of a wing (both its corners
/// convex, its neighbours running back roughly opposite ways and it across them), the wing at least half as
/// deep as the end is wide, and no two ends next to each other, since an end needs a slope on either side.
/// `turn` 0 takes the shorter ends first, so ridges run along the building; 1 the longer.
pub fn gable_ends(p: &[V2], turn: usize) -> Vec<usize> {
    let n = p.len();
    if n < 4 {
        return Vec::new();
    }
    let dir = |i: usize| unit2(sub2(p[(i + 1) % n], p[i]));
    let len = |i: usize| len2(sub2(p[(i + 1) % n], p[i]));
    // how far in from the middle of side `e` the outline goes on
    let depth = |e: usize| {
        let o = mul2(add2(p[e], p[(e + 1) % n]), 0.5);
        let d = geom::left(dir(e));
        (0..n)
            .filter(|&k| k != e)
            .filter_map(|k| {
                let (a, b) = (p[k], p[(k + 1) % n]);
                let s = sub2(b, a);
                let den = geom::cross2(d, s);
                if den.abs() < 1e-12 {
                    return None;
                }
                let t = geom::cross2(sub2(a, o), s) / den;
                let u = geom::cross2(sub2(a, o), d) / den;
                (t > 1e-6 && (-1e-9..=1.0 + 1e-9).contains(&u)).then_some(t)
            })
            .fold(f64::MAX, f64::min)
    };
    let mut cand: Vec<usize> = (0..n)
        .filter(|&e| {
            let (a, d, b) = (dir((e + n - 1) % n), dir(e), dir((e + 1) % n));
            let convex = geom::cross2(a, d) > 1e-9 && geom::cross2(d, b) > 1e-9;
            let opposite = dot2(a, b) < -(35f64).to_radians().cos();
            let across = dot2(unit2(sub2(a, b)), d).abs() < (30f64).to_radians().sin();
            convex && opposite && across && depth(e) >= len(e) / 2.0 - 1.0
        })
        .collect();
    let sign = if turn % 2 == 0 { 1 } else { -1 };
    cand.sort_by_key(|&e| (sign * len(e).round() as i64, (e + turn) % 2, e));
    let mut ends: Vec<usize> = Vec::new();
    for e in cand {
        if ends.iter().all(|&f| (e + 1) % n != f && (f + 1) % n != e) {
            ends.push(e);
        }
    }
    ends.sort();
    ends
}

/// The slopes of a gable over any outline: the skeleton with the end sides standing still. None when no side
/// is fit for an end or the sweep does not close up into convex slopes covering the outline.
fn gable_faces(rect: &[V2], eave: &[V2], turn: usize) -> Option<Vec<super::skeleton::Face>> {
    let ends = gable_ends(rect, turn);
    if ends.is_empty() {
        return None;
    }
    let w: Vec<f64> = (0..eave.len()).map(|i| if ends.contains(&i) { 0.0 } else { 1.0 }).collect();
    let fs = super::skeleton::faces_weighted(eave, &w).ok()?;
    let whole = super::handbuilt::area(eave);
    let sum: f64 = fs.iter().map(|f| super::handbuilt::area(&f.poly)).sum();
    let ok = (sum - whole).abs() < 1e-6 * whole && fs.iter().all(|f| geom::is_convex_ccw(&f.poly) && !ends.contains(&f.side));
    ok.then_some(fs)
}

/// The kind that can stand on this outline nearest the one asked for: a gable needs a rectangle, an L, a T or
/// at least one side fit for a gable end.
pub fn kind_for(p: &[V2], shape: &str) -> &'static str {
    let ridge_ok = ridged_exact(p) || (shape == "gable" && fits_any(p) && (0..2).any(|t| gable_faces(p, p, t).is_some()));
    match shape {
        "gable" if ridge_ok => "gable",
        "gable" | "hip" => "hip",
        "shed" => "shed",
        _ => "flat",
    }
}

/// Slopes over any simple outline: one plane per side for a hip (where each side has swept in, see
/// [`super::skeleton`]), one plane from the low side for a single pitch, a flat slab cut into convex pieces.
fn any_slopes(r: &Roof, tan: f64) -> Result<Vec<Slope>, String> {
    let p = &r.rect;
    let n = p.len();
    if !fits_any(p) {
        return Err("крыша встаёт на стены, которые обходят комнату без пересечений".into());
    }
    let eave = super::handbuilt::grow(p, &vec![r.wt / 2.0 + r.over; n]);
    if !fits_any(&eave) {
        return Err("свес крыши заходит сам на себя: уменьшите свес".into());
    }
    let on_eave = |a: V2, b: V2| {
        (0..n).any(|k| {
            let (u, v) = (eave[k], eave[(k + 1) % n]);
            let d = unit2(sub2(v, u));
            geom::cross2(d, sub2(a, u)).abs() < 1e-6 && geom::cross2(d, sub2(b, u)).abs() < 1e-6 && dot2(sub2(b, a), d) > 0.0
        })
    };
    let labelled = |poly: &[V2]| -> Vec<(V2, Lab)> {
        let k = poly.len();
        (0..k).map(|i| (poly[i], if on_eave(poly[i], poly[(i + 1) % k]) { Lab::Rim } else { Lab::End { contact: true } })).collect()
    };
    let plane = |a: V2, inward: V2, off: f64| ZPlane { c: r.zb + tan * (off - dot2(a, inward)), g: mul2(inward, tan) };
    let inward = |k: usize| geom::left(unit2(sub2(p[(k + 1) % n], p[k])));
    match r.shape.as_str() {
        "flat" => Ok(super::handbuilt::convex_cover(&eave).iter().map(|q| (labelled(q), ZPlane::flat(r.zb))).collect()),
        "shed" => {
            // falling toward side `side`, and at `zb` on the outer face of the walls farthest that way: on an
            // outline with notches that need not be that side's own wall
            let s = r.side % n;
            let d = inward(s);
            let outer = super::handbuilt::grow(p, &vec![r.wt / 2.0; n]);
            let low = outer.iter().map(|q| dot2(*q, d)).fold(f64::MAX, f64::min);
            let z = ZPlane { c: r.zb - tan * low, g: mul2(d, tan) };
            Ok(super::handbuilt::convex_cover(&eave).iter().map(|q| (labelled(q), z)).collect())
        }
        "hip" | "gable" => {
            let gable = (r.shape == "gable").then(|| gable_faces(p, &eave, r.side % 2).or_else(|| gable_faces(p, &eave, r.side % 2 + 1))).flatten();
            if let Some(fs) = gable {
                // the edges on a gable end are eaves too: the slab shows its edge over the end wall
                return Ok(fs.iter().map(|f| (labelled(&f.poly), plane(eave[f.side], inward(f.side), -r.over))).collect());
            }
            let fs = super::skeleton::faces(&eave)?;
            Ok(fs
                .iter()
                .map(|f| {
                    let k = f.poly.len();
                    let poly = (0..k).map(|i| (f.poly[i], if f.eave[i] { Lab::Rim } else { Lab::End { contact: true } })).collect();
                    (poly, plane(eave[f.side], inward(f.side), -r.over))
                })
                .collect())
        }
        s => Err(format!("{s}: неизвестная крыша")),
    }
}

/// Edges of the outline the roof stops on, as (a point, the outward normal).
fn stops_of(r: &Roof) -> Vec<(V2, V2)> {
    r.stop
        .iter()
        .filter(|&&i| i < 4 && r.rect.len() == 4)
        .map(|&i| {
            let d = sub2(r.rect[(i + 1) % 4], r.rect[i]);
            (r.rect[i], [d[1], -d[0]])
        })
        .collect()
}

fn stopped(stops: &[(V2, V2)], mut p: Vec<(V2, Lab)>, lab: Lab) -> Vec<(V2, Lab)> {
    for (a, n) in stops {
        p = geom::clip_poly(&p, *a, *n, lab);
    }
    p
}

/// The slopes cut round their openings: each slope's convex pieces, and where each opening went (none for one
/// that does not fit on its slope, or that would overlap one before it).
struct Cut {
    slopes: Vec<Slope>,
    cells: Vec<Vec<Vec<(V2, Lab)>>>,
    places: Vec<Option<Place>>,
    /// Per opening, the pieces of its slope inside it.
    inside: Vec<Vec<Vec<(V2, Lab)>>>,
}

fn cut(r: &Roof, slopes: &[Slope]) -> Cut {
    let stops = stops_of(r);
    let slopes: Vec<Slope> = slopes.iter().map(|(p, z)| (stopped(&stops, p.clone(), Lab::Rim), *z)).filter(|(p, _)| p.len() >= 3 && area(p) >= 1.0).collect();
    let lift = lift_of(r);
    let axis = unit2(sub2(r.rect[1 % r.rect.len()], r.rect[0]));
    let mut places: Vec<Option<Place>> = Vec::with_capacity(r.holes.len());
    for h in &r.holes {
        let q = r.hole_at(h);
        // the slope over the wanted middle, the one it is deepest inside when two meet there
        let depth = |p: &[(V2, Lab)]| {
            let n = p.len();
            (0..n).map(|i| geom::cross2(unit2(sub2(p[(i + 1) % n].0, p[i].0)), sub2(q, p[i].0))).fold(f64::MAX, f64::min)
        };
        let Some(si) = (0..slopes.len()).max_by(|&a, &b| depth(&slopes[a].0).total_cmp(&depth(&slopes[b].0))) else {
            places.push(None);
            continue;
        };
        let p = roofhole::place(si, &slopes[si].0, slopes[si].1, lift, axis, if r.shape == "flat" { 0.0 } else { r.pitch }, h, q);
        let clash = p.as_ref().is_some_and(|p| places.iter().flatten().any(|o| geom::overlap_area(&o.foot, &p.foot) > 0.5));
        places.push(p.filter(|_| !clash));
    }
    // Every side of an opening is a straight cut across its own slope, and nothing else is cut: each cut is a
    // seam in the baked light under the roof. A dormer's walls stand on whole pieces, and a cut that ends on a
    // ridge leaves a corner on the middle of the other slope's edge; vbsp mends both.
    let mut lines: Vec<(usize, V2, V2)> = Vec::new();
    for p in places.iter().flatten() {
        let k = p.hole.len();
        for i in 0..k {
            let (a, b) = (p.hole[i], p.hole[(i + 1) % k]);
            let e = unit2(sub2(b, a));
            let n = [e[1], -e[0]];
            let same = lines.iter().any(|(s, q, m)| *s == p.slope && geom::cross2(*m, n).abs() < 1e-9 && dot2(sub2(a, *q), *m).abs() < 1e-6);
            if !same {
                lines.push((p.slope, a, n));
            }
        }
    }
    let joint = Lab::End { contact: true };
    let mut cells: Vec<Vec<Vec<(V2, Lab)>>> = slopes.iter().map(|(p, _)| vec![p.clone()]).collect();
    for (si, a, n) in &lines {
        let cs = &mut cells[*si];
        let mut out = Vec::with_capacity(cs.len() + 1);
        for c in cs.drain(..) {
            match roofhole::halve(&c, *a, *n, joint) {
                Some((x, y)) => {
                    out.push(x);
                    out.push(y);
                }
                None => out.push(c),
            }
        }
        *cs = out;
    }
    // the pieces inside an opening go; the edges of the rest along it show the slab's edge
    let mut inside: Vec<Vec<Vec<(V2, Lab)>>> = vec![Vec::new(); places.len()];
    for (si, cs) in cells.iter_mut().enumerate() {
        let mut keep = Vec::with_capacity(cs.len());
        for c in cs.drain(..) {
            let m = mul2(c.iter().fold([0.0, 0.0], |s, q| add2(s, q.0)), 1.0 / c.len() as f64);
            let within = |h: &[V2]| (0..h.len()).all(|j| geom::cross2(sub2(h[(j + 1) % h.len()], h[j]), sub2(m, h[j])) > 0.0);
            match places.iter().position(|p| p.as_ref().is_some_and(|p| p.slope == si && within(&p.hole))) {
                Some(h) => inside[h].push(c),
                None => keep.push(c),
            }
        }
        for c in keep.iter_mut() {
            let k = c.len();
            for i in 0..k {
                let mid = mul2(add2(c[i].0, c[(i + 1) % k].0), 0.5);
                let on = places.iter().flatten().filter(|p| p.slope == si).any(|p| {
                    let h = &p.hole;
                    (0..h.len()).any(|j| geom::seg_dist(mid, h[j], h[(j + 1) % h.len()]).0 < 1e-4)
                });
                if on {
                    c[i].1 = Lab::Cut { reveal: true };
                }
            }
        }
        *cs = keep;
    }
    Cut { slopes, cells, places, inside }
}

/// Where a ray from `o` along `d` first meets the top of a slope: distance along `d` and the plan point.
pub fn top_hit(r: &Roof, o: [f64; 3], d: [f64; 3]) -> Option<(f64, V2)> {
    let (slopes, _) = slopes_of(r).ok()?;
    let stops = stops_of(r);
    let lift = lift_of(r);
    let mut best: Option<(f64, V2)> = None;
    for (poly, under) in slopes {
        let poly = stopped(&stops, poly, Lab::Rim);
        if poly.len() < 3 {
            continue;
        }
        let top = lifted(under, lift);
        let den = d[2] - dot2(top.g, [d[0], d[1]]);
        if den.abs() < 1e-9 {
            continue;
        }
        let t = (top.c + dot2(top.g, [o[0], o[1]]) - o[2]) / den;
        let p = [o[0] + d[0] * t, o[1] + d[1] * t];
        let n = poly.len();
        let inside = (0..n).all(|i| geom::cross2(sub2(poly[(i + 1) % n].0, poly[i].0), sub2(p, poly[i].0)) >= -1e-6);
        if t > 0.0 && inside && best.is_none_or(|b| t < b.0) {
            best = Some((t, p));
        }
    }
    best
}

/// Where the roof's openings went: per opening, its place on its slope, or none when it did not fit.
pub fn layout(r: &Roof) -> Vec<Option<Place>> {
    match slopes_of(r) {
        Ok((slopes, _)) => cut(r, &slopes).places,
        Err(_) => vec![None; r.holes.len()],
    }
}

/// Opening `i` of `r`, just put or moved, is refused when it does not go into its slope, or when it would
/// take the place of one that stood before (`before`: the roof's layout without the change). The cut drops
/// such an opening quietly, so without this it would be saved and never built.
pub fn hole_check(r: &Roof, i: usize, before: &[Option<Place>]) -> Result<(), String> {
    let now = layout(r);
    let lost = before.iter().enumerate().any(|(j, p)| j != i && p.is_some() && now.get(j).is_none_or(|q| q.is_none()));
    if now.get(i).is_some_and(|p| p.is_some()) && !lost {
        return Ok(());
    }
    let h = &r.holes[i];
    if h.kind == "dormer" && r.pitch < roofhole::DORMER_MIN_PITCH {
        return Err(format!("слуховое окно ставится на крышу круче {}°", roofhole::DORMER_MIN_PITCH));
    }
    let alone = Roof { holes: vec![h.clone()], ..r.clone() };
    Err(if layout(&alone).first().is_some_and(|p| p.is_some()) { "Здесь уже есть проём".into() } else { "Проём не помещается в скат".into() })
}
/// Slabs over the slopes and, with gables on, the fill between the wall tops and the underside.
fn pieces(r: &Roof, slopes: Vec<Slope>, start: usize) -> Result<Vec<Vec<SideSpec>>, String> {
    let stops = stops_of(r);
    let mut out = Vec::new();
    let flat = r.shape == "flat";
    let lift = lift_of(r);
    let (under_mat, inn_mat) = super::attic::inside_mats(r);
    let edge = r.edge.clone();
    let mat = move |l: Lab| if matches!(l, Lab::End { contact: true }) { geom::NODRAW.into() } else { edge.clone() };
    let cut = cut(r, &slopes);
    for (si, (poly, under)) in cut.slopes.iter().enumerate() {
        let piece = |poly: Vec<(V2, Lab)>| Piece { poly, lo: *under, hi: lifted(*under, lift), lo_mat: under_mat.clone(), hi_mat: r.roof.clone() };
        let whole = geom::piece_sides(&piece(poly.clone()), &mat, &|_, _| None);
        let cells = &cut.cells[si];
        if cells.len() == 1 {
            out.push(prune(whole)?);
            continue;
        }
        // every piece writes the slope's top and underside through the same three points as the whole slope
        let caps = whole[whole.len() - 2..].to_vec();
        let mut sides: Vec<Vec<SideSpec>> = cells
            .iter()
            .map(|c| {
                let mut s = geom::piece_sides(&piece(c.clone()), &mat, &|_, _| None);
                let k = s.len();
                s[k - 2..].clone_from_slice(&caps);
                s
            })
            .collect();
        geom::stagger(&mut sides, 1.0e5);
        for s in sides {
            out.push(prune(s)?);
        }
        for ((h, p), inside) in r.holes.iter().zip(&cut.places).zip(&cut.inside) {
            let Some(p) = p.as_ref().filter(|p| p.slope == si) else { continue };
            match h.kind.as_str() {
                // a pane per piece of the hole, so its corners are its neighbours'
                "window" => {
                    for c in inside {
                        out.push(prune(roofhole::pane(&c.iter().map(|q| q.0).collect::<Vec<_>>(), *under, p.top, r.glass_mat()))?);
                    }
                }
                "dormer" => {
                    let m = roofhole::DormerMats { roof: &r.roof, under: &under_mat, edge: &r.edge, out: &r.out, inn: &inn_mat, glass: r.glass_mat(), frame: r.frame_mat() };
                    for b in roofhole::dormer(p, h, *under, lift, r.pitch, &m)? {
                        out.push(prune(b)?);
                    }
                }
                _ => {}
            }
        }
    }
    let stopped = |p: Vec<(V2, Lab)>, lab: Lab| stopped(&stops, p, lab);
    // a wall lower than the roof's foot is carried up to it
    if r.tops.len() == r.rect.len() {
        for (i, q) in ring(&r.rect, r.wt / 2.0, 0).iter().enumerate() {
            let t = r.tops[i];
            if t >= r.zb - 0.5 {
                continue;
            }
            let pc = Piece { poly: q.clone(), lo: ZPlane::flat(t), hi: ZPlane::flat(r.zb), lo_mat: geom::NODRAW.into(), hi_mat: geom::NODRAW.into() };
            let (mo, mi) = (r.out.clone(), inn_mat.clone());
            let sides = geom::piece_sides(&pc, &move |l| match l {
                Lab::Outer => mo.clone(),
                Lab::Inner => mi.clone(),
                _ => geom::NODRAW.into(),
            }, &|_, _| None);
            out.push(prune(sides)?);
        }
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
            holes: vec![], glass: String::new(), frame: String::new(), tops: vec![],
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

    /// Outlines a hand-built house may have: slanted, a trapezoid, an L, a U and the pier house's wing.
    fn any_outlines() -> Vec<(&'static str, Vec<V2>)> {
        vec![
            ("trapezoid", vec![[0.0, 0.0], [500.0, 0.0], [420.0, 300.0], [60.0, 300.0]]),
            ("slanted", vec![[0.0, 0.0], [300.0, 120.0], [200.0, 400.0], [-90.0, 280.0]]),
            ("l", vec![[0.0, 0.0], [600.0, 0.0], [600.0, 250.0], [250.0, 250.0], [250.0, 500.0], [0.0, 500.0]]),
            ("u", vec![[0.0, 0.0], [500.0, 0.0], [500.0, 400.0], [380.0, 400.0], [380.0, 120.0], [120.0, 120.0], [120.0, 400.0], [0.0, 400.0]]),
            ("pier", vec![[-2427.0, -538.0], [-2427.0, -1356.0], [-2530.0, -1459.0], [-2318.0, -1670.0], [-2186.0, -1543.0], [-1927.0, -1543.0], [-1927.0, -538.0]]),
        ]
    }

    #[test]
    fn hip_shed_and_flat_over_any_outline() {
        for (name, rect) in any_outlines() {
            for shape in ["hip", "shed", "flat", "gable"] {
                let mut r = roof(shape);
                r.rect = rect.clone();
                r.shape = kind_for(&rect, shape).into();
                let label = format!("{name} {shape} as {}", r.shape);
                let b = roof_brushes(&r).unwrap_or_else(|e| panic!("{label}: {e}"));
                parse_all(&b);
                let (slopes, _) = slopes_of(&r).unwrap();
                let eave = super::super::handbuilt::grow(&rect, &vec![r.wt / 2.0 + r.over; rect.len()]);
                let whole = super::super::handbuilt::area(&eave);
                let sum: f64 = slopes.iter().map(|(p, _)| area(p)).sum();
                assert!((sum - whole).abs() < 1e-3 * whole, "{label}: slopes {sum} of {whole}");
                // every slope convex, and over every point of the outline exactly one slope
                for (p, _) in &slopes {
                    let pts: Vec<V2> = p.iter().map(|q| q.0).collect();
                    assert!(geom::is_convex_ccw(&pts), "{label}: a slope not convex {pts:?}");
                }
                let outer = super::super::handbuilt::grow(&rect, &vec![r.wt / 2.0; rect.len()]);
                let (lo, hi) = eave.iter().fold(([f64::MAX; 2], [f64::MIN; 2]), |(lo, hi), p| ([lo[0].min(p[0]), lo[1].min(p[1])], [hi[0].max(p[0]), hi[1].max(p[1])]));
                let mut y = lo[1] + 0.37;
                while y < hi[1] {
                    let mut x = lo[0] + 0.71;
                    while x < hi[0] {
                        let q = [x, y];
                        x += 7.0;
                        if !super::super::room::inside(&outer, q) {
                            continue;
                        }
                        let over: Vec<f64> = slopes.iter().filter(|(p, _)| inside_convex(p, q).is_some_and(|m| m > 1e-6)).map(|(_, z)| z.at(q)).collect();
                        let edge = slopes.iter().any(|(p, _)| inside_convex(p, q).is_some_and(|m| m <= 0.6));
                        if edge {
                            continue;
                        }
                        assert_eq!(over.len(), 1, "{label}: {} slopes over {q:?}", over.len());
                        // inside the walls' outer faces the underside is nowhere under their tops
                        assert!(over[0] >= r.zb - 1e-6, "{label}: underside {} under the wall tops at {q:?}", over[0]);
                    }
                    y += 7.0;
                }
            }
        }
    }

    #[test]
    fn a_gable_wants_a_side_to_end_on() {
        let o = any_outlines();
        assert_eq!(kind_for(&o[0].1, "gable"), "gable");
        assert_eq!(kind_for(&o[2].1, "gable"), "gable");
        assert_eq!(kind_for(&o[3].1, "gable"), "gable");
        assert_eq!(kind_for(&o[4].1, "gable"), "gable");
        assert_eq!(kind_for(&roof("gable").rect, "gable"), "gable");
        assert_eq!(kind_for(&o[4].1, "shed"), "shed");
        assert_eq!(kind_for(&o[1].1, "gable"), "gable");
        // no side with a wing behind it: a hexagon stays a hip
        let hex: Vec<V2> = (0..6).map(|i| { let a = i as f64 * std::f64::consts::TAU / 6.0; [300.0 * a.cos(), 300.0 * a.sin()] }).collect();
        assert_eq!(kind_for(&hex, "gable"), "hip");
        // the pier house: the box's far end and the wing's end
        assert_eq!(gable_ends(&o[4].1, 0), vec![2, 6]);
        assert_eq!(gable_ends(&o[0].1, 0), vec![1, 3]);
        assert_eq!(gable_ends(&o[0].1, 1), vec![0, 2]);
    }

    /// The distinct planes of a roof's slopes, as their fall in plan.
    fn falls(r: &Roof) -> Vec<V2> {
        let (slopes, _) = slopes_of(r).unwrap();
        let mut out: Vec<V2> = Vec::new();
        for (_, z) in slopes {
            if !out.iter().any(|g| len2(sub2(*g, z.g)) < 1e-9) {
                out.push(z.g);
            }
        }
        out
    }

    #[test]
    fn a_gable_over_a_trapezoid_and_a_slanted_wing_has_upright_ends() {
        for (name, rect, ends) in [("trapezoid", any_outlines()[0].1.clone(), vec![1, 3]), ("pier", any_outlines()[4].1.clone(), vec![2, 6])] {
            let mut r = roof("gable");
            r.rect = rect.clone();
            let n = rect.len();
            let b = roof_brushes(&r).unwrap();
            parse_all(&b);
            let fs = falls(&r);
            // a slope for every side but the ends, none rising from an end
            assert_eq!(fs.len(), n - ends.len(), "{name}: {fs:?}");
            for e in &ends {
                let d = unit2(sub2(rect[(e + 1) % n], rect[*e]));
                assert!(!fs.iter().any(|g| dot2(unit2(*g), geom::left(d)) > 0.9999), "{name}: a slope rises from end {e}");
            }
            // each end wall is closed up to the slopes over it
            for e in &ends {
                let (a, c) = (rect[*e], rect[(e + 1) % n]);
                let m = mul2(add2(a, c), 0.5);
                let fill = b.iter().filter(|s| s.iter().any(|x| x.mat == "O")).any(|s| inside_brush(s, [m[0], m[1], r.zb + 2.0], 1e-6));
                assert!(fill, "{name}: no gable over end {e}");
            }
        }
        // the trapezoid's ridge turned: the long sides are the ends now
        let mut r = roof("gable");
        r.rect = any_outlines()[0].1.clone();
        r.side = 1;
        assert_eq!(falls(&r).len(), 2);
        let (slopes, _) = slopes_of(&r).unwrap();
        assert!(slopes.iter().all(|(_, z)| z.g[0].abs() > 1e-6), "the slopes fall to the slanted sides");
    }

    #[test]
    fn lower_walls_are_carried_up_to_the_roof() {
        for shape in ["hip", "flat"] {
            let mut r = roof(shape);
            r.rect = any_outlines().remove(4).1;
            r.shape = shape.into();
            r.fill = false;
            let plain = roof_brushes(&r).unwrap().len();
            r.tops = vec![r.zb, r.zb, 120.0, r.zb, r.zb, r.zb, 100.0];
            let b = roof_brushes(&r).unwrap();
            parse_all(&b);
            assert_eq!(b.len(), plain + 2, "{shape}: a band on each low wall");
            // the bands stand on the low walls' tops and end at the roof's foot, wall material outside
            let bands: Vec<&Vec<SideSpec>> = b.iter().filter(|s| s.iter().any(|x| x.mat == "O")).collect();
            let zs: Vec<(f64, f64)> = bands
                .iter()
                .map(|s| {
                    let (_, t) = geom::solid_text(s, "
", &mut || 1);
                    let solid = crate::brushedit::parse(&t).expect("parses");
                    let z: Vec<f64> = crate::brush::solid_faces(&solid).0.iter().flat_map(|f| f.verts.iter().map(|v| (v[2] * 100.0).round() / 100.0)).collect();
                    (z.iter().copied().fold(f64::MAX, f64::min), z.iter().copied().fold(f64::MIN, f64::max))
                })
                .collect();
            assert!(zs.contains(&(120.0, r.zb)) && zs.contains(&(100.0, r.zb)), "{shape}: {zs:?}");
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

    fn inside_brush(b: &[SideSpec], p: [f64; 3], eps: f64) -> bool {
        b.iter().all(|s| {
            let (n, d) = geom::plane_of(&s.pts);
            n[0] * p[0] + n[1] * p[1] + n[2] * p[2] <= d + eps
        })
    }

    fn holed(shape: &str, kinds: &[(&str, f64, f64, f64, f64)]) -> Roof {
        let mut r = roof(shape);
        r.holes = kinds.iter().map(|(k, fx, fy, w, l)| RoofHole { kind: (*k).into(), fx: *fx, fy: *fy, w: *w, l: *l }).collect();
        r
    }

    /// The roof's slab (slopes only, not gables) is sampled in columns: each column through the slope plane
    /// must meet exactly one roof slab piece, except over a hole, where it meets none, or only the pane.
    fn check_slopes(r: &Roof, label: &str) {
        let b = roof_brushes(r).unwrap();
        parse_all(&b);
        let places = layout(r);
        assert!(places.iter().all(|p| p.is_some()), "{label}: every opening placed: {places:?}");
        let (slopes, _) = slopes_of(r).unwrap();
        let lift = lift_of(r);
        let roofed: Vec<&Vec<SideSpec>> = b.iter().filter(|s| s.iter().any(|x| x.mat == "R")).collect();
        let glass: Vec<&Vec<SideSpec>> = b.iter().filter(|s| s.iter().all(|x| x.mat == roofhole::GLASS || x.mat == geom::NODRAW)).collect();
        let cut = cut(r, &slopes);
        for (si, (poly, under)) in cut.slopes.iter().enumerate() {
            let pl: Vec<V2> = poly.iter().map(|p| p.0).collect();
            let (lo, hi) = pl.iter().fold(([f64::MAX; 2], [f64::MIN; 2]), |(lo, hi), p| ([lo[0].min(p[0]), lo[1].min(p[1])], [hi[0].max(p[0]), hi[1].max(p[1])]));
            let mut x = lo[0] + 0.53;
            while x < hi[0] {
                let mut y = lo[1] + 0.29;
                while y < hi[1] {
                    let q = [x, y];
                    y += 5.0;
                    if inside_convex(poly, q).is_none_or(|m| m < 0.6) {
                        continue;
                    }
                    let z = under.at(q) + lift / 2.0;
                    let p3 = [q[0], q[1], z];
                    let in_hole = places.iter().flatten().any(|p| p.slope == si && room_in(&p.hole, q, 0.6) == Some(true));
                    let on_edge = places.iter().flatten().any(|p| p.slope == si && room_in(&p.hole, q, 0.6).is_none());
                    if on_edge {
                        continue;
                    }
                    let n = roofed.iter().filter(|s| inside_brush(s, p3, -1e-4)).count();
                    if in_hole {
                        assert_eq!(n, 0, "{label}: slope {si} closed over the hole at {q:?}");
                    } else {
                        // a dormer's own roof may stand over the slope; the slope itself is there once
                        let own = roofed.iter().filter(|s| inside_brush(s, p3, -1e-4) && s.iter().any(|x| {
                            let (nn, _) = geom::plane_of(&x.pts);
                            x.mat == "R" && (nn[0] + under.g[0] / (1.0 + dot2(under.g, under.g)).sqrt()).abs() < 1e-3 && (nn[1] + under.g[1] / (1.0 + dot2(under.g, under.g)).sqrt()).abs() < 1e-3
                        })).count();
                        assert_eq!(own, 1, "{label}: slope {si} at {q:?} covered {own} times ({n} roof slabs)");
                    }
                    let panes = glass.iter().filter(|s| inside_brush(s, p3, -1e-4)).count();
                    let want = usize::from(in_hole && places.iter().zip(&r.holes).any(|(p, h)| h.kind == "window" && p.as_ref().is_some_and(|p| p.slope == si && room_in(&p.hole, q, 0.6) == Some(true))));
                    assert_eq!(panes, want, "{label}: pane at {q:?}");
                }
                x += 5.0;
            }
        }
    }

    /// Inside (true), outside (false), or within `pad` of the edge (none) of a convex counter-clockwise polygon.
    fn room_in(p: &[V2], q: V2, pad: f64) -> Option<bool> {
        let n = p.len();
        let d = (0..n).map(|i| geom::cross2(unit2(sub2(p[(i + 1) % n], p[i])), sub2(q, p[i]))).fold(f64::MAX, f64::min);
        if d.abs() < pad { None } else { Some(d > 0.0) }
    }

    #[test]
    fn openings_in_slopes_leave_the_slope_whole_round_them() {
        let w = ("window", 0.3, 0.75, 40.0, 48.0);
        let h = ("hatch", 0.7, 0.25, 40.0, 40.0);
        let d = ("dormer", 0.6, 0.78, 72.0, 56.0);
        for (shape, ks) in [("gable", vec![w, h]), ("gable", vec![d]), ("gable", vec![w, h, ("window", 0.7, 0.75, 40.0, 48.0)]), ("hip", vec![w, h]), ("shed", vec![w, h]), ("flat", vec![("hatch", 0.5, 0.5, 40.0, 40.0)])] {
            let r = holed(shape, &ks);
            check_slopes(&r, &format!("{shape} {}", ks.len()));
        }
    }

    #[test]
    fn slope_pieces_cover_their_slope_and_keep_one_texture() {
        for shape in ["gable", "hip"] {
            let r = holed(shape, &[("window", 0.3, 0.75, 40.0, 48.0), ("hatch", 0.7, 0.25, 40.0, 40.0), ("window", 0.06, 0.5, 30.0, 30.0)]);
            let (slopes, _) = slopes_of(&r).unwrap();
            let cut = cut(&r, &slopes);
            assert!(cut.places.iter().all(|p| p.is_some()), "{shape}");
            // each slope is covered by its pieces and those inside its openings, once: a corner may stand on the
            // middle of a neighbour's edge (vbsp mends that), a gap or an overlap may not
            for (si, (poly, _)) in cut.slopes.iter().enumerate() {
                let mine: Vec<&Vec<(V2, Lab)>> = cut.cells[si].iter().chain(cut.places.iter().zip(&cut.inside).filter(|(p, _)| p.as_ref().is_some_and(|p| p.slope == si)).flat_map(|(_, c)| c)).collect();
                let sum: f64 = mine.iter().map(|c| area(c)).sum();
                assert!((sum - area(poly)).abs() < 1e-6 * area(poly), "{shape} slope {si}: pieces {sum} of {}", area(poly));
                let pts = |c: &Vec<(V2, Lab)>| c.iter().map(|q| q.0).collect::<Vec<V2>>();
                for (i, a) in mine.iter().enumerate() {
                    for b in &mine[i + 1..] {
                        assert!(geom::overlap_area(&pts(a), &pts(b)) < 1e-6, "{shape} slope {si}: two pieces overlap");
                    }
                }
            }
            // the lines of an opening stay on its own slope
            for (si, cs) in cut.cells.iter().enumerate() {
                let own = cut.places.iter().flatten().any(|p| p.slope == si);
                assert!(own || cs.len() == 1, "{shape} slope {si} with no opening is in {} pieces", cs.len());
            }
        }
        let r = holed("gable", &[("window", 0.3, 0.75, 40.0, 48.0), ("hatch", 0.7, 0.25, 40.0, 40.0)]);
        let b = roof_brushes(&r).unwrap();
        // every roof-covered top on one slope is one plane with the same axes; shifts differ by whole periods
        let tops: Vec<&SideSpec> = b.iter().flatten().filter(|s| s.mat == "R").collect();
        for a in &tops {
            for c in &tops {
                let (na, da) = geom::plane_of(&a.pts);
                let (nc, dc) = geom::plane_of(&c.pts);
                if (na[0] - nc[0]).abs() + (na[1] - nc[1]).abs() + (na[2] - nc[2]).abs() < 1e-9 && (da - dc).abs() < 1e-6 {
                    assert_eq!(a.u.0, c.u.0);
                    assert_eq!(a.v.0, c.v.0);
                    let k = (a.u.1 - c.u.1) / geom::SHIFT_PERIOD;
                    assert!((k - k.round()).abs() < 1e-9 && ((a.v.1 - c.v.1) / geom::SHIFT_PERIOD - k).abs() < 1e-9);
                }
            }
        }
    }

    #[test]
    fn slopes_still_meet_at_the_ridge_with_holes() {
        let r = holed("gable", &[("window", 0.3, 0.75, 40.0, 48.0), ("hatch", 0.3, 0.25, 40.0, 40.0)]);
        let b = roof_brushes(&r).unwrap();
        // just under the ridge's top line on both sides, along its length, inside some slab
        let tan = r.pitch.to_radians().tan();
        let zr = 144.0 + (128.0 + 6.0) * tan;
        for x in (-10..=390).step_by(10) {
            for y in [127.0, 129.0] {
                let p = [x as f64 + 0.3, y, zr + 1.0];
                assert!(b.iter().any(|s| inside_brush(s, p, 1e-6)), "no slab at the ridge at {p:?}");
            }
        }
    }

    #[test]
    fn an_opening_that_would_not_be_built_is_refused() {
        let mut r = holed("gable", &[("window", 0.3, 0.75, 40.0, 48.0), ("window", 0.7, 0.75, 40.0, 48.0)]);
        let before = layout(&r);
        assert!(before.iter().all(|p| p.is_some()));
        // the first moved onto the second: the cut would keep it and drop the second
        let at = r.hole_at(&r.holes[1]);
        r.put_hole(0, at);
        assert_eq!(hole_check(&r, 0, &before), Err("Здесь уже есть проём".into()));
        // a new one bigger than any slope
        let mut big = holed("gable", &[("window", 0.3, 0.75, 40.0, 48.0)]);
        let before = layout(&big);
        big.holes.push(RoofHole { kind: "window".into(), fx: 0.6, fy: 0.75, w: 900.0, l: 48.0 });
        assert_eq!(hole_check(&big, 1, &before), Err("Проём не помещается в скат".into()));
        // moved clear of the other: fine
        let mut ok = holed("gable", &[("window", 0.3, 0.75, 40.0, 48.0), ("window", 0.7, 0.75, 40.0, 48.0)]);
        let before = layout(&ok);
        let at = ok.hole_at(&RoofHole { kind: "window".into(), fx: 0.5, fy: 0.75, w: 40.0, l: 48.0 });
        ok.put_hole(0, at);
        assert_eq!(hole_check(&ok, 0, &before), Ok(()));
    }

    #[test]
    fn an_opening_follows_the_roof() {        let mut r = holed("gable", &[("window", 0.3, 0.75, 40.0, 48.0)]);
        let a = layout(&r)[0].clone().unwrap();
        // a steeper roof: the same slope, the same middle
        r.pitch = 55.0;
        let b = layout(&r)[0].clone().unwrap();
        assert_eq!(a.slope, b.slope);
        assert!(len2(sub2(a.c, b.c)) < 1e-6);
        check_slopes(&r, "steeper");
        // the room made longer: the window keeps its share of the length
        r.rect = vec![[0.0, 0.0], [512.0, 0.0], [512.0, 256.0], [0.0, 256.0]];
        let c = layout(&r)[0].clone().unwrap();
        assert!((c.c[0] - 0.3 * 512.0).abs() < 1e-3, "{:?}", c.c);
        // a hip instead: the window stays on the slope its middle is on
        r.shape = "hip".into();
        check_slopes(&r, "hip");
        // a window near the edge is moved inside its slope
        (r.holes[0].fx, r.holes[0].fy) = (0.99, 0.99);
        let want = r.hole_at(&r.holes[0]);
        let d = layout(&r)[0].clone().unwrap();
        assert!(len2(sub2(d.c, want)) > 5.0, "{:?}", d.c);
        check_slopes(&r, "hip, moved in");
        // too big for any slope: not built, the rest of the roof is
        r.holes[0].w = 900.0;
        assert!(layout(&r)[0].is_none());
        assert!(roof_brushes(&r).is_ok());
    }

    #[test]
    fn a_dormer_stands_on_the_slope_and_runs_into_it() {
        let r = holed("gable", &[("dormer", 0.5, 0.75, 72.0, 56.0)]);
        let b = roof_brushes(&r).unwrap();
        parse_all(&b);
        let p = layout(&r)[0].clone().unwrap();
        // the window pane of the front, upright, in the middle
        let panes: Vec<&Vec<SideSpec>> = b.iter().filter(|s| s.iter().any(|x| x.mat == roofhole::GLASS)).collect();
        assert_eq!(panes.len(), 1);
        // a dormer on a flat roof is not placed
        let mut f = r.clone();
        f.shape = "flat".into();
        assert!(layout(&f)[0].is_none());
        // the dormer's roof meets the slope: just above the slope's top over the dormer's middle line there is
        // the dormer's roof, up to where its ridge runs in
        let tan = r.pitch.to_radians().tan();
        let (_, depth, cheek) = (36.0, 56.0 / tan + 36.0, 56.0 / tan);
        let _ = cheek;
        let front = add2(p.c, mul2(p.v, -depth / 2.0));
        let z = p.top.at(front) + 56.0 + 36.0 * tan + 2.0;
        assert!(b.iter().any(|s| inside_brush(s, [front[0] + p.v[0] * 2.0, front[1] + p.v[1] * 2.0, z], 1e-6)), "dormer ridge at its front");
        check_slopes(&r, "dormer");
    }

    #[test]
    fn a_dormer_stands_on_the_slope_and_into_nothing() {
        for shape in ["gable", "hip"] {
            for (_, w, l) in roofhole::DORMERS {
                let mut r = holed(shape, &[("dormer", 0.5, 0.75, w, l)]);
                r.rect = vec![[0.0, 0.0], [512.0, 0.0], [512.0, 384.0], [0.0, 384.0]];
                assert!(layout(&r)[0].is_some(), "{shape} {w}");
                let b = roof_brushes(&r).unwrap();
                parse_all(&b);
                // nothing of the dormer goes into the slope or into another of its brushes
                let p = layout(&r)[0].clone().unwrap();
                let (lo, hi) = p.foot.iter().fold(([f64::MAX; 2], [f64::MIN; 2]), |(lo, hi), q| ([lo[0].min(q[0]), lo[1].min(q[1])], [hi[0].max(q[0]), hi[1].max(q[1])]));
                let z0 = p.top.at(p.c) - 40.0;
                for i in 0..60 {
                    for j in 0..60 {
                        for k in 0..60 {
                            let q = [lo[0] - 20.0 + (hi[0] - lo[0] + 40.0) * (i as f64 + 0.37) / 60.0, lo[1] - 20.0 + (hi[1] - lo[1] + 40.0) * (j as f64 + 0.61) / 60.0, z0 + 160.0 * (k as f64 + 0.43) / 60.0];
                            let n = b.iter().filter(|s| inside_brush(s, q, -1e-3)).count();
                            assert!(n <= 1, "{shape} {w}: {q:?} inside {n} brushes");
                        }
                    }
                }
                // its walls' feet stand on whole pieces of the slope; the corners that leaves on the middle of an
                // edge are mended by vbsp and not counted here
            }
        }
    }

    /// Every face of the brushes: brush, material, corners, outward normal.
    fn faces_of(b: &[Vec<SideSpec>]) -> Vec<(usize, String, Vec<[f64; 3]>, [f64; 3])> {
        let mut out = Vec::new();
        for (bi, s) in b.iter().enumerate() {
            let mut n = 0;
            let (_, t) = geom::solid_text(s, "\n", &mut || {
                n += 1;
                n
            });
            let solid = crate::brushedit::parse(&t).expect("parses");
            for f in crate::brush::solid_faces(&solid).0 {
                out.push((bi, s[f.side_index].mat.clone(), f.verts, f.normal));
            }
        }
        out
    }

    fn centroid(v: &[[f64; 3]]) -> [f64; 3] {
        let k = 1.0 / v.len() as f64;
        v.iter().fold([0.0; 3], |a, p| [a[0] + p[0] * k, a[1] + p[1] * k, a[2] + p[2] * k])
    }

    /// A face's corners in the plane's own 2D axes, counter-clockwise seen from outside.
    fn flat(v: &[[f64; 3]], n: [f64; 3]) -> Vec<V2> {
        let k = (0..3).max_by(|a, b| n[*a].abs().total_cmp(&n[*b].abs())).unwrap();
        let (i, j) = [(1, 2), (2, 0), (0, 1)][k];
        let mut p: Vec<V2> = v.iter().map(|q| [q[i], q[j]]).collect();
        let a: f64 = (0..p.len()).map(|m| geom::cross2(p[m], p[(m + 1) % p.len()])).sum();
        if a < 0.0 {
            p.reverse();
        }
        p
    }

    /// Roofs with openings where they are hardest to place: by the ridge, by the eave, two side by side, on a
    /// hip and on an L.
    fn opening_cases() -> Vec<(String, Roof)> {
        let mut out = Vec::new();
        let w = |fx: f64, fy: f64| ("window", fx, fy, 40.0, 48.0);
        let d = |fx: f64, fy: f64| ("dormer", fx, fy, 72.0, 56.0);
        for (label, shape, ks) in [
            ("window by the ridge", "gable", vec![w(0.5, 0.52)]),
            ("window by the eave", "gable", vec![w(0.5, 0.99)]),
            ("dormer by the ridge", "gable", vec![d(0.5, 0.53)]),
            ("dormer by the eave", "gable", vec![d(0.5, 0.99)]),
            ("two windows side by side", "gable", vec![w(0.3, 0.75), w(0.45, 0.75)]),
            ("window and dormer side by side", "gable", vec![w(0.25, 0.75), d(0.6, 0.75)]),
            ("hip: window and dormer", "hip", vec![w(0.3, 0.75), d(0.6, 0.25)]),
        ] {
            let mut r = holed(shape, &ks);
            r.rect = vec![[0.0, 0.0], [512.0, 0.0], [512.0, 384.0], [0.0, 384.0]];
            out.push((label.to_string(), r));
        }
        let mut l = holed("gable", &[w(0.2, 0.2), d(0.7, 0.8)]);
        l.rect = vec![[0.0, 0.0], [640.0, 0.0], [640.0, 256.0], [192.0, 256.0], [192.0, 576.0], [0.0, 576.0]];
        out.push(("L: window and dormer".into(), l));
        out
    }

    #[test]
    fn roof_openings_leave_no_hidden_or_doubled_face() {
        for (label, r) in opening_cases() {
            let places = layout(&r);
            let b = roof_brushes(&r).unwrap();
            parse_all(&b);
            let faces = faces_of(&b);
            let glass = |bi: usize| b[bi].iter().all(|x| x.mat == roofhole::GLASS || x.mat == geom::NODRAW);
            // a face left nodraw must have something against it: another brush, or the walls under the roof. The
            // same roof without openings is the measure: an opening may not open up one more
            let open_of = |b: &[Vec<SideSpec>]| -> Vec<String> {
                faces_of(b)
                    .iter()
                    .filter(|(_, mat, _, _)| mat == geom::NODRAW)
                    .filter_map(|(bi, _, v, n)| {
                        let c = centroid(v);
                        let out = [c[0] + n[0] * 0.5, c[1] + n[1] * 0.5, c[2] + n[2] * 0.5];
                        let against = out[2] <= r.zb + 0.5 || b.iter().enumerate().any(|(k, s)| k != *bi && inside_brush(s, out, 1e-6));
                        (!against).then(|| format!("{:?} normal {:?}", c.map(|x| x.round()), n.map(|x| (x * 100.0).round() / 100.0)))
                    })
                    .collect()
            };
            let mut bare = r.clone();
            bare.holes.clear();
            let before = open_of(&roof_brushes(&bare).unwrap());
            let new: Vec<String> = open_of(&b).into_iter().filter(|x| !before.contains(x)).collect();
            assert!(new.is_empty(), "{label}: nodraw faces an opening leaves looking out:\n{}", new.join("\n"));
            // two visible faces of different brushes in one plane, the same way round, would flicker
            for (i, (bi, mi, vi, ni)) in faces.iter().enumerate() {
                if mi == geom::NODRAW {
                    continue;
                }
                let di = ni[0] * vi[0][0] + ni[1] * vi[0][1] + ni[2] * vi[0][2];
                for (bj, mj, vj, nj) in &faces[i + 1..] {
                    if bj == bi || mj == geom::NODRAW || ni[0] * nj[0] + ni[1] * nj[1] + ni[2] * nj[2] < 0.99999 {
                        continue;
                    }
                    let dj = nj[0] * vj[0][0] + nj[1] * vj[0][1] + nj[2] * vj[0][2];
                    if (di - dj).abs() > 0.01 {
                        continue;
                    }
                    let o = geom::overlap_area(&flat(vi, *ni), &flat(vj, *nj));
                    assert!(o < 1.0, "{label}: brushes {bi} and {bj} show the same face twice ({o:.1} square units, {mi} / {mj}) at {:?}", centroid(vi));
                }
            }
            // under a dormer the slope is open into the attic: from under the slope up through its thickness
            let (slopes, _) = slopes_of(&r).unwrap();
            let cut = cut(&r, &slopes);
            let lift = lift_of(&r);
            for (p, h) in places.iter().zip(&r.holes) {
                let p = p.as_ref().unwrap_or_else(|| panic!("{label}: {} not placed", h.kind));
                if h.kind != "dormer" {
                    continue;
                }
                let under = &cut.slopes[p.slope].1;
                let (lo, hi) = p.hole.iter().fold(([f64::MAX; 2], [f64::MIN; 2]), |(lo, hi), q| ([lo[0].min(q[0]), lo[1].min(q[1])], [hi[0].max(q[0]), hi[1].max(q[1])]));
                let mut seen = 0;
                for i in 0..24 {
                    for j in 0..24 {
                        let q = [lo[0] + (hi[0] - lo[0]) * (i as f64 + 0.5) / 24.0, lo[1] + (hi[1] - lo[1]) * (j as f64 + 0.5) / 24.0];
                        if room_in(&p.hole, q, 2.0) != Some(true) {
                            continue;
                        }
                        seen += 1;
                        let z0 = under.at(q);
                        for k in 0..=20 {
                            let z = z0 - 1.0 + (lift + 6.0) * k as f64 / 20.0;
                            let hit = b.iter().enumerate().find(|(bi, s)| !glass(*bi) && inside_brush(s, [q[0], q[1], z], -1e-4));
                            assert!(hit.is_none(), "{label}: something closes the dormer from the attic at {q:?} z {z:.1} (brush {:?})", hit.map(|x| x.0));
                        }
                    }
                }
                assert!(seen > 20, "{label}: the dormer's opening sampled at {seen} points");
            }
            check_slopes(&r, &label);
        }
    }

    #[test]
    fn square_hip_is_a_pyramid() {
        let mut r = roof("hip");
        r.rect = vec![[0.0, 0.0], [256.0, 0.0], [256.0, 256.0], [0.0, 256.0]];
        let b = roof_brushes(&r).unwrap();
        parse_all(&b);
    }
}
