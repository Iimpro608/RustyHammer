//! Ground strokes in shared editing. A stroke changes numbers inside the displacement blocks of a few brushes
//! (heights, normals, the blend of the two textures) and maybe the material of a side and where its texture lies;
//! only those numbers travel. Two people working the same piece of ground both keep their work: for each number
//! the change the server takes last wins. The numbers fit only a brush of the same make-up (sides, sizes, everything but these
//! numbers), which `frame` names; a brush moved or rebuilt meanwhile refuses them.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
pub struct Cells {
    /// Fingerprint of the brush text without its displacement rows and side materials and their placement.
    pub frame: String,
    pub sides: Vec<Side>,
}

#[derive(Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
pub struct Side {
    /// The side's place among the brush's sides, from 0.
    pub side: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub material: Option<String>,
    /// The texture's placement (`uaxis`, `vaxis`), which a change of material may bring along.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub axes: BTreeMap<String, String>,
    /// By dispinfo block (distances, normals, alphas, and any other block of `rowN` lines): row, place in the
    /// row, the number as written.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub rows: BTreeMap<String, Vec<(u32, u32, String)>>,
}

/// One number of one side, a side's material (`block` empty) or texture placement (`block` `#` and its key).
pub type Spot = (u32, String, u32, u32);

impl Cells {
    pub fn is_empty(&self) -> bool {
        self.sides.iter().all(|s| s.material.is_none() && s.axes.is_empty() && s.rows.values().all(Vec::is_empty))
    }

    pub fn count(&self) -> usize {
        self.sides.iter().map(|s| s.material.is_some() as usize + s.axes.len() + s.rows.values().map(Vec::len).sum::<usize>()).sum()
    }

    pub fn spots(&self) -> BTreeSet<Spot> {
        let mut out = BTreeSet::new();
        for s in &self.sides {
            if s.material.is_some() {
                out.insert((s.side, String::new(), 0, 0));
            }
            for k in s.axes.keys() {
                out.insert((s.side, format!("#{k}"), 0, 0));
            }
            for (b, cells) in &s.rows {
                for (r, k, _) in cells {
                    out.insert((s.side, b.clone(), *r, *k));
                }
            }
        }
        out
    }

    /// These cells less the ones at `skip`.
    pub fn without(&self, skip: &BTreeSet<Spot>) -> Cells {
        let sides = self
            .sides
            .iter()
            .map(|s| Side {
                side: s.side,
                material: s.material.clone().filter(|_| !skip.contains(&(s.side, String::new(), 0, 0))),
                axes: s.axes.iter().filter(|(k, _)| !skip.contains(&(s.side, format!("#{k}"), 0, 0))).map(|(k, v)| (k.clone(), v.clone())).collect(),
                rows: s
                    .rows
                    .iter()
                    .map(|(b, cells)| (b.clone(), cells.iter().filter(|(r, k, _)| !skip.contains(&(s.side, b.clone(), *r, *k))).cloned().collect::<Vec<_>>()))
                    .filter(|(_, v)| !v.is_empty())
                    .collect(),
            })
            .filter(|s| s.material.is_some() || !s.axes.is_empty() || !s.rows.is_empty())
            .collect();
        Cells { frame: self.frame.clone(), sides }
    }

    pub fn materials(&self) -> impl Iterator<Item = &str> {
        self.sides.iter().filter_map(|s| s.material.as_deref())
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Plain,
    Material(u32),
    Axis(u32),
    Row(u32, u32),
}

/// Reads a brush text line by line as `sculpt::edit_rows` does: which side a line is in, whether it is a row of
/// a dispinfo block or a side's material.
#[derive(Default)]
struct Walk {
    stack: Vec<String>,
    pending: Option<String>,
    side: i64,
}

impl Walk {
    fn new() -> Walk {
        Walk { side: -1, ..Default::default() }
    }

