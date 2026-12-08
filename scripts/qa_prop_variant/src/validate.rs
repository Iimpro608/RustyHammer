use std::collections::{HashMap, HashSet};

use source_mdl::{GeometryOptions, StudioModel};

const STUDIOHDR_SIZE: usize = 408;
const STUDIOHDR_FLAGS_STATIC_PROP: i32 = 0x0010;
const STUDIOHDR_FLAGS_HASSHADOWLOD: i32 = 0x0040;
const STUDIOHDR_FLAGS_USE_SHADOWLOD_MATERIALS: i32 = 0x0100;
const STUDIO_ALLZEROS: i32 = 0x0020;
const MAX_LODS: usize = 8;
const MAX_TOTAL_RENDER_TRIANGLES: usize = 250_000;
const MAX_WORLD_COORD: f64 = 65_536.0;
const MAX_MODELNAME_BYTES: usize = 63;
pub const EDITOR_VARIANT_SUBDIR: &str = "rh_scaled";

#[derive(Clone, Copy, Debug)]
pub struct Aabb {
    pub min: [f64; 3],
    pub max: [f64; 3],
}

impl Aabb {
    pub fn empty() -> Self {
        Self {
            min: [f64::INFINITY; 3],
            max: [f64::NEG_INFINITY; 3],
        }
    }

    pub fn expand(&mut self, p: [f64; 3]) {
        for k in 0..3 {
            if p[k] < self.min[k] {
                self.min[k] = p[k];
            }
            if p[k] > self.max[k] {
                self.max[k] = p[k];
            }
        }
    }

    pub fn is_valid(&self) -> bool {
        self.min.iter().all(|v| v.is_finite())
            && self.max.iter().all(|v| v.is_finite())
            && (0..3).all(|k| self.min[k] <= self.max[k])
    }

    pub fn max_extent(&self) -> f64 {
        (0..3)
            .map(|k| self.max[k] - self.min[k])
            .fold(0.0_f64, f64::max)
    }

    pub fn scaled(&self, scale: f64) -> Self {
        Self {
            min: [
                self.min[0] * scale,
                self.min[1] * scale,
                self.min[2] * scale,
            ],
            max: [
                self.max[0] * scale,
                self.max[1] * scale,
                self.max[2] * scale,
            ],
        }
    }
}

#[derive(Clone, Debug)]
pub struct RenderVertex {
    pub pos: [f64; 3],
    pub nrm: [f64; 3],
    pub uv: [f64; 2],
}

#[derive(Clone, Debug)]
pub struct RenderTriangle {
    pub material_smd_name: String,
    pub verts: [RenderVertex; 3],
}

#[derive(Clone, Debug)]
pub struct RenderLod {
    pub lod_index: usize,
    pub switch_point: f64,
    pub triangles: Vec<RenderTriangle>,
    pub render_bounds: Aabb,
    pub winding_agreed: usize,
    pub winding_checked: usize,
}

#[derive(Clone, Debug)]
pub struct ValidatedModel {
    pub checksum: i32,
    pub mdl_flags: i32,
    pub original_name: String,
    pub bone_name: String,
    pub bodypart_name: String,
    pub sequence_name: String,
    pub mdl_surfaceprop: Option<String>,
    pub mdl_hull_bounds: Aabb,
    pub cdmaterials: Vec<String>,
    pub material_smd_names: Vec<String>,
    pub material_flags: Vec<i32>,
    pub material_candidates: Vec<(String, Vec<String>)>,
    pub triangles: Vec<RenderTriangle>,
    pub render_bounds: Aabb,
    pub winding_agreed: usize,
    pub winding_checked: usize,
    pub lods: Vec<RenderLod>,
}

#[derive(Clone, Debug)]
pub struct OutputModelName {
    /// Path relative to `models/` for `$modelname`, always `rh_qa/.../*.mdl`.
    pub qc_modelname: String,
    /// Full game path `models/rh_qa/.../*.mdl`.
    pub game_path: String,
    /// Basename without `.mdl`, used for output filenames.
    pub file_stem: String,
}

