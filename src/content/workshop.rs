//! Models the map takes from workshop and addon packages (.gma) or from folders the project does not name. A player
//! without them sees an error model in their place, so the build says so and can put the files into the map instead.

use std::collections::{BTreeMap, BTreeSet};

use super::{import, Refs};
use crate::vfs::Vfs;

/// World key the author's «Не вкладывать» is saved under ("0"), so it survives a reopen. Without it the build
/// puts the models into the map; "1" of older maps means the same.
pub const KEY: &str = "rh_pack_workshop";

/// The build puts the map's workshop models into it.
pub fn packed(doc: &crate::doc::Doc) -> bool {
    doc.world_key(KEY).as_deref().map(str::trim) != Some("0")
}

#[derive(Clone, Debug, Default)]
pub struct Addon {
    pub title: String,
    pub things: usize,
    pub models: usize,
}

#[derive(Clone, Debug, Default)]
pub struct Report {
    /// Things on the map whose model comes from a package.
    pub things: usize,
    pub models: usize,
    /// Most used first.
    pub addons: Vec<Addon>,
    pub ids: Vec<u64>,
    /// Package files that would go into the map: the models, their parts, materials and textures.
    pub files: Vec<String>,
    pub bytes: u64,
    /// The build puts them into the map (unless the author chose «Не вкладывать»).
    pub packed: bool,
}

impl Report {
    pub fn line(&self) -> Option<String> {
        (self.things > 0).then(|| {
            format!(
                "{} из мастерской и чужих пакетов ({}): {}",
                crate::names::count(self.things, "модель", "модели", "моделей"),
                crate::names::count(self.addons.len(), "пакет", "пакета", "пакетов"),
                if self.packed { "сборка вложит их в карту, и аддоны игрокам не понадобятся" } else { "не вкладываются — у игроков без этих аддонов будет ошибка" }
            )
        })
    }

    pub fn json(&self) -> serde_json::Value {
        serde_json::json!({
            "things": self.things,
            "models": self.models,
            "addons": self.addons.iter().map(|a| serde_json::json!({"title": a.title, "things": a.things, "models": a.models})).collect::<Vec<_>>(),
            "files": self.files.len(),
            "bytes": self.bytes,
            "packed": self.packed,
            "line": self.line(),
        })
    }
}

fn add(vfs: &Vfs, rel: &str, files: &mut BTreeSet<String>, bytes: &mut u64) -> bool {
    match vfs.package_of(rel) {
        Some((_, len)) => {
            if files.insert(rel.to_string()) {
                *bytes += len;
            }
            true
        }
        None => false,
    }
}

fn material(vfs: &Vfs, m: &str, files: &mut BTreeSet<String>, bytes: &mut u64, depth: u32) {
    let rel = format!("materials/{m}.vmt");
    if depth > 4 || !add(vfs, &rel, files, bytes) {
        return;
    }
    let text = vfs.read(&rel).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    let (tex, include) = import::vmt_refs_with(&text, |r| vfs.exists(r));
    for t in tex {
        add(vfs, &format!("materials/{t}.vtf"), files, bytes);
    }
    if let Some(i) = include {
        material(vfs, &i, files, bytes, depth + 1);
    }
    for sub in import::vmt_materials(&text) {
        material(vfs, &sub, files, bytes, depth + 1);
    }
}

pub fn report(vfs: &Vfs, refs: &Refs, packed: bool) -> Report {
    let mut r = Report { packed, ..Default::default() };
    let mut by: BTreeMap<String, Addon> = BTreeMap::new();
    let mut files = BTreeSet::new();
    for (m, ids) in &refs.models {
        let Some((title, _)) = vfs.package_of(m) else { continue };
        r.models += 1;
        r.things += ids.len();
        r.ids.extend(ids);
        let a = by.entry(title.clone()).or_insert_with(|| Addon { title, ..Default::default() });
        a.things += ids.len();
        a.models += 1;
        add(vfs, m, &mut files, &mut r.bytes);
        let base = m.trim_end_matches(".mdl");
        for p in import::MODEL_PARTS {
            add(vfs, &format!("{base}.{p}"), &mut files, &mut r.bytes);
        }
        if let Some(h) = vfs.read(m).and_then(|b| import::mdl_head(&b).ok()) {
            for cands in h.textures {
                if let Some(c) = cands.iter().find(|c| vfs.exists(&format!("materials/{c}.vmt"))) {
                    material(vfs, c, &mut files, &mut r.bytes, 0);
                }
            }
        }
    }
    r.addons = by.into_values().collect();
    r.addons.sort_by(|a, b| b.things.cmp(&a.things).then_with(|| a.title.cmp(&b.title)));
    r.files = files.into_iter().collect();
    r
}
