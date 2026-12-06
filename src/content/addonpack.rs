//! What a build puts into the map besides the project's own files: whatever the built map uses that is read here
//! from a place a friend may not have — addon folders and .gma packages, mounted folders, other games' VPKs. Only
//! Garry's Mod's own VPKs count as what every player has. The walk over the map is the one of «Упаковать карту для
//! отправки» ([`super::sendpack::plan`]), so both say the same about one map.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::vfs::{Vfs, normalize, safe_rel};

/// A single file over this is left out: the largest textures the game itself ships are about 22 МБ.
pub const FILE_LIMIT: u64 = 64 << 20;
/// What the build adds at most. A BSP keeps its offsets in 32 bits and the game reads the whole pak into memory;
/// far below that, a map this big is already more than anyone downloads from a friend.
pub const TOTAL_LIMIT: u64 = 512 << 20;
/// Files the build adds at most; the pak's zip holds 65 535 in all.
pub const FILES_LIMIT: usize = 20_000;

/// Files of one addon (or folder, or game) that went into the map.
#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct From {
    pub title: String,
    pub files: Vec<String>,
    pub bytes: u64,
}

/// A file the map uses that did not go in: why, and what a friend sees in its place.
#[derive(Clone, Debug, serde::Serialize)]
pub struct Left {
    pub rel: String,
    pub why: String,
    pub see: &'static str,
}

#[derive(Default)]
pub struct Gathered {
    /// Path inside the game and bytes, for the pak.
    pub files: Vec<(String, Vec<u8>)>,
    /// By addon, most bytes first.
    pub from: Vec<From>,
    /// Files of the project or the library the own list missed (a model's material, say): packed, counted as own.
    pub own: (usize, u64),
    pub left: Vec<Left>,
}

impl Gathered {
    pub fn bytes(&self) -> u64 {
        self.from.iter().map(|f| f.bytes).sum()
    }

    pub fn count(&self) -> usize {
        self.from.iter().map(|f| f.files.len()).sum()
    }

    pub fn json(&self) -> serde_json::Value {
        serde_json::json!({"files": self.count(), "bytes": self.bytes(), "from": self.from, "left": self.left})
    }
}

/// What a friend sees where the file is missing.
pub fn seen_instead(rel: &str) -> &'static str {
    let r = rel.to_ascii_lowercase();
    if r.starts_with("models/") {
        "красную надпись ERROR вместо модели"
    } else if r.starts_with("sound/") {
        "тишину вместо звука"
    } else if r.starts_with("particles/") {
        "пустое место вместо эффекта"
    } else {
        "чёрно-фиолетовую шахматку"
    }
}

fn own_place(from: &str) -> bool {
    from == "проект" || from.starts_with("набор «")
}

fn leave(g: &mut Gathered, rel: &str, why: String) {
    g.left.push(Left { rel: rel.to_string(), why, see: seen_instead(rel) });
}

/// The file is one of `held` or a part (.vvd, .vtx, .phy) of a held model.
fn is_held(held: &BTreeSet<String>, rel: &str) -> bool {
    let name_at = rel.rfind('/').map_or(0, |s| s + 1);
    held.contains(rel) || (rel.starts_with("models/") && rel[name_at..].find('.').is_some_and(|d| held.contains(&format!("{}.mdl", &rel[..name_at + d]))))
}

