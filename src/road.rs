//! «Дорога»: a strip of thin brushes laid along the smooth line through clicked points ([`crate::shape`]
//! makes it, levels the ground under it and keeps its record).
//!
//! The line is cut into cross-sections where a straight piece would leave the curve or the ground by more
//! than a unit; every piece between two sections is two triangles, each one brush, so a piece is planar
//! whatever the ground does. Texture coordinates are fixed per corner (along the road and across it) and
//! each face gets the affine axes that hit them exactly, so the texture runs along the road and meets itself
//! at every joint.

use crate::brush::V3;

pub struct Surface {
    pub code: &'static str,
    pub name: &'static str,
    pub mat: &'static str,
    /// One tile of the texture spans the road's full width: a road texture with its edge lines painted on.
    pub fit: bool,
}

/// Materials every Garry's Mod install has (hl2_misc).
pub const SURFACES: [Surface; 4] = [
    Surface { code: "asphalt", name: "Асфальт", mat: "CONCRETE/CONCRETEFLOOR037A", fit: true },
    Surface { code: "dirt", name: "Грунт", mat: "NATURE/DIRTFLOOR003A", fit: false },
    Surface { code: "cobble", name: "Булыжник", mat: "STONE/STONEFLOOR011A", fit: false },
    Surface { code: "gravel", name: "Гравий", mat: "NATURE/GRAVELFLOOR004A", fit: false },
];

pub struct Edge {
    pub name: &'static str,
    pub hint: &'static str,
    /// Across, on each side.
    pub width: f64,
    /// Top over the road's top.
    pub rise: f64,
}

pub const EDGES: [Edge; 3] = [
    Edge { name: "без края", hint: "Только полотно дороги", width: 0.0, rise: 0.0 },
    Edge { name: "бордюр", hint: "Бетонный бордюр по обоим краям, чуть выше дороги", width: 16.0, rise: 6.0 },
    Edge { name: "обочина", hint: "Полоса гравия или грунта по обоим краям вровень с дорогой", width: 48.0, rise: -1.0 },
];

pub const KERB_MAT: &str = "CONCRETE/CONCRETEFLOOR011A";

/// The shoulder is gravel, or dirt beside a gravel road.
pub fn shoulder_mat(surface: usize) -> &'static str {
    if SURFACES[surface.min(SURFACES.len() - 1)].code == "gravel" { SURFACES[1].mat } else { SURFACES[3].mat }
}

pub const WIDTH: std::ops::RangeInclusive<f64> = 96.0..=1024.0;
pub const DEFAULT_WIDTH: f64 = 192.0;
/// The road's top over the ground: clears the ground's own triangles between the road's corners.
pub const LIFT: f64 = 3.0;
/// On terrain the brushes reach this far under the ground, so no gap opens over a crest.
pub const BURY: f64 = 16.0;
/// Texels across a fitted texture (the asphalt is 512 wide).
const TEX: f64 = 512.0;
/// Units per texel for the other textures, as the game's floors are made.
const SCALE: f64 = 0.25;
/// A straight piece may leave the curve by this much in plan and in height, and be this long at most.
const TOL_XY: f64 = 1.0;
const TOL_Z: f64 = 0.75;
const MAX_PIECE: f64 = 256.0;
const MAX_TURN_DEG: f64 = 6.0;

/// The edge's width beside a road of this kind.
pub fn edge_width(edge: usize) -> f64 {
    EDGES.get(edge).map_or(0.0, |e| e.width)
}

/// A cross-section: the middle with the ground's height there, the direction in plan, the distance along
/// the road, the half width, and whether the ground is terrain (the brushes then reach into it).
#[derive(Clone, Debug)]
pub struct Station {
    pub c: V3,
    pub t: [f64; 2],
    pub s: f64,
    pub half: f64,
    pub soft: bool,
}

fn unit2(x: f64, y: f64) -> [f64; 2] {
    let l = (x * x + y * y).sqrt().max(1e-9);
    [x / l, y / l]
}

