//! «Крутится» and «Поворачивается»: a part that spins all the time or by a signal (func_rotating: a fan, a
//! wheel, a mill), and a part that turns by an angle about its middle and stops (func_door_rotating with its
//! origin in the middle: a valve, a turntable, a swing bridge). The axis is picked on rings drawn around the
//! part; the speed is said in turns per minute, the engine takes degrees per second.
//!
//! Axes are numbered as [`crate::mech::Motion::Turn`] numbers them: 0 up, 1 along X, 2 along Y.

use bevy::prelude::*;
use serde_json::json;

use crate::actions::ActionResult;
use crate::doc::Head;
use crate::editor::Editor;
use crate::mech;
use crate::outputs;

/// func_rotating: 1 Start ON, 2 Reverse Direction, 4 X Axis, 8 Y Axis, 64 Not Solid.
pub const SF_SPIN_ON: u32 = 1;
pub const SF_SPIN_REVERSE: u32 = 2;
pub const SF_SPIN_X: u32 = 4;
pub const SF_SPIN_Y: u32 = 8;
pub const SF_SPIN_NOT_SOLID: u32 = 64;

/// Degrees per second in one turn per minute.
pub const DEG_PER_RPM: f64 = 6.0;

pub fn is_spin(h: &Head) -> bool {
    h.class().eq_ignore_ascii_case("func_rotating")
}

/// A door-class part turning about its own middle: made so here, or a door of another map whose hinge stands
/// in the middle of its blocks.
pub fn is_turn(h: &Head, bx: Option<([f64; 3], [f64; 3])>) -> bool {
    if !h.class().eq_ignore_ascii_case("func_door_rotating") {
        return false;
    }
    match mech::mech_kind(h) {
        "turn" => true,
        "" => bx.is_some_and(|(lo, hi)| {
            let o = mech::num3(h, "origin");
            h.get("origin").is_some() && (0..3).all(|k| (o[k] - (lo[k] + hi[k]) / 2.0).abs() <= 1.0) && (0..3).filter(|k| hi[*k] - lo[*k] > 4.0).count() >= 2
        }),
        _ => false,
    }
}

pub fn axis(h: &Head) -> usize {
    let f = mech::flags(h);
    if is_spin(h) {
        if f & SF_SPIN_X != 0 {
            1
        } else if f & SF_SPIN_Y != 0 {
            2
        } else {
            0
        }
    } else if f & mech::SF_ROT_X != 0 {
        1
    } else if f & mech::SF_ROT_Y != 0 {
        2
    } else {
        0
    }
}

fn with_axis(h: &Head, a: usize) -> u32 {
    let f = mech::flags(h);
    if is_spin(h) {
        (f & !(SF_SPIN_X | SF_SPIN_Y)) | [0, SF_SPIN_X, SF_SPIN_Y][a.min(2)]
    } else {
        (f & !(mech::SF_ROT_X | mech::SF_ROT_Y)) | [0, mech::SF_ROT_X, mech::SF_ROT_Y][a.min(2)]
    }
}

/// The speed key: maxspeed of a spinning part, speed of a turning one.
pub fn speed_key(h: &Head) -> &'static str {
    if is_spin(h) { "maxspeed" } else { "speed" }
}

pub fn rpm(h: &Head) -> f64 {
    mech::num(h, speed_key(h), 100.0) / DEG_PER_RPM
}

/// Signed degrees per second a spinning part turns at, about [`axis`].
pub fn deg_per_s(h: &Head) -> f64 {
    let s = mech::num(h, "maxspeed", 100.0);
    if mech::flags(h) & SF_SPIN_REVERSE != 0 { -s } else { s }
}

pub fn axis_key(a: usize) -> &'static str {
    ["z", "x", "y"][a.min(2)]
}

pub fn axis_of(key: &str) -> Option<usize> {
    ["z", "x", "y"].iter().position(|k| *k == key)
}

/// The part turns about another axis now. One undo step.
pub fn set_axis(world: &mut World, id: u64, a: usize) -> ActionResult {
    let h = world.resource::<Editor>().doc.head(id).ok_or(format!("нет вещи {id}"))?;
    let bx = mech::brushes_of(world, id).1;
    if !is_spin(&h) && !is_turn(&h, bx) {
        return Err("Ось есть только у того, что крутится или поворачивается".into());
    }
    let mut n = h.clone();
    n.set("spawnflags", with_axis(&h, a).to_string());
    n.remove(mech::TILT_KEY);
    if n != h {
        outputs::apply_heads(world, "Ось", vec![(id, n)], None)?;
    }
    Ok(json!({"id": id, "axis": axis_key(a)}))
}

