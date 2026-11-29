//! Brush text: identity hash, rigid moves with texture lock, fresh ids.
//! gen/owner_edits.py replays the same moves on every generated map, so the hash and the number
//! formatting here must stay the same as there (solid_key, fmt, transform_solid_text).

pub type V3 = [f64; 3];
pub type M3 = [[f64; 3]; 3];

/// p' = r p + t; `lock` turns the texture axes with the brush and shifts them with the move.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rigid {
    pub r: M3,
    pub t: V3,
    pub lock: bool,
}

const I3: M3 = [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

impl Rigid {
    pub fn translate(t: V3) -> Rigid {
        Rigid { r: I3, t, lock: true }
    }

    /// A turn about the vertical through `pivot`. Multiples of 90 degrees come out exact.
    pub fn rot_z(deg: f64, pivot: V3) -> Rigid {
        let q = deg / 90.0;
        let (c, s) = if (q - q.round()).abs() < 1e-9 {
            match (q.round() as i64).rem_euclid(4) {
                0 => (1.0, 0.0),
                1 => (0.0, 1.0),
                2 => (-1.0, 0.0),
                _ => (0.0, -1.0),
            }
        } else {
            let a = deg.to_radians();
            (a.cos(), a.sin())
        };
        let r = [[c, -s, 0.0], [s, c, 0.0], [0.0, 0.0, 1.0]];
        let rp = mul(&r, pivot);
        Rigid { r, t: [pivot[0] - rp[0], pivot[1] - rp[1], pivot[2] - rp[2]], lock: true }
    }

    /// `self`, then `next`.
    #[cfg(test)]
    pub fn then(&self, next: &Rigid) -> Rigid {
        let mut r = [[0.0; 3]; 3];
        for i in 0..3 {
            for j in 0..3 {
                r[i][j] = (0..3).map(|k| next.r[i][k] * self.r[k][j]).sum();
            }
        }
        Rigid { r, t: next.point(self.t), lock: self.lock && next.lock }
    }

    pub fn point(&self, p: V3) -> V3 {
        let q = mul(&self.r, p);
        [q[0] + self.t[0], q[1] + self.t[1], q[2] + self.t[2]]
    }

    pub fn dir(&self, d: V3) -> V3 {
        mul(&self.r, d)
    }

    pub fn is_identity(&self) -> bool {
        self.r == I3 && self.t.iter().all(|c| c.abs() < 1e-9)
    }
}

fn mul(r: &M3, p: V3) -> V3 {
    [
        r[0][0] * p[0] + r[0][1] * p[1] + r[0][2] * p[2],
        r[1][0] * p[0] + r[1][1] * p[1] + r[1][2] * p[2],
        r[2][0] * p[0] + r[2][1] * p[1] + r[2][2] * p[2],
    ]
}

/// `nd` decimals, trailing zeros dropped, no "-0".
pub fn fmt(v: f64, nd: usize) -> String {
    let mut t = format!("{v:.nd$}");
    if t.contains('.') {
        t = t.trim_end_matches('0').trim_end_matches('.').to_string();
    }
    if t == "-0" || t.is_empty() { "0".into() } else { t }
}

fn nums(s: &str) -> Vec<f64> {
    s.split(|c: char| c.is_whitespace() || c == '(' || c == ')' || c == '[' || c == ']')
        .filter(|t| !t.is_empty())
        .filter_map(|t| t.parse().ok())
        .collect()
}

/// The three points of a `plane` value.
pub fn plane_points(s: &str) -> Vec<V3> {
    let mut out = Vec::new();
    let mut rest = s;
    while let Some(a) = rest.find('(') {
        let Some(b) = rest[a..].find(')') else { break };
        let v = nums(&rest[a + 1..a + b]);
        if v.len() == 3 {
            out.push([v[0], v[1], v[2]]);
        }
        rest = &rest[a + b + 1..];
    }
    out
}

fn tf_plane(m: &Rigid, s: &str) -> String {
    plane_points(s)
        .iter()
        .map(|p| {
            let q = m.point(*p);
            format!("({} {} {})", fmt(q[0], 3), fmt(q[1], 3), fmt(q[2], 3))
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// "[x y z shift] scale" moved with the brush: the texture stays where it was on the surface.
fn tf_axis(m: &Rigid, s: &str) -> String {
    let Some(close) = s.find(']') else { return s.to_string() };
    let v = nums(&s[..close]);
    let scale_txt = s[close + 1..].trim();
    if v.len() != 4 || scale_txt.is_empty() {
        return s.to_string();
    }
    let scale = scale_txt.parse::<f64>().ok().filter(|x| *x != 0.0).unwrap_or(0.25);
    let d = m.dir([v[0], v[1], v[2]]);
    let shift = v[3] - (d[0] * m.t[0] + d[1] * m.t[1] + d[2] * m.t[2]) / scale;
    format!("[{} {} {} {}] {}", fmt(d[0], 6), fmt(d[1], 6), fmt(d[2], 6), fmt(shift, 3), scale_txt)
}

/// One `"key" "value"` line split into indent, key, value and what follows the closing quote.
fn kv_parts(line: &str) -> Option<(&str, &str, &str, &str)> {
    let ind_end = line.len() - line.trim_start().len();
    let rest = line[ind_end..].strip_prefix('"')?;
    let k_end = rest.find('"')?;
    let after = rest[k_end + 1..].strip_prefix(" \"")?;
    let v_end = after.find('"')?;
    Some((&line[..ind_end], &rest[..k_end], &after[..v_end], &after[v_end + 1..]))
}

/// The brush text with its planes (and, with lock, texture axes) moved; every other byte kept.
pub fn transform(text: &str, m: &Rigid) -> String {
    let mut out = String::with_capacity(text.len() + 64);
    for line in text.split_inclusive('\n') {
        if let Some((ind, k, v, tail)) = kv_parts(line) {
            let nv = match k {
                "plane" => Some(tf_plane(m, v)),
                "uaxis" | "vaxis" if m.lock => Some(tf_axis(m, v)),
                _ => None,
            };
            if let Some(nv) = nv {
                out.push_str(&format!("{ind}\"{k}\" \"{nv}\"{tail}"));
                continue;
            }
        }
        out.push_str(line);
    }
    out
}

pub fn fnv64(s: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.bytes() {
        h = (h ^ b as u64).wrapping_mul(0x100000001b3);
    }
    format!("{h:016x}")
}

#[derive(Clone, Debug, PartialEq)]
pub struct SolidKey {
    pub hash: String,
    pub mats: Vec<String>,
    pub sides: usize,
    pub center: V3,
    pub size: V3,
    pub disp: bool,
}

fn side_values<'a>(text: &'a str, key: &str) -> Vec<&'a str> {
    text.lines().filter_map(|l| kv_parts(l)).filter(|(_, k, _, _)| *k == key).map(|(_, _, v, _)| v).collect()
}

/// Same as solid_key in owner_edits.py: hash of the sorted sides (material, plane points to 0.01).
pub fn key(text: &str) -> SolidKey {
    let planes = side_values(text, "plane");
    let mats = side_values(text, "material");
    let mut canon = Vec::new();
    let mut pts = Vec::new();
    let mut set = std::collections::BTreeSet::new();
    for (p, m) in planes.iter().zip(mats.iter()) {
        let up = m.to_ascii_uppercase();
        let pp = plane_points(p);
        let h: Vec<String> = pp.iter().flat_map(|q| q.iter()).map(|c| format!("{}", (c * 100.0 + 0.5).floor() as i64)).collect();
        canon.push(format!("{}|{}", up.to_ascii_lowercase(), h.join(",")));
        pts.extend(pp);
        set.insert(up);
    }
    canon.sort();
    if pts.is_empty() {
        pts.push([0.0; 3]);
    }
    let mut lo = [f64::MAX; 3];
    let mut hi = [f64::MIN; 3];
    for p in &pts {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    let r2 = |x: f64| (x * 100.0).round() / 100.0;
    SolidKey {
        hash: fnv64(&canon.join(";")),
        mats: set.into_iter().collect(),
        sides: canon.len(),
        center: [r2((lo[0] + hi[0]) / 2.0), r2((lo[1] + hi[1]) / 2.0), r2((lo[2] + hi[2]) / 2.0)],
        size: [r2(hi[0] - lo[0]), r2(hi[1] - lo[1]), r2(hi[2] - lo[2])],
        disp: has_disp(text),
    }
}

pub fn has_disp(text: &str) -> bool {
    text.lines().any(|l| l.trim() == "dispinfo")
}

/// Every `"id"` value replaced by a fresh one (the brush and its sides), for a copy.
pub fn renumber(text: &str, mut fresh: impl FnMut() -> u64) -> (String, u64) {
    let mut out = String::with_capacity(text.len());
    let mut first = None;
    for line in text.split_inclusive('\n') {
        if let Some((ind, "id", _, tail)) = kv_parts(line) {
            let id = fresh();
            first.get_or_insert(id);
            out.push_str(&format!("{ind}\"id\" \"{id}\"{tail}"));
        } else {
            out.push_str(line);
        }
    }
    (out, first.unwrap_or(0))
}

/// The brush as the VMF crate reads it, for meshing.
pub fn parse(text: &str) -> Option<source_vmf::prelude::Solid> {
    let doc = format!("world\n{{\n\"id\" \"1\"\n\"classname\" \"worldspawn\"\n{text}}}\n");
    let v = source_vmf::prelude::VmfFile::parse(&doc).ok()?;
    v.world.solids.into_iter().next()
}

/// Every plane point of the brush is on a whole unit.
/// Plane coordinates that are whole numbers, and all of them.
pub fn integer_coords(text: &str) -> (usize, usize) {
    let mut n = (0, 0);
    for p in side_values(text, "plane") {
        for c in plane_points(&p).iter().flatten() {
            n.1 += 1;
            if (c - c.round()).abs() < 1e-9 {
                n.0 += 1;
            }
        }
    }
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: &str = "\tsolid\n\t{\n\t\t\"id\" \"16360\"\n\t\tside\n\t\t{\n\t\t\t\"id\" \"16361\"\n\t\t\t\"plane\" \"(-8948 11738 636) (-8780 11738 636) (-8804.504 11850 636)\"\n\t\t\t\"material\" \"TOOLS/TOOLSNODRAW\"\n\t\t\t\"uaxis\" \"[1 0 0 0] 0.25\"\n\t\t\t\"vaxis\" \"[0 -1 0 0] 0.25\"\n\t\t\t\"rotation\" \"0\"\n\t\t}\n\t\tside\n\t\t{\n\t\t\t\"id\" \"16362\"\n\t\t\t\"plane\" \"(-8948 11850 600) (-8780 11850 600) (-8780.005 11738 600)\"\n\t\t\t\"material\" \"Wood/WoodWall009a\"\n\t\t\t\"uaxis\" \"[1 0 0 12.5] 0.25\"\n\t\t\t\"vaxis\" \"[0 -1 0 -3] 0.25\"\n\t\t\t\"rotation\" \"0\"\n\t\t}\n\t}\n";

    // values from owner_edits.py on the same text
    #[test]
    fn same_as_generator_side() {
        let k = key(S);
        assert_eq!(k.hash, "bf60cff7014e41f9");
        assert_eq!(k.mats, vec!["TOOLS/TOOLSNODRAW".to_string(), "WOOD/WOODWALL009A".to_string()]);
        assert_eq!(k.center, [-8864.0, 11794.0, 618.0]);
        let m = Rigid { r: [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]], t: [100.0, -50.0, 8.0], lock: true };
        let t = transform(S, &m);
        assert!(t.contains("\"plane\" \"(-11638 -8998 644) (-11638 -8830 644) (-11750 -8854.504 644)\""));
        assert!(t.contains("\"uaxis\" \"[0 1 0 212.5] 0.25\""));
        assert!(t.contains("\"vaxis\" \"[1 0 0 -403] 0.25\""));
        let a = 17f64.to_radians();
        let m = Rigid { r: [[a.cos(), -a.sin(), 0.0], [a.sin(), a.cos(), 0.0], [0.0, 0.0, 1.0]], t: [3.5, 0.0, 0.0], lock: true };
        let t = transform(S, &m);
        assert!(t.contains("\"plane\" \"(-12018.12 8716.069 600) (-11857.46 8765.188 600) (-11824.72 8658.08 600)\""), "{t}");
        assert!(t.contains("\"uaxis\" \"[0.956305 0.292372 0 -0.888] 0.25\""));
    }

    #[test]
    fn quarter_turns_exact() {
        let m = Rigid::rot_z(90.0, [16.0, 8.0, 0.0]);
        assert_eq!(m.r, [[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]]);
        let back = m.then(&Rigid::rot_z(-90.0, [16.0, 8.0, 0.0]));
        assert!(back.is_identity());
        let t = transform(S, &Rigid::rot_z(270.0, [-8864.0, 11794.0, 0.0]));
        let planes = side_values(&t, "plane");
        // integer points of the source stay integer
        assert!(planes[0].starts_with("(") && !plane_points(planes[0])[0].iter().any(|c| c.fract() != 0.0));
    }

    #[test]
    fn lock_keeps_texture_on_surface() {
        let m = Rigid::rot_z(17.0, [100.0, 50.0, 0.0]).then(&Rigid::translate([33.0, -7.0, 12.0]));
        let t = transform(S, &m);
        let ua0 = nums(side_values(S, "uaxis")[1]);
        let ua1 = nums(side_values(&t, "uaxis")[1]);
        let p = [-8900.0, 11800.0, 600.0];
        let q = m.point(p);
        let s0 = (p[0] * ua0[0] + p[1] * ua0[1] + p[2] * ua0[2]) / ua0[4] + ua0[3];
        let s1 = (q[0] * ua1[0] + q[1] * ua1[1] + q[2] * ua1[2]) / ua1[4] + ua1[3];
        assert!((s0 - s1).abs() < 0.2, "{s0} {s1}");
    }

    #[test]
    fn copies_get_fresh_ids() {
        let mut n = 100;
        let (t, first) = renumber(S, || {
            n += 1;
            n
        });
        assert_eq!(first, 101);
        assert!(t.contains("\"id\" \"103\"") && !t.contains("16361"));
        assert_eq!(key(&t).hash, key(S).hash);
        assert!(parse(&t).is_some_and(|s| s.sides.len() == 2));
    }
}