/// Cross-sections along the finely sampled middle line `fine` (z: the ground under the road there): kept
/// where a straight piece would leave the curve, at every clicked point (`knot`) and where the ground changes
/// from terrain to blocks.
pub fn stations(fine: &[V3], half: &[f64], knot: &[bool], soft: &[bool]) -> Vec<Station> {
    let n = fine.len();
    if n < 2 {
        return Vec::new();
    }
    let tan: Vec<[f64; 2]> = (0..n)
        .map(|i| {
            let (a, b) = (fine[i.saturating_sub(1)], fine[(i + 1).min(n - 1)]);
            unit2(b[0] - a[0], b[1] - a[1])
        })
        .collect();
    let mut s = vec![0.0; n];
    for i in 1..n {
        let (a, b) = (fine[i - 1], fine[i]);
        s[i] = s[i - 1] + ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2) + (b[2] - a[2]).powi(2)).sqrt();
    }
    let cos_turn = MAX_TURN_DEG.to_radians().cos();
    // the piece k..m stays within the tolerances of every fine sample between
    let fits = |k: usize, m: usize| -> bool {
        let (a, b) = (fine[k], fine[m]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let l = (dx * dx + dy * dy).sqrt();
        if l > MAX_PIECE || tan[k][0] * tan[m][0] + tan[k][1] * tan[m][1] < cos_turn {
            return false;
        }
        let span = (s[m] - s[k]).max(1e-9);
        (k + 1..m).all(|q| {
            let p = fine[q];
            let off = ((p[0] - a[0]) * dy - (p[1] - a[1]) * dx).abs() / l.max(1e-9);
            let f = (s[q] - s[k]) / span;
            off <= TOL_XY && (p[2] - (a[2] + (b[2] - a[2]) * f)).abs() <= TOL_Z && (half[q] - (half[k] + (half[m] - half[k]) * f)).abs() <= 1.0
        })
    };
    let mut keep = vec![0usize];
    let mut k = 0;
    let mut j = 1;
    while j < n {
        if j + 1 < n && !knot[j] && soft[j] == soft[k] && soft[j + 1] == soft[j] && fits(k, j + 1) {
            j += 1;
            continue;
        }
        keep.push(j);
        k = j;
        j = k + 1;
    }
    keep.into_iter().map(|i| Station { c: fine[i], t: tan[i], s: s[i], half: half[i], soft: soft[i] }).collect()
}

/// One brush of the road: its top corners counter-clockwise in plan, their texture coordinates in texels,
/// which of its edges (corner i to i + 1) show (the road's sides and ends), its material and its bottom.
#[derive(Clone, Debug)]
pub struct Tri {
    pub p: [V3; 3],
    pub uv: [[f64; 2]; 3],
    pub shows: [bool; 3],
    pub mat: &'static str,
    pub bottom: f64,
}

/// Corners land on quarter units: two pieces meeting at a corner then name it with the same numbers.
fn q(v: f64) -> f64 {
    (v * 4.0).round() / 4.0
}

fn cross2(a: V3, b: V3, c: V3) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

/// The band between offsets `a` and `b` from the middle (each `f` half widths plus `k` units, left
/// positive; `a` right of `b`), its top `rise` over the road's top, cut into triangles.
fn strip(st: &[Station], a: (f64, f64), b: (f64, f64), rise: f64, mat: &'static str, uv: &dyn Fn(f64, &Station) -> [f64; 2], out: &mut Vec<Tri>) {
    let n = st.len();
    if n < 2 {
        return;
    }
    // a line beside the middle; on the inside of a bend tighter than the offset it would run backwards, so
    // it stops there until the bend lets it go on
    let line = |f: f64, k: f64| -> Vec<(V3, f64)> {
        let mut out: Vec<(V3, f64)> = Vec::with_capacity(n);
        for (i, x) in st.iter().enumerate() {
            let off = f * x.half + k;
            let p = [q(x.c[0] - x.t[1] * off), q(x.c[1] + x.t[0] * off), q(x.c[2] + LIFT + rise)];
            match out.last() {
                Some(&(l, _)) if i > 0 && (p[0] - l[0]) * x.t[0] + (p[1] - l[1]) * x.t[1] <= 0.5 => out.push((l, off)),
                _ => out.push((p, off)),
            }
        }
        out
    };
    let (la, lb) = (line(a.0, a.1), line(b.0, b.1));
    let area = |t: [V3; 3]| cross2(t[0], t[1], t[2]) / 2.0;
    for i in 0..n - 1 {
        let (x0, x1) = (&st[i], &st[i + 1]);
        let corner = |p: (V3, f64), x: &Station| (p.0, uv(p.1, x));
        let (pa, pb, pc, pd) = (corner(la[i], x0), corner(la[i + 1], x1), corner(lb[i + 1], x1), corner(lb[i], x0));
        let (start, end) = (i == 0, i + 2 == n);
        let bury = if x0.soft || x1.soft { BURY } else { 0.0 };
        // two ways to split the quad: the diagonal a–c, or b–d when that one folds
        let ways: [[([(V3, [f64; 2]); 3], [bool; 3]); 2]; 2] = [
            [([pa, pb, pc], [true, end, false]), ([pa, pc, pd], [false, true, start])],
            [([pa, pb, pd], [true, false, start]), ([pb, pc, pd], [end, true, false])],
        ];
        let ok = |w: &[([(V3, [f64; 2]); 3], [bool; 3]); 2]| {
            let ar: Vec<f64> = w.iter().map(|(t, _)| area([t[0].0, t[1].0, t[2].0])).collect();
            ar.iter().all(|x| *x > 4.0 || x.abs() <= 4.0) && ar.iter().any(|x| *x > 4.0)
        };
        let Some(way) = ways.iter().find(|w| ok(w)) else { continue };
        for (t, shows) in way {
            let p = [t[0].0, t[1].0, t[2].0];
            if area(p) <= 4.0 {
                continue;
            }
            let low = p.iter().map(|v| v[2]).fold(f64::MAX, f64::min);
            out.push(Tri { p, uv: [t[0].1, t[1].1, t[2].1], shows: *shows, mat, bottom: low - LIFT - rise - bury });
        }
    }
}

