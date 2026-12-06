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

/// Keys a func_brush needs to block and cast lightmap shadows like the func_detail it was; nothing that would let it
/// move, hide or switch off. Lightmap scales stay on the sides.
const BRUSH_KEYS: [(&str, &str); 4] = [
    ("spawnflags", "2"),
    ("Solidity", "2"),
    ("solidbsp", "0"),
    ("vrad_brush_cast_shadows", "1"),
];

/// A limit past this share after the change is named in the panel.
const NEAR: f64 = 0.9;
const MODELS_SAFE: f64 = 1024.0;

/// Lumps the result shows, in this order: (lump, words).
pub const SHOWN: [(&str, &str); 6] = [
    ("primindices", "Швы"),
    ("faces", "Грани"),
    ("vertexes", "Вершины"),
    ("models", "Отдельные модели"),
    ("entities", "Сущности"),
    ("brushes", "Блоки"),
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
    /// Document revision the check was made on: a later edit needs a new check.
    pub rev: Option<u64>,
}

impl Fix {
    pub fn new(piece: usize, ids: Vec<u64>, est: f64) -> Fix {
        Fix { piece, ids, est, job: None, checked: None, rev: None }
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

/// The piece's brushes that can move: those of func_detail entities, and none touching an areaportal brush.
/// World brushes stay, they may seal the map.
pub fn movable(doc: &Doc, solids: &[u64]) -> Vec<u64> {
    let class = |o: &SolidOwner| doc.owner_kv(o).and_then(|kv| kv.into_iter().find(|(k, _)| k.eq_ignore_ascii_case("classname")).map(|(_, v)| v.to_ascii_lowercase()));
    let bounds = |id: u64, o: &SolidOwner| {
        let text = doc.solid(id)?.to_string();
        super::heavy::parse_solid(&super::heavy::SolidIn { id, owner: o.entity().unwrap_or(0), class: String::new(), text }).map(|g| (g.lo, g.hi))
    };
    let portals: Vec<_> = doc
        .solids()
        .filter(|(_, o)| class(o).is_some_and(|c| c.starts_with("func_areaportal")))
        .filter_map(|(id, o)| bounds(id, o))
        .collect();
    solids
        .iter()
        .copied()
        .filter(|&id| {
            let Some(o) = doc.solid_owner(id) else { return false };
            if class(o).as_deref() != Some("func_detail") {
                return false;
            }
            let Some((lo, hi)) = bounds(id, o) else { return false };
            !portals.iter().any(|(a, b)| (0..3).all(|k| lo[k] <= b[k] + 1.0 && a[k] <= hi[k] + 1.0))
        })
        .collect()
}

/// What the check says about applying: (limits the change brings near their end, why it must not be applied).
pub fn verdict(c: &Checked) -> (Vec<String>, Option<String>) {
    let mut near = Vec::new();
    let mut refuse = None;
    if c.leaked {
        refuse = Some("с этой правкой карта протекает наружу".to_string());
    }
    // The GMod engine takes 4096 brush models, but tools and addons built for the SDK's 1024 still meet these maps.
    if let Some(&m) = c.after.get("models") {
        if m >= MODELS_SAFE * NEAR {
            refuse.get_or_insert(format!("частей из блоков станет {} — близко к 1024, на которые рассчитаны инструменты Source SDK", crate::limits::fmt_n(m)));
        }
    }
    for d in crate::limits::DEFS {
        let (Some(lim), Some(&b), Some(&a)) = (d.limit, c.before.get(d.id), c.after.get(d.id)) else { continue };
        let lim = lim as f64;
        if a > lim && a > b {
            refuse.get_or_insert(format!("{}: станет {} из {}", d.title, crate::limits::fmt_n(a), crate::limits::fmt_n(lim)));
        } else if a >= lim * NEAR && a > b {
            near.push(format!("{}: станет {:.0} % предела ({} из {})", d.title, a / lim * 100.0, crate::limits::fmt_n(a), crate::limits::fmt_n(lim)));
        }
    }
    (near, refuse)
}

/// Whether «Применить» may go: a check of this very document, finished, with nothing that refuses it.
pub fn ready(f: &Fix, rev: u64) -> Result<(), String> {
    if f.checking().is_some() {
        return Err("идёт проверка".into());
    }
    match &f.checked {
        Some(Ok(c)) if f.rev == Some(rev) => match verdict(c).1 {
            Some(why) => Err(why),
            None => Ok(()),
        },
        Some(Ok(_)) => Err("карта изменилась после проверки — проверьте снова".into()),
        Some(Err(e)) => Err(e.clone()),
        None => Err("сначала «Проверить сборкой»".into()),
    }
}

/// Brush changes for one undo step: each brush leaves its entity and comes back under a new id in a
/// func_brush made for that entity, which keeps the entity's other keys (a built part stays that part).
pub fn to_model(doc: &mut Doc, ids: &[u64]) -> Result<Vec<(u64, Option<String>, SolidOwner)>, String> {
    let mut out = Vec::with_capacity(ids.len() * 2);
    let mut made: HashMap<u64, (u64, Vec<(String, String)>, String)> = HashMap::new();
    for &id in ids {
        let own = doc.solid_owner(id).cloned().ok_or_else(|| format!("блок {id} уже убран"))?;
        let src = own.entity().ok_or_else(|| format!("блок {id} мировой"))?;
        let text = doc.solid(id).ok_or_else(|| format!("блок {id} уже убран"))?.to_string();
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
    crate::collab::client::allow_edit(world)?;
    if crate::collab::client::waiting_for_ids(world) {
        return Err(crate::collab::client::WAIT_IDS.into());
    }
    let changes = {
        let mut ed = world.resource_mut::<Editor>();
        to_model(&mut ed.doc, ids)?
    };
    let n = changes.len() / 2;
    editor::apply_mixed(world, LABEL, Vec::new(), changes)?;
    Ok(n)
}

/// How a check build compiles: the working copy through edits.py, any other map with its project's own vbsp.
pub(super) enum Checker {
    Wf { python: PathBuf, script: PathBuf },
    Plain(crate::plainbuild::Setup),
}

pub(super) fn run_check(how: &Checker, vmf: &Path, dir: &Path) -> Result<(HashMap<&'static str, f64>, bool), String> {
    let (exit, leaked) = match how {
        Checker::Wf { python, script } => {
            let (code, lines) = crate::owner::run(python, script, &["check", &vmf.display().to_string(), &dir.display().to_string()])?;
            let last = lines.iter().rev().find(|l| l.trim_start().starts_with('{')).cloned().unwrap_or_default();
            let v: Value = serde_json::from_str(&last).map_err(|_| format!("проверка не ответила (код {code}): {}", lines.iter().rev().take(3).cloned().collect::<Vec<_>>().join(" | ")))?;
            (v["exit"].as_i64().unwrap_or(-1), v["leaked"].as_bool().unwrap_or(false))
        }
        Checker::Plain(setup) => {
            let _ = std::fs::remove_dir_all(dir);
            std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
            let at = dir.join(format!("{}.vmf", crate::limits::TEST_NAME));
            std::fs::copy(vmf, &at).map_err(|e| format!("{}: {e}", at.display()))?;
            let (code, lines) = crate::plainbuild::vbsp_only(setup, &at)?;
            (code as i64, lines.iter().any(|l| l.to_ascii_lowercase().contains("leaked")))
        }
    };
    if exit != 0 && !leaked {
        return Err(format!("vbsp остановился (код {exit}), журнал: {}", dir.join("vbsp.log").display()));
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
/// How this map is check-built, and the folder under its build output where check builds go.
pub(super) fn checker(world: &World) -> Result<(Checker, PathBuf), String> {
    Ok(if crate::app::is_plain(world) {
        let (_, s) = crate::plainbuild::current(world).ok_or("карта ещё не открыта")?;
        let s = s.map_err(|m| m.iter().map(|m| m.ru.clone()).collect::<Vec<_>>().join(" "))?;
        let dir = s.out.join("check");
        (Checker::Plain(s), dir)
    } else {
        let paths = &world.resource::<crate::AppPaths>().0;
        (Checker::Wf { python: paths.python.clone(), script: paths.edits_py.clone() }, crate::limits::out_dir(paths).join("check"))
    })
}

pub fn start_check(world: &mut World, fix: &mut Fix) -> Result<(), String> {
    let (how, dir) = checker(world)?;
    let ed = world.get_resource::<Editor>().ok_or("карта ещё не открыта")?;
    let rev = ed.revision;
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
                let (before, leak0) = run_check(&how, &bv, &dir.join("before"))?;
                let (after, leak1) = run_check(&how, &av, &dir.join("after"))?;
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
    fix.rev = Some(rev);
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
        let ids = vec![10];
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

    fn cube(id: u64, lo: [f64; 3], hi: [f64; 3], mat: &str) -> String {
        let (a, b) = (lo, hi);
        let planes = [
            format!("({} {} {}) ({} {} {}) ({} {} {})", a[0], b[1], b[2], b[0], b[1], b[2], b[0], a[1], b[2]),
            format!("({} {} {}) ({} {} {}) ({} {} {})", a[0], a[1], a[2], b[0], a[1], a[2], b[0], b[1], a[2]),
            format!("({} {} {}) ({} {} {}) ({} {} {})", a[0], b[1], b[2], a[0], a[1], b[2], a[0], a[1], a[2]),
            format!("({} {} {}) ({} {} {}) ({} {} {})", b[0], b[1], a[2], b[0], a[1], a[2], b[0], a[1], b[2]),
            format!("({} {} {}) ({} {} {}) ({} {} {})", b[0], b[1], b[2], a[0], b[1], b[2], a[0], b[1], a[2]),
            format!("({} {} {}) ({} {} {}) ({} {} {})", b[0], a[1], a[2], a[0], a[1], a[2], a[0], a[1], b[2]),
        ];
        let mut s = format!("\tsolid\n\t{{\n\t\t\"id\" \"{id}\"\n");
        for (k, p) in planes.iter().enumerate() {
            s += &format!("\t\tside\n\t\t{{\n\t\t\t\"id\" \"{}\"\n\t\t\t\"plane\" \"{p}\"\n\t\t\t\"material\" \"{mat}\"\n\t\t}}\n", id * 10 + k as u64);
        }
        s + "\t}\n"
    }

    #[test]
    fn only_func_detail_away_from_areaportals_moves() {
        let ent = |id: u64, class: &str, solids: String| format!("entity\n{{\n\t\"id\" \"{id}\"\n\t\"classname\" \"{class}\"\n{solids}}}\n");
        let text = format!(
            "world\n{{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n{}}}\n{}{}{}",
            cube(2, [0.0, -512.0, 0.0], [64.0, -448.0, 64.0], "WOOD/A"),
            ent(100, "func_detail", cube(101, [0.0; 3], [64.0; 3], "WOOD/A") + &cube(102, [512.0, 0.0, 0.0], [576.0, 64.0, 64.0], "WOOD/A")),
            ent(200, "func_areaportal", cube(201, [576.0, 0.0, 0.0], [584.0, 64.0, 64.0], "TOOLS/TOOLSAREAPORTAL")),
            ent(300, "func_door", cube(301, [0.0, 512.0, 0.0], [64.0, 576.0, 64.0], "WOOD/A")),
        );
        let d = Doc::from_text(PathBuf::from("t.vmf"), text).unwrap();
        assert_eq!(movable(&d, &[2, 101, 102, 301]), vec![101], "the world, the brush at the areaportal and the door stay");
    }

    #[test]
    fn apply_waits_for_a_check_of_this_revision() {
        let mut f = Fix::new(0, vec![1], 10.0);
        assert!(ready(&f, 5).is_err(), "no check yet");
        let vals = |seams: f64, verts: f64| HashMap::from([("primindices", seams), ("vertexes", verts)]);
        f.checked = Some(Ok(Checked { before: vals(64_000.0, 52_000.0), after: vals(59_000.0, 53_000.0), leaked: false, sec: 1.0 }));
        f.rev = Some(5);
        assert!(ready(&f, 5).is_ok());
        assert!(ready(&f, 6).is_err(), "an edit after the check needs a new one");
        f.checked = Some(Ok(Checked { before: vals(64_000.0, 58_000.0), after: vals(59_000.0, 60_000.0), leaked: false, sec: 1.0 }));
        let (near, refuse) = verdict(f.checked.as_ref().unwrap().as_ref().unwrap());
        assert!(refuse.is_none() && near.len() == 1 && near[0].starts_with("Вершины"), "{near:?}");
        f.checked = Some(Ok(Checked { before: vals(64_000.0, 65_000.0), after: vals(59_000.0, 66_000.0), leaked: false, sec: 1.0 }));
        assert!(ready(&f, 5).is_err(), "past a limit");
        f.checked = Some(Ok(Checked { before: vals(64_000.0, 52_000.0), after: vals(59_000.0, 53_000.0), leaked: true, sec: 1.0 }));
        assert!(ready(&f, 5).is_err(), "a leak");
    }

    const MAP_SOLID: &str ="\tsolid\n\t{\n\t\t\"id\" \"10\"\n\t\tside\n\t\t{\n\t\t\t\"id\" \"11\"\n\t\t}\n\t}\n";
}