    /// The kind of `line`, and the dispinfo block it is a row of.
    fn step<'a>(&mut self, line: &'a str) -> (Kind, Option<(usize, &'a str, &'a str, &'a str)>) {
        let t = line.trim();
        if t == "{" {
            let name = self.pending.take().unwrap_or_default();
            if self.stack.len() == 1 && name == "side" {
                self.side += 1;
            }
            self.stack.push(name);
            return (Kind::Plain, None);
        }
        if t == "}" {
            self.stack.pop();
            self.pending = None;
            return (Kind::Plain, None);
        }
        if !t.is_empty() && !t.starts_with('"') {
            self.pending = Some(t.to_string());
            return (Kind::Plain, None);
        }
        self.pending = None;
        let Some(kv) = kv(line) else { return (Kind::Plain, None) };
        let side = self.side.max(0) as u32;
        if self.stack.len() == 2 && self.stack[1] == "side" && kv.1.eq_ignore_ascii_case("material") {
            return (Kind::Material(side), Some(kv));
        }
        if self.stack.len() == 2 && self.stack[1] == "side" && (kv.1.eq_ignore_ascii_case("uaxis") || kv.1.eq_ignore_ascii_case("vaxis")) {
            return (Kind::Axis(side), Some(kv));
        }
        if self.stack.len() == 4 && self.stack[1] == "side" && self.stack[2] == "dispinfo" {
            if let Some(r) = kv.1.strip_prefix("row").and_then(|x| x.parse::<u32>().ok()) {
                return (Kind::Row(side, r), Some(kv));
            }
        }
        (Kind::Plain, Some(kv))
    }

    fn block(&self) -> &str {
        self.stack.last().map(String::as_str).unwrap_or("")
    }
}

/// `"key" "value"` with what is before and after: indent length, key, value, the rest of the line.
fn kv(line: &str) -> Option<(usize, &str, &str, &str)> {
    let ind = line.len() - line.trim_start().len();
    let rest = line[ind..].strip_prefix('"')?;
    let k_end = rest.find('"')?;
    let key = &rest[..k_end];
    let after_key = &rest[k_end + 1..];
    let gap = after_key.len() - after_key.trim_start().len();
    let v_part = after_key[gap..].strip_prefix('"')?;
    let v_end = v_part.find('"')?;
    Some((ind, key, &v_part[..v_end], &v_part[v_end + 1..]))
}

/// What the frame fingerprint reads of one line.
fn frame_line(h: &mut crate::collab::sha::Sha256, kind: Kind, line: &str, kvp: Option<(usize, &str, &str, &str)>) {
    match (kind, kvp) {
        (Kind::Material(_), _) => h.update(b"\"material\""),
        (Kind::Axis(_), Some((_, k, _, _))) => h.update(k.to_ascii_lowercase().as_bytes()),
        (Kind::Row(..), Some((_, k, v, _))) => {
            h.update(k.as_bytes());
            h.update(format!("#{}", v.split_whitespace().count()).as_bytes());
        }
        _ => h.update(line.trim().as_bytes()),
    }
    h.update(b"\n");
}

fn finish(h: crate::collab::sha::Sha256) -> String {
    h.hex()[..16].to_string()
}

/// The fingerprint of `text` without its displacement rows and side materials and their placement.
pub fn frame(text: &str) -> String {
    let mut h = crate::collab::sha::Sha256::new();
    let mut w = Walk::new();
    for line in text.split_inclusive('\n') {
        let (kind, kvp) = w.step(line);
        frame_line(&mut h, kind, line, kvp);
    }
    finish(h)
}

/// Whether `text` has a displacement at all.
pub fn has_disp(text: &str) -> bool {
    text.contains("dispinfo")
}

/// The numbers and materials that differ between two texts of one brush, before and after; None when the
/// texts differ in anything else (or are not a displacement brush). Equal texts give empty cells.
pub fn diff(before: &str, after: &str) -> Option<(Cells, Cells)> {
    if !has_disp(before) || !has_disp(after) {
        return None;
    }
    let mut b_lines = before.split_inclusive('\n');
    let mut a_lines = after.split_inclusive('\n');
    let mut wb = Walk::new();
    let mut wa = Walk::new();
    let mut h = crate::collab::sha::Sha256::new();
    let mut cb: BTreeMap<u32, Side> = BTreeMap::new();
    let mut ca: BTreeMap<u32, Side> = BTreeMap::new();
    loop {
        let (lb, la) = match (b_lines.next(), a_lines.next()) {
            (None, None) => break,
            (Some(b), Some(a)) => (b, a),
            _ => return None,
        };
        let (kb, kvb) = wb.step(lb);
        let (ka, kva) = wa.step(la);
        if kb != ka {
            return None;
        }
        frame_line(&mut h, kb, lb, kvb);
        match kb {
            Kind::Plain => {
                if lb.trim() != la.trim() {
                    return None;
                }
            }
            Kind::Material(s) => {
                let (vb, va) = (kvb?.2, kva?.2);
                if vb != va {
                    cb.entry(s).or_insert_with(|| Side { side: s, ..Default::default() }).material = Some(vb.to_string());
                    ca.entry(s).or_insert_with(|| Side { side: s, ..Default::default() }).material = Some(va.to_string());
                }
            }
            Kind::Axis(s) => {
                let (kb2, ka2) = (kvb?, kva?);
                if !kb2.1.eq_ignore_ascii_case(ka2.1) {
                    return None;
                }
                if kb2.2 != ka2.2 {
                    let key = kb2.1.to_ascii_lowercase();
                    cb.entry(s).or_insert_with(|| Side { side: s, ..Default::default() }).axes.insert(key.clone(), kb2.2.to_string());
                    ca.entry(s).or_insert_with(|| Side { side: s, ..Default::default() }).axes.insert(key, ka2.2.to_string());
                }
            }
            Kind::Row(s, r) => {
                let (kb2, ka2) = (kvb?, kva?);
                if kb2.1 != ka2.1 || wb.block() != wa.block() {
                    return None;
                }
                let tb: Vec<&str> = kb2.2.split_whitespace().collect();
                let ta: Vec<&str> = ka2.2.split_whitespace().collect();
                if tb.len() != ta.len() {
                    return None;
                }
                let block = wb.block().to_string();
                for (k, (x, y)) in tb.iter().zip(&ta).enumerate() {
                    if x != y {
                        cb.entry(s).or_insert_with(|| Side { side: s, ..Default::default() }).rows.entry(block.clone()).or_default().push((r, k as u32, x.to_string()));
                        ca.entry(s).or_insert_with(|| Side { side: s, ..Default::default() }).rows.entry(block.clone()).or_default().push((r, k as u32, y.to_string()));
                    }
                }
            }
        }
    }
    let frame = finish(h);
    Some((Cells { frame: frame.clone(), sides: cb.into_values().collect() }, Cells { frame, sides: ca.into_values().collect() }))
}

/// `text` with the cells put in. Refused when the brush is of another make-up than the cells were taken from,
/// or a cell names a side, row or place it does not have.
pub fn apply(text: &str, c: &Cells) -> Result<String, String> {
    let mut want: BTreeMap<(u32, &str, u32), Vec<(u32, &str)>> = BTreeMap::new();
    let mut mats: BTreeMap<u32, &str> = BTreeMap::new();
    let mut axes: BTreeMap<(u32, &str), &str> = BTreeMap::new();
    for s in &c.sides {
        if let Some(m) = &s.material {
            mats.insert(s.side, m);
        }
        for (k, v) in &s.axes {
            axes.insert((s.side, k.as_str()), v.as_str());
        }
        for (b, cells) in &s.rows {
            for (r, k, v) in cells {
                want.entry((s.side, b.as_str(), *r)).or_default().push((*k, v.as_str()));
            }
        }
    }
    let total = c.count();
    let mut put = 0usize;
    let mut out = String::with_capacity(text.len());
    let mut h = crate::collab::sha::Sha256::new();
    let mut w = Walk::new();
    for line in text.split_inclusive('\n') {
        let (kind, kvp) = w.step(line);
        frame_line(&mut h, kind, line, kvp);
        match (kind, kvp) {
            (Kind::Material(s), Some((ind, k, _, tail))) if mats.contains_key(&s) => {
                out.push_str(&line[..ind]);
                out.push_str(&format!("\"{k}\" \"{}\"{tail}", mats[&s]));
                put += 1;
            }
            (Kind::Axis(s), Some((ind, k, _, tail))) if axes.contains_key(&(s, k.to_ascii_lowercase().as_str())) => {
                out.push_str(&line[..ind]);
                out.push_str(&format!("\"{k}\" \"{}\"{tail}", axes[&(s, k.to_ascii_lowercase().as_str())]));
                put += 1;
            }
            (Kind::Row(s, r), Some((ind, k, v, tail))) => match want.get(&(s, w.block(), r)) {
                Some(cells) => {
                    let mut toks: Vec<&str> = v.split_whitespace().collect();
                    for (i, val) in cells {
                        let Some(t) = toks.get_mut(*i as usize) else {
                            return Err(format!("рельеф: в строке {r} нет места {i}"));
                        };
                        *t = val;
                        put += 1;
                    }
                    out.push_str(&line[..ind]);
                    out.push_str(&format!("\"{k}\" \"{}\"{tail}", toks.join(" ")));
                }
                None => out.push_str(line),
            },
            _ => out.push_str(line),
        }
    }
    if finish(h) != c.frame {
        return Err("рельеф: блок уже другой (его передвинули или перестроили)".into());
    }
    if put != total {
        return Err("рельеф: у блока нет таких сторон или строк".into());
    }
    Ok(out)
}

/// Whether `text` holds exactly these values at these cells (and is of the same make-up).
pub fn holds(text: &str, c: &Cells) -> bool {
    apply(text, c).is_ok_and(|t| t == text)
}

/// The places of `before` where `text` holds another value: what has changed there since.
fn moved_from(text: &str, c: &Cells) -> Result<BTreeSet<Spot>, String> {
    let put = apply(text, c)?;
    Ok(diff(text, &put).map(|(_, a)| a.spots()).unwrap_or_default())
}

/// A change made over an older text of the brush, laid on `text` as it is now: only the places that still hold
/// the change's `before` value go in. Returns those cells and how many places someone else changed meanwhile
/// (neither the `before` nor the `after` value there); a brush of another make-up gives nothing and every place.
pub fn rebase(text: &str, before: &Cells, after: &Cells) -> (Cells, usize) {
    let (Ok(not_before), Ok(not_after)) = (moved_from(text, before), moved_from(text, after)) else {
        return (Cells { frame: after.frame.clone(), sides: Vec::new() }, after.count());
    };
    let lost = not_before.intersection(&not_after).count();
    (after.without(&not_before), lost)
}

/// The cells of `after` as a change of `text`: what `text` has at those places before, what goes there after,
/// both left out where the value is already there.
pub fn against(text: &str, after: &Cells) -> Result<(Cells, Cells), String> {
    let put = apply(text, after)?;
    Ok(diff(text, &put).unwrap_or_else(|| (Cells { frame: after.frame.clone(), sides: Vec::new() }, Cells { frame: after.frame.clone(), sides: Vec::new() })))
}

/// Numbers that can be written into a map: finite, not absurd; names and materials one plain word.
pub fn check(c: &Cells) -> Result<(), String> {
    let plain = |s: &str| !s.is_empty() && s.len() <= 256 && !s.contains(['"', '\n', '\r', '\0', '{', '}']);
    if c.frame.len() != 16 || !c.frame.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("рельеф: составлен с ошибкой".into());
    }
    if c.sides.len() > 1024 || c.count() > MAX_CELLS {
        return Err("рельеф: слишком большое изменение".into());
    }
    // every side and block once, every number once, nothing empty: one change has one value per place
    let mut sides = BTreeSet::new();
    if c.sides.is_empty() {
        return Err("рельеф: составлен с ошибкой".into());
    }
    for s in &c.sides {
        if !sides.insert(s.side) || (s.material.is_none() && s.axes.is_empty() && s.rows.is_empty()) || s.rows.values().any(Vec::is_empty) {
            return Err("рельеф: составлен с ошибкой".into());
        }
        for cells in s.rows.values() {
            let mut at = BTreeSet::new();
            if !cells.iter().all(|(r, k, _)| at.insert((*r, *k))) {
                return Err("рельеф: составлен с ошибкой".into());
            }
        }
    }
    // "[x y z shift] scale", any spaces around the numbers, as the engine reads it
    let axis = |v: &str| {
        let finite = |s: &str, n: usize| {
            let w: Vec<&str> = s.split_whitespace().collect();
            w.len() == n && w.iter().all(|x| x.parse::<f64>().is_ok_and(f64::is_finite))
        };
        let Some(rest) = v.trim_start().strip_prefix('[') else { return false };
        rest.split_once(']').is_some_and(|(inner, scale)| finite(inner, 4) && finite(scale, 1))
    };
    for s in &c.sides {
        if s.material.as_deref().is_some_and(|m| !plain(m)) || s.axes.iter().any(|(k, v)| !matches!(k.as_str(), "uaxis" | "vaxis") || !plain(v) || !axis(v)) {
            return Err("рельеф: материал составлен с ошибкой".into());
        }
        for (b, cells) in &s.rows {
            if b.is_empty() || b.len() > 32 || !b.bytes().all(|x| x.is_ascii_alphanumeric() || x == b'_') {
                return Err("рельеф: составлен с ошибкой".into());
            }
            for (_, _, v) in cells {
                match v.parse::<f64>() {
                    Ok(x) if x.is_finite() && x.abs() <= 1.0e6 && v.len() <= 32 => {}
                    _ => return Err(format!("рельеф: число без значения ({})", v.chars().take(32).collect::<String>())),
                }
            }
        }
    }
    Ok(())
}

