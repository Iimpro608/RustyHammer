//! «Облегчить рельеф»: displacements whose shape and painting a coarser grid reproduces get the coarser grid.
//! Every second row and column is dropped; a displacement is lowered only when each dropped vertex lies within
//! `TOL` units of the coarse surface and its paint within `ALPHA_TOL`, and only together with every displacement it
//! touches, so no seam opens between neighbours of different detail.

use std::collections::HashMap;
use std::sync::Mutex;

use bevy::prelude::*;
use serde_json::{Value, json};

use crate::disp_make::{kv, side_spans};
use crate::doc::{Doc, SolidOwner};
use crate::editor::{self, Editor};

pub const LABEL: &str = "Облегчить рельеф";
/// Largest distance of a dropped vertex from the coarse surface, units (1 unit = 1.9 cm).
const TOL: f64 = 1.0;
/// Largest change of the painting blend at a dropped vertex, of 255.
const ALPHA_TOL: f64 = 8.0;
/// Coarsest grid the fix goes down to: 5×5 vertices.
const MIN_POWER: u32 = 2;

/// Rows of a per-vertex group: `n` rows of `n` values of `w` numbers.
type Grid = Vec<Vec<f64>>;

struct Info {
    power: u32,
    /// (group name, first line, last line) of every sub-block, line numbers in the solid's text.
    groups: Vec<(String, usize, usize)>,
    normals: Grid,
    distances: Grid,
    offsets: Grid,
    alphas: Grid,
    /// Per-triangle flags, two per quad: walkable / buildable and the hand-set surface marks.
    tags: Grid,
    /// Something whose rows the lowering would not carry over: an unknown per-vertex group, or a restricted
    /// `allowed_verts` mask.
    foreign: bool,
}

/// Why a displacement keeps its grid.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Keep {
    /// A coarser grid would change its shape or painting.
    Shape,
    /// Triangles inside one coarse cell carry different flags (a hand-marked spot or a walkable edge).
    Tags,
    /// It holds data this fix does not know how to thin out.
    Foreign,
}

/// Per-vertex and per-triangle groups the lowering thins out.
const KNOWN: [&str; 6] = ["normals", "distances", "offsets", "offset_normals", "alphas", "triangle_tags"];

fn rows_of(lines: &[&str], a: usize, b: usize) -> Grid {
    lines[a..=b].iter().filter_map(|l| kv(l)).filter(|(k, _)| k.starts_with("row")).map(|(_, v)| v.split_whitespace().filter_map(|x| x.parse().ok()).collect()).collect()
}

fn read(lines: &[&str], a: usize, b: usize) -> Option<Info> {
    let mut power = None;
    let mut groups = Vec::new();
    let mut i = a + 1;
    while i < b {
        let l = lines[i].trim();
        if let Some(("power", v)) = kv(l) {
            power = v.parse().ok();
        } else if !l.is_empty() && !l.starts_with('"') && l != "{" && l != "}" {
            let start = i;
            let mut j = i + 1;
            while j < b && lines[j].trim() != "}" {
                j += 1;
            }
            groups.push((l.to_string(), start, j));
            i = j;
        }
        i += 1;
    }
    let get = |n: &str| groups.iter().find(|g| g.0 == n).map(|g| rows_of(lines, g.1, g.2)).unwrap_or_default();
    let foreign = groups.iter().any(|(name, g0, g1)| {
        if name == "allowed_verts" {
            // all -1: every vertex allowed, true at any power; anything else is a mask made for this grid
            lines[g0 + 1..*g1].iter().filter_map(|l| kv(l)).any(|(_, v)| v.split_whitespace().any(|x| x != "-1"))
        } else {
            !KNOWN.contains(&name.as_str()) && lines[g0 + 1..*g1].iter().any(|l| kv(l).is_some())
        }
    });
    Some(Info {
        power: power?,
        normals: get("normals"),
        distances: get("distances"),
        offsets: get("offsets"),
        alphas: get("alphas"),
        tags: get("triangle_tags"),
        foreign,
        groups,
    })
}

