//! Stairs and fences: straight runs between two plan points. Stairs are solid steps, each a box from the
//! bottom to its tread; a fence is posts with two rails, or a palisade of stakes cut on a slant.

use super::geom::{self, Lab, Piece, SideSpec, V2, ZPlane, add2, dot2, left, len2, mul2, sub2, unit2};

/// sv_stepsize: the player walks up a rise this high without jumping.
pub const ENGINE_STEP: f64 = 18.0;
/// Riser of the steps the tool makes; lower than the engine's so a stair reads as one.
pub const RISER: f64 = 12.0;
/// Shallowest tread that still takes a foot.
pub const MIN_TREAD: f64 = 6.0;

pub const FENCES: [(&str, &str); 2] = [("rail", "Жерди"), ("stake", "Частокол")];
/// Clear height over a step: a player is 72 tall.
pub const HEADROOM: f64 = 80.0;

/// The stairwell a stair needs through `s`: a floor or ceiling whose underside is above the floor it
/// starts on and below its top. It runs from where the head would hit the underside to the stair's end,
/// 2 wider than the stair on each side; none when the stair does not pass under the slab.
pub fn stair_hole(st: &Stair, s: &super::parts::Slab) -> Option<Vec<V2>> {
    if s.kind == "found" || s.z0 <= st.z0 + 24.0 || s.z0 >= st.z1 - 0.5 {
        return None;
    }
    let d = sub2(st.b, st.a);
    let l = len2(d);
    if l < 1.0 {
        return None;
    }
    let e = mul2(d, 1.0 / l);
    let n = [-e[1], e[0]];
    let u0 = (l * (s.z0 - HEADROOM - st.z0) / (st.z1 - st.z0)).clamp(0.0, l);
    let hw = st.w / 2.0 + 2.0;
    let at = |u: f64, v: f64| add2(st.a, add2(mul2(e, u), mul2(n, v)));
    let h = vec![at(u0, -hw), at(l, -hw), at(l, hw), at(u0, hw)];
    (super::geom::overlap_area(&s.poly, &h) > 1.0).then_some(h)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stair {
    /// Middle of the first riser and of the top end.
    pub a: V2,
    pub b: V2,
    pub w: f64,
    pub bottom: f64,
    /// Floor it starts from and the floor it reaches.
    pub z0: f64,
    pub z1: f64,
    pub tread: String,
    pub side: String,
}

impl Stair {
    pub fn steps(&self) -> usize {
        (((self.z1 - self.z0) / RISER).ceil() as usize).max(1)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Fence {
    pub kind: String,
    pub a: V2,
    pub b: V2,
    pub bottom: f64,
    pub base: f64,
    pub h: f64,
    pub mat: String,
    /// Gaps for a gate: (centre along a→b, width).
    pub gates: Vec<(f64, f64)>,
    /// Ground along the fence at stations spread evenly from a to b; empty on a floor or a flat run,
    /// where the fence stands at `base` with its posts down to `bottom`.
    pub ground: Vec<f64>,
    /// Stakes slant the other way round: what a mirror makes of a fence with an odd number of stakes.
    pub turn: bool,
}

/// A gate: a gap in a fence between two posts.
pub const GATE_W: f64 = 48.0;
/// Spacing of the ground stations along a fence.
pub const FENCE_STATION: f64 = 32.0;
/// How far a post on sloping ground goes below the lowest ground at its foot.
const POST_SINK: f64 = 12.0;

impl Fence {
    fn stepped(&self) -> bool {
        self.ground.len() >= 2 && self.ground.iter().any(|g| (g - self.ground[0]).abs() > 0.5)
    }

    /// The ground under the fence `u` along it.
    pub fn ground_at(&self, u: f64) -> f64 {
        let n = self.ground.len();
        if n < 2 {
            return self.base;
        }
        let l = len2(sub2(self.b, self.a)).max(1e-6);
        let t = (u / l).clamp(0.0, 1.0) * (n - 1) as f64;
        let i = (t.floor() as usize).min(n - 2);
        let f = t - i as f64;
        self.ground[i] * (1.0 - f) + self.ground[i + 1] * f
    }

    /// Bottom and top of a post or stake standing over [u0, u1].
    fn post_z(&self, u0: f64, u1: f64) -> (f64, f64) {
        if !self.stepped() {
            return (self.bottom, self.base + self.h);
        }
        let low = [u0, (u0 + u1) / 2.0, u1].iter().map(|u| self.ground_at(*u)).fold(f64::MAX, f64::min);
        ((low - POST_SINK).floor(), self.ground_at((u0 + u1) / 2.0) + self.h)
    }

    /// Where the posts (or stakes) stand: (number among all stakes, u0, u1) along the fence.
    pub(crate) fn post_spans(&self) -> Vec<(usize, f64, f64)> {
        let l = len2(sub2(self.b, self.a));
        let mut out = Vec::new();
        match self.kind.as_str() {
            "stake" => {
                let runs = self.runs();
                let m = (l / 10.0).round().max(1.0) as usize;
                let w = l / m as f64;
                for i in 0..m {
                    let (u0, u1) = (w * i as f64 + 0.5, w * (i + 1) as f64 - 0.5);
                    // stakes in a gate are left out; one cut by its edge is trimmed to the post side
                    if let Some((u0, u1)) = runs.iter().map(|(r0, r1)| (u0.max(*r0), u1.min(*r1))).find(|(a, b)| b - a >= 4.0) {
                        out.push((i, u0, u1));
                    }
                }
            }
            _ => {
                for (r0, r1) in self.runs() {
                    let span = r1 - r0;
                    let m = (span / 64.0).ceil().max(1.0) as usize;
                    for i in 0..=m {
                        let c = (r0 + span * i as f64 / m as f64).clamp(r0 + 3.0, r1 - 3.0);
                        out.push((i, c - 3.0, c + 3.0));
                    }
                }
            }
        }
        out
    }

    /// Every post: its middle along the fence, bottom and top.
    pub fn posts(&self) -> Vec<(f64, f64, f64)> {
        self.post_spans()
            .into_iter()
            .map(|(_, u0, u1)| {
                let (lo, hi) = self.post_z(u0, u1);
                ((u0 + u1) / 2.0, lo, hi)
            })
            .collect()
    }

    /// A rail or binding board from u0 to u1, `over` above the ground, `half` thick: a sloped slab on a
    /// slope, broken where the ground bends.
    fn rail(&self, u0: f64, u1: f64, over: f64, half: f64, h0: f64, h1: f64) -> Vec<Vec<SideSpec>> {
        let d = unit2(sub2(self.b, self.a));
        if !self.stepped() {
            let z = self.base + over;
            return vec![geom::slab_sides(&band(self.a, d, u0, u1, h0, h1), z - half, z + half, &self.mat, &self.mat, &self.mat)];
        }
        let l = len2(sub2(self.b, self.a)).max(1e-6);
        let step = l / (self.ground.len() - 1) as f64;
        let mut cuts = vec![u0];
        let mut k = (u0 / step).floor() + 1.0;
        while k * step < u1 - 0.5 {
            if k * step > u0 + 0.5 {
                cuts.push(k * step);
            }
            k += 1.0;
        }
        cuts.push(u1);
        cuts.windows(2)
            .map(|w| {
                let (za, zb) = (self.ground_at(w[0]) + over, self.ground_at(w[1]) + over);
                let s = (zb - za) / (w[1] - w[0]);
                let p0 = add2(self.a, mul2(d, w[0]));
                let mid = ZPlane { c: za - s * dot2(p0, d), g: mul2(d, s) };
                let poly = band(self.a, d, w[0], w[1], h0, h1).into_iter().map(|p| (p, Lab::Rim)).collect();
                let pc = Piece { poly, lo: ZPlane { c: mid.c - half, g: mid.g }, hi: ZPlane { c: mid.c + half, g: mid.g }, lo_mat: self.mat.clone(), hi_mat: self.mat.clone() };
                let mat = self.mat.clone();
                geom::piece_sides(&pc, &move |_| mat.clone(), &|_, _| None)
            })
            .collect()
    }

    /// The runs of fence between the gates, along a→b.
    fn runs(&self) -> Vec<(f64, f64)> {
        let l = len2(sub2(self.b, self.a));
        let mut g = self.gates.clone();
        g.sort_by(|x, y| x.0.total_cmp(&y.0));
        let mut out = Vec::new();
        let mut from = 0.0;
        for (at, w) in g {
            out.push((from, at - w / 2.0));
            from = at + w / 2.0;
        }
        out.push((from, l));
        out
    }

    pub fn check_gates(&self) -> Result<(), String> {
        let l = len2(sub2(self.b, self.a));
        if self.gates.iter().any(|(at, w)| *w < 24.0 || at - w / 2.0 < 0.0 || at + w / 2.0 > l) {
            return Err("калитка не помещается в ограду".into());
        }
        if self.runs().iter().any(|(u0, u1)| u1 - u0 < 6.0) {
            return Err("калитка заходит на конец ограды или на другую калитку".into());
        }
        Ok(())
    }
}

/// A wedge rising from `a` to `b`: a ramp, a slope, a buttress. Its top is one sloped face.
#[derive(Clone, Debug, PartialEq)]
pub struct Ramp {
    pub a: V2,
    pub b: V2,
    pub w: f64,
    pub bottom: f64,
    /// Height at a and at b.
    pub z0: f64,
    pub z1: f64,
    pub top: String,
    pub side: String,
}

/// Steepest slope a player still stands on: floors need a normal with z ≥ 0.7 (about 45.6°).
pub const WALK_SLOPE_DEG: f64 = 45.0;

pub fn ramp_brushes(r: &Ramp) -> Result<Vec<Vec<SideSpec>>, String> {
    let l = len2(sub2(r.b, r.a));
    if l < 8.0 {
        return Err("клин короче 8 единиц".into());
    }
    if r.w < 4.0 {
        return Err("клин уже 4 единиц".into());
    }
    let rise = r.z1 - r.z0;
    if rise < 2.0 {
        return Err("клину нужен подъём".into());
    }
    let d = unit2(sub2(r.b, r.a));
    let s = rise / l;
    let hi = ZPlane { c: r.z0 - s * dot2(r.a, d), g: mul2(d, s) };
    let poly = band(r.a, d, 0.0, l, r.w / 2.0, r.w / 2.0);
    if r.z0 - r.bottom >= 1.0 {
        let pc = Piece { poly: poly.into_iter().map(|p| (p, Lab::Rim)).collect(), lo: ZPlane::flat(r.bottom), hi, lo_mat: geom::NODRAW.into(), hi_mat: r.top.clone() };
        let side = r.side.clone();
        return Ok(vec![geom::piece_sides(&pc, &move |_| side.clone(), &|_, _| None)]);
    }
    // the low end runs out to an edge: five sides, no face at a
    Ok(vec![wedge_sides(r.a, d, l, r.w, r.z0, r.z1, &r.top, &r.side)])
}

#[allow(clippy::too_many_arguments)]
fn wedge_sides(a: V2, d: V2, l: f64, w: f64, z0: f64, z1: f64, top: &str, side: &str) -> Vec<SideSpec> {
    let n = left(d);
    let p = |u: f64, v: f64, z: f64| {
        let q = add2(a, add2(mul2(d, u), mul2(n, v)));
        [q[0], q[1], z]
    };
    let h = w / 2.0;
    let world = |nrm: [f64; 3]| {
        let (u, v) = if nrm[2].abs() > 1e-9 && nrm[2].abs() < 1.0 - 1e-9 { geom::face_axes(nrm) } else { geom::world_axes(nrm) };
        ((u, 0.0), (v, 0.0))
    };
    let slope = geom::unit3([-d[0] * (z1 - z0) / l, -d[1] * (z1 - z0) / l, 1.0]);
    let faces: [([[f64; 3]; 3], [f64; 3], &str); 5] = [
        ([p(0.0, -h, z0), p(l, -h, z1), p(l, h, z1)], slope, top),
        ([p(0.0, -h, z0), p(l, h, z0), p(l, -h, z0)], [0.0, 0.0, -1.0], geom::NODRAW),
        ([p(l, -h, z0), p(l, h, z0), p(l, h, z1)], [d[0], d[1], 0.0], side),
        ([p(0.0, -h, z0), p(l, -h, z0), p(l, -h, z1)], [-n[0], -n[1], 0.0], side),
        ([p(0.0, h, z0), p(l, h, z0), p(l, h, z1)], [n[0], n[1], 0.0], side),
    ];
    faces
        .into_iter()
        .map(|(pts, nrm, m)| {
            let (u, v) = world(nrm);
            SideSpec { pts: geom::oriented(pts, nrm), mat: m.to_string(), u, v }
        })
        .collect()
}

/// Counter-clockwise quad over the run [u0, u1] of the line a→d, from -h0 to h1 across it.
fn band(a: V2, d: V2, u0: f64, u1: f64, h0: f64, h1: f64) -> Vec<V2> {
    let n = left(d);
    let p0 = add2(a, mul2(d, u0));
    let p1 = add2(a, mul2(d, u1));
    vec![add2(p0, mul2(n, -h0)), add2(p1, mul2(n, -h0)), add2(p1, mul2(n, h1)), add2(p0, mul2(n, h1))]
}

pub fn stair_brushes(s: &Stair) -> Result<Vec<Vec<SideSpec>>, String> {
    let l = len2(sub2(s.b, s.a));
    let rise = s.z1 - s.z0;
    if rise < 4.0 {
        return Err("лестнице нужен подъём".into());
    }
    if s.w < 16.0 {
        return Err("лестница уже 16 единиц".into());
    }
    let n = s.steps();
    let run = l / n as f64;
    if run < MIN_TREAD {
        return Err(format!("слишком круто: {n} ступеней на {:.0} ед. — тяните длиннее", l));
    }
    let d = unit2(sub2(s.b, s.a));
    Ok((0..n)
        .map(|k| {
            let poly = band(s.a, d, run * k as f64, run * (k + 1) as f64, s.w / 2.0, s.w / 2.0);
            let top = s.z0 + rise * (k + 1) as f64 / n as f64;
            geom::slab_sides(&poly, s.bottom.min(top - 1.0), top, &s.tread, geom::NODRAW, &s.side)
        })
        .collect())
}

pub fn fence_brushes(f: &Fence) -> Result<Vec<Vec<SideSpec>>, String> {
    let l = len2(sub2(f.b, f.a));
    if l < 16.0 {
        return Err("ограда короче 16 единиц".into());
    }
    if f.h < 16.0 {
        return Err("ограда ниже 16 единиц".into());
    }
    f.check_gates()?;
    let d = unit2(sub2(f.b, f.a));
   let mut out = Vec::new();
    match f.kind.as_str() {
        "rail" => {
            for (_, u0, u1) in f.post_spans() {
                let (lo, hi) = f.post_z(u0, u1);
                out.push(geom::slab_sides(&band(f.a, d, u0, u1, 3.0, 3.0), lo, hi, &f.mat, geom::NODRAW, &f.mat));
            }
            for (r0, r1) in f.runs() {
                for k in [0.4, 0.8] {
                    out.extend(f.rail(r0, r1, f.h * k, 2.0, 1.5, 1.5));
                }
            }
        }
        "stake" => {
            for (i, u0, u1) in f.post_spans() {
                let (lo, top) = f.post_z(u0, u1);
                // a slant across the stake, the high side alternating, reads as a sharpened point
                let sign = if (i % 2 == 0) != f.turn { 1.0 } else { -1.0 };
                let slope = 8.0 / (u1 - u0);
                let mid = add2(f.a, mul2(d, (u0 + u1) / 2.0));
                let g = mul2(d, slope * sign);
                let hi = ZPlane { c: top - dot2(g, mid), g };
                let poly = band(f.a, d, u0, u1, 4.0, 4.0).into_iter().map(|p| (p, Lab::Rim)).collect();
                let pc = Piece { poly, lo: ZPlane::flat(lo), hi, lo_mat: geom::NODRAW.into(), hi_mat: f.mat.clone() };
                let mat = f.mat.clone();
                out.push(geom::piece_sides(&pc, &move |_| mat.clone(), &|_, _| None));
            }
            // the binding rail on the inner side
            for (r0, r1) in f.runs() {
                out.extend(f.rail(r0, r1, f.h * 0.55, 3.0, -4.0, 7.0));
            }
        }
        k => return Err(format!("{k}: rail или stake")),
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn valid(b: &[Vec<SideSpec>]) {
        for sides in b {
            let mut next = 1u64;
            let (_, text) = geom::solid_text(sides, "\n", &mut || {
                next += 1;
                next
            });
            let s = crate::brushedit::parse(&text).expect("parses");
            let (faces, _) = crate::brush::solid_faces(&s);
            assert_eq!(faces.len(), sides.len(), "every side keeps a face");
        }
    }

    #[test]
    fn stair_steps_reach_the_top() {
        let s = Stair { a: [0.0, 0.0], b: [192.0, 0.0], w: 48.0, bottom: -8.0, z0: 4.0, z1: 148.0, tread: "T".into(), side: "S".into() };
        let b = stair_brushes(&s).unwrap();
        assert_eq!(b.len(), 12);
        assert!((144.0 / 12.0) <= RISER && RISER < ENGINE_STEP);
        valid(&b);
        let short = Stair { b: [40.0, 0.0], ..s };
        assert!(stair_brushes(&short).is_err());
    }

    #[test]
    fn fences_make_valid_brushes() {
        for (k, _) in FENCES {
            let f = Fence { kind: k.into(), a: [0.0, 0.0], b: [100.0, 60.0], bottom: -16.0, base: 0.0, h: 48.0, mat: "M".into(), gates: vec![], ground: vec![], turn: false };
            let b = fence_brushes(&f).unwrap();
            assert!(b.len() >= 3);
            valid(&b);
            let g = Fence { b: [200.0, 0.0], gates: vec![(100.0, GATE_W)], ..f.clone() };
            let bg = fence_brushes(&g).unwrap();
            valid(&bg);
            // nothing stands in the gap
            for s in &bg {
                let xs: Vec<f64> = s.iter().flat_map(|x| x.pts.iter().map(|p| p[0])).collect();
                let (lo, hi) = (xs.iter().copied().fold(f64::MAX, f64::min), xs.iter().copied().fold(f64::MIN, f64::max));
                assert!(hi <= 76.0 + 1e-6 || lo >= 124.0 - 1e-6, "{k}: {lo}..{hi}");
            }
            assert!(Fence { gates: vec![(10.0, GATE_W)], ..g.clone() }.check_gates().is_err());
        }
    }

    #[test]
    fn a_fence_up_a_slope_follows_the_ground() {
        // 256 long, ground rising 0 → 96 with a bend, stations every 32
        let ground: Vec<f64> = (0..=8).map(|i| if i < 4 { i as f64 * 8.0 } else { 32.0 + (i - 4) as f64 * 16.0 }).collect();
        for (k, _) in FENCES {
            let f = Fence { kind: k.into(), a: [0.0, 0.0], b: [256.0, 0.0], bottom: -16.0, base: 0.0, h: 48.0, mat: "M".into(), gates: vec![(140.0, GATE_W)], ground: ground.clone(), turn: false };
            let b = fence_brushes(&f).unwrap();
            valid(&b);
            for (u, lo, hi) in f.posts() {
                let g = f.ground_at(u);
                assert!(lo <= g - 4.0 && lo >= g - 40.0, "{k}: post at {u} from {lo}, ground {g}");
                assert!((hi - (g + 48.0)).abs() < 1e-6, "{k}: post at {u} up to {hi}, ground {g}");
            }
            // every brush stands up out of the ground somewhere along it
            for s in &b {
                let top = s.iter().flat_map(|x| x.pts.iter().map(|p| p[2])).fold(f64::MIN, f64::max);
                let x = s.iter().flat_map(|x| x.pts.iter().map(|p| p[0])).fold(f64::MIN, f64::max).min(256.0);
                assert!(top > f.ground_at(x) - 1.0 + 8.0 || top > f.ground_at(x - 8.0) + 8.0, "{k}: a brush buried at x {x}, top {top}");
            }
        }
    }

    #[test]
    fn ramps_are_closed_wedges() {
        let r = Ramp { a: [0.0, 0.0], b: [128.0, 64.0], w: 48.0, bottom: 0.0, z0: 0.0, z1: 64.0, top: "T".into(), side: "S".into() };
        let b = ramp_brushes(&r).unwrap();
        assert_eq!(b.len(), 1);
        assert_eq!(b[0].len(), 5);
        valid(&b);
        let sunk = Ramp { bottom: -16.0, ..r.clone() };
        let b = ramp_brushes(&sunk).unwrap();
        assert_eq!(b[0].len(), 6);
        valid(&b);
    }
}
