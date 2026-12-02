//! A block of any outline: corners clicked on one level, the block stands `height` above them. A Source
//! solid must be convex, so a concave outline is cut at its inner corners into convex pieces
//! (`build::room::convex_parts`); the pieces share one owner and are picked and undone together.
//!
//! The input is a plain list of corners, so any way of placing points can feed it.

use crate::brush::V3;
use crate::build::geom::{V2, cross2, sub2};

/// Corners closer than this (units) count as one.
const SAME: f64 = 0.5;

fn area(p: &[V2]) -> f64 {
    (0..p.len()).map(|i| cross2(p[i], p[(i + 1) % p.len()])).sum::<f64>() / 2.0
}

/// Corners at most in one outline: the checks below compare every side with every other.
pub const MAX_CORNERS: usize = 64;

/// How far (units) a corner may be from a side and still count as on it.
const ON: f64 = 0.01;

fn dist_to_seg(p: V2, a: V2, b: V2) -> f64 {
    let ab = sub2(b, a);
    let l2 = ab[0] * ab[0] + ab[1] * ab[1];
    let t = if l2 < 1e-12 { 0.0 } else { (((p[0] - a[0]) * ab[0] + (p[1] - a[1]) * ab[1]) / l2).clamp(0.0, 1.0) };
    (p[0] - a[0] - ab[0] * t).hypot(p[1] - a[1] - ab[1] * t)
}

/// Whether two sides cross or touch anywhere: a crossing, a corner on the other side, or an overlap.
fn segs_meet(a: V2, b: V2, c: V2, d: V2) -> bool {
    let side = |p: V2, q: V2, r: V2| cross2(sub2(q, p), sub2(r, p));
    let (d1, d2, d3, d4) = (side(c, d, a), side(c, d, b), side(a, b, c), side(a, b, d));
    let strict = ((d1 > 1e-9 && d2 < -1e-9) || (d1 < -1e-9 && d2 > 1e-9)) && ((d3 > 1e-9 && d4 < -1e-9) || (d3 < -1e-9 && d4 > 1e-9));
    strict || dist_to_seg(a, c, d) < ON || dist_to_seg(b, c, d) < ON || dist_to_seg(c, a, b) < ON || dist_to_seg(d, a, b) < ON
}

/// The outline as a block can have it: repeated corners and corners in the middle of a straight side
/// dropped, counter-clockwise. Err says in words what is wrong.
pub fn clean(pts: &[V2]) -> Result<Vec<V2>, &'static str> {
    if pts.len() > MAX_CORNERS {
        return Err("Слишком много углов — не больше 64");
    }
    let mut p: Vec<V2> = Vec::new();
    for q in pts {
        if p.last().is_none_or(|l| (l[0] - q[0]).hypot(l[1] - q[1]) >= SAME) {
            p.push(*q);
        }
    }
    while p.len() > 1 && (p[0][0] - p[p.len() - 1][0]).hypot(p[0][1] - p[p.len() - 1][1]) < SAME {
        p.pop();
    }
    let mut changed = true;
    while changed && p.len() >= 3 {
        changed = false;
        for i in 0..p.len() {
            let n = p.len();
            let (a, b, c) = (p[(i + n - 1) % n], p[i], p[(i + 1) % n]);
            let (u, v) = (sub2(b, a), sub2(c, b));
            let (lu, lv) = (u[0].hypot(u[1]), v[0].hypot(v[1]));
            if cross2(u, v).abs() < 1e-6 * (1.0 + lu * lv) {
                // straight on through the corner: it is not a corner; back along the side: the outline folds
                if u[0] * v[0] + u[1] * v[1] < 0.0 {
                    return Err("Контур идёт назад по своей же стороне — поставьте угол в другом месте");
                }
                p.remove(i);
                changed = true;
                break;
            }
        }
    }
    if p.len() < 3 {
        return Err("Нужно хотя бы три угла не на одной прямой");
    }
    let n = p.len();
    for i in 0..n {
        for j in i + 1..n {
            if j == i + 1 || (i == 0 && j == n - 1) {
                continue;
            }
            if segs_meet(p[i], p[(i + 1) % n], p[j], p[(j + 1) % n]) {
                return Err("Стороны контура пересекаются или касаются — обведите без перехлёстов");
            }
        }
    }
    let a = area(&p);
    if a.abs() < 16.0 {
        return Err("Контур слишком мал");
    }
    if a < 0.0 {
        p.reverse();
    }
    Ok(p)
}
/// The convex pieces of the outline.
pub fn pieces(pts: &[V2]) -> Result<Vec<Vec<V2>>, &'static str> {
    let p = clean(pts)?;
    let out = crate::build::room::convex_parts(&p);
    let total: f64 = out.iter().map(|q| area(q)).sum();
    if out.is_empty() || (total - area(&p)).abs() > 0.5 {
        return Err("Такой контур не делится на ровные куски — уберите острый выступ");
    }
    Ok(out)
}

