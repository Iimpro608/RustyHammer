//! Slits a plate (a floor, a ceiling, a roof slab) leaves against the block it should meet: a top a few units
//! under the plate, or a wall face a few units off its edge. vbsp keeps such a slit, and vrad lets sky light
//! through it: inside a closed room it shows as a bright line along the joint.

/// A slit wider than this is meant (a vent, a step); narrower than `MIN` is a touch.
pub const MAX: f64 = 16.0;
const MIN: f64 = 0.05;
/// A plate: at most this thick, at least `PLATE_W` across both ways.
const PLATE_T: f64 = 48.0;
const PLATE_W: f64 = 48.0;
/// The two faces must face each other over at least this much along the slit. Across it they may only meet
/// edge to edge: a ceiling cut to the walls' inner faces and set a little high leaves its slit at that edge.
const ALONG: f64 = 16.0;
/// Spatial buckets, units.
const CELL: f64 = 512.0;

/// A block as the finder sees it: its box and whether it has a flat face on each side of the box
/// (−x +x −y +y −z +z). A wedge has no flat face where its slope is.
#[derive(Clone, Debug)]
pub struct Block {
    pub id: u64,
    pub lo: [f64; 3],
    pub hi: [f64; 3],
    pub flat: [bool; 6],
}

impl Block {
    /// From a brush's outward planes.
    pub fn of(id: u64, lo: [f64; 3], hi: [f64; 3], planes: &[([f64; 3], f64)]) -> Block {
        let mut flat = [false; 6];
        for (k, f) in flat.iter_mut().enumerate() {
            let (a, s) = (k / 2, if k % 2 == 0 { -1.0 } else { 1.0 });
            let want = if s < 0.0 { -lo[a] } else { hi[a] };
            *f = planes.iter().any(|(n, d)| (n[a] * s - 1.0).abs() < 1e-6 && (d - want).abs() < 0.01);
        }
        Block { id, lo, hi, flat }
    }