impl Info {
    fn n(&self) -> usize {
        (1usize << self.power) + 1
    }

    /// The displacement vector of vertex (r, c): normal × distance + offset.
    fn vec(&self, r: usize, c: usize) -> Option<[f64; 3]> {
        let nr = self.normals.get(r)?;
        let d = *self.distances.get(r)?.get(c)?;
        let o = self.offsets.get(r).filter(|x| x.len() >= 3 * (c + 1));
        let mut v = [0.0; 3];
        for k in 0..3 {
            v[k] = nr.get(3 * c + k)? * d + o.map_or(0.0, |o| o[3 * c + k]);
        }
        Some(v)
    }

    fn alpha(&self, r: usize, c: usize) -> f64 {
        self.alphas.get(r).and_then(|x| x.get(c)).copied().unwrap_or(0.0)
    }

    /// Whether a grid one power lower draws the same shape, painting and triangle flags; why not otherwise.
    fn keep(&self) -> Option<Keep> {
        if !self.coarse_ok() {
            return Some(Keep::Shape);
        }
        if self.foreign {
            return Some(Keep::Foreign);
        }
        if !self.tags_even() {
            return Some(Keep::Tags);
        }
        None
    }

    /// Each coarse quad covers 2×2 fine quads, eight triangles; its two triangles can only carry one flag value
    /// for all of them. Tag row r holds quad row r, two values per quad.
    fn tags_even(&self) -> bool {
        let q = self.n() - 1;
        if self.tags.is_empty() {
            return true;
        }
        if self.tags.len() != q || self.tags.iter().any(|r| r.len() != 2 * q) {
            return false;
        }
        (0..q / 2).all(|rr| {
            (0..q / 2).all(|cc| {
                let first = self.tags[2 * rr][4 * cc];
                (0..2).all(|dr| (0..4).all(|k| self.tags[2 * rr + dr][4 * cc + k] == first))
            })
        })
    }

    fn coarse_ok(&self) -> bool {
        let n = self.n();
        if self.power <= MIN_POWER || self.normals.len() != n || self.distances.len() != n {
            return false;
        }
        let dist = |a: [f64; 3], b: [f64; 3]| ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt();
        let mid = |a: [f64; 3], b: [f64; 3]| [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5, (a[2] + b[2]) * 0.5];
        for r in 0..n {
            for c in 0..n {
                if r % 2 == 0 && c % 2 == 0 {
                    continue;
                }
                let Some(v) = self.vec(r, c) else { return false };
                // the coarse surface there: the middle of the edge it splits; at a quad centre either diagonal
                let pairs: Vec<((usize, usize), (usize, usize))> = match (r % 2, c % 2) {
                    (1, 0) => vec![((r - 1, c), (r + 1, c))],
                    (0, 1) => vec![((r, c - 1), (r, c + 1))],
                    _ => vec![((r - 1, c - 1), (r + 1, c + 1)), ((r - 1, c + 1), (r + 1, c - 1))],
                };
                for (p, q) in pairs {
                    let (Some(a), Some(b)) = (self.vec(p.0, p.1), self.vec(q.0, q.1)) else { return false };
                    if dist(v, mid(a, b)) > TOL {
                        return false;
                    }
                    if (self.alpha(r, c) - (self.alpha(p.0, p.1) + self.alpha(q.0, q.1)) * 0.5).abs() > ALPHA_TOL {
                        return false;
                    }
                }
            }
        }
        true
    }
}

