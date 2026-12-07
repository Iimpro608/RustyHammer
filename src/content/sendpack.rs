//! «Упаковать карту для отправки»: everything the built map uses that a player without this computer's addons and
//! folders would not have — models with their parts, materials, textures, sounds, the sky, particle files — goes
//! into the map's own pak. What the BSP uses is read from the BSP itself (brush materials, static props, the
//! entities), so a map from elsewhere is judged the same way. Only the game's own VPKs count as what everyone has.

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};

use crate::vfs::{Origin, Vfs, normalize};

#[derive(Clone, Debug, serde::Serialize)]
pub struct Item {
    pub rel: String,
    pub kind: &'static str,
    pub bytes: u64,
    /// Where it is read from here: an addon's title, «проект», a folder.
    pub from: String,
    /// Where the map uses it, in words.
    pub why: String,
}

#[derive(Clone, Debug, serde::Serialize)]
pub struct Gap {
    pub rel: String,
    pub why: String,
}

#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct Plan {
    pub bsp: PathBuf,
    pub bsp_bytes: u64,
    /// Files to put in.
    pub items: Vec<Item>,
    /// Used and found nowhere: no one will have them.
    pub missing: Vec<Gap>,
    /// Files every player has (the game's own).
    pub base: usize,
    /// Already in the map.
    pub packed: usize,
    /// Particle effects the map names whose file was not found among the map's own folders.
    pub effects_unknown: Vec<String>,
    /// A particle manifest the pack writes so the game loads the packed .pcf files.
    pub manifest: Option<(String, String)>,
}

impl Plan {
    pub fn bytes(&self) -> u64 {
        self.items.iter().map(|i| i.bytes).sum()
    }
}

fn kind_of(rel: &str) -> &'static str {
    let r = rel.to_ascii_lowercase();
    if r.starts_with("materials/skybox/") {
        "sky"
    } else if r.starts_with("models/") {
        "model"
    } else if r.ends_with(".vmt") {
        "material"
    } else if r.ends_with(".vtf") {
        "texture"
    } else if r.starts_with("sound/") {
        "sound"
    } else if r.starts_with("particles/") {
        "particles"
    } else {
        "other"
    }
}

struct Walk<'a> {
    vfs: &'a Vfs,
    /// Names in the map's pak (lower case) and the text of its materials.
    pak: HashSet<String>,
    pak_vmt: BTreeMap<String, String>,
    pak_mdl: BTreeMap<String, Vec<u8>>,
    seen: HashSet<String>,
    plan: Plan,
}