/// The solids of a block of this outline from `z` up `height`, every side in `material`.
pub fn solids(pts: &[V2], z: f64, height: f64, material: &str, mut fresh: impl FnMut() -> u64) -> Result<Vec<String>, String> {
    if height < 1.0 {
        return Err("Высота меньше единицы".into());
    }
    let mut out = Vec::new();
    for piece in pieces(pts)? {
        let corners: Vec<V3> = piece.iter().flat_map(|q| [[q[0], q[1], z], [q[0], q[1], z + height]]).collect();
        let t = crate::reshape::solid_from_points(&corners, material, &mut fresh).ok_or("Кусок контура слишком узкий — раздвиньте углы")?;
        out.push(t);
    }
    Ok(out)
}

/// The edges of the block the outline gives, for the ghost: bottom and top rings and the uprights.
pub fn ghost(pts: &[V2], z: f64, height: f64) -> Vec<(V3, V3)> {
    let mut out = Vec::new();
    let n = pts.len();
    for i in 0..n {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        for h in [z, z + height] {
            out.push(([a[0], a[1], h], [b[0], b[1], h]));
        }
        out.push(([a[0], a[1], z], [a[0], a[1], z + height]));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids() -> impl FnMut() -> u64 {
        let mut n = 0;
        move || {
            n += 1;
            n
        }
    }

    #[test]
    fn an_l_becomes_two_blocks() {
        let l = [[0.0, 0.0], [256.0, 0.0], [256.0, 128.0], [128.0, 128.0], [128.0, 256.0], [0.0, 256.0]];
        let s = solids(&l, 0.0, 64.0, "DEV/DEV_MEASUREGENERIC01B", ids()).unwrap();
        assert_eq!(s.len(), 2);
        let vol: f64 = s.iter().map(|t| crate::reshape::volume(t).unwrap()).sum();
        assert!(s.iter().all(|t| crate::freecut::fault(t).is_none()));
        assert!((vol - (256.0 * 256.0 - 128.0 * 128.0) * 64.0).abs() < 1.0, "{vol}");
    }

    #[test]
    fn clockwise_and_repeated_points_are_fine() {
        let sq = [[0.0, 0.0], [0.0, 128.0], [0.0, 128.0], [64.0, 128.0], [128.0, 128.0], [128.0, 0.0], [0.0, 0.0]];
        let p = clean(&sq).unwrap();
        assert_eq!(p.len(), 4);
        assert!(area(&p) > 0.0);
        assert_eq!(solids(&sq, 16.0, 32.0, "X", ids()).unwrap().len(), 1);
    }

    #[test]
    fn a_hexagon_is_one_block() {
        let hex: Vec<V2> = (0..6).map(|k| {
            let a = k as f64 * std::f64::consts::PI / 3.0;
            [(128.0 * a.cos()).round(), (128.0 * a.sin()).round()]
        }).collect();
        assert_eq!(solids(&hex, 0.0, 16.0, "X", ids()).unwrap().len(), 1);
    }

    fn in_poly(p: V2, poly: &[V2]) -> bool {
        let mut inside = false;
        for i in 0..poly.len() {
            let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
            if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (p[1] - a[1]) * (b[0] - a[0]) / (b[1] - a[1]) {
                inside = !inside;
            }
        }
        inside
    }

    fn in_convex(p: V2, poly: &[V2]) -> bool {
        (0..poly.len()).all(|i| cross2(sub2(poly[(i + 1) % poly.len()], poly[i]), sub2(p, poly[i])) > 1e-9)
    }

    /// The pieces cover the outline once: their areas add up to it, and every sample point inside the
    /// outline lies in exactly one convex piece, every point outside in none.
    #[test]
    fn pieces_partition_the_outline() {
        let outlines: Vec<Vec<V2>> = vec![
            vec![[0.0, 0.0], [256.0, 0.0], [256.0, 128.0], [128.0, 128.0], [128.0, 256.0], [0.0, 256.0]],
            vec![[0.0, 0.0], [300.0, 0.0], [300.0, 200.0], [200.0, 200.0], [200.0, 80.0], [100.0, 80.0], [100.0, 200.0], [0.0, 200.0]],
            vec![[0.0, 0.0], [160.0, 0.0], [160.0, 48.0], [96.0, 48.0], [96.0, 112.0], [160.0, 112.0], [160.0, 160.0], [0.0, 160.0]],
            vec![[0.0, 0.0], [200.0, -40.0], [120.0, 60.0], [240.0, 180.0], [40.0, 140.0]],
        ];
        for o in outlines {
            let clean = clean(&o).unwrap();
            let parts = pieces(&o).unwrap();
            let sum: f64 = parts.iter().map(|q| area(q)).sum();
            assert!((sum - area(&clean)).abs() < 0.5, "{o:?}: {sum} vs {}", area(&clean));
            assert!(parts.iter().all(|q| area(q) > 0.0 && (0..q.len()).all(|i| cross2(sub2(q[(i + 1) % q.len()], q[i]), sub2(q[(i + 2) % q.len()], q[(i + 1) % q.len()])) >= -1e-9)), "{o:?}: a piece is not convex");
            let (lo, hi) = clean.iter().fold(([f64::MAX; 2], [f64::MIN; 2]), |(l, h), p| ([l[0].min(p[0]), l[1].min(p[1])], [h[0].max(p[0]), h[1].max(p[1])]));
            for i in 0..60 {
                for j in 0..60 {
                    // off the grid of corners, so that no sample lies on a side
                    let p = [lo[0] + (hi[0] - lo[0]) * (i as f64 + 0.37) / 60.0, lo[1] + (hi[1] - lo[1]) * (j as f64 + 0.61) / 60.0];
                    let n = parts.iter().filter(|q| in_convex(p, q)).count();
                    assert_eq!(n, usize::from(in_poly(p, &clean)), "{o:?}: {p:?} lies in {n} pieces");
                }
            }
        }
    }

    #[test]
    fn touching_or_folding_outlines_are_refused() {
        // two sides that are not neighbours meet at (50, 0)
        assert!(clean(&[[0.0, 0.0], [100.0, 0.0], [100.0, 100.0], [50.0, 0.0], [0.0, 100.0]]).is_err());
        // a side lying along another one
        assert!(clean(&[[0.0, 0.0], [200.0, 0.0], [200.0, 100.0], [150.0, 100.0], [150.0, 0.0], [100.0, 0.0], [100.0, 100.0], [0.0, 100.0]]).is_err());
        // back along its own side, at a corner and at the closing corner
        assert!(clean(&[[0.0, 0.0], [100.0, 0.0], [50.0, 0.0], [50.0, 100.0]]).is_err());
        assert!(clean(&[[50.0, 0.0], [100.0, 0.0], [100.0, 100.0], [0.0, 100.0], [0.0, 0.0], [80.0, 0.0]]).is_err());
        // a corner in the middle of a straight side is just dropped
        assert_eq!(clean(&[[0.0, 0.0], [50.0, 0.0], [100.0, 0.0], [100.0, 100.0], [0.0, 100.0]]).unwrap().len(), 4);
        assert!(clean(&vec![[0.0, 0.0]; MAX_CORNERS + 1]).is_err());
    }

    #[test]
    fn refused_outlines_say_why() {
        assert!(clean(&[[0.0, 0.0], [64.0, 0.0]]).is_err());
        assert!(clean(&[[0.0, 0.0], [64.0, 0.0], [128.0, 0.0]]).is_err());
        // a bow tie crosses itself
        assert!(clean(&[[0.0, 0.0], [128.0, 128.0], [128.0, 0.0], [0.0, 128.0]]).is_err());
    }
}
