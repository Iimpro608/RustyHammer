use std::collections::{HashMap, HashSet};

use crate::phy::{ConvexHull, ValidatedPhy};
use crate::validate::{Aabb, RenderLod, ValidatedModel, normalize_model_cmp};
use crate::{CompiledModelBytes, PreparedVariantSource, SourceModelBytes, validate_source_bytes};

fn dot3(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn dist3(a: [f64; 3], b: [f64; 3]) -> f64 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    (dx * dx + dy * dy + dz * dz).sqrt()
}

fn aabb_close(actual: Aabb, expected: Aabb, tol: f64) -> bool {
    (0..3).all(|k| {
        (actual.min[k] - expected.min[k]).abs() <= tol
            && (actual.max[k] - expected.max[k]).abs() <= tol
    })
}

fn max_bipartite_matching(adj: &[Vec<usize>], right_len: usize) -> usize {
    fn dfs(
        u: usize,
        adj: &[Vec<usize>],
        visited: &mut [bool],
        matched_right: &mut [Option<usize>],
    ) -> bool {
        for &v in &adj[u] {
            if visited[v] {
                continue;
            }
            visited[v] = true;
            if let Some(prev) = matched_right[v] {
                if !dfs(prev, adj, visited, matched_right) {
                    continue;
                }
            }
            matched_right[v] = Some(u);
            return true;
        }
        false
    }

    let mut matched_right = vec![None; right_len];
    let mut matched = 0usize;
    for u in 0..adj.len() {
        let mut visited = vec![false; right_len];
        if dfs(u, adj, &mut visited, &mut matched_right) {
            matched += 1;
        }
    }
    matched
}

fn hull_matches(src: &ConvexHull, out: &ConvexHull, scale: f64, pos_tol: f64) -> bool {
    if src.verts.len() != out.verts.len() {
        return false;
    }
    let expected_bounds = src.bounds.scaled(scale);
    if !aabb_close(out.bounds, expected_bounds, pos_tol) {
        return false;
    }
    let expected_vol = src.volume * scale * scale * scale;
    let vol_tol = (expected_vol * 0.01).max(1e-3);
    if (out.volume - expected_vol).abs() > vol_tol {
        return false;
    }

    let n = src.verts.len();
    let mut adj: Vec<Vec<usize>> = Vec::with_capacity(n);
    for p in &src.verts {
        let ep = [p[0] * scale, p[1] * scale, p[2] * scale];
        let mut edges = Vec::new();
        for (j, op) in out.verts.iter().enumerate() {
            if dist3(ep, *op) <= pos_tol {
                edges.push(j);
            }
        }
        if edges.is_empty() {
            return false;
        }
        adj.push(edges);
    }
    max_bipartite_matching(&adj, n) == n
}

fn verify_lod_geometry(
    lod_idx: usize,
    src_lod: &RenderLod,
    out_lod: &RenderLod,
    scale: f64,
) -> Result<(), String> {
    if src_lod.lod_index != lod_idx || out_lod.lod_index != lod_idx {
        return Err(format!(
            "LOD index metadata mismatch at position {lod_idx} (src={}, out={})",
            src_lod.lod_index, out_lod.lod_index
        ));
    }
    if lod_idx == 0 {
        if out_lod.switch_point != 0.0 || src_lod.switch_point != 0.0 {
            return Err(format!(
                "LOD 0 switchPoint mismatch (src={}, out={})",
                src_lod.switch_point, out_lod.switch_point
            ));
        }
    } else {
        let sp_tol = (src_lod.switch_point.abs() * 1e-5).max(1e-4);
        if !out_lod.switch_point.is_finite()
            || out_lod.switch_point <= 0.0
            || (out_lod.switch_point - src_lod.switch_point).abs() > sp_tol
        {
            return Err(format!(
                "compiled LOD {lod_idx} switchPoint {} differs from source {}",
                out_lod.switch_point, src_lod.switch_point
            ));
        }
    }

    if out_lod.triangles.len() != src_lod.triangles.len() {
        return Err(format!(
            "compiled LOD {lod_idx} render triangle count {} differs from source {}",
            out_lod.triangles.len(),
            src_lod.triangles.len()
        ));
    }
    let expected_render_bounds = src_lod.render_bounds.scaled(scale);
    let pos_tol = (expected_render_bounds.max_extent() * 1e-4).max(2e-3);
    let uv_tol = 2e-3;
    let nrm_min_dot = 0.998;

    if !aabb_close(out_lod.render_bounds, expected_render_bounds, pos_tol) {
        return Err(format!(
            "compiled LOD {lod_idx} render mesh bounds do not match expected scaled bounds"
        ));
    }

    let cell = (pos_tol * 4.0).max(0.05);
    let tri_cell = |p0: [f64; 3], p1: [f64; 3], p2: [f64; 3]| -> (i64, i64, i64) {
        let cx = ((p0[0] + p1[0] + p2[0]) / (3.0 * cell)).floor() as i64;
        let cy = ((p0[1] + p1[1] + p2[1]) / (3.0 * cell)).floor() as i64;
        let cz = ((p0[2] + p1[2] + p2[2]) / (3.0 * cell)).floor() as i64;
        (cx, cy, cz)
    };

    let mut grid: HashMap<(String, i64, i64, i64), Vec<usize>> =
        HashMap::with_capacity(out_lod.triangles.len());
    for (oi, ot) in out_lod.triangles.iter().enumerate() {
        let c = tri_cell(ot.verts[0].pos, ot.verts[1].pos, ot.verts[2].pos);
        grid.entry((ot.material_smd_name.to_ascii_lowercase(), c.0, c.1, c.2))
            .or_default()
            .push(oi);
    }

    let mut used = vec![false; out_lod.triangles.len()];
    for (ti, st) in src_lod.triangles.iter().enumerate() {
        let exp_pos = [
            [
                st.verts[0].pos[0] * scale,
                st.verts[0].pos[1] * scale,
                st.verts[0].pos[2] * scale,
            ],
            [
                st.verts[1].pos[0] * scale,
                st.verts[1].pos[1] * scale,
                st.verts[1].pos[2] * scale,
            ],
            [
                st.verts[2].pos[0] * scale,
                st.verts[2].pos[1] * scale,
                st.verts[2].pos[2] * scale,
            ],
        ];
        let mat_key = st.material_smd_name.to_ascii_lowercase();
        let (cx, cy, cz) = tri_cell(exp_pos[0], exp_pos[1], exp_pos[2]);

        let mut best: Option<(usize, f64)> = None;
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    let Some(bucket) = grid.get(&(mat_key.clone(), cx + dx, cy + dy, cz + dz))
                    else {
                        continue;
                    };
                    for &oi in bucket {
                        if used[oi] {
                            continue;
                        }
                        let ot = &out_lod.triangles[oi];
                        // Only cyclic rotations (0,1,2), (1,2,0), (2,0,1) preserve winding.
                        for rot in 0..3 {
                            let mut ok = true;
                            let mut max_err = 0.0_f64;
                            for k in 0..3 {
                                let ov = &ot.verts[(k + rot) % 3];
                                let sv = &st.verts[k];
                                for a in 0..3 {
                                    let e = (ov.pos[a] - exp_pos[k][a]).abs();
                                    if e > pos_tol {
                                        ok = false;
                                        break;
                                    }
                                    if e > max_err {
                                        max_err = e;
                                    }
                                }
                                if !ok {
                                    break;
                                }
                                if dot3(ov.nrm, sv.nrm) < nrm_min_dot {
                                    ok = false;
                                    break;
                                }
                                if (ov.uv[0] - sv.uv[0]).abs() > uv_tol
                                    || (ov.uv[1] - sv.uv[1]).abs() > uv_tol
                                {
                                    ok = false;
                                    break;
                                }
                            }
                            if ok && best.is_none_or(|(_, e)| max_err < e) {
                                best = Some((oi, max_err));
                            }
                        }
                    }
                }
            }
        }
        let Some((matched_oi, _)) = best else {
            return Err(format!(
                "LOD {lod_idx} render triangle #{ti} (material {:?}) did not match compiled scaled geometry",
                st.material_smd_name
            ));
        };
        used[matched_oi] = true;
    }

    Ok(())
}