/// The block's text one power lower: every second row and value of the per-vertex groups, the tags of every
/// second quad.
fn lowered(lines: &[&str], a: usize, b: usize, info: &Info) -> Vec<String> {
    let mut out: Vec<String> = lines[a..=b].iter().map(|l| l.to_string()).collect();
    let at = |i: usize| i - a;
    for l in out.iter_mut() {
        if let Some(("power", _)) = kv(l) {
            let indent = &l[..l.len() - l.trim_start().len()];
            *l = format!("{indent}\"power\" \"{}\"", info.power - 1);
        }
    }
    let mut drop = vec![false; out.len()];
    for (name, g0, g1) in &info.groups {
        let rows: Vec<usize> = (g0 + 1..*g1).filter(|&i| kv(lines[i]).is_some_and(|(k, _)| k.starts_with("row"))).collect();
        let width = match name.as_str() {
            "normals" | "offsets" | "offset_normals" => 3,
            "distances" | "alphas" => 1,
            "triangle_tags" => 0,
            _ => continue,
        };
        let mut kept = 0;
        for (k, &i) in rows.iter().enumerate() {
            let Some((_, v)) = kv(lines[i]) else { continue };
            let vals: Vec<&str> = v.split_whitespace().collect();
            let indent = &lines[i][..lines[i].len() - lines[i].trim_start().len()];
            // vertex rows 0, 2, 4…; tag rows are quad rows, the same every second one
            if k % 2 == 1 {
                drop[at(i)] = true;
                continue;
            }
            let new: Vec<&str> = if width == 0 {
                // two triangles per quad: quads 0, 2, 4… of the row
                vals.chunks(2).step_by(2).flatten().copied().collect()
            } else {
                vals.chunks(width).step_by(2).flatten().copied().collect()
            };
            out[at(i)] = format!("{indent}\"row{kept}\" \"{}\"", new.join(" "));
            kept += 1;
        }
    }
    out.into_iter().zip(drop).filter(|(_, d)| !d).map(|(l, _)| l).collect()
}

/// One displacement side of a solid.
struct Side {
    solid: u64,
    side: usize,
    power: u32,
    ok: bool,
    why: Option<Keep>,
    lo: [f64; 3],
    hi: [f64; 3],
}

fn sides_of(id: u64, text: &str) -> Vec<Side> {
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let lines: Vec<&str> = text.split(nl).collect();
    let faces = crate::brushedit::parse(text).map(|s| crate::brush::solid_faces(&s).0).unwrap_or_default();
    let mut out = Vec::new();
    for (k, s) in side_spans(&lines).iter().enumerate() {
        let Some((a, b)) = s.disp else { continue };
        let Some(info) = read(&lines, a, b) else { continue };
        let Some(f) = faces.iter().find(|f| f.side_index == k) else { continue };
        let mut lo = [f64::MAX; 3];
        let mut hi = [f64::MIN; 3];
        for v in &f.verts {
            for c in 0..3 {
                lo[c] = lo[c].min(v[c]);
                hi[c] = hi[c].max(v[c]);
            }
        }
        let why = info.keep();
        out.push(Side { solid: id, side: k, power: info.power, ok: why.is_none(), why, lo, hi });
    }
    out
}

fn lower_text(text: &str, sides: &[usize]) -> Option<String> {
    let nl = if text.contains("\r\n") { "\r\n" } else { "\n" };
    let lines: Vec<&str> = text.split(nl).collect();
    let spans = side_spans(&lines);
    let mut out: Vec<String> = Vec::new();
    let mut i = 0;
    let mut blocks: Vec<(usize, usize)> = sides.iter().filter_map(|&k| spans.get(k).and_then(|s| s.disp)).collect();
    blocks.sort();
    for (a, b) in blocks {
        let info = read(&lines, a, b)?;
        out.extend(lines[i..a].iter().map(|l| l.to_string()));
        out.extend(lowered(&lines, a, b, &info));
        i = b + 1;
    }
    out.extend(lines[i..].iter().map(|l| l.to_string()));
    Some(out.join(nl))
}

/// Vertices of one displacement of power p.
fn verts(p: u32) -> usize {
    ((1usize << p) + 1).pow(2)
}

