//! Squares of ground and their two textures. A square shows two textures at most, so where its neighbour shows
//! another one the paint stops in a straight line along their border. Stitching brings such a border to one
//! texture both squares have, taking a square's unused second place for it when it has one. Also the card's
//! direct changes of one square: another texture in one of its two places, the two swapped, or one kept.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use bevy::prelude::*;

use crate::brush::V3;
use crate::paint::{Pair, SHOWS};
use crate::terrain::{Links, Patch, Terrain};
use crate::ui::UiState;

/// What a square can show: the two textures of its blend, or the one of a plain material.
#[derive(Clone, Debug, PartialEq)]
pub enum Look {
    Blend(String, String),
    Plain(String),
}

impl Look {
    pub fn of(pairs: &[Pair], mat: &str, lone: impl FnOnce(&str) -> Option<String>) -> Option<Look> {
        match crate::paint::pair_of(pairs, mat) {
            Some(q) => Some(Look::Blend(q.a.clone(), q.b.clone())),
            None => lone(mat).map(Look::Plain),
        }
    }

    fn texs(&self) -> Vec<&str> {
        match self {
            Look::Blend(a, b) => vec![a.as_str(), b.as_str()],
            Look::Plain(u) => vec![u.as_str()],
        }
    }

    fn has(&self, t: &str) -> bool {
        self.texs().contains(&t)
    }

    /// How much of `t` shows at blend alpha `a`, 0..1.
    fn weight(&self, t: &str, a: f64) -> f64 {
        match self {
            Look::Blend(x, _) if x == t => 1.0 - a / 255.0,
            Look::Blend(_, y) if y == t => a / 255.0,
            Look::Plain(u) if u == t => 1.0,
            _ => 0.0,
        }
    }

    /// The alpha that shows only `t`; None on a plain material, whose alpha shows nothing.
    fn end(&self, t: &str) -> Option<f64> {
        match self {
            Look::Blend(a, _) if a == t => Some(0.0),
            Look::Blend(_, b) if b == t => Some(255.0),
            _ => None,
        }
    }

    /// The texture showing alone at alpha `a`, if one does.
    fn pure(&self, a: f64) -> Option<&str> {
        match self {
            Look::Blend(x, _) if a <= SHOWS => Some(x.as_str()),
            Look::Blend(_, y) if a >= 255.0 - SHOWS => Some(y.as_str()),
            Look::Blend(..) => None,
            Look::Plain(u) => Some(u.as_str()),
        }
    }

    /// The textures that show anywhere on a square with these alphas.
    fn shown(&self, alpha: &[f64]) -> Vec<&str> {
        match self {
            Look::Blend(a, b) => {
                let mut out = Vec::new();
                if alpha.iter().any(|&x| x < 255.0 - SHOWS) {
                    out.push(a.as_str());
                }
                if alpha.iter().any(|&x| x > SHOWS) {
                    out.push(b.as_str());
                }
                out
            }
            Look::Plain(u) => vec![u.as_str()],
        }
    }

    /// Both squares blend the same two textures (in either order): their alphas are welded, not stitched.
    fn same(&self, o: &Look) -> bool {
        match (self, o) {
            (Look::Blend(a, b), Look::Blend(c, d)) => (a == c && b == d) || (a == d && b == c),
            (Look::Plain(u), Look::Plain(v)) => u == v,
            _ => false,
        }
    }
}

/// Alpha `a` of a square of look `from` as a square of the same two textures in look `to` writes it.
fn turned(from: &Look, to: &Look, a: f64) -> f64 {
    match (from, to) {
        (Look::Blend(x, _), Look::Blend(y, _)) if x != y => 255.0 - a,
        _ => a,
    }
}

fn find_pair<'a>(pairs: &'a [Pair], x: &str, y: &str) -> Option<&'a Pair> {
    pairs.iter().find(|q| (q.a == x && q.b == y) || (q.a == y && q.b == x))
}

/// The square's material and alphas after taking blend `q`, with texture `keep` staying where it shows.
fn take_blend(look: &Look, alpha: &[f64], keep: &str, q: &Pair) -> (String, Vec<f64>) {
    let first = q.a == keep;
    let al = match look {
        // turned over when the kept texture changes from first to second or back
        Look::Blend(x, _) => alpha.iter().map(|&a| if (x == keep) == first { a } else { 255.0 - a }).collect(),
        Look::Plain(_) => vec![if first { 0.0 } else { 255.0 }; alpha.len()],
    };
    (q.mat.clone(), al)
}

/// What one stitching pass did.
#[derive(Default, Debug)]
pub struct Outcome {
    pub touched: BTreeSet<usize>,
    /// Blends a square would take that the map does not have yet: (texture kept, texture added, the square's
    /// plain material when it has no blend).
    pub missing: BTreeSet<(String, String, Option<String>)>,
    /// Border pieces left with a seam: three textures meet there.
    pub open: Vec<[V3; 2]>,
}