/// More numbers than this in one change is no stroke.
pub const MAX_CELLS: usize = 4_000_000;

#[cfg(test)]
mod tests {
    use super::*;

    pub const DISP: &str = "solid\n{\n\t\"id\" \"7\"\n\tside\n\t{\n\t\t\"id\" \"8\"\n\t\t\"plane\" \"(0 0 0) (0 64 0) (64 64 0)\"\n\t\t\"material\" \"NATURE/BLENDGRASSGRAVEL001A\"\n\t\tdispinfo\n\t\t{\n\t\t\t\"power\" \"2\"\n\t\t\tdistances\n\t\t\t{\n\t\t\t\t\"row0\" \"0 0 0 0 0\"\n\t\t\t\t\"row1\" \"0 1 2 3 4\"\n\t\t\t}\n\t\t\talphas\n\t\t\t{\n\t\t\t\t\"row0\" \"0 0 0 0 0\"\n\t\t\t\t\"row1\" \"0 0 0 0 0\"\n\t\t\t}\n\t\t}\n\t}\n\tside\n\t{\n\t\t\"id\" \"9\"\n\t\t\"plane\" \"(0 0 -16) (64 0 -16) (64 64 -16)\"\n\t\t\"material\" \"TOOLS/TOOLSNODRAW\"\n\t}\n}\n";

