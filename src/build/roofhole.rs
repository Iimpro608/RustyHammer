//! Openings in roof slopes: a window, a hatch, a dormer. The slope around one is cut into convex pieces whose
//! joints run from the opening's corners out to the slope's own corners or to its eaves and verges, never to a
//! ridge, hip or valley: a corner there would sit on the next slope's edge, a t-junction vbsp patches. The
//! sides of an opening are upright in plan; its place is kept as a fraction of the roof's outline, so it goes
//! along when the house is resized, and is moved back inside its slope when the roof's shape or pitch changes.

use super::geom::{self, Lab, Piece, SideSpec, V2, ZPlane, add2, cross2, dot2, len2, mul2, sub2, unit2};

/// Recipe code and card name.
pub const KINDS: [(&str, &str); 3] = [("window", "Окно в крыше"), ("hatch", "Люк"), ("dormer", "Слуховое окно")];

/// Ready dormers: (card name, outer width, height of its front over the roof).
pub const DORMERS: [(&str, f64, f64); 3] = [("маленькое", 56.0, 40.0), ("среднее", 72.0, 56.0), ("большое", 96.0, 64.0)];

pub const GLASS: &str = "GLASS/GLASSWINDOW007A";
/// Ready glass for windows in a roof, the first is the one a roof has of itself: (card name, material).
pub const GLASSES: [(&str, &str); 4] = [("Обычное", GLASS), ("Мутное", "GLASS/GLASSWINDOW001B"), ("В раме", "GLASS/GLASSWINDOW028A"), ("Зеркальное", "GLASS/REFLECTIVEGLASS001")];
/// Ready faces for a dormer's front besides the gables' outside.
pub const FRAMES: [(&str, &str); 3] = [("Брус", "WOOD/WOODBEAM001A"), ("Тёмный брус", "WOOD/MILBEAMS002"), ("Металл", "METAL/METALWALL001A")];
/// Walls of a dormer.
const DORMER_T: f64 = 8.0;
/// Frame round a dormer's window, sides and top; the sill under it is the same.
const FRAME: f64 = 8.0;
const DORMER_OVER: f64 = 8.0;
/// A dormer on a flatter slope would run far up the roof before its roof met the slope.
pub const DORMER_MIN_PITCH: f64 = 20.0;
/// An opening stays this far inside its slope's edges.
const MARGIN: f64 = 4.0;

#[derive(Clone, Debug, PartialEq)]
pub struct RoofHole {
    pub kind: String,
    /// Middle of the opening as a fraction of the roof outline's box, along its first edge and across.
    pub fx: f64,
    pub fy: f64,
    /// Across the slope (along the eave); for a dormer its outer width.
    pub w: f64,
    /// Along the slope, measured on it; for a dormer the height of its front over the roof.
    pub l: f64,
}

/// The box of a roof outline in the axes of its first edge: origin, axes, extents.
fn outline_box(rect: &[V2]) -> (V2, V2, V2, [f64; 4]) {
    let o = rect[0];
    let ex = if rect.len() > 1 { unit2(sub2(rect[1], rect[0])) } else { [1.0, 0.0] };
    let ey = geom::left(ex);
    let mut b = [f64::MAX, f64::MIN, f64::MAX, f64::MIN];
    for p in rect {
        let (x, y) = (dot2(sub2(*p, o), ex), dot2(sub2(*p, o), ey));
        b = [b[0].min(x), b[1].max(x), b[2].min(y), b[3].max(y)];
    }
    (o, ex, ey, b)
}

/// The plan point of fractions (fx, fy) of `rect`.
pub fn at_fraction(rect: &[V2], fx: f64, fy: f64) -> V2 {
    let (o, ex, ey, b) = outline_box(rect);
    add2(o, add2(mul2(ex, b[0] + fx * (b[1] - b[0])), mul2(ey, b[2] + fy * (b[3] - b[2]))))
}

/// Fractions of `rect` at plan point `p`.
pub fn fraction_at(rect: &[V2], p: V2) -> (f64, f64) {
    let (o, ex, ey, b) = outline_box(rect);
    let (x, y) = (dot2(sub2(p, o), ex), dot2(sub2(p, o), ey));
    let f = |v: f64, lo: f64, hi: f64| if hi - lo > 1e-6 { ((v - lo) / (hi - lo) * 1e5).round() / 1e5 } else { 0.5 };
    (f(x, b[0], b[1]), f(y, b[2], b[3]))
}

/// Ridges, hips, valleys, joints and the sides of an opening already cut: a corner put on one would sit
/// on a neighbour's edge.
fn is_seam(l: Lab) -> bool {
    matches!(l, Lab::End { contact: true } | Lab::Cut { .. })
}