/// Stitches the borders of the squares in `scope` with their neighbours. `looks` per patch (None: not ground
/// this works on), changed here when a square takes another blend. `focus`: the squares the brush went over,
/// changed first when either side could be. `width`: how far into a square the border's texture fades.
/// `no_make`: blends (kept, added) that cannot be made, so are not counted on.
#[allow(clippy::too_many_arguments)]
pub fn stitch(
    patches: &mut [Patch],
    links: &Links,
    looks: &mut [Option<Look>],
    pairs: &[Pair],
    scope: &BTreeSet<usize>,
    focus: &BTreeSet<usize>,
    width: f64,
    no_make: &BTreeSet<(String, String)>,
) -> Outcome {
    let mut out = Outcome::default();
    let ground = |pi: u32| looks.get(pi as usize).is_some_and(|l| l.is_some());
    let groups: Vec<Vec<(usize, usize)>> = links
        .groups
        .iter()
        .filter(|g| g.iter().any(|r| scope.contains(&(r.0 as usize))))
        .map(|g| g.iter().filter(|r| ground(r.0)).map(|r| (r.0 as usize, r.1 as usize)).collect::<Vec<_>>())
        .filter(|g| g.len() > 1)
        .collect();
    // border vertex pairs of each two squares that meet
    let mut edges: BTreeMap<(usize, usize), Vec<(usize, usize)>> = BTreeMap::new();
    for g in &groups {
        for x in g {
            for y in g {
                if x.0 < y.0 {
                    edges.entry((x.0, y.0)).or_default().push((x.1, y.1));
                }
            }
        }
    }
    let agree = |looks: &[Option<Look>], patches: &[Patch], (p, k): (usize, usize), (q, j): (usize, usize)| -> bool {
        let (Some(lp), Some(lq)) = (&looks[p], &looks[q]) else { return true };
        if lp.same(lq) {
            return true;
        }
        let a = lp.pure(patches[p].alpha.get(k).copied().unwrap_or(0.0));
        a.is_some() && a == lq.pure(patches[q].alpha.get(j).copied().unwrap_or(0.0))
    };
    // the texture a square shows most along a border
    let most = |looks: &[Option<Look>], patches: &[Patch], p: usize, ks: &mut dyn Iterator<Item = usize>| -> Option<String> {
        let l = looks[p].as_ref()?;
        let mut sum: Vec<(String, f64)> = l.texs().into_iter().map(|t| (t.to_string(), 0.0)).collect();
        for k in ks {
            let a = patches[p].alpha.get(k).copied().unwrap_or(0.0);
            for (t, s) in &mut sum {
                *s += l.weight(t, a);
            }
        }
        sum.into_iter().max_by(|a, b| a.1.total_cmp(&b.1)).map(|x| x.0)
    };
    // a square showing only texture `u` takes the blend of `u` and `want` into its free second place; false when
    // that blend is not there (and is asked for when it can be made)
    let take = |patches: &mut [Patch], looks: &mut [Option<Look>], out: &mut Outcome, s: usize, u: &str, want: &str| -> bool {
        let Some(look) = looks[s].clone() else { return false };
        match find_pair(pairs, u, want) {
            Some(pair) => {
                let (mat, al) = take_blend(&look, &patches[s].alpha, u, pair);
                patches[s].material = mat;
                patches[s].alpha = al;
                looks[s] = Some(Look::Blend(pair.a.clone(), pair.b.clone()));
                out.touched.insert(s);
                true
            }
            None => {
                let plain = matches!(look, Look::Plain(_)).then(|| patches[s].material.clone());
                out.missing.insert((u.to_string(), want.to_string(), plain));
                false
            }
        }
    };
    let can_take = |u: &str, want: &str| find_pair(pairs, u, want).is_some() || !no_make.contains(&(u.to_string(), want.to_string()));
    let free_tex = |looks: &[Option<Look>], patches: &[Patch], s: usize| -> Option<String> {
        let s = looks[s].as_ref()?.shown(&patches[s].alpha);
        (s.len() == 1).then(|| s[0].to_string())
    };
    // squares whose blend this pass has settled, and those of them that took another blend
    let mut taken: BTreeSet<usize> = BTreeSet::new();
    let mut conv: BTreeSet<usize> = BTreeSet::new();
    // corners first, where three or four squares meet: the texture all of them can show with the fewest squares
    // taking another blend, off the brush's path last, the one showing most at the corner first
    for g in groups.iter().filter(|g| g.len() > 2) {
        if g.iter().all(|&r| agree(&*looks, &*patches, g[0], r)) {
            continue;
        }
        let mut cands: Vec<String> = g.iter().flat_map(|r| looks[r.0].as_ref().unwrap().texs()).map(String::from).collect();
        cands.sort();
        cands.dedup();
        let mut best: Option<((usize, usize, i64), Vec<(usize, String)>, String)> = None;
        'cand: for t in cands {
            let mut conv: Vec<(usize, String)> = Vec::new();
            let mut weight = 0.0;
            for &(p, k) in g {
                let l = looks[p].as_ref().unwrap();
                weight += l.weight(&t, patches[p].alpha.get(k).copied().unwrap_or(0.0));
                if l.has(&t) {
                    continue;
                }
                match free_tex(&*looks, &*patches, p) {
                    Some(u) if !taken.contains(&p) && can_take(&u, &t) => conv.push((p, u)),
                    _ => continue 'cand,
                }
            }
            let key = (conv.len(), conv.iter().filter(|(p, _)| !focus.contains(p)).count(), -(weight * 1000.0) as i64);
            if best.as_ref().is_none_or(|b| key < b.0) {
                best = Some((key, conv, t));
            }
        }
        let Some((_, conv_here, t)) = best else { continue };
        for (p, u) in conv_here {
            if take(&mut *patches, &mut *looks, &mut out, p, &u, &t) {
                conv.insert(p);
            }
        }
        taken.extend(g.iter().map(|r| r.0));
    }
    // then the borders of two squares: one whose second place is free takes the texture its neighbour shows most
    // along their border
    let mut order: Vec<((usize, usize), usize)> = edges
        .iter()
        .map(|(e, vs)| (*e, vs.iter().filter(|&&(k, j)| !agree(&*looks, &*patches, (e.0, k), (e.1, j))).count()))
        .filter(|(_, bad)| *bad > 0)
        .collect();
    order.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    for ((p, q), _) in order {
        let vs = &edges[&(p, q)];
        let (Some(xp), Some(xq)) = (most(&*looks, &*patches, p, &mut vs.iter().map(|v| v.0)), most(&*looks, &*patches, q, &mut vs.iter().map(|v| v.1))) else { continue };
        if xp == xq {
            continue;
        }
        let fp = free_tex(&*looks, &*patches, p).filter(|_| !taken.contains(&p));
        let fq = free_tex(&*looks, &*patches, q).filter(|_| !taken.contains(&q));
        let q_first = fp.is_some() && fq.is_some() && focus.contains(&q) && !focus.contains(&p);
        let mut sides: Vec<(usize, String, String)> = Vec::new();
        if let (Some(u), false) = (&fp, q_first) {
            sides.push((p, u.clone(), xq.clone()));
        }
        if let Some(u) = &fq {
            sides.push((q, u.clone(), xp.clone()));
        }
        if let (Some(u), true) = (&fp, q_first) {
            sides.push((p, u.clone(), xq.clone()));
        }
        for (s, u, want) in sides {
            if looks[s].as_ref().is_some_and(|l| l.has(&want)) {
                break;
            }
            if can_take(&u, &want) {
                if take(&mut *patches, &mut *looks, &mut out, s, &u, &want) {
                    taken.insert(s);
                    conv.insert(s);
                }
                break;
            }
        }
    }
    // then every border vertex where the squares disagree goes to the one texture all of them have
    let mut want: HashMap<usize, BTreeMap<usize, f64>> = HashMap::new();
    let mut open: Vec<&Vec<(usize, usize)>> = Vec::new();
    for g in &groups {
        let l0 = looks[g[0].0].as_ref().unwrap();
        if g.iter().all(|r| looks[r.0].as_ref().unwrap().same(l0)) {
            // a square that has just taken its neighbour's blend takes its neighbour's border too; between
            // squares the brush left alone the weld does it
            let kept: Vec<f64> = g
                .iter()
                .filter(|r| !conv.contains(&r.0))
                .filter_map(|&(p, k)| Some(turned(looks[p].as_ref()?, l0, patches[p].alpha.get(k).copied()?)))
                .collect();
            if !kept.is_empty() && kept.len() < g.len() {
                let mean = kept.iter().sum::<f64>() / kept.len() as f64;
                for &(p, k) in g.iter().filter(|r| conv.contains(&r.0)) {
                    let l = looks[p].as_ref().unwrap();
                    want.entry(p).or_default().insert(k, turned(l0, l, mean));
                }
            }
            continue;
        }
        if g.iter().all(|&r| agree(&*looks, &*patches, g[0], r)) {
            continue;
        }
        let common: Vec<&str> = l0.texs().into_iter().filter(|t| g.iter().all(|r| looks[r.0].as_ref().unwrap().has(t))).collect();
        match common[..] {
            [t] => {
                for &(p, k) in g {
                    if let Some(e) = looks[p].as_ref().unwrap().end(t) {
                        want.entry(p).or_default().insert(k, e);
                    }
                }
            }
            [] => open.push(g),
            _ => {}
        }
    }
    let fall = |d: f64| if d >= width { 0.0 } else { 0.5 * (1.0 + (std::f64::consts::PI * d / width).cos()) };
    for (p, tg) in want {
        let pa = &mut patches[p];
        let old = pa.alpha.clone();
        let ends: Vec<(usize, f64)> = tg.iter().map(|(&k, &e)| (k, e)).collect();
        // only a border vertex that had to change fades its texture inward
        let moved: Vec<(V3, f64)> = ends.iter().filter(|&&(k, e)| (old[k] - e).abs() > 0.5).map(|&(k, e)| (pa.pos[k], e)).collect();
        for &(k, e) in &ends {
            pa.alpha[k] = e;
        }
        // across the ground by map distance, up a wall by distance along it
        let dz = if pa.sheet { 1.0 } else { 0.0 };
        for j in 0..pa.alpha.len() {
            if tg.contains_key(&j) {
                continue;
            }
            let v = pa.pos[j];
            let best = moved.iter().map(|(b, e)| (fall(((v[0] - b[0]).powi(2) + (v[1] - b[1]).powi(2) + dz * (v[2] - b[2]).powi(2)).sqrt()), *e)).max_by(|a, b| a.0.total_cmp(&b.0));
            if let Some((w, e)) = best.filter(|b| b.0 > 1e-3) {
                pa.alpha[j] = old[j] + (e - old[j]) * w;
            }
        }
        if pa.alpha.iter().zip(&old).any(|(a, b)| (a - b).abs() > 1e-9) {
            out.touched.insert(p);
        }
    }
    // a seam left: half a row each way along the border from each vertex where it stays
    for g in open {
        let (p, k) = g[0];
        let q = g[1].0;
        let on_border = |j: usize| edges.get(&(p.min(q), p.max(q))).is_some_and(|vs| vs.iter().any(|v| if p < q { v.0 == j } else { v.1 == j }));
        let pa = &patches[p];
        let n = pa.n;
        if n < 2 {
            continue;
        }
        let (r, c) = (k / n, k % n);
        let mut next: Vec<usize> = Vec::new();
        if r == 0 || r == n - 1 {
            if c > 0 {
                next.push(k - 1);
            }
            if c + 1 < n {
                next.push(k + 1);
            }
        }
        if c == 0 || c == n - 1 {
            if r > 0 {
                next.push(k - n);
            }
            if r + 1 < n {
                next.push(k + n);
            }
        }
        let a = pa.pos[k];
        for j in next.into_iter().filter(|&j| on_border(j)) {
            let b = pa.pos[j];
            out.open.push([a, [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0, (a[2] + b[2]) / 2.0]]);
        }
    }
    out
}

