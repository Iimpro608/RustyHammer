# STATUS_slots — «Материалы модели»

Branch `slots`, worktree `wfedit-slots`, from `batch-next2` d6f014e. Design and reasons: `docs/MODEL_SLOTS_STUDY.md`
in the project root.

## Done
- Card of a placed model: «Материалы модели» — one row per material the model shows in its skin (picture, name,
  «Заменить…», «Вернуть свой»), warnings for wall materials, other skins and a changed model (`ui/card.rs`
  `slots_block`). The material window offers materials made for models when asked from here (`faces.rs`
  `for_model`, `ui/matrow.rs` `ask_model`).
- Stored as keys of the prop, one per texture: `"rh_mat<k>" "<texture name>><material>"` (`slots.rs`). Port command
  `slot {ids, index, material}`; `list` shows `mats`. «Заменить модель…» and any model change drop the keys.
- Drawn in the view: `Kind::Model` carries the swaps; parts whose texture is swapped get the material
  (`editor.rs` `spawn_model_with`, `assets.rs` `model_material`); `ModelInfo` has the texture table and per-part
  texture index.
- Build: `plainbuild.rs` `slot_copies` makes a copy of each swapped model (`models/rh_slots/<stem>_<hash>.mdl`, first
  `$cdmaterials` folder its own, VVD/VTX/PHY as they are) with a material per swapped texture (a patch of a model
  material, a VertexLitGeneric made from a wall material), writes them to the work folder on the compilers' path,
  points the compilers' copy of the map at them (`slots::retarget`) and puts them into the pak before the addon walk,
  which then brings what they name.

## Checks
- `cargo test slots` — see the run log below.
- `scripts/checks/slots_card.py` — real input in the card.

## Next
- See the final report.