/// Pure structural and geometric verification of compiled output against the expected scaled source.
pub fn verify_validated_pair(
    src_model: &ValidatedModel,
    src_phy: &ValidatedPhy,
    expected_qc_modelname: &str,
    scale: f64,
    out_model: &ValidatedModel,
    out_phy: &ValidatedPhy,
) -> Result<(), String> {
    // 1. Output model name & header flags
    let got_name = normalize_model_cmp(&out_model.original_name);
    let want_name = normalize_model_cmp(expected_qc_modelname);
    if got_name != want_name {
        return Err(format!(
            "compiled MDL internal name {:?} does not match expected {:?}",
            out_model.original_name, expected_qc_modelname
        ));
    }
    if out_model.mdl_flags != src_model.mdl_flags {
        return Err(format!(
            "compiled MDL header flags 0x{:x} differ from source 0x{:x}",
            out_model.mdl_flags, src_model.mdl_flags
        ));
    }
    if out_model.empty_explicit_hitbox_set != src_model.empty_explicit_hitbox_set {
        return Err(format!(
            "compiled MDL empty hitbox set {:?} differs from source {:?}",
            out_model.empty_explicit_hitbox_set, src_model.empty_explicit_hitbox_set
        ));
    }

    // 2. Surfaceprop agreement
    if !out_phy.surfaceprop.eq_ignore_ascii_case(&src_phy.surfaceprop) {
        return Err(format!(
            "compiled PHY surfaceprop {:?} differs from source {:?}",
            out_phy.surfaceprop, src_phy.surfaceprop
        ));
    }
    if let Some(ref src_sp) = src_model.mdl_surfaceprop {
        if out_model
            .mdl_surfaceprop
            .as_deref()
            .is_none_or(|o| !o.eq_ignore_ascii_case(src_sp))
        {
            return Err(format!(
                "compiled MDL surfaceprop {:?} differs from source {:?}",
                out_model.mdl_surfaceprop, src_model.mdl_surfaceprop
            ));
        }
    }

    // 3. Material directory entries (exact count and order) and material basenames + flags
    if out_model.cdmaterials.len() != src_model.cdmaterials.len()
        || !out_model
            .cdmaterials
            .iter()
            .zip(&src_model.cdmaterials)
            .all(|(o, s)| o.eq_ignore_ascii_case(s))
    {
        return Err(format!(
            "compiled cdmaterials {:?} differ from source {:?}",
            out_model.cdmaterials, src_model.cdmaterials
        ));
    }

    if src_model.material_smd_names.is_empty()
        || src_model.material_smd_names.len() != src_model.material_flags.len()
    {
        return Err("source model has invalid or empty material metadata".to_owned());
    }
    if out_model.material_smd_names.is_empty()
        || out_model.material_smd_names.len() != out_model.material_flags.len()
        || out_model.material_smd_names.len() > src_model.material_smd_names.len()
    {
        return Err(format!(
            "compiled material count {} is incompatible with source count {}",
            out_model.material_smd_names.len(),
            src_model.material_smd_names.len()
        ));
    }
    let mut src_mats: HashMap<String, i32> =
        HashMap::with_capacity(src_model.material_smd_names.len());
    for (n, &f) in src_model
        .material_smd_names
        .iter()
        .zip(&src_model.material_flags)
    {
        let key = n.to_ascii_lowercase();
        if key.is_empty() || src_mats.insert(key, f).is_some() {
            return Err(format!(
                "source model contains empty or duplicate material name {n:?}"
            ));
        }
    }
    let mut out_mats: HashMap<String, i32> =
        HashMap::with_capacity(out_model.material_smd_names.len());
    for (n, &f) in out_model
        .material_smd_names
        .iter()
        .zip(&out_model.material_flags)
    {
        let key = n.to_ascii_lowercase();
        if key.is_empty() || out_mats.insert(key, f).is_some() {
            return Err(format!(
                "compiled model contains empty or duplicate material name {n:?}"
            ));
        }
    }
    for (name, &out_flags) in &out_mats {
        match src_mats.get(name) {
            Some(&src_flags) if src_flags == out_flags => {}
            Some(&src_flags) => {
                return Err(format!(
                    "compiled material {name:?} flags 0x{out_flags:x} differ from source 0x{src_flags:x}"
                ));
            }
            None => {
                return Err(format!(
                    "compiled model contains unexpected material {name:?} not declared in source"
                ));
            }
        }
    }
    if src_model.lods.is_empty() {
        return Err("source model has no LODs".to_owned());
    }
    let mut used_src_mats: HashSet<String> = HashSet::new();
    for lod in &src_model.lods {
        for tri in &lod.triangles {
            let key = tri.material_smd_name.to_ascii_lowercase();
            if !src_mats.contains_key(&key) {
                return Err(format!(
                    "source LOD {} triangle references undeclared material {:?}",
                    lod.lod_index, tri.material_smd_name
                ));
            }
            used_src_mats.insert(key);
        }
    }
    if used_src_mats.is_empty() {
        return Err("source model LODs reference no materials".to_owned());
    }
    for name in &used_src_mats {
        if !out_mats.contains_key(name) {
            return Err(format!(
                "compiled model dropped used source material {name:?}"
            ));
        }
    }

    // 4. Render meshes across EVERY LOD: exact LOD count, switchpoints, triangle counts, bounds,
    //    and 1-to-1 triangle comparison (positions, materials, normals, UVs, and cyclic-only winding).
    if src_model.lods.is_empty() || out_model.lods.len() != src_model.lods.len() {
        return Err(format!(
            "compiled LOD count {} differs from source {}",
            out_model.lods.len(),
            src_model.lods.len()
        ));
    }
    for (lod_idx, (src_lod, out_lod)) in src_model.lods.iter().zip(&out_model.lods).enumerate() {
        verify_lod_geometry(lod_idx, src_lod, out_lod, scale)?;
    }

    // 5. PHY convex pieces: exact piece count, overall bounds, and bijective per-piece point-set matching.
    if out_phy.hulls.len() != src_phy.hulls.len() {
        return Err(format!(
            "compiled PHY convex piece count {} differs from source {} (possible single-hull fallback)",
            out_phy.hulls.len(),
            src_phy.hulls.len()
        ));
    }
    let expected_phy_bounds = src_phy.bounds.scaled(scale);
    let phy_tol = (expected_phy_bounds.max_extent() * 5e-4).max(2e-2);
    if !aabb_close(out_phy.bounds, expected_phy_bounds, phy_tol) {
        return Err("compiled PHY overall bounds do not match expected scaled bounds".to_owned());
    }

    let n_hulls = src_phy.hulls.len();
    let mut hull_adj: Vec<Vec<usize>> = Vec::with_capacity(n_hulls);
    for (hi, sh) in src_phy.hulls.iter().enumerate() {
        let mut candidates = Vec::new();
        for (hj, oh) in out_phy.hulls.iter().enumerate() {
            if hull_matches(sh, oh, scale, phy_tol) {
                candidates.push(hj);
            }
        }
        if candidates.is_empty() {
            return Err(format!(
                "compiled PHY lacks a convex piece matching source hull #{hi} point set"
            ));
        }
        hull_adj.push(candidates);
    }
    if max_bipartite_matching(&hull_adj, n_hulls) != n_hulls {
        return Err("compiled PHY convex hull point sets do not form a 1-to-1 match with source hulls".to_owned());
    }

    Ok(())
}

