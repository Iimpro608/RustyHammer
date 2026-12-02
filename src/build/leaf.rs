//! Door, window and gate leaves: a prop model standing in an opening, tied to it by the `rh_leaf` key
//! (the wall's ends and the opening's place). Whenever a wall is written again its leaves are matched
//! by that key: an unchanged leaf stays as it is, a moved one is replaced, a gone one removed.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use super::geom::{Opening, V2, Wall, add2, fmt, mul2};
use crate::doc::Ent;

pub const KEY: &str = "rh_leaf";

/// Model per opening kind; an arch has none. Only content the map mounts (hammer_game mount.cfg) can be
/// used: a model players do not have shows as an error. The door is Garry's Mod's own (garrysmod_dir.vpk),
/// the default of prop_door_rotating in its base.fgd: hinge at the model's origin, the leaf along +Y.
pub const MODELS: [(&str, &str); 3] = [
    ("door", DOOR_MODEL),
    ("window", "models/props/de_dust/du_window_6x8_shutters.mdl"),
    ("gate", "models/props/cs_militia/sheddoor01.mdl"),
];

pub const DOOR_MODEL: &str = "models/props_c17/door01_left.mdl";

/// Keys of a door that opens on use, from prop_door_rotating in Garry's Mod's bin/base.fgd: lever handle,
/// 90°, both ways, never closes by itself, «Use closes» (8192) so a second press shuts it.
pub const DOOR_KEYS: [(&str, &str); 9] = [
    ("hardware", "1"),
    ("distance", "90"),
    ("speed", "100"),
    ("returndelay", "-1"),
    ("opendir", "0"),
    ("spawnpos", "0"),
    ("forceclosed", "0"),
    ("dmg", "0"),
    ("spawnflags", "8192"),
];

/// The settings a person gave a leaf, kept when a moved wall writes it anew: everything but its place,
/// model and class, and its outputs.
pub fn carry(old: &Ent, mut new: Ent) -> Ent {
    if !old.class().eq_ignore_ascii_case(new.class()) {
        for k in ["targetname", "rh_name"] {
            if let Some(v) = old.get(k) {
                new.set(k, v.to_string());
            }
        }
        new.set_conn(&old.conn());
        return new;
    }
    let mut e = old.clone();
    for k in ["origin", "angles", "model", KEY] {
        match new.get(k) {
            Some(v) => e.set(k, v.to_string()),
            None => e.remove(k),
        }
    }
    e
}

pub fn model_for(kind: &str) -> Option<&'static str> {
    MODELS.iter().find(|m| m.0 == kind).map(|m| m.1)
}

type Box3 = ([f64; 3], [f64; 3]);

/// Bounds and whether the model is built as a static prop.
type Info = (Box3, bool);

/// Bounds of a model in its own space, read once per model.
pub fn model_box(vfs: &crate::vfs::Vfs, path: &str) -> Option<Box3> {
    model_info(vfs, path).map(|i| i.0)
}

fn model_info(vfs: &crate::vfs::Vfs, path: &str) -> Option<Info> {
    static CACHE: OnceLock<Mutex<HashMap<String, Option<Info>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    if let Some(b) = cache.lock().ok()?.get(path) {
        return *b;
    }
    let b = crate::model::load(vfs, path).ok().and_then(|m| {
        let mut lo = [f64::MAX; 3];
        let mut hi = [f64::MIN; 3];
        for p in m.meshes.iter().flat_map(|s| s.pos.iter()) {
            for i in 0..3 {
                lo[i] = lo[i].min(p[i] as f64);
                hi[i] = hi[i].max(p[i] as f64);
            }
        }
        (lo[0] <= hi[0]).then_some(((lo, hi), m.static_prop))
    });
    cache.lock().ok()?.insert(path.to_string(), b);
    b
}

/// Width across the opening and height of a leaf model: the long horizontal side is the width.
pub fn leaf_size(b: &Box3) -> (f64, f64) {
    let (dx, dy) = (b.1[0] - b.0[0], b.1[1] - b.0[1]);
    (dx.max(dy), b.1[2] - b.0[2])
}

/// Which opening a leaf belongs to: the wall's ends and storey, and the place along it. No two walls
/// share ends and storey (they would lie on each other), so the tag is unique and survives a replay.
pub fn tag(w: &Wall, o: &Opening) -> String {
    format!("{};{}", legacy_tag(w, o), fmt(w.base))
}

/// The tag written before it carried the storey; still matched when such a wall is rebuilt.
pub fn legacy_tag(w: &Wall, o: &Opening) -> String {
    format!("{},{};{},{};{}", fmt(w.a[0]), fmt(w.a[1]), fmt(w.b[0]), fmt(w.b[1]), fmt(o.at))
}

