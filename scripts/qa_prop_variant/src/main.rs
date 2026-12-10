#![forbid(unsafe_code)]

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use qa_prop_variant::{
    MAX_MDL_BYTES, MAX_PHY_BYTES, MAX_SCALE_INCLUSIVE, MAX_VTX_BYTES, MAX_VVD_BYTES, MIN_SCALE,
    SourceModelBytes, export, validate, validate_source_bytes,
};

struct CliArgs {
    input_stem: String,
    out_dir: PathBuf,
    scale: f64,
    model_name: Option<String>,
}

fn usage() -> &'static str {
    "Usage: qa-prop-variant --input <model_stem> --out-dir <fresh_dir> --scale <0.1..=1.0> [--model-name <rh_qa_name>]\n\
     \n\
     Options:\n\
       --input <stem>        Local model stem for <stem>.mdl, <stem>.vvd, <stem>.dx90.vtx, <stem>.phy\n\
       --out-dir <dir>       Fresh output directory (must not exist or must be empty)\n\
       --scale <factor>      Uniform scale in [0.1, 1.0] inclusive\n\
       --model-name <name>   Optional output model name below models/rh_qa/\n\
       -h, --help            Print this help message"
}

fn parse_args() -> Result<Option<CliArgs>, String> {
    let mut args = std::env::args().skip(1);
    let mut input_stem: Option<String> = None;
    let mut out_dir: Option<PathBuf> = None;
    let mut scale: Option<f64> = None;
    let mut model_name: Option<String> = None;

    while let Some(flag) = args.next() {
        match flag.as_str() {
            "-h" | "--help" => return Ok(None),
            "--input" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--input requires a model stem argument".to_owned())?;
                input_stem = Some(val);
            }
            "--out-dir" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--out-dir requires a directory path".to_owned())?;
                out_dir = Some(PathBuf::from(val));
            }
            "--scale" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--scale requires a floating-point factor".to_owned())?;
                let parsed: f64 = val
                    .parse()
                    .map_err(|_| format!("invalid --scale value {val:?}"))?;
                scale = Some(parsed);
            }
            "--model-name" => {
                let val = args
                    .next()
                    .ok_or_else(|| "--model-name requires a name below models/rh_qa/".to_owned())?;
                model_name = Some(val);
            }
            other => {
                return Err(format!("unrecognized argument {other:?}\n\n{}", usage()));
            }
        }
    }

    let raw_stem = input_stem.ok_or_else(|| format!("missing required --input\n\n{}", usage()))?;
    let stem = raw_stem
        .strip_suffix(".mdl")
        .or_else(|| raw_stem.strip_suffix(".MDL"))
        .unwrap_or(&raw_stem)
        .to_owned();
    if stem.trim().is_empty() {
        return Err("--input stem must not be empty".to_owned());
    }

    let out_dir = out_dir.ok_or_else(|| format!("missing required --out-dir\n\n{}", usage()))?;
    let scale = scale.ok_or_else(|| format!("missing required --scale\n\n{}", usage()))?;
    if !scale.is_finite() || scale < MIN_SCALE || scale > MAX_SCALE_INCLUSIVE {
        return Err(format!(
            "--scale {scale} out of allowed range [{MIN_SCALE}, {MAX_SCALE_INCLUSIVE}] inclusive"
        ));
    }

    Ok(Some(CliArgs {
        input_stem: stem,
        out_dir,
        scale,
        model_name,
    }))
}

fn read_bounded_readonly(path: &Path, max_bytes: u64) -> Result<Vec<u8>, String> {
    let file = File::open(path).map_err(|e| format!("failed to open {}: {e}", path.display()))?;
    let meta = file
        .metadata()
        .map_err(|e| format!("failed to stat {}: {e}", path.display()))?;
    if !meta.is_file() {
        return Err(format!("{} is not a regular file", path.display()));
    }
    if meta.len() == 0 {
        return Err(format!("{} is empty", path.display()));
    }
    if meta.len() > max_bytes {
        return Err(format!(
            "{} is {} bytes, exceeding bounded limit of {max_bytes} bytes",
            path.display(),
            meta.len()
        ));
    }
    let mut buf = Vec::with_capacity(meta.len() as usize);
    let mut limited = file.take(max_bytes + 1);
    limited
        .read_to_end(&mut buf)
        .map_err(|e| format!("failed to read {}: {e}", path.display()))?;
    if (buf.len() as u64) > max_bytes {
        return Err(format!(
            "{} grew past bounded limit of {max_bytes} bytes while reading",
            path.display()
        ));
    }
    Ok(buf)
}