    fn plate(&self) -> bool {
        let t = self.hi[2] - self.lo[2];
        t > 0.5 && t <= PLATE_T && self.hi[0] - self.lo[0] >= PLATE_W && self.hi[1] - self.lo[1] >= PLATE_W
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Gap {
    pub plate: u64,
    pub other: u64,
    /// The plate's side that faces the slit: 0..5 as in `Block::flat`.
    pub side: usize,
    pub width: f64,
    /// Middle of the slit.
    pub at: [f64; 3],
}

impl Gap {
    /// Outward normal of the plate's side.
    pub fn normal(&self) -> [f64; 3] {
        let mut n = [0.0; 3];
        n[self.side / 2] = if self.side % 2 == 0 { -1.0 } else { 1.0 };
        n
    }
}

fn overlap(a0: f64, a1: f64, b0: f64, b1: f64) -> (f64, f64) {
    (a0.max(b0), a1.min(b1))
}

/// The slit between plate `p` and block `o` on the plate's side `side`, if they face each other across one.
fn slit(p: &Block, o: &Block, side: usize) -> Option<Gap> {
    let a = side / 2;
    let out = side % 2 == 1;
    // the other block's face toward the plate
    let o_side = if out { a * 2 } else { a * 2 + 1 };
    if !p.flat[side] || !o.flat[o_side] {
        return None;
    }
    let w = if out { o.lo[a] - p.hi[a] } else { p.lo[a] - o.hi[a] };
    if !(MIN..=MAX).contains(&w) {
        return None;
    }
    let (b, c) = ((a + 1) % 3, (a + 2) % 3);
    let (b0, b1) = overlap(p.lo[b], p.hi[b], o.lo[b], o.hi[b]);
    let (c0, c1) = overlap(p.lo[c], p.hi[c], o.lo[c], o.hi[c]);
    let (lb, lc) = (b1 - b0, c1 - c0);
    if lb.min(lc) < -MIN || lb.max(lc) < ALONG {
        return None;
    }
    // Edge to edge counts only for a plate lying at or over the other block's top (a ceiling set a little high):
    // a floor whose edge meets a wall's foot leaves its slit down toward the ground, not into the room.
    if lb.min(lc) < MIN {
        let ceiling = if a == 2 { side == 4 } else { (if lb < lc { b } else { c }) == 2 && p.lo[2] >= o.hi[2] - MIN };
        if !ceiling {
            return None;
        }
    }
    let mut at = [0.0; 3];
    at[a] = if out { p.hi[a] + w / 2.0 } else { p.lo[a] - w / 2.0 };
    at[b] = (b0 + b1) / 2.0;
    at[c] = (c0 + c1) / 2.0;
    Some(Gap { plate: p.id, other: o.id, side, width: (w * 1000.0).round() / 1000.0, at })
}

/// Whether a third block fills the slit across its whole width and length, as a trim strip or a beam does.
fn sealed<'a>(g: &Gap, p: &Block, o: &Block, others: impl Iterator<Item = &'a Block>) -> bool {
    let a = g.side / 2;
    let (s0, s1) = if g.side % 2 == 1 { (p.hi[a], o.lo[a]) } else { (o.hi[a], p.lo[a]) };
    let mut lo = [0.0; 3];
    let mut hi = [0.0; 3];
    for k in 0..3 {
        if k == a {
            (lo[k], hi[k]) = (s0, s1);
        } else {
            let (x0, x1) = overlap(p.lo[k], p.hi[k], o.lo[k], o.hi[k]);
            (lo[k], hi[k]) = (x0.min(x1), x0.max(x1));
        }
    }
    others.filter(|q| q.id != p.id && q.id != o.id).any(|q| (0..3).all(|k| q.lo[k] <= lo[k] + MIN && q.hi[k] >= hi[k] - MIN))
}

/// Every slit between a plate and a block next to it, one per plate side and block, narrowest first per plate.
/// A side that already touches some block along the same stretch still counts: the slit is where it is not.
pub fn find(blocks: &[Block]) -> Vec<Gap> {
    use std::collections::{HashMap, HashSet};
    let cell = |v: f64| (v / CELL).floor() as i64;
    let mut grid: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (i, b) in blocks.iter().enumerate() {
        // a block the size of the map is a sky wall or the ground's floor, never a joint
        if b.hi[0] - b.lo[0] > 16.0 * CELL || b.hi[1] - b.lo[1] > 16.0 * CELL {
            continue;
        }
        for x in cell(b.lo[0] - MAX)..=cell(b.hi[0] + MAX) {
            for y in cell(b.lo[1] - MAX)..=cell(b.hi[1] + MAX) {
                grid.entry((x, y)).or_default().push(i);
            }
        }
    }
    let mut out = Vec::new();
    let mut seen: HashSet<(usize, usize)> = HashSet::new();
    for list in grid.values() {
        for &i in list {
            if !blocks[i].plate() {
                continue;
            }
            for &j in list {
                if i == j || !seen.insert((i, j)) {
                    continue;
                }
                for side in 0..6 {
                    // over or under another plate is a layer (a floor on its base), not a joint against a wall
                    if side >= 4 && blocks[j].plate() {
                        continue;
                    }
                    if let Some(g) = slit(&blocks[i], &blocks[j], side) {
                        if !sealed(&g, &blocks[i], &blocks[j], blocks.iter()) {
                            out.push(g);
                        }
                    }
                }
            }
        }
    }
    out.sort_by(|a, b| a.plate.cmp(&b.plate).then(a.side.cmp(&b.side)).then(a.width.total_cmp(&b.width)).then(a.other.cmp(&b.other)));
    out
}

static CACHE: std::sync::Mutex<Option<((u64, u64), Vec<Gap>)>> = std::sync::Mutex::new(None);

/// The slits of the open map, worked out once per map state. Tool-only brushes (clips, nodraw, sky) are left out:
/// light goes through them anyway.
pub fn current(world: &bevy::prelude::World) -> Vec<Gap> {
    let (Some(ed), Some(b)) = (world.get_resource::<crate::editor::Editor>(), world.get_resource::<crate::brushes::Brushes>()) else { return Vec::new() };
    let key = (ed.doc.epoch, ed.revision);
    let mut c = CACHE.lock().unwrap();
    if let Some((k, g)) = c.as_ref() {
        if *k == key {
            return g.clone();
        }
    }
    let blocks: Vec<Block> = b.info.iter().filter(|(_, i)| !i.geo.tools && !i.geo.disp && !i.geo.trigger && !i.geo.clip && !i.geo.water).map(|(id, i)| Block::of(*id, i.geo.lo, i.geo.hi, &i.geo.planes)).collect();
    let g = find(&blocks);
    *c = Some((key, g.clone()));
    g
}

/// The plate's widest slit, the one «Прижать» closes first.
pub fn widest(gaps: &[Gap], plate: u64) -> Option<&Gap> {
    gaps.iter().filter(|g| g.plate == plate).max_by(|a, b| a.width.total_cmp(&b.width))
}

/// How far each side of `plate` must move out to close all its slits: the widest one per side.
pub fn closing(gaps: &[Gap], plate: u64) -> Vec<(usize, f64)> {
    let mut by: Vec<(usize, f64)> = Vec::new();
    for g in gaps.iter().filter(|g| g.plate == plate) {
        match by.iter_mut().find(|x| x.0 == g.side) {
            Some(x) => x.1 = x.1.max(g.width),
            None => by.push((g.side, g.width)),
        }
    }
    by
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube(id: u64, lo: [f64; 3], hi: [f64; 3]) -> Block {
        Block { id, lo, hi, flat: [true; 6] }
    }

    #[test]
    fn a_ceiling_two_units_over_a_wall_is_a_slit() {
        let wall = cube(1, [0.0, 0.0, 0.0], [8.0, 256.0, 128.0]);
        let ceil = cube(2, [0.0, 0.0, 130.0], [256.0, 256.0, 138.0]);
        let g = find(&[wall, ceil]);
        assert_eq!(g.len(), 1);
        assert_eq!((g[0].plate, g[0].other, g[0].side, g[0].width), (2, 1, 4, 2.0));
        assert_eq!(g[0].normal(), [0.0, 0.0, -1.0]);
        assert_eq!(closing(&g, 2), vec![(4, 2.0)]);
    }

    #[test]
    fn a_ceiling_on_the_walls_or_far_above_them_is_not() {
        let wall = cube(1, [0.0, 0.0, 0.0], [8.0, 256.0, 128.0]);
        assert!(find(&[wall.clone(), cube(2, [0.0, 0.0, 128.0], [256.0, 256.0, 136.0])]).is_empty());
        assert!(find(&[wall.clone(), cube(2, [0.0, 0.0, 120.0], [256.0, 256.0, 128.0])]).is_empty());
        assert!(find(&[wall, cube(2, [0.0, 0.0, 200.0], [256.0, 256.0, 208.0])]).is_empty());
    }

    #[test]
    fn a_floor_short_of_the_wall_face_is_a_slit() {
        let wall = cube(1, [256.0, 0.0, -16.0], [264.0, 256.0, 128.0]);
        let floor = cube(2, [8.0, 8.0, -12.0], [252.0, 248.0, 4.0]);
        let g = find(&[wall, floor]);
        assert_eq!(g.len(), 1);
        assert_eq!((g[0].side, g[0].width), (1, 4.0));
        assert_eq!(g[0].at, [254.0, 128.0, -4.0]);
    }

    #[test]
    fn a_ceiling_cut_to_the_inner_faces_and_set_high_is_a_slit_at_the_edge() {
        let wall = cube(1, [0.0, 0.0, 0.0], [8.0, 256.0, 128.0]);
        let ceil = cube(2, [8.0, 0.0, 131.0], [256.0, 256.0, 139.0]);
        let g = find(&[wall, ceil]);
        assert_eq!(g.len(), 1);
        assert_eq!((g[0].side, g[0].width), (4, 3.0));
        assert_eq!(g[0].at, [8.0, 128.0, 129.5]);
    }

    #[test]
    fn a_floor_edge_at_a_wall_foot_or_a_filled_slit_is_not() {
        // the floor's top level with the wall's foot, 4 units off its face: the slit leads down, not in
        let wall = cube(1, [256.0, 0.0, 0.0], [264.0, 256.0, 128.0]);
        assert!(find(&[wall.clone(), cube(2, [8.0, 8.0, -8.0], [252.0, 248.0, 0.0])]).is_empty());
        // a ceiling 2 units over the wall with a strip filling the joint
        let wall = cube(1, [0.0, 0.0, 0.0], [8.0, 256.0, 128.0]);
        let ceil = cube(2, [0.0, 0.0, 130.0], [256.0, 256.0, 138.0]);
        let strip = cube(3, [-2.0, 0.0, 127.0], [10.0, 256.0, 131.0]);
        assert!(find(&[wall.clone(), ceil.clone(), strip]).is_empty());
        let short = cube(3, [-2.0, 0.0, 127.0], [10.0, 128.0, 131.0]);
        assert_eq!(find(&[wall, ceil, short]).len(), 1);
    }

    #[test]
    fn two_walls_or_a_slope_are_not_plates_or_faces() {
        let a = cube(1, [0.0, 0.0, 0.0], [8.0, 256.0, 128.0]);
        let b = cube(2, [12.0, 0.0, 0.0], [20.0, 256.0, 128.0]);
        assert!(find(&[a.clone(), b]).is_empty());
        let mut roof = cube(3, [0.0, 0.0, 130.0], [256.0, 256.0, 160.0]);
        roof.flat[4] = false;
        assert!(find(&[a, roof]).is_empty());
    }

    #[test]
    fn a_plate_reads_its_flat_sides_from_planes() {
        let planes = [([-1.0, 0.0, 0.0], 0.0), ([1.0, 0.0, 0.0], 64.0), ([0.0, -1.0, 0.0], 0.0), ([0.0, 1.0, 0.0], 64.0), ([0.0, 0.0, -1.0], -10.0), ([0.0, 0.0, 1.0], 18.0)];
        let b = Block::of(7, [0.0, 0.0, 10.0], [64.0, 64.0, 18.0], &planes);
        assert_eq!(b.flat, [true; 6]);
        let tilted = [([0.0, 0.0, 1.0], 18.0), ([0.0, 0.0, -1.0], -10.0)];
        assert_eq!(Block::of(7, [0.0, 0.0, 10.0], [64.0, 64.0, 18.0], &tilted).flat, [false, false, false, false, true, true]);
    }
}
