//! A roof with every side sloping at one pitch over any simple outline: the outline's sides move inward at
//! one speed, and where each side has passed is the slope that rises from it (the straight skeleton). The
//! sweep is cut at every event (a side shrinking to nothing, a notch running into a side), so between two
//! events every side sweeps a trapezoid; a side's trapezoids are joined while they stay convex.

use super::geom::{V2, add2, cross2, dot2, left, len2, mul2, sub2, unit2};
use super::handbuilt::area;

/// Where side `side` of the outline has passed: a convex piece of plan, counter-clockwise, and for each
/// of its edges whether it lies on the outline (an eave) or between two slopes.
#[derive(Clone, Debug)]
pub struct Face {
    pub side: usize,
    pub poly: Vec<V2>,
    pub eave: Vec<bool>,
}

#[derive(Clone, Copy, Debug)]
struct Vx {
    p: V2,
    /// The side leaving this corner, and which stretch of it (a side split by a notch goes on as two).
    side: usize,
    run: usize,
}

const EPS: f64 = 1e-7;

/// The slopes of an outline (counter-clockwise, simple), each with the side it rises from. Errors when the
/// sweep does not close up.
pub fn faces(outline: &[V2]) -> Result<Vec<Face>, String> {
    faces_weighted(outline, &vec![1.0; outline.len()])
}

/// As [`faces`], side `i` moving in at speed `w[i]`. A side at speed 0 stays where it is and has no face: its
/// neighbours' slopes run on to it, which makes it a gable end.
pub fn faces_weighted(outline: &[V2], w: &[f64]) -> Result<Vec<Face>, String> {
    let n = outline.len();
    if w.len() != n {
        return Err("крыша: контур не обходится против часовой".into());
    }
    if n < 3 || area(outline) <= 0.0 {
        return Err("крыша: контур не обходится против часовой".into());
    }
    let scale = outline.iter().map(|p| p[0].abs().max(p[1].abs())).fold(1.0, f64::max);
    let tol = 1e-7 * scale;
    let dir: Vec<V2> = (0..n).map(|i| unit2(sub2(outline[(i + 1) % n], outline[i]))).collect();
    let nrm: Vec<V2> = dir.iter().map(|d| left(*d)).collect();
    let mut runs = n;
    let mut loops: Vec<Vec<Vx>> = vec![(0..n).map(|i| Vx { p: outline[i], side: i, run: i }).collect()];
    // pieces per (side, run), in sweep order
    let mut swept: Vec<(usize, usize, Vec<V2>)> = Vec::new();
    let mut guard = 0;
    while let Some(mut lp) = loops.pop() {
        guard += 1;
        if guard > 20000 {
            return Err("крыша: контур не сходится".into());
        }
        tidy(&mut lp, &dir, tol);
        if lp.len() < 3 || area(&lp.iter().map(|v| v.p).collect::<Vec<_>>()).abs() < tol * scale {
            continue;
        }
        let m = lp.len();
        let speed: Vec<V2> = (0..m).map(|i| {
            let (a, b) = (lp[(i + m - 1) % m].side, lp[i].side);
            velocity(nrm[a], w[a], nrm[b], w[b])
        }).collect();
        // the next event
        let mut s = f64::MAX;
        for i in 0..m {
            let j = (i + 1) % m;
            let d = dir[lp[i].side];
            let l0 = dot2(sub2(lp[j].p, lp[i].p), d);
            let rate = dot2(sub2(speed[j], speed[i]), d);
            if rate < -1e-12 {
                let t = -l0 / rate;
                if t > EPS {
                    s = s.min(t);
                } else {
                    s = s.min(EPS);
                }
            }
        }
        for i in 0..m {
            let (ein, eout) = (lp[(i + m - 1) % m].side, lp[i].side);
            if cross2(dir[ein], dir[eout]) >= -1e-9 {
                continue;
            }
            for k in 0..m {
                let k2 = (k + 1) % m;
                if k == i || k2 == i {
                    continue;
                }
                let e = lp[k].side;
                let gap = dot2(sub2(lp[i].p, lp[k].p), nrm[e]);
                let den = w[e] - dot2(speed[i], nrm[e]);
                if den <= 1e-12 || gap < -tol {
                    continue;
                }
                let t = gap.max(0.0) / den;
                if t >= s {
                    continue;
                }
                // the hit lies within that side as it is then
                let h = add2(lp[i].p, mul2(speed[i], t));
                let (a, b) = (add2(lp[k].p, mul2(speed[k], t)), add2(lp[k2].p, mul2(speed[k2], t)));
                let (u, ua, ub) = (dot2(h, dir[e]), dot2(a, dir[e]), dot2(b, dir[e]));
                if u >= ua - tol && u <= ub + tol {
                    s = t.max(EPS);
                }
            }
        }
        if s == f64::MAX {
            return Err("крыша: контур не сходится".into());
        }
        let next: Vec<V2> = (0..m).map(|i| add2(lp[i].p, mul2(speed[i], s))).collect();
        for i in 0..m {
            let j = (i + 1) % m;
            let q = vec![lp[i].p, lp[j].p, next[j], next[i]];
            swept.push((lp[i].side, lp[i].run, q));
        }
        for i in 0..m {
            lp[i].p = next[i];
        }
        tidy(&mut lp, &dir, tol);
        // a notch now on another side: the loop parts in two
        let parts = split(lp, &dir, &nrm, tol, &mut runs);
        loops.extend(parts);
    }
    Ok(join(outline, &dir, &nrm, swept, tol))
}

