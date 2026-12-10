use std::fmt::Write;

use crate::LodSmdAsset;
use crate::phy::ValidatedPhy;
use crate::validate::{Aabb, OutputModelName, RenderTriangle, ValidatedModel};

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

pub fn format_switchpoint(switch_point: f64) -> String {
    let sp = switch_point as f32;
    if sp == 0.0 {
        "0".to_owned()
    } else {
        format!("{sp}")
    }
}

pub fn build_lod_smd(bone_name: &str, triangles: &[RenderTriangle], scale: f64) -> String {
    let mut out = String::with_capacity(triangles.len() * 240 + 256);
    write_smd_header(&mut out, bone_name);
    for tri in triangles {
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

pub fn build_reference_smd(model: &ValidatedModel, scale: f64) -> String {
    build_lod_smd(&model.bone_name, &model.triangles, scale)
}

pub fn build_extra_lod_smds(
    model: &ValidatedModel,
    out_name: &OutputModelName,
    scale: f64,
) -> Vec<LodSmdAsset> {
    model
        .lods
        .iter()
        .skip(1)
        .map(|lod| LodSmdAsset {
            lod_index: lod.lod_index,
            switch_point: lod.switch_point,
            filename: format!("{}_lod{}.smd", out_name.file_stem, lod.lod_index),
            smd_text: build_lod_smd(&model.bone_name, &lod.triangles, scale),
        })
        .collect()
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

pub fn build_qc_with_lods(
    model: &ValidatedModel,
    phy: &ValidatedPhy,
    out_name: &OutputModelName,
    ref_smd_filename: &str,
    phys_smd_filename: &str,
    lod_smds: &[LodSmdAsset],
) -> String {
    let mut out = String::with_capacity(512 + lod_smds.len() * 128);
    let _ = writeln!(out, "$modelname \"{}\"", out_name.qc_modelname);
    let _ = writeln!(out);
    let _ = writeln!(out, "$staticprop");
    let _ = writeln!(out);
    let _ = writeln!(
        out,
        "$body \"{}\" \"{ref_smd_filename}\"",
        model.bodypart_name
    );
    for lod in lod_smds {
        let _ = writeln!(out);
        let _ = writeln!(out, "$lod {}", format_switchpoint(lod.switch_point));
        let _ = writeln!(out, "{{");
        let _ = writeln!(
            out,
            "\treplacemodel \"{ref_smd_filename}\" \"{}\"",
            lod.filename
        );
        let _ = writeln!(out, "}}");
    }
    let _ = writeln!(out);
    let _ = writeln!(out, "$surfaceprop \"{}\"", phy.surfaceprop);
    let _ = writeln!(out);
    for dir in &model.cdmaterials {
        let _ = writeln!(out, "$cdmaterials \"{dir}\"");
    }
    if let Some(ref hboxset) = model.empty_explicit_hitbox_set {
        let _ = writeln!(out);
        let _ = writeln!(out, "$hboxset \"{hboxset}\"");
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

pub fn build_qc(
    model: &ValidatedModel,
    phy: &ValidatedPhy,
    out_name: &OutputModelName,
    ref_smd_filename: &str,
    phys_smd_filename: &str,
) -> String {
    let default_lods: Vec<LodSmdAsset> = model
        .lods
        .iter()
        .skip(1)
        .map(|lod| LodSmdAsset {
            lod_index: lod.lod_index,
            switch_point: lod.switch_point,
            filename: format!("{}_lod{}.smd", out_name.file_stem, lod.lod_index),
            smd_text: String::new(),
        })
        .collect();
    build_qc_with_lods(
        model,
        phy,
        out_name,
        ref_smd_filename,
        phys_smd_filename,
        &default_lods,
    )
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
    let mut output_files = vec![
        qc_filename.to_owned(),
        ref_smd_filename.to_owned(),
        phys_smd_filename.to_owned(),
    ];
    for lod in model.lods.iter().skip(1) {
        output_files.push(format!("{}_lod{}.smd", out_name.file_stem, lod.lod_index));
    }
    let _ = writeln!(out, "output_files:      {}", output_files.join(", "));
    let _ = writeln!(out);
    let _ = writeln!(out, "class_metadata:");
    let _ = writeln!(
        out,
        "  static_prop:     true (1 bone: {}, 1 bodypart: {}, 1 skin, {} LOD(s), idle bind)",
        model.bone_name,
        model.bodypart_name,
        model.lods.len()
    );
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
    if model.lods.len() > 1 {
        let _ = writeln!(out, "  lods ({}):", model.lods.len());
        for lod in &model.lods {
            let _ = writeln!(
                out,
                "    [LOD {}] switchpoint={} tris={} bounds_scaled={}",
                lod.lod_index,
                format_switchpoint(lod.switch_point),
                lod.triangles.len(),
                fmt_aabb(lod.render_bounds.scaled(scale))
            );
        }
    }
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

    #[test]
    fn single_lod_retains_plain_qc_and_multi_lod_emits_replacemodel_blocks() {
        use crate::phy::ConvexHull;
        use crate::validate::{RenderLod, RenderVertex};

        let make_tri = |z: f64| RenderTriangle {
            material_smd_name: "st_bochka_wood1_01".to_owned(),
            verts: [
                RenderVertex {
                    pos: [0.0, 0.0, z],
                    nrm: [0.0, 0.0, 1.0],
                    uv: [0.0, 0.0],
                },
                RenderVertex {
                    pos: [10.0, 0.0, z],
                    nrm: [0.0, 0.0, 1.0],
                    uv: [1.0, 0.0],
                },
                RenderVertex {
                    pos: [0.0, 10.0, z],
                    nrm: [0.0, 0.0, 1.0],
                    uv: [0.0, 1.0],
                },
            ],
        };
        let bounds = Aabb {
            min: [0.0, 0.0, 0.0],
            max: [10.0, 10.0, 20.0],
        };
        let phy = ValidatedPhy {
            checksum: 1,
            hulls: vec![ConvexHull {
                verts: vec![[0.0, 0.0, 0.0]; 4],
                normals: vec![[0.0, 0.0, 1.0]; 4],
                tris: vec![[0, 1, 2]],
                bounds,
                volume: 100.0,
                was_flipped: false,
            }],
            bounds,
            surfaceprop: "wood".to_owned(),
            mass: Some(25.0),
            total_triangles: 1,
        };
        let out_name = OutputModelName {
            qc_modelname: "rh_scaled/st_bochka_wood1_01_0123456789abcdef.mdl".to_owned(),
            game_path: "models/rh_scaled/st_bochka_wood1_01_0123456789abcdef.mdl".to_owned(),
            file_stem: "st_bochka_wood1_01_0123456789abcdef".to_owned(),
        };

        let lod0 = RenderLod {
            lod_index: 0,
            switch_point: 0.0,
            triangles: vec![make_tri(0.0)],
            render_bounds: bounds,
            winding_agreed: 1,
            winding_checked: 1,
        };
        let single_model = ValidatedModel {
            checksum: 1,
            mdl_flags: 0x11,
            empty_explicit_hitbox_set: None,
            original_name: "props/st_bochka_wood1_01.mdl".to_owned(),
            bone_name: "static_prop".to_owned(),
            bodypart_name: "body".to_owned(),
            sequence_name: "idle".to_owned(),
            mdl_surfaceprop: Some("wood".to_owned()),
            mdl_hull_bounds: bounds,
            cdmaterials: vec!["models/props/".to_owned()],
            material_smd_names: vec!["st_bochka_wood1_01".to_owned()],
            material_flags: vec![0],
            material_candidates: vec![],
            triangles: lod0.triangles.clone(),
            render_bounds: bounds,
            winding_agreed: 1,
            winding_checked: 1,
            lods: vec![lod0.clone()],
        };
        assert!(build_extra_lod_smds(&single_model, &out_name, 0.89).is_empty());
        let qc1 = build_qc(
            &single_model,
            &phy,
            &out_name,
            "st_bochka_wood1_01_0123456789abcdef_ref.smd",
            "st_bochka_wood1_01_0123456789abcdef_phys.smd",
        );
        assert!(!qc1.contains("$lod"));
        assert!(!qc1.contains("replacemodel"));
        assert!(!qc1.contains("$hboxset"));

        let mut hbox_model = single_model.clone();
        hbox_model.mdl_flags = 0x10;
        hbox_model.empty_explicit_hitbox_set = Some("cstrike".to_owned());
        let qc_hbox = build_qc(
            &hbox_model,
            &phy,
            &out_name,
            "st_bochka_wood1_01_0123456789abcdef_ref.smd",
            "st_bochka_wood1_01_0123456789abcdef_phys.smd",
        );
        assert!(qc_hbox.contains("$hboxset \"cstrike\"\n"));
        assert!(!qc_hbox.contains("$hbox "));

        let mut multi_model = single_model;
        multi_model.lods.push(RenderLod {
            lod_index: 1,
            switch_point: 15.5,
            triangles: vec![make_tri(10.0)],
            render_bounds: bounds,
            winding_agreed: 1,
            winding_checked: 1,
        });
        multi_model.lods.push(RenderLod {
            lod_index: 2,
            switch_point: 40.0,
            triangles: vec![make_tri(20.0)],
            render_bounds: bounds,
            winding_agreed: 1,
            winding_checked: 1,
        });

        let extra = build_extra_lod_smds(&multi_model, &out_name, 0.89);
        assert_eq!(extra.len(), 2);
        assert_eq!(extra[0].lod_index, 1);
        assert_eq!(extra[0].filename, "st_bochka_wood1_01_0123456789abcdef_lod1.smd");
        assert!(extra[0].smd_text.contains("st_bochka_wood1_01"));
        assert!(extra[0].smd_text.contains("8.900000")); // 10.0 * 0.89
        assert_eq!(extra[1].lod_index, 2);
        assert_eq!(extra[1].filename, "st_bochka_wood1_01_0123456789abcdef_lod2.smd");
        assert!(extra[1].smd_text.contains("17.800000")); // 20.0 * 0.89

        let qc3 = build_qc_with_lods(
            &multi_model,
            &phy,
            &out_name,
            "st_bochka_wood1_01_0123456789abcdef_ref.smd",
            "st_bochka_wood1_01_0123456789abcdef_phys.smd",
            &extra,
        );
        assert!(qc3.contains("$lod 15.5\n{\n\treplacemodel \"st_bochka_wood1_01_0123456789abcdef_ref.smd\" \"st_bochka_wood1_01_0123456789abcdef_lod1.smd\"\n}"));
        assert!(qc3.contains("$lod 40\n{\n\treplacemodel \"st_bochka_wood1_01_0123456789abcdef_ref.smd\" \"st_bochka_wood1_01_0123456789abcdef_lod2.smd\"\n}"));
    }
}