/// Validates all four compiled companion files against the prepared scaled variant specification.
pub fn verify_compiled_variant(
    prepared: &PreparedVariantSource,
    compiled: &CompiledModelBytes<'_>,
) -> Result<(), String> {
    let (out_model, out_phy) = validate_source_bytes(&SourceModelBytes {
        mdl: compiled.mdl,
        vvd: compiled.vvd,
        dx90_vtx: compiled.dx90_vtx,
        phy: compiled.phy,
    })
    .map_err(|e| format!("compiled companions failed strict validation: {e}"))?;

    verify_validated_pair(
        &prepared.source_model,
        &prepared.source_phy,
        &prepared.out_name.qc_modelname,
        prepared.scale,
        &out_model,
        &out_phy,
    )
}

fn parse_double_quoted(s: &str) -> Option<(&str, &str)> {
    let inner_and_rest = s.strip_prefix('"')?;
    let end = inner_and_rest.find('"')?;
    let inner = &inner_and_rest[..end];
    let rest = &inner_and_rest[end + 1..];
    Some((inner, rest))
}

fn is_expected_material_token(token: &str, expected_material_basenames: &[String]) -> bool {
    if token.is_empty()
        || token.chars().any(char::is_whitespace)
        || token.contains(['"', '\''])
    {
        return false;
    }
    let norm = token.replace('\\', "/");
    let norm = norm.trim_start_matches("materials/");
    let norm = norm.strip_suffix(".vmt").unwrap_or(norm);
    let base = norm.rsplit('/').next().unwrap_or(norm);
    if base.is_empty() {
        return false;
    }
    expected_material_basenames.iter().any(|m| {
        m.eq_ignore_ascii_case(base)
            && (norm.eq_ignore_ascii_case(base)
                || norm.ends_with(&format!("/{}", m.to_ascii_lowercase())))
    })
}

fn normalize_qc_model_path(raw: &str) -> String {
    raw.replace('\\', "/").to_ascii_lowercase()
}

fn is_expected_qc_model_path(token: &str, expected_qc_modelname: &str) -> bool {
    if token.is_empty() || token.chars().any(char::is_whitespace) {
        return false;
    }
    let expected = normalize_qc_model_path(expected_qc_modelname);
    if expected.is_empty() || expected.chars().any(char::is_whitespace) {
        return false;
    }
    normalize_qc_model_path(token) == expected
}