/// Speed of a corner between sides with inward normals `a` and `b` moving in at speeds `wa` and `wb`.
fn velocity(a: V2, wa: f64, b: V2, wb: f64) -> V2 {
    if (wa - wb).abs() < 1e-12 {
        let den = 1.0 + dot2(a, b);
        if den < 1e-9 {
            return [0.0, 0.0];
        }
        return mul2(add2(a, b), wa / den);
    }
    // v·a = wa, v·b = wb
    let det = cross2(a, b);
    if det.abs() < 1e-9 {
        return mul2(add2(a, b), (wa + wb) / 4.0);
    }
    mul2(sub2(mul2([b[1], -b[0]], wa), mul2([a[1], -a[0]], wb)), 1.0 / det)
}

/// Corners on top of each other merged, and corners where the outline turns straight back (a spike: the
/// loop is nothing wide there) dropped.
fn tidy(lp: &mut Vec<Vx>, dir: &[V2], tol: f64) {
    let mut changed = true;
    while changed && lp.len() >= 3 {
        changed = false;
        let m = lp.len();
        for i in 0..m {
            let j = (i + 1) % m;
            if len2(sub2(lp[i].p, lp[j].p)) <= tol * 10.0 {
                // the side between them is gone: the corner leaves along the next one
                let next = lp[j];
                lp[i].side = next.side;
                lp[i].run = next.run;
                lp.remove(j);
                changed = true;
                break;
            }
        }
        if changed {
            continue;
        }
        let m = lp.len();
        for i in 0..m {
            let h = (i + m - 1) % m;
            let (din, dout) = (dir[lp[h].side], dir[lp[i].side]);
            if lp[h].side == lp[i].side || dot2(din, dout) < -1.0 + 1e-9 && cross2(din, dout).abs() < 1e-6 {
                // one side carried on, or a spike: the corner goes
                if lp[h].side != lp[i].side {
                    // the spike's two sides run along each other; the shorter one's stretch is gone
                    let (a, b, c) = (lp[h].p, lp[i].p, lp[(i + 1) % m].p);
                    if len2(sub2(c, b)) > len2(sub2(a, b)) {
                        lp[h].side = lp[i].side;
                        lp[h].run = lp[i].run;
                    }
                }
                lp.remove(i);
                changed = true;
                break;
            }
        }
    }
}

/// A loop whose notch touches one of its other sides, parted there; any number of times.
fn split(lp: Vec<Vx>, dir: &[V2], nrm: &[V2], tol: f64, runs: &mut usize) -> Vec<Vec<Vx>> {
    let m = lp.len();
    if m < 4 {
        return vec![lp];
    }
    for i in 0..m {
        let (ein, eout) = (lp[(i + m - 1) % m].side, lp[i].side);
        if cross2(dir[ein], dir[eout]) >= -1e-9 {
            continue;
        }
        for k in 0..m {
            let k2 = (k + 1) % m;
            if k == i || k2 == i || k == (i + m - 1) % m {
                continue;
            }
            let e = lp[k].side;
            let (a, b) = (lp[k].p, lp[k2].p);
            if dot2(sub2(lp[i].p, a), nrm[e]).abs() > tol * 100.0 {
                continue;
            }
            let (u, ua, ub) = (dot2(lp[i].p, dir[e]), dot2(a, dir[e]), dot2(b, dir[e]));
            if u < ua - tol * 100.0 || u > ub + tol * 100.0 {
                continue;
            }
            // one loop goes on from the notch along side k towards k2, the other leaves the notch on its own side
            // and comes back along side k from k
            let p = lp[i].p;
            let r1 = *runs;
            let r2 = *runs + 1;
            *runs += 2;
            let mut one = vec![Vx { p, side: e, run: r1 }];
            let mut j = k2;
            while j != i {
                one.push(lp[j]);
                j = (j + 1) % m;
            }
            let mut two = vec![Vx { p, side: lp[i].side, run: lp[i].run }];
            let mut j = (i + 1) % m;
            while j != k2 {
                let mut v = lp[j];
                if j == k {
                    v.run = r2;
                }
                two.push(v);
                j = (j + 1) % m;
            }
            let mut out = split(one, dir, nrm, tol, runs);
            out.extend(split(two, dir, nrm, tol, runs));
            return out;
        }
    }
    vec![lp]
}

