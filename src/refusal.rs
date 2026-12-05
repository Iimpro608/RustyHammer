//! What a block says when a drag of its side or corner cannot be done, or can but is better not: one plain
//! sentence of what did not happen, why, and what to do instead. The grips show it red while dragging and leave
//! it in the status line when the button is let go.

use crate::reshape::Refusal;

/// Thinner than this a block cannot get: its two sides would meet and the game would drop it.
pub const MIN_THICK: f64 = 1.0;
/// Walls thinner than this let light through in the game; allowed, said once.
pub const THIN_WALL: f64 = 4.0;

pub const THIN: &str = "Грань так не встанет: блок не может стать тоньше 1 ед. — иначе игра его не построит. Удалите блок или тяните другую сторону.";
pub const LOST_SIDE: &str = "Грань так не встанет: соседняя грань исчезла бы или блок вывернулся бы наизнанку. Тяните меньше или разрежьте блок на части.";
pub const STRETCH_THROUGH: &str = "Так не растянуть: сторона прошла бы через противоположную, а тоньше 1 ед. блоки не бывают. Тяните в другую сторону или удалите лишние блоки.";
pub const THIN_WARN: &str = "Стена тоньше 4 ед.: в игре сквозь неё может просочиться свет. Так можно, но для стен лучше 8 ед. и толще.";

/// A corner drag the block refuses: the reason and what to do instead.
pub fn corner(r: &Refusal) -> String {
    format!("Вершину так не сдвинуть: {}. {}", r.text(), advice(r))
}

fn advice(r: &Refusal) -> &'static str {
    match r {
        Refusal::Merged => "Остановитесь раньше, не доводя её до соседней вершины.",
        Refusal::Flat => "Оставьте блоку хотя бы 1 ед. толщины или удалите его.",
        Refusal::Concave => "Игра строит только выпуклые блоки: тяните вершину наружу или разрежьте блок на части.",
        Refusal::NoBrush => "Землю правят кистью «Рельеф».",
        _ => "",
    }
}

/// How thick the solid is across side `side`: the span of its corners along that side's normal.
pub fn thickness(text: &str, side: usize) -> Option<f64> {
    let solid = crate::brushedit::parse(text)?;
    let (faces, _) = crate::brush::solid_faces(&solid);
    let n = faces.iter().find(|f| f.side_index == side)?.normal;
    let along: Vec<f64> = crate::reshape::corners(text).iter().map(|c| c[0] * n[0] + c[1] * n[1] + c[2] * n[2]).collect();
    if along.is_empty() {
        return None;
    }
    Some(along.iter().copied().fold(f64::MIN, f64::max) - along.iter().copied().fold(f64::MAX, f64::min))
}

/// Why side `side` cannot be pushed `dist` along its outward normal; None when it can.
pub fn face(text: &str, side: usize, dist: f64) -> Option<&'static str> {
    // pulled in past the opposite side, or nearly: the thickness is what runs out
    if thickness(text, side).is_some_and(|t| dist < 0.0 && t + dist < MIN_THICK) {
        return Some(THIN);
    }
    crate::brushedit::move_face(text, side, dist).is_none().then_some(LOST_SIDE)
}

/// A side pulled in to a thickness that works but lets light through; None for a usual one, or when the drag made
/// it no thinner than it was.
pub fn thin_after(text: &str, side: usize, dist: f64) -> Option<&'static str> {
    let t = thickness(text, side)?;
    (dist < 0.0 && t + dist < THIN_WALL && t + dist >= MIN_THICK).then_some(THIN_WARN)
}

static THIN_SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// True the first time in a session: the thin-wall word is a hint, not a nag on every drag.
pub fn first_thin_warning() -> bool {
    !THIN_SAID.swap(true, std::sync::atomic::Ordering::Relaxed)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube(lo: [f64; 3], hi: [f64; 3]) -> String {
        let mut n = 0;
        crate::brushedit::box_solid(lo, hi, "TOOLS/TOOLSNODRAW", || {
            n += 1;
            n
        })
    }

    #[test]
    fn a_side_pulled_through_says_how_thin_a_block_can_be() {
        let t = cube([0.0, 0.0, 0.0], [64.0, 64.0, 8.0]);
        let top = (0..6).find(|s| thickness(&t, *s).is_some_and(|x| (x - 8.0).abs() < 1e-6) && crate::brushedit::move_face(&t, *s, 1.0).is_some_and(|o| crate::reshape::corners(&o).iter().any(|c| c[2] > 8.5))).unwrap();
        assert_eq!(face(&t, top, -7.0), None);
        assert_eq!(face(&t, top, -8.0), Some(THIN));
        assert_eq!(face(&t, top, -20.0), Some(THIN));
        assert!(THIN.contains("тоньше 1 ед.") && THIN.contains("Удалите блок или тяните другую сторону"));
    }

    #[test]
    fn a_side_that_would_leave_less_than_a_unit_is_refused_even_when_the_shape_holds() {
        let t = cube([0.0, 0.0, 0.0], [64.0, 64.0, 1.5]);
        let top = (0..6).find(|s| crate::brushedit::move_face(&t, *s, 1.0).is_some_and(|o| crate::reshape::corners(&o).iter().any(|c| c[2] > 2.0))).unwrap();
        assert!(crate::brushedit::move_face(&t, top, -1.0).is_some());
        assert_eq!(face(&t, top, -1.0), Some(THIN));
        assert_eq!(face(&t, top, -0.5), None);
    }

    #[test]
    fn a_thin_wall_is_allowed_with_a_word() {
        let t = cube([0.0, 0.0, 0.0], [64.0, 64.0, 8.0]);
        let top = (0..6).find(|s| crate::brushedit::move_face(&t, *s, 1.0).is_some_and(|o| crate::reshape::corners(&o).iter().any(|c| c[2] > 8.5))).unwrap();
        assert_eq!(thin_after(&t, top, -2.0), None);
        assert_eq!(thin_after(&t, top, -5.0), Some(THIN_WARN));
        assert_eq!(thin_after(&t, top, -7.0), Some(THIN_WARN));
        assert_eq!(thin_after(&t, top, -8.0), None);
        assert_eq!(thin_after(&t, top, 3.0), None);
    }

    #[test]
    fn every_corner_refusal_says_why_and_what_to_do() {
        for r in [Refusal::Merged, Refusal::Flat, Refusal::Concave, Refusal::NoBrush] {
            let s = corner(&r);
            assert!(s.starts_with("Вершину так не сдвинуть: "), "{s}");
            assert!(s.contains(r.text()), "{s}");
            assert!(!advice(&r).is_empty(), "{r:?} has no advice");
        }
    }

    #[test]
    fn a_corner_pushed_into_its_neighbour_is_refused_with_the_plain_reason() {
        let t = cube([0.0, 0.0, 0.0], [64.0, 64.0, 64.0]);
        // a top corner dragged onto the next top corner
        let e = crate::reshape::move_corners(&t, &[[0.0, 0.0, 64.0]], &[[64.0, 0.0, 64.0]], || 500).unwrap_err();
        let s = corner(&e);
        assert!(s.starts_with("Вершину так не сдвинуть"), "{s}");
        assert!(s.ends_with('.'), "{s}");
    }
}
