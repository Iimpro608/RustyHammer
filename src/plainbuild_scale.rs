//! Narrow preflight for `plainbuild`: when the prepared staged VMF contains eligible
//! `prop_static` entities (`solid=6`, `uniformscale` in `[0.1, 1.0)`), builds verified scaled
//! MDL/VVD/DX90.VTX/PHY variants via an isolated local `studiomdl++.exe` run so in-game
//! collision matches visual scale. Any unsupported model, unreadable/unverified material,
//! missing/broken compiler, or failed verification falls back cleanly to the unchanged staged
//! prop with a plain Russian build note.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use qa_prop_variant::{
    CompiledModelBytes, MAX_MDL_BYTES, MAX_PHY_BYTES, MAX_SCALE_INCLUSIVE, MAX_VTX_BYTES,
    MAX_VVD_BYTES, MIN_SCALE, PreparedVariantSource, SourceModelBytes, check_studiomdl_output,
    prepare_editor_variant_source, verify_compiled_variant,
};

use crate::buildjob::JobState;
use crate::doc::{Doc, Ent};
use crate::vfs::{Origin, Vfs, normalize, safe_rel};

#[path = "plainbuild_scale/staged_slot_dx12.rs"]
mod staged_slot_dx12;

/// Maximum number of newly compiled scaled variants per build.
pub(super) const MAX_NEW_VARIANTS: usize = 16;
const MAX_VMT_BYTES: u64 = 1024 * 1024;
const MAX_LOG_STREAM_BYTES: usize = 2 * 1024 * 1024;
const STUDIOMDL_TIMEOUT: Duration = Duration::from_secs(60);

const TEMP_PARENT: &str = "rh_smdl";
const TEMP_MARK: &str = ".rh_smdl_run";
const SEARCH_TEMP_PARENT: &str = "rh_sc";
const SEARCH_TEMP_MARK: &str = ".rh_sc_root";
const TEMP_NAME_TRIES: usize = 64;
/// Legacy Win32 `MAX_PATH` (260) minus NUL terminator, with a small margin for internal
/// separator normalization in 32-bit `studiomdl++.exe` and `vbsp++.exe`.
const LEGACY_WIN_MAX_FILE_PATH: usize = 255;
/// Legacy Win32 directory path limit (`MAX_PATH - 12`, minus NUL terminator).
const LEGACY_WIN_MAX_DIR_PATH: usize = 247;
/// BSP `sprp` static-prop dictionary entries are fixed 128-byte NUL-terminated strings.
const BSP_SPRP_MAX_NAME_BYTES: usize = 127;
const SCALED_PREFIX: &str = "models/rh_scaled/";
const SLOTS_PREFIX: &str = "models/rh_slots/";
const SLOTS_MATS_PREFIX: &str = "materials/models/rh_slots/";

static NEXT_TEMP_SEQ: AtomicU64 = AtomicU64::new(0);
static NEXT_SEARCH_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct ScaledExpectations {
    /// Expected `sprp` instance counts per generated `models/rh_scaled/...mdl` path (normalized).
    pub models: BTreeMap<String, usize>,
    /// Expected pak-relative paths for all generated scaled companion files (normalized).
    pub pak_entries: Vec<String>,
}

pub(super) struct PreflightResult {
    /// Recomputed `has_scaled_static_prop` over the actual staged VMF text (controls `-staticpropformat 11`).
    pub scaled_static_props: bool,
    /// Short managed search root under verified system TMP holding the generated scaled
    /// companions; must stay alive through VBSP, VVIS, VRAD, stand-in drop, and packing.
    pub search_lease: Option<crate::gameview::Owned>,
    /// Expected BSP `static_props` counts and pak entries for generated scaled variants.
    pub expected: ScaledExpectations,
}

const MISSING_COMPILER_NOTE: &str = "Не найден studiomdl++.exe: уменьшенные статические модели (prop_static) оставлены в исходном виде — в игре у них сохранятся исходные размеры коллизии.";
const MISSING_VFS_NOTE: &str = "Нет доступа к файлам контента: уменьшенные статические модели (prop_static) оставлены в исходном виде — в игре у них сохранятся исходные размеры коллизии.";
const CAP_REACHED_NOTE: &str = "Достигнут предел в 16 масштабированных вариантов моделей за сборку: остальные уменьшенные статические модели оставлены в исходном виде — в игре у них сохранятся исходные размеры коллизии.";

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Candidate {
    pub id: u64,
    pub model: String,
    pub scale: f64,
}

/// Candidate filter for scaled static prop collision baking:
/// - `prop_static` point entity only
/// - explicit `solid = 6`
/// - valid `uniformscale` in `[0.1, 1.0)` (0.1 inclusive, 1.0 exclusive)
/// - never reinterprets `modelscale` or dynamic/physics prop classes
pub(super) fn candidate_of(id: u64, ent: &Ent) -> Option<Candidate> {
    if ent.has_solids() || !ent.class().eq_ignore_ascii_case("prop_static") {
        return None;
    }
    if ent.get("solid").map(str::trim) != Some("6") {
        return None;
    }
    let raw_scale = ent.get("uniformscale")?;
    if !super::is_scaled_static_value(raw_scale) {
        return None;
    }
    let scale = raw_scale.trim().parse::<f64>().ok()?;
    if !scale.is_finite() || scale < MIN_SCALE || scale >= MAX_SCALE_INCLUSIVE {
        return None;
    }
    let model = ent.get("model").map(str::trim).filter(|m| !m.is_empty())?.to_string();
    Some(Candidate { id, model, scale })
}

/// Finds `studiomdl++.exe` beside the selected `vbsp++` or in the existing known `tools++` folder.
/// Never searches PATH or arbitrary external paths.
pub(super) fn detect_studiomdl_pp(vbsp_exe: &Path) -> Option<PathBuf> {
    if super::is_pp(vbsp_exe) {
        if let Some(p) = vbsp_exe
            .parent()
            .map(|d| d.join("studiomdl++.exe"))
            .filter(|p| p.is_file())
        {
            return Some(super::tidy(p));
        }
    }
    super::tools_pp()
        .map(|d| d.join("studiomdl++.exe"))
        .filter(|p| p.is_file())
        .map(super::tidy)
}

/// Deterministic SHA-256 hex digest over normalized model path, exact scale bits, and all four
/// bounded source companion byte slices (via existing `ring::digest::SHA256`).
pub(super) fn variant_digest_hex(
    norm_model_path: &str,
    scale: f64,
    src: &SourceModelBytes<'_>,
) -> String {
    let mut ctx = ring::digest::Context::new(&ring::digest::SHA256);
    ctx.update(b"rh-scaled-static-prop-v1\0");
    ctx.update(norm_model_path.as_bytes());
    ctx.update(b"\0");
    ctx.update(&scale.to_bits().to_le_bytes());
    for (tag, bytes) in [
        (b"mdl\0".as_slice(), src.mdl),
        (b"vvd\0".as_slice(), src.vvd),
        (b"vtx\0".as_slice(), src.dx90_vtx),
        (b"phy\0".as_slice(), src.phy),
    ] {
        ctx.update(tag);
        ctx.update(&(bytes.len() as u64).to_le_bytes());
        ctx.update(bytes);
    }
    let digest = ctx.finish();
    let mut hex = String::with_capacity(64);
    for b in digest.as_ref() {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{b:02x}");
    }
    hex
}

fn fmt_pct(scale: f64) -> String {
    let pct = (scale * 1000.0).round() / 10.0;
    if (pct - pct.round()).abs() < 1e-6 {
        format!("{pct:.0}")
    } else {
        format!("{pct:.1}").replace('.', ",")
    }
}

fn push_note(st: &Arc<Mutex<JobState>>, note: String) {
    let mut s = st.lock().unwrap();
    if !s.notes.contains(&note) {
        s.lines.push(format!("внимание: {note}"));
        s.notes.push(note);
    }
}

/// Frozen per-build asset view: prefers the build's `own` snapshot and caches any VFS read once
/// so disk edits during the build cannot desynchronize validation from compilation.
struct FrozenSource<'a> {
    vfs: &'a Vfs,
    own: HashMap<String, Result<&'a [u8], &'a str>>,
    staged_slot_mats: HashSet<String>,
    cache: HashMap<String, Option<Vec<u8>>>,
}

impl<'a> FrozenSource<'a> {
    fn new(vfs: &'a Vfs, own_snap: &'a super::Snapshot) -> Self {
        let mut own = HashMap::with_capacity(own_snap.len());
        for (rel, res) in own_snap {
            own.insert(
                normalize(rel),
                match res {
                    Ok(b) => Ok(b.as_slice()),
                    Err(e) => Err(e.as_str()),
                },
            );
        }
        Self {
            vfs,
            own,
            staged_slot_mats: HashSet::new(),
            cache: HashMap::new(),
        }
    }

    fn stage_slot_bytes(&mut self, files: &'a [(String, Vec<u8>)]) -> Result<(), String> {
        let mut pending_own: HashMap<String, &'a [u8]> = HashMap::new();
        let mut pending_mats: HashSet<String> = HashSet::new();
        for (rel, bytes) in files {
            let key = normalize(rel);
            if !key.starts_with(SLOTS_PREFIX) && !key.starts_with(SLOTS_MATS_PREFIX) {
                continue;
            }
            if key != *rel
                || !safe_rel(&key)
                || Path::new(&key)
                    .components()
                    .any(|c| !matches!(c, std::path::Component::Normal(_)))
            {
                return Err(format!("недопустимый путь сгенерированного файла слота {rel}"));
            }
            if bytes.is_empty() {
                return Err(format!("пустой сгенерированный файл слота {key}"));
            }
            match self.own.get(&key) {
                Some(Ok(existing)) if *existing == bytes.as_slice() => {}
                Some(Ok(_)) => {
                    return Err(format!(
                        "конфликт сгенерированного файла слота {key} с уже существующим файлом контента"
                    ));
                }
                Some(Err(e)) => {
                    return Err(format!(
                        "конфликт сгенерированного файла слота {key} с нечитаемым файлом контента: {e}"
                    ));
                }
                None => match pending_own.get(&key) {
                    Some(existing) if *existing == bytes.as_slice() => {}
                    Some(_) => {
                        return Err(format!(
                            "конфликт сгенерированного файла слота {key} с уже существующим файлом контента"
                        ));
                    }
                    None => {
                        pending_own.insert(key.clone(), bytes.as_slice());
                    }
                },
            }
            if key.starts_with(SLOTS_MATS_PREFIX) && key.ends_with(".vmt") {
                pending_mats.insert(key);
            }
        }
        for (key, bytes) in pending_own {
            self.own.insert(key, Ok(bytes));
        }
        self.staged_slot_mats.extend(pending_mats);
        Ok(())
    }

    fn is_staged_slot_mat(&self, rel: &str) -> bool {
        let key = normalize(rel);
        key.as_str() == rel
            && key.starts_with(SLOTS_MATS_PREFIX)
            && key.ends_with(".vmt")
            && safe_rel(&key)
            && Path::new(&key)
                .components()
                .all(|c| matches!(c, std::path::Component::Normal(_)))
            && self.staged_slot_mats.contains(&key)
    }

    fn exists(&self, rel: &str) -> bool {
        let key = normalize(rel);
        if let Some(r) = self.own.get(&key) {
            return r.is_ok();
        }
        self.vfs.exists(&key)
    }

    fn is_own(&self, rel: &str) -> bool {
        let key = normalize(rel);
        if let Some(r) = self.own.get(&key) {
            return r.is_ok();
        }
        matches!(self.vfs.source_of(&key), Some(Origin::Own { .. }))
    }

    fn read_bounded(&mut self, rel: &str, max_bytes: u64) -> Result<Vec<u8>, String> {
        let key = normalize(rel);
        if !safe_rel(&key) {
            return Err(format!("недопустимый путь файла {key}"));
        }
        if let Some(r) = self.own.get(&key) {
            let b = (*r).map_err(|e| format!("не удалось прочитать {key}: {e}"))?;
            if b.is_empty() {
                return Err(format!("пустой файл {key}"));
            }
            if (b.len() as u64) > max_bytes {
                return Err(format!("файл {key} превышает допустимый размер"));
            }
            return Ok(b.to_vec());
        }
        if !self.cache.contains_key(&key) {
            if let Some(Origin::Own { bytes, .. }) = self.vfs.source_of(&key) {
                if bytes > max_bytes {
                    return Err(format!("файл {key} превышает допустимый размер"));
                }
            }
            let data = self.vfs.read(&key);
            self.cache.insert(key.clone(), data);
        }
        let Some(b) = self.cache.get(&key).and_then(Option::as_ref) else {
            return Err(format!("не найден файл {key}"));
        };
        if b.is_empty() {
            return Err(format!("пустой файл {key}"));
        }
        if (b.len() as u64) > max_bytes {
            return Err(format!("файл {key} превышает допустимый размер"));
        }
        Ok(b.clone())
    }

    fn verify_vtf(&self, rel: &str) -> Result<(), String> {
        let key = normalize(rel);
        if !safe_rel(&key) {
            return Err(format!("недопустимый путь текстуры {key}"));
        }
        if let Some(r) = self.own.get(&key) {
            let b = (*r).map_err(|_| format!("не удалось прочитать текстуру {key}"))?;
            if b.len() < 64 || b.get(0..4) != Some(b"VTF\0".as_slice()) {
                return Err(format!("повреждённая текстура {key}"));
            }
            return Ok(());
        }
        if !self.vfs.exists(&key) {
            return Err(format!("нет текстуры {key}"));
        }
        if self
            .vfs
            .origin(&key)
            .is_some_and(|p| std::fs::symlink_metadata(&p).is_ok_and(|m| m.file_type().is_symlink()))
        {
            return Err(format!("текстура {key} — ссылка на другой путь"));
        }
        match self.vfs.source_of(&key) {
            Some(Origin::Base) => Ok(()),
            Some(Origin::Own { bytes, .. }) if bytes >= 64 => Ok(()),
            _ => Err(format!("некорректная текстура {key}")),
        }
    }
}

fn is_dx_block(key: &str) -> bool {
    let k = key.trim().to_ascii_lowercase();
    let rest = ["<=", ">=", "==", "<", ">"]
        .iter()
        .find_map(|o| k.strip_prefix(o))
        .unwrap_or(k.as_str());
    let Some(digits) = rest.strip_prefix("dx") else {
        return false;
    };
    let num = digits.strip_suffix("_20b").unwrap_or(digits);
    !num.is_empty() && num.bytes().all(|b| b.is_ascii_digit())
}

/// Detects Source platform conditional suffixes such as `[$WIN32]`, `[$X360]`, `[!$OSX]`
/// outside quoted strings and `//` line comments.
fn has_platform_conditional(text: &str) -> bool {
    for line in text.lines() {
        let b = line.as_bytes();
        let mut i = 0usize;
        let mut in_quote = false;
        while i < b.len() {
            match b[i] {
                b'"' => {
                    in_quote = !in_quote;
                    i += 1;
                }
                b'/' if !in_quote && b.get(i + 1) == Some(&b'/') => break,
                b'[' if !in_quote => {
                    let mut j = i + 1;
                    while j < b.len() && matches!(b[j], b' ' | b'\t') {
                        j += 1;
                    }
                    if matches!(b.get(j), Some(b'$' | b'!')) {
                        return true;
                    }
                    i += 1;
                }
                _ => i += 1,
            }
        }
    }
    false
}

fn unsafe_vmt_path(raw: &str) -> bool {
    let t = raw.trim();
    if t.is_empty() {
        return false;
    }
    if t.starts_with(['/', '\\']) || Path::new(t).is_absolute() {
        return true;
    }
    if t.len() >= 2 && t.as_bytes()[0].is_ascii_alphabetic() && t.as_bytes()[1] == b':' {
        return true;
    }
    t.replace('\\', "/").split('/').any(|p| p == "..")
}

