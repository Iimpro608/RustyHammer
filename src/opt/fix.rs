//! «Отдельной моделью»: brushes of a func_detail move into a func_brush of their own. vbsp++ patches
//! t-junctions only between faces of the world model, so the piece stops costing seam indices; faces and
//! vertices grow instead. The check build compiles the document before and after with vbsp alone, so the
//! owner sees the real numbers and any leak before anything changes.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use bevy::prelude::*;
use serde_json::{Value, json};

use crate::brushedit;
use crate::doc::{Doc, SolidOwner};
use crate::editor::{self, Editor};

pub const LABEL: &str = "Отдельной моделью";

/// Keys a func_brush needs to stand, block and cast lightmap shadows like the func_detail it was.
const BRUSH_KEYS: [(&str, &str); 6] = [
    ("spawnflags", "2"),
    ("Solidity", "2"),
    ("solidbsp", "0"),
    ("vrad_brush_cast_shadows", "1"),
    ("rendermode", "0"),
    ("renderamt", "255"),
];

/// Lumps the result shows, in this order: (lump, words).
pub const SHOWN: [(&str, &str); 5] = [
    ("primindices", "Швы"),
    ("faces", "Грани"),
    ("vertexes", "Вершины"),
    ("models", "Отдельные модели"),
    ("brushes", "Браши"),
];

#[derive(Clone, Debug)]
pub struct Checked {
    pub before: HashMap<&'static str, f64>,
    pub after: HashMap<&'static str, f64>,
    /// The change opens a leak the map did not have.
    pub leaked: bool,
    pub sec: f64,
}

type Slot = Arc<Mutex<Option<Result<Checked, String>>>>;

pub struct Fix {
    pub piece: usize,
    /// Brushes that move: the piece's brushes that belong to a brush entity.
    pub ids: Vec<u64>,
    pub est: f64,
    job: Option<(Slot, Instant)>,
    pub checked: Option<Result<Checked, String>>,
}

impl Fix {
    pub fn new(piece: usize, ids: Vec<u64>, est: f64) -> Fix {
        Fix { piece, ids, est, job: None, checked: None }
    }
    pub fn checking(&self) -> Option<f32> {
        self.job.as_ref().map(|(_, t)| t.elapsed().as_secs_f32())
    }
    pub fn json(&self) -> Value {
        json!({
            "piece": self.piece, "brushes": self.ids.len(), "est": self.est.round(),
            "checking": self.job.is_some(),
            "checked": self.checked.as_ref().map(|r| match r {
                Ok(c) => json!({
                    "before": SHOWN.iter().map(|(k, _)| (k.to_string(), json!(c.before.get(k)))).collect::<serde_json::Map<_, _>>(),
                    "after": SHOWN.iter().map(|(k, _)| (k.to_string(), json!(c.after.get(k)))).collect::<serde_json::Map<_, _>>(),
                    "leaked": c.leaked, "sec": c.sec,
                }),
                Err(e) => json!({"error": e}),
            }),
        })
    }
}

/// The piece's brushes that can move: those of brush entities. World brushes stay, they may seal the map.
pub fn movable(doc: &Doc, solids: &[u64]) -> Vec<u64> {
    solids.iter().copied().filter(|id| matches!(doc.solid_owner(*id), Some(o) if o.entity().is_some())).collect()
}

/// Brush changes for one undo step: each brush leaves its entity and comes back under a new id in a
/// func_brush made for that entity, which keeps the entity's other keys (a built part stays that part).
pub fn to_model(doc: &mut Doc, ids: &[u64]) -> Result<Vec<(u64, Option<String>, SolidOwner)>, String> {
    let mut out = Vec::with_capacity(ids.len() * 2);
    let mut made: HashMap<u64, (u64, Vec<(String, String)>, String)> = HashMap::new();
    for &id in ids {
        let own = doc.solid_owner(id).cloned().ok_or_else(|| format!("браш {id} уже убран"))?;
        let src = own.entity().ok_or_else(|| format!("браш {id} мировой"))?;
        let text = doc.solid(id).ok_or_else(|| format!("браш {id} уже убран"))?.to_string();
        if !made.contains_key(&src) {
            let mut kv: Vec<(String, String)> = doc.owner_kv(&own).unwrap_or_default().into_iter().filter(|(k, _)| !k.eq_ignore_ascii_case("id") && !k.eq_ignore_ascii_case("classname")).collect();
            kv.insert(0, ("classname".into(), "func_brush".into()));
            for (k, v) in BRUSH_KEYS {
                if !kv.iter().any(|(a, _)| a.eq_ignore_ascii_case(k)) {
                    kv.push((k.into(), v.into()));
                }
            }
            let conn = doc.owner_conn(&own);
            let eid = doc.alloc_id();
            made.insert(src, (eid, kv, conn));
        }
        let (eid, kv, conn) = made[&src].clone();
        let (fresh, nid) = brushedit::renumber(&text, || doc.alloc_id());
        out.push((id, None, own));
        out.push((nid, Some(fresh), SolidOwner::New { id: eid, kv, conn }));
    }
    Ok(out)
}

pub fn apply(world: &mut World, ids: &[u64]) -> Result<usize, String> {
    let changes = {
        let mut ed = world.resource_mut::<Editor>();
        to_model(&mut ed.doc, ids)?
    };
    let n = changes.len() / 2;
    editor::apply_mixed(world, LABEL, Vec::new(), changes)?;
    Ok(n)
}