const JOINT: Lab = Lab::End { contact: true };

fn sliver(p: &[(V2, Lab)]) -> f64 {
    let n = p.len();
    let per: f64 = (0..n).map(|i| len2(sub2(p[(i + 1) % n].0, p[i].0))).sum();
    geom::area(p) / (per / 2.0).max(1e-9)
}

/// Strictly convex and counter-clockwise: no corner in a straight line, which would be two sides in one plane.
fn strictly_convex(p: &[(V2, Lab)]) -> bool {
    let n = p.len();
    n >= 3
        && (0..n).all(|i| {
            let a = sub2(p[(i + 1) % n].0, p[i].0);
            let b = sub2(p[(i + 2) % n].0, p[(i + 1) % n].0);
            let (la, lb) = (len2(a), len2(b));
            la > 0.5 && lb > 0.5 && cross2(a, b) > 2e-3 * la * lb
        })
}

/// Convex pieces of convex `ring` (counter-clockwise, each point with the label of the edge leaving it) round
/// a convex `hole` strictly inside it: one piece per edge of the hole, between joints from its corners out to
/// the ring. A joint ends on a corner of the ring or on an edge that is not a seam; the fewest new corners win,
/// then the thickest thinnest piece. The hole's sides get `side`.
pub fn split(ring: &[(V2, Lab)], hole: &[V2], side: Lab) -> Option<Vec<Vec<(V2, Lab)>>> {
    let n = ring.len();
    let m = hole.len();
    if n < 3 || m < 3 {
        return None;
    }
    let c = mul2(hole.iter().fold([0.0, 0.0], |s, p| add2(s, *p)), 1.0 / m as f64);
    // (place along the ring, point, new)
    let cands: Vec<Vec<(f64, V2, bool)>> = hole
        .iter()
        .enumerate()
        .map(|(i, h)| {
            let mut out: Vec<(f64, V2, bool)> = (0..n).map(|k| (k as f64, ring[k].0, false)).collect();
            let prev = unit2(sub2(*h, hole[(i + m - 1) % m]));
            let next = unit2(sub2(hole[(i + 1) % m], *h));
            // straight out from the middle, on the corner's bisector, and halfway from it to either edge
            let bis = unit2(sub2(prev, next));
            let dirs = [unit2(sub2(*h, c)), bis, unit2(add2(bis, prev)), unit2(sub2(bis, next))];
            for d in dirs {
                for k in 0..n {
                    if is_seam(ring[k].1) {
                        continue;
                    }
                    let (a, b) = (ring[k].0, ring[(k + 1) % n].0);
                    let e = sub2(b, a);
                    let den = cross2(d, e);
                    if den.abs() < 1e-9 {
                        continue;
                    }
                    let w = sub2(a, *h);
                    let t = cross2(w, e) / den;
                    let s = cross2(w, d) / den;
                    let le = len2(e);
                    if t > 0.5 && s * le > 2.0 && (1.0 - s) * le > 2.0 {
                        out.push((k as f64 + s, add2(a, mul2(e, s)), true));
                    }
                }
            }
            out
        })
        .collect();
    let total = geom::area(ring) - geom::area(&hole.iter().map(|p| (*p, side)).collect::<Vec<_>>());
    let lab_at = |s: f64| ring[(s.floor() as usize) % n].1;
    let mut best: Option<(f64, Vec<Vec<(V2, Lab)>>)> = None;
    let mut pick = vec![0usize; m];
    loop {
        // the targets in ring order round the hole
        let s0 = cands[0][pick[0]].0;
        let mut unwrapped = Vec::with_capacity(m);
        let mut ok = true;
        let mut last = s0;
        for (i, &p) in pick.iter().enumerate() {
            let mut s = cands[i][p].0;
            if i > 0 {
                while s < last - 1e-9 {
                    s += n as f64;
                }
            }
            if s > s0 + n as f64 + 1e-9 {
                ok = false;
                break;
            }
            last = s;
            unwrapped.push(s);
        }
        if ok {
            let mut pieces = Vec::with_capacity(m);
            let mut area = 0.0;
            let mut thin = f64::MAX;
            for i in 0..m {
                let j = (i + 1) % m;
                let (si, sj) = (unwrapped[i], if j == 0 { unwrapped[0] + n as f64 } else { unwrapped[j] });
                let (ti, tj) = (cands[i][pick[i]].1, cands[j][pick[j]].1);
                let mut p: Vec<(V2, Lab)> = vec![(hole[j], side), (hole[i], JOINT)];
                if sj - si < 1e-9 || len2(sub2(ti, tj)) < 1e-6 {
                    p.push((ti, JOINT));
                } else {
                    p.push((ti, lab_at(si)));
                    let mut k = si.floor() as i64 + 1;
                    while (k as f64) < sj - 1e-9 {
                        let q = ring[(k as usize) % n];
                        if len2(sub2(q.0, ti)) > 1e-6 && len2(sub2(q.0, tj)) > 1e-6 {
                            p.push(q);
                        }
                        k += 1;
                    }
                    p.push((tj, JOINT));
                }
                if !strictly_convex(&p) {
                    ok = false;
                    break;
                }
                area += geom::area(&p);
                thin = thin.min(sliver(&p));
                pieces.push(p);
            }
            if ok && (area - total).abs() < 0.5 && thin >= 1.0 {
                let new = pick.iter().enumerate().filter(|(i, p)| cands[*i][**p].2).count() as f64;
                let score = new * 1e3 - thin.min(500.0);
                if best.as_ref().is_none_or(|b| score < b.0) {
                    best = Some((score, pieces));
                }
            }
        }
        // next combination
        let mut i = 0;
        loop {
            if i == m {
                return best.map(|b| b.1);
            }
            pick[i] += 1;
            if pick[i] < cands[i].len() {
                break;
            }
            pick[i] = 0;
            i += 1;
        }
    }
}

