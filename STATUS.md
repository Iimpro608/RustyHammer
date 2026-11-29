# wfedit: status on 2026-11-29

## Installed build

`target/release/wfedit.exe`, built from `main`. `maps_src/widows_field/build_hammer/open_wfedit.bat` starts it. The launcher picks `rusty-hammer.exe` first when one exists, and that file only appears after the `app` branch is merged.

What `main` has:
- **Stage 6a:**
  - structures are selected and moved as a whole, with the things inside them;
  - things carried by a structure go into its `move_structure` record (`ents`);
  - a free turn is written through face corners with 4 decimals;
  - the ghost of a stale edit shows through walls.
- **Stage 6b: the «Грани» tool (G):**
  - pick faces; the material browser with previews, search, this map's materials and recent ones;
  - shift, scale and turn of the texture; fit, world or face alignment, justify;
  - eyedropper (Alt+click).
  - With no face picked, «Сменить…» paints every side of the selected brushes.
  - The brush card has a button that opens the tool; in Простой mode that button is the only way in.
- **Fixes from the review of 37aef68** (`../CODEX_REVIEW.md`):
  - **#1**: a class change, for example prop_static to prop_dynamic, is one change record, not a removal (`edits.py`).
  - **Replay**: additions survive removal of the last original entity (`owner_edits.py`).
  - **#4**: a failed edits.py run leaves the editor unsaved (status `unrecorded`, title «правки не записаны»). The forget list stays for the retry. «Сохранить и выйти» quits only after a recorded save.
  - **#3**: undo/redo after a save brings a deleted brush back into its own entity. If that entity is gone from the file, the step is refused and stays in place.
  - **#2**: the autosave offer and restore include brushes.
  - **#8**: checkpoints keep brushes and the file fingerprint:
    - against the same file, brushes are restored;
    - after a save, a checkpoint holding brushes is refused (force restores the things only);
    - a points-only checkpoint after a save says that brushes were not touched.
  - **#7**: replacing a model (catalogue «Заменить»):
    - only props are changed; others are skipped and reported;
    - a model without $staticprop turns prop_static into prop_dynamic;
    - a skin out of range is reset to 0;
    - the selection is captured when you click;
    - replacement mode stays open until the change succeeds.
- **edits.py:**
  - brushes are compared by their texture axes too, so a texture-only edit gets saved;
  - a brush that is both moved and recoloured is saved as `replace_solid`.

The Python files `maps_src/widows_field/gen/owner_edits.py` and `build_hammer/tools/edits.py` live outside this repository. Their changes are not in git.

## Branches

The merge state of `ux`, `app`, `build` and `light` is in the last section of this file.

## Known problems

- **Leftover from #3:** a brush deleted, saved, then brought back by undo is saved as `remove_solid` plus `add_solid`. The geometry is right, but the pair does not cancel out.
- **Texture comparison:** the new texture-axis check in `same_solid` has not been tried on a file saved by Hammer itself. If Hammer rounds the axes differently, untouched brushes would show up as changed. The shift tolerance is 0.05 texel.
- **Open review items (`../CODEX_REVIEW.md`):**
  - #5 and #6 (minimap) belong to wf-ux;
  - #9–#29 are open: #11 save/build race, #12 recovery identity after Open, #13 VMF grammar and escaping, #14 small edits under the 0.1 tolerance, #15 property cache keyed by selection size, #16 2D box ignores layers, #17 hash of named structures after a free turn, #18 one brush entity split on replay, #19 «only mine», #20 main-thread stalls, #21 thumbnail and catalogue staleness, #22 forget is not undoable, #23 stale BVH publication, #23a parallel ray miss, #24–#29 smaller UX and protocol gaps.

## Where to resume

- **Stage 6c** (not started): box by drag, face resize, vertex/edge move with a convexity check, clip, hollow, primitives, func_detail by default, tie to entity / move to world. Verify through `input` and with vbsp++ on a small test map.
- **Then:** the 6d cost estimate, and the icon batch from the lead.
- **New icon ids from 6b** (vector placeholders, no frame): `tool_faces`, `act_eyedrop`, `act_fit`, `act_align_world`, `act_align_face`.
- **Regression scripts** are in the session scratchpad and may be gone: ovl.py, hd.py, simple.py, fc.py (faces), codex1.py, cx34.py, cx8.py, cx2.py, cx7.py, brush_rt.py, carry.py. They run against a sandbox copy on control port 27735, never against the owner's files.

## Merge state (06:06)

- `ux` 5b02171 is merged into `main` (ceafeed). Build and cargo test 28/28 pass. The regression scripts simple.py and fc.py pass, while ovl.py and hd.py fail: «click on two markers opens the list», and «hover plane xy» / «xy square» moving along z. wf-ux has been asked whether the scripts are just out of date after their redesign or this is a regression.
- `app` 7943cb9 is not merged. It renames the exe to rusty-hammer.exe, moves the data folder to %LOCALAPPDATA%/RustyHammer and adds the start screen. That is too large for the last window; merge it next session and run the regressions afterwards.
- `build` and `light` have no commits beyond main.