/// What each patch of the terrain shows, for stitching: floors and paint on blocks, so cliffs keep their own
/// texture. Sheets of paint are joined only among themselves (see `terrain::Links`).
fn looks_of(t: &Terrain, pairs: &[Pair], vfs: Option<&crate::vfs::Vfs>) -> Vec<Option<Look>> {
    let mut lone: HashMap<String, Option<String>> = HashMap::new();
    t.patches
        .iter()
        .map(|p| {
            if !p.floor() && !p.sheet {
                return None;
            }
            Look::of(pairs, &p.material, |m| {
                let v = vfs?;
                lone.entry(crate::vfs::normalize(m)).or_insert_with(|| crate::paint::lone_texture(v, pairs, m)).clone()
            })
        })
        .collect()
}

/// Stitches the seams of the squares in `scope` and writes what changed as undo step `id` (joining the stroke
/// of that id). Blends a square needs are made first. Returns how many squares changed.
pub fn run(world: &mut World, scope: &BTreeSet<usize>, focus: &BTreeSet<usize>, id: Option<u64>, label: &str) -> usize {
    if scope.is_empty() || !world.contains_resource::<Terrain>() {
        return 0;
    }
    crate::paint::build(world);
    let vfs = world.get_resource::<crate::assets::Lib>().map(|l| l.vfs.clone());
    let (width, swatch) = {
        let t = &world.resource::<UiState>().terrain;
        (t.radius as f64, t.swatch.clone().zip(t.swatch_mat.clone()))
    };
    let mut no_make: BTreeSet<(String, String)> = BTreeSet::new();
    let mut touched = BTreeSet::new();
    let mut open = Vec::new();
    let mut note = None;
    for _ in 0..3 {
        let pairs = world.resource::<crate::paint::Palette>().pairs.clone();
        let out = world.resource_scope(|_, mut t: Mut<Terrain>| {
            let mut looks = looks_of(&t, &pairs, vfs.as_deref());
            // not much past a square's middle: the square's own painting stays
            let w = |p: &Patch| {
                let up = if p.sheet { p.hi[2] - p.lo[2] } else { 0.0 };
                let side = (p.hi[0] - p.lo[0]).max(p.hi[1] - p.lo[1]).max(up).max(1.0);
                width.clamp(1.5 * side / (p.n.max(2) - 1) as f64, 0.4 * side)
            };
            let width = scope.iter().filter_map(|&pi| t.patches.get(pi)).map(w).fold(f64::NAN, f64::min);
            let width = if width.is_nan() { 128.0 } else { width };
            t.with_links(|ps, links| stitch(ps, links, &mut looks, &pairs, scope, focus, width, &no_make))
        });
        touched.extend(out.touched);
        open = out.open;
        if out.missing.is_empty() {
            break;
        }
        for (keep, with, plain) in out.missing {
            let with_mat = swatch.as_ref().filter(|(t, _)| *t == with).map(|(_, m)| m.clone());
            if let Err(e) = crate::paint::make_blend_from(world, &keep, plain.as_deref(), &with, with_mat.as_deref()) {
                no_make.insert((keep, with));
                note = Some(e);
            }
        }
    }
    if !touched.is_empty() {
        let pairs = world.resource::<crate::paint::Palette>().pairs.clone();
        let all = world.resource_scope(|_, mut t: Mut<Terrain>| {
            let of = |m: &str| crate::paint::pair_of(&pairs, m).map(|q| (q.a.clone(), q.b.clone()));
            t.weld_alpha(&touched, &of)
        });
        crate::sculpt::write_as(world, &all, id, label);
    }
    let mut u = world.resource_mut::<UiState>();
    if !open.is_empty() {
        note = Some(OPEN.into());
    }
    u.terrain.seam_open = open;
    if note.is_some() {
        u.terrain.note = note;
    }
    touched.len()
}

