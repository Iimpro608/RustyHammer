//! «Полоса вдоль края» for blocks that are not a road: a strip built once along an outer edge of the
//! selection's top, following its bend. The outer edges are the edges of the upward faces with no other
//! upward face of the selection just beyond them; edges that follow on each other with a gentle turn are one
//! edge of the strip. Each stretch of the edge is one piece: its inner corners are the block's own corners
//! there, its outer ones the edge moved out by the width, mitred where two stretches meet.

use crate::brush::{self, V3};
use crate::brushedit;
use crate::road::Piece;

/// Stretches meeting at a sharper turn than this are separate edges (a box has four).
const TURN_DEG: f64 = 40.0;
/// A mitre longer than this many widths is cut back: a sharp inner turn would throw it far out.
const MITRE_MAX: f64 = 2.0;
pub const WIDTH: std::ops::RangeInclusive<f64> = 4.0..=1024.0;
pub const HEIGHT: std::ops::RangeInclusive<f64> = 1.0..=1024.0;
pub const SHIFT: std::ops::RangeInclusive<f64> = -512.0..=512.0;
pub const MAX_PIECES: usize = 512;

/// An outer edge of the selection's top, in order with the outside on its right, and how far the block
/// reaches down under it.
#[derive(Clone, Debug, PartialEq)]
pub struct Edge {
    pub pts: Vec<V3>,
    pub depth: f64,
}

impl Edge {
    pub fn length(&self) -> f64 {
        self.pts.windows(2).map(|w| ((w[1][0] - w[0][0]).powi(2) + (w[1][1] - w[0][1]).powi(2)).sqrt()).sum()
    }
}

struct Top {
    verts: Vec<V3>,
    bottom: f64,
}

fn area2(p: &[V3]) -> f64 {
    let n = p.len();
    (0..n).map(|i| p[i][0] * p[(i + 1) % n][1] - p[(i + 1) % n][0] * p[i][1]).sum::<f64>()
}

/// (x, y) inside the polygon in plan, by more than a hair.
fn inside(p: &[V3], x: f64, y: f64) -> bool {
    let n = p.len();
    let s = area2(p).signum();
    (0..n).all(|i| {
        let (a, b) = (p[i], p[(i + 1) % n]);
        s * ((b[0] - a[0]) * (y - a[1]) - (b[1] - a[1]) * (x - a[0])) > 0.01
    })
}

/// The height of a top face's plane over (x, y).
fn z_on(p: &[V3], x: f64, y: f64) -> f64 {
    let (a, b, c) = (p[0], p[1], p[2]);
    let n = [(b[1] - a[1]) * (c[2] - a[2]) - (b[2] - a[2]) * (c[1] - a[1]), (b[2] - a[2]) * (c[0] - a[0]) - (b[0] - a[0]) * (c[2] - a[2]), (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])];
    if n[2].abs() < 1e-9 {
        return a[2];
    }
    a[2] - (n[0] * (x - a[0]) + n[1] * (y - a[1])) / n[2]
}

fn tops(texts: &[String]) -> Vec<Top> {
    let mut out = Vec::new();
    for t in texts {
        if brushedit::has_disp(t) {
            continue;
        }
        let Some(solid) = brushedit::parse(t) else { continue };
        let (faces, _) = brush::solid_faces(&solid);
        let bottom = faces.iter().flat_map(|f| f.verts.iter().map(|v| v[2])).fold(f64::MAX, f64::min);
        for f in faces.iter().filter(|f| f.normal[2] > 0.7 && f.verts.len() >= 3) {
            out.push(Top { verts: f.verts.clone(), bottom });
        }
    }
    out
}

