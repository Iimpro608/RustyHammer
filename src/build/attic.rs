//! What is under a roof. «Чердак»: the ceiling under it is the attic floor and everything inside is drawn.
//! «Закрыто»: the ceiling stays, but its top, the roof's underside and the gables' inner faces are nodraw,
//! so the attic costs no faces and no lightmap; it still is a leaf, an empty one, which vis does not draw.
//! «Открыто до крыши»: no ceiling, the room goes up to the slopes and the gables close the ends.

use super::geom::{self, Wall};
use super::parts::{Built, Part};
use super::roof::Roof;
use super::{Found, room};

/// Recipe value and card name. An empty value is what maps saved before the choice read as.
pub const ATTICS: [(&str, &str); 3] = [("", "чердак"), ("shut", "закрыто"), ("open", "открыто до крыши")];

pub fn index(code: &str) -> usize {
    ATTICS.iter().position(|a| a.0 == code).unwrap_or(0)
}

/// Ceilings right under the roof: their top a slab's thickness or less under the wall tops it stands on,
/// their middle inside the roof's outline.
pub fn ceilings<'a>(parts: &'a [Found], r: &Roof) -> Vec<&'a Found> {
    parts
        .iter()
        .filter(|f| match &f.built.part {
            Part::Slab(s) => {
                s.kind == "ceiling" && s.z1 <= r.zb + 1.0 && s.z1 >= r.zb - room::CEIL_T - 4.0 && room::inside(&r.rect, room::inner_point(&s.poly))
            }
            _ => false,
        })
        .collect()
}

/// What the choice on the card shows for a roof: an older roof with nothing under it reads as open.
pub fn shown(parts: &[Found], r: &Roof) -> usize {
    if r.attic.is_empty() && ceilings(parts, r).is_empty() { index("open") } else { index(&r.attic) }
}

/// The ceilings to take away and to lay for roof `r` (its `attic` already set). `mats` are the floor top,
/// rim and underside materials for a ceiling laid anew.
pub fn ceiling_change(parts: &[Found], walls: &[Wall], r: &Roof, group: &str, mats: (&str, &str, &str)) -> Result<(Vec<u64>, Vec<Built>), String> {
    let have = ceilings(parts, r);
    let (mut gone, mut add) = (Vec::new(), Vec::new());
    if r.attic == "open" {
        gone.extend(have.iter().map(|f| f.ent));
        return Ok((gone, add));
    }
    let shut = r.attic == "shut";
    // the attic floor takes the room's floor when it is walked on again
    let floor = parts
        .iter()
        .find_map(|f| match &f.built.part {
            Part::Slab(s) if s.kind == "floor" && f.built.group.as_deref() == Some(group) => Some(s.top.clone()),
            _ => None,
        })
        .unwrap_or_else(|| mats.0.to_string());
    if have.is_empty() {
        let level: Vec<Wall> = walls.iter().filter(|w| (w.top - r.zb).abs() < 1.0).cloned().collect();
        let at = room::inner_point(&r.rect);
        let loops = room::loops_at(&level, at);
        let (lp, ws) = loops.first().ok_or("под крышей нет замкнутых стен для потолка")?;
        let wl: Vec<&Wall> = ws.iter().map(|i| &level[*i]).collect();
        let base = wl.iter().map(|w| w.base).fold(f64::MIN, f64::max);
        let upper = wl.iter().all(|w| w.bottom >= w.base - 0.5);
        let top = if shut { geom::NODRAW.to_string() } else { floor };
        for p in room::fill(lp, &wl)? {
            add.push(room::slab("ceiling", p, base, r.zb, upper, &top, mats.1, mats.2, group));
        }
        return Ok((gone, add));
    }
    for f in have {
        let Part::Slab(s) = &f.built.part else { continue };
        let top = if shut {
            geom::NODRAW.to_string()
        } else if s.top == geom::NODRAW {
            floor.clone()
        } else {
            s.top.clone()
        };
        if top != s.top {
            let mut n = s.clone();
            n.top = top;
            gone.push(f.ent);
            add.push(Built { part: Part::Slab(n), group: f.built.group.clone() });
        }
    }
    Ok((gone, add))
}

/// Materials of the roof's own faces inside the attic: underside and gables' inner faces.
pub fn inside_mats(r: &Roof) -> (String, String) {
    if r.attic == "shut" { (geom::NODRAW.into(), geom::NODRAW.into()) } else { (r.under.clone(), r.inn.clone()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_older_roof_reads_as_an_attic() {
        assert_eq!(index(""), 0);
        assert_eq!(index("shut"), 1);
        assert_eq!(index("open"), 2);
        assert_eq!(index("bogus"), 0);
    }
}