pub const OPEN: &str = "На границе квадратов, отмеченной оранжевым, встречаются три текстуры, а квадрат держит только две. Уберите одну из них с одного из соседних квадратов — тогда шов сошьётся.";

/// A change of one square from the card.
#[derive(Clone, Debug, PartialEq)]
pub enum SquareOp {
    /// Texture `old` gives its place to `new` (None: the empty second place of a square with one texture).
    Replace { old: Option<String>, new: String, new_mat: Option<String> },
    /// The two textures change places on the ground.
    Swap,
    /// The whole square shows only this texture.
    Only(String),
}

/// What a change of a square comes to.
#[derive(Debug, PartialEq)]
pub enum Change {
    Done(String, Vec<f64>),
    /// The blend of this kept texture and the new one has to be made first.
    Need(String),
    Same,
    No(String),
}

/// The square of material `mat` with these alphas after `op`; `pairs` are the blends the map has.
pub fn change(pairs: &[Pair], look: &Look, mat: &str, alpha: &[f64], op: &SquareOp) -> Change {
    match (op, look) {
        (SquareOp::Swap, Look::Blend(..)) => Change::Done(mat.to_string(), alpha.iter().map(|a| 255.0 - a).collect()),
        (SquareOp::Only(t), Look::Blend(..)) => match look.end(t) {
            Some(e) => Change::Done(mat.to_string(), vec![e; alpha.len()]),
            None => Change::Same,
        },
        (SquareOp::Swap | SquareOp::Only(_), Look::Plain(_)) => Change::Same,
        (SquareOp::Replace { old, new, .. }, Look::Blend(a, b)) => {
            let Some(old) = old.as_deref().filter(|o| look.has(o)) else { return Change::Same };
            if old == new {
                return Change::Same;
            }
            let keep = if old == a { b } else { a };
            if keep == new {
                return change(pairs, look, mat, alpha, &SquareOp::Only(keep.clone()));
            }
            match find_pair(pairs, keep, new) {
                Some(q) => {
                    let (m, al) = take_blend(look, alpha, keep, q);
                    Change::Done(m, al)
                }
                None => Change::Need(keep.clone()),
            }
        }
        (SquareOp::Replace { old, new, new_mat }, Look::Plain(u)) => {
            if old.is_none() {
                // a second texture: nothing shows of it yet, the square can now be painted with it
                return match find_pair(pairs, u, new) {
                    Some(q) => {
                        let (m, al) = take_blend(look, alpha, u, q);
                        Change::Done(m, al)
                    }
                    None if u == new => Change::Same,
                    None => Change::Need(u.clone()),
                };
            }
            if u == new {
                return Change::Same;
            }
            if let Some(m) = new_mat {
                return Change::Done(m.clone(), alpha.to_vec());
            }
            match pairs.iter().find(|q| q.a == *new || q.b == *new) {
                Some(q) => Change::Done(q.mat.clone(), vec![if q.a == *new { 0.0 } else { 255.0 }; alpha.len()]),
                None => Change::No(format!("в материалах карты нет «{new}» отдельно — добавьте ему вторую текстуру")),
            }
        }
    }
}