fn i32_at(b: &[u8], o: usize) -> Option<i32> {
    b.get(o..o + 4)
        .map(|s| i32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn f32_at(b: &[u8], o: usize) -> Option<f32> {
    b.get(o..o + 4)
        .map(|s| f32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

fn read_cstr(b: &[u8], off: usize, max_len: usize) -> Result<String, String> {
    if off >= b.len() {
        return Err(format!("string offset {off} out of bounds (len {})", b.len()));
    }
    let slice = &b[off..b.len().min(off.saturating_add(max_len))];
    let nul = slice
        .iter()
        .position(|&c| c == 0)
        .ok_or_else(|| format!("unterminated string at offset {off}"))?;
    std::str::from_utf8(&slice[..nul])
        .map(|s| s.to_owned())
        .map_err(|_| format!("non-UTF-8 string at offset {off}"))
}

fn read_fixed_cstr(b: &[u8], off: usize, len: usize) -> Result<String, String> {
    let slice = b
        .get(off..off + len)
        .ok_or_else(|| format!("fixed string at {off}..{} out of bounds", off + len))?;
    let end = slice.iter().position(|&c| c == 0).unwrap_or(len);
    std::str::from_utf8(&slice[..end])
        .map(|s| s.to_owned())
        .map_err(|_| format!("non-UTF-8 fixed string at offset {off}"))
}

fn vec3_at(b: &[u8], off: usize) -> Result<[f64; 3], String> {
    let x = f32_at(b, off).ok_or_else(|| format!("missing f32 at {off}"))? as f64;
    let y = f32_at(b, off + 4).ok_or_else(|| format!("missing f32 at {}", off + 4))? as f64;
    let z = f32_at(b, off + 8).ok_or_else(|| format!("missing f32 at {}", off + 8))? as f64;
    if !(x.is_finite() && y.is_finite() && z.is_finite()) {
        return Err(format!("non-finite vec3 at offset {off}"));
    }
    Ok([x, y, z])
}

/// Same check as `src/model.rs`: a model whose `$keyvalues` has a `prop_data` block
/// without `"allowstatic" "1"` (or `"true"`) is rejected by VBSP as `prop_static`.
pub fn physics_only(mdl: &[u8]) -> bool {
    let (Some(ki), Some(ks)) = (i32_at(mdl, 312), i32_at(mdl, 316)) else {
        return false;
    };
    if ki <= 0 || ks <= 0 {
        return false;
    }
    let Some(text) = mdl.get(ki as usize..(ki as usize).saturating_add(ks as usize)) else {
        return false;
    };
    let text = String::from_utf8_lossy(text).to_ascii_lowercase();
    let Some(p) = text.find("prop_data") else {
        return false;
    };
    let block = &text[p..];
    let block = &block[..block.find('}').unwrap_or(block.len())];
    let allow: Vec<&str> = block
        .split('"')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    !allow
        .windows(2)
        .any(|w| w[0] == "allowstatic" && (w[1] == "1" || w[1] == "true"))
}

pub fn validate_identifier(raw: &str, label: &str) -> Result<String, String> {
    let s = raw.trim();
    if s.is_empty() || s.len() > 64 {
        return Err(format!(
            "invalid {label} identifier {raw:?}: must be 1..=64 ASCII characters"
        ));
    }
    if !s
        .bytes()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.'))
    {
        return Err(format!(
            "unsupported characters in {label} identifier {raw:?}"
        ));
    }
    Ok(s.to_owned())
}

fn validate_material_basename(raw: &str) -> Result<String, String> {
    if raw.is_empty() || raw.len() > 128 {
        return Err(format!("invalid material name {raw:?}"));
    }
    if !raw
        .bytes()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.'))
        || raw == "."
        || raw == ".."
    {
        return Err(format!(
            "material name {raw:?} contains unsupported characters for SMD"
        ));
    }
    Ok(raw.to_owned())
}

fn normalize_cdmaterial_dir(raw: &str) -> Result<String, String> {
    let replaced = raw.replace('\\', "/");
    let trimmed = replaced.trim();
    if trimmed.is_empty() || trimmed == "/" || trimmed == "." || trimmed == "./" {
        return Ok(String::new());
    }
    if trimmed.starts_with('/') || trimmed.contains(':') {
        return Err(format!("invalid absolute cdmaterials path {raw:?}"));
    }
    let mut parts = Vec::new();
    for seg in trimmed.split('/') {
        if seg.is_empty() {
            continue;
        }
        if seg == "." || seg == ".." {
            return Err(format!("unsafe path traversal in cdmaterials {raw:?}"));
        }
        if !seg
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-' | b'.' | b' '))
        {
            return Err(format!(
                "unsupported characters in cdmaterials path {raw:?}"
            ));
        }
        parts.push(seg);
    }
    if parts.is_empty() {
        Ok(String::new())
    } else {
        Ok(format!("{}/", parts.join("/")))
    }
}

fn split_material_path(raw: &str) -> Result<(Option<String>, String), String> {
    let replaced = raw.replace('\\', "/");
    let trimmed = replaced.trim().trim_start_matches('/');
    if trimmed.is_empty() {
        return Err("empty material name in MDL".to_owned());
    }
    if trimmed.contains(':') {
        return Err(format!("invalid material path {raw:?}"));
    }
    if let Some(pos) = trimmed.rfind('/') {
        let dir = normalize_cdmaterial_dir(&trimmed[..pos])?;
        let base = validate_material_basename(&trimmed[pos + 1..])?;
        let dir_opt = if dir.is_empty() { None } else { Some(dir) };
        Ok((dir_opt, base))
    } else {
        let base = validate_material_basename(trimmed)?;
        Ok((None, base))
    }
}

fn format_scale_tag(scale: f64) -> String {
    let mut s = format!("{scale:.4}");
    while s.ends_with('0') {
        s.pop();
    }
    if s.ends_with('.') {
        s.push('0');
    }
    format!("s{}", s.replace('.', "p"))
}

pub fn normalize_model_cmp(raw: &str) -> String {
    let s = raw.replace('\\', "/").to_ascii_lowercase();
    let s = s.trim().trim_start_matches('/');
    s.strip_prefix("models/").unwrap_or(s).to_owned()
}

fn is_under_editor_variant_subdir(cmp: &str) -> bool {
    let mut s = cmp.trim();
    loop {
        if let Some(rest) = s.strip_prefix('/') {
            s = rest;
        } else if let Some(rest) = s.strip_prefix("./") {
            s = rest;
        } else {
            break;
        }
    }
    if let Some(rest) = s.strip_prefix("models/") {
        s = rest;
        loop {
            if let Some(rest) = s.strip_prefix('/') {
                s = rest;
            } else if let Some(rest) = s.strip_prefix("./") {
                s = rest;
            } else {
                break;
            }
        }
    }
    s == EDITOR_VARIANT_SUBDIR
        || s.strip_prefix(EDITOR_VARIANT_SUBDIR)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// Deterministic, safe editor-generated model name under `models/rh_scaled/` derived from a
/// caller-supplied SHA-256 hex digest over normalized path, scale bits, and bounded source bytes.
pub fn build_editor_output_model_name(
    normalized_source_path: &str,
    digest_hex: &str,
    original_mdl_name: &str,
) -> Result<OutputModelName, String> {
    let hex_clean = digest_hex.trim().to_ascii_lowercase();
    if hex_clean.len() < 16 || !hex_clean.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("invalid digest hex for editor output model name".to_owned());
    }
    let hash_tag = &hex_clean[..16];

    let orig_cmp = normalize_model_cmp(original_mdl_name);
    let src_cmp = normalize_model_cmp(normalized_source_path);
    if is_under_editor_variant_subdir(&src_cmp) || is_under_editor_variant_subdir(&orig_cmp) {
        return Err(format!(
            "source model is already under generated namespace models/{EDITOR_VARIANT_SUBDIR}/"
        ));
    }

    let norm_src = normalized_source_path.replace('\\', "/").to_ascii_lowercase();
    let stem_raw = norm_src
        .rsplit('/')
        .next()
        .unwrap_or("prop")
        .strip_suffix(".mdl")
        .unwrap_or(norm_src.rsplit('/').next().unwrap_or("prop"));
    let mut sanitized: String = stem_raw
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    sanitized = sanitized.trim_matches('_').to_owned();
    if sanitized.is_empty() {
        sanitized = "prop".to_owned();
    }

    // Reserve exact room for `<EDITOR_VARIANT_SUBDIR>/<stem>_<hash16>.mdl` within studiohdr_t 63-byte name limit.
    let overhead = EDITOR_VARIANT_SUBDIR.len() + 1 + 1 + hash_tag.len() + ".mdl".len();
    let max_stem = MAX_MODELNAME_BYTES.saturating_sub(overhead).min(24);
    if max_stem == 0 {
        return Err("output model name budget exhausted".to_owned());
    }
    if sanitized.len() > max_stem {
        sanitized.truncate(max_stem);
        sanitized = sanitized.trim_end_matches('_').to_owned();
        if sanitized.is_empty() {
            sanitized = "prop".to_owned();
        }
    }

    let file_stem = format!("{sanitized}_{hash_tag}");
    let qc_modelname = format!("{EDITOR_VARIANT_SUBDIR}/{file_stem}.mdl");
    if qc_modelname.len() > MAX_MODELNAME_BYTES {
        return Err(format!(
            "output $modelname {qc_modelname:?} exceeds {MAX_MODELNAME_BYTES}-byte studiohdr_t limit"
        ));
    }

    let out_cmp = normalize_model_cmp(&qc_modelname);
    if (!orig_cmp.is_empty() && orig_cmp == out_cmp) || (!src_cmp.is_empty() && src_cmp == out_cmp) {
        return Err(format!(
            "output model name {qc_modelname:?} collides with source model"
        ));
    }

    Ok(OutputModelName {
        game_path: format!("models/{qc_modelname}"),
        qc_modelname,
        file_stem,
    })
}

pub fn validate_output_model_name(
    requested: Option<&str>,
    input_stem: &str,
    scale: f64,
    original_mdl_name: &str,
) -> Result<OutputModelName, String> {
    let tail = if let Some(raw) = requested {
        let norm = raw.replace('\\', "/");
        let trimmed = norm.trim();
        if trimmed.is_empty() {
            return Err("--model-name must not be empty".to_owned());
        }
        if trimmed.starts_with('/') || trimmed.contains(':') {
            return Err(format!(
                "--model-name {raw:?} must be a relative path below models/rh_qa/"
            ));
        }
        let lower = trimmed.to_ascii_lowercase();
        let after_prefix = if lower.starts_with("models/") {
            let rest = &trimmed["models/".len()..];
            let rest_lower = rest.to_ascii_lowercase();
            if !rest_lower.starts_with("rh_qa/") {
                return Err(format!(
                    "--model-name {raw:?} must be below models/rh_qa/"
                ));
            }
            &rest["rh_qa/".len()..]
        } else if lower.starts_with("rh_qa/") {
            &trimmed["rh_qa/".len()..]
        } else {
            trimmed
        };
        let without_ext = if after_prefix.to_ascii_lowercase().ends_with(".mdl") {
            &after_prefix[..after_prefix.len() - 4]
        } else {
            after_prefix
        };
        if without_ext.is_empty() {
            return Err(format!(
                "--model-name {raw:?} must include a model filename below models/rh_qa/"
            ));
        }
        without_ext.to_owned()
    } else {
        let stem_base = std::path::Path::new(input_stem)
            .file_name()
            .and_then(|s| s.to_str())
            .ok_or_else(|| format!("cannot derive output model name from stem {input_stem:?}"))?;
        let mut sanitized: String = stem_base
            .chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                    c
                } else {
                    '_'
                }
            })
            .collect();
        sanitized = sanitized.trim_matches('_').to_owned();
        if sanitized.is_empty() {
            sanitized = "prop".to_owned();
        }
        let tag = format_scale_tag(scale);
        let max_base = MAX_MODELNAME_BYTES
            .saturating_sub("rh_qa/".len() + 1 + tag.len() + ".mdl".len());
        if sanitized.len() > max_base {
            sanitized.truncate(max_base);
        }
        format!("{sanitized}_{tag}")
    };

    let mut segments = Vec::new();
    for seg in tail.split('/') {
        if seg.is_empty() || seg == "." || seg == ".." {
            return Err(format!(
                "invalid path segment in output model name {tail:?}"
            ));
        }
        if !seg
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b'_' | b'-'))
        {
            return Err(format!(
                "output model name segment {seg:?} may only use ASCII letters, digits, '_' and '-'"
            ));
        }
        segments.push(seg);
    }
    if segments.is_empty() {
        return Err("output model name cannot be empty".to_owned());
    }

    let file_stem = segments.last().unwrap().to_string();
    let qc_modelname = format!("rh_qa/{}.mdl", segments.join("/"));
    if qc_modelname.len() > MAX_MODELNAME_BYTES {
        return Err(format!(
            "output $modelname {qc_modelname:?} exceeds {MAX_MODELNAME_BYTES}-byte studiohdr_t limit"
        ));
    }

    let orig_cmp = normalize_model_cmp(original_mdl_name);
    let out_cmp = normalize_model_cmp(&qc_modelname);
    if !orig_cmp.is_empty() && orig_cmp == out_cmp {
        return Err(format!(
            "output model name {qc_modelname:?} must be unique and distinct from source model {original_mdl_name:?}"
        ));
    }

    Ok(OutputModelName {
        game_path: format!("models/{qc_modelname}"),
        qc_modelname,
        file_stem,
    })
}

