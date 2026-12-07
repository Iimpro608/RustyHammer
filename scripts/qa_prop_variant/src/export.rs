use std::fmt::Write;

use crate::phy::ValidatedPhy;
use crate::validate::{Aabb, OutputModelName, ValidatedModel};

fn clean_zero(v: f64) -> f64 {
    if v.abs() < 1e-12 { 0.0 } else { v }
}

/// Pre-transform Source local-space position by `(y, -x, z)` and scale uniformly
/// so StudioMDL++'s default `(x, y, z) -> (-y, x, z)` restores the original Source frame.
pub fn source_pos_to_smd(pos: [f64; 3], scale: f64) -> [f64; 3] {
    [
        clean_zero(pos[1] * scale),
        clean_zero(-pos[0] * scale),
        clean_zero(pos[2] * scale),
    ]
}

/// Pre-transform Source local-space unit normal by `(y, -x, z)` (unscaled).
pub fn source_nrm_to_smd(nrm: [f64; 3]) -> [f64; 3] {
    [clean_zero(nrm[1]), clean_zero(-nrm[0]), clean_zero(nrm[2])]
}

/// Pre-flip V coordinate as `(u, 1 - v)` so StudioMDL++'s `1 - v` restores original V.
pub fn source_uv_to_smd(uv: [f64; 2]) -> [f64; 2] {
    [clean_zero(uv[0]), clean_zero(1.0 - uv[1])]
}

/// Distinct constant UV per convex hull inside `(0, 1)^2` to prevent across-hull vertex welding.
pub fn hull_identity_uv(hull_idx: usize, hull_count: usize) -> [f64; 2] {
    let cols = (hull_count as f64).sqrt().ceil().max(1.0) as usize;
    let rows = hull_count.div_ceil(cols).max(1);
    let col = hull_idx % cols;
    let row = hull_idx / cols;
    [
        clean_zero((col as f64 + 0.5) / (cols as f64)),
        clean_zero((row as f64 + 0.5) / (rows as f64)),
    ]
}

fn write_smd_header(out: &mut String, bone_name: &str) {
    let _ = writeln!(out, "version 1");
    let _ = writeln!(out, "nodes");
    let _ = writeln!(out, "0 \"{bone_name}\" -1");
    let _ = writeln!(out, "end");
    let _ = writeln!(out, "skeleton");
    let _ = writeln!(out, "time 0");
    let _ = writeln!(
        out,
        "0 0.000000 0.000000 0.000000 0.000000 0.000000 0.000000"
    );
    let _ = writeln!(out, "end");
    let _ = writeln!(out, "triangles");
}

pub fn build_reference_smd(model: &ValidatedModel, scale: f64) -> String {
    let mut out = String::with_capacity(model.triangles.len() * 240 + 256);
    write_smd_header(&mut out, &model.bone_name);
    for tri in &model.triangles {
        let _ = writeln!(out, "{}", tri.material_smd_name);
        for v in &tri.verts {
            let p = source_pos_to_smd(v.pos, scale);
            let n = source_nrm_to_smd(v.nrm);
            let uv = source_uv_to_smd(v.uv);
            let _ = writeln!(
                out,
                "0 {:.6} {:.6} {:.6} {:.6} {:.6} {:.6} {:.6} {:.6}",
                p[0], p[1], p[2], n[0], n[1], n[2], uv[0], uv[1]
            );
        }
    }
    let _ = writeln!(out, "end");
    out
}

pub fn build_collision_smd(model: &ValidatedModel, phy: &ValidatedPhy, scale: f64) -> String {
    let mat_name = &model.material_smd_names[0];
    let hull_count = phy.hulls.len();
    let mut out = String::with_capacity(phy.total_triangles * 240 + 256);
    write_smd_header(&mut out, &model.bone_name);
    for (hull_idx, hull) in phy.hulls.iter().enumerate() {
        let uv = hull_identity_uv(hull_idx, hull_count);
        for &[a, b, c] in &hull.tris {
            let _ = writeln!(out, "{mat_name}");
            for vi in [a, b, c] {
                let p = source_pos_to_smd(hull.verts[vi], scale);
                let n = source_nrm_to_smd(hull.normals[vi]);
                let _ = writeln!(
                    out,
                    "0 {:.6} {:.6} {:.6} {:.6} {:.6} {:.6} {:.6} {:.6}",
                    p[0], p[1], p[2], n[0], n[1], n[2], uv[0], uv[1]
                );
            }
        }
    }
    let _ = writeln!(out, "end");
    out
}