    #[test]
    fn a_stroke_travels_as_the_numbers_it_changed() {
        let after = DISP.replace("\"row1\" \"0 1 2 3 4\"", "\"row1\" \"0 1 9 3 4\"").replacen("\"row0\" \"0 0 0 0 0\"\n\t\t\t\t\"row1\" \"0 0 0 0 0\"", "\"row0\" \"0 0 0 0 0\"\n\t\t\t\t\"row1\" \"0 255 0 0 0\"", 1);
        let (b, a) = diff(DISP, &after).unwrap();
        assert_eq!(a.count(), 2);
        assert_eq!(a.sides[0].rows["distances"], vec![(1, 2, "9".to_string())]);
        assert_eq!(a.sides[0].rows["alphas"], vec![(1, 1, "255".to_string())]);
        assert_eq!(b.sides[0].rows["distances"], vec![(1, 2, "2".to_string())]);
        assert_eq!(a.frame, frame(DISP));
        assert_eq!(apply(DISP, &a).unwrap(), after);
        assert_eq!(apply(&after, &b).unwrap(), DISP);
        assert!(holds(&after, &a) && !holds(DISP, &a));
        // another person's number elsewhere on the same piece stays when these go in
        let other = DISP.replace("\"row0\" \"0 0 0 0 0\"\n\t\t\t\t\"row1\" \"0 1 2 3 4\"", "\"row0\" \"5 0 0 0 0\"\n\t\t\t\t\"row1\" \"0 1 2 3 4\"");
        assert_ne!(other, DISP);
        let both = apply(&other, &a).unwrap();
        assert!(both.contains("\"row0\" \"5 0 0 0 0\"") && both.contains("\"row1\" \"0 1 9 3 4\""));
        // a material change is a cell of its side
        let painted = DISP.replace("NATURE/BLENDGRASSGRAVEL001A", "NATURE/BLENDSANDSAND008A");
        let (_, m) = diff(DISP, &painted).unwrap();
        assert_eq!(m.sides[0].material.as_deref(), Some("NATURE/BLENDSANDSAND008A"));
        assert_eq!(apply(DISP, &m).unwrap(), painted);
        // another blend may lay its texture otherwise: the placement goes with it
        let laid = DISP.replace("\t\t\"material\" \"NATURE/BLENDGRASSGRAVEL001A\"\n", "\t\t\"material\" \"RH_KARTA/BLEND_1\"\n\t\t\"uaxis\" \"[1 0 0 0] 0.5\"\n");
        let laid_before = DISP.replace("\t\t\"material\" \"NATURE/BLENDGRASSGRAVEL001A\"\n", "\t\t\"material\" \"NATURE/BLENDGRASSGRAVEL001A\"\n\t\t\"uaxis\" \"[1 0 0 0] 0.25\"\n");
        let (lb, la) = diff(&laid_before, &laid).unwrap();
        assert_eq!(la.sides[0].axes["uaxis"], "[1 0 0 0] 0.5");
        assert_eq!(apply(&laid_before, &la).unwrap(), laid);
        assert_eq!(apply(&laid, &lb).unwrap(), laid_before);
        check(&la).unwrap();
        assert!(diff(DISP, DISP).unwrap().1.is_empty());
        check(&a).unwrap();
    }