/// The patch of square (brush, side), if the terrain has it.
pub fn find(t: &Terrain, at: (u64, usize)) -> Option<usize> {
    t.by_solid.get(&at.0)?.iter().copied().find(|&i| t.patches.get(i).is_some_and(|p| p.side == at.1))
}

/// The card's square: its two places and which of them show.
#[derive(Clone, Debug, PartialEq)]
pub struct Square {
    pub at: (u64, usize),
    pub mat: String,
    pub pinned: bool,
    pub tex: [Option<String>; 2],
    pub shows: [bool; 2],
    pub rim: Vec<V3>,
    /// Paint on a side of a block, not ground: the card speaks of it so.
    pub wall: bool,
}

/// The card's square: the pinned one, else the one under the brush (kept when the cursor leaves the ground, so the
/// card still shows it on the way to the panel).
pub fn track(world: &mut World, under: Option<usize>) {
    let (pin, cur) = {
        let t = &world.resource::<UiState>().terrain;
        (t.square_pin, t.square.clone())
    };
    let Some(t) = world.get_resource::<Terrain>() else { return };
    let pi = match pin {
        Some(at) => match find(t, at) {
            Some(i) => Some(i),
            None => {
                world.resource_mut::<UiState>().terrain.square_pin = None;
                return;
            }
        },
        None => under.or_else(|| cur.as_ref().and_then(|s| find(t, s.at))),
    };
    let Some(pi) = pi else {
        if cur.is_some() {
            world.resource_mut::<UiState>().terrain.square = None;
        }
        return;
    };
    let t = world.resource::<Terrain>();
    let p = &t.patches[pi];
    // the same square on the same material: only what shows can have changed
    let known = cur.as_ref().filter(|s| s.at == (p.solid, p.side) && s.mat == p.material).map(|s| match &s.tex {
        [Some(a), Some(b)] => Look::Blend(a.clone(), b.clone()),
        [Some(u), None] => Look::Plain(u.clone()),
        _ => Look::Plain(String::new()),
    });
    let look = known.or_else(|| {
        let pal = world.get_resource::<crate::paint::Palette>();
        match pal.and_then(|pal| crate::paint::pair_of(&pal.pairs, &p.material)) {
            Some(q) => Some(Look::Blend(q.a.clone(), q.b.clone())),
            None => world.get_resource::<crate::assets::Lib>().and_then(|l| crate::paint::texture_of(&l.vfs, &p.material)).map(Look::Plain),
        }
    });
    let look = look.filter(|l| !matches!(l, Look::Plain(u) if u.is_empty()));
    let sq = Square {
        at: (p.solid, p.side),
        mat: p.material.clone(),
        pinned: pin.is_some(),
        tex: match &look {
            Some(Look::Blend(a, b)) => [Some(a.clone()), Some(b.clone())],
            Some(Look::Plain(u)) => [Some(u.clone()), None],
            None => [None, None],
        },
        shows: match &look {
            Some(l @ Look::Blend(a, b)) => {
                let s = l.shown(&p.alpha);
                [s.contains(&a.as_str()), s.contains(&b.as_str())]
            }
            Some(Look::Plain(_)) => [true, false],
            None => [false, false],
        },
        rim: crate::sculpt::rim(p),
        wall: p.sheet,
    };
    if cur.as_ref() != Some(&sq) {
        world.resource_mut::<UiState>().terrain.square = Some(sq);
    }
}