/// The outer edges of the top of `texts`, longest first.
pub fn edges(texts: &[String]) -> Vec<Edge> {
    let tops = tops(texts);
    // every stretch with nothing of the top just outside it, turned so the outside is on its right
    let mut segs: Vec<(V3, V3, f64)> = Vec::new();
    for (i, t) in tops.iter().enumerate() {
        let n = t.verts.len();
        let s = area2(&t.verts).signum();
        for k in 0..n {
            let (mut a, mut b) = (t.verts[k], t.verts[(k + 1) % n]);
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            let l = (dx * dx + dy * dy).sqrt();
            if l < 0.5 {
                continue;
            }
            // outward for a counter-clockwise ring is to the right of each edge
            let out = [s * dy / l, -s * dx / l];
            let m = [(a[0] + b[0]) / 2.0 + out[0], (a[1] + b[1]) / 2.0 + out[1]];
            let mz = (a[2] + b[2]) / 2.0;
            let covered = tops.iter().enumerate().any(|(j, o)| j != i && inside(&o.verts, m[0], m[1]) && (z_on(&o.verts, m[0], m[1]) - mz).abs() < 2.0);
            if covered {
                continue;
            }
            if s < 0.0 {
                std::mem::swap(&mut a, &mut b);
            }
            // a counter-clockwise ring has its outside on the right going a → b
            segs.push((a, b, mz - t.bottom));
        }
    }
    let near = |p: V3, q: V3| (p[0] - q[0]).abs() < 0.05 && (p[1] - q[1]).abs() < 0.05 && (p[2] - q[2]).abs() < 0.5;
    // a seam between two tops shows up once each way: inside, whatever the probe beyond it found
    let twin: Vec<bool> = segs.iter().map(|s| segs.iter().any(|o| near(s.0, o.1) && near(s.1, o.0))).collect();
    let segs: Vec<(V3, V3, f64)> = segs.into_iter().zip(twin).filter(|(_, t)| !t).map(|(s, _)| s).collect();
    let cos_turn = TURN_DEG.to_radians().cos();
    let dir = |a: V3, b: V3| {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let l = (dx * dx + dy * dy).sqrt().max(1e-9);
        [dx / l, dy / l]
    };
    let mut used = vec![false; segs.len()];
    let mut out: Vec<Edge> = Vec::new();
    for start in 0..segs.len() {
        if used[start] {
            continue;
        }
        used[start] = true;
        let (a, b, d) = segs[start];
        let mut pts = vec![a, b];
        let mut depth = d;
        // on forward, then back from the start
        loop {
            let last = pts[pts.len() - 1];
            let prev = pts[pts.len() - 2];
            let Some(k) = (0..segs.len()).find(|k| !used[*k] && near(segs[*k].0, last)) else { break };
            let (d0, d1) = (dir(prev, last), dir(segs[k].0, segs[k].1));
            if d0[0] * d1[0] + d0[1] * d1[1] < cos_turn {
                break;
            }
            used[k] = true;
            pts.push(segs[k].1);
            depth = depth.min(segs[k].2);
        }
        loop {
            let first = pts[0];
            let next = pts[1];
            let Some(k) = (0..segs.len()).find(|k| !used[*k] && near(segs[*k].1, first)) else { break };
            let (d0, d1) = (dir(segs[k].0, segs[k].1), dir(first, next));
            if d0[0] * d1[0] + d0[1] * d1[1] < cos_turn {
                break;
            }
            used[k] = true;
            pts.insert(0, segs[k].0);
            depth = depth.min(segs[k].2);
        }
        out.push(Edge { pts, depth });
    }
    out.sort_by(|a, b| b.length().total_cmp(&a.length()));
    out
}