/// What the fix would do now.
#[derive(Clone, Debug, Default)]
pub struct Plan {
    /// Solid id, its new text, its owner.
    pub changes: Vec<(u64, String, SolidOwner)>,
    /// Displacement sides on the map and the ones that get coarser.
    pub total: usize,
    pub lowered: usize,
    pub verts_before: usize,
    pub verts_after: usize,
    pub tris_before: usize,
    pub tris_after: usize,
    /// Squares flat enough to lower that stay as they are: marked triangles, or data the fix does not thin out.
    pub held_tags: usize,
    pub held_foreign: usize,
    /// Squares that could go lower themselves but touch a held one: neighbours change only together.
    pub held_near: usize,
}

impl Plan {
    /// Why some squares stay, in a sentence; empty when nothing is held back.
    pub fn held_text(&self) -> String {
        let n = |k| crate::names::count(k, "участок", "участка", "участков");
        let mut s = Vec::new();
        if self.held_tags > 0 {
            s.push(format!("Не упрощаю {}: там вручную отмечены треугольники (где ходить, где строить), упрощение стёрло бы эти отметки.", n(self.held_tags)));
        }
        if self.held_foreign > 0 {
            s.push(format!("Не упрощаю {}: в них данные, которые этот способ не умеет переносить.", n(self.held_foreign)));
        }
        if !s.is_empty() && self.held_near > 0 {
            s.push(format!("И ещё {} рядом с ними: соседние участки меняются только вместе, иначе между ними будут щели.", n(self.held_near)));
        }
        s.join(" ")
    }
}

/// Lowers what can go lower, a step at a time, until nothing more can without a visible change.
pub fn plan(doc: &Doc) -> Plan {
    let mut texts: HashMap<u64, String> = HashMap::new();
    let mut owners: HashMap<u64, SolidOwner> = HashMap::new();
    for (id, o) in doc.solids() {
        if let Some(t) = doc.solid(id).filter(|t| t.contains("dispinfo")) {
            texts.insert(id, t.to_string());
            owners.insert(id, o.clone());
        }
    }
    let first: Vec<Side> = texts.iter().flat_map(|(id, t)| sides_of(*id, t)).collect();
    let start: HashMap<(u64, usize), u32> = first.iter().map(|s| ((s.solid, s.side), s.power)).collect();
    let held_tags = first.iter().filter(|s| s.why == Some(Keep::Tags)).count();
    let held_foreign = first.iter().filter(|s| s.why == Some(Keep::Foreign)).count();
    let mut changed: std::collections::BTreeSet<u64> = Default::default();
    for _ in 0..3 {
        let sides: Vec<Side> = texts.iter().flat_map(|(id, t)| sides_of(*id, t)).collect();
        // neighbours: faces whose boxes touch; a group goes lower only as a whole
        let mut parent: Vec<usize> = (0..sides.len()).collect();
        fn root(p: &mut [usize], mut i: usize) -> usize {
            while p[i] != i {
                p[i] = p[p[i]];
                i = p[i];
            }
            i
        }
        let mut cells: HashMap<(i64, i64, i64), Vec<usize>> = HashMap::new();
        const CELL: f64 = 1024.0;
        for (i, s) in sides.iter().enumerate() {
            for x in ((s.lo[0] - 1.0) / CELL).floor() as i64..=((s.hi[0] + 1.0) / CELL).floor() as i64 {
                for y in ((s.lo[1] - 1.0) / CELL).floor() as i64..=((s.hi[1] + 1.0) / CELL).floor() as i64 {
                    for z in ((s.lo[2] - 1.0) / CELL).floor() as i64..=((s.hi[2] + 1.0) / CELL).floor() as i64 {
                        cells.entry((x, y, z)).or_default().push(i);
                    }
                }
            }
        }
        for list in cells.values() {
            for (k, &i) in list.iter().enumerate() {
                for &j in &list[k + 1..] {
                    let (a, b) = (&sides[i], &sides[j]);
                    if (0..3).all(|c| a.lo[c] <= b.hi[c] + 1.0 && b.lo[c] <= a.hi[c] + 1.0) {
                        let (ri, rj) = (root(&mut parent, i), root(&mut parent, j));
                        parent[ri] = rj;
                    }
                }
            }
        }
        let mut good: HashMap<usize, bool> = HashMap::new();
        for i in 0..sides.len() {
            let r = root(&mut parent, i);
            let e = good.entry(r).or_insert(true);
            *e &= sides[i].ok && sides[i].power == sides[r].power;
        }
        let mut by_solid: HashMap<u64, Vec<usize>> = HashMap::new();
        for i in 0..sides.len() {
            let r = root(&mut parent, i);
            if good[&r] {
                by_solid.entry(sides[i].solid).or_default().push(sides[i].side);
            }
        }
        if by_solid.is_empty() {
            break;
        }
        for (id, ss) in by_solid {
            if let Some(t) = texts.get(&id).and_then(|t| lower_text(t, &ss)) {
                texts.insert(id, t);
                changed.insert(id);
            }
        }
    }
    let mut p = Plan { total: start.len(), held_tags, held_foreign, ..Default::default() };
    let end: HashMap<(u64, usize), u32> = texts.iter().flat_map(|(id, t)| sides_of(*id, t)).map(|s| ((s.solid, s.side), s.power)).collect();
    for (k, &a) in &start {
        let b = end.get(k).copied().unwrap_or(a);
        p.verts_before += verts(a);
        p.verts_after += verts(b);
        p.tris_before += 2 << (2 * a);
        p.tris_after += 2 << (2 * b);
        if b < a {
            p.lowered += 1;
        }
    }
    if held_tags + held_foreign > 0 {
        let fine: std::collections::HashSet<(u64, usize)> = first.iter().filter(|s| s.why.is_none()).map(|s| (s.solid, s.side)).collect();
        p.held_near = fine.iter().filter(|k| end.get(k) == start.get(k)).count();
    }
    p.changes = changed.into_iter().filter_map(|id| Some((id, texts.remove(&id)?, owners.get(&id)?.clone()))).collect();
    p
}

