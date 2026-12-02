//! «Отдать карту товарищу»: one zip with the map as it is on screen, the files beside it and every pack it takes
//! things from, for someone who edits the map with you. Dropped on their editor, the packs join their library (a pack
//! they already have only gains files) and the map opens from their own maps folder.
//!
//! Inside: `rhmap.json` (what it is and which folder holds which pack), `map/<name>.vmf` with its groups and its
//! note of packs, `packs/<n>/pack.json` and the pack's files at their game paths.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::library::{self, Manifest, Merged, ZipSrc};

pub const ABOUT: &str = "rhmap.json";
/// Bumped only when an older editor could not read the archive right; it then refuses and says why.
pub const FORMAT: u32 = 1;

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct PackEntry {
    pub dir: String,
    pub uid: String,
    pub name: String,
    /// Only the files the map uses, not the whole pack.
    #[serde(default)]
    pub partial: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct About {
    pub format: u32,
    #[serde(default)]
    pub editor: String,
    pub map: String,
    #[serde(default)]
    pub packs: Vec<PackEntry>,
    #[serde(default)]
    pub made: u64,
}

/// One pack as it goes into the archive.
pub struct PackOut {
    pub manifest: Manifest,
    pub files: Vec<(String, PathBuf)>,
    pub partial: bool,
}

/// Everything the archive will hold, gathered on the main thread; writing it is the worker's.
pub struct Plan {
    pub map_name: String,
    pub vmf: String,
    pub beside: Vec<(String, Vec<u8>)>,
    pub packs: Vec<PackOut>,
}

/// A stable identity for a project's own resources shared as a pack: the same project gives the same uid on every
/// export, so a teammate's copy is updated rather than doubled.
pub fn project_uid(content_dir: &Path) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in content_dir.to_string_lossy().replace('\\', "/").to_lowercase().bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    format!("proj{h:016x}")
}

pub fn write(plan: &Plan, dest: &Path) -> Result<u64, String> {
    let stem = plan.map_name.trim_end_matches(".vmf");
    let mut entries: Vec<(String, ZipSrc)> = Vec::new();
    let mut about = About { format: FORMAT, editor: env!("CARGO_PKG_VERSION").into(), map: plan.map_name.clone(), packs: Vec::new(), made: crate::app::time::unix(std::time::SystemTime::now()) };
    for (k, p) in plan.packs.iter().enumerate() {
        let dir = format!("packs/{}", k + 1);
        about.packs.push(PackEntry { dir: dir.clone(), uid: p.manifest.uid.clone(), name: p.manifest.name.clone(), partial: p.partial });
        entries.push((format!("{dir}/{}", library::MANIFEST), ZipSrc::Bytes(serde_json::to_vec_pretty(&p.manifest).map_err(|e| e.to_string())?)));
        entries.extend(p.files.iter().map(|(rel, f)| (format!("{dir}/{rel}"), ZipSrc::File(f.clone()))));
    }
    let mut head = vec![(ABOUT.to_string(), ZipSrc::Bytes(serde_json::to_vec_pretty(&about).map_err(|e| e.to_string())?))];
    head.push((format!("map/{stem}.vmf"), ZipSrc::Bytes(plan.vmf.clone().into_bytes())));
    head.extend(plan.beside.iter().map(|(n, b)| (format!("map/{n}"), ZipSrc::Bytes(b.clone()))));
    head.extend(entries);
    library::write_zip(dest, &head)
}

/// The zip is a shared map (and not a pack).
pub fn is_share(p: &Path) -> bool {
    p.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip")) && library::Zip::open(p).is_ok_and(|z| z.entries.iter().any(|e| e.name == ABOUT))
}

/// What taking a shared map did.
#[derive(Clone, Debug)]
pub struct Received {
    pub map: PathBuf,
    pub packs: Vec<Merged>,
    /// The same map was received before and not changed since: that file is opened.
    pub same_as_before: bool,
    /// A map of that name was here and differs: this one got a folder of its own.
    pub beside_older: bool,
}