/// Points of the ring about axis `a` through `c` with radius `r` (Source).
pub fn ring(c: [f64; 3], r: f64, a: usize, n: usize) -> Vec<[f64; 3]> {
    (0..=n)
        .map(|i| {
            let t = i as f64 / n as f64 * std::f64::consts::TAU;
            let (s, co) = (t.sin() * r, t.cos() * r);
            match a {
                0 => [c[0] + co, c[1] + s, c[2]],
                1 => [c[0], c[1] + co, c[2] + s],
                _ => [c[0] + co, c[1], c[2] + s],
            }
        })
        .collect()
}

/// The ring a ray passes nearest, when it passes close enough: a little more slack far away.
pub fn ring_at(c: [f64; 3], r: f64, o: [f64; 3], d: [f64; 3]) -> Option<usize> {
    let dl = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt().max(1e-9);
    let d = d.map(|x| x / dl);
    let mut best: Option<(usize, f64)> = None;
    for a in 0..3 {
        for p in ring(c, r, a, 96) {
            let w = [p[0] - o[0], p[1] - o[1], p[2] - o[2]];
            let t = w[0] * d[0] + w[1] * d[1] + w[2] * d[2];
            if t <= 0.0 {
                continue;
            }
            let off = [w[0] - d[0] * t, w[1] - d[1] * t, w[2] - d[2] * t];
            let dist = (off[0] * off[0] + off[1] * off[1] + off[2] * off[2]).sqrt();
            let slack = (6.0f64).max(t * 0.012);
            if dist <= slack && best.is_none_or(|b| dist / slack < b.1) {
                best = Some((a, dist / slack));
            }
        }
    }
    best.map(|b| b.0)
}

/// The middle the part turns about and the rings' radius, from its blocks.
pub fn rings_of(h: &Head, lo: [f64; 3], hi: [f64; 3]) -> ([f64; 3], f64) {
    let c = if h.get("origin").is_some() { mech::num3(h, "origin") } else { [0, 1, 2].map(|k| (lo[k] + hi[k]) / 2.0) };
    let r = (0..3).map(|k| (hi[k] - lo[k]).powi(2)).sum::<f64>().sqrt() / 2.0 + 12.0;
    (c, r)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn h(kv: &[(&str, &str)]) -> Head {
        Head { kv: kv.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect(), conn: String::new() }
    }

    #[test]
    fn axes_and_speed() {
        let fan = h(&[("classname", "func_rotating"), ("spawnflags", "5"), ("maxspeed", "60")]);
        assert_eq!(axis(&fan), 1);
        assert_eq!(rpm(&fan), 10.0);
        assert_eq!(with_axis(&fan, 2), 9);
        // a fan one walks through keeps that when its axis changes
        let open = h(&[("classname", "func_rotating"), ("spawnflags", "69")]);
        assert_eq!(with_axis(&open, 0), 65);
        assert_eq!(with_axis(&open, 0) & SF_SPIN_NOT_SOLID, SF_SPIN_NOT_SOLID);
        let valve = h(&[("classname", "func_door_rotating"), ("spawnflags", "288"), ("origin", "8 8 8"), (mech::MECH_KEY, "turn")]);
        assert!(is_turn(&valve, None));
        assert_eq!(with_axis(&valve, 1), 288 | mech::SF_ROT_X);
        let door = h(&[("classname", "func_door_rotating"), ("origin", "0 4 56")]);
        assert!(!is_turn(&door, Some(([0.0, 0.0, 0.0], [64.0, 8.0, 112.0]))));
        let turntable = h(&[("classname", "func_door_rotating"), ("origin", "32 32 4")]);
        assert!(is_turn(&turntable, Some(([0.0, 0.0, 0.0], [64.0, 64.0, 8.0]))));
    }

    #[test]
    fn a_ray_finds_its_ring() {
        let c = [0.0, 0.0, 0.0];
        // looking down onto the ring about the up axis, where no other ring passes
        assert_eq!(ring_at(c, 50.0, [35.355, 35.355, 500.0], [0.0, 0.0, -1.0]), Some(0));
        // looking along X through (0, 30, 40): only the ring about X lies there
        assert_eq!(ring_at(c, 50.0, [-500.0, 30.0, 40.0], [1.0, 0.0, 0.0]), Some(1));
        assert_eq!(ring_at(c, 50.0, [-500.0, 200.0, 200.0], [1.0, 0.0, 0.0]), None);
    }
}