/// Carries out what the card asked: a change of a square, or stitching.
pub fn requests(world: &mut World) {
    let (op, stitch_req) = {
        let Some(mut u) = world.get_resource_mut::<UiState>() else { return };
        (u.terrain.square_do.take(), u.terrain.stitch_do.take())
    };
    if !world.contains_resource::<Terrain>() || world.resource::<crate::sculpt::Stroke>().id.is_some() {
        return;
    }
    if let Some((at, op)) = op {
        apply(world, at, &op);
    }
    if let Some(all) = stitch_req {
        let scope: BTreeSet<usize> = {
            let u = world.resource::<UiState>();
            let (pin, last, r) = (u.terrain.square_pin, u.terrain.last_at, u.terrain.radius as f64);
            world.resource_scope(|_, mut t: Mut<Terrain>| {
                if all {
                    (0..t.patches.len()).filter(|&i| t.patches[i].floor() || t.patches[i].sheet).collect()
                } else if let Some(i) = pin.and_then(|at| find(&t, at)) {
                    BTreeSet::from([i])
                } else if let Some((i, c)) = last.filter(|(i, _)| *i < t.patches.len()) {
                    t.surface(i, c, r).into_iter().collect()
                } else {
                    BTreeSet::new()
                }
            })
        };
        if scope.is_empty() {
            world.resource_mut::<UiState>().terrain.note = Some("Наведите кисть на землю, потом нажмите «Сшить швы здесь»".into());
            return;
        }
        let focus = if all { BTreeSet::new() } else { scope.clone() };
        let n = run(world, &scope, &focus, Some(crate::tools::seed_now()), "Сшить швы");
        let mut u = world.resource_mut::<UiState>();
        if n == 0 && u.terrain.seam_open.is_empty() && u.terrain.note.is_none() {
            u.terrain.note = Some("Швов здесь нет: соседние квадраты на границе уже одной текстуры".into());
        }
    }
}