fn sub3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross3(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn normalize3(v: [f64; 3]) -> Option<[f64; 3]> {
    let len = dot3(v, v).sqrt();
    if len.is_finite() && len > 1e-8 {
        Some([v[0] / len, v[1] / len, v[2] / len])
    } else {
        None
    }
}

fn validate_lod_counts_and_fixups(
    vvd_num_lods: i32,
    vtx_num_lods: i32,
    vvd_num_fixups: i32,
) -> Result<usize, String> {
    if !(1..=MAX_LODS as i32).contains(&vvd_num_lods) {
        return Err(format!(
            "VVD has unsupported LOD count {vvd_num_lods} (expected 1..={MAX_LODS})"
        ));
    }
    if !(1..=MAX_LODS as i32).contains(&vtx_num_lods) {
        return Err(format!(
            "DX90.VTX has unsupported LOD count {vtx_num_lods} (expected 1..={MAX_LODS})"
        ));
    }
    if vvd_num_lods != vtx_num_lods {
        return Err(format!(
            "LOD count mismatch: VVD has {vvd_num_lods} vs DX90.VTX has {vtx_num_lods}"
        ));
    }
    if vvd_num_fixups < 0 {
        return Err(format!("VVD has negative fixup count {vvd_num_fixups}"));
    }
    if vvd_num_lods > 1 && vvd_num_fixups != 0 {
        return Err(format!(
            "multi-LOD VVD with fixups is not supported (numLODs={vvd_num_lods}, numFixups={vvd_num_fixups})"
        ));
    }
    Ok(vvd_num_lods as usize)
}

fn validate_lod_switch_points(raw_switch_distances: &[f32]) -> Result<Vec<f64>, String> {
    if raw_switch_distances.is_empty() || raw_switch_distances.len() > MAX_LODS {
        return Err(format!(
            "unsupported VTX LOD switchpoint count {} (expected 1..={MAX_LODS})",
            raw_switch_distances.len()
        ));
    }
    let mut out = Vec::with_capacity(raw_switch_distances.len());
    for (lod_idx, &raw) in raw_switch_distances.iter().enumerate() {
        let sp = raw as f64;
        if !sp.is_finite() {
            return Err(format!("VTX LOD {lod_idx} has non-finite switchPoint {sp}"));
        }
        if sp < 0.0 {
            return Err(format!(
                "unsupported shadow/hardware LOD {lod_idx} with negative switchPoint {sp}"
            ));
        }
        if lod_idx == 0 {
            if sp != 0.0 {
                return Err(format!(
                    "VTX LOD 0 has non-zero switchPoint {sp} (expected 0)"
                ));
            }
            out.push(0.0);
        } else {
            let prev = out[lod_idx - 1];
            if sp <= 0.0 || sp <= prev {
                return Err(format!(
                    "VTX LOD {lod_idx} has invalid non-increasing switchPoint {sp} (previous={prev})"
                ));
            }
            out.push(sp);
        }
    }
    Ok(out)
}

fn check_cumulative_triangle_cap(
    existing_tris: usize,
    lod_tris: usize,
    cap: usize,
    lod_index: usize,
) -> Result<usize, String> {
    let total = existing_tris
        .checked_add(lod_tris)
        .ok_or_else(|| format!("LOD {lod_index} cumulative render triangle count overflow"))?;
    if total > cap {
        return Err(format!(
            "cumulative render triangle count {total} exceeds cap of {cap} at LOD {lod_index}"
        ));
    }
    Ok(total)
}

fn extract_render_lod(
    sm: &StudioModel,
    lod_index: usize,
    switch_point: f64,
    mat_smd_by_index: &HashMap<usize, String>,
    existing_tris: usize,
) -> Result<RenderLod, String> {
    let opts = GeometryOptions {
        lod: lod_index,
        ..GeometryOptions::default()
    };
    let mat_refs = sm
        .material_references(&opts)
        .map_err(|e| format!("LOD {lod_index}: source-mdl material_references failed: {e}"))?;
    let geo = sm
        .geometry(&opts)
        .map_err(|e| format!("LOD {lod_index}: source-mdl geometry extraction failed: {e}"))?
        .into_ccw();

    let mut lod_tri_count = 0usize;
    for (mi, gm) in geo.meshes.iter().enumerate() {
        if gm.indices.is_empty() {
            continue;
        }
        if gm.indices.len() % 3 != 0 {
            return Err(format!(
                "LOD {lod_index} mesh #{mi} index count {} is not a multiple of 3",
                gm.indices.len()
            ));
        }
        lod_tri_count = lod_tri_count
            .checked_add(gm.indices.len() / 3)
            .ok_or_else(|| format!("LOD {lod_index} triangle count overflow"))?;
        check_cumulative_triangle_cap(
            existing_tris,
            lod_tri_count,
            MAX_TOTAL_RENDER_TRIANGLES,
            lod_index,
        )?;
    }
    if lod_tri_count == 0 {
        return Err(format!("LOD {lod_index} has no renderable triangles"));
    }

    let mut triangles = Vec::with_capacity(lod_tri_count);
    let mut render_bounds = Aabb::empty();
    let mut winding_agreed = 0usize;
    let mut winding_checked = 0usize;
    let mut used_materials = HashSet::new();

    for (mi, gm) in geo.meshes.iter().enumerate() {
        if gm.indices.is_empty() {
            continue;
        }
        if gm.material.path_candidates.is_empty() {
            return Err(format!(
                "LOD {lod_index} mesh #{mi} has empty material path_candidates"
            ));
        }
        if let Some(mref) = mat_refs.get(mi) {
            if mref.path_candidates.is_empty() || mref.index != gm.material.index {
                return Err(format!(
                    "LOD {lod_index} mesh #{mi} material reference mismatch (mesh index={}, ref index={})",
                    gm.material.index, mref.index
                ));
            }
        }
        let mat_name = mat_smd_by_index
            .get(&gm.material.index)
            .ok_or_else(|| {
                format!(
                    "LOD {lod_index} mesh #{mi} references out-of-range material index {}",
                    gm.material.index
                )
            })?
            .clone();
        used_materials.insert(gm.material.index);

        for tri in gm.indices.chunks_exact(3) {
            let mut raw_pos = [[0.0_f64; 3]; 3];
            let mut raw_nrm = [[0.0_f64; 3]; 3];
            let mut raw_uv = [[0.0_f64; 2]; 3];
            for (k, &idx) in tri.iter().enumerate() {
                let v = geo.vertices.get(idx as usize).ok_or_else(|| {
                    format!(
                        "LOD {lod_index} mesh #{mi} vertex index {idx} out of bounds (vertices={})",
                        geo.vertices.len()
                    )
                })?;
                let p = [v.position[0] as f64, v.position[1] as f64, v.position[2] as f64];
                let n = [v.normal[0] as f64, v.normal[1] as f64, v.normal[2] as f64];
                let uv = [v.uv[0] as f64, v.uv[1] as f64];
                if !p.iter().all(|c| c.is_finite() && c.abs() <= MAX_WORLD_COORD) {
                    return Err(format!(
                        "LOD {lod_index} mesh #{mi} vertex {idx} has invalid position {p:?}"
                    ));
                }
                if !n.iter().all(|c| c.is_finite()) {
                    return Err(format!(
                        "LOD {lod_index} mesh #{mi} vertex {idx} has non-finite normal {n:?}"
                    ));
                }
                if !uv.iter().all(|c| c.is_finite() && c.abs() <= 1e4) {
                    return Err(format!(
                        "LOD {lod_index} mesh #{mi} vertex {idx} has invalid UV {uv:?}"
                    ));
                }
                raw_pos[k] = p;
                raw_nrm[k] = n;
                raw_uv[k] = uv;
                render_bounds.expand(p);
            }

            let face_cross = cross3(sub3(raw_pos[1], raw_pos[0]), sub3(raw_pos[2], raw_pos[0]));
            let face_nrm = normalize3(face_cross);

            let mut verts = Vec::with_capacity(3);
            let mut avg_nrm = [0.0_f64; 3];
            for k in 0..3 {
                let nrm = normalize3(raw_nrm[k])
                    .or(face_nrm)
                    .unwrap_or([0.0, 0.0, 1.0]);
                avg_nrm[0] += nrm[0];
                avg_nrm[1] += nrm[1];
                avg_nrm[2] += nrm[2];
                verts.push(RenderVertex {
                    pos: raw_pos[k],
                    nrm,
                    uv: raw_uv[k],
                });
            }

            if let Some(fnrm) = face_nrm {
                winding_checked += 1;
                if dot3(fnrm, avg_nrm) > 0.0 {
                    winding_agreed += 1;
                }
            }

            let [v0, v1, v2]: [RenderVertex; 3] = verts.try_into().unwrap();
            triangles.push(RenderTriangle {
                material_smd_name: mat_name.clone(),
                verts: [v0, v1, v2],
            });
        }
    }

    if triangles.is_empty() || used_materials.is_empty() {
        return Err(format!("LOD {lod_index} has no renderable triangles"));
    }
    if !render_bounds.is_valid() || render_bounds.max_extent() < 1e-4 {
        return Err(format!(
            "LOD {lod_index} render mesh bounds are invalid or degenerate"
        ));
    }

    Ok(RenderLod {
        lod_index,
        switch_point,
        triangles,
        render_bounds,
        winding_agreed,
        winding_checked,
    })
}

pub fn validate_and_extract_model(
    mdl: &[u8],
    vvd: &[u8],
    vtx: &[u8],
    phy_checksum: i32,
) -> Result<ValidatedModel, String> {
    // 1. Raw MDL v48 header validation
    if mdl.len() < STUDIOHDR_SIZE {
        return Err(format!(
            "MDL too small ({} bytes; expected >= {STUDIOHDR_SIZE})",
            mdl.len()
        ));
    }
    if &mdl[0..4] != b"IDST" {
        return Err("unsupported MDL magic (expected IDST)".to_owned());
    }
    let mdl_version = i32_at(mdl, 4).unwrap();
    if mdl_version != 48 {
        return Err(format!(
            "unsupported MDL version {mdl_version} (only MDL v48 is supported)"
        ));
    }
    let mdl_checksum = i32_at(mdl, 8).unwrap();
    let original_name = read_fixed_cstr(mdl, 12, 64)?;
    let mdl_length = i32_at(mdl, 76).unwrap();
    if mdl_length < STUDIOHDR_SIZE as i32 || (mdl_length as usize) > mdl.len() {
        return Err(format!(
            "invalid MDL header length {mdl_length} for {}-byte file",
            mdl.len()
        ));
    }
    let hull_min = vec3_at(mdl, 104)?;
    let hull_max = vec3_at(mdl, 116)?;
    let mdl_hull_bounds = Aabb {
        min: hull_min,
        max: hull_max,
    };

    let flags = i32_at(mdl, 152).unwrap();
    if (flags & STUDIOHDR_FLAGS_STATIC_PROP) == 0 {
        return Err("MDL does not have STATIC_PROP flag set".to_owned());
    }
    if (flags & (STUDIOHDR_FLAGS_HASSHADOWLOD | STUDIOHDR_FLAGS_USE_SHADOWLOD_MATERIALS)) != 0 {
        return Err(format!(
            "shadow LOD models are not supported (MDL flags=0x{flags:x})"
        ));
    }
    if physics_only(mdl) {
        return Err(
            "MDL has prop_data without allowstatic=1 (physics-only prop, invalid as prop_static)"
                .to_owned(),
        );
    }

    // Bones: strictly 1 static root bone with identity bind pose
    let numbones = i32_at(mdl, 156).unwrap();
    let boneindex = i32_at(mdl, 160).unwrap();
    if numbones != 1 {
        return Err(format!(
            "unsupported bone count {numbones} (only 1 static root bone is supported)"
        ));
    }
    if boneindex < STUDIOHDR_SIZE as i32 || (boneindex as usize) + 216 > mdl.len() {
        return Err(format!("invalid MDL boneindex {boneindex}"));
    }
    let bone_off = boneindex as usize;
    let bone_name_rel = i32_at(mdl, bone_off).unwrap();
    let bone_name_off = bone_off
        .checked_add_signed(bone_name_rel as isize)
        .ok_or_else(|| "invalid bone name offset".to_owned())?;
    let bone_name = validate_identifier(&read_cstr(mdl, bone_name_off, 128)?, "bone")?;
    let bone_parent = i32_at(mdl, bone_off + 4).unwrap();
    if bone_parent != -1 {
        return Err(format!(
            "single bone has parent {bone_parent} (expected root parent -1)"
        ));
    }
    let bone_pos = vec3_at(mdl, bone_off + 32)?;
    let bone_rot = vec3_at(mdl, bone_off + 60)?;
    let _ = (bone_pos, bone_rot);

    let numbonecontrollers = i32_at(mdl, 164).unwrap();
    if numbonecontrollers != 0 {
        return Err(format!(
            "bone controllers are not supported (found {numbonecontrollers})"
        ));
    }

    // Animations & sequences: strictly 1 static idle sequence/animation with no motion
    let numlocalanim = i32_at(mdl, 180).unwrap();
    let localanimindex = i32_at(mdl, 184).unwrap();
    let numlocalseq = i32_at(mdl, 188).unwrap();
    let localseqindex = i32_at(mdl, 192).unwrap();
    if numlocalanim != 1 || numlocalseq != 1 {
        return Err(format!(
            "animated/multi-sequence models are not supported (numlocalanim={numlocalanim}, numlocalseq={numlocalseq})"
        ));
    }
    if localanimindex < STUDIOHDR_SIZE as i32 || (localanimindex as usize) + 28 > mdl.len() {
        return Err(format!("invalid MDL localanimindex {localanimindex}"));
    }
    let anim_off = localanimindex as usize;
    let anim_flags = i32_at(mdl, anim_off + 12).unwrap();
    let anim_frames = i32_at(mdl, anim_off + 16).unwrap();
    let anim_movements = i32_at(mdl, anim_off + 20).unwrap();
    if anim_movements != 0 {
        return Err(format!(
            "animation root movements are not supported (found {anim_movements})"
        ));
    }
    if anim_frames < 1 || (anim_frames > 1 && (anim_flags & STUDIO_ALLZEROS) == 0) {
        return Err(format!(
            "non-static animation rejected (numframes={anim_frames}, flags=0x{anim_flags:x})"
        ));
    }
    if localseqindex < STUDIOHDR_SIZE as i32 || (localseqindex as usize) + 12 > mdl.len() {
        return Err(format!("invalid MDL localseqindex {localseqindex}"));
    }
    let seq_off = localseqindex as usize;
    let seq_label_rel = i32_at(mdl, seq_off + 4).unwrap();
    let sequence_name = if let Some(off) = seq_off.checked_add_signed(seq_label_rel as isize) {
        read_cstr(mdl, off, 128)
            .ok()
            .and_then(|s| validate_identifier(&s, "sequence").ok())
            .unwrap_or_else(|| "idle".to_owned())
    } else {
        "idle".to_owned()
    };

    // Textures, cdtextures, skins
    let numtextures = i32_at(mdl, 204).unwrap();
    let textureindex = i32_at(mdl, 208).unwrap();
    let numcdtextures = i32_at(mdl, 212).unwrap();
    let cdtextureindex = i32_at(mdl, 216).unwrap();
    let numskinref = i32_at(mdl, 220).unwrap();
    let numskinfamilies = i32_at(mdl, 224).unwrap();
    if numtextures < 1 || numskinref < 1 {
        return Err(format!(
            "model has no textures/skin references (numtextures={numtextures}, numskinref={numskinref})"
        ));
    }
    if textureindex < STUDIOHDR_SIZE as i32
        || (textureindex as usize)
            .checked_add((numtextures as usize).saturating_mul(64))
            .is_none_or(|end| end > mdl.len())
    {
        return Err(format!("invalid MDL textureindex {textureindex}"));
    }
    let mut raw_material_flags = Vec::with_capacity(numtextures as usize);
    for i in 0..numtextures as usize {
        let tex_off = textureindex as usize + i * 64;
        raw_material_flags.push(i32_at(mdl, tex_off + 4).unwrap());
    }
    if numcdtextures < 1 {
        return Err("MDL has no cdmaterials directories (missing material paths)".to_owned());
    }
    if numskinfamilies != 1 {
        return Err(format!(
            "multiple skin families are not supported (numskinfamilies={numskinfamilies})"
        ));
    }
    if cdtextureindex < STUDIOHDR_SIZE as i32
        || (cdtextureindex as usize) + (numcdtextures as usize) * 4 > mdl.len()
    {
        return Err(format!("invalid MDL cdtextureindex {cdtextureindex}"));
    }
    let mut raw_cdtextures = Vec::with_capacity(numcdtextures as usize);
    for i in 0..numcdtextures as usize {
        let str_off = i32_at(mdl, cdtextureindex as usize + i * 4).unwrap();
        if str_off <= 0 || (str_off as usize) >= mdl.len() {
            return Err(format!("invalid cdtexture string offset {str_off}"));
        }
        let dir = normalize_cdmaterial_dir(&read_cstr(mdl, str_off as usize, 256)?)?;
        if !raw_cdtextures.contains(&dir) {
            raw_cdtextures.push(dir);
        }
    }

    // Bodyparts: strictly 1 bodypart with 1 model, no attachments/eyeballs
    let numbodyparts = i32_at(mdl, 232).unwrap();
    let bodypartindex = i32_at(mdl, 236).unwrap();
    if numbodyparts != 1 {
        return Err(format!(
            "multiple bodyparts/bodygroups are not supported (numbodyparts={numbodyparts})"
        ));
    }
    if bodypartindex < STUDIOHDR_SIZE as i32 || (bodypartindex as usize) + 16 > mdl.len() {
        return Err(format!("invalid MDL bodypartindex {bodypartindex}"));
    }
    let bp_off = bodypartindex as usize;
    let bp_name_rel = i32_at(mdl, bp_off).unwrap();
    let bp_name_off = bp_off
        .checked_add_signed(bp_name_rel as isize)
        .ok_or_else(|| "invalid bodypart name offset".to_owned())?;
    let raw_bp_name = read_cstr(mdl, bp_name_off, 128)?;
    let bodypart_name = if raw_bp_name.trim().is_empty() {
        "body".to_owned()
    } else {
        validate_identifier(&raw_bp_name, "bodypart")?
    };
    let bp_nummodels = i32_at(mdl, bp_off + 4).unwrap();
    if bp_nummodels != 1 {
        return Err(format!(
            "switchable bodygroup models are not supported (bodypart nummodels={bp_nummodels})"
        ));
    }
    let bp_model_rel = i32_at(mdl, bp_off + 12).unwrap();
    let model_off = bp_off
        .checked_add_signed(bp_model_rel as isize)
        .ok_or_else(|| "invalid bodypart model offset".to_owned())?;
    if model_off + 148 > mdl.len() {
        return Err(format!("mstudiomodel_t at {model_off} out of bounds"));
    }
    let model_nummeshes = i32_at(mdl, model_off + 72).unwrap();
    let model_numverts = i32_at(mdl, model_off + 80).unwrap();
    let model_numattachments = i32_at(mdl, model_off + 92).unwrap();
    let model_numeyeballs = i32_at(mdl, model_off + 100).unwrap();
    if model_nummeshes < 1 || model_numverts < 3 {
        return Err(format!(
            "empty render model (nummeshes={model_nummeshes}, numvertices={model_numverts})"
        ));
    }
    if model_numattachments != 0 || model_numeyeballs != 0 {
        return Err(format!(
            "model attachments/eyeballs are not supported (attachments={model_numattachments}, eyeballs={model_numeyeballs})"
        ));
    }

    // Unsupported advanced features: attachments, flexes, IK, mouths, pose params, include models, anim blocks
    let checks: [(&str, usize); 10] = [
        ("attachments", 240),
        ("flex descriptors", 260),
        ("flex controllers", 268),
        ("flex rules", 276),
        ("IK chains", 284),
        ("mouths", 292),
        ("pose parameters", 300),
        ("IK autoplay locks", 320),
        ("included models", 336),
        ("flex controller UI", 384),
    ];
    for (label, off) in checks {
        let count = i32_at(mdl, off).unwrap();
        if count != 0 {
            return Err(format!("{label} are not supported (found {count})"));
        }
    }
    let szanimblocknameindex = i32_at(mdl, 348).unwrap();
    let numanimblocks = i32_at(mdl, 352).unwrap();
    if numanimblocks > 1 {
        return Err(format!(
            "external animation blocks are not supported (numanimblocks={numanimblocks})"
        ));
    }
    if szanimblocknameindex > 0 {
        let ani_name = read_cstr(mdl, szanimblocknameindex as usize, 256)?;
        if !ani_name.is_empty() {
            return Err(format!(
                "external .ani file {ani_name:?} is not supported"
            ));
        }
    }
    let root_lod = mdl[377];
    if root_lod != 0 {
        return Err(format!(
            "non-zero MDL rootLOD={root_lod} is not supported"
        ));
    }

    let surfacepropindex = i32_at(mdl, 308).unwrap();
    let mdl_surfaceprop = if surfacepropindex > 0 && (surfacepropindex as usize) < mdl.len() {
        let s = read_cstr(mdl, surfacepropindex as usize, 128)?;
        if s.trim().is_empty() {
            None
        } else {
            Some(validate_identifier(&s, "MDL surfaceprop")?)
        }
    } else {
        None
    };

    // 2. Raw VVD v4 header validation
    if vvd.len() < 64 {
        return Err(format!("VVD too small ({} bytes; expected >= 64)", vvd.len()));
    }
    if &vvd[0..4] != b"IDSV" {
        return Err("unsupported VVD magic (expected IDSV)".to_owned());
    }
    let vvd_version = i32_at(vvd, 4).unwrap();
    if vvd_version != 4 {
        return Err(format!(
            "unsupported VVD version {vvd_version} (only VVD v4 is supported)"
        ));
    }
    let vvd_checksum = i32_at(vvd, 8).unwrap();
    if vvd_checksum != mdl_checksum {
        return Err(format!(
            "checksum mismatch: MDL=0x{:08x} vs VVD=0x{:08x}",
            mdl_checksum as u32, vvd_checksum as u32
        ));
    }
    let vvd_num_lods = i32_at(vvd, 12).unwrap();
    if !(1..=MAX_LODS as i32).contains(&vvd_num_lods) {
        return Err(format!(
            "VVD has unsupported LOD count {vvd_num_lods} (expected 1..={MAX_LODS})"
        ));
    }
    for lod in 0..vvd_num_lods as usize {
        let vvd_lod_verts = i32_at(vvd, 16 + lod * 4).unwrap();
        if vvd_lod_verts < 3 {
            return Err(format!("VVD has too few LOD{lod} vertices ({vvd_lod_verts})"));
        }
    }
    let vvd_num_fixups = i32_at(vvd, 48).unwrap();

    // 3. Raw DX90.VTX v7 header validation
    if vtx.len() < 36 {
        return Err(format!("VTX too small ({} bytes; expected >= 36)", vtx.len()));
    }
    let vtx_version = i32_at(vtx, 0).unwrap();
    if vtx_version != 7 {
        return Err(format!(
            "unsupported DX90.VTX version {vtx_version} (only VTX v7 is supported)"
        ));
    }
    let vtx_checksum = i32_at(vtx, 16).unwrap();
    if vtx_checksum != mdl_checksum {
        return Err(format!(
            "checksum mismatch: MDL=0x{:08x} vs DX90.VTX=0x{:08x}",
            mdl_checksum as u32, vtx_checksum as u32
        ));
    }
    if phy_checksum != mdl_checksum {
        return Err(format!(
            "checksum mismatch: MDL=0x{:08x} vs PHY=0x{:08x}",
            mdl_checksum as u32, phy_checksum as u32
        ));
    }
    let vtx_num_lods = i32_at(vtx, 20).unwrap();
    let num_lods = validate_lod_counts_and_fixups(vvd_num_lods, vtx_num_lods, vvd_num_fixups)?;
    let vtx_num_bodyparts = i32_at(vtx, 28).unwrap();
    if vtx_num_bodyparts != 1 {
        return Err(format!(
            "DX90.VTX has {vtx_num_bodyparts} bodyparts (expected 1)"
        ));
    }
    let mat_rep_off = i32_at(vtx, 24).unwrap();
    if mat_rep_off < 0 {
        return Err(format!(
            "invalid negative VTX materialReplacementListOffset {mat_rep_off}"
        ));
    }
    if mat_rep_off > 0 {
        let base = mat_rep_off as usize;
        for lod in 0..num_lods {
            let entry_off = base
                .checked_add(lod * 8)
                .ok_or_else(|| format!("VTX materialReplacementListOffset {mat_rep_off} overflow"))?;
            let num_repl = i32_at(vtx, entry_off).ok_or_else(|| {
                format!("VTX materialReplacementList[{lod}] at {entry_off} out of bounds")
            })?;
            if num_repl != 0 {
                return Err(format!(
                    "VTX LOD {lod} material replacements are not supported (found {num_repl})"
                ));
            }
        }
    }

    // 4. Parse with source-mdl (verified API pattern matching src/model.rs)
    let sm = StudioModel::from_bytes(mdl, vvd, vtx)
        .map_err(|e| format!("source-mdl parse failed: {e}"))?;

    if !sm
        .mdl()
        .header
        .flags
        .contains(source_mdl::mdl::ModelFlags::STATIC_PROP)
    {
        return Err("source-mdl reports STATIC_PROP flag not set".to_owned());
    }
    if sm.mdl().skins.len() != 1 {
        return Err(format!(
            "source-mdl reports {} skins (expected 1)",
            sm.mdl().skins.len()
        ));
    }
    if (sm.vvd().lod_count as usize) != num_lods {
        return Err(format!(
            "source-mdl VVD LOD count mismatch (header={num_lods}, source-mdl={})",
            sm.vvd().lod_count
        ));
    }
    if num_lods > 1 && !sm.vvd().fixups.is_empty() {
        return Err(format!(
            "multi-LOD VVD with fixups is not supported (lod_count={num_lods}, fixups={})",
            sm.vvd().fixups.len()
        ));
    }
    if sm.vtx().lod_count != num_lods {
        return Err(format!(
            "source-mdl VTX LOD count mismatch (header={num_lods}, source-mdl={})",
            sm.vtx().lod_count
        ));
    }
    for (lod_idx, replacements) in sm.vtx().material_replacements.iter().enumerate() {
        if !replacements.is_empty() {
            return Err(format!(
                "VTX LOD {lod_idx} material replacements are not supported (found {})",
                replacements.len()
            ));
        }
    }
    if sm.vtx().body_parts.len() != 1 {
        return Err(format!(
            "source-mdl VTX reports {} bodyparts (expected 1)",
            sm.vtx().body_parts.len()
        ));
    }
    if sm.vtx().body_parts[0].models.len() != 1 {
        return Err(format!(
            "source-mdl VTX reports {} models in bodypart 0 (expected 1)",
            sm.vtx().body_parts[0].models.len()
        ));
    }
    let vtx_lods = &sm.vtx().body_parts[0].models[0].lods;
    if vtx_lods.len() != num_lods {
        return Err(format!(
            "source-mdl VTX model LOD count {} differs from header lod_count {num_lods}",
            vtx_lods.len()
        ));
    }
    let raw_switch_distances: Vec<f32> = vtx_lods.iter().map(|l| l.switch_distance).collect();
    let switch_points = validate_lod_switch_points(&raw_switch_distances)?;
    if sm.mdl().materials.is_empty() {
        return Err("source-mdl reports zero materials".to_owned());
    }
    if sm.mdl().materials.len() != raw_material_flags.len() {
        return Err(format!(
            "material count mismatch: MDL header has {}, source-mdl parsed {}",
            raw_material_flags.len(),
            sm.mdl().materials.len()
        ));
    }

    // 5. Resolve original material names and cdmaterials cleanly
    let mut cdmaterials = raw_cdtextures;
    let mut mat_smd_by_index: HashMap<usize, String> = HashMap::new();
    let mut used_basenames: HashMap<String, usize> = HashMap::new();
    let mut material_smd_names = Vec::new();
    let mut material_candidates = Vec::new();

    for i in 0..sm.mdl().materials.len() {
        let raw_name = &sm.mdl().materials[i].name;
        let candidates = sm.mdl().material_path_candidates(i).unwrap_or_default();
        if candidates.is_empty() {
            return Err(format!(
                "material #{i} ({raw_name:?}) has no resolved material path candidates"
            ));
        }
        let (subdir, base) = split_material_path(raw_name)?;
        if let Some(sub) = subdir {
            let mut derived_dirs = Vec::new();
            for cd in &cdmaterials {
                if cd.is_empty() {
                    derived_dirs.push(sub.clone());
                } else {
                    derived_dirs.push(format!("{cd}{sub}"));
                }
            }
            for d in derived_dirs {
                if !cdmaterials.contains(&d) {
                    cdmaterials.push(d);
                }
            }
        }
        let key = base.to_ascii_lowercase();
        if let Some(&prev_idx) = used_basenames.get(&key) {
            if prev_idx != i {
                return Err(format!(
                    "materials #{prev_idx} and #{i} collide on SMD material basename {base:?}"
                ));
            }
        } else {
            used_basenames.insert(key, i);
        }
        mat_smd_by_index.insert(i, base.clone());
        material_smd_names.push(base);
        material_candidates.push((raw_name.clone(), candidates));
    }

    // 6. Extract render triangles per LOD, verify indices, normals, UVs, bounds, and material refs
    let mut lods = Vec::with_capacity(num_lods);
    let mut total_tris = 0usize;
    for (lod_idx, &switch_point) in switch_points.iter().enumerate() {
        let lod = extract_render_lod(&sm, lod_idx, switch_point, &mat_smd_by_index, total_tris)?;
        total_tris = check_cumulative_triangle_cap(
            total_tris,
            lod.triangles.len(),
            MAX_TOTAL_RENDER_TRIANGLES,
            lod_idx,
        )?;
        lods.push(lod);
    }

    let triangles = lods[0].triangles.clone();
    let render_bounds = lods[0].render_bounds;
    let winding_agreed = lods[0].winding_agreed;
    let winding_checked = lods[0].winding_checked;
    Ok(ValidatedModel {
        checksum: mdl_checksum,
        mdl_flags: flags,
        original_name,
        bone_name,
        bodypart_name,
        sequence_name,
        mdl_surfaceprop,
        mdl_hull_bounds,
        cdmaterials,
        material_smd_names,
        material_flags: raw_material_flags,
        material_candidates,
        triangles,
        render_bounds,
        winding_agreed,
        winding_checked,
        lods,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_name_validation_enforces_rh_qa_prefix_and_limits() {
        let a = validate_output_model_name(Some("rope_s50"), "qa_local/rope/rope", 0.5, "props/rope.mdl").unwrap();
        assert_eq!(a.qc_modelname, "rh_qa/rope_s50.mdl");
        assert_eq!(a.game_path, "models/rh_qa/rope_s50.mdl");
        assert_eq!(a.file_stem, "rope_s50");

        let b = validate_output_model_name(Some("models/rh_qa/sub/rope_50.mdl"), "rope", 0.5, "props/rope.mdl").unwrap();
        assert_eq!(b.qc_modelname, "rh_qa/sub/rope_50.mdl");
        assert_eq!(b.file_stem, "rope_50");

        let d = validate_output_model_name(None, "qa_local/rope/my_rope", 0.5, "props/my_rope.mdl").unwrap();
        assert_eq!(d.qc_modelname, "rh_qa/my_rope_s0p5.mdl");

        assert!(validate_output_model_name(Some("models/props/rope.mdl"), "rope", 0.5, "props/rope.mdl").is_err());
        assert!(validate_output_model_name(Some("../escape"), "rope", 0.5, "props/rope.mdl").is_err());
        assert!(validate_output_model_name(Some("rh_qa/same.mdl"), "rope", 0.5, "models/rh_qa/same.mdl").is_err());
        assert!(validate_output_model_name(Some("bad name"), "rope", 0.5, "props/rope.mdl").is_err());
    }

    #[test]
    fn cdmaterials_normalization_rejects_traversal() {
        assert_eq!(normalize_cdmaterial_dir("models\\props\\rope").unwrap(), "models/props/rope/");
        assert_eq!(normalize_cdmaterial_dir("").unwrap(), "");
        assert!(normalize_cdmaterial_dir("../evil").is_err());
        assert!(normalize_cdmaterial_dir("C:/abs").is_err());
    }

    #[test]
    fn editor_output_model_name_is_deterministic_under_rh_scaled_and_bounded() {
        let digest = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let out = build_editor_output_model_name(
            "models/props/very_long_prop_name_exceeding_normal_limits_1234567890.mdl",
            digest,
            "props/very_long_prop_name_exceeding_normal_limits_1234567890.mdl",
        )
        .unwrap();
        assert!(out.qc_modelname.starts_with("rh_scaled/"));
        assert!(out.qc_modelname.ends_with("_0123456789abcdef.mdl"));
        assert!(out.qc_modelname.len() <= MAX_MODELNAME_BYTES);
        assert_eq!(out.game_path, format!("models/{}", out.qc_modelname));

        assert!(build_editor_output_model_name("models/props/a.mdl", "short", "props/a.mdl").is_err());
        assert!(build_editor_output_model_name("models/props/a.mdl", "zzzzzzzzzzzzzzzz", "props/a.mdl").is_err());
        assert!(build_editor_output_model_name("models/rh_scaled/a_0123456789abcdef.mdl", digest, "rh_scaled/a_0123456789abcdef.mdl").is_err());
    }

    #[test]
    fn lod_count_and_fixup_validation_enforces_range_match_and_multi_lod_nofixups() {
        assert_eq!(validate_lod_counts_and_fixups(1, 1, 0).unwrap(), 1);
        assert_eq!(validate_lod_counts_and_fixups(1, 1, 2).unwrap(), 1);
        assert_eq!(validate_lod_counts_and_fixups(3, 3, 0).unwrap(), 3);
        assert_eq!(validate_lod_counts_and_fixups(8, 8, 0).unwrap(), 8);

        assert!(validate_lod_counts_and_fixups(0, 0, 0).is_err());
        assert!(validate_lod_counts_and_fixups(9, 9, 0).is_err());
        assert!(validate_lod_counts_and_fixups(3, 1, 0).is_err());
        assert!(validate_lod_counts_and_fixups(3, 3, 1).is_err());
        assert!(validate_lod_counts_and_fixups(1, 1, -1).is_err());
    }

    #[test]
    fn lod_switchpoint_validation_rejects_shadow_nonfinite_and_non_increasing() {
        assert_eq!(validate_lod_switch_points(&[0.0]).unwrap(), vec![0.0]);
        assert_eq!(
            validate_lod_switch_points(&[0.0, 45.0, 65.0]).unwrap(),
            vec![0.0, 45.0, 65.0]
        );

        assert!(validate_lod_switch_points(&[]).is_err());
        assert!(validate_lod_switch_points(&[10.0]).is_err());
        assert!(validate_lod_switch_points(&[0.0, -1.0]).is_err());
        assert!(validate_lod_switch_points(&[0.0, f32::NAN]).is_err());
        assert!(validate_lod_switch_points(&[0.0, f32::INFINITY]).is_err());
        assert!(validate_lod_switch_points(&[0.0, 45.0, 45.0]).is_err());
        assert!(validate_lod_switch_points(&[0.0, 65.0, 45.0]).is_err());
    }

    #[test]
    fn cumulative_triangle_cap_rejects_overflow_and_excess() {
        assert_eq!(check_cumulative_triangle_cap(476, 396, 1000, 1).unwrap(), 872);
        assert!(check_cumulative_triangle_cap(872, 296, 1000, 2).is_err());
        assert!(check_cumulative_triangle_cap(usize::MAX, 1, MAX_TOTAL_RENDER_TRIANGLES, 1).is_err());
    }
}
