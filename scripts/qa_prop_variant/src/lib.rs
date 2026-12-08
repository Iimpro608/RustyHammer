#![forbid(unsafe_code)]

pub mod export;
pub mod phy;
pub mod validate;
pub mod verify;

use phy::ValidatedPhy;
use validate::{OutputModelName, ValidatedModel};

pub const MAX_MDL_BYTES: u64 = 16 * 1024 * 1024;
pub const MAX_VVD_BYTES: u64 = 32 * 1024 * 1024;
pub const MAX_VTX_BYTES: u64 = 16 * 1024 * 1024;
pub const MAX_PHY_BYTES: u64 = 8 * 1024 * 1024;

pub const MIN_SCALE: f64 = 0.1;
pub const MAX_SCALE_INCLUSIVE: f64 = 1.0;

#[derive(Clone, Copy)]
pub struct SourceModelBytes<'a> {
    pub mdl: &'a [u8],
    pub vvd: &'a [u8],
    pub dx90_vtx: &'a [u8],
    pub phy: &'a [u8],
}

#[derive(Clone, Copy)]
pub struct CompiledModelBytes<'a> {
    pub mdl: &'a [u8],
    pub vvd: &'a [u8],
    pub dx90_vtx: &'a [u8],
    pub phy: &'a [u8],
}

#[derive(Clone, Debug)]
pub struct LodSmdAsset {
    pub lod_index: usize,
    pub switch_point: f64,
    pub filename: String,
    pub smd_text: String,
}

#[derive(Clone, Debug)]
pub struct PreparedVariantSource {
    pub out_name: OutputModelName,
    pub qc_filename: String,
    pub ref_smd_filename: String,
    pub phys_smd_filename: String,
    pub qc_text: String,
    pub ref_smd: String,
    pub phys_smd: String,
    /// Extra replacement LOD SMD assets (`lod_index >= 1`, ascending order). Empty for single-LOD models.
    pub lod_smds: Vec<LodSmdAsset>,
    pub source_model: ValidatedModel,
    pub source_phy: ValidatedPhy,
    pub scale: f64,
}

impl PreparedVariantSource {
    pub fn lod_smd_files(&self) -> impl Iterator<Item = (&str, &str)> {
        self.lod_smds
            .iter()
            .map(|lod| (lod.filename.as_str(), lod.smd_text.as_str()))
    }
}

fn check_bounded_slice(label: &str, bytes: &[u8], max_bytes: u64) -> Result<(), String> {
    if bytes.is_empty() {
        return Err(format!("{label} is empty"));
    }
    if (bytes.len() as u64) > max_bytes {
        return Err(format!(
            "{label} is {} bytes, exceeding bounded limit of {max_bytes} bytes",
            bytes.len()
        ));
    }
    Ok(())
}

/// Validates bounded in-memory MDL/VVD/DX90.VTX/PHY bytes using the exact strict rules
/// required for rigid single-bone, single-skin static props (1..=8 standard LODs).
pub fn validate_source_bytes(
    input: &SourceModelBytes<'_>,
) -> Result<(ValidatedModel, ValidatedPhy), String> {
    check_bounded_slice("MDL", input.mdl, MAX_MDL_BYTES)?;
    check_bounded_slice("VVD", input.vvd, MAX_VVD_BYTES)?;
    check_bounded_slice("DX90.VTX", input.dx90_vtx, MAX_VTX_BYTES)?;
    check_bounded_slice("PHY", input.phy, MAX_PHY_BYTES)?;

    let validated_phy = phy::parse_and_validate_phy(input.phy)?;
    let validated_model = validate::validate_and_extract_model(
        input.mdl,
        input.vvd,
        input.dx90_vtx,
        validated_phy.checksum,
    )?;

    if let Some(ref mdl_sp) = validated_model.mdl_surfaceprop {
        if !mdl_sp.eq_ignore_ascii_case(&validated_phy.surfaceprop) {
            return Err(format!(
                "surfaceprop mismatch between MDL header ({mdl_sp:?}) and PHY text ({:?})",
                validated_phy.surfaceprop
            ));
        }
    }

    Ok((validated_model, validated_phy))
}

/// Restricted product interface: accepts bounded in-memory bytes, validates all strict static-prop
/// invariants, derives a deterministic editor-generated name under `models/rh_scaled/`, and emits
/// in-memory QC and SMD texts ready for an isolated StudioMDL++ compile.
pub fn prepare_editor_variant_source(
    input: &SourceModelBytes<'_>,
    normalized_source_path: &str,
    scale: f64,
    digest_hex: &str,
) -> Result<PreparedVariantSource, String> {
    if !scale.is_finite() || scale < MIN_SCALE || scale >= MAX_SCALE_INCLUSIVE {
        return Err(format!(
            "scale {scale} out of allowed editor range [{MIN_SCALE}, {MAX_SCALE_INCLUSIVE})"
        ));
    }

    let (source_model, source_phy) = validate_source_bytes(input)?;
    let out_name = validate::build_editor_output_model_name(
        normalized_source_path,
        digest_hex,
        &source_model.original_name,
    )?;

    let ref_smd_filename = format!("{}_ref.smd", out_name.file_stem);
    let phys_smd_filename = format!("{}_phys.smd", out_name.file_stem);
    let qc_filename = format!("{}.qc", out_name.file_stem);

    let ref_smd = export::build_reference_smd(&source_model, scale);
    let lod_smds = export::build_extra_lod_smds(&source_model, &out_name, scale);
    let phys_smd = export::build_collision_smd(&source_model, &source_phy, scale);
    let qc_text = export::build_qc_with_lods(
        &source_model,
        &source_phy,
        &out_name,
        &ref_smd_filename,
        &phys_smd_filename,
        &lod_smds,
    );

    Ok(PreparedVariantSource {
        out_name,
        qc_filename,
        ref_smd_filename,
        phys_smd_filename,
        qc_text,
        ref_smd,
        phys_smd,
        lod_smds,
        source_model,
        source_phy,
        scale,
    })
}

pub use verify::{check_studiomdl_output, verify_compiled_variant};
