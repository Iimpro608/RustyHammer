//! Outlines of the map's blocks for the flat views, worked out once per block and shape and kept until the
//! block changes. A frame works out only so many new ones; the rest are drawn as boxes until their turn.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use super::geom::{Axis, Flat, flatten, solid_edges};

/// New outlines per frame: opening a big map at a wide zoom must not stall a frame.
const PER_FRAME: usize = 1500;

struct Entry {
    key: u64,
    /// Map and brushes revision the key was last checked at, and the box then: unchanged, the planes are not hashed again.
    seen: (u64, u64),
    lo: [f64; 3],
    hi: [f64; 3],
    flat: [Arc<Flat>; 3],
}

#[derive(Default)]
pub struct Edges {
    map: HashMap<u64, Entry>,
    budget: usize,
    /// Brushes revision the entries were last pruned at.
    pruned: u64,
    now: (u64, u64),
    /// More were wanted this frame than it could work out.
    pub behind: bool,
}

fn key_of(planes: &[([f64; 3], f64)], lo: [f64; 3], hi: [f64; 3]) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for (n, d) in planes {
        for v in n.iter().chain(std::iter::once(d)) {
            v.to_bits().hash(&mut h);
        }
    }
    for v in lo.iter().chain(hi.iter()) {
        v.to_bits().hash(&mut h);
    }
    h.finish()
}

impl Edges {
    /// Called once per frame before the views draw.
    pub fn frame(&mut self, b: Option<&crate::brushes::Brushes>, epoch: u64) {
        self.budget = PER_FRAME;
        self.behind = false;
        self.now = (epoch, b.map_or(0, |b| b.rev));
        if let Some(b) = b {
            if b.rev != self.pruned {
                self.pruned = b.rev;
                if self.map.len() > b.info.len() + 256 {
                    self.map.retain(|id, _| b.info.contains_key(id));
                }
            }
        }
    }

    /// The outline of brush `id` as `a` sees it; None while it waits for its turn.
    pub fn get(&mut self, b: &crate::brushes::Brushes, id: u64, a: Axis) -> Option<Arc<Flat>> {
        let i = b.info.get(&id)?;
        let g = &i.geo;
        let now = self.now;
        if let Some(e) = self.map.get(&id).filter(|e| e.seen == now && e.lo == g.lo && e.hi == g.hi) {
            return Some(e.flat[a.index()].clone());
        }
        let key = key_of(&g.planes, g.lo, g.hi);
        if let Some(e) = self.map.get_mut(&id).filter(|e| e.key == key) {
            e.seen = now;
            return Some(e.flat[a.index()].clone());
        }
        if self.budget == 0 {
            self.behind = true;
            return None;
        }
        self.budget -= 1;
        let edges = solid_edges(&g.planes, g.lo, g.hi);
        let flat = Axis::ALL.map(|x| Arc::new(flatten(x, &edges)));
        let out = flat[a.index()].clone();
        self.map.insert(id, Entry { key, seen: now, lo: g.lo, hi: g.hi, flat });
        Some(out)
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }
}