/// The plan of the current document, kept until the next edit; the build window reads it too.
static CACHE: Mutex<Option<(u64, Plan)>> = Mutex::new(None);

pub fn cached() -> Option<Plan> {
    CACHE.lock().unwrap().as_ref().map(|c| c.1.clone())
}

/// Counts again after an edit, when one of the windows that shows it is open.
pub fn refresh(world: &World, wanted: bool) {
    if !wanted {
        return;
    }
    let Some(ed) = world.get_resource::<Editor>() else { return };
    if CACHE.lock().unwrap().as_ref().is_some_and(|c| c.0 == ed.revision) {
        return;
    }
    let t = std::time::Instant::now();
    let p = plan(&ed.doc);
    if p.total > 0 {
        crate::wlog!("рельеф: {} из {} участков проще без видимой разницы, вершин {} → {}, {:.2} с", p.lowered, p.total, p.verts_before, p.verts_after, t.elapsed().as_secs_f32());
    }
    *CACHE.lock().unwrap() = Some((ed.revision, p));
}

pub fn apply(world: &mut World) -> Result<usize, String> {
    let p = {
        let ed = world.resource::<Editor>();
        plan(&ed.doc)
    };
    if p.changes.is_empty() {
        return Err("нечего упрощать".into());
    }
    let n = p.lowered;
    editor::apply_mixed(world, LABEL, Vec::new(), p.changes.into_iter().map(|(id, t, o)| (id, Some(t), o)).collect())?;
    Ok(n)
}

