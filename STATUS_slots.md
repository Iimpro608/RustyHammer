# STATUS_slots — «Материалы модели»

Branch `slots`, worktree `wfedit-slots`, from `batch-next2` d6f014e. Design and reasons: `docs/MODEL_SLOTS_STUDY.md`
in the project root. Not checked in the game (no game run allowed yet).

## Done
- Card of a placed model: «Материалы модели» — one row per material the model shows in its skin (picture, name,
  «Заменить…», «Вернуть свой»), warnings for wall materials, other skins and a changed model (`ui/card.rs`
  `slots_block`). The material window offers materials made for models when asked from here (`faces.rs`
  `for_model`, `ui/matrow.rs` `ask_model`).
- Stored as keys of the prop, one per texture: `"rh_mat<k>" "<texture name>><material>"` (`slots.rs`). Port command
  `slot {ids, index, material}`; `list` shows `mats`. Water, sky, refracting glass and tool textures are refused.
  «Заменить модель…» (and any model change through `set`) drops the keys.
- Drawn in the view: `Kind::Model` carries the swaps; parts whose texture is swapped get the material
  (`editor.rs` `spawn_model_with`, `assets.rs` `model_material`).
- Build (plain maps): `plainbuild.rs` `slot_copies` makes a copy per model and set of swaps
  (`models/rh_slots/<stem>_<hash>.mdl`, first `$cdmaterials` folder its own, VVD/VTX/PHY as they are) with a
  material per swapped texture (a model material's own file, a VertexLitGeneric made from a wall material), points
  the compilers' map at them (`slots::retarget`) and puts them into the pak before the addon walk.
- Maps built by the generator (Вдовье поле): the build window says swaps do not reach the game (`buildjob.rs`).

## Checks (04.12)
- `cargo test slots`: 6 passed (3989 real models patched and read back, 130 with several skins, 413 with several
  folders).
- `scripts/checks/slots_card.py 1.0 / 1.25 / 1.5`: all ok (real clicks, Ctrl+Z/Y, save → reopen, diff only rh_mat).
- `scripts/checks/slots_build.py`: tools++ all ok, WF_TOOLSPP=none all ok, WF_BASE_EXE (d6f014e) no-swap compare
  all ok.

## Not done / known
- Multi-selection card (single prop only); hover highlight of the part.
- LOD replacement (`opt/lod.rs`) and `io set` change a model without dropping the keys: the swaps then stop fitting
  and the build skips them with a note.
- A VTX material replacement at some LOD is not swapped.
- Area builds pack copies of props outside the area too.