/// Halves convex `p` by the line through `a` with normal `n`: the part on the side `n` points to first. New
/// edges along the line take `lab`. None when the line misses it or only grazes it.
pub fn halve(p: &[(V2, Lab)], a: V2, n: V2, lab: Lab) -> Option<(Vec<(V2, Lab)>, Vec<(V2, Lab)>)> {
    let k = p.len();
    let d: Vec<f64> = p.iter().map(|q| {
        let s = dot2(sub2(q.0, a), n);
        if s.abs() < 1e-6 { 0.0 } else { s }
    }).collect();
    if !d.iter().any(|&s| s > 0.0) || !d.iter().any(|&s| s < 0.0) {
        return None;
    }
    let mut pos: Vec<(V2, Lab)> = Vec::new();
    let mut neg: Vec<(V2, Lab)> = Vec::new();
    for i in 0..k {
        let j = (i + 1) % k;
        let (q, l) = p[i];
        if d[i] >= 0.0 {
            pos.push((q, if d[i] == 0.0 && d[j] < 0.0 { lab } else { l }));
        }
        if d[i] <= 0.0 {
            neg.push((q, if d[i] == 0.0 && d[j] > 0.0 { lab } else { l }));
        }
        if d[i] * d[j] < 0.0 {
            let x = add2(q, mul2(sub2(p[j].0, q), d[i] / (d[i] - d[j])));
            if d[i] > 0.0 {
                pos.push((x, lab));
                neg.push((x, l));
            } else {
                neg.push((x, lab));
                pos.push((x, l));
            }
        }
    }
    (geom::area(&pos) > 0.25 && geom::area(&neg) > 0.25).then_some((pos, neg))
}

/// Moves `q` so that `q + f` for every offset `f` lies inside convex `poly` (counter-clockwise) shrunk by
/// `MARGIN`; none when it cannot.
pub fn fit(poly: &[V2], offsets: &[V2], q: V2) -> Option<V2> {
    let n = poly.len();
    let lines: Vec<(V2, V2, f64)> = (0..n)
        .map(|i| {
            let (a, b) = (poly[i], poly[(i + 1) % n]);
            let e = unit2(sub2(b, a));
            let out = [e[1], -e[0]];
            let reach = offsets.iter().map(|f| dot2(*f, out)).fold(f64::MIN, f64::max);
            (a, out, reach + MARGIN)
        })
        .collect();
    let mut q = q;
    for _ in 0..64 {
        let mut moved = false;
        for (a, out, reach) in &lines {
            let over = dot2(sub2(q, *a), *out) + reach;
            if over > 1e-7 {
                q = sub2(q, mul2(*out, over));
                moved = true;
            }
        }
        if !moved {
            break;
        }
    }
    lines.iter().all(|(a, out, reach)| dot2(sub2(q, *a), *out) + reach <= 1e-4).then_some(q)
}

/// Where an opening goes on a slope.
#[derive(Clone, Debug)]
pub struct Place {
    pub slope: usize,
    /// Middle after it was kept inside its slope, and its plan axes: across the slope, and up it.
    pub c: V2,
    pub u: V2,
    pub v: V2,
    /// The hole cut through the slope, counter-clockwise in plan.
    pub hole: Vec<V2>,
    /// Everything the opening takes on the slope, in plan.
    pub foot: Vec<V2>,
    /// Where its walls stand on the slope, in plan; the slope is not cut there. The hole itself for a window.
    pub stand: Vec<V2>,
    /// The slope's top.
    pub top: ZPlane,
}

