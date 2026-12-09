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

/// Open or shut, the gables close the ends: open, the room would see out; shut, the outside would see the
/// nodraw underside.
pub fn needs_gables(code: &str) -> bool {
    code == "open" || code == "shut"
}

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
        // a ceiling laid again would come back without them
        if have.iter().any(|f| matches!(&f.built.part, Part::Slab(s) if !s.holes.is_empty())) {
            return Err("в потолке под крышей люк или лестница — уберите их, чтобы открыть комнату до крыши".into());
        }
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

    fn roof(attic: &str) -> Roof {
        Roof {
            shape: "gable".into(),
            rect: vec![[0.0, 0.0], [256.0, 0.0], [256.0, 192.0], [0.0, 192.0]],
            side: 0,
            zb: 128.0,
            pitch: 35.0,
            over: 16.0,
            thick: 8.0,
            wt: 12.0,
            fill: false,
            stop: vec![],
            roof: "R".into(),
            under: "U".into(),
            edge: "E".into(),
            out: "O".into(),
            inn: "I".into(),
            attic: attic.into(),
            holes: vec![], glass: String::new(), frame: String::new(), tops: vec![],
        }
    }

    fn ceiling(holes: Vec<Vec<[f64; 2]>>) -> Found {
        let s = super::super::parts::Slab { kind: "ceiling".into(), poly: vec![[6.0, 6.0], [250.0, 6.0], [250.0, 186.0], [6.0, 186.0]], z0: 118.0, z1: 126.0, top: "F".into(), bottom: "C".into(), rim: "E".into(), holes, ladders: vec![] };
        Found { ent: 7, solids: vec![], built: Built { part: Part::Slab(s), group: Some("r1".into()) } }
    }

    #[test]
    fn open_takes_the_ceiling_and_shut_hides_its_top() {
        let parts = vec![ceiling(vec![])];
        let (gone, add) = ceiling_change(&parts, &[], &roof("open"), "r1", ("F", "E", "C")).unwrap();
        assert_eq!((gone, add.len()), (vec![7], 0));
        let (gone, add) = ceiling_change(&parts, &[], &roof("shut"), "r1", ("F", "E", "C")).unwrap();
        assert_eq!(gone, vec![7]);
        assert!(matches!(&add[0].part, Part::Slab(s) if s.top == geom::NODRAW && s.holes.is_empty()));
        // a ceiling one floor lower is not under this roof
        let mut low = roof("open");
        low.zb = 256.0;
        assert!(ceiling_change(&parts, &[], &low, "r1", ("F", "E", "C")).unwrap().0.is_empty());
        // a hatch would be lost with the ceiling
        let holed = vec![ceiling(vec![vec![[40.0, 40.0], [80.0, 40.0], [80.0, 80.0], [40.0, 80.0]]])];
        assert!(ceiling_change(&holed, &[], &roof("open"), "r1", ("F", "E", "C")).is_err());
        assert!(needs_gables("open") && needs_gables("shut") && !needs_gables(""));
    }

    #[test]
    fn an_older_roof_reads_as_an_attic() {
        assert_eq!(index(""), 0);
        assert_eq!(index("shut"), 1);
        assert_eq!(index("open"), 2);
        assert_eq!(index("bogus"), 0);
    }
}