fn check_vmt_nodes(nodes: &[crate::kv::Node]) -> Result<(), String> {
    const CHECKED_PATH_KEYS: &[&str] = &[
        "include",
        "$basetexture",
        "$basetexture2",
        "$bumpmap",
        "$bumpmap2",
        "$normalmap",
        "$envmapmask",
        "$detail",
        "$blendmodulatetexture",
        "$phongexponenttexture",
        "$lightwarptexture",
        "$selfillummask",
        "$bottommaterial",
        "$underwateroverlay",
        "$crackmaterial",
        "$fallbackmaterial",
    ];
    fn walk(n: &crate::kv::Node, root: bool) -> Result<(), String> {
        if !root && is_dx_block(&n.key) {
            return Err("условный DirectX-материал не поддерживается".into());
        }
        for c in n.children() {
            if let Some(v) = c.str() {
                let k = c.key.to_ascii_lowercase();
                if CHECKED_PATH_KEYS.contains(&k.as_str()) && unsafe_vmt_path(v) {
                    return Err(format!("небезопасный путь в материале ({k})"));
                }
            } else {
                walk(c, false)?;
            }
        }
        Ok(())
    }

    let Some(root) = nodes
        .iter()
        .find(|n| matches!(n.value, crate::kv::Value::Block(_)))
    else {
        return Err("не удалось разобрать файл материала (.vmt)".into());
    };
    let shader = root.key.to_ascii_lowercase();
    if shader.starts_with("pbr") {
        return Err("PBR-материал не поддерживается".into());
    }
    walk(root, true)
}

fn verify_vmt_closure(
    frozen: &mut FrozenSource<'_>,
    mat: &str,
    depth: u32,
    stack: &mut HashSet<String>,
    verified: &mut HashSet<String>,
) -> Result<(), String> {
    if depth > 8 {
        return Err("слишком глубокая вложенность материалов".into());
    }
    let clean = normalize(mat)
        .trim_start_matches("materials/")
        .trim_end_matches(".vmt")
        .to_string();
    let rel = format!("materials/{clean}.vmt");
    if clean.is_empty() || !safe_rel(&rel) {
        return Err(format!("недопустимое имя материала {mat}"));
    }
    if verified.contains(&clean) {
        return Ok(());
    }
    if !stack.insert(clean.clone()) {
        return Err(format!("циклическая ссылка в материале {clean}"));
    }

    let res = (|| -> Result<(), String> {
        let bytes = frozen.read_bounded(&rel, MAX_VMT_BYTES)?;
        if bytes.contains(&0) {
            return Err(format!("повреждённый файл материала {rel}"));
        }
        let raw_text =
            std::str::from_utf8(&bytes).map_err(|_| format!("нечитаемая кодировка материала {rel}"))?;
        let text = raw_text.strip_prefix('\u{feff}').unwrap_or(raw_text);
        if has_platform_conditional(text) {
            return Err(format!("условный материал {clean} не поддерживается"));
        }
        let nodes = crate::kv::parse(text);
        let staged_dx12 = if frozen.is_staged_slot_mat(&rel)
            && staged_slot_dx12::has_any_dx_block(&nodes)
        {
            let pair =
                staged_slot_dx12::parse_staged_dx12_slot_source(frozen, &clean, &rel, text)?;
            if depth + 1 > 8 {
                return Err("слишком глубокая вложенность материалов".into());
            }
            if stack.contains(&pair.companion_clean) {
                return Err(format!("циклическая ссылка в материале {}", pair.companion_clean));
            }
            Some(pair)
        } else {
            check_vmt_nodes(&nodes)?;
            None
        };

        let refs = crate::content::import::vmt_pack_refs(
            text,
            |r| frozen.exists(r),
            |r| frozen.is_own(r),
        );
        if !refs.dx_tex.is_empty() {
            return Err(format!("условный DirectX-материал {clean} не поддерживается"));
        }
        for t in &refs.tex {
            frozen.verify_vtf(&format!("materials/{t}.vtf"))?;
        }
        if let Some(pair) = &staged_dx12 {
            let pbr_vtf_refs =
                staged_slot_dx12::parse_staged_pbr_model_companion(frozen, &pair.companion_rel)?;
            for t in &pbr_vtf_refs {
                frozen.verify_vtf(&format!("materials/{t}.vtf"))?;
            }
        }
        if let Some(inc) = refs.include {
            verify_vmt_closure(frozen, &inc, depth + 1, stack, verified)?;
        }
        let sub_mats = match &staged_dx12 {
            Some(pair) => staged_slot_dx12::stock_vmt_materials(&pair.stock_nodes),
            None => crate::content::import::vmt_materials(text),
        };
        for sub_mat in sub_mats {
            verify_vmt_closure(frozen, &sub_mat, depth + 1, stack, verified)?;
        }
        Ok(())
    })();

    stack.remove(&clean);
    if res.is_ok() {
        verified.insert(clean);
    }
    res
}

fn is_non_generated_source(norm_model: &str, original_name: &str) -> bool {
    fn strip_lead(mut s: &str) -> &str {
        loop {
            if let Some(rest) = s.strip_prefix('/') {
                s = rest;
            } else if let Some(rest) = s.strip_prefix("./") {
                s = rest;
            } else {
                return s;
            }
        }
    }

    let norm = normalize(norm_model);
    if !norm.starts_with("models/")
        || !safe_rel(&norm)
        || norm.starts_with(SLOTS_PREFIX)
        || norm.starts_with(SCALED_PREFIX)
    {
        return false;
    }
    let orig = normalize(original_name);
    let mut orig_rel = strip_lead(orig.trim());
    if let Some(rest) = orig_rel.strip_prefix("models/") {
        orig_rel = strip_lead(rest);
    }
    orig_rel != "rh_slots"
        && !orig_rel.starts_with("rh_slots/")
        && orig_rel != "rh_scaled"
        && !orig_rel.starts_with("rh_scaled/")
}

/// Maps each material slot in `model.material_candidates` (aligned by index with
/// `model.material_smd_names`) to whether any triangle across all validated source LODs uses it.
/// Returns `None` if usage data is unavailable or inconsistent so callers fail closed.
fn used_material_slots(model: &qa_prop_variant::validate::ValidatedModel) -> Option<Vec<bool>> {
    let n = model.material_candidates.len();
    if n == 0 || n != model.material_smd_names.len() || model.lods.is_empty() {
        return None;
    }
    let mut slot_by_name: HashMap<String, usize> = HashMap::with_capacity(n);
    for (idx, smd_name) in model.material_smd_names.iter().enumerate() {
        let low = smd_name.to_ascii_lowercase();
        if low.is_empty() || low.trim() != low.as_str() || slot_by_name.insert(low, idx).is_some() {
            return None;
        }
    }
    let mut used = vec![false; n];
    for (expected_lod, lod) in model.lods.iter().enumerate() {
        if lod.lod_index != expected_lod || lod.triangles.is_empty() {
            return None;
        }
        for tri in &lod.triangles {
            let key = tri.material_smd_name.to_ascii_lowercase();
            let &idx = slot_by_name.get(&key)?;
            used[idx] = true;
        }
    }
    for tri in &model.triangles {
        let key = tri.material_smd_name.to_ascii_lowercase();
        let &idx = slot_by_name.get(&key)?;
        used[idx] = true;
    }
    if used.iter().any(|&u| u) {
        Some(used)
    } else {
        None
    }
}

fn is_genuinely_absent_root_vmt(frozen: &FrozenSource<'_>, cands: &[String]) -> bool {
    if cands.is_empty() {
        return false;
    }
    cands.iter().all(|cand| {
        let clean = normalize(cand)
            .trim_start_matches("materials/")
            .trim_end_matches(".vmt")
            .to_string();
        let rel = format!("materials/{clean}.vmt");
        !clean.is_empty()
            && !clean.ends_with('/')
            && safe_rel(&rel)
            && !frozen.own.contains_key(&rel)
            && !frozen.vfs.exists(&rel)
    })
}

/// Certifies that every material referenced by `model` resolves cleanly to a readable VMT and
/// complete VTF/include closure in the frozen build sources, without silently redefining PBR or
/// conditional materials. On non-`rh_slots`/non-`rh_scaled` sources, a genuinely absent root VMT
/// may be skipped only for an unused material slot (no triangles in any validated source LOD).
fn verify_model_material_closure(
    frozen: &mut FrozenSource<'_>,
    norm_model: &str,
    model: &qa_prop_variant::validate::ValidatedModel,
) -> Result<(), String> {
    if model.material_candidates.is_empty() {
        return Err("у модели нет материалов".into());
    }
    let allow_skip_unused_missing = is_non_generated_source(norm_model, &model.original_name);
    let used_slots = allow_skip_unused_missing
        .then(|| used_material_slots(model))
        .flatten();
    let mut stack = HashSet::new();
    let mut verified = HashSet::new();
    for (idx, (raw_name, cands)) in model.material_candidates.iter().enumerate() {
        let resolved = cands.iter().find_map(|cand| {
            let clean = normalize(cand)
                .trim_start_matches("materials/")
                .trim_end_matches(".vmt")
                .to_string();
            let rel = format!("materials/{clean}.vmt");
            (safe_rel(&rel) && frozen.exists(&rel)).then_some(clean)
        });
        let Some(mat) = resolved else {
            if used_slots.as_ref().is_some_and(|u| !u[idx])
                && is_genuinely_absent_root_vmt(frozen, cands)
            {
                crate::wlog!(
                    "scaled prop skipping absent unused material {raw_name:?} for {norm_model}"
                );
                continue;
            }
            return Err(format!("не найден материал «{raw_name}»"));
        };
        verify_vmt_closure(frozen, &mat, 0, &mut stack, &mut verified)?;
    }
    Ok(())
}

fn is_reparse(m: &std::fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;
        m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
    }
    #[cfg(not(windows))]
    {
        m.file_type().is_symlink()
    }
}

fn is_verbatim_path(path: &Path) -> bool {
    matches!(
        path.components().next(),
        Some(std::path::Component::Prefix(p)) if p.kind().is_verbatim()
    )
}

fn native_path_len(path: &Path) -> usize {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        let wide = path.as_os_str().encode_wide().count();
        let bytes = path.to_string_lossy().len();
        wide.max(bytes)
    }
    #[cfg(not(windows))]
    {
        path.as_os_str().len()
    }
}

/// Matches only per-invocation StudioMDL temp directories (`s<pid>-<seq>`).
fn is_our_temp_name(name: &str) -> bool {
    let Some((pid, seq)) = name.strip_prefix('s').and_then(|r| r.split_once('-')) else {
        return false;
    };
    crate::gameview::field(pid, u32::MAX.into()) && crate::gameview::field(seq, u64::MAX.into())
}

/// Matches only per-build scaled model search directories (`r<pid>-<seq>`).
fn is_our_search_temp_name(name: &str) -> bool {
    let Some((pid, seq)) = name.strip_prefix('r').and_then(|r| r.split_once('-')) else {
        return false;
    };
    crate::gameview::field(pid, u32::MAX.into()) && crate::gameview::field(seq, u64::MAX.into())
}

fn strip_verbatim(p: PathBuf) -> PathBuf {
    let s = p.to_string_lossy();
    if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
        PathBuf::from(format!(r"\\{rest}"))
    } else if let Some(rest) = s.strip_prefix(r"\\?\") {
        PathBuf::from(rest)
    } else {
        p
    }
}

fn canonical_plain(p: &Path) -> PathBuf {
    std::fs::canonicalize(p)
        .map(strip_verbatim)
        .unwrap_or_else(|_| std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf()))
}

/// Roots under which scaled-asset temporary directories must never be created:
/// the game installation, the real map source directory, and real source/content search folders.
fn forbidden_temp_roots(setup: &super::Setup, source: &Path, work: &Path) -> Vec<PathBuf> {
    let mut roots = Vec::new();
    if !setup.game.as_os_str().is_empty() {
        roots.push(setup.game.clone());
        if let Some(install) = setup.game.parent().filter(|p| p.parent().is_some()) {
            roots.push(install.to_path_buf());
        }
    }
    if !source.as_os_str().is_empty() {
        if let Some(src_dir) = std::path::absolute(source)
            .ok()
            .and_then(|p| p.parent().map(Path::to_path_buf))
            .filter(|p| !p.as_os_str().is_empty())
        {
            roots.push(src_dir);
        }
    }
    for dir in &setup.search {
        if !dir.as_os_str().is_empty() && !super::within(dir, work) {
            roots.push(dir.clone());
        }
    }
    roots
}

fn is_under_forbidden(candidate: &Path, forbidden_roots: &[PathBuf]) -> bool {
    let cand_abs = std::path::absolute(candidate).unwrap_or_else(|_| candidate.to_path_buf());
    let cand_canon = canonical_plain(&cand_abs);
    for root in forbidden_roots {
        if root.as_os_str().is_empty() {
            continue;
        }
        let root_abs = std::path::absolute(root).unwrap_or_else(|_| root.to_path_buf());
        let root_canon = canonical_plain(&root_abs);
        for (c, r) in [
            (cand_abs.as_path(), root_abs.as_path()),
            (cand_canon.as_path(), root_canon.as_path()),
        ] {
            if r.parent().is_some() {
                if super::within(c, r) {
                    return true;
                }
            } else if super::parts(c) == super::parts(r) {
                return true;
            }
        }
    }
    false
}

fn verify_temp_base(temp_base: &Path, forbidden_roots: &[PathBuf]) -> Result<PathBuf, String> {
    let temp_base: PathBuf = temp_base.components().collect();
    if !temp_base.is_absolute()
        || is_verbatim_path(&temp_base)
        || temp_base
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
        || temp_base.to_str().is_none()
        || !crate::gameview::plain_dir(&temp_base)
    {
        crate::wlog!("scaled prop temp base unusable: {}", temp_base.display());
        return Err("временная папка системы недоступна для компиляции модели".into());
    }
    if temp_base.to_string_lossy().contains(',') {
        crate::wlog!(
            "scaled prop temp base contains comma incompatible with -insert_search_path: {}",
            temp_base.display()
        );
        return Err("временная папка системы содержит запятую, несовместимую с компилятором карты".into());
    }
    if is_under_forbidden(&temp_base, forbidden_roots) {
        crate::wlog!(
            "scaled prop temp base points inside game or source directory: {}",
            temp_base.display()
        );
        return Err("временная папка системы указывает внутрь папки игры или исходников карты".into());
    }
    Ok(temp_base)
}

fn ensure_plain_subdir(root: &Path, rel: &Path) -> Result<PathBuf, String> {
    if !crate::gameview::plain_dir(root) {
        return Err(format!("{}: не обычная папка", root.display()));
    }
    let mut cur = root.to_path_buf();
    for comp in rel.components() {
        match comp {
            std::path::Component::Normal(seg) => {
                cur.push(seg);
                match std::fs::create_dir(&cur) {
                    Ok(()) => {}
                    Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                    Err(e) => return Err(format!("{}: {e}", cur.display())),
                }
                if !crate::gameview::plain_dir(&cur) {
                    return Err(format!("{}: не обычная папка", cur.display()));
                }
            }
            std::path::Component::CurDir => {}
            _ => return Err(format!("недопустимый относительный путь {}", rel.display())),
        }
    }
    Ok(cur)
}

fn write_new_plain_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let Some(parent) = path.parent() else {
        return Err(format!("{}: нет родительской папки", path.display()));
    };
    if !crate::gameview::plain_dir(parent) {
        return Err(format!("{}: не обычная папка", parent.display()));
    }
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    if let Err(e) = f.write_all(bytes) {
        drop(f);
        let _ = std::fs::remove_file(path);
        return Err(format!("{}: {e}", path.display()));
    }
    Ok(())
}