/// Plan corners of a box `a0..a1` across, `b0..b1` up the slope, counter-clockwise, around `c`.
fn quad(c: V2, u: V2, v: V2, a0: f64, a1: f64, b0: f64, b1: f64) -> Vec<V2> {
    [(a0, b0), (a1, b0), (a1, b1), (a0, b1)].iter().map(|(a, b)| add2(c, add2(mul2(u, *a), mul2(v, *b)))).collect()
}

/// A dormer's numbers on a slope of pitch `tan`: half width, plan depth from its front face to where its
/// ridge runs into the slope, and the plan depth of its cheeks.
fn dormer_depth(h: &RoofHole, tan: f64) -> (f64, f64, f64) {
    let cheek = h.l / tan;
    (h.w / 2.0, cheek + h.w / 2.0, cheek)
}

/// Lays opening `h` on the slope (`poly` in plan, `under` its underside, `lift` the slab's height over it),
/// wanted at `q`; none when it does not fit.
pub fn place(slope: usize, poly: &[(V2, Lab)], under: ZPlane, lift: f64, flat_axis: V2, pitch: f64, h: &RoofHole, q: V2) -> Option<Place> {
    let g = under.g;
    let (u, v) = if len2(g) > 1e-9 {
        let v = unit2(g);
        ([v[1], -v[0]], v)
    } else {
        (flat_axis, geom::left(flat_axis))
    };
    let pl: Vec<V2> = poly.iter().map(|p| p.0).collect();
    let cos = pitch.to_radians().cos();
    // (hole, stand) round a middle
    type At = Box<dyn Fn(V2) -> (Vec<V2>, Vec<V2>)>;
    let (hole_at, foot_at): (At, Vec<V2>) = if h.kind == "dormer" {
        if pitch < DORMER_MIN_PITCH - 1e-6 {
            return None;
        }
        let tan = pitch.to_radians().tan();
        let (hw, depth, cheek) = dormer_depth(h, tan);
        let (bf, br) = (-depth / 2.0, depth / 2.0);
        let o = DORMER_OVER;
        let foot = quad([0.0, 0.0], u, v, -hw - o, hw + o, bf - o, br);
        let t = DORMER_T;
        if hw - t < 8.0 {
            return None;
        }
        (Box::new(move |c: V2| (quad(c, u, v, -hw + t, hw - t, bf + t, bf + cheek), quad(c, u, v, -hw, hw, bf, bf + cheek))), foot)
    } else {
        let (hu, hv) = (h.w / 2.0, h.l * cos / 2.0);
        (Box::new(move |c: V2| {
            let q = quad(c, u, v, -hu, hu, -hv, hv);
            (q.clone(), q)
        }), quad([0.0, 0.0], u, v, -hu, hu, -hv, hv))
    };
    let c = fit(&pl, &foot_at, q)?;
    let foot: Vec<V2> = foot_at.iter().map(|f| add2(c, *f)).collect();
    let (hole, stand) = hole_at(c);
    Some(Place { slope, c, u, v, hole, foot, stand, top: ZPlane { c: under.c + lift, g } })
}

/// The pane in a roof window: the whole hole from the underside to the top, so its corners are the hole's.
pub fn pane(hole: &[V2], under: ZPlane, top: ZPlane, glass: &str) -> Vec<SideSpec> {
    let pc = Piece { poly: hole.iter().map(|p| (*p, JOINT)).collect(), lo: under, hi: top, lo_mat: glass.into(), hi_mat: glass.into() };
    geom::piece_sides(&pc, &|_| geom::NODRAW.into(), &|_, _| None)
}

/// Materials a dormer is made of.
pub struct DormerMats<'a> {
    pub roof: &'a str,
    pub under: &'a str,
    pub edge: &'a str,
    pub out: &'a str,
    pub inn: &'a str,
    pub glass: &'a str,
    /// The face of its front round the window.
    pub frame: &'a str,
}