pub fn build_qc(
    model: &ValidatedModel,
    phy: &ValidatedPhy,
    out_name: &OutputModelName,
    ref_smd_filename: &str,
    phys_smd_filename: &str,
) -> String {
    let mut out = String::with_capacity(512);
    let _ = writeln!(out, "$modelname \"{}\"", out_name.qc_modelname);
    let _ = writeln!(out);
    let _ = writeln!(out, "$staticprop");
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "$body \"{}\" \"{ref_smd_filename}\"",
        model.bodypart_name
    );
    let _ = writeln!(out);
    let _ = writeln!(out, "$surfaceprop \"{}\"", phy.surfaceprop);
    let _ = writeln!(out);
    for dir in &model.cdmaterials {
        let _ = writeln!(out, "$cdmaterials \"{dir}\"");
    }
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "$sequence \"{}\" \"{ref_smd_filename}\" fps 1",
        model.sequence_name
    );
    let _ = writeln!(out);
    let _ = writeln!(out, "$collisionmodel \"{phys_smd_filename}\"");
    let _ = writeln!(out, "{{");
    let _ = writeln!(out, "\t$concave");
    let _ = writeln!(out, "\t$maxconvexpieces {}", phy.hulls.len());
    let _ = writeln!(out, "}}");
    out
}

fn fmt_aabb(b: Aabb) -> String {
    format!(
        "min=({:.4}, {:.4}, {:.4}) max=({:.4}, {:.4}, {:.4}) size=({:.4}, {:.4}, {:.4})",
        b.min[0],
        b.min[1],
        b.min[2],
        b.max[0],
        b.max[1],
        b.max[2],
        b.max[0] - b.min[0],
        b.max[1] - b.min[1],
        b.max[2] - b.min[2],
    )
}