    #[test]
    fn other_changes_and_other_bricks_are_not_cells() {
        // the brush moved: not a ground change
        let moved = DISP.replace("(0 0 0) (0 64 0) (64 64 0)", "(8 0 0) (8 64 0) (72 64 0)");
        assert!(diff(DISP, &moved).is_none());
        let (_, a) = diff(DISP, &DISP.replace("0 1 2 3 4", "0 1 2 3 7")).unwrap();
        assert!(apply(&moved, &a).is_err());
        // a row of another length
        assert!(diff(DISP, &DISP.replace("0 1 2 3 4", "0 1 2 3 4 5")).is_none());
        // a place the row does not have
        let mut far = a.clone();
        far.sides[0].rows.get_mut("distances").unwrap()[0].1 = 40;
        assert!(apply(DISP, &far).is_err());
        let mut nan = a.clone();
        nan.sides[0].rows.get_mut("distances").unwrap()[0].2 = "NaN".into();
        assert!(check(&nan).is_err());
        let mut quote = a.clone();
        quote.sides[0].material = Some("a\"b".into());
        assert!(check(&quote).is_err());
        let plain = "solid\n{\n\t\"id\" \"3\"\n}\n";
        assert!(diff(plain, plain).is_none());
        let mine: BTreeSet<Spot> = a.spots();
        assert!(a.without(&mine).is_empty());
    }