fn ensure_out_dir_empty_if_exists(out_dir: &Path) -> Result<(), String> {
    if out_dir.exists() {
        let meta = fs::metadata(out_dir)
            .map_err(|e| format!("failed to stat --out-dir {}: {e}", out_dir.display()))?;
        if !meta.is_dir() {
            return Err(format!(
                "--out-dir {} exists and is not a directory",
                out_dir.display()
            ));
        }
        let mut entries = fs::read_dir(out_dir)
            .map_err(|e| format!("failed to read --out-dir {}: {e}", out_dir.display()))?;
        if entries.next().is_some() {
            return Err(format!(
                "--out-dir {} is not empty; pass a fresh output directory (existing files will never be overwritten)",
                out_dir.display()
            ));
        }
    }
    Ok(())
}

fn prepare_fresh_out_dir(out_dir: &Path) -> Result<(), String> {
    ensure_out_dir_empty_if_exists(out_dir)?;
    if !out_dir.exists() {
        fs::create_dir_all(out_dir)
            .map_err(|e| format!("failed to create --out-dir {}: {e}", out_dir.display()))?;
    }
    Ok(())
}

fn write_new_file(path: &Path, content: &str) -> Result<(), String> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|e| format!("refusing to overwrite / failed to create {}: {e}", path.display()))?;
    file.write_all(content.as_bytes())
        .map_err(|e| format!("failed to write {}: {e}", path.display()))
}

fn run(cli: CliArgs) -> Result<(), String> {
    // Verify --out-dir is fresh before doing any writes (also re-checked atomically on write).
    ensure_out_dir_empty_if_exists(&cli.out_dir)?;

    let mdl_path = PathBuf::from(format!("{}.mdl", cli.input_stem));
    let vvd_path = PathBuf::from(format!("{}.vvd", cli.input_stem));
    let vtx_path = PathBuf::from(format!("{}.dx90.vtx", cli.input_stem));
    let phy_path = PathBuf::from(format!("{}.phy", cli.input_stem));

    let mdl_bytes = read_bounded_readonly(&mdl_path, MAX_MDL_BYTES)?;
    let vvd_bytes = read_bounded_readonly(&vvd_path, MAX_VVD_BYTES)?;
    let vtx_bytes = read_bounded_readonly(&vtx_path, MAX_VTX_BYTES)?;
    let phy_bytes = read_bounded_readonly(&phy_path, MAX_PHY_BYTES)?;

    let (validated_model, validated_phy) = validate_source_bytes(&SourceModelBytes {
        mdl: &mdl_bytes,
        vvd: &vvd_bytes,
        dx90_vtx: &vtx_bytes,
        phy: &phy_bytes,
    })?;

    let out_name = validate::validate_output_model_name(
        cli.model_name.as_deref(),
        &cli.input_stem,
        cli.scale,
        &validated_model.original_name,
    )?;

    let ref_smd_filename = format!("{}_ref.smd", out_name.file_stem);
    let phys_smd_filename = format!("{}_phys.smd", out_name.file_stem);
    let qc_filename = format!("{}.qc", out_name.file_stem);
    let report_filename = format!("{}_report.txt", out_name.file_stem);

    // Build all outputs completely in memory before touching disk.
    let ref_smd = export::build_reference_smd(&validated_model, cli.scale);
    let lod_smds = export::build_extra_lod_smds(&validated_model, &out_name, cli.scale);
    let phys_smd = export::build_collision_smd(&validated_model, &validated_phy, cli.scale);
    let qc_text = export::build_qc_with_lods(
        &validated_model,
        &validated_phy,
        &out_name,
        &ref_smd_filename,
        &phys_smd_filename,
        &lod_smds,
    );
    let report_text = export::build_report(
        &cli.input_stem,
        cli.scale,
        &out_name,
        &validated_model,
        &validated_phy,
        &ref_smd_filename,
        &phys_smd_filename,
        &qc_filename,
    );

    prepare_fresh_out_dir(&cli.out_dir)?;
    write_new_file(&cli.out_dir.join(&ref_smd_filename), &ref_smd)?;
    for lod in &lod_smds {
        write_new_file(&cli.out_dir.join(&lod.filename), &lod.smd_text)?;
    }
    write_new_file(&cli.out_dir.join(&phys_smd_filename), &phys_smd)?;
    write_new_file(&cli.out_dir.join(&qc_filename), &qc_text)?;
    write_new_file(&cli.out_dir.join(&report_filename), &report_text)?;

    print!("{report_text}");
    Ok(())
}

fn main() -> ExitCode {
    match parse_args() {
        Ok(None) => {
            println!("{}", usage());
            ExitCode::SUCCESS
        }
        Ok(Some(cli)) => match run(cli) {
            Ok(()) => ExitCode::SUCCESS,
            Err(err) => {
                eprintln!("error: {err}");
                ExitCode::FAILURE
            }
        },
        Err(err) => {
            eprintln!("error: {err}");
            ExitCode::FAILURE
        }
    }
}