fn read_bounded_disk(path: &Path, max_bytes: u64) -> Result<Vec<u8>, String> {
    let lm = std::fs::symlink_metadata(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if !lm.is_file() || is_reparse(&lm) {
        return Err(format!("некорректный файл {}", path.display()));
    }
    let mut opts = std::fs::OpenOptions::new();
    opts.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        opts.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    let f = opts.open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let meta = f.metadata().map_err(|e| format!("{}: {e}", path.display()))?;
    if !meta.is_file() || is_reparse(&meta) || meta.len() == 0 {
        return Err(format!("отсутствует или пуст файл {}", path.display()));
    }
    if meta.len() > max_bytes {
        return Err(format!("файл {} превышает допустимый размер", path.display()));
    }
    let mut buf = Vec::with_capacity(meta.len() as usize);
    let mut limited = f.take(max_bytes + 1);
    limited
        .read_to_end(&mut buf)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    if (buf.len() as u64) > max_bytes {
        return Err(format!("файл {} превысил допустимый размер при чтении", path.display()));
    }
    Ok(buf)
}

fn read_pipe_bounded(mut pipe: impl Read + Send + 'static) -> std::thread::JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut out = Vec::new();
        let mut buf = [0u8; 4096];
        loop {
            match pipe.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    let room = MAX_LOG_STREAM_BYTES.saturating_sub(out.len());
                    if room > 0 {
                        out.extend_from_slice(&buf[..n.min(room)]);
                    }
                }
            }
        }
        out
    })
}

#[derive(Debug)]
enum VariantBuildOutcome {
    /// Compiled, verified companion files: `(normalized_game_path, bytes)` plus the variant `.mdl` game path.
    Built {
        model_path: String,
        files: Vec<(String, Vec<u8>)>,
    },
    /// Safe fallback with plain Russian explanation.
    Fallback(String),
    /// Build was cancelled by user while running.
    Cancelled,
}

struct StudioMdlPaths {
    game_dir: PathBuf,
    gameinfo_path: PathBuf,
    qc_path: PathBuf,
    ref_path: PathBuf,
    phys_path: PathBuf,
}

fn check_studiomdl_paths(
    job_dir: &Path,
    out_stem_rel: &str,
    qc_filename: &str,
    ref_smd_filename: &str,
    phys_smd_filename: &str,
) -> Result<StudioMdlPaths, String> {
    if !job_dir.is_absolute() || is_verbatim_path(job_dir) || job_dir.to_str().is_none() {
        return Err("временная папка системы недоступна для компиляции модели".into());
    }
    for name in [qc_filename, ref_smd_filename, phys_smd_filename] {
        let single_normal = matches!(
            Path::new(name).components().collect::<Vec<_>>().as_slice(),
            [std::path::Component::Normal(_)]
        );
        if name.is_empty() || name.contains(['/', '\\', '\0']) || !single_normal {
            return Err("некорректное имя временного файла модели".into());
        }
    }

    let game_dir = job_dir.join("g");
    let src_dir = job_dir.join("s");
    let gameinfo_path = game_dir.join("gameinfo.txt");
    let qc_path = src_dir.join(qc_filename);
    let ref_path = src_dir.join(ref_smd_filename);
    let phys_path = src_dir.join(phys_smd_filename);
    let out_mdl_path = game_dir.join(format!("{out_stem_rel}.mdl"));
    let Some(model_parent) = out_mdl_path.parent().map(Path::to_path_buf) else {
        return Err("некорректное имя выходной модели".into());
    };

    for dir in [job_dir, &game_dir, &src_dir, &model_parent] {
        if dir.to_str().is_none() || native_path_len(dir) > LEGACY_WIN_MAX_DIR_PATH {
            return Err("слишком длинный путь во временной папке для studiomdl++.exe".into());
        }
    }

    // Check every native path StudioMDL++ reads or writes, including the longest model
    // companions (.dx90.vtx / .dx80.vtx), against legacy Windows MAX_PATH.
    let companion_paths = [
        out_mdl_path,
        game_dir.join(format!("{out_stem_rel}.vvd")),
        game_dir.join(format!("{out_stem_rel}.dx90.vtx")),
        game_dir.join(format!("{out_stem_rel}.dx80.vtx")),
        game_dir.join(format!("{out_stem_rel}.sw.vtx")),
        game_dir.join(format!("{out_stem_rel}.phy")),
    ];
    for file in [&gameinfo_path, &qc_path, &ref_path, &phys_path]
        .into_iter()
        .chain(companion_paths.iter())
    {
        if file.to_str().is_none() || native_path_len(file) > LEGACY_WIN_MAX_FILE_PATH {
            return Err("слишком длинный путь во временной папке для studiomdl++.exe".into());
        }
    }

    Ok(StudioMdlPaths {
        game_dir,
        gameinfo_path,
        qc_path,
        ref_path,
        phys_path,
    })
}

fn create_studiomdl_temp_dir(
    temp_base: &Path,
    forbidden_roots: &[PathBuf],
    out_stem_rel: &str,
    qc_filename: &str,
    ref_smd_filename: &str,
    phys_smd_filename: &str,
) -> Result<(crate::gameview::Owned, StudioMdlPaths), String> {
    let temp_base = verify_temp_base(temp_base, forbidden_roots)?;

    let parent = temp_base.join(TEMP_PARENT);
    if is_under_forbidden(&parent, forbidden_roots) {
        crate::wlog!(
            "scaled prop temp parent points inside game or source directory: {}",
            parent.display()
        );
        return Err("временная папка системы указывает внутрь папки игры или исходников карты".into());
    }
    let pid = std::process::id();
    let probe_seq = NEXT_TEMP_SEQ.load(Ordering::Relaxed);
    let probe_job = parent.join(format!("s{pid}-{probe_seq}"));
    // Reject overly long temporary paths before creating anything on disk.
    check_studiomdl_paths(
        &probe_job,
        out_stem_rel,
        qc_filename,
        ref_smd_filename,
        phys_smd_filename,
    )?;

    match std::fs::create_dir(&parent) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => {
            crate::wlog!("scaled prop temp parent {}: {e}", parent.display());
            return Err("временная папка недоступна для записи".into());
        }
    }
    if !crate::gameview::plain_dir(&parent) {
        crate::wlog!(
            "scaled prop temp parent is not a plain dir: {}",
            parent.display()
        );
        return Err("временная папка недоступна для записи".into());
    }

    // Sweep only stale directories created by our own StudioMDL invocations.
    crate::gameview::sweep_named(&parent, TEMP_MARK, is_our_temp_name);

    for _ in 0..TEMP_NAME_TRIES {
        let seq = NEXT_TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let name = format!("s{pid}-{seq}");
        let candidate = parent.join(&name);
        let paths = check_studiomdl_paths(
            &candidate,
            out_stem_rel,
            qc_filename,
            ref_smd_filename,
            phys_smd_filename,
        )?;
        match crate::gameview::Owned::create(&parent, &name, TEMP_MARK) {
            Ok(owned) => {
                if !crate::gameview::plain_dir(owned.path()) {
                    crate::wlog!(
                        "scaled prop temp job dir is not a plain dir: {}",
                        owned.path().display()
                    );
                    return Err("не удалось создать временную папку компиляции".into());
                }
                return Ok((owned, paths));
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => {
                crate::wlog!("scaled prop temp job dir {}: {e}", candidate.display());
                return Err("не удалось создать временную папку компиляции".into());
            }
        }
    }

    Err("не удалось создать временную папку компиляции".into())
}

#[allow(clippy::too_many_arguments)]
fn prepare_studiomdl_workspace(
    temp_base: &Path,
    forbidden_roots: &[PathBuf],
    out_mdl_rel: &str,
    qc_filename: &str,
    ref_smd_filename: &str,
    phys_smd_filename: &str,
    ref_smd: &str,
    phys_smd: &str,
    qc_text: &str,
) -> Result<(crate::gameview::Owned, StudioMdlPaths, String), String> {
    let norm_out_mdl = normalize(out_mdl_rel);
    let Some(out_stem_rel) = norm_out_mdl.strip_suffix(".mdl") else {
        return Err("некорректное имя выходной модели".into());
    };
    if !norm_out_mdl.starts_with(SCALED_PREFIX) || !safe_rel(&norm_out_mdl) {
        return Err("небезопасный путь выходной модели".into());
    }

    let (job_owned, paths) = create_studiomdl_temp_dir(
        temp_base,
        forbidden_roots,
        out_stem_rel,
        qc_filename,
        ref_smd_filename,
        phys_smd_filename,
    )?;

    if let Err(e) = ensure_plain_subdir(job_owned.path(), Path::new("g"))
        .and_then(|_| ensure_plain_subdir(job_owned.path(), Path::new("s")))
    {
        crate::wlog!("scaled prop temp dirs: {e}");
        return Err("не удалось подготовить рабочую папку компиляции".into());
    }

    let gameinfo = "\"GameInfo\"\n{\n\tgame\t\"RustyHammerScaledProp\"\n\tFileSystem\n\t{\n\t\tSteamAppId\t4000\n\t\tSearchPaths\n\t\t{\n\t\t\tGame\t|gameinfo_path|.\n\t\t}\n\t}\n}\n";
    if let Err(e) = write_new_plain_file(&paths.gameinfo_path, gameinfo.as_bytes()) {
        crate::wlog!("scaled prop gameinfo: {e}");
        return Err("не удалось подготовить рабочую папку компиляции".into());
    }
    if let Some(model_rel_parent) = Path::new(&norm_out_mdl).parent() {
        if let Err(e) = ensure_plain_subdir(&paths.game_dir, model_rel_parent) {
            crate::wlog!("scaled prop models dir: {e}");
            return Err("не удалось подготовить папку модели".into());
        }
    }

    for (p, text) in [
        (&paths.ref_path, ref_smd),
        (&paths.phys_path, phys_smd),
        (&paths.qc_path, qc_text),
    ] {
        if let Err(e) = write_new_plain_file(p, text.as_bytes()) {
            crate::wlog!("scaled prop write {}: {e}", p.display());
            return Err("не удалось записать исходники модели".into());
        }
    }

    Ok((job_owned, paths, out_stem_rel.to_string()))
}

/// Runs `studiomdl++.exe` in a short, uniquely owned temporary directory under the verified
/// system temp base with local-only `gameinfo.txt`, checks exit status and diagnostics,
/// reads all four compiled companions, and verifies them strictly against `prepared`.
fn compile_variant_isolated_in(
    st: &Arc<Mutex<JobState>>,
    studiomdl_exe: &Path,
    temp_base: &Path,
    forbidden_roots: &[PathBuf],
    gentle: bool,
    prepared: &PreparedVariantSource,
) -> VariantBuildOutcome {
    let out_mdl_rel = normalize(&prepared.out_name.game_path);
    let (_job_owned, paths, out_stem_rel) = match prepare_studiomdl_workspace(
        temp_base,
        forbidden_roots,
        &out_mdl_rel,
        &prepared.qc_filename,
        &prepared.ref_smd_filename,
        &prepared.phys_smd_filename,
        &prepared.ref_smd,
        &prepared.phys_smd,
        &prepared.qc_text,
    ) {
        Ok(v) => v,
        Err(why) => return VariantBuildOutcome::Fallback(why),
    };

    let Some(src_dir) = paths.qc_path.parent() else {
        return VariantBuildOutcome::Fallback("некорректное имя временного файла модели".into());
    };
    let mut staged_names: HashSet<String> = [
        prepared.qc_filename.as_str(),
        prepared.ref_smd_filename.as_str(),
        prepared.phys_smd_filename.as_str(),
    ]
    .into_iter()
    .map(str::to_ascii_lowercase)
    .collect();
    for (lod_name, lod_smd) in prepared.lod_smd_files() {
        let single_normal = matches!(
            Path::new(lod_name).components().collect::<Vec<_>>().as_slice(),
            [std::path::Component::Normal(_)]
        );
        if lod_name.is_empty()
            || lod_name == "."
            || lod_name == ".."
            || !lod_name.is_ascii()
            || lod_name.bytes().any(|b| b.is_ascii_control())
            || lod_name.contains(['/', '\\', '\0', ':'])
            || !single_normal
            || !staged_names.insert(lod_name.to_ascii_lowercase())
        {
            return VariantBuildOutcome::Fallback("некорректное имя временного файла модели".into());
        }
        let lod_path = src_dir.join(lod_name);
        if lod_path.to_str().is_none() || native_path_len(&lod_path) > LEGACY_WIN_MAX_FILE_PATH {
            return VariantBuildOutcome::Fallback(
                "слишком длинный путь во временной папке для studiomdl++.exe".into(),
            );
        }
        if let Err(e) = write_new_plain_file(&lod_path, lod_smd.as_bytes()) {
            crate::wlog!("scaled prop write {}: {e}", lod_path.display());
            return VariantBuildOutcome::Fallback("не удалось записать исходники модели".into());
        }
    }

    if st.lock().unwrap().cancelled {
        return VariantBuildOutcome::Cancelled;
    }

    let (Some(game_arg), Some(qc_arg)) = (paths.game_dir.to_str(), paths.qc_path.to_str()) else {
        return VariantBuildOutcome::Fallback(
            "временная папка системы недоступна для компиляции модели".into(),
        );
    };
    let mut cmd = Command::new(studiomdl_exe);
    cmd.args(["-game", game_arg, "-nop4", qc_arg])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(d) = studiomdl_exe.parent() {
        cmd.current_dir(d);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(super::NO_WINDOW | if gentle { super::IDLE } else { super::BELOW_NORMAL });
    }
    #[cfg(not(windows))]
    let _ = gentle;

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            crate::wlog!("studiomdl++ spawn failed: {e}");
            return VariantBuildOutcome::Fallback("не удалось запустить studiomdl++.exe".into());
        }
    };
    super::CURRENT.store(child.id(), Ordering::Relaxed);
    let out_handle = read_pipe_bounded(child.stdout.take().unwrap());
    let err_handle = read_pipe_bounded(child.stderr.take().unwrap());

    let t0 = Instant::now();
    let exit_code = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status.code().unwrap_or(-1),
            Ok(None) => {
                if st.lock().unwrap().cancelled {
                    let _ = child.kill();
                    let _ = child.wait();
                    super::CURRENT.store(0, Ordering::Relaxed);
                    let _ = out_handle.join();
                    let _ = err_handle.join();
                    return VariantBuildOutcome::Cancelled;
                }
                if t0.elapsed() > STUDIOMDL_TIMEOUT {
                    let _ = child.kill();
                    let _ = child.wait();
                    super::CURRENT.store(0, Ordering::Relaxed);
                    let _ = out_handle.join();
                    let _ = err_handle.join();
                    return VariantBuildOutcome::Fallback(
                        "превышено время компиляции модели".into(),
                    );
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                super::CURRENT.store(0, Ordering::Relaxed);
                let _ = out_handle.join();
                let _ = err_handle.join();
                crate::wlog!("studiomdl++ wait failed: {e}");
                return VariantBuildOutcome::Fallback("ошибка ожидания studiomdl++.exe".into());
            }
        }
    };
    super::CURRENT.store(0, Ordering::Relaxed);

    let stdout_bytes = out_handle.join().unwrap_or_default();
    let stderr_bytes = err_handle.join().unwrap_or_default();

    let lines: Vec<String> = String::from_utf8_lossy(&stdout_bytes)
        .lines()
        .chain(String::from_utf8_lossy(&stderr_bytes).lines())
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
        .collect();

    if let Err(diag) = check_studiomdl_output(
        exit_code,
        &lines,
        &prepared.source_model.material_smd_names,
        &prepared.out_name.qc_modelname,
    ) {
        crate::wlog!("studiomdl++ rejected {}: {diag}", prepared.out_name.game_path);
        return VariantBuildOutcome::Fallback(
            "компилятор модели сообщил об ошибке или предупреждении геометрии".into(),
        );
    }

    let comp_rels = [
        (format!("{out_stem_rel}.mdl"), MAX_MDL_BYTES),
        (format!("{out_stem_rel}.vvd"), MAX_VVD_BYTES),
        (format!("{out_stem_rel}.dx90.vtx"), MAX_VTX_BYTES),
        (format!("{out_stem_rel}.phy"), MAX_PHY_BYTES),
    ];
    let mut comp_bytes = Vec::with_capacity(4);
    for (rel, limit) in &comp_rels {
        match read_bounded_disk(&paths.game_dir.join(rel), *limit) {
            Ok(b) => comp_bytes.push((rel.clone(), b)),
            Err(e) => {
                crate::wlog!("studiomdl++ missing companion {rel}: {e}");
                return VariantBuildOutcome::Fallback(
                    "компилятор не создал полный набор файлов модели".into(),
                );
            }
        }
    }

    let compiled = CompiledModelBytes {
        mdl: &comp_bytes[0].1,
        vvd: &comp_bytes[1].1,
        dx90_vtx: &comp_bytes[2].1,
        phy: &comp_bytes[3].1,
    };
    if let Err(e) = verify_compiled_variant(prepared, &compiled) {
        crate::wlog!("scaled prop verify failed for {}: {e}", prepared.out_name.game_path);
        return VariantBuildOutcome::Fallback(
            "собранная модель не прошла проверку геометрии и коллизии".into(),
        );
    }

    VariantBuildOutcome::Built {
        model_path: out_mdl_rel,
        files: comp_bytes,
    }
}