impl Walk<'_> {
    /// Notes one file; true when it exists somewhere (in the map, in the game, here).
    fn file(&mut self, rel: &str, why: &str, needed: bool) -> bool {
        let rel = normalize(rel);
        if !self.seen.insert(rel.clone()) {
            return self.pak.contains(&rel) || self.vfs.exists(&rel);
        }
        if self.pak.contains(&rel) {
            self.plan.packed += 1;
            return true;
        }
        match self.vfs.source_of(&rel) {
            Some(Origin::Base) => {
                self.plan.base += 1;
                true
            }
            Some(Origin::Own { from, bytes }) => {
                self.plan.items.push(Item { kind: kind_of(&rel), rel, bytes, from, why: why.to_string() });
                true
            }
            None => {
                if needed {
                    self.plan.missing.push(Gap { rel, why: why.to_string() });
                }
                false
            }
        }
    }

    /// A player gets this file from the game itself, and what it names with it: an addon's copy over it here
    /// names files of its own that no player needs.
    fn base(&self, rel: &str) -> bool {
        let r = normalize(rel);
        !self.pak.contains(&r) && self.vfs.source_of(&r) == Some(Origin::Base)
    }

    fn exists(&self, rel: &str) -> bool {
        let r = normalize(rel);
        self.pak.contains(&r) || self.vfs.exists(&r)
    }

    fn is_own(&self, rel: &str) -> bool {
        let r = normalize(rel);
        self.pak.contains(&r) || matches!(self.vfs.source_of(&r), Some(Origin::Own { .. }))
    }

    fn material(&mut self, m: &str, why: &str, depth: u32) {
        let m = normalize(m).trim_start_matches("materials/").trim_end_matches(".vmt").to_string();
        let rel = format!("materials/{m}.vmt");
        if depth > 10 || m.is_empty() || self.seen.contains(&rel) || !self.file(&rel, why, true) || self.base(&rel) {
            return;
        }
        let text = self.pak_vmt.get(&rel).cloned().or_else(|| self.vfs.read(&rel).map(|b| String::from_utf8_lossy(&b).into_owned())).unwrap_or_default();
        let refs = super::import::vmt_pack_refs(&text, |r| self.exists(r), |r| self.is_own(r));
        let own = format!("текстура материала {m}");
        for t in refs.all_tex() {
            self.file(&format!("materials/{t}.vtf"), &own, true);
        }
        if let Some(i) = refs.include {
            self.material(&i, why, depth + 1);
        }
        // water and glass name other materials, not textures
        for (k, v) in material_keys(&text) {
            self.material(&v, &format!("{k} материала {m}"), depth + 1);
        }
    }

    /// A sprite or texture an entity names: env_beam and env_sprite say «sprites/x.spr» for materials/sprites/x.vmt,
    /// env_projectedtexture names a bare .vtf with no material.
    fn sprite(&mut self, v: &str, why: &str, texture: bool) {
        let n = normalize(v.trim());
        let n = n.trim_start_matches("materials/");
        let stem = [".spr", ".vmt", ".vtf"].iter().find_map(|e| n.strip_suffix(e)).unwrap_or(n).to_string();
        let vmt = format!("materials/{stem}.vmt");
        let vtf = format!("materials/{stem}.vtf");
        if texture || (!self.exists(&vmt) && self.exists(&vtf)) {
            self.file(&vtf, why, true);
        } else {
            self.material(&stem, why, 0);
        }
    }

    /// Materials a particle file draws with: their names sit in it as plain strings ending in .vmt.
    fn particle_materials(&mut self, data: &[u8], why: &str) {
        let mut names: Vec<String> = data
            .split(|b| *b == 0)
            .filter_map(|s| {
                let start = s.iter().rposition(|b| !(b.is_ascii_graphic() || *b == b' ')).map_or(0, |i| i + 1);
                let t = std::str::from_utf8(&s[start..]).ok()?.trim();
                (t.len() > 4 && t.to_ascii_lowercase().ends_with(".vmt")).then(|| t.to_string())
            })
            .collect();
        names.sort();
        names.dedup();
        for n in names {
            self.material(&n, why, 0);
        }
    }

    fn model(&mut self, m: &str, why: &str) {
        let m = normalize(m);
        if self.seen.contains(&m) || !self.file(&m, why, true) || self.base(&m) {
            return;
        }
        let base = m.trim_end_matches(".mdl").to_string();
        let part_why = format!("часть модели {m}");
        for p in super::import::MODEL_PARTS {
            self.file(&format!("{base}.{p}"), &part_why, false);
        }
        // the map's own copy is the one the game loads
        let bytes = self.pak_mdl.get(&m).cloned().or_else(|| self.vfs.read(&m));
        let Some(head) = bytes.and_then(|b| super::import::mdl_head(&b).ok()) else { return };
        let mat_why = format!("материал модели {m}");
        for cands in head.textures {
            match cands.iter().find(|c| self.exists(&format!("materials/{c}.vmt"))) {
                Some(c) => self.material(&c.clone(), &mat_why, 0),
                None => {
                    if let Some(first) = cands.first() {
                        let rel = format!("materials/{first}.vmt");
                        if self.seen.insert(rel.clone()) {
                            self.plan.missing.push(Gap { rel, why: mat_why.clone() });
                        }
                    }
                }
            }
        }
    }

    fn sky(&mut self, name: &str) {
        let why = format!("небо «{name}»");
        for s in ["rt", "lf", "bk", "ft", "up", "dn"] {
            self.material(&format!("skybox/{name}{s}"), &why, 0);
            // the HDR set is optional: the game falls back to the plain one
            let hdr = format!("skybox/{name}_hdr{s}");
            if self.exists(&format!("materials/{hdr}.vmt")) {
                self.material(&hdr, &why, 0);
            }
        }
    }
}