/// Trapezoids of one stretch of a side joined in sweep order while the whole stays convex.
fn join(outline: &[V2], dir: &[V2], nrm: &[V2], swept: Vec<(usize, usize, Vec<V2>)>, tol: f64) -> Vec<Face> {
    let clean = |q: &[V2]| {
        let mut v: Vec<V2> = Vec::new();
        for p in q {
            if v.last().is_none_or(|l: &V2| len2(sub2(*l, *p)) > tol * 10.0) {
                v.push(*p);
            }
        }
        while v.len() > 1 && len2(sub2(v[0], v[v.len() - 1])) <= tol * 10.0 {
            v.pop();
        }
        // corners on a straight line between their neighbours
        let mut k = 0;
        while v.len() > 3 && k < v.len() {
            let n = v.len();
            let (a, b, c) = (v[(k + n - 1) % n], v[k], v[(k + 1) % n]);
            if cross2(sub2(b, a), sub2(c, b)).abs() <= 1e-9 * len2(sub2(c, a)).max(1.0) * len2(sub2(c, a)).max(1.0) {
                v.remove(k);
            } else {
                k += 1;
            }
        }
        v
    };
    let mut out: Vec<(usize, usize, Vec<V2>)> = Vec::new();
    for (side, run, q) in swept {
        let q = clean(&q);
        if q.len() < 3 || area(&q) <= tol * tol * 100.0 {
            continue;
        }
        // the last piece of this stretch, if it ends where this one starts
        if let Some(prev) = out.iter_mut().rev().find(|x| x.0 == side && x.1 == run) {
            if let Some(u) = glue(&prev.2, &q, tol) {
                let u = clean(&u);
                if super::geom::is_convex_ccw(&u) {
                    prev.2 = u;
                    continue;
                }
            }
        }
        out.push((side, run, q));
    }
    out.into_iter()
        .map(|(side, _, poly)| {
            let o = outline[side];
            let k = poly.len();
            let eave = (0..k).map(|i| {
                let (a, b) = (poly[i], poly[(i + 1) % k]);
                dot2(sub2(a, o), nrm[side]).abs() < 1e-6 * len2(o).max(1.0) && dot2(sub2(b, o), nrm[side]).abs() < 1e-6 * len2(o).max(1.0) && dot2(sub2(b, a), dir[side]) > 0.0
            }).collect();
            Face { side, poly, eave }
        })
        .collect()
}

