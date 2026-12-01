//! What goes along with selected blocks when they are moved, turned, copied, mirrored or deleted: the
//! things and blocks inside a house, standing on it or fixed to its walls, and not the neighbour's barrel
//! standing on the ground next to it.
//!
//! «Inside» is a point within the plan outline of the selection (the convex hull of its blocks' boxes)
//! that has selected blocks on at least three of its four sides at its own height and a selected floor
//! under it or a roof over it: a room with a door gap still holds its table, while the yard in the crook
//! of an L-shaped house, of a U-shaped one or of a courtyard holds nothing. Walled in but open to the sky
//! and on bare ground is doubtful: it stays, and the outline shows it as staying.

use crate::brushedit::Rigid;
use crate::doc::Ent;

type V3 = [f64; 3];

/// A thing this close to a block of the selection is fixed to it (a lamp on a wall, a decal) unless it
/// stands on the ground or on something not selected.
pub const NEAR: f64 = 8.0;
/// How far a block or a mechanism may stick out of the outline and still go along whole.
pub const BLOCK_PAD: f64 = 16.0;
/// Something standing this far above what is under it does not stand on it.
const STAND: f64 = 4.0;

pub struct Shape {
    hull: Vec<[f64; 2]>,
    boxes: Vec<(V3, V3)>,
    pub lo: V3,
    pub hi: V3,
}