/// Everything the built `bsp` uses that a friend may not have and that is not in `skip` (the project's own files
/// the build packs anyway). `held` are files the author chose not to put in.
pub fn gather(vfs: &Vfs, bsp: &Path, map_name: &str, skip: &BTreeSet<String>, held: &BTreeSet<String>) -> Result<Gathered, String> {
    let plan = super::sendpack::plan(vfs, bsp, map_name)?;
    let mut g = Gathered::default();
    let mut by: BTreeMap<String, From> = BTreeMap::new();
    let mut total = 0u64;
    let mut pcf = Vec::new();
    for i in &plan.items {
        let rel = normalize(&i.rel);
        if skip.contains(&rel) {
            continue;
        }
        if !safe_rel(&rel) {
            leave(&mut g, &rel, "имя файла не годится для карты".into());
            continue;
        }
        if is_held(held, &rel) {
            leave(&mut g, &rel, "вы выбрали «Не вкладывать» для моделей мастерской".into());
            continue;
        }
        if i.bytes > FILE_LIMIT {
            leave(&mut g, &rel, format!("файл больше {}", super::mb(FILE_LIMIT)));
            continue;
        }
        if g.files.len() >= FILES_LIMIT {
            leave(&mut g, &rel, format!("в карту уже кладётся {FILES_LIMIT} файлов"));
            continue;
        }
        // a link in an addon folder would bring whatever it points to
        if vfs.origin(&rel).is_some_and(|p| std::fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_symlink())) {
            leave(&mut g, &rel, "файл — ссылка на другое место".into());
            continue;
        }
        if total + i.bytes > TOTAL_LIMIT {
            leave(&mut g, &rel, format!("карта выросла бы больше чем на {}", super::mb(TOTAL_LIMIT)));
            continue;
        }
        // the size said is the index's; the bytes read are what counts against the limits
        let Some(data) = vfs.read(&rel).filter(|d| d.len() as u64 <= FILE_LIMIT && total + d.len() as u64 <= TOTAL_LIMIT) else {
            leave(&mut g, &rel, format!("не читается из «{}»", i.from));
            continue;
        };
        let n = data.len() as u64;
        total += n;
        if rel.ends_with(".pcf") {
            pcf.push(rel.clone());
        }
        if own_place(&i.from) {
            g.own.0 += 1;
            g.own.1 += n;
        } else {
            let f = by.entry(i.from.clone()).or_insert_with(|| From { title: i.from.clone(), ..Default::default() });
            f.files.push(rel.clone());
            f.bytes += n;
        }
        g.files.push((rel, data));
    }
    // the game loads a map's own .pcf files only when its manifest names them
    if !pcf.is_empty() {
        let mut t = String::from("particles_manifest\n{\n");
        for r in &pcf {
            t.push_str(&format!("\t\"file\" \"{r}\"\n"));
        }
        t.push_str("}\n");
        g.files.push((format!("maps/{}_particles.txt", map_name.to_ascii_lowercase()), t.into_bytes()));
    }
    for m in &plan.missing {
        leave(&mut g, &normalize(&m.rel), format!("нет ни в игре, ни в дополнениях на этом компьютере ({})", m.why));
    }
    g.from = by.into_values().collect();
    g.from.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.title.cmp(&b.title)));
    Ok(g)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::vfs::Source;
    use std::path::PathBuf;

    fn put(root: &Path, rel: &str, data: &[u8]) {
        let p = root.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, data).unwrap();
    }

    /// A VPK v1 with every file as preload bytes inside the _dir file.
    fn vpk(path: &Path, files: &[(&str, &[u8])]) {
        let mut tree = Vec::new();
        let mut by_ext: BTreeMap<String, BTreeMap<String, Vec<(String, Vec<u8>)>>> = BTreeMap::new();
        for (rel, data) in files {
            let (dir, file) = rel.rsplit_once('/').unwrap();
            let (stem, ext) = file.rsplit_once('.').unwrap();
            by_ext.entry(ext.into()).or_default().entry(dir.into()).or_default().push((stem.into(), data.to_vec()));
        }
        let cstr = |t: &mut Vec<u8>, s: &str| {
            t.extend(s.as_bytes());
            t.push(0);
        };
        for (ext, dirs) in by_ext {
            cstr(&mut tree, &ext);
            for (dir, stems) in dirs {
                cstr(&mut tree, &dir);
                for (stem, data) in stems {
                    cstr(&mut tree, &stem);
                    tree.extend(0u32.to_le_bytes());
                    tree.extend((data.len() as u16).to_le_bytes());
                    tree.extend(0x7fffu16.to_le_bytes());
                    tree.extend(0u32.to_le_bytes());
                    tree.extend(0u32.to_le_bytes());
                    tree.extend(0xffffu16.to_le_bytes());
                    tree.extend(data);
                }
                tree.push(0);
            }
            tree.push(0);
        }
        tree.push(0);
        let mut b = Vec::new();
        b.extend(0x55aa_1234u32.to_le_bytes());
        b.extend(1u32.to_le_bytes());
        b.extend((tree.len() as u32).to_le_bytes());
        b.extend(tree);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b).unwrap();
    }

    /// A BSP with only what the walk reads: brush materials (texdata), entities and an empty pak.
    fn bsp(path: &Path, materials: &[&str], entities: &str) {
        let mut sdata = Vec::new();
        let mut stab = Vec::new();
        let mut tdata = Vec::new();
        for (k, m) in materials.iter().enumerate() {
            stab.extend((sdata.len() as i32).to_le_bytes());
            sdata.extend(m.as_bytes());
            sdata.push(0);
            let mut r = [0u8; 32];
            r[12..16].copy_from_slice(&(k as i32).to_le_bytes());
            tdata.extend(r);
        }
        let mut b = vec![0u8; 1036];
        b[0..4].copy_from_slice(b"VBSP");
        b[4..8].copy_from_slice(&20i32.to_le_bytes());
        let lump = |b: &mut Vec<u8>, i: usize, data: &[u8]| {
            let at = b.len() as u32;
            b.extend(data);
            b[8 + i * 16..12 + i * 16].copy_from_slice(&at.to_le_bytes());
            b[12 + i * 16..16 + i * 16].copy_from_slice(&(data.len() as u32).to_le_bytes());
        };
        lump(&mut b, 0, entities.as_bytes());
        lump(&mut b, 2, &tdata);
        lump(&mut b, 43, &sdata);
        lump(&mut b, 44, &stab);
        std::fs::write(path, b).unwrap();
    }

    /// studiohdr_t far enough for `mdl_head`: two skins' textures in one folder.
    fn mdl(name: &str, dir: &str, textures: &[&str]) -> Vec<u8> {
        let mut b = vec![0u8; 408];
        b[0..4].copy_from_slice(b"IDST");
        b[12..12 + name.len()].copy_from_slice(name.as_bytes());
        let ti = b.len();
        b.resize(ti + 64 * textures.len(), 0);
        let ci = b.len();
        b.resize(ci + 4, 0);
        let mut names = Vec::new();
        for (k, t) in textures.iter().enumerate() {
            let at = ti + k * 64;
            let o = b.len() + names.len() - at;
            b[at..at + 4].copy_from_slice(&(o as i32).to_le_bytes());
            names.extend(t.as_bytes());
            names.push(0);
        }
        b.extend(names);
        let d = b.len();
        b.extend(dir.as_bytes());
        b.push(0);
        b[ci..ci + 4].copy_from_slice(&(d as i32).to_le_bytes());
        b[204..208].copy_from_slice(&(textures.len() as i32).to_le_bytes());
        b[208..212].copy_from_slice(&(ti as i32).to_le_bytes());
        b[212..216].copy_from_slice(&1i32.to_le_bytes());
        b[216..220].copy_from_slice(&(ci as i32).to_le_bytes());
        b
    }

    struct Rig {
        root: PathBuf,
        vfs: Vfs,
        bsp: PathBuf,
    }

    impl Drop for Rig {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    fn rig(tag: &str) -> Rig {
        let root = std::env::temp_dir().join(format!("rh_addonpack_{tag}_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let game = root.join("GarrysMod/garrysmod");
        let addon = root.join("addons/rh_addon");
        let other = root.join("cstrike");
        // the game's own: a material over which the addon has its own copy, and a texture an addon material uses
        vpk(
            &game.join("garrysmod_dir.vpk"),
            &[
                ("materials/stock/floor.vmt", b"\"LightmappedGeneric\"\n{\n\"$basetexture\" \"stock/floor\"\n}\n"),
                ("materials/stock/floor.vtf", b"stockvtf"),
                ("materials/stock/noise.vtf", b"noise"),
                ("materials/sprites/laserbeam.vmt", b"\"UnlitGeneric\"\n{\n\"$basetexture\" \"sprites/laserbeam\"\n}\n"),
                ("materials/sprites/laserbeam.vtf", b"beam"),
            ],
        );
        vpk(&other.join("cstrike_pak_dir.vpk"), &[("materials/css/tile.vmt", b"\"LightmappedGeneric\"\n{\n\"$basetexture\" \"css/tile\"\n}\n"), ("materials/css/tile.vtf", b"cssvtf")]);
        put(&addon, "materials/stock/floor.vmt", b"\"LightmappedGeneric\"\n{\n\"$basetexture\" \"rh/shadow\"\n}\n");
        put(&addon, "materials/rh/shadow.vtf", b"shadow");
        put(&addon, "materials/rh/base.vmt", b"\"LightmappedGeneric\"\n{\n\t\"$basetexture\" \"rh/base\"\n\t\"$bumpmap\" \"rh/base_normal\"\n\t\"$detail\" \"stock/noise\"\n\t\"$envmapmask\" \"rh/base_mask\"\n}\n");
        put(&addon, "materials/rh/base.vtf", b"base");
        put(&addon, "materials/rh/base_normal.vtf", b"normal");
        put(&addon, "materials/rh/base_mask.vtf", b"mask");
        // a patch that includes the material above, and one that includes itself
        put(&addon, "materials/rh/wall.vmt", b"\"Patch\"\n{\n\t\"include\" \"materials/rh/base.vmt\"\n\t\"insert\"\n\t{\n\t\t\"$blendmodulatetexture\" \"rh/blend\"\n\t}\n}\n");
        put(&addon, "materials/rh/blend.vtf", b"blend");
        put(&addon, "materials/rh/loop.vmt", b"\"Patch\"\n{\n\t\"include\" \"materials/rh/loop.vmt\"\n}\n");
        // a model with two skins: its textures table holds both
        put(&addon, "models/rh/crate.mdl", &mdl("rh/crate.mdl", "models/rh/", &["crate_a", "crate_b"]));
        for p in ["vvd", "dx90.vtx", "phy"] {
            put(&addon, &format!("models/rh/crate.{p}"), p.as_bytes());
        }
        for s in ["crate_a", "crate_b"] {
            put(&addon, &format!("materials/models/rh/{s}.vmt"), format!("\"VertexLitGeneric\"\n{{\n\"$basetexture\" \"models/rh/{s}\"\n}}\n").as_bytes());
            put(&addon, &format!("materials/models/rh/{s}.vtf"), s.as_bytes());
        }
        // a beam sprite and a projected texture of the addon, and a particle file drawing with an addon material
        put(&addon, "materials/sprites/rhbeam.vmt", b"\"UnlitGeneric\"\n{\n\"$basetexture\" \"sprites/rhbeam\"\n}\n");
        put(&addon, "materials/sprites/rhbeam.vtf", b"rhbeam");
        put(&addon, "materials/effects/rhflash.vtf", b"flash");
        put(&addon, "particles/rh_fx.pcf", b"<!-- dmx -->\0\x05rh_fire\0\x02particle/rh/spark.vmt\0");
        put(&addon, "materials/particle/rh/spark.vmt", b"\"SpriteCard\"\n{\n\"$basetexture\" \"particle/rh/spark\"\n}\n");
        put(&addon, "materials/particle/rh/spark.vtf", b"spark");
        let vfs = Vfs::build(&[Source::Folder(addon), Source::Vpk(other.join("cstrike_pak_dir.vpk")), Source::Vpk(game.join("garrysmod_dir.vpk"))]);
        let bsp = root.join("m.bsp");
        Rig { root, vfs, bsp }
    }

    fn names(g: &Gathered) -> BTreeSet<String> {
        g.files.iter().map(|f| f.0.clone()).collect()
    }

    #[test]
    fn the_walk_follows_an_own_material_as_packed_not_as_it_is_on_disk() {
        let r = rig("snap");
        bsp(&r.bsp, &["rh/own"], "");
        // on disk the material was changed after the build began; the map carries the copy taken at its start
        put(&r.root.join("addons/rh_addon"), "materials/rh/own.vmt", b"\"LightmappedGeneric\"\n{\n\"$basetexture\" \"rh/shadow\"\n}\n");
        let packed = b"\"LightmappedGeneric\"\n{\n\"$basetexture\" \"rh/base_mask\"\n}\n".to_vec();
        crate::content::pak::add(&r.bsp, &[("materials/rh/own.vmt".into(), packed)]).unwrap();
        let skip: BTreeSet<String> = ["materials/rh/own.vmt".to_string()].into();
        let vfs = Vfs::build(&[Source::Folder(r.root.join("addons/rh_addon"))]);
        assert!(vfs.read("materials/rh/own.vmt").is_some_and(|b| String::from_utf8_lossy(&b).contains("rh/shadow")));
        let g = gather(&vfs, &r.bsp, "m", &skip, &BTreeSet::new()).unwrap();
        let n = names(&g);
        assert!(n.contains("materials/rh/base_mask.vtf") && !n.contains("materials/rh/shadow.vtf"), "{n:?}");
    }

    #[test]
    fn a_patch_material_brings_what_it_includes_with_bump_detail_and_masks() {
        let r = rig("mat");
        bsp(&r.bsp, &["rh/wall", "rh/loop"], "{\n\"classname\" \"worldspawn\"\n}\n");
        let g = gather(&r.vfs, &r.bsp, "m", &BTreeSet::new(), &BTreeSet::new()).unwrap();
        let got = names(&g);
        for f in ["materials/rh/wall.vmt", "materials/rh/blend.vtf", "materials/rh/base.vmt", "materials/rh/base.vtf", "materials/rh/base_normal.vtf", "materials/rh/base_mask.vtf", "materials/rh/loop.vmt"] {
            assert!(got.contains(f), "{f} in {got:?}");
        }
        assert!(!got.contains("materials/stock/noise.vtf"), "the game's own detail texture stays out");
        assert_eq!(g.from.len(), 1);
        assert_eq!(g.from[0].title, "rh_addon");
        assert_eq!(g.count(), 7);
        assert_eq!(g.files.iter().find(|f| f.0 == "materials/rh/base_normal.vtf").unwrap().1, b"normal");
    }

    #[test]
    fn a_model_brings_its_parts_and_every_skin() {
        let r = rig("mdl");
        bsp(&r.bsp, &[], "{\n\"classname\" \"worldspawn\"\n}\n{\n\"classname\" \"prop_dynamic\"\n\"model\" \"models/RH/Crate.mdl\"\n}\n");
        let g = gather(&r.vfs, &r.bsp, "m", &BTreeSet::new(), &BTreeSet::new()).unwrap();
        let got = names(&g);
        for f in ["models/rh/crate.mdl", "models/rh/crate.vvd", "models/rh/crate.dx90.vtx", "models/rh/crate.phy", "materials/models/rh/crate_a.vmt", "materials/models/rh/crate_a.vtf", "materials/models/rh/crate_b.vmt", "materials/models/rh/crate_b.vtf"] {
            assert!(got.contains(f), "{f} in {got:?}");
        }
        assert!(g.left.is_empty(), "optional model parts that do not exist are not missing: {:?}", g.left);
    }

    #[test]
    fn the_games_own_files_stay_out_and_another_games_go_in() {
        let r = rig("stock");
        bsp(&r.bsp, &["stock/floor", "css/tile"], "{\n\"classname\" \"worldspawn\"\n}\n");
        let g = gather(&r.vfs, &r.bsp, "m", &BTreeSet::new(), &BTreeSet::new()).unwrap();
        let got = names(&g);
        // the addon's copy shadows the game's: a friend has the game's, and the map does not override it for all
        assert!(!got.contains("materials/stock/floor.vmt"), "{got:?}");
        assert!(!got.iter().any(|f| f.contains("rh/shadow")), "{got:?}");
        assert!(g.left.is_empty(), "what the addon's copy names is not looked for: {:?}", g.left);
        assert!(got.contains("materials/css/tile.vmt") && got.contains("materials/css/tile.vtf"), "{got:?}");
        assert_eq!(g.from.iter().map(|f| f.title.as_str()).collect::<Vec<_>>(), ["cstrike"]);
    }

    #[test]
    fn a_project_texture_under_a_game_material_is_own_and_the_addon_copy_is_not_read() {
        let r = rig("projtex");
        let proj = r.root.join("project");
        put(&proj, "materials/stock/floor.vtf", b"projvtf");
        put(&proj, "materials/rh/shadow.vtf", b"projshadow");
        r.vfs.set_project(Some(proj));
        let mut out = BTreeSet::new();
        crate::content::material_files(&r.vfs, "stock/floor", &mut out, 0);
        assert_eq!(out.into_iter().collect::<Vec<_>>(), ["materials/stock/floor.vtf"], "the game's floor.vmt names floor.vtf; the addon's names rh/shadow");
    }

    #[test]
    fn sprites_projected_textures_and_particle_materials() {
        let r = rig("fx");
        let ents = "{\n\"classname\" \"worldspawn\"\n}\n{\n\"classname\" \"env_beam\"\n\"texture\" \"sprites/laserbeam.spr\"\n}\n\
            {\n\"classname\" \"env_laser\"\n\"texture\" \"sprites/rhbeam.spr\"\n}\n\
            {\n\"classname\" \"env_projectedtexture\"\n\"texturename\" \"effects/rhflash\"\n}\n\
            {\n\"classname\" \"info_particle_system\"\n\"effect_name\" \"rh_fire\"\n}\n";
        bsp(&r.bsp, &[], ents);
        let g = gather(&r.vfs, &r.bsp, "m", &BTreeSet::new(), &BTreeSet::new()).unwrap();
        let got = names(&g);
        assert!(g.left.is_empty(), "the game's beam sprite is not missing: {:?}", g.left.iter().map(|l| &l.rel).collect::<Vec<_>>());
        for f in ["materials/sprites/rhbeam.vmt", "materials/sprites/rhbeam.vtf", "materials/effects/rhflash.vtf", "particles/rh_fx.pcf", "materials/particle/rh/spark.vmt", "materials/particle/rh/spark.vtf", "maps/m_particles.txt"] {
            assert!(got.contains(f), "{f} in {got:?}");
        }
        assert!(!got.iter().any(|f| f.contains("laserbeam")), "{got:?}");
    }

    #[test]
    fn skipped_held_and_missing_are_said() {
        let r = rig("left");
        bsp(&r.bsp, &["rh/base", "rh/nowhere"], "{\n\"classname\" \"worldspawn\"\n}\n{\n\"classname\" \"prop_dynamic\"\n\"model\" \"models/rh/crate.mdl\"\n}\n");
        let skip: BTreeSet<String> = ["materials/rh/base.vmt".to_string()].into();
        let held: BTreeSet<String> = ["models/rh/crate.mdl".to_string()].into();
        let g = gather(&r.vfs, &r.bsp, "m", &skip, &held).unwrap();
        let got = names(&g);
        assert!(!got.contains("materials/rh/base.vmt") && got.contains("materials/rh/base.vtf"), "{got:?}");
        let left: BTreeMap<&str, &Left> = g.left.iter().map(|l| (l.rel.as_str(), l)).collect();
        assert!(left["models/rh/crate.mdl"].why.contains("Не вкладывать") && left["models/rh/crate.mdl"].see.contains("ERROR"));
        assert!(left.contains_key("models/rh/crate.vvd") && !got.iter().any(|f| f.starts_with("models/")), "a held model's parts stay out too: {got:?}");
        assert!(left["materials/rh/nowhere.vmt"].see.contains("шахматку"));
        assert!(seen_instead("sound/a.wav").contains("тишину"));
    }

    #[test]
    fn packing_and_closure_take_textures_under_unknown_keys_when_they_exist() {
        let r = rig("anykey");
        let proj = r.root.join("project");
        put(
            &proj,
            "materials/rh/anykey.vmt",
            b"\"LightmappedGeneric\"\n{\n\t\"$basetexture\" \"rh/anykey\"\n\t\"$sometexture\" \"rh/anykey_extra\"\n\t\"$unknown_missing\" \"rh/no_such_vtf\"\n}\n",
        );
        put(&proj, "materials/rh/anykey.vtf", b"any");
        put(&proj, "materials/rh/anykey_extra.vtf", b"extra");
        r.vfs.set_project(Some(proj));

        bsp(&r.bsp, &["rh/anykey"], "{\n\"classname\" \"worldspawn\"\n}\n");
        let p = crate::content::sendpack::plan(&r.vfs, &r.bsp, "m").unwrap();
        let items: BTreeSet<String> = p.items.iter().map(|i| i.rel.clone()).collect();
        for f in ["materials/rh/anykey.vmt", "materials/rh/anykey.vtf", "materials/rh/anykey_extra.vtf"] {
            assert!(items.contains(f), "{f} in {items:?}");
        }
        assert!(p.missing.is_empty(), "an unknown key pointing nowhere is not reported missing: {:?}", p.missing);

        let (c_items, c_gaps) = crate::content::sendpack::closure(&r.vfs, &[], &["rh/anykey".to_string()], &[], None);
        assert!(c_items.iter().any(|i| i.rel == "materials/rh/anykey_extra.vtf"));
        assert!(c_gaps.is_empty(), "{c_gaps:?}");

        let mut own = BTreeSet::new();
        crate::content::material_files(&r.vfs, "rh/anykey", &mut own, 0);
        assert!(own.contains("materials/rh/anykey_extra.vtf"), "{own:?}");
    }

    #[test]
    fn packing_and_closure_follow_dx12_fallback_to_pbr_companion_and_its_maps() {
        let r = rig("dx12pbr");
        let proj = r.root.join("project");
        put(
            &proj,
            "materials/rh/brick.vmt",
            b"\"LightmappedGeneric\"\r\n{\r\n\t\"$basetexture\" \"rh/brick\"\r\n\t\"$bumpmap\" \"rh/brick_normal\"\r\n\t\"$normalmapalphaenvmapmask\" \"1\"\r\n\t\"$envmap\" \"env_cubemap\"\r\n\t\">=DX120\"\r\n\t{\r\n\t\t\"$fallbackmaterial\" \"rh/brick_pbr\"\r\n\t}\r\n}\r\n",
        );
        put(
            &proj,
            "materials/rh/brick_pbr.vmt",
            b"\"PBR_Brush\"\r\n{\r\n\t\"$basetexture\" \"rh/brick\"\r\n\t\"$bumpmap\" \"rh/brick_normalh\"\r\n\t\"$mraotexture\" \"rh/brick_mrao\"\r\n\t\"$envmap\" \"env_cubemap\"\r\n\t\"$surfaceprop\" \"brick\"\r\n\t\"$parallax\" \"1\"\r\n\t\"$parallaxdepth\" \"0.03\"\r\n\t\"$parallaxcenter\" \"0.5\"\r\n}\r\n",
        );
        put(&proj, "materials/rh/brick.vtf", b"col");
        put(&proj, "materials/rh/brick_normal.vtf", b"nor");
        put(&proj, "materials/rh/brick_mrao.vtf", b"mrao");
        put(&proj, "materials/rh/brick_normalh.vtf", b"norh");
        r.vfs.set_project(Some(proj));

        let want = [
            "materials/rh/brick.vmt",
            "materials/rh/brick.vtf",
            "materials/rh/brick_normal.vtf",
            "materials/rh/brick_pbr.vmt",
            "materials/rh/brick_mrao.vtf",
            "materials/rh/brick_normalh.vtf",
        ];

        bsp(&r.bsp, &["rh/brick"], "{\n\"classname\" \"worldspawn\"\n}\n");
        let p = crate::content::sendpack::plan(&r.vfs, &r.bsp, "m").unwrap();
        let items: BTreeSet<String> = p.items.iter().map(|i| i.rel.clone()).collect();
        for f in want {
            assert!(items.contains(f), "{f} in {items:?}");
        }
        assert!(p.missing.is_empty(), "{:?}", p.missing);

        let (c_items, c_gaps) = crate::content::sendpack::closure(&r.vfs, &[], &["rh/brick".to_string()], &[], None);
        let c_set: BTreeSet<String> = c_items.into_iter().map(|i| i.rel).collect();
        for f in want {
            assert!(c_set.contains(f), "{f} in {c_set:?}");
        }
        assert!(c_gaps.is_empty(), "{c_gaps:?}");

        let mut own = BTreeSet::new();
        crate::content::material_files(&r.vfs, "rh/brick", &mut own, 0);
        for f in want {
            assert!(own.contains(f), "{f} in {own:?}");
        }
    }
}