fn run_check(python: &Path, script: &Path, vmf: &Path, dir: &Path) -> Result<(HashMap<&'static str, f64>, bool), String> {
    let (code, lines) = crate::owner::run(python, script, &["check", &vmf.display().to_string(), &dir.display().to_string()])?;
    let last = lines.iter().rev().find(|l| l.trim_start().starts_with('{')).cloned().unwrap_or_default();
    let v: Value = serde_json::from_str(&last).map_err(|_| format!("проверка не ответила (код {code}): {}", lines.iter().rev().take(3).cloned().collect::<Vec<_>>().join(" | ")))?;
    let leaked = v["leaked"].as_bool().unwrap_or(false);
    if v["exit"].as_i64() != Some(0) && !leaked {
        return Err(format!("vbsp остановился (код {}), журнал: {}", v["exit"], dir.join("vbsp.log").display()));
    }
    let lb = crate::limits::read_last(dir);
    if let Some(e) = lb.error {
        if !leaked {
            return Err(e);
        }
    }
    Ok((lb.values, leaked))
}

/// Compiles the document as it is and with the change, in `out`/check, on a thread.
pub fn start_check(world: &mut World, fix: &mut Fix) -> Result<(), String> {
    let paths = &world.resource::<crate::AppPaths>().0;
    let (python, script) = (paths.python.clone(), paths.edits_py.clone());
    let dir: PathBuf = crate::limits::out_dir(paths).join("check");
    let ed = world.get_resource::<Editor>().ok_or("карта ещё не открыта")?;
    let text = ed.doc.render();
    let path = ed.doc.path.clone();
    let ids = fix.ids.clone();
    let slot: Slot = Arc::new(Mutex::new(None));
    let s2 = slot.clone();
    std::thread::Builder::new()
        .name("wfedit-fixcheck".into())
        .spawn(move || {
            let t = Instant::now();
            let r = (|| {
                std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
                let mut d = Doc::from_text(path, text.clone())?;
                for (id, t, o) in to_model(&mut d, &ids)? {
                    if d.solid_owner(id).is_some() {
                        d.put_solid(id, t)?;
                    } else if let Some(t) = t {
                        d.add_solid(id, t, o)?;
                    }
                }
                let (bv, av) = (dir.join("before.vmf"), dir.join("after.vmf"));
                std::fs::write(&bv, &text).map_err(|e| e.to_string())?;
                std::fs::write(&av, d.render()).map_err(|e| e.to_string())?;
                let (before, leak0) = run_check(&python, &script, &bv, &dir.join("before"))?;
                let (after, leak1) = run_check(&python, &script, &av, &dir.join("after"))?;
                Ok(Checked { before, after, leaked: leak1 && !leak0, sec: (t.elapsed().as_secs_f64() * 10.0).round() / 10.0 })
            })();
            if let Err(e) = &r {
                crate::wlog!("отдельной моделью: проверка не удалась: {e}");
            }
            *s2.lock().unwrap() = Some(r);
        })
        .map_err(|e| e.to_string())?;
    fix.job = Some((slot, Instant::now()));
    fix.checked = None;
    Ok(())
}

/// Picks up a finished check.
pub fn poll(fix: &mut Fix) {
    let Some((slot, _)) = &fix.job else { return };
    let Some(r) = slot.lock().unwrap().take() else { return };
    if let Ok(c) = &r {
        crate::wlog!(
            "отдельной моделью: швы {:?} → {:?}, грани {:?} → {:?}, утечка {}, {} с",
            c.before.get("primindices"),
            c.after.get("primindices"),
            c.before.get("faces"),
            c.after.get("faces"),
            c.leaked,
            c.sec
        );
    }
    fix.checked = Some(r);
    fix.job = None;
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAP: &str = "versioninfo\n{\n\t\"editorversion\" \"400\"\n}\nworld\n{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n\tsolid\n\t{\n\t\t\"id\" \"2\"\n\t}\n}\nentity\n{\n\t\"id\" \"9\"\n\t\"classname\" \"func_detail\"\n\t\"rh_part\" \"wall w=64\"\n\tsolid\n\t{\n\t\t\"id\" \"10\"\n\t\tside\n\t\t{\n\t\t\t\"id\" \"11\"\n\t\t}\n\t}\n\tsolid\n\t{\n\t\t\"id\" \"12\"\n\t}\n}\ncameras\n{\n\t\"activecamera\" \"-1\"\n}\n";

    #[test]
    fn brushes_move_into_a_func_brush_and_back() {
        let mut d = Doc::from_text(PathBuf::from("t.vmf"), MAP.into()).unwrap();
        let ids = movable(&d, &[2, 10]);
        assert_eq!(ids, vec![10], "world brushes stay");
        let ch = to_model(&mut d, &ids).unwrap();
        assert_eq!(ch.len(), 2);
        for (id, t, o) in ch.clone() {
            if d.solid_owner(id).is_some() {
                d.put_solid(id, t).unwrap();
            } else {
                d.add_solid(id, t.unwrap(), o).unwrap();
            }
        }
        let out = d.render();
        assert!(out.contains("\"classname\" \"func_brush\""), "{out}");
        assert!(out.contains("\"rh_part\" \"wall w=64\""), "the part keeps its key");
        assert!(out.contains("\"vrad_brush_cast_shadows\" \"1\""));
        assert!(out.contains("\"classname\" \"func_detail\""), "the other brush keeps the old entity");
        // undo: the old brushes back, the new ones gone
        for (id, _, o) in ch {
            if id == 10 {
                d.put_solid(id, Some(MAP_SOLID.into())).unwrap();
            } else {
                let _ = o;
                d.put_solid(id, None).unwrap();
            }
        }
        assert_eq!(d.render(), MAP, "undo gives the file back byte for byte");
    }

    const MAP_SOLID: &str = "\tsolid\n\t{\n\t\t\"id\" \"10\"\n\t\tside\n\t\t{\n\t\t\t\"id\" \"11\"\n\t\t}\n\t}\n";
}