fn material_keys(text: &str) -> Vec<(&'static str, String)> {
    const KEYS: [(&str, &str); 4] = [
        ("$bottommaterial", "дно"),
        ("$underwateroverlay", "вид из-под воды"),
        ("$crackmaterial", "трещины"),
        ("$fallbackmaterial", "запасной материал"),
    ];
    fn walk(n: &crate::kv::Node, out: &mut Vec<(&'static str, String)>) {
        for c in n.children() {
            match c.str() {
                Some(v) => {
                    let v = v.trim();
                    if !v.is_empty() {
                        if let Some((_, word)) = KEYS.iter().find(|(k, _)| c.key.eq_ignore_ascii_case(k)) {
                            let val = v.to_string();
                            if !out.iter().any(|(w, x)| *w == *word && x.eq_ignore_ascii_case(&val)) {
                                out.push((*word, val));
                            }
                        }
                    }
                }
                None if !c.key.eq_ignore_ascii_case("proxies") => walk(c, out),
                None => {}
            }
        }
    }
    let mut out = Vec::new();
    for n in &crate::kv::parse(text) {
        walk(n, &mut out);
    }
    out
}

fn sound_rel(v: &str) -> Option<String> {
    let l = v.trim().trim_start_matches(['*', '#', '@', '<', '>', '^', ')', '(', '}', '$', '!', '?', '&', '~', '`', '+', '%']).to_ascii_lowercase();
    ([".wav", ".mp3", ".ogg"].iter().any(|e| l.ends_with(e))).then(|| format!("sound/{}", normalize(&l).trim_start_matches("sound/")))
}

/// .pcf files the game lists in its own particle manifest: they sit loose in garrysmod/particles, yet every player
/// has them.
fn stock_particles(vfs: &Vfs) -> HashSet<String> {
    // only the game's own manifest, read from the game's folder: an addon's or the project's copy over it would
    // call the addon's files the game's, or hide the game's own list
    let mut out = HashSet::new();
    for g in vfs.stock_dirs().into_iter().filter(|g| g.join("gameinfo.txt").is_file()) {
        let Ok(b) = std::fs::read(g.join("particles/particles_manifest.txt")) else { continue };
        let t = String::from_utf8_lossy(&b);
        out.extend(t.lines().filter_map(|l| l.split('"').filter(|s| !s.trim().is_empty()).nth(1)).map(|v| normalize(v.trim_start_matches('!'))).filter(|v| v.ends_with(".pcf")));
    }
    out
}

/// Particle files players do not have: the project's, mounted folders', addons' and packages' — not the game's.
fn particle_files(vfs: &Vfs) -> Vec<(String, String)> {
    let stock = stock_particles(vfs);
    vfs.files_under("particles/")
        .into_iter()
        .filter(|r| r.ends_with(".pcf") && !stock.contains(r))
        .filter_map(|r| match vfs.source_of(&r) {
            Some(Origin::Own { from, .. }) => Some((r, from)),
            _ => None,
        })
        .collect()
}

/// What packing the built map needs. `game` is the game's own folder (garrysmod), whose loose particle files
/// are its own.
pub fn plan(vfs: &Vfs, bsp: &Path, map_name: &str) -> Result<Plan, String> {
    let b = crate::litbsp::Bsp::open(bsp)?;
    let names = super::pak::list(bsp)?;
    let pak_vmt = super::pak::read(bsp, |n| n.to_ascii_lowercase().ends_with(".vmt"))?.into_iter().filter_map(|(n, d)| Some((normalize(&n), String::from_utf8_lossy(&d?).into_owned()))).collect();
    let pak_mdl = super::pak::read(bsp, |n| n.to_ascii_lowercase().ends_with(".mdl"))?.into_iter().filter_map(|(n, d)| Some((normalize(&n), d?))).collect();
    let mut w = Walk {
        vfs,
        pak_mdl,
        pak: names.iter().map(|n| normalize(n)).collect(),
        pak_vmt,
        seen: HashSet::new(),
        plan: Plan { bsp: bsp.to_path_buf(), bsp_bytes: std::fs::metadata(bsp).map(|m| m.len()).unwrap_or(0), ..Default::default() },
    };
    for m in b.texdata.iter() {
        if m.starts_with("tools/") {
            continue;
        }
        w.material(m, "грань карты", 0);
    }
    for p in &b.static_props {
        w.model(&p.model, "неподвижная модель");
    }
    let mut effects: Vec<String> = Vec::new();
    for e in &b.entities {
        let class = crate::litbsp::kv_get(e, "classname").unwrap_or("").to_ascii_lowercase();
        let name = crate::names::class_ru(&class);
        for (k, v) in e {
            let k = k.to_ascii_lowercase();
            let why = format!("вещь «{name}»");
            if k == "model" && v.to_ascii_lowercase().ends_with(".mdl") {
                w.model(v, &why);
            } else if class == "worldspawn" && k == "skyname" && !v.trim().is_empty() {
                w.sky(v.trim());
            } else if class == "worldspawn" && k == "detailmaterial" && !v.trim().is_empty() {
                w.material(v, "травинки на земле", 0);
            } else if k == "model" && (v.to_ascii_lowercase().ends_with(".vmt") || v.to_ascii_lowercase().ends_with(".spr")) {
                // a sprite names its material as a model
                w.sprite(v, &why, false);
            // a number in «material» is a breakable's kind (wood, glass), not a file
            } else if ["texture", "material", "ropematerial", "texturename", "smokematerial"].contains(&k.as_str()) && !v.trim().is_empty() && !v.trim().bytes().all(|b| b.is_ascii_digit()) && class != "worldspawn" {
                w.sprite(v, &why, k == "texturename" && class == "env_projectedtexture");
            } else if k == "effect_name" && !v.trim().is_empty() {
                effects.push(v.trim().to_string());
            } else if let Some(s) = sound_rel(v) {
                w.file(&s, &format!("звук вещи «{name}»"), true);
            }
        }
    }
    // a particle file of the map's own folders goes in when it holds an effect the map names
    effects.sort();
    effects.dedup();
    let files = if effects.is_empty() { Vec::new() } else { particle_files(vfs) };
    let mut packed_pcf = Vec::new();
    let mut known = HashSet::new();
    for (rel, from) in &files {
        // a .pcf is read whole to find effect names in it
        if vfs.source_of(rel).is_some_and(|o| matches!(o, Origin::Own { bytes, .. } if bytes > super::addonpack::FILE_LIMIT)) {
            continue;
        }
        let Some(data) = vfs.read(rel) else { continue };
        let hits: Vec<&String> = effects.iter().filter(|fx| holds_name(&data, fx)).collect();
        if hits.is_empty() {
            continue;
        }
        known.extend(hits.iter().map(|s| s.to_string()));
        packed_pcf.push(rel.clone());
        if !w.seen.insert(rel.clone()) {
            continue;
        }
        let why = format!("частицы «{}»", hits.iter().map(|s| s.as_str()).collect::<Vec<_>>().join("», «"));
        if w.pak.contains(rel) {
            w.plan.packed += 1;
        } else {
            w.plan.items.push(Item { rel: rel.clone(), kind: "particles", bytes: data.len() as u64, from: from.clone(), why: why.clone() });
        }
        w.particle_materials(&data, &format!("материал {why}"));
    }
    w.plan.effects_unknown = effects.into_iter().filter(|e| !known.contains(e)).collect();
    let manifest = format!("maps/{}_particles.txt", map_name.to_ascii_lowercase());
    // a manifest already in the map is kept as it is: a newer particle file of the map goes in with a new one
    if !packed_pcf.is_empty() && (!w.pak.contains(&manifest) || w.plan.items.iter().any(|i| i.kind == "particles")) {
        let mut t = String::from("particles_manifest\n{\n");
        for r in &packed_pcf {
            t.push_str(&format!("\t\"file\" \"{r}\"\n"));
        }
        t.push_str("}\n");
        w.plan.manifest = Some((manifest, t));
    }
    w.plan.items.sort_by(|a, b| a.kind.cmp(b.kind).then_with(|| a.rel.cmp(&b.rel)));
    Ok(w.plan)
}

/// What things of a map need that not every player has, from their names in the map: models, materials,
/// sounds (under sound/), the sky. Files every player has (the game's own) are left out; `missing` are files
/// needed and found nowhere here.
pub fn closure(vfs: &Vfs, models: &[String], materials: &[String], sounds: &[String], sky: Option<&str>) -> (Vec<Item>, Vec<Gap>) {
    let mut w = Walk { vfs, pak: HashSet::new(), pak_vmt: BTreeMap::new(), pak_mdl: BTreeMap::new(), seen: HashSet::new(), plan: Plan::default() };
    for m in models {
        w.model(m, "модель");
    }
    for m in materials {
        w.material(m, "материал", 0);
    }
    for s in sounds {
        w.file(&format!("sound/{s}"), "звук", true);
    }
    if let Some(s) = sky.filter(|s| !s.trim().is_empty()) {
        w.sky(s.trim());
    }
    (w.plan.items, w.plan.missing)
}

fn holds_name(data: &[u8], name: &str) -> bool {
    let n = name.as_bytes();
    data.windows(n.len() + 1).any(|w| &w[..n.len()] == n && w[n.len()] == 0)
}

/// Puts the plan's files into the map. Returns the bytes added.
pub fn pack(vfs: &Vfs, plan: &Plan) -> Result<u64, String> {
    let mut files: Vec<(String, Vec<u8>)> = Vec::with_capacity(plan.items.len() + 1);
    for i in &plan.items {
        files.push((i.rel.clone(), vfs.read(&i.rel).ok_or_else(|| format!("{} не читается", i.rel))?));
    }
    if let Some((rel, text)) = &plan.manifest {
        files.push((rel.clone(), text.clone().into_bytes()));
    }
    super::pak::add(&plan.bsp, &files)
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn water_names_its_other_materials() {
        let t = "\"Water\"\n{\n\t\"$bottommaterial\" \"nature/water_bottom\"\n\t\"$underwateroverlay\" \"effects/water_warp\"\n\t\"$normalmap\" \"nature/water_normal\"\n}\n";
        let k = material_keys(t);
        assert_eq!(k, vec![("дно", "nature/water_bottom".to_string()), ("вид из-под воды", "effects/water_warp".to_string())]);
        let dx12 = "\"LightmappedGeneric\"\r\n{\r\n\t\"$basetexture\" \"my/brick\"\r\n\t\">=DX120\"\r\n\t{\r\n\t\t\"$fallbackmaterial\" \"my/brick_pbr\"\r\n\t}\r\n}\r\n";
        assert_eq!(material_keys(dx12), vec![("запасной материал", "my/brick_pbr".to_string())]);
        // One-line block, key not at start of line, trailing comment with quotes, commented-out key
        let tricky = "\"LightmappedGeneric\" { \"$basetexture\" \"a\" >=DX120 { $fallbackmaterial \"my/one_line\" // note \"ignored\" \n } // \"$fallbackmaterial\" \"fake\"\n \"$crackmaterial\" \"my/crack\" // \"quoted\"\n }";
        assert_eq!(
            material_keys(tricky),
            vec![
                ("запасной материал", "my/one_line".to_string()),
                ("трещины", "my/crack".to_string()),
            ]
        );
    }

    #[test]
    fn sounds_and_kinds() {
        assert_eq!(sound_rel("^ambient/wind.wav").as_deref(), Some("sound/ambient/wind.wav"));
        assert_eq!(sound_rel("Weapon.Fire"), None);
        assert_eq!(kind_of("materials/skybox/skyrt.vtf"), "sky");
        assert_eq!(kind_of("models/a.dx90.vtx"), "model");
        assert_eq!(kind_of("materials/a/b.vtf"), "texture");
    }

    #[test]
    fn effect_names_in_a_particle_file() {
        let data = b"\x00\x00my_fire\x00my_fire_smoke\x00";
        assert!(holds_name(data, "my_fire"));
        assert!(holds_name(data, "my_fire_smoke"));
        assert!(!holds_name(data, "my_fir"));
    }

    #[test]
    fn walk_material_packs_own_vtf_referenced_inside_proxies() {
        let dir = std::env::temp_dir().join(format!("rh_sendpack_proxy_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("materials/my")).unwrap();
        std::fs::write(
            dir.join("materials/my/wall.vmt"),
            "\"LightmappedGeneric\"\n{\n\t\"$basetexture\" \"my/wall\"\n\t\"Proxies\"\n\t{\n\t\t\"CustomProxy\"\n\t\t{\n\t\t\t\"tex\" \"my/proxy_mask\"\n\t\t}\n\t}\n}\n",
        )
        .unwrap();
        std::fs::write(dir.join("materials/my/wall.vtf"), b"base").unwrap();
        std::fs::write(dir.join("materials/my/proxy_mask.vtf"), b"mask").unwrap();

        let vfs = Vfs::build(&[]);
        vfs.set_project(Some(dir.clone()));
        let mut w = Walk {
            vfs: &vfs,
            pak: HashSet::new(),
            pak_vmt: BTreeMap::new(),
            pak_mdl: BTreeMap::new(),
            seen: HashSet::new(),
            plan: Plan::default(),
        };
        w.material("my/wall", "test", 0);
        let packed: Vec<&str> = w.plan.items.iter().map(|i| i.rel.as_str()).collect();
        assert!(packed.contains(&"materials/my/wall.vmt"), "{packed:?}");
        assert!(packed.contains(&"materials/my/wall.vtf"), "{packed:?}");
        assert!(packed.contains(&"materials/my/proxy_mask.vtf"), "own proxy .vtf must be packed: {packed:?}");
        let _ = std::fs::remove_dir_all(dir);
    }
}

// ---------------------------------------------------------------- the window's state and the control command

use bevy::prelude::*;
use serde_json::{Value, json};
use std::sync::Mutex;

#[derive(Default)]
struct State {
    open: bool,
    plan: Option<Result<Plan, String>>,
    /// The last «Упаковать»: bytes added, or why not.
    done: Option<Result<u64, String>>,
    /// The built map has the draft's light.
    draft: bool,
}

static STATE: Mutex<Option<State>> = Mutex::new(None);

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    f(STATE.lock().unwrap().get_or_insert_with(State::default))
}

pub fn is_open() -> bool {
    with(|s| s.open)
}

pub fn close() {
    with(|s| *s = State::default());
}

pub fn snapshot() -> (Option<Result<Plan, String>>, Option<Result<u64, String>>) {
    with(|s| (s.plan.clone(), s.done.clone()))
}

pub fn draft() -> bool {
    with(|s| s.draft)
}

fn compute(world: &World) -> Result<(Plan, std::sync::Arc<Vfs>), String> {
    let Some((_, s)) = crate::plainbuild::current(world) else { return Err("Карта не открыта.".into()) };
    let setup = s.map_err(|m| m.iter().map(|m| m.ru.clone()).collect::<Vec<_>>().join(" "))?;
    let bsp = setup.out.join(format!("{}.bsp", setup.name));
    if !bsp.is_file() {
        return Err("Карта ещё не собрана. Соберите её («Собрать»), затем упакуйте.".into());
    }
    let vfs = world.get_resource::<crate::assets::Lib>().map(|l| l.vfs.clone()).ok_or("Содержимое игры ещё читается.")?;
    Ok((plan(&vfs, &bsp, &setup.name)?, vfs))
}

#[derive(serde::Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(deny_unknown_fields)]
pub struct SendReq {
    /// state (default), open (window and a fresh plan), refresh, pack (put the files in), close.
    #[serde(default)]
    pub op: Option<String>,
}

pub fn state_json() -> Value {
    let (plan, done) = snapshot();
    let plan = plan.map(|p| match p {
        Ok(p) => json!({"bsp": p.bsp, "bsp_bytes": p.bsp_bytes, "items": p.items, "bytes": p.bytes(), "missing": p.missing, "base": p.base, "packed": p.packed, "effects_unknown": p.effects_unknown, "manifest": p.manifest.as_ref().map(|m| &m.0)}),
        Err(e) => json!({"error": e}),
    });
    let done = done.map(|d| match d {
        Ok(b) => json!({"added": b}),
        Err(e) => json!({"error": e}),
    });
    json!({"open": is_open(), "plan": plan, "done": done, "draft": draft()})
}

pub fn op(world: &mut World, r: SendReq) -> crate::actions::ActionResult {
    match r.op.as_deref().unwrap_or("state") {
        "state" => {}
        "open" | "refresh" => {
            let p = compute(world).map(|(p, _)| p);
            let draft = p.as_ref().is_ok_and(|p| crate::plainbuild::draft_light(&p.bsp));
            with(|s| {
                s.open = true;
                s.plan = Some(p);
                s.done = None;
                s.draft = draft;
            });
        }
        "pack" => {
            let building = crate::buildjob::busy() || crate::buildjob::running(world) || crate::cubemaps::busy();
            let r = if building { Err("Идёт сборка или съёмка отражений: упакую, когда карта будет готова.".to_string()) } else { compute(world) }.and_then(|(p, vfs)| {
                if p.items.is_empty() && p.manifest.is_none() {
                    return Ok(0);
                }
                pack(&vfs, &p)
            });
            if let Ok(n) = &r {
                crate::wlog!("упаковка для отправки: добавлено {}", super::mb(*n));
            }
            let after = compute(world).map(|(p, _)| p);
            with(|s| {
                s.done = Some(r);
                s.plan = Some(after);
            });
        }
        "close" => with(|s| s.open = false),
        o => return Err(format!("send_pack: unknown op {o}")),
    }
    Ok(state_json())
}
