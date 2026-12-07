# `qa-prop-variant`

Optional, standalone QA utility for validating a single known rigid `prop_static` asset (such as the tested map rope) by reconstructing conventional Source SMD and QC sources at a uniform scale for offline recompilation with `StudioMDL++`.

This tool is **not** a general model decompiler, **not** an automatic project converter, and does **not** claim support for arbitrary models or identical in-game behavior before compilation and testing.

## Why This Exists

After Facepunch disabled static prop physics scaling in the May 1, 2026 hotfix, `uniformscale` in BSP `sprp` v11 scales only the visual mesh while `solid=6` physics stays unscaled. Producing a genuine scaled static prop requires compiling a separate scaled asset (`.mdl`, `.vvd`, `.dx90.vtx`, `.phy`) with `StudioMDL++` rather than patching compiled binaries in place.

## Supported Narrow Static Class

Inputs are read-only and must match all of the following constraints, or the tool rejects them before writing any output:

- All four sibling files present for the same stem (`<stem>.mdl`, `<stem>.vvd`, `<stem>.dx90.vtx`, `<stem>.phy`), within bounded file sizes.
- Matching 32-bit checksums across MDL, VVD, DX90.VTX, and PHY.
- MDL v48 (`IDST`), VVD v4 (`IDSV`), DX90.VTX v7, and PHY with `solidCount == 1` and `VPHY` version `0x0100` (`modelType == 0`, `IVPS` compact surface).
- `STATIC_PROP` flag set and not `physics_only` (`prop_data` without `allowstatic 1`).
- Single root bone (`numbones == 1`, `parent == -1`, identity bind pose), single body part with a single model (`numbodyparts == 1`, `nummodels == 1`), single skin family (`numskinfamilies == 1`).
- Single LOD only (`lod_count == 1` across VVD and VTX, no material replacement lists); extra LODs are rejected rather than silently discarded.
- Single idle bind sequence/animation (`numlocalanim == 1`, `numlocalseq == 1`, no motion/movements, no external `.ani` / included models / pose parameters / IK chains / bone controllers).
- No flexes, attachments, eyeballs, or mouths.
- Valid original `$cdmaterials` directories and material names (no missing material paths, no invented shaders).
- Valid PHY text section containing a single `solid` block with a trusted ASCII `surfaceprop` identifier (no `ragdollconstraint`, `break`, `collisionrules`, or `fluid` blocks).
- Every IVP compact ledge must form a single connected, closed 2-manifold convex polyhedron with positive volume and finite bounds.

## Conventions & Transform

- Scale factor must be finite and within `[0.1, 1.0]` inclusive.
- Both render and collision positions are pre-scaled uniformly in SMD (no `$scale` directive in QC).
- IVP collision points (metres) are converted to Source units via `[ivp_x, ivp_z, -ivp_y] / 0.0254`.
- To invert `StudioMDL++`'s default SMD import rotation `(x, y, z) -> (-y, x, z)` and V-flip `1 - v`, SMD positions and normals are pre-transformed by `(y, -x, z)` and render UVs by `(u, 1 - v)`.
- Collision SMD preserves separate convex hulls by assigning smooth outward per-vertex normals within each hull and distinct per-hull UVs to prevent across-hull vertex welding.
- Output `$modelname` is restricted to a unique validated path below `models/rh_qa/` (at most 63 bytes for `studiohdr_t::name`).
- Packed materials/textures remain untouched under their original game paths.

## Usage

Build and run offline from the repository root:

```powershell
cargo run -p qa-prop-variant -- `
  --input qa_local/rope/<stem> `
  --out-dir <fresh_output_dir> `
  --scale 0.5 `
  --model-name rope_s50
```

Flags:

- `--input <stem>` (required): local stem for `<stem>.mdl`, `<stem>.vvd`, `<stem>.dx90.vtx`, `<stem>.phy` (a trailing `.mdl` is accepted and stripped).
- `--out-dir <dir>` (required): fresh output directory (must not exist yet or must be empty; existing files are never overwritten).
- `--scale <factor>` (required): uniform scale in `0.1..=1.0`.
- `--model-name <name>` (optional): output model name under `models/rh_qa/` (e.g. `rope_s50`, `rh_qa/rope_s50.mdl`, or `models/rh_qa/rope_s50.mdl`). Defaults to a sanitized `<stem>_s<scale>.mdl` under `rh_qa/`.

## Outputs

Written into `--out-dir` only after all validations pass:

- `<base>_ref.smd` — scaled render mesh and bind skeleton.
- `<base>_phys.smd` — scaled convex collision hulls.
- `<base>.qc` — `StudioMDL++` QC (`$modelname`, `$staticprop`, `$body`, `$surfaceprop`, `$cdmaterials`, `$sequence`, `$collisionmodel` with `$concave` and `$maxconvexpieces`).
- `<base>_report.txt` — summary of render triangles, materials, hull count, and original vs scaled bounds.

## Limits & Lead Verification

- This tool does **not** run `StudioMDL++` and does **not** emit compiled `.mdl`/`.vvd`/`.vtx`/`.phy` binaries.
- If `StudioMDL++` warns about convex decomposition or falls back to a single convex hull, the compiled result must be treated as **not validated**.
- Multi-LOD models, multi-skin models, multi-bodygroup models, ragdolls, animated props, and models with flexes or attachments are intentionally unsupported.