/// Full production pipeline for one distinct `(norm_model, scale)` candidate:
/// frozen bounded read -> strict validation & in-memory QC/SMD -> VFS material closure ->
/// preexisting path check -> isolated StudioMDL++ compile -> strict companion/geometry verification.
#[allow(clippy::too_many_arguments)]
fn build_verified_variant(
    st: &Arc<Mutex<JobState>>,
    studiomdl_exe: &Path,
    temp_base: &Path,
    forbidden_roots: &[PathBuf],
    gentle: bool,
    frozen: &mut FrozenSource<'_>,
    packed_keys: &BTreeSet<String>,
    norm_model: &str,
    scale: f64,
) -> VariantBuildOutcome {
    let Some(stem) = norm_model.strip_suffix(".mdl") else {
        return VariantBuildOutcome::Fallback("неподдерживаемый путь модели".into());
    };
    let mdl = match frozen.read_bounded(norm_model, MAX_MDL_BYTES) {
        Ok(b) => b,
        Err(e) => return VariantBuildOutcome::Fallback(e),
    };
    let vvd = match frozen.read_bounded(&format!("{stem}.vvd"), MAX_VVD_BYTES) {
        Ok(b) => b,
        Err(e) => return VariantBuildOutcome::Fallback(e),
    };
    let dx90_vtx = match frozen.read_bounded(&format!("{stem}.dx90.vtx"), MAX_VTX_BYTES) {
        Ok(b) => b,
        Err(e) => return VariantBuildOutcome::Fallback(e),
    };
    let phy = match frozen.read_bounded(&format!("{stem}.phy"), MAX_PHY_BYTES) {
        Ok(b) => b,
        Err(e) => return VariantBuildOutcome::Fallback(e),
    };

    let src_bytes = SourceModelBytes {
        mdl: &mdl,
        vvd: &vvd,
        dx90_vtx: &dx90_vtx,
        phy: &phy,
    };
    let digest_hex = variant_digest_hex(norm_model, scale, &src_bytes);
    let prepared = match prepare_editor_variant_source(&src_bytes, norm_model, scale, &digest_hex) {
        Ok(p) => p,
        Err(e) => {
            crate::wlog!("scaled prop rejected {norm_model} @ {scale}: {e}");
            return VariantBuildOutcome::Fallback(
                "модель не относится к поддерживаемым жёстким статическим пропам".into(),
            );
        }
    };

    if let Err(e) = verify_model_material_closure(frozen, norm_model, &prepared.source_model) {
        crate::wlog!("scaled prop material closure failed for {norm_model}: {e}");
        return VariantBuildOutcome::Fallback(format!("не удалось проверить материалы ({e})"));
    }

    let out_mdl_rel = normalize(&prepared.out_name.game_path);
    let Some(out_stem_rel) = out_mdl_rel.strip_suffix(".mdl") else {
        return VariantBuildOutcome::Fallback("некорректное имя выходной модели".into());
    };
    if !out_mdl_rel.starts_with(SCALED_PREFIX) || !safe_rel(&out_mdl_rel) {
        return VariantBuildOutcome::Fallback("небезопасный путь выходной модели".into());
    }
    if out_mdl_rel.len() > BSP_SPRP_MAX_NAME_BYTES {
        return VariantBuildOutcome::Fallback("слишком длинное имя выходной модели".into());
    }
    for ext in [".mdl", ".vvd", ".dx90.vtx", ".phy"] {
        let rel = format!("{out_stem_rel}{ext}");
        if frozen.exists(&rel) || packed_keys.contains(&rel) {
            return VariantBuildOutcome::Fallback(
                "путь сгенерированного варианта уже занят".into(),
            );
        }
    }

    compile_variant_isolated_in(st, studiomdl_exe, temp_base, forbidden_roots, gentle, &prepared)
}

fn check_search_root_path(root: &Path) -> Result<(), String> {
    if !root.is_absolute() || is_verbatim_path(root) || root.to_str().is_none() {
        return Err("временная папка системы недоступна для моделей".into());
    }
    if root.to_string_lossy().contains(',') {
        return Err(
            "временная папка системы содержит запятую, несовместимую с компилятором карты".into(),
        );
    }
    let scaled_dir = root.join("models").join("rh_scaled");
    for dir in [root, scaled_dir.as_path()] {
        if dir.to_str().is_none() || native_path_len(dir) > LEGACY_WIN_MAX_DIR_PATH {
            return Err("слишком длинный путь временной папки для компилятора карты".into());
        }
    }
    Ok(())
}

fn create_scaled_search_dir(
    temp_base: &Path,
    forbidden_roots: &[PathBuf],
) -> Result<crate::gameview::Owned, String> {
    let temp_base = verify_temp_base(temp_base, forbidden_roots)?;

    let parent = temp_base.join(SEARCH_TEMP_PARENT);
    if is_under_forbidden(&parent, forbidden_roots) {
        crate::wlog!(
            "scaled prop search parent points inside game or source directory: {}",
            parent.display()
        );
        return Err("временная папка системы указывает внутрь папки игры или исходников карты".into());
    }

    let pid = std::process::id();
    let probe_seq = NEXT_SEARCH_SEQ.load(Ordering::Relaxed);
    let probe_root = parent.join(format!("r{pid}-{probe_seq}"));
    // Reject overly long temporary paths before creating anything on disk.
    check_search_root_path(&probe_root)?;

    match std::fs::create_dir(&parent) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => {
            crate::wlog!("scaled prop search parent {}: {e}", parent.display());
            return Err("временная папка недоступна для записи".into());
        }
    }
    if !crate::gameview::plain_dir(&parent) {
        crate::wlog!(
            "scaled prop search parent is not a plain dir: {}",
            parent.display()
        );
        return Err("временная папка недоступна для записи".into());
    }

    // Sweep only stale directories created by our own scaled-prop search roots.
    crate::gameview::sweep_named(&parent, SEARCH_TEMP_MARK, is_our_search_temp_name);

    for _ in 0..TEMP_NAME_TRIES {
        let seq = NEXT_SEARCH_SEQ.fetch_add(1, Ordering::Relaxed);
        let name = format!("r{pid}-{seq}");
        let candidate = parent.join(&name);
        check_search_root_path(&candidate)?;
        match crate::gameview::Owned::create(&parent, &name, SEARCH_TEMP_MARK) {
            Ok(owned) => {
                if !crate::gameview::plain_dir(owned.path()) {
                    crate::wlog!(
                        "scaled prop search root is not a plain dir: {}",
                        owned.path().display()
                    );
                    return Err("не удалось создать временную папку моделей".into());
                }
                if is_under_forbidden(owned.path(), forbidden_roots) {
                    crate::wlog!(
                        "scaled prop search root points inside game or source directory: {}",
                        owned.path().display()
                    );
                    return Err(
                        "временная папка системы указывает внутрь папки игры или исходников карты"
                            .into(),
                    );
                }
                return Ok(owned);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => {
                crate::wlog!("scaled prop search root {}: {e}", candidate.display());
                return Err("не удалось создать временную папку моделей".into());
            }
        }
    }

    Err("не удалось создать временную папку моделей".into())
}

pub(super) fn create_short_slot_search_dir(
    setup: &super::Setup,
    source: &Path,
    work: &Path,
    files: &[(String, Vec<u8>)],
) -> Result<crate::gameview::Owned, String> {
    let forbidden = forbidden_temp_roots(setup, source, work);
    let lease = create_scaled_search_dir(&std::env::temp_dir(), &forbidden)?;
    check_slot_search_file_paths(lease.path(), files)?;
    Ok(lease)
}

pub(super) fn check_slot_search_file_paths(
    root: &Path,
    files: &[(String, Vec<u8>)],
) -> Result<(), String> {
    const SLOTS_MATS_PREFIX: &str = "materials/models/rh_slots/";
    check_search_root_path(root)?;
    for (rel, _) in files {
        let allowed = rel.starts_with(SLOTS_PREFIX) || rel.starts_with(SLOTS_MATS_PREFIX);
        if !allowed
            || normalize(rel) != *rel
            || !safe_rel(rel)
            || Path::new(rel)
                .components()
                .any(|c| !matches!(c, std::path::Component::Normal(_)))
        {
            return Err(format!("недопустимый путь сгенерированного файла слота {rel}"));
        }
        let mut cur = root.to_path_buf();
        let mut parts = rel.split('/').peekable();
        while let Some(part) = parts.next() {
            if part.is_empty() {
                return Err(format!("недопустимый путь сгенерированного файла слота {rel}"));
            }
            cur.push(part);
            if parts.peek().is_some()
                && (cur.to_str().is_none() || native_path_len(&cur) > LEGACY_WIN_MAX_DIR_PATH)
            {
                return Err(
                    "путь к папке моделей слотов нельзя использовать — он слишком длинный для компилятора карты"
                        .into(),
                );
            }
        }
        if !super::within(&cur, root) || is_verbatim_path(&cur) || cur.to_str().is_none() {
            return Err(format!("недопустимый путь сгенерированного файла слота {rel}"));
        }
        if native_path_len(&cur) > LEGACY_WIN_MAX_FILE_PATH {
            return Err(
                "путь к файлу модели слотов нельзя использовать — он слишком длинный для компилятора карты"
                    .into(),
            );
        }
    }
    Ok(())
}

fn validate_variant_companions(
    norm_out: &str,
    files: Vec<(String, Vec<u8>)>,
) -> Result<Vec<(String, Vec<u8>)>, String> {
    if !norm_out.starts_with(SCALED_PREFIX) || !safe_rel(norm_out) {
        return Err("небезопасный путь выходной модели".into());
    }
    if norm_out.len() > BSP_SPRP_MAX_NAME_BYTES {
        return Err("слишком длинное имя выходной модели".into());
    }
    let Some(out_stem) = norm_out.strip_suffix(".mdl") else {
        return Err("некорректное имя выходной модели".into());
    };
    let expected = [
        format!("{out_stem}.mdl"),
        format!("{out_stem}.vvd"),
        format!("{out_stem}.dx90.vtx"),
        format!("{out_stem}.phy"),
    ];
    if files.len() != expected.len() {
        return Err("компилятор не создал полный набор файлов модели".into());
    }
    let mut by_rel: HashMap<String, Vec<u8>> = HashMap::with_capacity(expected.len());
    for (rel, bytes) in files {
        let norm = normalize(&rel);
        if !norm.starts_with(SCALED_PREFIX) || !safe_rel(&norm) {
            return Err(format!("недопустимый путь сгенерированного файла {norm}"));
        }
        if bytes.is_empty() {
            return Err(format!("пустой сгенерированный файл {norm}"));
        }
        if by_rel.insert(norm, bytes).is_some() {
            return Err("дублирующийся файл сгенерированной модели".into());
        }
    }
    let mut ordered = Vec::with_capacity(expected.len());
    for rel in expected {
        let Some(bytes) = by_rel.remove(&rel) else {
            return Err(format!("отсутствует обязательный файл модели {rel}"));
        };
        ordered.push((rel, bytes));
    }
    Ok(ordered)
}

fn check_search_variant_paths(
    stage_root: &Path,
    ordered_files: &[(String, Vec<u8>)],
) -> Result<(), String> {
    check_search_root_path(stage_root)?;
    if !crate::gameview::plain_dir(stage_root) {
        return Err("временная папка моделей недоступна".into());
    }
    for (rel, _) in ordered_files {
        if !rel.starts_with(SCALED_PREFIX) || !safe_rel(rel) {
            return Err(format!("недопустимый путь сгенерированного файла {rel}"));
        }
        let target = stage_root.join(rel);
        if !super::within(&target, stage_root)
            || is_verbatim_path(&target)
            || target.to_str().is_none()
        {
            return Err(format!("недопустимый путь сгенерированного файла {rel}"));
        }
        let Some(parent) = target.parent() else {
            return Err(format!("недопустимый путь сгенерированного файла {rel}"));
        };
        if parent.to_str().is_none() || native_path_len(parent) > LEGACY_WIN_MAX_DIR_PATH {
            return Err("слишком длинный путь временной папки для компилятора карты".into());
        }
        if native_path_len(&target) > LEGACY_WIN_MAX_FILE_PATH {
            return Err("слишком длинный путь файла модели для компилятора карты".into());
        }
        if std::fs::symlink_metadata(&target).is_ok() {
            return Err("путь сгенерированного варианта уже занят".into());
        }
    }
    Ok(())
}

fn stage_variant_files(
    stage_root: &Path,
    ordered_files: &[(String, Vec<u8>)],
) -> Result<(), String> {
    check_search_variant_paths(stage_root, ordered_files)?;
    let mut written: Vec<PathBuf> = Vec::with_capacity(ordered_files.len());
    for (rel, bytes) in ordered_files {
        let Some(rel_parent) = Path::new(rel).parent() else {
            for p in written {
                let _ = std::fs::remove_file(p);
            }
            return Err(format!("недопустимый путь сгенерированного файла {rel}"));
        };
        let parent_dir = match ensure_plain_subdir(stage_root, rel_parent) {
            Ok(d) => d,
            Err(e) => {
                for p in written {
                    let _ = std::fs::remove_file(p);
                }
                crate::wlog!("scaled prop stage subdir {rel}: {e}");
                return Err("не удалось подготовить временную папку модели".into());
            }
        };
        let Some(file_name) = Path::new(rel).file_name() else {
            for p in written {
                let _ = std::fs::remove_file(p);
            }
            return Err(format!("недопустимый путь сгенерированного файла {rel}"));
        };
        let target = parent_dir.join(file_name);
        if let Err(e) = write_new_plain_file(&target, bytes) {
            for p in written {
                let _ = std::fs::remove_file(p);
            }
            crate::wlog!("scaled prop stage write {rel}: {e}");
            return Err("не удалось записать временные файлы модели".into());
        }
        written.push(target);
    }
    Ok(())
}