/// The brushes of a dormer at `p` on a slope with underside `under` and slab height `lift`: its two roof
/// slopes running into the slope along the valleys, two cheeks, and a front with a window. The dormer's
/// roof has the slope's pitch, so the valleys are straight and its slab is as thick as the slope's.
///
/// Wherever two of its faces meet, a corner of one is a corner of the other: the front is split where the
/// cheeks meet it, and each roof slab is split where the front's peak and the cheek's end touch its edges. Its
/// walls stand on whole pieces of the slope (`Place::stand` is not cut, which keeps the baked light under the
/// slope even); vbsp mends the corners that leaves on the slope's edges.
pub fn dormer(p: &Place, h: &RoofHole, under: ZPlane, lift: f64, pitch: f64, m: &DormerMats) -> Result<Vec<Vec<SideSpec>>, String> {
    let tan = pitch.to_radians().tan();
    let (hw, depth, cheek) = dormer_depth(h, tan);
    let (u, v, c) = (p.u, p.v, p.c);
    let bf = -depth / 2.0;
    let t = DORMER_T;
    let o = DORMER_OVER;
    let top = p.top;
    let at = |a: f64, b: f64| add2(c, add2(mul2(u, a), mul2(v, b)));
    let zf = top.at(at(0.0, bf));
    let ze = zf + h.l;
    // the slope's top at the front's back: the front above it is level-footed, the sill below follows the slope
    let zs = top.at(at(0.0, bf + t));
    // undersides of the dormer's two slopes, falling to its outer faces at a = -hw and a = hw
    let cu = dot2(c, u);
    let left = ZPlane { c: ze + (hw - cu) * tan, g: mul2(u, tan) };
    let right = ZPlane { c: ze + (hw + cu) * tan, g: mul2(u, -tan) };
    let lifted = |z: ZPlane| ZPlane { c: z.c + lift, g: z.g };
    let rim = Lab::Rim;
    let far = depth + h.w;
    let mut out: Vec<Vec<SideSpec>> = Vec::new();
    let roof_mat = |l: Lab| if l == rim { m.edge.to_string() } else { geom::NODRAW.to_string() };
    // the line through plan points `a` and `b`, as halve takes it
    let line = |a: V2, b: V2| {
        let e = unit2(sub2(b, a));
        (a, [e[1], -e[0]])
    };
    let halved = |pieces: Vec<Vec<(V2, Lab)>>, (a, n): (V2, V2)| -> Vec<Vec<(V2, Lab)>> {
        pieces.into_iter().flat_map(|q| match halve(&q, a, n, JOINT) {
            Some((x, y)) => vec![x, y],
            None => vec![q],
        }).collect()
    };
    for (s, z, labs) in [(-1.0, left, [rim, JOINT, JOINT, rim]), (1.0, right, [rim, rim, JOINT, JOINT])] {
        let (a0, a1) = if s < 0.0 { (-hw - o, 0.0) } else { (0.0, hw + o) };
        let poly: Vec<(V2, Lab)> = [(a0, bf - o), (a1, bf - o), (a1, bf + far), (a0, bf + far)].iter().zip(labs).map(|((a, b), l)| (at(*a, *b), l)).collect();
        // The slab runs up to where its underside reaches the slope's top; past that, up to where its top does,
        // a wedge on the slope carries its top on, so the two never overlap.
        let slab = above(&poly, z, top);
        let wedge = above(&above(&poly, z, under), top, z);
        if slab.len() < 3 {
            return Err("слуховое окно: скат не сошёлся".into());
        }
        let whole = geom::piece_sides(&Piece { poly: slab.clone(), lo: z, hi: lifted(z), lo_mat: m.under.into(), hi_mat: m.roof.into() }, &roof_mat, &|_, _| None);
        let caps = whole[whole.len() - 2..].to_vec();
        // the front's peak at its face and at its back lies on the ridge, the cheek's end on the valley
        let rim_front = at(s * (hw + o), bf - o);
        let cheek_end = at(s * hw, bf + cheek);
        let parts = halved(halved(vec![slab], line(at(0.0, bf), rim_front)), line(at(0.0, bf + t), cheek_end));
        for q in parts {
            let mut sides = geom::piece_sides(&Piece { poly: q, lo: z, hi: lifted(z), lo_mat: m.under.into(), hi_mat: m.roof.into() }, &roof_mat, &|_, _| None);
            let k = sides.len();
            sides[k - 2..].clone_from_slice(&caps);
            out.push(sides);
        }
        if wedge.len() >= 3 && geom::area(&wedge).abs() > 0.25 {
            // split where the slab's pieces meet its edge, from the cheek's end to the wedge's outer foot
            let foot = wedge.iter().map(|q| q.0).filter(|q| dot2(sub2(*q, c), u) * s > hw).max_by(|x, y| dot2(*x, v).total_cmp(&dot2(*y, v)));
            let parts = match foot {
                Some(f) => halved(vec![wedge], line(cheek_end, f)),
                None => vec![wedge],
            };
            for q in parts {
                let mut sides = geom::piece_sides(&Piece { poly: q, lo: top, hi: lifted(z), lo_mat: geom::NODRAW.into(), hi_mat: m.roof.into() }, &roof_mat, &|_, _| None);
                let k = sides.len();
                sides[k - 2] = caps[0].clone();
                out.push(sides);
            }
        }
    }
    // cheeks: on the slope's top, up to the dormer's underside, ending square with the hole so the hole's
    // back corners are theirs; the sliver past that, under the dormer's roof, is open to the inside
    let wall_mat = |l: Lab| match l {
        Lab::Outer => m.out.to_string(),
        Lab::Inner => m.inn.to_string(),
        _ => geom::NODRAW.to_string(),
    };
    for (a0, a1, z, labs) in [(-hw, -hw + t, left, [JOINT, Lab::Inner, Lab::Inner, Lab::Outer]), (hw - t, hw, right, [JOINT, Lab::Outer, Lab::Inner, Lab::Inner])] {
        let poly: Vec<(V2, Lab)> = [(a0, bf + t), (a1, bf + t), (a1, bf + cheek), (a0, bf + cheek)].iter().zip(labs).map(|((a, b), l)| (at(*a, *b), l)).collect();
        let poly = above(&poly, z, top);
        if poly.len() < 3 {
            return Err("слуховое окно: боковина не сошлась".into());
        }
        let pc = Piece { poly, lo: top, hi: z, lo_mat: geom::NODRAW.into(), hi_mat: geom::NODRAW.into() };
        out.push(geom::piece_sides(&pc, &wall_mat, &|_, _| None));
    }
    // the sill: from the slope's top to the level foot of the rest of the front, split where the cheeks stand
    let o_mat = |l: Lab| if l == Lab::Outer { m.out.to_string() } else { geom::NODRAW.to_string() };
    let ot = Lab::Outer;
    for (a0, a1, labs) in [(-hw, -hw + t, [ot, JOINT, JOINT, ot]), (-hw + t, hw - t, [ot, JOINT, JOINT, JOINT]), (hw - t, hw, [ot, ot, JOINT, JOINT])] {
        let poly: Vec<(V2, Lab)> = [(a0, bf), (a1, bf), (a1, bf + t), (a0, bf + t)].iter().zip(labs).map(|((a, b), l)| (at(*a, *b), l)).collect();
        out.push(geom::piece_sides(&Piece { poly, lo: top, hi: ZPlane::flat(zs), lo_mat: geom::NODRAW.into(), hi_mat: geom::NODRAW.into() }, &o_mat, &|_, _| None));
    }
    // the front over the sill, in its own plane: (a, z). The cheeks stand behind its two ends, so these are
    // pieces of their own; the middle is split round the window with joints to its corners only.
    let zr = ze + hw * tan;
    let zi = ze + t * tan;
    let front_mat = |l: Lab| match l {
        Lab::Outer => m.out.to_string(),
        Lab::Cut { .. } => m.edge.to_string(),
        _ => geom::NODRAW.to_string(),
    };
    let mut fronts: Vec<Vec<SideSpec>> = Vec::new();
    let ends: [Vec<(V2, Lab)>; 2] = [
        vec![([-hw, zs], JOINT), ([-hw + t, zs], JOINT), ([-hw + t, zi], JOINT), ([-hw, ze], ot)],
        vec![([hw - t, zs], JOINT), ([hw, zs], ot), ([hw, ze], JOINT), ([hw - t, zi], JOINT)],
    ];
    for e in &ends {
        fronts.push(upright(e, c, u, v, bf, bf + t, &front_mat, m.frame, geom::NODRAW));
    }
    let ring: Vec<(V2, Lab)> = vec![([-hw + t, zs], JOINT), ([hw - t, zs], JOINT), ([hw - t, zi], JOINT), ([0.0, zr], JOINT), ([-hw + t, zi], JOINT)];
    let ww = (h.w - 2.0 * t - 2.0 * FRAME).max(8.0);
    let (w0, w1) = (zs + FRAME, (ze - FRAME).max(zs + FRAME + 8.0));
    let win = vec![[-ww / 2.0, w0], [ww / 2.0, w0], [ww / 2.0, w1], [-ww / 2.0, w1]];
    let pieces = split(&ring, &win, Lab::Cut { reveal: true }).ok_or("слуховое окно: окно не помещается в стенку")?;
    fronts.extend(pieces.iter().map(|p| upright(p, c, u, v, bf, bf + t, &front_mat, m.frame, m.inn)));
    out.extend(fronts);
    // faces of one material in one plane meeting across pieces would be merged by vbsp and lose the corners
    geom::stagger(&mut out, 4096.0);
    out.push(upright(&win.iter().map(|p| (*p, JOINT)).collect::<Vec<_>>(), c, u, v, bf, bf + t, &|_| geom::NODRAW.into(), m.glass, m.glass));
    Ok(out)
}