/// One square changed as the card asked, as its own undo step.
pub fn apply(world: &mut World, at: (u64, usize), op: &SquareOp) {
    let Some(pi) = find(world.resource::<Terrain>(), at) else { return };
    crate::paint::build(world);
    let new_mat = match op {
        SquareOp::Replace { new_mat, .. } => new_mat.clone(),
        _ => None,
    };
    for _ in 0..2 {
        let pairs = world.resource::<crate::paint::Palette>().pairs.clone();
        let (mat, alpha) = {
            let p = &world.resource::<Terrain>().patches[pi];
            (p.material.clone(), p.alpha.clone())
        };
        let look = match crate::paint::pair_of(&pairs, &mat) {
            Some(q) => Some(Look::Blend(q.a.clone(), q.b.clone())),
            None => world.get_resource::<crate::assets::Lib>().and_then(|l| crate::paint::texture_of(&l.vfs, &mat)).map(Look::Plain),
        };
        let Some(look) = look else { return };
        match change(&pairs, &look, &mat, &alpha, op) {
            Change::Done(m, al) => {
                {
                    let mut t = world.resource_mut::<Terrain>();
                    let p = &mut t.patches[pi];
                    p.material = m;
                    p.alpha = al;
                }
                crate::sculpt::write_as(world, &BTreeSet::from([pi]), Some(crate::tools::seed_now()), "Текстуры квадрата");
                let mut u = world.resource_mut::<UiState>();
                u.terrain.note = None;
                u.terrain.ask = None;
                return;
            }
            Change::Need(keep) => {
                let SquareOp::Replace { new, .. } = op else { return };
                let plain = matches!(look, Look::Plain(_)).then_some(mat.as_str());
                if let Err(e) = crate::paint::make_blend_from(world, &keep, plain, new, new_mat.as_deref()) {
                    world.resource_mut::<UiState>().terrain.note = Some(e);
                    return;
                }
            }
            Change::Same => return,
            Change::No(why) => {
                world.resource_mut::<UiState>().terrain.note = Some(why);
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A flat square of `n`×`n` vertices with its corner at (x, y), `s` wide.
    fn square(x: f64, y: f64, s: f64, n: usize, mat: &str, alpha: f64) -> Patch {
        let mut pos = Vec::new();
        for r in 0..n {
            for c in 0..n {
                pos.push([x + s * c as f64 / (n - 1) as f64, y + s * r as f64 / (n - 1) as f64, 0.0]);
            }
        }
        let mut p = Patch { material: mat.into(), n, normal: [0.0, 0.0, 1.0], alpha: vec![alpha; n * n], pos, ..Default::default() };
        p.bounds();
        p
    }

    fn pairs() -> Vec<Pair> {
        let p = |m: &str, a: &str, b: &str| Pair { mat: m.into(), a: a.into(), b: b.into() };
        vec![p("TILE_GRAVEL", "tiles", "gravel"), p("PEBBLE_GRAVEL", "pebbles", "gravel"), p("PEBBLE_TILE", "pebbles", "tiles"), p("SAND_MUD", "sand", "mud")]
    }

    fn looks(ps: &[Patch], pairs: &[Pair]) -> Vec<Option<Look>> {
        ps.iter().map(|p| Look::of(pairs, &p.material, |m| m.strip_prefix("PLAIN_").map(|t| t.to_ascii_lowercase()))).collect()
    }

    fn run_on(ps: &mut [Patch], focus: &[usize], no_make: &BTreeSet<(String, String)>) -> Outcome {
        let pairs = pairs();
        let mut l = looks(ps, &pairs);
        let links = Links::build(ps);
        let scope: BTreeSet<usize> = (0..ps.len()).collect();
        stitch(ps, &links, &mut l, &pairs, &scope, &focus.iter().copied().collect(), 96.0, no_make)
    }

    fn col(p: &Patch, c: usize) -> Vec<f64> {
        (0..p.n).map(|r| p.alpha[r * p.n + c]).collect()
    }

    #[test]
    fn a_square_with_one_texture_takes_its_neighbours_on_the_border() {
        // pebbles alone on the left, tiles with a little gravel on the right
        let mut right = square(256.0, 0.0, 256.0, 5, "TILE_GRAVEL", 0.0);
        right.alpha[4] = 255.0;
        let mut ps = vec![square(0.0, 0.0, 256.0, 5, "PLAIN_PEBBLES", 0.0), right];
        let out = run_on(&mut ps, &[0], &BTreeSet::new());
        // the left square takes the pebbles + tiles blend, the right keeps its paint
        assert_eq!(ps[0].material, "PEBBLE_TILE");
        assert_eq!(ps[1].material, "TILE_GRAVEL");
        assert!(out.open.is_empty() && out.missing.is_empty());
        // along the border all tiles on both sides, fading back to pebbles inside the left square, and the middle
        // of the left square still pebbles
        assert!(col(&ps[0], 4).iter().all(|&a| a == 255.0), "{:?}", col(&ps[0], 4));
        assert!(col(&ps[1], 0).iter().all(|&a| a == 0.0), "{:?}", col(&ps[1], 0));
        let inner = col(&ps[0], 3);
        assert!(inner.iter().all(|&a| a > 0.0 && a < 255.0), "{inner:?}");
        assert!(col(&ps[0], 1).iter().all(|&a| a == 0.0));
        assert!(out.touched.contains(&0) && !out.touched.contains(&1));
    }

    #[test]
    fn a_missing_blend_is_asked_for_and_not_counted_on_when_it_cannot_be_made() {
        let mut ps = vec![square(0.0, 0.0, 256.0, 3, "PLAIN_SNOW", 0.0), square(256.0, 0.0, 256.0, 3, "TILE_GRAVEL", 0.0)];
        let out = run_on(&mut ps, &[], &BTreeSet::new());
        assert_eq!(out.missing, BTreeSet::from([("snow".to_string(), "tiles".to_string(), Some("PLAIN_SNOW".to_string()))]));
        // and when it cannot be made, the right square has a free place too: it is the one to take a blend, but
        // tiles + snow is not there either, so the seam stays and is shown
        let no = BTreeSet::from([("snow".to_string(), "tiles".to_string())]);
        let out = run_on(&mut ps, &[], &no);
        assert_eq!(out.missing, BTreeSet::from([("tiles".to_string(), "snow".to_string(), None)]));
    }

    #[test]
    fn two_squares_sharing_a_texture_meet_on_it() {
        // tiles + gravel showing gravel at the border, pebbles + gravel showing pebbles there: both have gravel
        let mut l = square(0.0, 0.0, 256.0, 5, "TILE_GRAVEL", 255.0);
        l.alpha[0] = 0.0;
        let mut r = square(256.0, 0.0, 256.0, 5, "PEBBLE_GRAVEL", 0.0);
        r.alpha[24] = 255.0;
        let mut ps = vec![l, r];
        let out = run_on(&mut ps, &[], &BTreeSet::new());
        assert_eq!((ps[0].material.as_str(), ps[1].material.as_str()), ("TILE_GRAVEL", "PEBBLE_GRAVEL"));
        assert!(col(&ps[0], 4).iter().all(|&a| a == 255.0));
        assert!(col(&ps[1], 0).iter().all(|&a| a == 255.0), "{:?}", col(&ps[1], 0));
        // the left square already showed gravel on its border: only the right one changed
        assert_eq!(out.touched, BTreeSet::from([1]));
        assert!(col(&ps[1], 2).iter().all(|&a| a < 255.0));
    }

    #[test]
    fn three_textures_and_no_free_place_leave_a_marked_seam() {
        let mut l = square(0.0, 0.0, 256.0, 3, "TILE_GRAVEL", 0.0);
        l.alpha[0] = 255.0;
        let mut r = square(256.0, 0.0, 256.0, 3, "SAND_MUD", 0.0);
        r.alpha[8] = 255.0;
        let mut ps = vec![l, r];
        let (m0, a0) = (ps.clone(), ps.iter().map(|p| p.alpha.clone()).collect::<Vec<_>>());
        let out = run_on(&mut ps, &[0], &BTreeSet::new());
        assert!(out.touched.is_empty() && out.missing.is_empty());
        assert_eq!(ps.iter().map(|p| p.alpha.clone()).collect::<Vec<_>>(), a0);
        assert_eq!(ps[0].material, m0[0].material);
        // the three border vertices, half a row each way along the border
        assert_eq!(out.open.len(), 4);
        assert!(out.open.iter().all(|s| (s[0][0] - 256.0).abs() < 1e-9 && (s[1][0] - 256.0).abs() < 1e-9));
    }

    #[test]
    fn four_squares_agree_on_their_corner() {
        // tiles alone | tiles + gravel showing gravel / pebbles + gravel showing pebbles | pebbles alone
        let s = 256.0;
        let mut ps = vec![
            square(0.0, 0.0, s, 3, "PLAIN_TILES", 0.0),
            square(s, 0.0, s, 3, "TILE_GRAVEL", 255.0),
            square(0.0, s, s, 3, "PEBBLE_GRAVEL", 0.0),
            square(s, s, s, 3, "PLAIN_PEBBLES", 0.0),
        ];
        let out = run_on(&mut ps, &[], &BTreeSet::new());
        assert!(out.open.is_empty(), "{:?}", out.open);
        // the corner at (s, s) shows one and the same texture from all four squares
        let pairs = pairs();
        let l = looks(&ps, &pairs);
        let at_corner: Vec<String> = ps
            .iter()
            .zip(&l)
            .map(|(p, l)| {
                let k = p.pos.iter().position(|v| (v[0] - s).abs() < 1e-9 && (v[1] - s).abs() < 1e-9).unwrap();
                l.as_ref().unwrap().pure(p.alpha[k]).unwrap_or("mixed").to_string()
            })
            .collect();
        assert!(at_corner.iter().all(|t| *t == at_corner[0]) && at_corner[0] != "mixed", "{at_corner:?}");
    }

    #[test]
    fn squares_of_one_blend_are_left_to_the_weld() {
        let mut ps = vec![square(0.0, 0.0, 256.0, 3, "TILE_GRAVEL", 0.0), square(256.0, 0.0, 256.0, 3, "TILE_GRAVEL", 255.0)];
        let out = run_on(&mut ps, &[], &BTreeSet::new());
        assert!(out.touched.is_empty() && out.open.is_empty());
    }

    #[test]
    fn a_free_place_on_both_sides_goes_to_the_square_under_the_brush() {
        for focus in [0usize, 1] {
            let mut ps = vec![square(0.0, 0.0, 256.0, 3, "PLAIN_PEBBLES", 0.0), square(256.0, 0.0, 256.0, 3, "PLAIN_TILES", 0.0)];
            run_on(&mut ps, &[focus], &BTreeSet::new());
            assert_eq!(ps[focus].material, "PEBBLE_TILE");
            assert!(ps[1 - focus].material.starts_with("PLAIN_"));
        }
    }

    #[test]
    fn replacing_a_texture_keeps_where_it_lay() {
        let pairs = pairs();
        let look = Look::Blend("tiles".into(), "gravel".into());
        let al = [0.0, 100.0, 255.0];
        // tiles out, pebbles in: the pebbles + gravel blend, gravel where it was
        let op = SquareOp::Replace { old: Some("tiles".into()), new: "pebbles".into(), new_mat: None };
        assert_eq!(change(&pairs, &look, "TILE_GRAVEL", &al, &op), Change::Done("PEBBLE_GRAVEL".into(), vec![0.0, 100.0, 255.0]));
        // gravel out, pebbles in: pebbles + tiles has the tiles first there, so the alphas turn over
        let op = SquareOp::Replace { old: Some("gravel".into()), new: "pebbles".into(), new_mat: None };
        assert_eq!(change(&pairs, &look, "TILE_GRAVEL", &al, &op), Change::Done("PEBBLE_TILE".into(), vec![255.0, 155.0, 0.0]));
        // no such blend yet: it is made with the texture that stays
        let op = SquareOp::Replace { old: Some("gravel".into()), new: "snow".into(), new_mat: None };
        assert_eq!(change(&pairs, &look, "TILE_GRAVEL", &al, &op), Change::Need("tiles".into()));
        assert_eq!(change(&pairs, &look, "TILE_GRAVEL", &al, &SquareOp::Swap), Change::Done("TILE_GRAVEL".into(), vec![255.0, 155.0, 0.0]));
        assert_eq!(change(&pairs, &look, "TILE_GRAVEL", &al, &SquareOp::Only("gravel".into())), Change::Done("TILE_GRAVEL".into(), vec![255.0; 3]));
        // the second place of a square with one texture
        let plain = Look::Plain("pebbles".into());
        let op = SquareOp::Replace { old: None, new: "tiles".into(), new_mat: None };
        assert_eq!(change(&pairs, &plain, "PLAIN_PEBBLES", &[0.0; 3], &op), Change::Done("PEBBLE_TILE".into(), vec![0.0; 3]));
    }
}