pub fn json_of(p: &Plan) -> Value {
    json!({"total": p.total, "lowered": p.lowered, "solids": p.changes.len(), "verts_before": p.verts_before, "verts_after": p.verts_after, "tris_before": p.tris_before, "tris_after": p.tris_after, "held_tags": p.held_tags, "held_foreign": p.held_foreign, "held_near": p.held_near, "held": p.held_text()})
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// A 512×512 ground box at x, its top a displacement; `bump` raises one vertex between kept ones.
    fn ground(id: u64, x: f64, power: u32, bump: f64) -> String {
        let (a, b) = ([x, 0.0, -64.0], [x + 512.0, 512.0, 0.0]);
        let planes = [
            format!("({} {} {}) ({} {} {}) ({} {} {})", a[0], b[1], b[2], b[0], b[1], b[2], b[0], a[1], b[2]),
            format!("({} {} {}) ({} {} {}) ({} {} {})", a[0], a[1], a[2], b[0], a[1], a[2], b[0], b[1], a[2]),
            format!("({} {} {}) ({} {} {}) ({} {} {})", a[0], b[1], b[2], a[0], a[1], b[2], a[0], a[1], a[2]),
            format!("({} {} {}) ({} {} {}) ({} {} {})", b[0], b[1], a[2], b[0], a[1], a[2], b[0], a[1], b[2]),
            format!("({} {} {}) ({} {} {}) ({} {} {})", b[0], b[1], b[2], a[0], b[1], b[2], a[0], b[1], a[2]),
            format!("({} {} {}) ({} {} {}) ({} {} {})", b[0], a[1], a[2], a[0], a[1], a[2], a[0], a[1], b[2]),
        ];
        let mut t = format!("\tsolid\n\t{{\n\t\t\"id\" \"{id}\"\n");
        for (k, p) in planes.iter().enumerate() {
            t += &format!("\t\tside\n\t\t{{\n\t\t\t\"id\" \"{}\"\n\t\t\t\"plane\" \"{p}\"\n\t\t\t\"material\" \"NATURE/BLENDDIRTGRASS001A\"\n\t\t}}\n", id * 10 + k as u64);
        }
        t += "\t}\n";
        let t = crate::disp_make::with_disp_rows(&t, 0, power, None).unwrap();
        if bump == 0.0 {
            return t;
        }
        let n = (1usize << power) + 1;
        let mut row = vec!["0".to_string(); n];
        row[1] = format!("{bump}");
        let at = t.find("distances").unwrap();
        let (head, tail) = t.split_at(at);
        let flat = format!("\"row1\" \"{}\"", vec!["0"; n].join(" "));
        format!("{head}{}", tail.replacen(&flat, &format!("\"row1\" \"{}\"", row.join(" ")), 1))
    }

    fn map(solids: &[String]) -> Doc {
        let t = format!("world\n{{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n{}}}\n", solids.concat());
        Doc::from_text(PathBuf::from("t.vmf"), t).unwrap()
    }

    #[test]
    fn flat_ground_goes_down_to_power_two() {
        let d = map(&[ground(2, 0.0, 4, 0.0), ground(3, 512.0, 4, 0.0)]);
        let p = plan(&d);
        assert_eq!((p.total, p.lowered, p.changes.len()), (2, 2, 2));
        assert_eq!(p.verts_before, 2 * 289);
        assert_eq!(p.verts_after, 2 * 25);
        let t = &p.changes[0].1;
        assert!(t.contains("\"power\" \"2\""), "{t}");
        let rows = t.lines().filter(|l| l.trim_start().starts_with("\"row")).count();
        // normals, distances, offsets, offset_normals, alphas: 5 rows each; triangle_tags: 4
        assert_eq!(rows, 5 * 5 + 4, "{t}");
        let tags = t.lines().skip_while(|l| l.trim() != "triangle_tags").find(|l| l.trim_start().starts_with("\"row0\"")).unwrap();
        assert_eq!(tags.split('"').nth(3).unwrap().split_whitespace().count(), 8);
    }

    /// Rewrites row `r` of the solid's `triangle_tags` with `f(column) -> value`.
    fn set_tags(t: &str, r: usize, f: impl Fn(usize) -> String) -> String {
        let at = t.find("triangle_tags").unwrap();
        let (head, tail) = t.split_at(at);
        let key = format!("\"row{r}\" \"");
        let s = tail.find(&key).unwrap() + key.len();
        let e = s + tail[s..].find('"').unwrap();
        let n = tail[s..e].split_whitespace().count();
        let row: Vec<String> = (0..n).map(f).collect();
        format!("{head}{}{}{}", &tail[..s], row.join(" "), &tail[e..])
    }

    fn tag_rows(t: &str) -> Vec<Vec<String>> {
        let mut out = Vec::new();
        let mut on = false;
        for l in t.lines() {
            let l = l.trim();
            if l == "triangle_tags" {
                on = true;
            } else if on && l == "}" {
                break;
            } else if on && l.starts_with("\"row") {
                out.push(l.split('"').nth(3).unwrap().split_whitespace().map(String::from).collect());
            }
        }
        out
    }

    #[test]
    fn a_marked_triangle_in_an_odd_row_keeps_its_square() {
        // flat and evenly painted, so the shape alone would let it go to power 2 and drop row 1 of the tags
        let marked = set_tags(&ground(2, 0.0, 3, 0.0), 1, |c| if c == 2 { "1".into() } else { "9".into() });
        let d = map(&[marked, ground(4, 512.0, 3, 0.0), ground(3, 4096.0, 3, 0.0)]);
        let p = plan(&d);
        let ids: Vec<u64> = p.changes.iter().map(|c| c.0).collect();
        assert_eq!(ids, vec![3], "only the square away from the marked one is lowered");
        assert_eq!((p.held_tags, p.held_foreign, p.held_near), (1, 0, 1));
        let t = p.held_text();
        assert!(t.contains("Не упрощаю 1 участок:") && t.contains("И ещё 1 участок рядом"), "{t}");
    }

    #[test]
    fn marks_that_fill_a_coarse_cell_carry_over() {
        // quads 0..1 of rows 0..1 (one coarse cell) marked 1, the rest 9: the coarse grid holds the same marks
        let mut t = ground(2, 0.0, 3, 0.0);
        for r in 0..2 {
            t = set_tags(&t, r, |c| if c < 4 { "1".into() } else { "9".into() });
        }
        let p = plan(&map(&[t]));
        assert_eq!(p.lowered, 1);
        // power 3 → 2: 4 quad rows of 4 quads, the marked cell is coarse quad (0, 0)
        let rows = tag_rows(&p.changes[0].1);
        assert_eq!(rows.iter().map(|r| r.len()).collect::<Vec<_>>(), vec![8; 4], "{rows:?}");
        assert_eq!(rows[0][..2], ["1".to_string(), "1".to_string()]);
        assert!(rows[0][2..].iter().chain(rows[1..].iter().flatten()).all(|v| v == "9"), "{rows:?}");
    }

    #[test]
    fn a_restricted_vertex_mask_keeps_its_square() {
        let t = ground(2, 0.0, 3, 0.0).replacen(&format!("\"10\" \"{}\"", vec!["-1"; 10].join(" ")), &format!("\"10\" \"{} 0\"", vec!["-1"; 9].join(" ")), 1);
        let p = plan(&map(&[t]));
        assert_eq!((p.lowered, p.held_foreign), (0, 1));
    }

    #[test]
    fn a_bump_keeps_its_group() {
        // the bump sits between kept vertices: dropping it would flatten it
        let d = map(&[ground(2, 0.0, 3, 24.0), ground(3, 512.0, 3, 0.0), ground(4, 4096.0, 3, 0.0)]);
        let p = plan(&d);
        let ids: Vec<u64> = p.changes.iter().map(|c| c.0).collect();
        assert_eq!(ids, vec![4], "the bumped square and its neighbour stay, the lone flat one goes");
        assert_eq!(p.lowered, 1);
    }
}
