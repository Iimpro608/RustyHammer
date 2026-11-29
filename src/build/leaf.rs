//! Door, window and gate leaves: a prop model standing in an opening, tied to it by the `rh_leaf` key
//! (the wall's ends and the opening's place). Whenever a wall is written again its leaves are matched
//! by that key: an unchanged leaf stays as it is, a moved one is replaced, a gone one removed.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use super::geom::{Opening, V2, Wall, add2, fmt, mul2};
use crate::doc::Ent;

pub const KEY: &str = "rh_leaf";

/// Model per opening kind; an arch has none. Only content the map mounts (hammer_game mount.cfg) can be
/// used: a model players do not have shows as an error.
pub const MODELS: [(&str, &str); 3] = [
    ("door", "models/props/cs_italy/it_doora.mdl"),
    ("window", "models/props/de_dust/du_window_6x8_shutters.mdl"),
    ("gate", "models/props/cs_militia/sheddoor01.mdl"),
];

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
    let d = w.dir();
    let wall_yaw = d[1].atan2(d[0]).to_degrees();
    // the model's long horizontal axis goes along the wall
    let along_x = b.1[0] - b.0[0] >= b.1[1] - b.0[1];
    let yaw = if along_x { wall_yaw } else { wall_yaw - 90.0 };
    let c = [(b.0[0] + b.1[0]) / 2.0, (b.0[1] + b.1[1]) / 2.0];
    let (s, k) = yaw.to_radians().sin_cos();
    let cr = [c[0] * k - c[1] * s, c[0] * s + c[1] * k];
    let p: V2 = add2(w.a, mul2(d, o.at));
    let origin = [(p[0] - cr[0]) as f32, (p[1] - cr[1]) as f32, (w.base + o.z0 - b.0[2]) as f32];
    let yaw = (yaw.rem_euclid(360.0) * 100.0).round() / 100.0;
    // a model not built as a static prop cannot be one
    let mut e = crate::editor::new_prop(if stat { "prop_static" } else { "prop_dynamic" }, path, origin, [0.0, yaw as f32, 0.0], 0);
    e.set(KEY, tag(w, o));
    Some(e)
}