/// The road's brushes: the surface `surface` across the road and, when `edge` asks, a kerb or shoulder strip
/// on each side.
pub fn tris(st: &[Station], surface: usize, edge: usize) -> Vec<Tri> {
    let sf = &SURFACES[surface.min(SURFACES.len() - 1)];
    let mut out = Vec::new();
    let mean_half = st.iter().map(|x| x.half).sum::<f64>() / st.len().max(1) as f64;
    let plain = |off: f64, x: &Station| [off / SCALE, x.s / SCALE];
    if sf.fit {
        // the painted lines sit at the same place across the texture whatever the width: across is a share of
        // the width; along keeps the tile square at the mean width
        let along = TEX / (2.0 * mean_half.max(1.0));
        out.reserve(st.len() * 2);
        strip(st, (-1.0, 0.0), (1.0, 0.0), 0.0, sf.mat, &|off, x| [(off / x.half.max(1.0) + 1.0) / 2.0 * TEX, x.s * along], &mut out);
    } else {
        strip(st, (-1.0, 0.0), (1.0, 0.0), 0.0, sf.mat, &plain, &mut out);
    }
    if let Some(e) = EDGES.get(edge).filter(|e| e.width > 0.0) {
        let mat = if e.rise > 0.0 { KERB_MAT } else { shoulder_mat(surface) };
        strip(st, (-1.0, -e.width), (-1.0, 0.0), e.rise, mat, &plain, &mut out);
        strip(st, (1.0, 0.0), (1.0, e.width), e.rise, mat, &plain, &mut out);
    }
    out
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// The texture axis in the triangle's plane, and its shift, that give each corner its coordinate.
pub fn axis(p: &[V3; 3], t: [f64; 3]) -> Option<(V3, f64)> {
    let (e1, e2) = (sub(p[1], p[0]), sub(p[2], p[0]));
    let (g11, g12, g22) = (dot(e1, e1), dot(e1, e2), dot(e2, e2));
    let det = g11 * g22 - g12 * g12;
    if det.abs() < 1e-6 {
        return None;
    }
    let (d1, d2) = (t[1] - t[0], t[2] - t[0]);
    let (al, be) = ((d1 * g22 - d2 * g12) / det, (d2 * g11 - d1 * g12) / det);
    let v = [al * e1[0] + be * e2[0], al * e1[1] + be * e2[1], al * e1[2] + be * e2[2]];
    Some((v, t[0] - dot(v, p[0])))
}

fn num(v: f64) -> String {
    let r = (v * 1000.0).round() / 1000.0;
    if r == r.trunc() { format!("{}", r as i64) } else { format!("{r}") }
}

/// «[x y z shift] scale» for the axis `v`: the direction written whole, its length as the scale, so a
/// compiler that makes the direction whole gets the same mapping.
fn axis_text(v: V3, shift: f64) -> String {
    let l = dot(v, v).sqrt().max(1e-12);
    format!("[{:.6} {:.6} {:.6} {}] {:.6}", v[0] / l, v[1] / l, v[2] / l, num(shift), 1.0 / l)
}

/// The brush text of one piece: the top textured along the road, the sides that show with the road's
/// material, everything else nodraw.
pub fn tri_text(sid: u64, side_ids: &[u64; 5], t: &Tri, nl: &str) -> String {
    let p = t.p;
    let f = |v: V3| format!("({} {} {})", num(v[0]), num(v[1]), num(v[2]));
    let top = p.iter().map(|v| v[2]).fold(f64::MIN, f64::max);
    let z0 = t.bottom;
    let at = |v: V3, z: f64| [v[0], v[1], z];
    let (ua, va) = (axis(&p, [t.uv[0][0], t.uv[1][0], t.uv[2][0]]), axis(&p, [t.uv[0][1], t.uv[1][1], t.uv[2][1]]));
    let (ut, vt) = match (ua, va) {
        (Some((u, us)), Some((v, vs))) => (axis_text(u, us), axis_text(v, vs)),
        _ => ("[1 0 0 0] 0.25".to_string(), "[0 -1 0 0] 0.25".to_string()),
    };
    let mut sides: Vec<(String, &str, String, String)> = Vec::with_capacity(5);
    // a plane's normal is (p3 − p1) × (p2 − p1): corners counter-clockwise from above go in as a, c, b
    sides.push((format!("{} {} {}", f(p[0]), f(p[2]), f(p[1])), t.mat, ut, vt));
    sides.push((format!("{} {} {}", f(at(p[0], z0)), f(at(p[1], z0)), f(at(p[2], z0))), "TOOLS/TOOLSNODRAW", "[1 0 0 0] 0.25".into(), "[0 -1 0 0] 0.25".into()));
    for k in 0..3 {
        let (a, b) = (p[k], p[(k + 1) % 3]);
        let d = [b[0] - a[0], b[1] - a[1]];
        let l = (d[0] * d[0] + d[1] * d[1]).sqrt().max(1e-9);
        sides.push((
            format!("{} {} {}", f(at(a, top)), f(at(b, top)), f(at(b, z0))),
            if t.shows[k] { t.mat } else { "TOOLS/TOOLSNODRAW" },
            format!("[{:.6} {:.6} 0 0] 0.25", d[0] / l, d[1] / l),
            "[0 0 -1 0] 0.25".into(),
        ));
    }
    let mut s = format!("\tsolid{nl}\t{{{nl}\t\t\"id\" \"{sid}\"{nl}");
    for ((plane, mat, u, v), id) in sides.iter().zip(side_ids) {
        s.push_str(&format!(
            "\t\tside{nl}\t\t{{{nl}\t\t\t\"id\" \"{id}\"{nl}\t\t\t\"plane\" \"{plane}\"{nl}\t\t\t\"material\" \"{mat}\"{nl}\t\t\t\"uaxis\" \"{u}\"{nl}\t\t\t\"vaxis\" \"{v}\"{nl}\t\t\t\"rotation\" \"0\"{nl}\t\t\t\"lightmapscale\" \"16\"{nl}\t\t\t\"smoothing_groups\" \"0\"{nl}\t\t}}{nl}"
        ));
    }
    s.push_str(&format!("\t}}{nl}"));
    s
}

/// The text without its ids: two pieces that read the same are the same piece.
pub fn shape_of(text: &str) -> String {
    text.lines().filter(|l| !l.trim_start().starts_with("\"id\"")).map(str::trim).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A road through `pts` over ground `ground(x, y)`, as the editor lays it: the curve, the stations, the
    /// triangles.
    fn road(pts: &[V3], width: f64, ground: &dyn Fn(f64, f64) -> f64, surface: usize, edge: usize) -> (Vec<V3>, Vec<Station>, Vec<Tri>) {
        let c = crate::points::curve(pts, &vec![width; pts.len()], false, 16.0);
        let fine: Vec<V3> = c.iter().map(|(p, _)| [p[0], p[1], ground(p[0], p[1])]).collect();
        let half: Vec<f64> = c.iter().map(|x| x.1 / 2.0).collect();
        let knot: Vec<bool> = c.iter().map(|(p, _)| pts.iter().any(|q| (q[0] - p[0]).abs() < 1e-6 && (q[1] - p[1]).abs() < 1e-6)).collect();
        let st = stations(&fine, &half, &knot, &vec![true; fine.len()]);
        let t = tris(&st, surface, edge);
        (fine, st, t)
    }

    fn s_curve() -> Vec<V3> {
        vec![[0.0, 0.0, 0.0], [900.0, 500.0, 0.0], [1800.0, -300.0, 0.0], [2600.0, 400.0, 0.0], [3000.0, 1400.0, 0.0]]
    }

    fn hill(x: f64, y: f64) -> f64 {
        300.0 * (-((x - 1500.0).powi(2) + (y - 100.0).powi(2)) / 900.0f64.powi(2)).exp()
    }

    fn seg_dist(p: [f64; 2], line: &[V3]) -> f64 {
        line.windows(2).map(|w| crate::points::seg_dist(w[0], w[1], p[0], p[1]).0).fold(f64::MAX, f64::min)
    }

    fn inside(t: &Tri, x: f64, y: f64) -> bool {
        let c = |a: V3, b: V3| (b[0] - a[0]) * (y - a[1]) - (b[1] - a[1]) * (x - a[0]);
        c(t.p[0], t.p[1]) > 1e-9 && c(t.p[1], t.p[2]) > 1e-9 && c(t.p[2], t.p[0]) > 1e-9
    }

    #[test]
    fn width_stays_the_same_in_bends() {
        let (fine, st, _) = road(&s_curve(), 256.0, &|_, _| 0.0, 1, 0);
        assert!(st.len() > 10 && st.len() < fine.len() / 2, "{} stations of {} samples", st.len(), fine.len());
        // the edges, corners and the middles of their straight pieces, are half the width from the middle line
        let mut tr = Vec::new();
        strip(&st, (-1.0, 0.0), (1.0, 0.0), 0.0, "X", &|o, x| [o, x.s], &mut tr);
        let mut worst: f64 = 0.0;
        for t in &tr {
            for (k, show) in t.shows.iter().enumerate() {
                let (a, b) = (t.p[k], t.p[(k + 1) % 3]);
                // the side edges only: the ends are across the road
                if !show || (a[0] - b[0]).hypot(a[1] - b[1]) < 1.0 || st.iter().take(1).chain(st.last()).any(|x| crate::points::seg_dist(a, b, x.c[0], x.c[1]).0 < 1.0) {
                    continue;
                }
                for f in [0.0, 0.5, 1.0] {
                    let p = [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f];
                    worst = worst.max((seg_dist(p, &fine) - 128.0).abs());
                }
            }
        }
        assert!(worst < 2.5, "the edge strays {worst} units from half the width");
    }

    #[test]
    fn pieces_neither_gap_nor_overlap() {
        let pts = s_curve();
        let (fine, st, tr) = road(&pts, 256.0, &hill, 0, 0);
        let (lo, hi) = fine.iter().fold(([f64::MAX; 2], [f64::MIN; 2]), |(l, h), p| ([l[0].min(p[0]), l[1].min(p[1])], [h[0].max(p[0]), h[1].max(p[1])]));
        let (end0, end1) = (st[0].c, st[st.len() - 1].c);
        let (mut inner, mut once, mut outer, mut stray) = (0, 0, 0, 0);
        let mut y = lo[1] - 300.0;
        while y < hi[1] + 300.0 {
            let mut x = lo[0] - 300.0;
            while x < hi[0] + 300.0 {
                let d = seg_dist([x, y], &fine);
                // clear of the square ends
                let clear = (x - end0[0]).hypot(y - end0[1]) > 200.0 && (x - end1[0]).hypot(y - end1[1]) > 200.0;
                let n = tr.iter().filter(|t| inside(t, x, y)).count();
                if clear && d < 128.0 - 3.0 {
                    inner += 1;
                    once += (n == 1) as usize;
                }
                if clear && d > 128.0 + 3.0 {
                    outer += 1;
                    stray += (n > 0) as usize;
                }
                x += 7.0;
            }
            y += 7.0;
        }
        assert!(inner > 5000, "{inner}");
        assert_eq!(once, inner, "{} of {inner} points under the road are not under exactly one piece", inner - once);
        assert_eq!(stray, 0, "{stray} of {outer} points off the road are under a piece");
    }

    #[test]
    fn texture_runs_on_across_every_joint() {
        for surface in 0..SURFACES.len() {
            let (_, st, tr) = road(&s_curve(), 300.0, &hill, surface, 1);
            let total = st.last().unwrap().s;
            // every corner shared by pieces gets the same texture coordinate from each of them
            let mut at: std::collections::HashMap<(i64, i64, i64, &str), Vec<[f64; 2]>> = std::collections::HashMap::new();
            for t in &tr {
                let (u, v) = (axis(&t.p, [t.uv[0][0], t.uv[1][0], t.uv[2][0]]).unwrap(), axis(&t.p, [t.uv[0][1], t.uv[1][1], t.uv[2][1]]).unwrap());
                for p in t.p {
                    let key = ((p[0] * 4.0) as i64, (p[1] * 4.0) as i64, (p[2] * 4.0) as i64, t.mat);
                    at.entry(key).or_default().push([dot(u.0, p) + u.1, dot(v.0, p) + v.1]);
                }
            }
            let mut shared = 0;
            for list in at.values().filter(|l| l.len() > 1) {
                shared += 1;
                for w in list.windows(2) {
                    assert!((w[0][0] - w[1][0]).abs() < 0.05 && (w[0][1] - w[1][1]).abs() < 0.05, "surface {surface}: {:?} vs {:?}", w[0], w[1]);
                }
            }
            assert!(shared > 50, "{shared}");
            // along the road the coordinate grows with the distance
            let along: Vec<f64> = st.iter().map(|x| x.s).collect();
            assert!(along.windows(2).all(|w| w[1] > w[0]) && total > 3000.0);
        }
    }

    #[test]
    fn the_road_lies_on_its_ground() {
        let (fine, _, tr) = road(&s_curve(), 256.0, &hill, 1, 0);
        // the middle line's ground under the road's top, anywhere along it
        let (mut worst, mut lowest): (f64, f64) = (0.0, f64::MAX);
        for p in fine.iter().step_by(3) {
            let Some(t) = tr.iter().find(|t| inside(t, p[0] + 0.01, p[1] + 0.01)) else { continue };
            let (n, d) = {
                let (e1, e2) = (sub(t.p[1], t.p[0]), sub(t.p[2], t.p[0]));
                let n = [e1[1] * e2[2] - e1[2] * e2[1], e1[2] * e2[0] - e1[0] * e2[2], e1[0] * e2[1] - e1[1] * e2[0]];
                (n, dot(n, t.p[0]))
            };
            let z = (d - n[0] * p[0] - n[1] * p[1]) / n[2];
            worst = worst.max((z - LIFT - p[2]).abs());
            lowest = lowest.min(z - p[2]);
        }
        // within two units of where it should lie, and always clear of the ground it was laid on
        assert!(worst < 2.0, "the road leaves its ground by {worst}");
        assert!(lowest > 1.0, "the road dips to {lowest} over its ground");
        assert!(tr.iter().all(|t| t.bottom < t.p.iter().map(|v| v[2]).fold(f64::MAX, f64::min) - LIFT - 1.0), "the brushes reach into the ground");
    }

    #[test]
    fn a_piece_is_a_sound_brush() {
        let (_, _, tr) = road(&s_curve(), 256.0, &hill, 0, 1);
        for t in tr.iter().step_by(7) {
            let text = tri_text(1, &[2, 3, 4, 5, 6], t, "\n");
            let g = crate::scene::solid_geo(&crate::brushedit::parse(&text).expect("parses"));
            assert_eq!(g.planes.len(), 5);
            for c in t.p {
                for (n, d) in &g.planes {
                    assert!(n[0] * c[0] + n[1] * c[1] + n[2] * c[2] <= d + 0.01, "a plane faces in: {n:?} {d} at {c:?}");
                }
            }
            let top = t.p.iter().map(|v| v[2]).fold(f64::MIN, f64::max);
            assert!((g.hi[2] - top).abs() < 0.01 && (g.lo[2] - t.bottom).abs() < 0.01, "{:?} {:?}", g.lo, g.hi);
        }
        // the kerb stands over the road, the shoulder just under it
        let kerb = tr.iter().filter(|t| t.mat == KERB_MAT).count();
        assert!(kerb > 0 && kerb * 2 >= tr.len() - kerb, "{kerb} of {}", tr.len());
    }

    #[test]
    fn a_tight_bend_does_not_fold() {
        // a hairpin tighter than the road is wide
        let pts = vec![[0.0, 0.0, 0.0], [600.0, 0.0, 0.0], [700.0, 150.0, 0.0], [600.0, 300.0, 0.0], [0.0, 300.0, 0.0]];
        let (_, _, tr) = road(&pts, 256.0, &|_, _| 0.0, 1, 0);
        // no piece turned over and no two pieces cover the same spot
        assert!(tr.iter().all(|t| cross2(t.p[0], t.p[1], t.p[2]) > 0.0));
        let mut twice = 0;
        let mut y = -200.0;
        while y < 500.0 {
            let mut x = -100.0;
            while x < 900.0 {
                twice += (tr.iter().filter(|t| inside(t, x, y)).count() > 1) as usize;
                x += 9.0;
            }
            y += 9.0;
        }
        assert!(twice < 40, "{twice} spots under two pieces");
    }
}