/// Matches only the exact native suffix ` for model "<expected_qc_modelname>"` with no trailing
/// tokens or diagnostics; the quoted model path is compared with case and slash normalization only.
fn is_expected_for_model_suffix(after_mat: &str, expected_qc_modelname: &str) -> bool {
    if !after_mat.starts_with([' ', '\t']) {
        return false;
    }
    let rest = after_mat.trim_start_matches([' ', '\t']);
    let Some(after_for) = rest.strip_prefix("for") else {
        return false;
    };
    if !after_for.starts_with([' ', '\t']) {
        return false;
    }
    let rest = after_for.trim_start_matches([' ', '\t']);
    let Some(after_model) = rest.strip_prefix("model") else {
        return false;
    };
    if !after_model.starts_with([' ', '\t']) {
        return false;
    }
    let model_part = after_model.trim_start_matches([' ', '\t']);
    let Some((model_token, trailing)) = parse_double_quoted(model_part) else {
        return false;
    };
    if !trailing.is_empty() {
        return false;
    }
    is_expected_qc_model_path(model_token, expected_qc_modelname)
}

/// True only for StudioMDL++'s benign minimal-gameinfo material lookup note naming one of the
/// exact verified material basenames of the model, either without a suffix or with the exact
/// native `for model "<expected_qc_modelname>"` suffix.
fn is_benign_material_warning(
    line: &str,
    expected_material_basenames: &[String],
    expected_qc_modelname: &str,
) -> bool {
    let lower = line.trim().to_ascii_lowercase();
    let rest = if let Some(r) = lower.strip_prefix("warning:") {
        r.trim_start_matches([' ', '\t'])
    } else if let Some(r) = lower.strip_prefix("warning") {
        if !r.starts_with([' ', '\t']) {
            return false;
        }
        r.trim_start_matches([' ', '\t'])
    } else {
        lower.as_str()
    };
    let Some(after) = rest.strip_prefix("unable to load material") else {
        return false;
    };
    let payload = if let Some(s) = after.strip_prefix(':') {
        s.trim_start_matches([' ', '\t'])
    } else if after.starts_with([' ', '\t']) {
        let s = after.trim_start_matches([' ', '\t']);
        s.strip_prefix(':').unwrap_or(s).trim_start_matches([' ', '\t'])
    } else {
        return false;
    };
    if payload.is_empty() {
        return false;
    }

    if payload.starts_with('"') {
        let Some((mat_token, after_mat)) = parse_double_quoted(payload) else {
            return false;
        };
        if !is_expected_material_token(mat_token, expected_material_basenames) {
            return false;
        }
        if after_mat
            .trim_start_matches([' ', '\t'])
            .chars()
            .all(|c| matches!(c, '.' | ',' | ';' | '!'))
        {
            return true;
        }
        return is_expected_for_model_suffix(after_mat, expected_qc_modelname);
    }

    // Existing no-suffix format (single-quoted or unquoted exact verified material token only).
    let stripped = payload.trim_end_matches(['.', ',', ';', '!']).trim();
    let token = if let Some(inner) = stripped.strip_prefix('\'').and_then(|s| s.strip_suffix('\'')) {
        inner
    } else if stripped.contains(['"', '\'']) {
        return false;
    } else {
        stripped
    };
    is_expected_material_token(token, expected_material_basenames)
}