pub fn build_report(
    input_stem: &str,
    scale: f64,
    out_name: &OutputModelName,
    model: &ValidatedModel,
    phy: &ValidatedPhy,
    ref_smd_filename: &str,
    phys_smd_filename: &str,
    qc_filename: &str,
) -> String {
    let mut out = String::with_capacity(1536);
    let flipped_hulls = phy.hulls.iter().filter(|h| h.was_flipped).count();
    let render_scaled = model.render_bounds.scaled(scale);
    let phys_scaled = phy.bounds.scaled(scale);

    let _ = writeln!(out, "qa-prop-variant reconstruction report");
    let _ = writeln!(out, "=====================================");
    let _ = writeln!(out, "input_stem:        {input_stem}");
    let _ = writeln!(out, "original_mdl_name: {}", model.original_name);
    let _ = writeln!(out, "checksum:          0x{:08x} (MDL/VVD/VTX/PHY matched)", model.checksum as u32);
    let _ = writeln!(out, "scale:             {scale:.6}");
    let _ = writeln!(out, "output_modelname:  {} (game path: {})", out_name.qc_modelname, out_name.game_path);
    let _ = writeln!(out, "output_files:      {qc_filename}, {ref_smd_filename}, {phys_smd_filename}");
    let _ = writeln!(out);
    let _ = writeln!(out, "class_metadata:");
    let _ = writeln!(out, "  static_prop:     true (1 bone: {}, 1 bodypart: {}, 1 skin, 1 LOD, idle bind)", model.bone_name, model.bodypart_name);
    let _ = writeln!(
        out,
        "  surfaceprop:     {} (PHY text; MDL header: {})",
        phy.surfaceprop,
        model.mdl_surfaceprop.as_deref().unwrap_or("<empty>")
    );
    if let Some(m) = phy.mass {
        let _ = writeln!(out, "  original_mass:   {m:.6}");
    }
    let _ = writeln!(out);
    let _ = writeln!(out, "render_mesh:");
    let _ = writeln!(out, "  triangles:       {}", model.triangles.len());
    let _ = writeln!(
        out,
        "  ccw_agreement:   {}/{} non-degenerate tris",
        model.winding_agreed, model.winding_checked
    );
    let _ = writeln!(out, "  cdmaterials:     {}", model.cdmaterials.join(", "));
    let _ = writeln!(out, "  materials ({}):", model.material_smd_names.len());
    for (idx, smd_name) in model.material_smd_names.iter().enumerate() {
        let (orig, cands) = &model.material_candidates[idx];
        let _ = writeln!(
            out,
            "    [{idx}] smd={smd_name} (orig={orig}, candidates={})",
            cands.join(" | ")
        );
    }
    let _ = writeln!(out, "  mdl_hull_bounds: {}", fmt_aabb(model.mdl_hull_bounds));
    let _ = writeln!(out, "  bounds_orig:     {}", fmt_aabb(model.render_bounds));
    let _ = writeln!(out, "  bounds_scaled:   {}", fmt_aabb(render_scaled));
    let _ = writeln!(out);
    let _ = writeln!(out, "collision_mesh:");
    let _ = writeln!(out, "  convex_hulls:    {} (maxconvexpieces={})", phy.hulls.len(), phy.hulls.len());
    let _ = writeln!(out, "  triangles:       {} (reoriented_hulls={flipped_hulls})", phy.total_triangles);
    let total_vol: f64 = phy.hulls.iter().map(|h| h.volume).sum();
    let _ = writeln!(out, "  hull_volume:     {total_vol:.4} cu units (orig) / {:.4} cu units (scaled)", total_vol * scale * scale * scale);
    let _ = writeln!(out, "  bounds_orig:     {}", fmt_aabb(phy.bounds));
    let _ = writeln!(out, "  bounds_scaled:   {}", fmt_aabb(phys_scaled));
    let _ = writeln!(out);
    let _ = writeln!(out, "lead_verification_notes:");
    let _ = writeln!(out, "  - Compile {qc_filename} with StudioMDL++ to produce genuine scaled MDL/VVD/VTX/PHY.");
    let _ = writeln!(out, "  - Treat any compiler warning or single-convex fallback as NOT validated.");
    let _ = writeln!(out, "  - Verify compiled render/PHY bounds match bounds_scaled and convex hull count remains {}.", phy.hulls.len());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn studiomdl_pretransform_inverts_default_rotation_and_v_flip() {
        let src_pos = [12.5, -34.0, 56.25];
        let scale = 0.5;
        let smd_pos = source_pos_to_smd(src_pos, scale);
        // StudioMDL++ applies (x, y, z) -> (-y, x, z)
        let compiled_pos = [-smd_pos[1], smd_pos[0], smd_pos[2]];
        assert!((compiled_pos[0] - src_pos[0] * scale).abs() < 1e-12);
        assert!((compiled_pos[1] - src_pos[1] * scale).abs() < 1e-12);
        assert!((compiled_pos[2] - src_pos[2] * scale).abs() < 1e-12);

        let src_nrm = [0.6, -0.8, 0.0];
        let smd_nrm = source_nrm_to_smd(src_nrm);
        let compiled_nrm = [-smd_nrm[1], smd_nrm[0], smd_nrm[2]];
        assert!((compiled_nrm[0] - src_nrm[0]).abs() < 1e-12);
        assert!((compiled_nrm[1] - src_nrm[1]).abs() < 1e-12);
        assert!((compiled_nrm[2] - src_nrm[2]).abs() < 1e-12);

        let src_uv = [0.25, 0.75];
        let smd_uv = source_uv_to_smd(src_uv);
        let compiled_uv = [smd_uv[0], 1.0 - smd_uv[1]];
        assert!((compiled_uv[0] - src_uv[0]).abs() < 1e-12);
        assert!((compiled_uv[1] - src_uv[1]).abs() < 1e-12);
    }

    #[test]
    fn hull_identity_uvs_are_unique_and_well_separated() {
        let n = 20;
        let uvs: Vec<[f64; 2]> = (0..n).map(|i| hull_identity_uv(i, n)).collect();
        for i in 0..n {
            assert!(uvs[i][0] > 0.0 && uvs[i][0] < 1.0);
            assert!(uvs[i][1] > 0.0 && uvs[i][1] < 1.0);
            for j in (i + 1)..n {
                let dx = uvs[i][0] - uvs[j][0];
                let dy = uvs[i][1] - uvs[j][1];
                assert!((dx * dx + dy * dy).sqrt() > 0.15);
            }
        }
    }
}