/// The strip's pieces along `e`: `width` out from it, its top `shift` over the edge, `height` from top to
/// bottom.
pub fn pieces(e: &Edge, width: f64, height: f64, shift: f64, mat: &'static str) -> Vec<Piece> {
    let p = &e.pts;
    let n = p.len();
    if n < 2 {
        return Vec::new();
    }
    let right = |a: V3, b: V3| {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let l = (dx * dx + dy * dy).sqrt().max(1e-9);
        [dy / l, -dx / l]
    };
    let outs: Vec<[f64; 2]> = (0..n - 1).map(|i| right(p[i], p[i + 1])).collect();
    let q: Vec<V3> = (0..n)
        .map(|j| {
            let o = match (j.checked_sub(1).map(|i| outs[i]), outs.get(j).copied()) {
                (Some(a), Some(b)) => {
                    let m = [a[0] + b[0], a[1] + b[1]];
                    let ml = (m[0] * m[0] + m[1] * m[1]).sqrt().max(1e-9);
                    let m = [m[0] / ml, m[1] / ml];
                    let c = (m[0] * a[0] + m[1] * a[1]).max(1.0 / MITRE_MAX);
                    [m[0] / c, m[1] / c]
                }
                (Some(a), None) | (None, Some(a)) => a,
                (None, None) => [0.0, 0.0],
            };
            let r = |v: f64| (v * 4.0).round() / 4.0;
            [r(p[j][0] + o[0] * width), r(p[j][1] + o[1] * width), p[j][2]]
        })
        .collect();
    let mut out = Vec::new();
    let up = |v: V3| [v[0], v[1], v[2] + shift];
    let uv = |v: V3| [v[0] / 0.25, -v[1] / 0.25];
    for i in 0..n - 1 {
        // counter-clockwise from above: along the edge, the outside on the right, so back along the outer line
        let quad = [up(p[i]), up(q[i]), up(q[i + 1]), up(p[i + 1])];
        let quad = if area2(&quad) < 0.0 { [quad[0], quad[3], quad[2], quad[1]] } else { quad };
        let flat = (z_on(&quad[..3], quad[3][0], quad[3][1]) - quad[3][2]).abs() <= 0.25;
        let polys: Vec<Vec<V3>> = if flat { vec![quad.to_vec()] } else { vec![vec![quad[0], quad[1], quad[2]], vec![quad[0], quad[2], quad[3]]] };
        for poly in polys {
            if area2(&poly).abs() < 8.0 {
                continue;
            }
            let low = poly.iter().map(|v| v[2]).fold(f64::MAX, f64::min);
            let k = poly.len();
            out.push(Piece { uv: poly.iter().map(|v| uv(*v)).collect(), shows: vec![true; k], mat, bottom: low - height, lift: 0.0, p: poly, part: crate::road::Part::Road });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_box_has_four_edges_and_a_strip_hugs_one() {
        let mut n = 0;
        let t = brushedit::box_solid([0.0, 0.0, 0.0], [256.0, 128.0, 16.0], "DEV/DEV_MEASUREGENERIC01B", || {
            n += 1;
            n
        });
        let es = edges(&[t.clone()]);
        assert_eq!(es.len(), 4, "{es:?}");
        assert_eq!(es[0].length(), 256.0);
        assert_eq!(es[0].depth, 16.0);
        let ps = pieces(&es[0], 32.0, 16.0, 0.0, "DEV/DEV_MEASUREGENERIC01B");
        assert_eq!(ps.len(), 1);
        let text = crate::road::tri_text(1, &[2, 3, 4, 5, 6, 7], &ps[0], "\n");
        assert!(crate::join::common_volume(&text, &t) < 0.01, "the strip does not enter the block");
        // it shares the block's top edge
        let cs = crate::reshape::corners(&text);
        let shared = crate::reshape::corners(&t).iter().filter(|c| cs.iter().any(|d| (0..3).all(|k| (c[k] - d[k]).abs() < 0.01))).count();
        assert_eq!(shared, 4, "two top and two bottom corners along the edge");
    }

    #[test]
    fn two_pieces_of_a_bend_make_one_outer_edge() {
        let mut n = 0;
        let mut fresh = || {
            n += 1;
            n
        };
        let a = crate::reshape::solid_from_points(&[[0.0, 0.0, 0.0], [128.0, 0.0, 0.0], [128.0, 64.0, 0.0], [0.0, 64.0, 0.0], [0.0, 0.0, 8.0], [128.0, 0.0, 8.0], [128.0, 64.0, 8.0], [0.0, 64.0, 8.0]], "DEV/DEV_MEASUREGENERIC01B", &mut fresh).unwrap();
        let b = crate::reshape::solid_from_points(&[[128.0, 0.0, 0.0], [240.0, 20.0, 0.0], [230.0, 84.0, 0.0], [128.0, 64.0, 0.0], [128.0, 0.0, 8.0], [240.0, 20.0, 8.0], [230.0, 84.0, 8.0], [128.0, 64.0, 8.0]], "DEV/DEV_MEASUREGENERIC01B", &mut fresh).unwrap();
        let es = edges(&[a, b]);
        assert_eq!(es[0].pts.len(), 3, "the long side runs across both pieces: {:?}", es[0]);
    }
}