/// Strictly validates StudioMDL++ exit status and captured stdout/stderr lines.
/// Only benign `Unable to load material` lines for the model's exact verified material basenames
/// (with no suffix or with the exact native `for model "<expected_qc_modelname>"` suffix) are
/// tolerated; any warning, error, or physics geometry diagnostic fails.
pub fn check_studiomdl_output(
    exit_code: i32,
    lines: &[String],
    expected_material_basenames: &[String],
    expected_qc_modelname: &str,
) -> Result<(), String> {
    if exit_code != 0 {
        return Err(format!("StudioMDL++ exited with status {exit_code}"));
    }
    const FORBIDDEN: &[&str] = &[
        "warning",
        "error",
        "fatal",
        "failed",
        "unable to",
        "cannot ",
        "can't ",
        "could not",
        "couldn't",
        "not found",
        "missing ",
        "too many",
        "exceeded",
        "truncat",
        "degenerate",
        "overflow",
        "single convex",
        "non-convex",
        "nonconvex",
        "maxconvexpieces",
        "bad collision",
        "bad phys",
        "invalid ",
        "corrupt",
        "abort",
        "exception",
        "fallback",
        "falling back",
        "collapsed",
    ];
    for raw in lines {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        if is_benign_material_warning(trimmed, expected_material_basenames, expected_qc_modelname) {
            continue;
        }
        let lower = trimmed.to_ascii_lowercase();
        if FORBIDDEN.iter().any(|needle| lower.contains(needle)) {
            return Err(format!("StudioMDL++ diagnostic rejected: {trimmed}"));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::validate::{RenderTriangle, RenderVertex};

    fn make_box_hull(lo: [f64; 3], hi: [f64; 3]) -> ConvexHull {
        let verts = vec![
            [lo[0], lo[1], lo[2]],
            [hi[0], lo[1], lo[2]],
            [lo[0], hi[1], lo[2]],
            [hi[0], hi[1], lo[2]],
            [lo[0], lo[1], hi[2]],
            [hi[0], lo[1], hi[2]],
            [lo[0], hi[1], hi[2]],
            [hi[0], hi[1], hi[2]],
        ];
        let normals = vec![[0.0, 0.0, 1.0]; 8];
        let tris = vec![[0, 1, 2]];
        let vol = (hi[0] - lo[0]) * (hi[1] - lo[1]) * (hi[2] - lo[2]);
        ConvexHull {
            verts,
            normals,
            tris,
            bounds: Aabb { min: lo, max: hi },
            volume: vol,
            was_flipped: false,
        }
    }

    fn sample_pair(scale: f64) -> (ValidatedModel, ValidatedPhy, ValidatedModel, ValidatedPhy) {
        let tri = |p0: [f64; 3], p1: [f64; 3], p2: [f64; 3], mat: &str, s: f64| RenderTriangle {
            material_smd_name: mat.to_owned(),
            verts: [
                RenderVertex {
                    pos: [p0[0] * s, p0[1] * s, p0[2] * s],
                    nrm: [0.0, 0.0, 1.0],
                    uv: [0.0, 0.0],
                },
                RenderVertex {
                    pos: [p1[0] * s, p1[1] * s, p1[2] * s],
                    nrm: [0.0, 0.0, 1.0],
                    uv: [1.0, 0.0],
                },
                RenderVertex {
                    pos: [p2[0] * s, p2[1] * s, p2[2] * s],
                    nrm: [0.0, 0.0, 1.0],
                    uv: [0.5, 1.0],
                },
            ],
        };
        let src_tris = vec![
            tri([0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [0.0, 10.0, 0.0], "rope_a", 1.0),
            tri([0.0, 0.0, 20.0], [10.0, 0.0, 20.0], [0.0, 10.0, 20.0], "rope_b", 1.0),
        ];
        let src_bounds = Aabb {
            min: [0.0, 0.0, 0.0],
            max: [10.0, 10.0, 20.0],
        };
        let src_model = ValidatedModel {
            checksum: 0x1111,
            mdl_flags: 0x11,
            empty_explicit_hitbox_set: None,
            original_name: "props/rope.mdl".to_owned(),
            bone_name: "static_prop".to_owned(),
            bodypart_name: "body".to_owned(),
            sequence_name: "idle".to_owned(),
            mdl_surfaceprop: Some("default".to_owned()),
            mdl_hull_bounds: Aabb {
                min: [-10.0, -10.0, 0.0],
                max: [10.0, 10.0, 20.0],
            },
            cdmaterials: vec!["models/props/rope/".to_owned(), "models/shared/".to_owned()],
            material_smd_names: vec!["rope_a".to_owned(), "rope_b".to_owned()],
            material_flags: vec![0, 0],
            material_candidates: vec![],
            triangles: src_tris.clone(),
            render_bounds: src_bounds,
            winding_agreed: 2,
            winding_checked: 2,
            lods: vec![RenderLod {
                lod_index: 0,
                switch_point: 0.0,
                triangles: src_tris,
                render_bounds: src_bounds,
                winding_agreed: 2,
                winding_checked: 2,
            }],
        };
        let src_phy = ValidatedPhy {
            checksum: 0x1111,
            hulls: vec![
                make_box_hull([0.0, 0.0, 0.0], [10.0, 10.0, 10.0]),
                make_box_hull([0.0, 0.0, 10.0], [10.0, 10.0, 20.0]),
            ],
            bounds: Aabb {
                min: [0.0, 0.0, 0.0],
                max: [10.0, 10.0, 20.0],
            },
            surfaceprop: "default".to_owned(),
            mass: Some(10.0),
            total_triangles: 2,
        };

        // Reordered triangles, cyclically rotated vertices, reordered hulls and hull vertices
        let mut out_t0 = tri([0.0, 0.0, 20.0], [10.0, 0.0, 20.0], [0.0, 10.0, 20.0], "rope_b", scale);
        out_t0.verts.rotate_left(1);
        let out_t1 = tri([0.0, 0.0, 0.0], [10.0, 0.0, 0.0], [0.0, 10.0, 0.0], "rope_a", scale);
        let mut h0 = make_box_hull([0.0, 0.0, 10.0 * scale], [10.0 * scale, 10.0 * scale, 20.0 * scale]);
        h0.verts.reverse();
        let h1 = make_box_hull([0.0, 0.0, 0.0], [10.0 * scale, 10.0 * scale, 10.0 * scale]);

        let out_tris = vec![out_t0, out_t1];
        let out_bounds = src_model.render_bounds.scaled(scale);
        let out_model = ValidatedModel {
            checksum: 0x2222,
            mdl_flags: 0x11,
            empty_explicit_hitbox_set: None,
            original_name: "rh_scaled/rope_0123456789abcdef.mdl".to_owned(),
            bone_name: "static_prop".to_owned(),
            bodypart_name: "body".to_owned(),
            sequence_name: "idle".to_owned(),
            mdl_surfaceprop: Some("default".to_owned()),
            mdl_hull_bounds: src_model.mdl_hull_bounds.scaled(scale),
            cdmaterials: src_model.cdmaterials.clone(),
            material_smd_names: vec!["rope_b".to_owned(), "rope_a".to_owned()],
            material_flags: vec![0, 0],
            material_candidates: vec![],
            triangles: out_tris.clone(),
            render_bounds: out_bounds,
            winding_agreed: 2,
            winding_checked: 2,
            lods: vec![RenderLod {
                lod_index: 0,
                switch_point: 0.0,
                triangles: out_tris,
                render_bounds: out_bounds,
                winding_agreed: 2,
                winding_checked: 2,
            }],
        };
        let out_phy = ValidatedPhy {
            checksum: 0x2222,
            hulls: vec![h0, h1],
            bounds: src_phy.bounds.scaled(scale),
            surfaceprop: "default".to_owned(),
            mass: Some(1.25),
            total_triangles: 2,
        };
        (src_model, src_phy, out_model, out_phy)
    }

    #[test]
    fn exact_scaled_pair_verifies_even_with_reordered_hulls_and_cyclic_triangles() {
        let (sm, sp, om, op) = sample_pair(0.5);
        verify_validated_pair(&sm, &sp, "rh_scaled/rope_0123456789abcdef.mdl", 0.5, &om, &op)
            .expect("valid scaled output must pass");
    }

    #[test]
    fn rejects_flipped_winding_and_single_hull_fallback_and_flag_drift() {
        let (sm, sp, mut om, op) = sample_pair(0.5);
        om.lods[0].triangles[0].verts.swap(1, 2); // flipped winding
        assert!(verify_validated_pair(&sm, &sp, "rh_scaled/rope_0123456789abcdef.mdl", 0.5, &om, &op).is_err());

        let (sm, sp, om, mut op) = sample_pair(0.5);
        op.hulls = vec![make_box_hull([0.0, 0.0, 0.0], [5.0, 5.0, 10.0])]; // single hull fallback with identical overall AABB
        assert!(verify_validated_pair(&sm, &sp, "rh_scaled/rope_0123456789abcdef.mdl", 0.5, &om, &op).is_err());

        let (sm, sp, mut om, op) = sample_pair(0.5);
        om.mdl_flags = 0x10;
        assert!(verify_validated_pair(&sm, &sp, "rh_scaled/rope_0123456789abcdef.mdl", 0.5, &om, &op).is_err());

        // Matching non-auto flags + identical empty explicit hitbox set passes; any drift fails.
        let (mut sm, sp, mut om, op) = sample_pair(0.5);
        sm.mdl_flags = 0x10;
        om.mdl_flags = 0x10;
        sm.empty_explicit_hitbox_set = Some("cstrike".to_owned());
        om.empty_explicit_hitbox_set = Some("cstrike".to_owned());
        verify_validated_pair(&sm, &sp, "rh_scaled/rope_0123456789abcdef.mdl", 0.5, &om, &op)
            .expect("matching 0x10 flags and empty hitbox set name must pass");

        let mut om_other_name = om.clone();
        om_other_name.empty_explicit_hitbox_set = Some("default".to_owned());
        assert!(verify_validated_pair(&sm, &sp, "rh_scaled/rope_0123456789abcdef.mdl", 0.5, &om_other_name, &op).is_err());

        let mut om_missing_set = om.clone();
        om_missing_set.empty_explicit_hitbox_set = None;
        assert!(verify_validated_pair(&sm, &sp, "rh_scaled/rope_0123456789abcdef.mdl", 0.5, &om_missing_set, &op).is_err());

        let mut om_bad_flags = om.clone();
        om_bad_flags.mdl_flags = 0x11;
        assert!(verify_validated_pair(&sm, &sp, "rh_scaled/rope_0123456789abcdef.mdl", 0.5, &om_bad_flags, &op).is_err());

        let (sm, sp, om, mut op) = sample_pair(0.5);
        op.surfaceprop = "wood".to_owned();
        assert!(verify_validated_pair(&sm, &sp, "rh_scaled/rope_0123456789abcdef.mdl", 0.5, &om, &op).is_err());

        // Shifted point inside one convex hull even with same hull count and overall AABB
        let (sm, sp, om, mut op) = sample_pair(0.5);
        op.hulls[0].verts[0][0] += 0.25;
        assert!(verify_validated_pair(&sm, &sp, "rh_scaled/rope_0123456789abcdef.mdl", 0.5, &om, &op).is_err());
    }

    #[test]
    fn multi_lod_pair_verifies_every_lod_and_rejects_lod_drift_or_flattening() {
        let scale = 0.89;
        let (mut sm, sp, mut om, op) = sample_pair(scale);
        let make_tri = |z: f64, mat: &str, s: f64| RenderTriangle {
            material_smd_name: mat.to_owned(),
            verts: [
                RenderVertex {
                    pos: [0.0, 0.0, z * s],
                    nrm: [0.0, 0.0, 1.0],
                    uv: [0.0, 0.0],
                },
                RenderVertex {
                    pos: [8.0 * s, 0.0, z * s],
                    nrm: [0.0, 0.0, 1.0],
                    uv: [1.0, 0.0],
                },
                RenderVertex {
                    pos: [0.0, 8.0 * s, z * s],
                    nrm: [0.0, 0.0, 1.0],
                    uv: [0.5, 1.0],
                },
            ],
        };
        let b1 = Aabb { min: [0.0, 0.0, 4.0], max: [8.0, 8.0, 4.0] };
        let b2 = Aabb { min: [0.0, 0.0, 8.0], max: [8.0, 8.0, 8.0] };
        sm.lods.push(RenderLod {
            lod_index: 1,
            switch_point: 15.0,
            triangles: vec![make_tri(4.0, "rope_a", 1.0)],
            render_bounds: b1,
            winding_agreed: 1,
            winding_checked: 1,
        });
        sm.lods.push(RenderLod {
            lod_index: 2,
            switch_point: 40.0,
            triangles: vec![make_tri(8.0, "rope_b", 1.0)],
            render_bounds: b2,
            winding_agreed: 1,
            winding_checked: 1,
        });
        om.lods.push(RenderLod {
            lod_index: 1,
            switch_point: 15.0,
            triangles: vec![make_tri(4.0, "rope_a", scale)],
            render_bounds: b1.scaled(scale),
            winding_agreed: 1,
            winding_checked: 1,
        });
        om.lods.push(RenderLod {
            lod_index: 2,
            switch_point: 40.0,
            triangles: vec![make_tri(8.0, "rope_b", scale)],
            render_bounds: b2.scaled(scale),
            winding_agreed: 1,
            winding_checked: 1,
        });

        let name = "rh_scaled/rope_0123456789abcdef.mdl";
        verify_validated_pair(&sm, &sp, name, scale, &om, &op)
            .expect("valid 3-LOD scaled output must pass");

        // Flattened to 1 LOD must fail
        let mut flat = om.clone();
        flat.lods.truncate(1);
        assert!(verify_validated_pair(&sm, &sp, name, scale, &flat, &op).is_err());

        // Switchpoint drift on LOD 2 must fail
        let mut bad_sp = om.clone();
        bad_sp.lods[2].switch_point = 42.0;
        assert!(verify_validated_pair(&sm, &sp, name, scale, &bad_sp, &op).is_err());

        // Flipped winding on LOD 2 must fail even when LOD 0 and LOD 1 match
        let mut bad_wind = om.clone();
        bad_wind.lods[2].triangles[0].verts.swap(1, 2);
        assert!(verify_validated_pair(&sm, &sp, name, scale, &bad_wind, &op).is_err());

        // UV drift on LOD 1 must fail
        let mut bad_uv = om.clone();
        bad_uv.lods[1].triangles[0].verts[0].uv[0] += 0.05;
        assert!(verify_validated_pair(&sm, &sp, name, scale, &bad_uv, &op).is_err());

        // Material drift on LOD 2 must fail
        let mut bad_mat = om.clone();
        bad_mat.lods[2].triangles[0].material_smd_name = "rope_a".to_owned();
        assert!(verify_validated_pair(&sm, &sp, name, scale, &bad_mat, &op).is_err());
    }

    #[test]
    fn allows_dropping_only_unused_declared_source_material_and_rejects_drift() {
        let scale = 0.5;
        let name = "rh_scaled/rope_0123456789abcdef.mdl";
        let (mut sm, sp, mut om, op) = sample_pair(scale);

        // Source declares two materials (`prop_bochenok` + unused `van_ruchka`), while all
        // triangles across LODs reference only `prop_bochenok`.
        sm.material_smd_names = vec!["prop_bochenok".to_owned(), "van_ruchka".to_owned()];
        sm.material_flags = vec![0x02, 0x04];
        for tri in &mut sm.triangles {
            tri.material_smd_name = "prop_bochenok".to_owned();
        }
        for tri in &mut sm.lods[0].triangles {
            tri.material_smd_name = "prop_bochenok".to_owned();
        }
        for tri in &mut om.triangles {
            tri.material_smd_name = "prop_bochenok".to_owned();
        }
        for tri in &mut om.lods[0].triangles {
            tri.material_smd_name = "prop_bochenok".to_owned();
        }

        // Compiler naturally drops unused `van_ruchka`, preserving `prop_bochenok` + exact flags.
        om.material_smd_names = vec!["prop_bochenok".to_owned()];
        om.material_flags = vec![0x02];
        verify_validated_pair(&sm, &sp, name, scale, &om, &op)
            .expect("dropping an unused declared source material must pass");

        // Keeping both with exact flags also passes.
        let mut kept = om.clone();
        kept.material_smd_names = vec!["prop_bochenok".to_owned(), "van_ruchka".to_owned()];
        kept.material_flags = vec![0x02, 0x04];
        verify_validated_pair(&sm, &sp, name, scale, &kept, &op)
            .expect("preserving both declared materials with matching flags must pass");

        // Altered flag on preserved used material must fail.
        let mut bad_used_flag = om.clone();
        bad_used_flag.material_flags = vec![0x03];
        assert!(verify_validated_pair(&sm, &sp, name, scale, &bad_used_flag, &op).is_err());

        // Altered flag on preserved unused material must fail.
        let mut bad_unused_flag = kept.clone();
        bad_unused_flag.material_flags = vec![0x02, 0x05];
        assert!(verify_validated_pair(&sm, &sp, name, scale, &bad_unused_flag, &op).is_err());

        // Unexpected material replacing the dropped unused material must fail.
        let mut unexpected = om.clone();
        unexpected.material_smd_names = vec!["prop_bochenok".to_owned(), "other_mat".to_owned()];
        unexpected.material_flags = vec![0x02, 0x04];
        assert!(verify_validated_pair(&sm, &sp, name, scale, &unexpected, &op).is_err());

        // Duplicate output material row must fail.
        let mut dup = om.clone();
        dup.material_smd_names = vec!["prop_bochenok".to_owned(), "PROP_BOCHENOK".to_owned()];
        dup.material_flags = vec![0x02, 0x02];
        assert!(verify_validated_pair(&sm, &sp, name, scale, &dup, &op).is_err());

        // cdmaterials drift must still fail even when unused material is dropped.
        let mut bad_cd = om.clone();
        bad_cd.cdmaterials.pop();
        assert!(verify_validated_pair(&sm, &sp, name, scale, &bad_cd, &op).is_err());

        // Dropping the material used in LOD 0 while keeping only the unused one must fail.
        let mut dropped_used = om.clone();
        dropped_used.material_smd_names = vec!["van_ruchka".to_owned()];
        dropped_used.material_flags = vec![0x04];
        let err = verify_validated_pair(&sm, &sp, name, scale, &dropped_used, &op)
            .expect_err("dropping a material used in LOD 0 must fail");
        assert!(
            err.contains("prop_bochenok"),
            "error should identify dropped LOD 0 material, got: {err}"
        );

        // A material used ONLY in LOD 1 (not LOD 0) MUST NOT be dropped.
        let mut lod1_src_tri = sm.lods[0].triangles[0].clone();
        lod1_src_tri.material_smd_name = "van_ruchka".to_owned();
        let lod1_bounds = Aabb {
            min: [0.0, 0.0, 0.0],
            max: [10.0, 10.0, 0.0],
        };
        sm.lods.push(RenderLod {
            lod_index: 1,
            switch_point: 20.0,
            triangles: vec![lod1_src_tri],
            render_bounds: lod1_bounds,
            winding_agreed: 1,
            winding_checked: 1,
        });

        let mut lod1_out_tri = om.lods[0].triangles[1].clone();
        lod1_out_tri.material_smd_name = "van_ruchka".to_owned();
        let lod1_out = RenderLod {
            lod_index: 1,
            switch_point: 20.0,
            triangles: vec![lod1_out_tri],
            render_bounds: lod1_bounds.scaled(scale),
            winding_agreed: 1,
            winding_checked: 1,
        };
        om.lods.push(lod1_out.clone());

        let err = verify_validated_pair(&sm, &sp, name, scale, &om, &op)
            .expect_err("dropping a material used in LOD 1 must fail");
        assert!(
            err.contains("van_ruchka"),
            "error should identify dropped LOD 1 material, got: {err}"
        );

        let mut kept_multi_lod = kept;
        kept_multi_lod.lods.push(lod1_out);
        verify_validated_pair(&sm, &sp, name, scale, &kept_multi_lod, &op)
            .expect("preserving LOD 1 material with matching flags must pass");
    }

    #[test]
    fn studiomdl_output_checker_allows_only_verified_material_basename_notes() {
        let mats = vec!["rope_a".to_owned(), "rope_b".to_owned()];
        let expected_model = "rh_scaled/rope_0123456789abcdef.mdl";
        let ok_lines: Vec<String> = [
            "Building binary model files...",
            "Unable to load material \"rope_a\"",
            "WARNING: Unable to load material \"rope_b\"",
            "Collision model completed.",
            "Completed \"rope.qc\"",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        assert!(check_studiomdl_output(0, &ok_lines, &mats, expected_model).is_ok());

        // Non-zero exit fails
        assert!(check_studiomdl_output(1, &ok_lines, &mats, expected_model).is_err());

        // Unknown material fails
        let bad_mat = vec!["Unable to load material \"other_mat\"".to_owned()];
        assert!(check_studiomdl_output(0, &bad_mat, &mats, expected_model).is_err());

        // Physics warning fails
        let bad_phys = vec!["WARNING: Error with convex elements of rope_phys.smd, building single convex!!!!".to_owned()];
        assert!(check_studiomdl_output(0, &bad_phys, &mats, expected_model).is_err());

        // Exact observed native StudioMDL++ line with `for model "<expected_qc_modelname>"`
        let rope_mats = vec![
            "nw_harbour_ropewall_01".to_owned(),
            "nw_harbour_rope_01".to_owned(),
        ];
        let rope_model = "rh_scaled/nw_harbour_rope_01_e8f6b_6a82fba4389afde2.mdl";
        let observed_native_lines: Vec<String> = [
            "WARNING: Unable to load material \"nw_harbour_ropewall_01\" for model \"rh_scaled/nw_harbour_rope_01_e8f6b_6a82fba4389afde2.mdl\"",
            "WARNING: Unable to load material \"nw_harbour_rope_01\" for model \"rh_scaled/nw_harbour_rope_01_e8f6b_6a82fba4389afde2.mdl\"",
        ]
        .into_iter()
        .map(String::from)
        .collect();
        assert!(check_studiomdl_output(0, &observed_native_lines, &rope_mats, rope_model).is_ok());

        // Case and slash normalization only (including backslash and alternating slashes)
        let backslash_and_case = vec![
            "WARNING: Unable to load material \"NW_HARBOUR_ROPEWALL_01\" for model \"RH_SCALED\\nw_harbour_rope_01_e8f6b_6a82fba4389afde2.MDL\"".to_owned(),
        ];
        assert!(check_studiomdl_output(0, &backslash_and_case, &rope_mats, rope_model).is_ok());

        let nested_expected = "rh_scaled/sub/nested/nw_harbour_rope_01_e8f6b_6a82fba4389afde2.mdl";
        let alternating_slashes = vec![
            "WARNING: Unable to load material \"nw_harbour_ropewall_01\" for model \"rh_scaled\\sub/nested\\nw_harbour_rope_01_e8f6b_6a82fba4389afde2.mdl\"".to_owned(),
        ];
        assert!(check_studiomdl_output(0, &alternating_slashes, &rope_mats, nested_expected).is_ok());

        // Reject wrong model (different path, extra `models/` prefix, or duplicate slash)
        for wrong_model_line in [
            "WARNING: Unable to load material \"nw_harbour_ropewall_01\" for model \"rh_scaled/other_prop_6a82fba4389afde2.mdl\"",
            "WARNING: Unable to load material \"nw_harbour_ropewall_01\" for model \"models/rh_scaled/nw_harbour_rope_01_e8f6b_6a82fba4389afde2.mdl\"",
            "WARNING: Unable to load material \"nw_harbour_ropewall_01\" for model \"rh_scaled//nw_harbour_rope_01_e8f6b_6a82fba4389afde2.mdl\"",
        ] {
            assert!(
                check_studiomdl_output(0, &[wrong_model_line.to_owned()], &rope_mats, rope_model)
                    .is_err(),
                "wrong model line must fail: {wrong_model_line}"
            );
        }

        // Reject unknown material even with exact expected model
        let unknown_mat_with_model = vec![
            "WARNING: Unable to load material \"other_mat\" for model \"rh_scaled/nw_harbour_rope_01_e8f6b_6a82fba4389afde2.mdl\"".to_owned(),
        ];
        assert!(check_studiomdl_output(0, &unknown_mat_with_model, &rope_mats, rope_model).is_err());

        // Reject appended geometry warnings, trailing punctuation, or extra tokens
        for trailing_bad_line in [
            "WARNING: Unable to load material \"nw_harbour_ropewall_01\" for model \"rh_scaled/nw_harbour_rope_01_e8f6b_6a82fba4389afde2.mdl\" WARNING: Error with convex elements of rope_phys.smd, building single convex!!!!",
            "WARNING: Unable to load material \"nw_harbour_ropewall_01\" for model \"rh_scaled/nw_harbour_rope_01_e8f6b_6a82fba4389afde2.mdl\"; degenerate hull",
            "WARNING: Unable to load material \"nw_harbour_ropewall_01\" for model \"rh_scaled/nw_harbour_rope_01_e8f6b_6a82fba4389afde2.mdl\" extra",
            "WARNING: Unable to load material \"nw_harbour_ropewall_01\" for model \"rh_scaled/nw_harbour_rope_01_e8f6b_6a82fba4389afde2.mdl\".",
            "WARNING: Unable to load material \"nw_harbour_ropewall_01\" WARNING: degenerate triangle",
        ] {
            assert!(
                check_studiomdl_output(0, &[trailing_bad_line.to_owned()], &rope_mats, rope_model)
                    .is_err(),
                "trailing diagnostic or extra token must fail: {trailing_bad_line}"
            );
        }

        // Reject missing or mismatched quotes
        for missing_quotes_line in [
            "WARNING: Unable to load material \"nw_harbour_ropewall_01\" for model rh_scaled/nw_harbour_rope_01_e8f6b_6a82fba4389afde2.mdl",
            "WARNING: Unable to load material \"nw_harbour_ropewall_01\" for model \"rh_scaled/nw_harbour_rope_01_e8f6b_6a82fba4389afde2.mdl",
            "WARNING: Unable to load material \"nw_harbour_ropewall_01\" for model rh_scaled/nw_harbour_rope_01_e8f6b_6a82fba4389afde2.mdl\"",
            "WARNING: Unable to load material \"nw_harbour_ropewall_01\" for model 'rh_scaled/nw_harbour_rope_01_e8f6b_6a82fba4389afde2.mdl'",
            "WARNING: Unable to load material nw_harbour_ropewall_01 for model \"rh_scaled/nw_harbour_rope_01_e8f6b_6a82fba4389afde2.mdl\"",
            "WARNING: Unable to load material \"nw_harbour_ropewall_01 for model \"rh_scaled/nw_harbour_rope_01_e8f6b_6a82fba4389afde2.mdl\"",
            "WARNING: Unable to load material \"nw_harbour_ropewall_01",
        ] {
            assert!(
                check_studiomdl_output(0, &[missing_quotes_line.to_owned()], &rope_mats, rope_model)
                    .is_err(),
                "missing quotes line must fail: {missing_quotes_line}"
            );
        }
    }
}