/// Core preflight orchestration, decoupled from the process spawner for deterministic unit testing.
/// Reads and mutates ONLY `staged_vmf` in `work`, staging any generated scaled companions into a
/// single lazy short search root under verified system TMP. Returns:
/// - `Ok(None)` when cancelled
/// - `Ok(Some(PreflightResult))` with recomputed `scaled_static_props`, optional search lease,
///   and expected BSP/pak entries
/// - `Err(msg)` only if reading/writing the staged VMF itself fails
#[allow(clippy::too_many_arguments)]
fn preflight_with_builder_in<F>(
    st: &Arc<Mutex<JobState>>,
    setup: &mut super::Setup,
    staged_vmf: &Path,
    temp_base: &Path,
    forbidden_roots: &[PathBuf],
    own: &super::Snapshot,
    slot_props: &[(u64, Ent)],
    vfs: Option<&Vfs>,
    held: &BTreeSet<String>,
    packed_extra: &mut Vec<(String, Vec<u8>)>,
    has_compiler: bool,
    mut build_one: F,
) -> Result<Option<PreflightResult>, String>
where
    F: FnMut(usize, &mut FrozenSource<'_>, &BTreeSet<String>, &str, f64) -> VariantBuildOutcome,
{
    let cancelled = || st.lock().unwrap().cancelled;
    if cancelled() {
        return Ok(None);
    }

    let staged_text =
        std::fs::read_to_string(staged_vmf).map_err(|e| format!("{}: {e}", staged_vmf.display()))?;
    let mut doc = Doc::from_text(staged_vmf.to_path_buf(), staged_text.clone())?;

    let mut candidates: Vec<(Candidate, Ent)> = doc
        .points()
        .filter_map(|(id, ent)| candidate_of(id, ent).map(|c| (c, ent.clone())))
        .collect();
    if candidates.is_empty() {
        return Ok(Some(PreflightResult {
            scaled_static_props: super::has_scaled_static_prop(&staged_text),
            search_lease: None,
            expected: ScaledExpectations::default(),
        }));
    }
    candidates.sort_by_key(|(c, _)| c.id);

    let Some(vfs) = vfs else {
        push_note(st, MISSING_VFS_NOTE.to_string());
        return Ok(Some(PreflightResult {
            scaled_static_props: super::has_scaled_static_prop(&staged_text),
            search_lease: None,
            expected: ScaledExpectations::default(),
        }));
    };
    if !has_compiler {
        push_note(st, MISSING_COMPILER_NOTE.to_string());
        return Ok(Some(PreflightResult {
            scaled_static_props: super::has_scaled_static_prop(&staged_text),
            search_lease: None,
            expected: ScaledExpectations::default(),
        }));
    }

    let slot_retargeted_ids: HashSet<u64> = slot_props
        .iter()
        .filter(|(_, e)| {
            e.get("model")
                .map(normalize)
                .is_some_and(|m| m.starts_with(SLOTS_PREFIX))
        })
        .map(|(id, _)| *id)
        .collect();

    let mut frozen = FrozenSource::new(vfs, own);
    frozen.stage_slot_bytes(packed_extra.as_slice())?;
    let mut packed_keys: BTreeSet<String> = packed_extra
        .iter()
        .map(|(rel, _)| normalize(rel))
        .collect();
    let mut dedup: HashMap<(String, u64), Result<String, ()>> = HashMap::new();
    let mut staged_pak: Vec<(String, Vec<u8>)> = Vec::new();
    let mut mutations: Vec<(u64, Ent)> = Vec::new();
    let mut search_lease: Option<crate::gameview::Owned> = None;
    let mut search_root_err: Option<String> = None;
    let mut new_variants_built = 0usize;
    let mut next_job_idx = 0usize;
    let mut cap_noted = false;

    for (cand, ent) in candidates {
        if cancelled() {
            return Ok(None);
        }
        let norm_model = normalize(&cand.model);
        let pct = fmt_pct(cand.scale);

        if slot_retargeted_ids.contains(&cand.id) {
            let complete_slot_bundle = norm_model.starts_with(SLOTS_PREFIX)
                && norm_model.strip_suffix(".mdl").is_some_and(|stem| {
                    [".mdl", ".vvd", ".dx90.vtx", ".phy"]
                        .iter()
                        .all(|ext| packed_keys.contains(&format!("{stem}{ext}")))
                });
            if !complete_slot_bundle {
                push_note(
                    st,
                    format!(
                        "Модель «{}» ({pct}%): у моделей с заменёнными материалами коллизия не пересобирается — в игре останутся исходные размеры коллизии.",
                        cand.model
                    ),
                );
                continue;
            }
        }
        if let Some(skin) = ent.get("skin").map(str::trim).filter(|s| !s.is_empty()) {
            if skin != "0" {
                push_note(
                    st,
                    format!(
                        "Модель «{}» ({pct}%): выбран нестандартный скин ({skin}) — в игре останутся исходные размеры коллизии.",
                        cand.model
                    ),
                );
                continue;
            }
        }
        if !norm_model.starts_with("models/")
            || !norm_model.ends_with(".mdl")
            || norm_model.starts_with(SCALED_PREFIX)
            || !safe_rel(&norm_model)
        {
            push_note(
                st,
                format!(
                    "Модель «{}» ({pct}%): неподдерживаемый путь модели — в игре останутся исходные размеры коллизии.",
                    cand.model
                ),
            );
            continue;
        }
        if held.contains(&norm_model) {
            push_note(
                st,
                format!(
                    "Модель «{}» ({pct}%): модель отмечена как «Не вкладывать» — в игре останутся исходные размеры коллизии.",
                    cand.model
                ),
            );
            continue;
        }

        let key = (norm_model.clone(), cand.scale.to_bits());
        if let Some(prev) = dedup.get(&key) {
            if let Ok(variant_path) = prev {
                let mut updated = ent;
                updated.set("model", variant_path.clone());
                updated.set("uniformscale", "1");
                mutations.push((cand.id, updated));
            }
            continue;
        }

        if new_variants_built >= MAX_NEW_VARIANTS {
            if !cap_noted {
                push_note(st, CAP_REACHED_NOTE.to_string());
                cap_noted = true;
            }
            dedup.insert(key, Err(()));
            continue;
        }

        let job_idx = next_job_idx;
        next_job_idx += 1;
        match build_one(job_idx, &mut frozen, &packed_keys, &norm_model, cand.scale) {
            VariantBuildOutcome::Cancelled => return Ok(None),
            VariantBuildOutcome::Fallback(why) => {
                push_note(
                    st,
                    format!(
                        "Модель «{}» ({pct}%): масштабированная коллизия не собрана ({why}) — в игре останутся исходные размеры коллизии.",
                        cand.model
                    ),
                );
                dedup.insert(key, Err(()));
            }
            VariantBuildOutcome::Built { model_path, files } => {
                let norm_out = normalize(&model_path);
                let ordered = match validate_variant_companions(&norm_out, files) {
                    Ok(v) => v,
                    Err(why) => {
                        crate::wlog!("scaled prop invalid companions for {norm_out}: {why}");
                        push_note(
                            st,
                            format!(
                                "Модель «{}» ({pct}%): масштабированная коллизия не собрана ({why}) — в игре останутся исходные размеры коллизии.",
                                cand.model
                            ),
                        );
                        dedup.insert(key, Err(()));
                        continue;
                    }
                };
                if ordered
                    .iter()
                    .any(|(r, _)| frozen.exists(r) || packed_keys.contains(r))
                {
                    push_note(
                        st,
                        format!(
                            "Модель «{}» ({pct}%): сгенерированный путь уже занят — в игре останутся исходные размеры коллизии.",
                            cand.model
                        ),
                    );
                    dedup.insert(key, Err(()));
                    continue;
                }
                if search_lease.is_none() {
                    if let Some(why) = &search_root_err {
                        push_note(
                            st,
                            format!(
                                "Модель «{}» ({pct}%): не удалось подготовить временную папку моделей ({why}) — в игре останутся исходные размеры коллизии.",
                                cand.model
                            ),
                        );
                        dedup.insert(key, Err(()));
                        continue;
                    }
                    match create_scaled_search_dir(temp_base, forbidden_roots) {
                        Ok(owned) => {
                            search_lease = Some(owned);
                        }
                        Err(why) => {
                            crate::wlog!("scaled prop search root failed for {norm_out}: {why}");
                            push_note(
                                st,
                                format!(
                                    "Модель «{}» ({pct}%): не удалось подготовить временную папку моделей ({why}) — в игре останутся исходные размеры коллизии.",
                                    cand.model
                                ),
                            );
                            search_root_err = Some(why);
                            dedup.insert(key, Err(()));
                            continue;
                        }
                    }
                }
                let stage_root = search_lease.as_ref().unwrap().path();
                if let Err(why) = stage_variant_files(stage_root, &ordered) {
                    crate::wlog!("scaled prop stage failed for {norm_out}: {why}");
                    push_note(
                        st,
                        format!(
                            "Модель «{}» ({pct}%): не удалось записать временные файлы модели ({why}) — в игре останутся исходные размеры коллизии.",
                            cand.model
                        ),
                    );
                    dedup.insert(key, Err(()));
                    continue;
                }

                for (rel, bytes) in ordered {
                    if packed_keys.insert(rel.clone()) {
                        staged_pak.push((rel, bytes));
                    }
                }
                new_variants_built += 1;
                dedup.insert(key, Ok(norm_out.clone()));

                let mut updated = ent;
                updated.set("model", norm_out);
                updated.set("uniformscale", "1");
                mutations.push((cand.id, updated));
            }
        }
    }

    if cancelled() {
        return Ok(None);
    }

    if mutations.is_empty() {
        drop(search_lease);
        return Ok(Some(PreflightResult {
            scaled_static_props: super::has_scaled_static_prop(&staged_text),
            search_lease: None,
            expected: ScaledExpectations::default(),
        }));
    }

    let mut expected = ScaledExpectations::default();
    for (_, ent) in &mutations {
        if let Some(m) = ent.get("model") {
            *expected.models.entry(normalize(m)).or_insert(0) += 1;
        }
    }
    expected.pak_entries = staged_pak.iter().map(|(rel, _)| rel.clone()).collect();

    let mutated_count = mutations.len();
    for (id, ent) in mutations {
        doc.put(id, Some(ent))?;
    }
    let new_text = doc.render();
    std::fs::write(staged_vmf, &new_text).map_err(|e| format!("{}: {e}", staged_vmf.display()))?;

    let search_lease =
        search_lease.expect("non-empty scaled prop mutations require an active search lease");
    setup.search.push(search_lease.path().to_path_buf());
    drop(frozen);
    packed_extra.extend(staged_pak);
    st.lock().unwrap().lines.push(format!(
        "Собрана масштабированная коллизия статических моделей: вариантов {new_variants_built}, экземпляров {mutated_count}"
    ));

    Ok(Some(PreflightResult {
        scaled_static_props: super::has_scaled_static_prop(&new_text),
        search_lease: Some(search_lease),
        expected,
    }))
}

#[cfg(test)]
#[allow(clippy::too_many_arguments)]
fn preflight_with_builder<F>(
    st: &Arc<Mutex<JobState>>,
    setup: &mut super::Setup,
    work: &Path,
    staged_vmf: &Path,
    own: &super::Snapshot,
    slot_props: &[(u64, Ent)],
    vfs: Option<&Vfs>,
    held: &BTreeSet<String>,
    packed_extra: &mut Vec<(String, Vec<u8>)>,
    has_compiler: bool,
    build_one: F,
) -> Result<Option<PreflightResult>, String>
where
    F: FnMut(usize, &mut FrozenSource<'_>, &BTreeSet<String>, &str, f64) -> VariantBuildOutcome,
{
    let temp_base = std::env::temp_dir();
    let forbidden_roots = forbidden_temp_roots(setup, staged_vmf, work);
    preflight_with_builder_in(
        st,
        setup,
        staged_vmf,
        &temp_base,
        &forbidden_roots,
        own,
        slot_props,
        vfs,
        held,
        packed_extra,
        has_compiler,
        build_one,
    )
}

/// Product preflight hook run by `plainbuild::begin` strictly after `prepare` and before
/// `stand_in`/`build`. Reads and mutates ONLY `base.with_extension("vmf")` in `work`.
#[allow(clippy::too_many_arguments)]
pub(super) fn preflight_scaled_static_props(
    st: &Arc<Mutex<JobState>>,
    setup: &mut super::Setup,
    work: &Path,
    base: &Path,
    source: &Path,
    gentle: bool,
    own: &super::Snapshot,
    slot_props: &[(u64, Ent)],
    vfs: Option<&Vfs>,
    held: &BTreeSet<String>,
    packed_extra: &mut Vec<(String, Vec<u8>)>,
) -> Result<Option<PreflightResult>, String> {
    let staged_vmf = base.with_extension("vmf");
    let studiomdl = detect_studiomdl_pp(&setup.tools[0]);
    let has_compiler = studiomdl.is_some();
    let temp_base = std::env::temp_dir();
    let forbidden_roots = forbidden_temp_roots(setup, source, work);
    preflight_with_builder_in(
        st,
        setup,
        &staged_vmf,
        &temp_base,
        &forbidden_roots,
        own,
        slot_props,
        vfs,
        held,
        packed_extra,
        has_compiler,
        |_job_idx, frozen, packed_keys, norm_model, scale| {
            let exe = studiomdl.as_deref().unwrap();
            build_verified_variant(
                st,
                exe,
                &temp_base,
                &forbidden_roots,
                gentle,
                frozen,
                packed_keys,
                norm_model,
                scale,
            )
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ent_kv(kv: &[(&str, &str)]) -> Ent {
        Ent {
            kv: kv.iter().map(|(k, v)| ((*k).to_string(), (*v).to_string())).collect(),
            subs: String::new(),
        }
    }

    fn dummy_setup(work: &Path) -> super::super::Setup {
        super::super::Setup {
            game: work.join("garrysmod"),
            tools: ["vbsp++.exe", "vvis++.exe", "vrad++.exe"].map(|n| work.join(n)),
            search: Vec::new(),
            skipped: Vec::new(),
            out: work.join("out"),
            name: "test".into(),
            tie_key: String::new(),
            view: None,
            attics: false,
            scaled_static_props: false,
            ascii: None,
        }
    }

    fn vmf_with_props(entities: &[(&str, &[(&str, &str)])]) -> String {
        let mut s = String::from("world\n{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n}\n");
        for (i, (class, kvs)) in entities.iter().enumerate() {
            s.push_str("entity\n{\n");
            s.push_str(&format!("\t\"id\" \"{}\"\n", i + 2));
            s.push_str(&format!("\t\"classname\" \"{class}\"\n"));
            for (k, v) in *kvs {
                s.push_str(&format!("\t\"{k}\" \"{v}\"\n"));
            }
            s.push_str("}\n");
        }
        s
    }

    fn fake_variant_files(stem: &str) -> (String, Vec<(String, Vec<u8>)>) {
        let mdl = format!("models/rh_scaled/{stem}.mdl");
        let files = vec![
            (mdl.clone(), b"IDST_FAKE_MDL".to_vec()),
            (format!("models/rh_scaled/{stem}.vvd"), b"IDSV_FAKE_VVD".to_vec()),
            (format!("models/rh_scaled/{stem}.dx90.vtx"), b"FAKE_VTX".to_vec()),
            (format!("models/rh_scaled/{stem}.phy"), b"FAKE_PHY".to_vec()),
        ];
        (mdl, files)
    }

    #[test]
    fn candidate_filter_accepts_only_explicit_solid6_static_props_in_0_1_to_1_exclusive() {
        let ok = ent_kv(&[
            ("classname", "prop_static"),
            ("model", "models/props/rope.mdl"),
            ("solid", "6"),
            ("uniformscale", "0.5"),
        ]);
        let c = candidate_of(10, &ok).expect("0.5 must be candidate");
        assert_eq!(c.id, 10);
        assert_eq!(c.model, "models/props/rope.mdl");
        assert!((c.scale - 0.5).abs() < 1e-12);

        // Inclusive lower bound 0.1
        let lo = ent_kv(&[
            ("classname", "PROP_STATIC"),
            ("model", "models/props/rope.mdl"),
            ("solid", " 6 "),
            ("uniformscale", "0.1"),
        ]);
        assert!(candidate_of(11, &lo).is_some());

        // Exclusive upper bound 1.0 and scales > 1.0 or < 0.1 rejected
        for bad_scale in ["1", "1.0", "0.99995", "1.5", "2", "0.0999", "0", "-0.5", "NaN", "inf", "abc"] {
            let e = ent_kv(&[
                ("classname", "prop_static"),
                ("model", "models/props/rope.mdl"),
                ("solid", "6"),
                ("uniformscale", bad_scale),
            ]);
            assert!(candidate_of(1, &e).is_none(), "scale {bad_scale:?} must not match");
        }

        // Missing or non-6 solid rejected
        for solid in [None, Some(""), Some("0"), Some("2")] {
            let mut kv = vec![
                ("classname", "prop_static"),
                ("model", "models/props/rope.mdl"),
                ("uniformscale", "0.5"),
            ];
            if let Some(s) = solid {
                kv.push(("solid", s));
            }
            assert!(candidate_of(1, &ent_kv(&kv)).is_none(), "solid {solid:?} must not match");
        }

        // Dynamic/physics classes and modelscale never reinterpreted
        for (class, key) in [
            ("prop_dynamic", "uniformscale"),
            ("prop_dynamic", "modelscale"),
            ("prop_physics", "modelscale"),
            ("prop_static", "modelscale"),
        ] {
            let e = ent_kv(&[
                ("classname", class),
                ("model", "models/props/rope.mdl"),
                ("solid", "6"),
                (key, "0.5"),
            ]);
            assert!(candidate_of(1, &e).is_none(), "{class}/{key} must not match");
        }
    }

    #[test]
    fn staged_only_mutation_deduplicates_pairs_preserves_other_keys_and_leaves_source_untouched() {
        let root = std::env::temp_dir().join(format!("rh_scale_dedup_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let work = root.join("work");
        std::fs::create_dir_all(&work).unwrap();

        let source_vmf = root.join("source.vmf");
        let staged_vmf = work.join("test.vmf");
        let vmf = vmf_with_props(&[
            (
                "prop_static",
                &[
                    ("model", "models/rh_slots/nw_harbour_rope_01_e8f6be18a117.mdl"),
                    ("solid", "6"),
                    ("uniformscale", "0.5"),
                    ("origin", "10 20 30"),
                    ("angles", "0 90 0"),
                    ("disableshadows", "1"),
                    ("skin", "0"),
                ],
            ),
            (
                "prop_static",
                &[
                    ("model", "MODELS\\rh_slots\\NW_Harbour_Rope_01_E8F6BE18A117.mdl"),
                    ("solid", "6"),
                    ("uniformscale", "0.50"),
                    ("origin", "40 50 60"),
                    ("angles", "5 15 25"),
                ],
            ),
            (
                "prop_static",
                &[
                    ("model", "models/props/slot_override.mdl"),
                    ("solid", "6"),
                    ("uniformscale", "0.5"),
                ],
            ),
        ]);
        std::fs::write(&source_vmf, &vmf).unwrap();
        // Simulate pre-staged slot override retargeting on entity #4
        let staged_initial = vmf.replace(
            "models/props/slot_override.mdl",
            "models/rh_slots/slot_override_deadbeef0001.mdl",
        );
        std::fs::write(&staged_vmf, &staged_initial).unwrap();

        let vfs = Vfs::build(&[]);
        let st = Arc::new(Mutex::new(JobState::default()));
        let mut setup = dummy_setup(&work);
        let mut packed_extra = vec![(
            "models/rh_slots/slot_override_deadbeef0001.mdl".to_string(),
            b"SLOT".to_vec(),
        )];
        let slot_props = vec![(
            4u64,
            ent_kv(&[
                ("id", "4"),
                ("classname", "prop_static"),
                ("model", "models/rh_slots/slot_override_deadbeef0001.mdl"),
            ]),
        )];

        let mut built_models: Vec<String> = Vec::new();
        let res = preflight_with_builder(
            &st,
            &mut setup,
            &work,
            &staged_vmf,
            &Vec::new(),
            &slot_props,
            Some(&vfs),
            &BTreeSet::new(),
            &mut packed_extra,
            true,
            |job_idx, _, _, norm_model, scale| {
                built_models.push(norm_model.to_string());
                assert_eq!(
                    norm_model,
                    "models/rh_slots/nw_harbour_rope_01_e8f6be18a117.mdl"
                );
                assert!((scale - 0.5).abs() < 1e-12);
                let (model_path, files) = fake_variant_files(&format!("rope_{job_idx:016x}"));
                VariantBuildOutcome::Built { model_path, files }
            },
        )
        .unwrap()
        .unwrap();

        // Identical (normalized path, scale) compiled and packed ONCE, applied to BOTH entities #2 and #3;
        // already-existing models under models/rh_slots/ reach build_one, while freshly slot-retargeted #4 does not.
        assert_eq!(
            built_models,
            vec!["models/rh_slots/nw_harbour_rope_01_e8f6be18a117.mdl".to_string()],
            "already-existing models/rh_slots/ rope must reach build_one once and deduplicate; slot-retargeted #4 must be skipped"
        );
        assert_eq!(
            packed_extra
                .iter()
                .filter(|(p, _)| p.starts_with("models/rh_scaled/"))
                .count(),
            4,
            "four companion files packed exactly once"
        );
        let lease = res
            .search_lease
            .as_ref()
            .expect("search lease created for committed variant");
        assert_eq!(setup.search, vec![lease.path().to_path_buf()]);
        assert!(
            lease
                .path()
                .join("models/rh_scaled/rope_0000000000000000.mdl")
                .is_file()
        );
        assert_eq!(
            res.expected
                .models
                .get("models/rh_scaled/rope_0000000000000000.mdl"),
            Some(&2)
        );
        assert_eq!(res.expected.pak_entries.len(), 4);

        // Original source VMF bytes completely untouched
        assert_eq!(std::fs::read_to_string(&source_vmf).unwrap(), vmf);

        // Staged VMF: entities #2 and #3 updated ONLY on model + uniformscale=1; #4 untouched (slot override)
        let after = std::fs::read_to_string(&staged_vmf).unwrap();
        let doc = Doc::from_text(staged_vmf.clone(), after).unwrap();
        let e2 = doc.get(2).unwrap();
        assert_eq!(e2.get("model"), Some("models/rh_scaled/rope_0000000000000000.mdl"));
        assert_eq!(e2.get("uniformscale"), Some("1"));
        assert_eq!(e2.get("solid"), Some("6"));
        assert_eq!(e2.get("origin"), Some("10 20 30"));
        assert_eq!(e2.get("angles"), Some("0 90 0"));
        assert_eq!(e2.get("disableshadows"), Some("1"));
        assert_eq!(e2.get("skin"), Some("0"));

        let e3 = doc.get(3).unwrap();
        assert_eq!(e3.get("model"), Some("models/rh_scaled/rope_0000000000000000.mdl"));
        assert_eq!(e3.get("uniformscale"), Some("1"));
        assert_eq!(e3.get("origin"), Some("40 50 60"));

        let e4 = doc.get(4).unwrap();
        assert_eq!(e4.get("model"), Some("models/rh_slots/slot_override_deadbeef0001.mdl"));
        assert_eq!(e4.get("uniformscale"), Some("0.5"));
        assert_eq!(e4.get("solid"), Some("6"));

        // Because entity #4 stayed unbaked at uniformscale=0.5, has_scaled_static_prop stays true (v11 preserved)
        assert!(res.scaled_static_props);
        let notes = &st.lock().unwrap().notes;
        assert!(
            notes.iter().any(|n| {
                n.contains("slot_override_deadbeef0001.mdl")
                    && n.contains("заменёнными материалами")
                    && n.contains("исходные размеры коллизии")
            }),
            "{notes:?}"
        );
        assert!(
            !notes
                .iter()
                .any(|n| n.contains("nw_harbour_rope_01_e8f6be18a117.mdl")),
            "already-existing models/rh_slots/ asset must not be skipped as a current-build slot retarget: {notes:?}"
        );

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn fallback_and_missing_compiler_retain_exact_entity_and_recompute_v11_flag() {
        let root = std::env::temp_dir().join(format!("rh_scale_fb_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let work = root.join("work");
        std::fs::create_dir_all(&work).unwrap();

        let staged_vmf = work.join("test.vmf");
        let vmf = vmf_with_props(&[(
            "prop_static",
            &[
                ("model", "models/props/crate.mdl"),
                ("solid", "6"),
                ("uniformscale", "0.5"),
                ("origin", "1 2 3"),
            ],
        )]);
        std::fs::write(&staged_vmf, &vmf).unwrap();
        let vfs = Vfs::build(&[]);

        // 1. Missing compiler: exact staged VMF unchanged, Russian note shown, v11 flag still true
        let st = Arc::new(Mutex::new(JobState::default()));
        let mut setup = dummy_setup(&work);
        let mut packed = Vec::new();
        let res = preflight_with_builder(
            &st,
            &mut setup,
            &work,
            &staged_vmf,
            &Vec::new(),
            &[],
            Some(&vfs),
            &BTreeSet::new(),
            &mut packed,
            false,
            |_, _, _, _, _| panic!("compiler must not run when missing"),
        )
        .unwrap()
        .unwrap();
        assert!(res.scaled_static_props);
        assert!(res.search_lease.is_none());
        assert_eq!(res.expected, ScaledExpectations::default());
        assert_eq!(std::fs::read_to_string(&staged_vmf).unwrap(), vmf);
        assert!(setup.search.is_empty() && packed.is_empty());
        assert!(st.lock().unwrap().notes.iter().any(|n| n.contains("studiomdl++.exe") && n.contains("исходные размеры коллизии")));

        // 2. Variant build fails: exact entity model/scale/solid retained + Russian note + v11 flag true
        let st2 = Arc::new(Mutex::new(JobState::default()));
        let mut setup2 = dummy_setup(&work);
        let mut packed2 = Vec::new();
        let res2 = preflight_with_builder(
            &st2,
            &mut setup2,
            &work,
            &staged_vmf,
            &Vec::new(),
            &[],
            Some(&vfs),
            &BTreeSet::new(),
            &mut packed2,
            true,
            |_, _, _, _, _| VariantBuildOutcome::Fallback("нет .phy".into()),
        )
        .unwrap()
        .unwrap();
        assert!(res2.scaled_static_props);
        assert!(res2.search_lease.is_none());
        assert_eq!(res2.expected, ScaledExpectations::default());
        assert_eq!(std::fs::read_to_string(&staged_vmf).unwrap(), vmf);
        assert!(setup2.search.is_empty() && packed2.is_empty());
        assert!(st2.lock().unwrap().notes.iter().any(|n| n.contains("нет .phy") && n.contains("исходные размеры коллизии")));

        // 3. When all scaled static props bake cleanly, recomputed has_scaled_static_prop becomes false (v10)
        let st3 = Arc::new(Mutex::new(JobState::default()));
        let mut setup3 = dummy_setup(&work);
        let mut packed3 = Vec::new();
        let res3 = preflight_with_builder(
            &st3,
            &mut setup3,
            &work,
            &staged_vmf,
            &Vec::new(),
            &[],
            Some(&vfs),
            &BTreeSet::new(),
            &mut packed3,
            true,
            |_, _, _, _, _| {
                let (model_path, files) = fake_variant_files("crate_0123456789abcdef");
                VariantBuildOutcome::Built { model_path, files }
            },
        )
        .unwrap()
        .unwrap();
        assert!(!res3.scaled_static_props, "all scaled static props baked to 1 => v10 format suffices");
        assert!(res3.search_lease.is_some());
        assert_eq!(
            res3.expected
                .models
                .get("models/rh_scaled/crate_0123456789abcdef.mdl"),
            Some(&1)
        );
        assert_eq!(res3.expected.pak_entries.len(), 4);
        let after = std::fs::read_to_string(&staged_vmf).unwrap();
        assert!(after.contains("\"uniformscale\" \"1\""));
        assert!(after.contains("\"solid\" \"6\""));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn variant_cap_of_16_stops_compiling_more_and_retains_remaining_props() {
        let root = std::env::temp_dir().join(format!("rh_scale_cap_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let work = root.join("work");
        std::fs::create_dir_all(&work).unwrap();

        let models: Vec<String> = (0..18).map(|i| format!("models/props/p{i}.mdl")).collect();
        let mut s = String::from("world\n{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n}\n");
        for (i, m) in models.iter().enumerate() {
            s.push_str(&format!(
                "entity\n{{\n\t\"id\" \"{}\"\n\t\"classname\" \"prop_static\"\n\t\"model\" \"{m}\"\n\t\"solid\" \"6\"\n\t\"uniformscale\" \"0.5\"\n}}\n",
                i + 2
            ));
        }
        let staged_vmf = work.join("cap.vmf");
        std::fs::write(&staged_vmf, &s).unwrap();

        let vfs = Vfs::build(&[]);
        let st = Arc::new(Mutex::new(JobState::default()));
        let mut setup = dummy_setup(&work);
        let mut packed = Vec::new();
        let mut calls = 0usize;
        let res = preflight_with_builder(
            &st,
            &mut setup,
            &work,
            &staged_vmf,
            &Vec::new(),
            &[],
            Some(&vfs),
            &BTreeSet::new(),
            &mut packed,
            true,
            |job_idx, _, _, _, _| {
                calls += 1;
                let (model_path, files) = fake_variant_files(&format!("p{job_idx}_{job_idx:016x}"));
                VariantBuildOutcome::Built { model_path, files }
            },
        )
        .unwrap()
        .unwrap();

        assert_eq!(calls, MAX_NEW_VARIANTS);
        assert_eq!(packed.len(), MAX_NEW_VARIANTS * 4);
        assert!(res.scaled_static_props, "2 entities past cap stayed unbaked at 0.5");
        assert!(res.search_lease.is_some());
        assert_eq!(res.expected.models.len(), MAX_NEW_VARIANTS);
        assert_eq!(res.expected.pak_entries.len(), MAX_NEW_VARIANTS * 4);
        let doc = Doc::from_text(staged_vmf.clone(), std::fs::read_to_string(&staged_vmf).unwrap()).unwrap();
        assert_eq!(doc.get(17).unwrap().get("uniformscale"), Some("1"));
        assert_eq!(doc.get(18).unwrap().get("uniformscale"), Some("0.5"));
        assert_eq!(doc.get(18).unwrap().get("model"), Some("models/props/p16.mdl"));
        assert_eq!(doc.get(19).unwrap().get("uniformscale"), Some("0.5"));
        assert!(st.lock().unwrap().notes.iter().any(|n| n.contains("предел в 16")));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn material_closure_rejects_missing_vtf_pbr_and_conditional_materials() {
        let root = std::env::temp_dir().join(format!("rh_scale_mat_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mat_dir = root.join("materials/models/test");
        std::fs::create_dir_all(&mat_dir).unwrap();

        let mut valid_vtf = vec![0u8; 64];
        valid_vtf[0..4].copy_from_slice(b"VTF\0");
        std::fs::write(mat_dir.join("ok.vtf"), &valid_vtf).unwrap();
        std::fs::write(
            mat_dir.join("ok.vmt"),
            "\"VertexLitGeneric\"\n{\n\t\"$basetexture\" \"models/test/ok\"\n\t\"$color\" \"[1 1 1]\"\n}\n",
        )
        .unwrap();
        std::fs::write(
            mat_dir.join("miss_vtf.vmt"),
            "\"VertexLitGeneric\"\n{\n\t\"$basetexture\" \"models/test/nope\"\n}\n",
        )
        .unwrap();
        std::fs::write(
            mat_dir.join("pbr.vmt"),
            "\"PBR_Model\"\n{\n\t\"$basetexture\" \"models/test/ok\"\n}\n",
        )
        .unwrap();
        std::fs::write(
            mat_dir.join("dxcond.vmt"),
            "\"VertexLitGeneric\"\n{\n\t\"$basetexture\" \"models/test/ok\"\n\t\">=DX120\"\n\t{\n\t\t\"$fallbackmaterial\" \"models/test/pbr\"\n\t}\n}\n",
        )
        .unwrap();
        std::fs::write(
            mat_dir.join("platcond.vmt"),
            "\"VertexLitGeneric\"\n{\n\t\"$basetexture\" \"models/test/ok\" [$WIN32]\n}\n",
        )
        .unwrap();

        let vfs = Vfs::build(&[crate::vfs::Source::Folder(root.clone())]);
        let snap: super::super::Snapshot = Vec::new();
        let mut frozen = FrozenSource::new(&vfs, &snap);
        let mut stack = HashSet::new();
        let mut verified = HashSet::new();

        assert!(verify_vmt_closure(&mut frozen, "models/test/ok", 0, &mut stack, &mut verified).is_ok());
        assert!(verify_vmt_closure(&mut frozen, "models/test/miss_vtf", 0, &mut stack, &mut verified).is_err());
        assert!(verify_vmt_closure(&mut frozen, "models/test/pbr", 0, &mut stack, &mut verified).is_err());
        assert!(verify_vmt_closure(&mut frozen, "models/test/dxcond", 0, &mut stack, &mut verified).is_err());
        assert!(verify_vmt_closure(&mut frozen, "models/test/platcond", 0, &mut stack, &mut verified).is_err());
        assert!(verify_vmt_closure(&mut frozen, "models/test/does_not_exist", 0, &mut stack, &mut verified).is_err());

        let _ = std::fs::remove_dir_all(&root);
    }

    fn dummy_tri(mat: &str) -> qa_prop_variant::validate::RenderTriangle {
        let v = qa_prop_variant::validate::RenderVertex {
            pos: [0.0, 0.0, 0.0],
            nrm: [0.0, 0.0, 1.0],
            uv: [0.0, 0.0],
        };
        qa_prop_variant::validate::RenderTriangle {
            material_smd_name: mat.to_string(),
            verts: [v.clone(), v.clone(), v],
        }
    }

    fn dummy_validated_model(
        original_name: &str,
        material_smd_names: &[&str],
        material_candidates: &[(&str, &[&str])],
        lod_mats: &[&[&str]],
    ) -> qa_prop_variant::validate::ValidatedModel {
        let bounds = qa_prop_variant::validate::Aabb {
            min: [-10.0, -10.0, 0.0],
            max: [10.0, 10.0, 20.0],
        };
        let lods: Vec<qa_prop_variant::validate::RenderLod> = lod_mats
            .iter()
            .enumerate()
            .map(|(lod_index, mats)| {
                let triangles: Vec<_> = mats.iter().map(|m| dummy_tri(m)).collect();
                qa_prop_variant::validate::RenderLod {
                    lod_index,
                    switch_point: if lod_index == 0 {
                        0.0
                    } else {
                        (lod_index as f64) * 25.0
                    },
                    triangles,
                    render_bounds: bounds,
                    winding_agreed: mats.len(),
                    winding_checked: mats.len(),
                }
            })
            .collect();
        let triangles = lods
            .first()
            .map(|l| l.triangles.clone())
            .unwrap_or_default();
        qa_prop_variant::validate::ValidatedModel {
            checksum: 1,
            mdl_flags: 0x0010,
            empty_explicit_hitbox_set: None,
            original_name: original_name.to_string(),
            bone_name: "static_prop".to_string(),
            bodypart_name: "body".to_string(),
            sequence_name: "idle".to_string(),
            mdl_surfaceprop: Some("wood".to_string()),
            mdl_hull_bounds: bounds,
            cdmaterials: vec!["models/test/".to_string()],
            material_smd_names: material_smd_names.iter().map(|s| (*s).to_string()).collect(),
            material_flags: vec![0; material_candidates.len()],
            material_candidates: material_candidates
                .iter()
                .map(|(raw, cands)| {
                    (
                        (*raw).to_string(),
                        cands.iter().map(|c| (*c).to_string()).collect(),
                    )
                })
                .collect(),
            triangles,
            render_bounds: bounds,
            winding_agreed: lod_mats.first().map_or(0, |m| m.len()),
            winding_checked: lod_mats.first().map_or(0, |m| m.len()),
            lods,
        }
    }

    #[test]
    fn model_material_closure_skips_genuinely_absent_unused_root_vmt_only_when_proven_unused() {
        let root = std::env::temp_dir().join(format!("rh_scale_unused_mat_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let mat_dir = root.join("materials/models/test");
        std::fs::create_dir_all(&mat_dir).unwrap();

        let mut valid_vtf = vec![0u8; 64];
        valid_vtf[0..4].copy_from_slice(b"VTF\0");
        std::fs::write(mat_dir.join("prop_bochenok.vtf"), &valid_vtf).unwrap();
        std::fs::write(
            mat_dir.join("prop_bochenok.vmt"),
            "\"VertexLitGeneric\"\n{\n\t\"$basetexture\" \"models/test/prop_bochenok\"\n}\n",
        )
        .unwrap();
        std::fs::write(
            mat_dir.join("miss_vtf.vmt"),
            "\"VertexLitGeneric\"\n{\n\t\"$basetexture\" \"models/test/missing_tex\"\n}\n",
        )
        .unwrap();
        std::fs::write(
            mat_dir.join("pbr.vmt"),
            "\"PBR_Model\"\n{\n\t\"$basetexture\" \"models/test/prop_bochenok\"\n}\n",
        )
        .unwrap();
        std::fs::write(
            mat_dir.join("dxcond.vmt"),
            "\"VertexLitGeneric\"\n{\n\t\"$basetexture\" \"models/test/prop_bochenok\"\n\t\">=DX120\"\n\t{\n\t\t\"$fallbackmaterial\" \"models/test/pbr\"\n\t}\n}\n",
        )
        .unwrap();

        let vfs = Vfs::build(&[crate::vfs::Source::Folder(root.clone())]);
        let snap: super::super::Snapshot = Vec::new();
        let mut frozen = FrozenSource::new(&vfs, &snap);
        let barrel_path = "models/props/st_bochka_wood_open_01.mdl";

        // 1. Barrel shape: row 0 (van_ruchka) unused & genuinely absent, row 1 (prop_bochenok) used & valid
        //    (case-insensitive match between material_smd_names and RenderTriangle.material_smd_name).
        let barrel = dummy_validated_model(
            "props/st_bochka_wood_open_01.mdl",
            &["van_ruchka", "prop_bochenok"],
            &[
                ("van_ruchka", &["models/test/van_ruchka"]),
                ("prop_bochenok", &["models/test/prop_bochenok"]),
            ],
            &[&["PROP_BOCHENOK", "prop_bochenok"]],
        );
        assert!(verify_model_material_closure(&mut frozen, barrel_path, &barrel).is_ok());

        // 2. If row 0 is used in a higher LOD (LOD1), absent root VMT must fail closed.
        let used_in_lod1 = dummy_validated_model(
            "props/st_bochka_wood_open_01.mdl",
            &["van_ruchka", "prop_bochenok"],
            &[
                ("van_ruchka", &["models/test/van_ruchka"]),
                ("prop_bochenok", &["models/test/prop_bochenok"]),
            ],
            &[&["prop_bochenok"], &["van_ruchka"]],
        );
        assert!(verify_model_material_closure(&mut frozen, barrel_path, &used_in_lod1).is_err());

        // 3. Used material with missing VMT, missing VTF, PBR, or DX conditional still fails closed.
        for (smd, cand) in [
            ("absent_used", "models/test/absent_used"),
            ("miss_vtf", "models/test/miss_vtf"),
            ("pbr", "models/test/pbr"),
            ("dxcond", "models/test/dxcond"),
        ] {
            let broken_used = dummy_validated_model(
                "props/st_bochka_wood_open_01.mdl",
                &["van_ruchka", smd],
                &[
                    ("van_ruchka", &["models/test/van_ruchka"]),
                    (smd, &[cand]),
                ],
                &[&[smd]],
            );
            assert!(
                verify_model_material_closure(&mut frozen, barrel_path, &broken_used).is_err(),
                "used material {smd} must still fail closure"
            );
        }

        // 4. Existing broken/PBR/conditional VMT on an unused slot is NOT absent -> still fails closed.
        let unused_existing_pbr = dummy_validated_model(
            "props/st_bochka_wood_open_01.mdl",
            &["pbr", "prop_bochenok"],
            &[
                ("pbr", &["models/test/pbr"]),
                ("prop_bochenok", &["models/test/prop_bochenok"]),
            ],
            &[&["prop_bochenok"]],
        );
        assert!(verify_model_material_closure(&mut frozen, barrel_path, &unused_existing_pbr).is_err());

        // 5. Unreadable root VMT in own snapshot is NOT genuinely absent -> fails closed.
        let unreadable_snap: super::super::Snapshot = vec![(
            "materials/models/test/van_ruchka.vmt".to_string(),
            Err("permission denied".to_string()),
        )];
        let mut frozen_unreadable = FrozenSource::new(&vfs, &unreadable_snap);
        assert!(verify_model_material_closure(&mut frozen_unreadable, barrel_path, &barrel).is_err());

        // 6. Generated rh_slots / rh_scaled sources never skip absent unused materials (by path or original_name).
        assert!(
            verify_model_material_closure(
                &mut frozen,
                "models/rh_slots/st_bochka_wood_open_01_deadbeef0001.mdl",
                &barrel,
            )
            .is_err()
        );
        assert!(
            verify_model_material_closure(
                &mut frozen,
                "models/rh_scaled/st_bochka_wood_open_01_deadbeef0001.mdl",
                &barrel,
            )
            .is_err()
        );
        let mut orig_slots = barrel.clone();
        orig_slots.original_name = "rh_slots/st_bochka_wood_open_01_deadbeef0001.mdl".to_string();
        assert!(verify_model_material_closure(&mut frozen, barrel_path, &orig_slots).is_err());

        // 7. Unavailable/inconsistent usage fails closed.
        let mut no_lods = barrel.clone();
        no_lods.lods.clear();
        assert!(verify_model_material_closure(&mut frozen, barrel_path, &no_lods).is_err());

        let mut empty_lod = barrel.clone();
        empty_lod.lods[0].triangles.clear();
        assert!(verify_model_material_closure(&mut frozen, barrel_path, &empty_lod).is_err());

        let mut mismatched_names = barrel.clone();
        mismatched_names.material_smd_names.pop();
        assert!(verify_model_material_closure(&mut frozen, barrel_path, &mismatched_names).is_err());

        let mut unknown_tri_mat = barrel.clone();
        unknown_tri_mat.lods[0].triangles.push(dummy_tri("unknown_mat"));
        assert!(verify_model_material_closure(&mut frozen, barrel_path, &unknown_tri_mat).is_err());

        let unsafe_cand = dummy_validated_model(
            "props/st_bochka_wood_open_01.mdl",
            &["van_ruchka", "prop_bochenok"],
            &[
                ("van_ruchka", &["../van_ruchka"]),
                ("prop_bochenok", &["models/test/prop_bochenok"]),
            ],
            &[&["prop_bochenok"]],
        );
        assert!(verify_model_material_closure(&mut frozen, barrel_path, &unsafe_cand).is_err());

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn staged_dx12_slot_pair_verifies_and_requires_explicit_stage_marker() {
        let root = std::env::temp_dir().join(format!("rh_scale_dx12_ok_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let tex_dir = root.join("materials/models/test");
        std::fs::create_dir_all(&tex_dir).unwrap();

        let mut valid_vtf = vec![0u8; 64];
        valid_vtf[0..4].copy_from_slice(b"VTF\0");
        for name in ["base.vtf", "normh.vtf", "mrao.vtf", "env.vtf"] {
            std::fs::write(tex_dir.join(name), &valid_vtf).unwrap();
        }

        let src_rel = "materials/models/rh_slots/box_1234/mat.vmt".to_string();
        let comp_rel = "materials/models/rh_slots/_dx12/mat_pbr.vmt".to_string();
        let src_bytes = b"\"VertexLitGeneric\"\n{\n\t\"$basetexture\" \"models/test/base\"\n\t\"$bumpmap\" \"models/test/normh\"\n\t\"$surfaceprop\" \"concrete\"\n\t\">=DX120\"\n\t{\n\t\t\"$fallbackmaterial\" \"models/rh_slots/_dx12/mat_pbr\"\n\t}\n}\n".to_vec();
        let comp_bytes = b"\"PBR_Model\"\n{\n\t\"$basetexture\" \"models/test/base\"\n\t\"$bumpmap\" \"models/test/normh\"\n\t\"$mraotexture\" \"models/test/mrao\"\n\t\"$envmap\" \"env_cubemap\"\n\t\"$basetexturetransform\" \"center .5 .5 scale 1 1 rotate 0 translate 0 0\"\n\t\"$bumptransform\" \"center 0.5 0.5 scale 2 2 rotate 0 translate 0 0\"\n\t\"$color2\" \"[0.9 0.9 0.9]\"\n\t\"$envmaptint\" \"[0.5 0.5 0.5]\"\n\t\"$surfaceprop\" \"concrete\"\n\t\"$alphatest\" \"1\"\n\t\"$alphatestreference\" \"0.5\"\n\t\"$nocull\" \"1\"\n\t\"$nodecal\" \"1\"\n\t\"$nofog\" \"1\"\n\t\"$parallax\" \"1\"\n\t\"$parallaxdepth\" \"0.03\"\n\t\"$parallaxcenter\" \"0.5\"\n}\n".to_vec();

        let src2_rel = "materials/models/rh_slots/box_1234/mat2.vmt".to_string();
        let comp2_rel = "materials/models/rh_slots/_dx12/mat2_pbr.vmt".to_string();
        let src2_bytes = b"\"VertexLitGeneric\"\n{\n\t\"$basetexture\" \"models/test/base\"\n\t\">=dx120\"\n\t{\n\t\t\"$FallbackMaterial\" \"models/rh_slots/_dx12/mat2_pbr\"\n\t}\n}\n".to_vec();
        let comp2_bytes = b"\"pbr_model\"\n{\n\t\"$basetexture\" \"models/test/base\"\n\t\"$normaltexture\" \"models/test/normh\"\n\t\"$mraotexture\" \"dev/default_mrao\"\n\t\"$envmap\" \"models/test/env\"\n}\n".to_vec();

        // Also write a copy on disk under materials/models/rh_slots/ (with companion under _dx12/) to prove VFS prefix alone is rejected.
        let disk_slot_dir = root.join("materials/models/rh_slots/disk_only");
        let disk_dx12_dir = root.join("materials/models/rh_slots/_dx12");
        std::fs::create_dir_all(&disk_slot_dir).unwrap();
        std::fs::create_dir_all(&disk_dx12_dir).unwrap();
        std::fs::write(
            disk_slot_dir.join("mat.vmt"),
            "\"VertexLitGeneric\"\n{\n\t\"$basetexture\" \"models/test/base\"\n\t\">=DX120\"\n\t{\n\t\t\"$fallbackmaterial\" \"models/rh_slots/_dx12/disk_mat_pbr\"\n\t}\n}\n",
        )
        .unwrap();
        std::fs::write(disk_dx12_dir.join("disk_mat_pbr.vmt"), &comp_bytes).unwrap();

        let vfs = Vfs::build(&[crate::vfs::Source::Folder(root.clone())]);

        // 1. Legal staged pairs pass; bare verify on companion PBR_Model is still rejected even with same verified set.
        let staged_files = vec![
            (src_rel.clone(), src_bytes.clone()),
            (comp_rel.clone(), comp_bytes.clone()),
            (src2_rel.clone(), src2_bytes.clone()),
            (comp2_rel.clone(), comp2_bytes.clone()),
        ];
        {
            let snap: super::super::Snapshot = Vec::new();
            let mut frozen = FrozenSource::new(&vfs, &snap);
            frozen.stage_slot_bytes(&staged_files).unwrap();
            let mut stack = HashSet::new();
            let mut verified = HashSet::new();
            assert!(
                verify_vmt_closure(&mut frozen, "models/rh_slots/box_1234/mat", 0, &mut stack, &mut verified)
                    .is_ok()
            );
            assert!(
                verify_vmt_closure(&mut frozen, "models/rh_slots/box_1234/mat2", 0, &mut stack, &mut verified)
                    .is_ok()
            );
            assert!(
                verify_vmt_closure(&mut frozen, "models/rh_slots/_dx12/mat_pbr", 0, &mut stack, &mut verified)
                    .is_err(),
                "bare verify call on PBR_Model companion must always be rejected"
            );
            // Max depth check preserved (depth 8 would put companion at 9 > 8; depth 7 puts companion at 8).
            let mut verified_depth = HashSet::new();
            assert!(
                verify_vmt_closure(&mut frozen, "models/rh_slots/box_1234/mat", 8, &mut stack, &mut verified_depth)
                    .is_err()
            );
            assert!(
                verify_vmt_closure(&mut frozen, "models/rh_slots/box_1234/mat", 7, &mut stack, &mut verified_depth)
                    .is_ok()
            );
        }

        // 2. Byte-equal duplicate already in own_snapshot still gets marked staged when stage_slot_bytes succeeds.
        {
            let snap: super::super::Snapshot = vec![
                (src_rel.clone(), Ok(src_bytes.clone())),
                (comp_rel.clone(), Ok(comp_bytes.clone())),
            ];
            let mut frozen = FrozenSource::new(&vfs, &snap);
            frozen.stage_slot_bytes(&staged_files[..2]).unwrap();
            let mut stack = HashSet::new();
            let mut verified = HashSet::new();
            assert!(
                verify_vmt_closure(&mut frozen, "models/rh_slots/box_1234/mat", 0, &mut stack, &mut verified)
                    .is_ok()
            );
        }

        // 3. No stage marker: own_snapshot only, VFS disk only, or partially staged pair must all be rejected.
        {
            let snap: super::super::Snapshot = vec![
                (src_rel.clone(), Ok(src_bytes.clone())),
                (comp_rel.clone(), Ok(comp_bytes.clone())),
            ];
            let mut frozen = FrozenSource::new(&vfs, &snap);
            let mut stack = HashSet::new();
            let mut verified = HashSet::new();
            assert!(
                verify_vmt_closure(&mut frozen, "models/rh_slots/box_1234/mat", 0, &mut stack, &mut verified)
                    .is_err(),
                "own_snapshot path without stage_slot_bytes must be rejected"
            );
            assert!(
                verify_vmt_closure(&mut frozen, "models/rh_slots/disk_only/mat", 0, &mut stack, &mut verified)
                    .is_err(),
                "VFS path under materials/models/rh_slots/ without stage_slot_bytes must be rejected"
            );
            // Stage only source, leaving companion only in own_snapshot -> rejected.
            frozen.stage_slot_bytes(&staged_files[..1]).unwrap();
            assert!(
                verify_vmt_closure(&mut frozen, "models/rh_slots/box_1234/mat", 0, &mut stack, &mut verified)
                    .is_err(),
                "companion present only in own_snapshot without stage marker must be rejected"
            );
        }

        // 4. Failed stage_slot_bytes must not leave any staged marker behind.
        {
            let conflict_files = vec![
                (src_rel.clone(), src_bytes.clone()),
                (comp_rel.clone(), comp_bytes.clone()),
                ("materials/models/rh_slots/box_1234/conflict.vmt".to_string(), b"NEW".to_vec()),
            ];
            let snap: super::super::Snapshot = vec![
                (src_rel.clone(), Ok(src_bytes.clone())),
                (comp_rel.clone(), Ok(comp_bytes.clone())),
                ("materials/models/rh_slots/box_1234/conflict.vmt".to_string(), Ok(b"OLD".to_vec())),
            ];
            let mut frozen = FrozenSource::new(&vfs, &snap);
            assert!(frozen.stage_slot_bytes(&conflict_files).is_err());
            let mut stack = HashSet::new();
            let mut verified = HashSet::new();
            assert!(
                verify_vmt_closure(&mut frozen, "models/rh_slots/box_1234/mat", 0, &mut stack, &mut verified)
                    .is_err()
            );
        }

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn staged_dx12_slot_rejects_missing_companion_dependency_disallowed_shader_and_malformed_blocks() {
        let root = std::env::temp_dir().join(format!("rh_scale_dx12_err_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let tex_dir = root.join("materials/models/test");
        std::fs::create_dir_all(&tex_dir).unwrap();

        let mut valid_vtf = vec![0u8; 64];
        valid_vtf[0..4].copy_from_slice(b"VTF\0");
        std::fs::write(tex_dir.join("base.vtf"), &valid_vtf).unwrap();
        std::fs::write(tex_dir.join("norm.vtf"), &valid_vtf).unwrap();

        let vfs = Vfs::build(&[crate::vfs::Source::Folder(root.clone())]);
        fn check_staged(vfs: &Vfs, files: &[(String, Vec<u8>)], mat: &str) -> Result<(), String> {
            let snap: super::super::Snapshot = Vec::new();
            let mut frozen = FrozenSource::new(vfs, &snap);
            frozen.stage_slot_bytes(files)?;
            let mut stack = HashSet::new();
            let mut verified = HashSet::new();
            verify_vmt_closure(&mut frozen, mat, 0, &mut stack, &mut verified)
        }

        let src_rel = "materials/models/rh_slots/box/mat.vmt".to_string();
        let comp_rel = "materials/models/rh_slots/_dx12/mat_pbr.vmt".to_string();
        let valid_src = "\"VertexLitGeneric\"\n{\n\t\"$basetexture\" \"models/test/base\"\n\t\">=DX120\"\n\t{\n\t\t\"$fallbackmaterial\" \"models/rh_slots/_dx12/mat_pbr\"\n\t}\n}\n";
        let valid_comp = "\"PBR_Model\"\n{\n\t\"$basetexture\" \"models/test/base\"\n}\n";

        // Missing companion
        assert!(check_staged(&vfs, &[(src_rel.clone(), valid_src.as_bytes().to_vec())], "models/rh_slots/box/mat").is_err());

        // Companion outside reserved materials/models/rh_slots/_dx12/ namespace must be rejected even when explicitly staged
        let alias_root_comp_src = "\"VertexLitGeneric\"\n{\n\t\"$basetexture\" \"models/test/base\"\n\t\">=DX120\"\n\t{\n\t\t\"$fallbackmaterial\" \"models/rh_slots/box/mat_pbr\"\n\t}\n}\n";
        assert!(
            check_staged(
                &vfs,
                &[
                    (src_rel.clone(), alias_root_comp_src.as_bytes().to_vec()),
                    ("materials/models/rh_slots/box/mat_pbr.vmt".to_string(), valid_comp.as_bytes().to_vec()),
                ],
                "models/rh_slots/box/mat",
            )
            .is_err(),
            "companion in per-model alias root instead of _dx12/ must be rejected"
        );
        let near_miss_comp_src = "\"VertexLitGeneric\"\n{\n\t\"$basetexture\" \"models/test/base\"\n\t\">=DX120\"\n\t{\n\t\t\"$fallbackmaterial\" \"models/rh_slots/_dx12_other/mat_pbr\"\n\t}\n}\n";
        assert!(
            check_staged(
                &vfs,
                &[
                    (src_rel.clone(), near_miss_comp_src.as_bytes().to_vec()),
                    ("materials/models/rh_slots/_dx12_other/mat_pbr.vmt".to_string(), valid_comp.as_bytes().to_vec()),
                ],
                "models/rh_slots/box/mat",
            )
            .is_err(),
            "companion in near-miss _dx12_other/ prefix must be rejected"
        );
        assert!(
            check_staged(
                &vfs,
                &[
                    ("materials/models/rh_slots/_dx12/src_mat.vmt".to_string(), valid_src.as_bytes().to_vec()),
                    (comp_rel.clone(), valid_comp.as_bytes().to_vec()),
                ],
                "models/rh_slots/_dx12/src_mat",
            )
            .is_err(),
            "source material inside reserved _dx12/ companion namespace must be rejected"
        );

        // Missing dependencies (stock or PBR companion) and misused sentinel
        let bad_companions = [
            // Missing companion $basetexture VTF
            "\"PBR_Model\"\n{\n\t\"$basetexture\" \"models/test/missing\"\n}\n",
            // Missing companion $normaltexture VTF
            "\"PBR_Model\"\n{\n\t\"$basetexture\" \"models/test/base\"\n\t\"$normaltexture\" \"models/test/missing\"\n}\n",
            // Missing non-sentinel $mraotexture VTF
            "\"PBR_Model\"\n{\n\t\"$basetexture\" \"models/test/base\"\n\t\"$mraotexture\" \"models/test/missing_mrao\"\n}\n",
            // dev/default_mrao sentinel rejected on non-$mraotexture parameter
            "\"PBR_Model\"\n{\n\t\"$basetexture\" \"dev/default_mrao\"\n}\n",
            // Missing $envmap VTF
            "\"PBR_Model\"\n{\n\t\"$basetexture\" \"models/test/base\"\n\t\"$envmap\" \"models/test/missing_env\"\n}\n",
            // Disallowed companion shader: PBR_Brush
            "\"PBR_Brush\"\n{\n\t\"$basetexture\" \"models/test/base\"\n}\n",
            // Disallowed companion shader: VertexLitGeneric chain
            "\"VertexLitGeneric\"\n{\n\t\"$basetexture\" \"models/test/base\"\n}\n",
            // Chaining or unsupported keys inside companion
            "\"PBR_Model\"\n{\n\t\"$basetexture\" \"models/test/base\"\n\t\"$fallbackmaterial\" \"models/rh_slots/box/mat\"\n}\n",
            "\"PBR_Model\"\n{\n\t\"$basetexture\" \"models/test/base\"\n\t\"include\" \"materials/models/test/other.vmt\"\n}\n",
            "\"PBR_Model\"\n{\n\t\"$basetexture\" \"models/test/base\"\n\t\"$detail\" \"models/test/base\"\n}\n",
            // Invalid non-numeric $nodecal flag
            "\"PBR_Model\"\n{\n\t\"$basetexture\" \"models/test/base\"\n\t\"$nodecal\" \"yes\"\n}\n",
            // Nested block inside companion
            "\"PBR_Model\"\n{\n\t\"$basetexture\" \"models/test/base\"\n\t\"Proxies\"\n\t{\n\t}\n}\n",
            // Missing required $basetexture
            "\"PBR_Model\"\n{\n\t\"$bumpmap\" \"models/test/norm\"\n}\n",
            // Conflicting $normaltexture and $bumpmap
            "\"PBR_Model\"\n{\n\t\"$basetexture\" \"models/test/base\"\n\t\"$normaltexture\" \"models/test/norm\"\n\t\"$bumpmap\" \"models/test/norm\"\n}\n",
            // Duplicate $basetexture / $mraotexture
            "\"PBR_Model\"\n{\n\t\"$basetexture\" \"models/test/base\"\n\t\"$basetexture\" \"models/test/base\"\n}\n",
            "\"PBR_Model\"\n{\n\t\"$basetexture\" \"models/test/base\"\n\t\"$mraotexture\" \"dev/default_mrao\"\n\t\"$mraotexture\" \"dev/default_mrao\"\n}\n",
            // Blank or unsafe texture reference
            "\"PBR_Model\"\n{\n\t\"$basetexture\" \"\"\n}\n",
            "\"PBR_Model\"\n{\n\t\"$basetexture\" \"../models/test/base\"\n}\n",
            // Malformed companion VMT (unclosed brace, dangling key, platform conditional)
            "\"PBR_Model\"\n{\n\t\"$basetexture\" \"models/test/base\"\n",
            "\"PBR_Model\"\n{\n\t\"$basetexture\" \"models/test/base\"\n\t\"$nocull\"\n}\n",
            "\"PBR_Model\"\n{\n\t\"$basetexture\" \"models/test/base\" [$WIN32]\n}\n",
        ];
        for (idx, bad_comp) in bad_companions.iter().enumerate() {
            let files = vec![
                (src_rel.clone(), valid_src.as_bytes().to_vec()),
                (comp_rel.clone(), bad_comp.as_bytes().to_vec()),
            ];
            assert!(
                check_staged(&vfs, &files, "models/rh_slots/box/mat").is_err(),
                "bad companion case #{idx} must be rejected: {bad_comp}"
            );
        }

        // Disallowed source shaders, malformed >=DX120 blocks, missing stock VTF, self-loop, path escape
        let bad_sources = [
            // Missing stock VTF
            "\"VertexLitGeneric\"\n{\n\t\"$basetexture\" \"models/test/missing\"\n\t\">=DX120\"\n\t{\n\t\t\"$fallbackmaterial\" \"models/rh_slots/_dx12/mat_pbr\"\n\t}\n}\n",
            // Disallowed source shader: LightmappedGeneric
            "\"LightmappedGeneric\"\n{\n\t\"$basetexture\" \"models/test/base\"\n\t\">=DX120\"\n\t{\n\t\t\"$fallbackmaterial\" \"models/rh_slots/_dx12/mat_pbr\"\n\t}\n}\n",
            // Empty >=DX120 block
            "\"VertexLitGeneric\"\n{\n\t\"$basetexture\" \"models/test/base\"\n\t\">=DX120\"\n\t{\n\t}\n}\n",
            // Extra key in >=DX120 block
            "\"VertexLitGeneric\"\n{\n\t\"$basetexture\" \"models/test/base\"\n\t\">=DX120\"\n\t{\n\t\t\"$fallbackmaterial\" \"models/rh_slots/_dx12/mat_pbr\"\n\t\t\"$nocull\" \"1\"\n\t}\n}\n",
            // Wrong DX block condition
            "\"VertexLitGeneric\"\n{\n\t\"$basetexture\" \"models/test/base\"\n\t\">=DX90\"\n\t{\n\t\t\"$fallbackmaterial\" \"models/rh_slots/_dx12/mat_pbr\"\n\t}\n}\n",
            // Duplicate >=DX120 blocks
            "\"VertexLitGeneric\"\n{\n\t\"$basetexture\" \"models/test/base\"\n\t\">=DX120\"\n\t{\n\t\t\"$fallbackmaterial\" \"models/rh_slots/_dx12/mat_pbr\"\n\t}\n\t\">=DX120\"\n\t{\n\t\t\"$fallbackmaterial\" \"models/rh_slots/_dx12/mat_pbr\"\n\t}\n}\n",
            // Extra Proxies child block on generated branch
            "\"VertexLitGeneric\"\n{\n\t\"$basetexture\" \"models/test/base\"\n\t\"Proxies\"\n\t{\n\t}\n\t\">=DX120\"\n\t{\n\t\t\"$fallbackmaterial\" \"models/rh_slots/_dx12/mat_pbr\"\n\t}\n}\n",
            // Unclosed brace in source >=DX120
            "\"VertexLitGeneric\"\n{\n\t\"$basetexture\" \"models/test/base\"\n\t\">=DX120\"\n\t{\n\t\t\"$fallbackmaterial\" \"models/rh_slots/_dx12/mat_pbr\"\n\t}\n",
            // Self-referencing $fallbackmaterial (source == target)
            "\"VertexLitGeneric\"\n{\n\t\"$basetexture\" \"models/test/base\"\n\t\">=DX120\"\n\t{\n\t\t\"$fallbackmaterial\" \"models/rh_slots/box/mat\"\n\t}\n}\n",
            // Path escape in $fallbackmaterial
            "\"VertexLitGeneric\"\n{\n\t\"$basetexture\" \"models/test/base\"\n\t\">=DX120\"\n\t{\n\t\t\"$fallbackmaterial\" \"../models/rh_slots/_dx12/mat_pbr\"\n\t}\n}\n",
            // Top-level $fallbackmaterial pointing to PBR_Model must still be rejected
            "\"VertexLitGeneric\"\n{\n\t\"$basetexture\" \"models/test/base\"\n\t\"$fallbackmaterial\" \"models/rh_slots/_dx12/mat_pbr\"\n\t\">=DX120\"\n\t{\n\t\t\"$fallbackmaterial\" \"models/rh_slots/_dx12/mat_pbr\"\n\t}\n}\n",
        ];
        for (idx, bad_src) in bad_sources.iter().enumerate() {
            let files = vec![
                (src_rel.clone(), bad_src.as_bytes().to_vec()),
                (comp_rel.clone(), valid_comp.as_bytes().to_vec()),
            ];
            assert!(
                check_staged(&vfs, &files, "models/rh_slots/box/mat").is_err(),
                "bad source case #{idx} must be rejected: {bad_src}"
            );
        }

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn digest_and_studiomdl_detection_are_deterministic_and_local() {
        let s1 = SourceModelBytes {
            mdl: b"IDST_A",
            vvd: b"IDSV_A",
            dx90_vtx: b"VTX_A",
            phy: b"PHY_A",
        };
        let s2 = SourceModelBytes {
            mdl: b"IDST_B",
            ..s1
        };
        let h1 = variant_digest_hex("models/props/rope.mdl", 0.5, &s1);
        let h1_again = variant_digest_hex("models/props/rope.mdl", 0.5, &s1);
        let h_scale = variant_digest_hex("models/props/rope.mdl", 0.25, &s1);
        let h_path = variant_digest_hex("models/props/other.mdl", 0.5, &s1);
        let h_bytes = variant_digest_hex("models/props/rope.mdl", 0.5, &s2);
        assert_eq!(h1.len(), 64);
        assert_eq!(h1, h1_again);
        assert_ne!(h1, h_scale);
        assert_ne!(h1, h_path);
        assert_ne!(h1, h_bytes);

        let root = std::env::temp_dir().join(format!("rh_scale_exe_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let vbsp_pp = root.join("vbsp++.exe");
        let smdl_pp = root.join("studiomdl++.exe");
        std::fs::write(&vbsp_pp, b"").unwrap();
        std::fs::write(&smdl_pp, b"").unwrap();
        assert_eq!(detect_studiomdl_pp(&vbsp_pp), Some(super::super::tidy(smdl_pp)));
        let _ = std::fs::remove_dir_all(&root);
    }
}