/// Two convex pieces sharing a whole edge (the later one's first edge, reversed, is an edge of the earlier
/// one), as one outline.
fn glue(a: &[V2], b: &[V2], tol: f64) -> Option<Vec<V2>> {
    let close = |p: V2, q: V2| len2(sub2(p, q)) <= tol * 100.0;
    let na = a.len();
    let nb = b.len();
    for i in 0..na {
        let (p, q) = (a[i], a[(i + 1) % na]);
        for j in 0..nb {
            let (r, s) = (b[j], b[(j + 1) % nb]);
            if close(p, s) && close(q, r) {
                // a up to p, then b from s round to r, then a from q
                let mut u = Vec::with_capacity(na + nb - 2);
                for k in 0..=i {
                    u.push(a[k]);
                }
                let mut k = (j + 2) % nb;
                while k != j {
                    u.push(b[k]);
                    k = (k + 1) % nb;
                }
                for k in i + 1..na {
                    u.push(a[k]);
                }
                return Some(u);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::geom::is_convex_ccw;

    /// Height of the roof at `q`: from the face over it, `tan` per unit in from its side.
    fn height(outline: &[V2], fs: &[Face], q: V2) -> Vec<f64> {
        let n = outline.len();
        fs.iter()
            .filter(|f| {
                let k = f.poly.len();
                (0..k).all(|i| cross2(sub2(f.poly[(i + 1) % k], f.poly[i]), sub2(q, f.poly[i])) > 1e-6)
            })
            .map(|f| {
                let d = unit2(sub2(outline[(f.side + 1) % n], outline[f.side]));
                dot2(sub2(q, outline[f.side]), left(d))
            })
            .collect()
    }

    fn inside(p: &[V2], q: V2) -> bool {
        super::super::room::inside(p, q)
    }

    /// Every point of the outline under exactly one face, the surface continuous, every face convex, and the
    /// height at each point never more than its distance to the outline (it rises from the nearest side).
    fn check(outline: &[V2]) {
        let fs = faces(outline).unwrap_or_else(|e| panic!("{e}: {outline:?}"));
        for f in &fs {
            assert!(is_convex_ccw(&f.poly), "face of side {} not convex: {:?}", f.side, f.poly);
        }
        let total: f64 = fs.iter().map(|f| area(&f.poly)).sum();
        assert!((total - area(outline)).abs() < 1e-6 * area(outline), "faces cover {total} of {}", area(outline));
        let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
        for p in outline {
            for k in 0..2 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        let step = ((hi[0] - lo[0]).max(hi[1] - lo[1]) / 60.0).max(1.0);
        let mut x = lo[0] + 0.37;
        let mut samples = Vec::new();
        while x < hi[0] {
            let mut y = lo[1] + 0.21;
            while y < hi[1] {
                let q = [x, y];
                if inside(outline, q) {
                    let h = height(outline, &fs, q);
                    let edge = (0..outline.len()).map(|i| super::super::geom::seg_dist(q, outline[i], outline[(i + 1) % outline.len()]).0).fold(f64::MAX, f64::min);
                    if edge > 0.01 {
                        assert!(h.len() <= 1, "{} faces over {q:?}", h.len());
                        if let Some(h) = h.first() {
                            assert!(*h <= edge + 1e-6 && *h > -1e-6, "height {h} at {q:?}, {edge} from the eave");
                            samples.push((q, *h));
                        }
                    }
                }
                y += step;
            }
            x += step;
        }
        for (q, h) in &samples {
            for (q2, h2) in &samples {
                let d = len2(sub2(*q, *q2));
                if d < step * 1.5 {
                    assert!((h - h2).abs() <= d + 1e-6, "a step in the roof between {q:?} and {q2:?}");
                }
            }
        }
    }

    #[test]
    fn rectangles_squares_and_slants() {
        check(&[[0.0, 0.0], [384.0, 0.0], [384.0, 256.0], [0.0, 256.0]]);
        check(&[[0.0, 0.0], [300.0, 0.0], [300.0, 300.0], [0.0, 300.0]]);
        check(&[[0.0, 0.0], [500.0, 0.0], [380.0, 260.0], [60.0, 300.0]]);
        let hex: Vec<V2> = (0..6).map(|i| { let a = i as f64 * std::f64::consts::TAU / 6.0; [300.0 * a.cos(), 300.0 * a.sin()] }).collect();
        check(&hex);
    }

    #[test]
    fn l_t_u_and_the_pier_house() {
        check(&[[0.0, 0.0], [600.0, 0.0], [600.0, 250.0], [250.0, 250.0], [250.0, 500.0], [0.0, 500.0]]);
        // equal wings: two events at one moment
        check(&[[0.0, 0.0], [512.0, 0.0], [512.0, 256.0], [256.0, 256.0], [256.0, 512.0], [0.0, 512.0]]);
        check(&[[0.0, 0.0], [700.0, 0.0], [700.0, 220.0], [470.0, 220.0], [470.0, 560.0], [230.0, 560.0], [230.0, 220.0], [0.0, 220.0]]);
        check(&[[0.0, 0.0], [500.0, 0.0], [500.0, 400.0], [380.0, 400.0], [380.0, 120.0], [120.0, 120.0], [120.0, 400.0], [0.0, 400.0]]);
        let mut p = vec![[-2433.0, -532.0], [-2433.0, -1354.0], [-2538.0, -1459.0], [-2318.0, -1680.0], [-2188.0, -1549.0], [-1921.0, -1549.0], [-1921.0, -532.0]];
        if area(&p) < 0.0 {
            p.reverse();
        }
        check(&p);
    }

    #[test]
    fn a_rectangle_gives_two_trapezoids_and_two_triangles() {
        let fs = faces(&[[0.0, 0.0], [384.0, 0.0], [384.0, 256.0], [0.0, 256.0]]).unwrap();
        let mut k: Vec<usize> = fs.iter().map(|f| f.poly.len()).collect();
        k.sort();
        assert_eq!(k, vec![3, 3, 4, 4]);
        assert!(fs.iter().all(|f| f.eave.iter().filter(|e| **e).count() == 1));
    }
}