/// The prop for an opening's leaf: centred in the opening, its thin side across the wall, standing on
/// the sill.
pub fn leaf_ent(vfs: &crate::vfs::Vfs, w: &Wall, o: &Opening) -> Option<Ent> {
    let path = model_for(&o.kind)?;
    let (b, stat) = model_info(vfs, path)?;
    let (origin, yaw) = placement(w, o, &b);
    if o.kind == "door" {
        return Some(door_ent(path, origin, yaw as f32, &tag(w, o)));
    }
    // a model not built as a static prop cannot be one
    let mut e = crate::editor::new_prop(if stat { "prop_static" } else { "prop_dynamic" }, path, origin, [0.0, yaw as f32, 0.0], 0);
    e.set(KEY, tag(w, o));
    Some(e)
}

/// The leaf of a hole in a plain block: the same model and keys as a wall's, without the tag that ties it
/// to a wall of «Строить».
pub fn plain_leaf(vfs: &crate::vfs::Vfs, kind: &str, origin: [f32; 3], yaw: f64) -> Option<Ent> {
    let path = model_for(kind)?;
    let (_, stat) = model_info(vfs, path)?;
    if kind == "door" {
        let mut e = door_ent(path, origin, yaw as f32, "");
        e.remove(KEY);
        return Some(e);
    }
    Some(crate::editor::new_prop(if stat { "prop_static" } else { "prop_dynamic" }, path, origin, [0.0, yaw as f32, 0.0], 0))
}

/// Origin and yaw of a leaf model with bounds `b` in opening `o`.
pub(crate) fn placement(w: &Wall, o: &Opening, b: &Box3) -> ([f32; 3], f64) {
    let d = w.dir();
    let wall_yaw = d[1].atan2(d[0]).to_degrees();
    // the model's long horizontal axis goes along the wall
    let along_x = b.1[0] - b.0[0] >= b.1[1] - b.0[1];
    // turned round about its middle, the hinge goes to the other side of the opening
    let yaw = if along_x { wall_yaw } else { wall_yaw - 90.0 } + if o.flip { 180.0 } else { 0.0 };
    let c = [(b.0[0] + b.1[0]) / 2.0, (b.0[1] + b.1[1]) / 2.0];
    let (s, k) = yaw.to_radians().sin_cos();
    let cr = [c[0] * k - c[1] * s, c[0] * s + c[1] * k];
    let p: V2 = add2(w.a, mul2(d, o.at));
    let origin = [(p[0] - cr[0]) as f32, (p[1] - cr[1]) as f32, (w.base + o.z0 - b.0[2]) as f32];
    (origin, (yaw.rem_euclid(360.0) * 100.0).round() / 100.0)
}

pub fn door_ent(model: &str, origin: [f32; 3], yaw: f32, tag: &str) -> Ent {
    let mut e = Ent { kv: vec![("classname".into(), "prop_door_rotating".into()), ("angles".into(), crate::doc::fmt_vec3([0.0, yaw, 0.0])), ("model".into(), model.into()), ("skin".into(), "0".into())], subs: String::new() };
    for (k, v) in DOOR_KEYS {
        e.set(k, v);
    }
    e.set("origin", crate::doc::fmt_vec3(origin));
    e.set(KEY, tag);
    e
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_moved_door_keeps_what_was_set() {
        let old = {
            let mut e = door_ent(DOOR_MODEL, [0.0, 0.0, 54.25], 90.0, "a");
            e.set("opendir", "1");
            e.set("targetname", "dver_1");
            e.set_conn("\tconnections\n\t{\n\t\t\"OnFullyOpen\" \"lamp,TurnOn,,0,-1\"\n\t}\n");
            e
        };
        let new = door_ent(DOOR_MODEL, [64.0, 0.0, 54.25], 180.0, "b");
        let c = carry(&old, new);
        assert_eq!((c.get("origin"), c.get("angles"), c.get(KEY)), (Some("64 0 54.25"), Some("0 180 0"), Some("b")));
        assert_eq!((c.get("opendir"), c.get("targetname")), (Some("1"), Some("dver_1")));
        assert!(c.conn().contains("OnFullyOpen"));
        // an old decoration door becomes a working one and keeps only its name and outputs
        let mut deco = crate::editor::new_prop("prop_static", "models/props/cs_italy/it_doora.mdl", [0.0; 3], [0.0; 3], 0);
        deco.set("targetname", "x");
        let c = carry(&deco, door_ent(DOOR_MODEL, [1.0, 2.0, 3.0], 0.0, "t"));
        assert_eq!((c.class(), c.get("targetname"), c.get("hardware")), ("prop_door_rotating", Some("x"), Some("1")));
    }
}