/// Keeps the part of plan polygon `p` where plane `a` is not below plane `b`; the new edge is a joint.
fn above(p: &[(V2, Lab)], a: ZPlane, b: ZPlane) -> Vec<(V2, Lab)> {
    let g = sub2(a.g, b.g);
    let gg = dot2(g, g);
    if gg < 1e-12 {
        return if a.c >= b.c { p.to_vec() } else { Vec::new() };
    }
    let q = mul2(g, -(a.c - b.c) / gg);
    geom::clip_poly(p, q, mul2(g, -1.0), JOINT)
}

/// A prism standing upright in the plane across the slope: polygon `poly` in (across, height), from `b0` to
/// `b1` up the slope. Its front (at `b0`, facing down the slope) takes `front`, its back `back`, its rim
/// faces the materials of their labels.
fn upright(poly: &[(V2, Lab)], c: V2, u: V2, v: V2, b0: f64, b1: f64, mat: &dyn Fn(Lab) -> String, front: &str, back: &str) -> Vec<SideSpec> {
    let p3 = |q: V2, b: f64| {
        let p = add2(c, add2(mul2(u, q[0]), mul2(v, b)));
        [p[0], p[1], q[1]]
    };
    let v3 = [v[0], v[1], 0.0];
    let n = poly.len();
    let world = |nrm: [f64; 3]| {
        let (a, b) = if nrm[2].abs() > 1e-9 && nrm[2].abs() < 1.0 - 1e-9 { geom::face_axes(nrm) } else { geom::world_axes(nrm) };
        ((a, 0.0), (b, 0.0))
    };
    let mut out = Vec::with_capacity(n + 2);
    for i in 0..n {
        let (a, l) = poly[i];
        let b = poly[(i + 1) % n].0;
        let e = sub2(b, a);
        // out of the polygon in (across, height), then into the world
        let o = unit2([e[1], -e[0]]);
        let nrm = geom::unit3([u[0] * o[0], u[1] * o[0], o[1]]);
        let pts = geom::oriented([p3(a, b0), p3(b, b0), p3(a, b1)], nrm);
        let (ua, va) = world(nrm);
        out.push(SideSpec { pts, mat: mat(l), u: ua, v: va });
    }
    for (b, sign, m) in [(b0, -1.0, front), (b1, 1.0, back)] {
        let nrm = [v3[0] * sign, v3[1] * sign, 0.0];
        let pts = geom::oriented([p3(poly[0].0, b), p3(poly[1].0, b), p3(poly[2].0, b)], nrm);
        let (ua, va) = world(nrm);
        out.push(SideSpec { pts, mat: m.into(), u: ua, v: va });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ring(p: &[V2], l: &[Lab]) -> Vec<(V2, Lab)> {
        p.iter().copied().zip(l.iter().copied()).collect()
    }

    fn covers(pieces: &[Vec<(V2, Lab)>], ring: &[(V2, Lab)], hole: &[V2]) {
        let inside = |p: &[V2], q: V2| {
            let n = p.len();
            (0..n).all(|i| cross2(sub2(p[(i + 1) % n], p[i]), sub2(q, p[i])) > 1e-6)
        };
        let rp: Vec<V2> = ring.iter().map(|p| p.0).collect();
        let (lo, hi) = rp.iter().fold(([f64::MAX; 2], [f64::MIN; 2]), |(lo, hi), p| ([lo[0].min(p[0]), lo[1].min(p[1])], [hi[0].max(p[0]), hi[1].max(p[1])]));
        let mut x = lo[0] + 0.37;
        while x < hi[0] {
            let mut y = lo[1] + 0.21;
            while y < hi[1] {
                let q = [x, y];
                let n: usize = pieces.iter().filter(|p| inside(&p.iter().map(|x| x.0).collect::<Vec<_>>(), q)).count();
                let want = usize::from(inside(&rp, q) && !inside(hole, q));
                // points right on a joint count for neither or both
                let near = pieces.iter().any(|p| {
                    let k = p.len();
                    (0..k).any(|i| geom::seg_dist(q, p[i].0, p[(i + 1) % k].0).0 < 0.05)
                });
                if !near {
                    assert_eq!(n, want, "at {q:?}");
                }
                y += 3.0;
            }
            x += 3.0;
        }
    }

    /// Every corner of a piece is a corner of every neighbour that touches it there: no t-junction.
    fn corner_to_corner(pieces: &[Vec<(V2, Lab)>], ring: &[(V2, Lab)]) {
        let mut all: Vec<Vec<(V2, Lab)>> = pieces.to_vec();
        all.push(ring.to_vec());
        for (i, p) in pieces.iter().enumerate() {
            for (q, _) in p {
                for (j, o) in pieces.iter().enumerate() {
                    if i == j {
                        continue;
                    }
                    let k = o.len();
                    for e in 0..k {
                        let (a, b) = (o[e].0, o[(e + 1) % k].0);
                        let (d, t) = geom::seg_dist(*q, a, b);
                        assert!(!(d < 1e-6 && t > 1e-6 && t < 1.0 - 1e-6), "corner {q:?} of piece {i} on the edge of piece {j}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_hole_in_a_gable_slope_is_framed_without_corners_on_the_ridge() {
        let r = Lab::Rim;
        // eave along y = 0, ridge (a seam) along y = 160
        let sl = ring(&[[0.0, 0.0], [400.0, 0.0], [400.0, 160.0], [0.0, 160.0]], &[r, r, JOINT, r]);
        for (x, y) in [(200.0, 80.0), (60.0, 40.0), (340.0, 120.0), (200.0, 30.0)] {
            let hole = quad([x, y], [1.0, 0.0], [0.0, 1.0], -20.0, 20.0, -16.0, 16.0);
            let p = split(&sl, &hole, Lab::Cut { reveal: true }).expect("splits");
            assert_eq!(p.len(), 4);
            assert!(p.iter().all(|x| strictly_convex(x)));
            covers(&p, &sl, &hole);
            corner_to_corner(&p, &sl);
            for piece in &p {
                for (q, _) in piece {
                    // nothing new on the ridge
                    if (q[1] - 160.0).abs() < 1e-6 {
                        assert!(q[0].abs() < 1e-6 || (q[0] - 400.0).abs() < 1e-6, "{q:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_window_in_a_dormer_front_and_a_line_through_a_piece() {
        let r = Lab::Rim;
        // a dormer's front: its foot and its two roof lines are seams, the sides are not
        let o = Lab::Outer;
        let front = ring(&[[-36.0, 0.0], [36.0, 0.0], [36.0, 56.0], [0.0, 82.0], [-36.0, 56.0]], &[JOINT, o, JOINT, JOINT, o]);
        let win = vec![[-20.0, 8.0], [20.0, 8.0], [20.0, 48.0], [-20.0, 48.0]];
        let p = split(&front, &win, Lab::Cut { reveal: true }).expect("splits");
        covers(&p, &front, &win);
        corner_to_corner(&p, &front);
        // a line through a square: two halves, the cut labelled on both
        let sq = ring(&[[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]], &[r, r, r, r]);
        let (a, b) = halve(&sq, [4.0, 0.0], [1.0, 0.0], JOINT).unwrap();
        assert!((geom::area(&a) - 60.0).abs() < 1e-9 && (geom::area(&b) - 40.0).abs() < 1e-9);
        assert_eq!(a.iter().filter(|q| q.1 == JOINT).count(), 1);
        assert_eq!(b.iter().filter(|q| q.1 == JOINT).count(), 1);
        // through a corner: no repeated point
        let (a, b) = halve(&sq, [0.0, 0.0], unit2([1.0, -1.0]), JOINT).unwrap();
        assert_eq!((a.len(), b.len()), (3, 3));
        assert!(halve(&sq, [10.0, 0.0], [1.0, 0.0], JOINT).is_none());
    }

    #[test]
    fn fit_keeps_an_opening_inside() {
        let sq = vec![[0.0, 0.0], [100.0, 0.0], [100.0, 100.0], [0.0, 100.0]];
        let f = quad([0.0, 0.0], [1.0, 0.0], [0.0, 1.0], -10.0, 10.0, -10.0, 10.0);
        assert_eq!(fit(&sq, &f, [50.0, 50.0]), Some([50.0, 50.0]));
        let q = fit(&sq, &f, [98.0, 2.0]).unwrap();
        assert!((q[0] - 86.0).abs() < 1e-6 && (q[1] - 14.0).abs() < 1e-6, "{q:?}");
        let big = quad([0.0, 0.0], [1.0, 0.0], [0.0, 1.0], -60.0, 60.0, -10.0, 10.0);
        assert_eq!(fit(&sq, &big, [50.0, 50.0]), None);
    }

    #[test]
    fn fractions_go_both_ways() {
        let rect = vec![[10.0, 20.0], [410.0, 20.0], [410.0, 276.0], [10.0, 276.0]];
        let (fx, fy) = fraction_at(&rect, [110.0, 84.0]);
        assert!((fx - 0.25).abs() < 1e-6 && (fy - 0.25).abs() < 1e-6);
        let p = at_fraction(&rect, fx, fy);
        assert!(len2(sub2(p, [110.0, 84.0])) < 1e-3);
    }
}