    #[test]
    fn texture_axes_are_read_as_the_engine_reads_them() {
        let before = DISP.replace("\t\t\"material\" \"NATURE/BLENDGRASSGRAVEL001A\"\n", "\t\t\"material\" \"NATURE/BLENDGRASSGRAVEL001A\"\n\t\t\"uaxis\" \"[1 0 0 0] 0.25\"\n");
        let at = |v: &str| {
            let (_, mut a) = diff(&before, &before.replace("[1 0 0 0] 0.25", "[1 0 0 0] 0.5")).unwrap();
            a.sides[0].axes.insert("uaxis".into(), v.into());
            check(&a)
        };
        for ok in ["[1 0 0 0] 0.25", "[ 1 0 0 0 ] 0.25", "[1  0\t0 -0]   0.25 ", "[0.956305 0.292372 0 -0.888] 0.25", "[1 0 0 1e-005] 0.25", "[0 1 0 4096000] 4"] {
            assert!(at(ok).is_ok(), "{ok}");
        }
        for bad in ["[nan 0 0 0] 1e400", "[1 0 0] 0.25", "1 0 0 0 0.25", "[1 0 0 0]", "[1 0 0 0] 0.25 2", "[1 0 0 0 0.25"] {
            assert!(at(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_change_sent_again_goes_only_where_the_map_still_has_its_before() {
        let mine = DISP.replace("\"row1\" \"0 1 2 3 4\"", "\"row1\" \"7 1 2 3 8\"");
        let (b, a) = diff(DISP, &mine).unwrap();
        // not taken yet: all of it
        assert_eq!(rebase(DISP, &b, &a), (a.clone(), 0));
        // taken before the link broke: nothing again
        let (rest, lost) = rebase(&mine, &b, &a);
        assert!(rest.is_empty() && lost == 0);
        // taken, then someone else wrote over both places: nothing goes, both are counted as lost
        let later = mine.replace("\"row1\" \"7 1 2 3 8\"", "\"row1\" \"9 1 2 3 0\"");
        let (rest, lost) = rebase(&later, &b, &a);
        assert!(rest.is_empty() && lost == 2);
        // not taken, someone else wrote one of the places: the other one goes
        let half = DISP.replace("\"row1\" \"0 1 2 3 4\"", "\"row1\" \"9 1 2 3 4\"");
        let (rest, lost) = rebase(&half, &b, &a);
        assert_eq!((rest.spots(), lost), ([(0, "distances".to_string(), 1, 4)].into_iter().collect(), 1));
        // a brush moved meanwhile takes none of it
        let moved = DISP.replace("(0 0 0) (0 64 0)", "(8 0 0) (8 64 0)");
        assert_eq!(rebase(&moved, &b, &a).1, 2);
    }

    #[test]
    fn line_ends_are_kept() {
        let crlf = DISP.replace('\n', "\r\n");
        let after = crlf.replace("0 1 2 3 4", "0 1 2 3 6");
        let (_, a) = diff(&crlf, &after).unwrap();
        assert_eq!(apply(&crlf, &a).unwrap(), after);
        assert_eq!(a.frame, frame(DISP));
    }
}