/// Convex hull of plan points, anticlockwise, no repeated or collinear corners.
pub fn hull2(mut pts: Vec<[f64; 2]>) -> Vec<[f64; 2]> {
    pts.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    pts.dedup_by(|a, b| (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9);
    if pts.len() < 3 {
        return pts;
    }
    let cross = |o: [f64; 2], a: [f64; 2], b: [f64; 2]| (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]);
    let mut lower: Vec<[f64; 2]> = Vec::new();
    for p in &pts {
        while lower.len() >= 2 && cross(lower[lower.len() - 2], lower[lower.len() - 1], *p) <= 1e-9 {
            lower.pop();
        }
        lower.push(*p);
    }
    let mut upper: Vec<[f64; 2]> = Vec::new();
    for p in pts.iter().rev() {
        while upper.len() >= 2 && cross(upper[upper.len() - 2], upper[upper.len() - 1], *p) <= 1e-9 {
            upper.pop();
        }
        upper.push(*p);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

/// Whether a plan point lies in an anticlockwise convex polygon grown by `pad`.
pub fn in_hull(h: &[[f64; 2]], p: [f64; 2], pad: f64) -> bool {
    if h.len() < 3 {
        return false;
    }
    (0..h.len()).all(|i| {
        let (a, b) = (h[i], h[(i + 1) % h.len()]);
        let e = [b[0] - a[0], b[1] - a[1]];
        let len = (e[0] * e[0] + e[1] * e[1]).sqrt().max(1e-9);
        (e[0] * (p[1] - a[1]) - e[1] * (p[0] - a[0])) / len >= -pad
    })
}

fn box_dist(lo: V3, hi: V3, p: V3) -> f64 {
    (0..3).map(|k| (lo[k] - p[k]).max(0.0).max(p[k] - hi[k]).powi(2)).sum::<f64>().sqrt()
}

/// Entry of an axis ray into a box, when it gets there.
fn hits(o: V3, d: V3, lo: V3, hi: V3) -> bool {
    let (mut t0, mut t1) = (0.0f64, f64::MAX);
    for k in 0..3 {
        if d[k].abs() < 1e-12 {
            if o[k] < lo[k] || o[k] > hi[k] {
                return false;
            }
            continue;
        }
        let (a, b) = ((lo[k] - o[k]) / d[k], (hi[k] - o[k]) / d[k]);
        t0 = t0.max(a.min(b));
        t1 = t1.min(a.max(b));
        if t0 > t1 {
            return false;
        }
    }
    true
}

impl Shape {
    /// The selection as the boxes of its blocks.
    pub fn new(boxes: Vec<(V3, V3)>) -> Option<Shape> {
        let first = boxes.first()?;
        let (mut lo, mut hi) = *first;
        for (a, b) in &boxes {
            for k in 0..3 {
                lo[k] = lo[k].min(a[k]);
                hi[k] = hi[k].max(b[k]);
            }
        }
        let pts = boxes.iter().flat_map(|(a, b)| [[a[0], a[1]], [b[0], a[1]], [b[0], b[1]], [a[0], b[1]]]).collect();
        Some(Shape { hull: hull2(pts), boxes, lo, hi })
    }

    /// Selected blocks on at least three of the four plan sides at the point's own height.
    fn enclosed(&self, p: V3) -> bool {
        let dirs = [[1.0, 0.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, -1.0, 0.0]];
        dirs.iter().filter(|d| self.boxes.iter().any(|(a, c)| p[2] >= a[2] - 1.0 && p[2] <= c[2] + 1.0 && hits(p, **d, *a, *c))).count() >= 3
    }

    /// A selected block over the point's plan with its top at or under the point (a floor), or its bottom over
    /// it (a roof, a ceiling).
    fn covered(&self, p: V3) -> bool {
        self.boxes.iter().any(|(a, c)| p[0] >= a[0] - 1.0 && p[0] <= c[0] + 1.0 && p[1] >= a[1] - 1.0 && p[1] <= c[1] + 1.0 && (c[2] <= p[2] + 1.0 || a[2] >= p[2] - 1.0))
    }

    fn walled(&self, p: V3) -> bool {
        p[2] >= self.lo[2] - 1.0 && p[2] <= self.hi[2] + NEAR && in_hull(&self.hull, [p[0], p[1]], 1.0) && self.enclosed(p)
    }

    /// Within the outline, between the lowest bottom and a little over the highest top, walled in, under a
    /// roof or over a floor of the selection.
    pub fn inside(&self, p: V3) -> bool {
        self.walled(p) && self.covered(p)
    }

    /// Walled in but with neither floor nor roof of the selection: a yard. It stays where it is.
    pub fn doubtful(&self, p: V3) -> bool {
        self.walled(p) && !self.covered(p)
    }

    /// Standing on the top of one of the blocks: over its plan, at most a little above its top.
    pub fn on_top(&self, p: V3) -> bool {
        self.boxes.iter().any(|(a, c)| p[0] >= a[0] - 1.0 && p[0] <= c[0] + 1.0 && p[1] >= a[1] - 1.0 && p[1] <= c[1] + 1.0 && p[2] >= c[2] - 1.0 && p[2] <= c[2] + NEAR)
    }

    /// Fixed to a block: within reach of it and not under it (the lamp of a cellar under the floor stays).
    pub fn near(&self, p: V3) -> bool {
        self.boxes.iter().any(|(a, c)| p[2] >= a[2] - 1.0 && box_dist(*a, *c, p) <= NEAR)
    }

    /// A point thing goes along: inside, on top, or fixed to a block and not standing on something else.
    /// `under`: the height of whatever not selected is under the point, when there is something.
    pub fn takes_point(&self, p: V3, under: Option<f64>) -> bool {
        if self.inside(p) || self.on_top(p) {
            return true;
        }
        self.near(p) && under.is_none_or(|z| (p[2] - z).abs() > STAND)
    }

    /// A block or a mechanism goes along whole when its middle is inside or on top and all of it lies within
    /// the outline grown by [`BLOCK_PAD`]: one half out of the house stays where it is.
    pub fn takes_box(&self, lo: V3, hi: V3) -> bool {
        let c = [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0, (lo[2] + hi[2]) / 2.0];
        let all_in = [[lo[0], lo[1]], [hi[0], lo[1]], [hi[0], hi[1]], [lo[0], hi[1]]].iter().all(|q| in_hull(&self.hull, *q, BLOCK_PAD));
        let z_in = lo[2] >= self.lo[2] - BLOCK_PAD && hi[2] <= self.hi[2] + BLOCK_PAD;
        all_in && z_in && (self.inside(c) || self.on_top([c[0], c[1], lo[2]]))
    }
}

fn parse3(s: &str) -> Option<V3> {
    let v: Vec<f64> = s.split_whitespace().filter_map(|t| t.parse().ok()).collect();
    (v.len() >= 3).then(|| [v[0], v[1], v[2]])
}

fn fmt3(v: V3, nd: usize) -> String {
    v.iter().map(|x| crate::brushedit::fmt(*x, nd)).collect::<Vec<_>>().join(" ")
}

/// Overlays carry their place and their basis in keys of their own; the face list goes by side ids.
pub fn is_overlay(e: &Ent) -> bool {
    e.class().eq_ignore_ascii_case("info_overlay")
}

/// An overlay moved with the faces it lies on: origin, basis origin and the three basis directions.
pub fn move_overlay(e: &mut Ent, m: &Rigid) {
    for k in ["origin", "BasisOrigin"] {
        if let Some(p) = e.get(k).and_then(parse3) {
            e.set(k, fmt3(m.point(p), 3));
        }
    }
    let mirror = m.mirrors();
    for k in ["BasisNormal", "BasisU", "BasisV"] {
        if let Some(d) = e.get(k).and_then(parse3) {
            let mut n = m.dir(d);
            // a mirror turns the frame left-handed: the U direction flips back so the picture faces out
            if mirror && k == "BasisU" {
                n = n.map(|x| -x);
            }
            e.set(k, fmt3(n, 6));
        }
    }
    if mirror {
        // with U turned round the corners' U changes sign to stay where the mirror puts them; their order
        // turns round with it, so the picture's U range swaps ends: a mirror image of the picture
        let uv: Vec<Option<V3>> = (0..4).map(|i| e.get(&format!("uv{i}")).and_then(parse3)).collect();
        if uv.iter().all(Option::is_some) {
            for (i, q) in uv.iter().rev().enumerate() {
                let q = q.unwrap();
                e.set(&format!("uv{i}"), fmt3([-q[0], q[1], q[2]], 3));
            }
        }
        if let (Some(a), Some(b)) = (e.get("StartU").map(str::to_string), e.get("EndU").map(str::to_string)) {
            e.set("StartU", b);
            e.set("EndU", a);
        }
    }
}

/// Side ids an overlay lies on.
pub fn overlay_sides(e: &Ent) -> Vec<u64> {
    e.get("sides").map(|s| s.split_whitespace().filter_map(|t| t.parse().ok()).collect()).unwrap_or_default()
}

/// The overlay's faces renamed by `map` (old side id → new); faces not in it are dropped. False when none is left.
pub fn remap_overlay(e: &mut Ent, map: &std::collections::HashMap<u64, u64>) -> bool {
    let now: Vec<String> = overlay_sides(e).iter().filter_map(|s| map.get(s)).map(|s| s.to_string()).collect();
    if now.is_empty() {
        return false;
    }
    e.set("sides", now.join(" "));
    true
}

/// Side ids of a brush text, in order.
pub fn side_ids(text: &str) -> Vec<u64> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut in_side = false;
    let mut pending = false;
    for line in text.lines() {
        let t = line.trim();
        if t == "{" {
            depth += 1;
            if pending && depth == 2 {
                in_side = true;
            }
            pending = false;
            continue;
        }
        if t == "}" {
            if depth == 2 {
                in_side = false;
            }
            depth -= 1;
            continue;
        }
        pending = depth == 1 && t == "side";
        if in_side && depth == 2 {
            if let Some((_, "id", v, _)) = crate::brushedit::kv_parts(line) {
                if let Ok(n) = v.parse() {
                    out.push(n);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A room 256 × 192 of four 16-thick walls 128 high on z 0, with a door gap of 64 in its south wall.
    fn room() -> Shape {
        Shape::new(vec![
            ([0.0, 0.0, 0.0], [96.0, 16.0, 128.0]),
            ([160.0, 0.0, 0.0], [256.0, 16.0, 128.0]),
            ([0.0, 176.0, 0.0], [256.0, 192.0, 128.0]),
            ([0.0, 0.0, 0.0], [16.0, 192.0, 128.0]),
            ([240.0, 0.0, 0.0], [256.0, 192.0, 128.0]),
            ([0.0, 0.0, -16.0], [256.0, 192.0, 0.0]),
        ])
        .unwrap()
    }

    #[test]
    fn a_room_holds_its_table_and_lamp_but_not_the_barrel_outside() {
        let r = room();
        assert!(r.takes_point([128.0, 96.0, 0.0], Some(0.0)), "table on the floor");
        assert!(r.takes_point([128.0, 96.0, 120.0], None), "lamp under the ceiling");
        assert!(r.takes_point([128.0, 8.0, 0.0], Some(0.0)), "in the door gap");
        assert!(!r.takes_point([128.0, -40.0, 0.0], Some(0.0)), "barrel in front of the door");
        assert!(!r.takes_point([-14.0, 96.0, 0.0], Some(0.0)), "a bottle on the ground touching the wall outside");
        assert!(r.takes_point([-4.0, 96.0, 80.0], Some(0.0)), "a lantern hung on the outer wall");
        assert!(r.takes_point([128.0, 184.0, 132.0], None), "on the wall top");
        assert!(!r.takes_point([128.0, 96.0, 300.0], None), "high above");
    }

    #[test]
    fn the_crook_of_an_l_holds_nothing() {
        // two wings: 0..256 × 0..96 and 0..96 × 0..256
        let l = Shape::new(vec![
            ([0.0, 0.0, 0.0], [256.0, 16.0, 128.0]),
            ([240.0, 0.0, 0.0], [256.0, 96.0, 128.0]),
            ([96.0, 80.0, 0.0], [256.0, 96.0, 128.0]),
            ([80.0, 80.0, 0.0], [96.0, 256.0, 128.0]),
            ([0.0, 240.0, 0.0], [96.0, 256.0, 128.0]),
            ([0.0, 0.0, 0.0], [16.0, 256.0, 128.0]),
            ([0.0, 0.0, -16.0], [256.0, 96.0, 0.0]),
            ([0.0, 96.0, -16.0], [96.0, 256.0, 0.0]),
        ])
        .unwrap();
        assert!(!l.takes_point([180.0, 180.0, 0.0], Some(0.0)), "the yard in the crook");
        assert!(l.takes_point([48.0, 48.0, 0.0], Some(0.0)), "the corner room");
    }

    #[test]
    fn a_yard_walled_round_stays_and_a_cellar_lamp_too() {
        // a U: three wings with floors round a yard open to the south
        let mut u = vec![
            ([0.0, 0.0, 0.0], [16.0, 256.0, 128.0]),
            ([0.0, 240.0, 0.0], [256.0, 256.0, 128.0]),
            ([240.0, 0.0, 0.0], [256.0, 256.0, 128.0]),
            ([0.0, 0.0, -16.0], [80.0, 256.0, 0.0]),
            ([176.0, 0.0, -16.0], [256.0, 256.0, 0.0]),
            ([0.0, 176.0, -16.0], [256.0, 256.0, 0.0]),
        ];
        let s = Shape::new(u.clone()).unwrap();
        assert!(!s.takes_point([128.0, 96.0, 0.0], Some(0.0)), "a barrel in the yard of a U");
        assert!(s.doubtful([128.0, 96.0, 0.0]), "shown as staying");
        assert!(s.takes_point([40.0, 128.0, 0.0], Some(0.0)), "a table in a wing");
        // closed into a courtyard
        u.push(([0.0, 0.0, 0.0], [256.0, 16.0, 128.0]));
        let s = Shape::new(u).unwrap();
        assert!(!s.takes_point([128.0, 96.0, 0.0], Some(0.0)), "a barrel in a courtyard");
        // a floor slab over a cellar: its ceiling lamp hangs 6 under the slab
        let f = Shape::new(vec![([0.0, 0.0, 0.0], [256.0, 256.0, 16.0])]).unwrap();
        assert!(!f.takes_point([128.0, 128.0, -6.0], None), "the cellar lamp");
        assert!(f.takes_point([128.0, 128.0, 16.0], None), "a chair on the floor");
    }

    #[test]
    fn a_mirrored_overlay_keeps_its_corners_on_the_face() {
        let mut e = Ent { kv: vec![("classname".into(), "info_overlay".into()), ("origin".into(), "0 0 64".into()), ("BasisOrigin".into(), "0 0 64".into()), ("BasisNormal".into(), "1 0 0".into()), ("BasisU".into(), "0 1 0".into()), ("BasisV".into(), "0 0 1".into()), ("StartU".into(), "0".into()), ("EndU".into(), "1".into()), ("uv0".into(), "128 -32 0".into()), ("uv1".into(), "128 32 0".into()), ("uv2".into(), "192 32 0".into()), ("uv3".into(), "192 -32 0".into())], subs: String::new() };
        let corner = |e: &Ent, i: usize| {
            let (o, u, v, q) = (parse3(e.get("BasisOrigin").unwrap()).unwrap(), parse3(e.get("BasisU").unwrap()).unwrap(), parse3(e.get("BasisV").unwrap()).unwrap(), parse3(e.get(&format!("uv{i}")).unwrap()).unwrap());
            [0, 1, 2].map(|k| o[k] + u[k] * q[0] + v[k] * q[1])
        };
        let before: Vec<V3> = (0..4).map(|i| corner(&e, i)).collect();
        // across the plane y = 0
        let m = Rigid { r: [[1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.0, 0.0, 1.0]], t: [0.0; 3], lock: true };
        move_overlay(&mut e, &m);
        let mut after: Vec<V3> = (0..4).map(|i| corner(&e, i)).collect();
        let mut want: Vec<V3> = before.iter().map(|p| [p[0], -p[1], p[2]]).collect();
        let key = |p: &V3| (p[0] as i64, p[1] as i64, p[2] as i64);
        after.sort_by_key(key);
        want.sort_by_key(key);
        assert_eq!(after, want, "the corners are the mirror of the old ones");
        assert_eq!((e.get("StartU"), e.get("EndU")), (Some("1"), Some("0")));
    }

    #[test]
    fn blocks_go_whole_or_stay() {
        let r = room();
        assert!(r.takes_box([100.0, 80.0, 0.0], [160.0, 120.0, 32.0]), "a table of blocks");
        assert!(r.takes_box([96.0, 0.0, 0.0], [160.0, 16.0, 112.0]), "the door in its gap");
        assert!(!r.takes_box([100.0, -200.0, 0.0], [160.0, 120.0, 32.0]), "a long beam half out");
        assert!(!r.takes_box([300.0, 80.0, 0.0], [330.0, 120.0, 32.0]), "a crate outside");
    }

    #[test]
    fn overlays_turn_with_their_face_and_keep_only_copied_faces() {
        let mut e = Ent { kv: vec![("classname".into(), "info_overlay".into()), ("origin".into(), "10 0 64".into()), ("BasisOrigin".into(), "10 0 64".into()), ("BasisNormal".into(), "1 0 0".into()), ("BasisU".into(), "0 1 0".into()), ("BasisV".into(), "0 0 1".into()), ("sides".into(), "5 6".into())], subs: String::new() };
        move_overlay(&mut e, &Rigid::rot_z(90.0, [0.0; 3]));
        assert_eq!(e.get("origin"), Some("0 10 64"));
        assert_eq!(e.get("BasisNormal"), Some("0 1 0"));
        assert_eq!(e.get("BasisU"), Some("-1 0 0"));
        let map = [(6u64, 60u64)].into_iter().collect();
        assert!(remap_overlay(&mut e, &map));
        assert_eq!(e.get("sides"), Some("60"));
        assert!(!remap_overlay(&mut e, &std::collections::HashMap::new()));
    }

    #[test]
    fn side_ids_in_order() {
        let t = "\tsolid\n\t{\n\t\t\"id\" \"7\"\n\t\tside\n\t\t{\n\t\t\t\"id\" \"8\"\n\t\t}\n\t\tside\n\t\t{\n\t\t\t\"id\" \"9\"\n\t\t}\n\t}\n";
        assert_eq!(side_ids(t), vec![8, 9]);
    }
}