/// Where received maps go: beside the library, in `maps`.
pub fn maps_root() -> PathBuf {
    let r = library::root();
    r.parent().map(|p| p.join("maps")).unwrap_or_else(|| r.join("maps"))
}

fn map_stem(about: &About) -> Result<String, String> {
    let name = about.map.rsplit(['/', '\\']).next().unwrap_or("");
    let stem = name.strip_suffix(".vmf").or_else(|| name.strip_suffix(".VMF")).unwrap_or("");
    let ok = !stem.is_empty() && stem.len() <= 120 && !stem.starts_with('.') && library::name_ok(stem);
    ok.then(|| stem.to_string()).ok_or_else(|| "в архиве нет карты или у неё негодное имя".into())
}

/// Reads a shared map: its packs into the library, the map into its own folder under `maps_root`.
pub fn receive(zip: &Path) -> Result<Received, String> {
    let mut z = library::Zip::open(zip)?;
    let entries = z.entries.clone();
    let about_e = entries.iter().find(|e| e.name == ABOUT).ok_or("это не карта с наборами: нет rhmap.json")?;
    let about: About = serde_json::from_slice(&z.read(about_e)?).map_err(|e| format!("описание архива испорчено: {e}"))?;
    if about.format > FORMAT {
        let by = if about.editor.is_empty() { String::new() } else { format!(" ({})", about.editor) };
        return Err(format!("этот файл сделан более новой версией Rusty Hammer{by} — обновите редактор, и он откроется"));
    }
    let stem = map_stem(&about)?;
    let vmf_name = format!("map/{stem}.vmf");
    let vmf_e = entries.iter().find(|e| e.name.eq_ignore_ascii_case(&vmf_name)).ok_or("в архиве нет самой карты")?;
    let vmf = z.read(vmf_e)?;
    // only the files the editor keeps beside a map, under the map's own name
    let beside_names = [format!("map/.{stem}.wfgroups.json"), format!("map/{stem}.packs.json")];
    let mut beside = Vec::new();
    for e in entries.iter().filter(|e| beside_names.iter().any(|n| e.name.eq_ignore_ascii_case(n))) {
        beside.push((e.name["map/".len()..].to_string(), z.read(e)?));
    }

    let root = library::root();
    std::fs::create_dir_all(&root).map_err(|e| format!("{}: {e}", root.display()))?;
    // every pack is unpacked and checked before any goes into the library: a damaged archive changes nothing
    let mut staged: Vec<(PathBuf, Manifest)> = Vec::new();
    let unpacked = (|| -> Result<(), String> {
        let mut seen_dirs = BTreeSet::new();
        for p in &about.packs {
            let dir = p.dir.trim_end_matches('/');
            let simple = dir.strip_prefix("packs/").is_some_and(|n| !n.is_empty() && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'));
            if !simple || !seen_dirs.insert(dir.to_string()) {
                return Err(format!("описание архива испорчено: набор в «{}»", p.dir));
            }
            let prefix = format!("{dir}/");
            let stage = root.join(format!(".adding_{}", library::new_uid()));
            std::fs::create_dir_all(&stage).map_err(|e| format!("{}: {e}", stage.display()))?;
            staged.push((stage.clone(), Manifest::default()));
            let mut manifest: Option<Manifest> = None;
            for e in entries.iter().filter(|e| e.name.starts_with(&prefix) && !e.name.ends_with('/')) {
                let rest = &e.name[prefix.len()..];
                if rest == library::MANIFEST {
                    manifest = Some(serde_json::from_slice(&z.read(e)?).map_err(|x| format!("{}: {x}", e.name))?);
                } else if let Some(rel) = library::content_rel(rest) {
                    library::write_file(&stage, &rel, &z.read(e)?)?;
                }
            }
            let mut m = manifest.ok_or_else(|| format!("у набора «{}» нет описания", p.name))?;
            if m.uid != p.uid {
                return Err(format!("описание архива испорчено: набор «{}»", p.name));
            }
            m.on = true;
            staged.last_mut().unwrap().1 = m;
        }
        Ok(())
    })();
    if let Err(e) = unpacked {
        for (stage, _) in &staged {
            let _ = std::fs::remove_dir_all(stage);
        }
        return Err(e);
    }
    let mut merged = Vec::new();
    let mut failed = None;
    for (stage, m) in staged {
        if failed.is_none() {
            match library::merge_in(&stage, m, &stem) {
                Ok(r) => merged.push(r),
                Err(e) => failed = Some(e),
            }
        }
        let _ = std::fs::remove_dir_all(&stage);
    }
    if let Some(e) = failed {
        library::reload();
        return Err(e);
    }

    // the map: a folder of its own; the same map received again opens the file already here
    let maps = maps_root();
    let mut k = 1;
    let (dir, same_as_before) = loop {
        let d = if k == 1 { maps.join(&stem) } else { maps.join(format!("{stem}_{k}")) };
        let f = d.join(format!("{stem}.vmf"));
        if !d.exists() {
            break (d, false);
        }
        if std::fs::read(&f).ok().as_deref() == Some(vmf.as_slice()) {
            break (d, true);
        }
        k += 1;
    };
    let map = dir.join(format!("{stem}.vmf"));
    if same_as_before {
        // the map is the same, its groups or note of packs may be newer
        for (n, b) in &beside {
            if std::fs::read(dir.join(n)).ok().as_deref() != Some(b.as_slice()) {
                std::fs::write(dir.join(n), b).map_err(|e| format!("{n}: {e}"))?;
            }
        }
    } else {
        std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
        let res = (|| -> Result<(), String> {
            std::fs::write(&map, &vmf).map_err(|e| format!("{}: {e}", map.display()))?;
            for (n, b) in &beside {
                std::fs::write(dir.join(n), b).map_err(|e| format!("{n}: {e}"))?;
            }
            Ok(())
        })();
        if let Err(e) = res {
            let _ = std::fs::remove_dir_all(&dir);
            return Err(e);
        }
    }
    library::reload();
    Ok(Received { map, packs: merged, same_as_before, beside_older: k > 1 && !same_as_before })
}

/// «Карта «X» открыта; наборы: …» in plain words.
pub fn received_line(r: &Received) -> String {
    let name = r.map.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let mut parts: Vec<String> = Vec::new();
    for m in &r.packs {
        let mut s = if m.new {
            format!("«{}» добавлен", m.name)
        } else if m.added + m.updated == 0 {
            format!("«{}» уже был", m.name)
        } else {
            format!("«{}» дополнен ({})", m.name, crate::names::count(m.added + m.updated, "файл", "файла", "файлов"))
        };
        if m.kept > 0 {
            s += &format!(", у вас {} новее — оставлены ваши", crate::names::count(m.kept, "файл", "файла", "файлов"));
        }
        if m.switched_on {
            s += ", был выключен — включён";
        }
        parts.push(s);
    }
    let packs = if parts.is_empty() { String::new() } else { format!(" Наборы: {}.", parts.join("; ")) };
    let place = if r.same_as_before {
        " Эта карта уже была получена — открыта она же.".to_string()
    } else if r.beside_older {
        format!(" Прежняя карта с этим именем у вас менялась — новая лежит рядом: {}.", r.map.display())
    } else {
        String::new()
    };
    format!("Карта «{name}» получена.{packs}{place}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_uid_is_stable_and_valid() {
        let a = project_uid(Path::new("C:\\Maps\\Content"));
        assert_eq!(a, project_uid(Path::new("c:/maps/content")));
        assert_ne!(a, project_uid(Path::new("c:/maps/other")));
        assert!(a.len() >= 4 && a.chars().all(|c| c.is_ascii_alphanumeric()));
    }

    #[test]
    fn map_names_from_the_archive() {
        let a = |m: &str| About { format: 1, editor: String::new(), map: m.into(), packs: vec![], made: 0 };
        assert_eq!(map_stem(&a("Дом у реки.vmf")).as_deref(), Ok("Дом у реки"));
        assert_eq!(map_stem(&a("../../evil.vmf")).as_deref(), Ok("evil"));
        assert!(map_stem(&a("con.vmf")).is_err());
        assert!(map_stem(&a(".vmf")).is_err());
        assert!(map_stem(&a("x.bsp")).is_err());
    }
}
