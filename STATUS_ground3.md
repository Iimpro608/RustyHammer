# Ground choices as in «Новая карта» (`ground3`): status

Branch `ground3` from 99771f2 (lessons2, newmap2, things3, ground2 merged), worktree `wfedit-ground3`.

## The complaint
«Материал всей земли» and «Положить землю…» offered four chips (Трава, Земля, Грязь, Камень) and «Свой…»;
«Новая карта» offers six picture tiles: Трава, Земля, Грязь, Песок, Камень, Снег, and «Свой…». Песок and Снег
were missing on a map.

## Done
- `ui/newmap.rs`: the «Земля» row is one function, `ground_row`, used by the new map card, the ground card and
  «Положить землю». Same tiles (game texture, colour without the game), same order (`GROUNDS`), same labels.
  In a narrow panel the tiles wrap into rows of equal count (4 + 3); in the new map card nothing changes.
  The tile pictures are one shared set (`PICS`), read from whatever content the row is drawn with.
- `app/newmap.rs`: `ensure_own` writes a ground's own blend into a content folder, keeping a file already there;
  `write_own` of a new map goes through it. `preset_of` tells which ready ground a material is (a stock one by
  name, an own blend by `rh_<map>/ground_<key>`).
- `groundsel.rs`: requests carry `ground` (a key of `GROUNDS`) besides `material`. Песок and Снег: the blend is
  looked for among the map's own resources (any `rh_*/ground_<key>`), else written as `<own folder>/ground_<key>`
  into the map's resources folder (the project's `content`; for a map with no project the private project's,
  which is `content` beside the map) — exactly where and how «Новая карта» writes it; then the resources are
  read again and the material is used. Alpha of the ground as in «Новая карта» (255 for own blends).
  «Свой…» is the ordinary material window through `matrow::ask`, as before; in «Положить землю» it closes the
  question and lays the picked material. A lit own-blend tile can be clicked again: a map copied from another
  carries that map's blend name with no file of its own, the click gives it its own.
- `collab/client.rs`: Песок/Снег on the ground is not shared in a joint session (the file would be missing for
  the others), with the usual «пока не работает» text.
- `content/mod.rs`: `rescan` and `own_name` visible to the crate.
- `scripts/checks/tgs.py`: tiles by key; new stage `snow` (Снег via the card on the new map: one step, every
  piece `rh_pole/ground_snow`, the VMT beside the map, chosen again — same file, no second one; reopen — still
  the blend and the file; a copy of the map in a folder with no project — its own `rh_bare_field/ground_snow` in
  `content` beside it, no project file made); `lay` lays Песок and checks the own blend at alpha 255 and its file;
  `open` checks the sand survives the reopen.

## After review (second commit)
- The blend goes into the resources folder of the map's file as it is now: the project is found again from the
  absolute path, so after «Сохранить как» into another folder the file lands beside the new map and the content in
  memory reads that folder from then on. A relative path never puts `content` beside the settings.
- Only that map's own `<own folder>/ground_<key>` is used: two maps with no project in one folder each get theirs.
  The file is checked on disk, the resources are read again when disk and memory disagree.
- The VMT is created only if absent (create_new), never replaced. `names.json` that cannot be read is left alone
  (the name is skipped); updates go through a temporary file.
- A material that comes (back) is loaded and the chunks drawn with the stand-in take it (`brushes::material_arrived`).
- «Свой…» refuses `tools/*` as «Новая карта» does; a picked `rh_*/ground_*` is refused in a joint session too.
- Tile pictures: one reader and cache per content, so the new map card and the ground card don't replace each other.
- Checks: `cargo test --release` 644/0 (new `names_file_is_kept_when_unreadable`); tgs 56/0 at 1.0 (two draft
  builds), 54/0 at 1.25 and 1.5 (new: second projectless map in one folder, «Сохранить как» into another folder,
  nothing in the settings folder); t1 8/0, tnm 37/0, ux_lesson_ground 16/0 at 1.0.

## Lessons with a setup (third commit)
- ux_lesson_faces, ux_lesson_game and ux_lesson_house2 went red after the merge: their setup (a wall, a room)
  ran in the frame the map came in, before the ground probe's surface (built in the background) was ready —
  «урок: шаг не показать: no ground at a», no wall and no house, and the game lesson's first step («сохранить»)
  counted at once on the untouched map. The new ground systems changed the order systems run in, which exposed it.
- Fix: a lesson starts (and runs its setup) only once `Brushes::ground_ready()`.
- faces 14/0, game 13/0, house2 29/0, ground 16/0, tgs 56/0 at 1.0; cargo test 644/0.

## Known limits
- Undo takes the map back; a VMT already written stays in the resources folder (as with «Новая карта»).
- In a joint session Песок/Снег on the ground is refused with the usual text (the others would lack the file).

## Checks
- `cargo test --release`: 643 passed, 0 failed (new: `groundsel::tests::ground_choices_are_the_new_maps`,
  `app::newmap::tests::own_blend_is_written_once_and_known_by_name`).
- `tgs.py`: 53/0 at 1.0 (with both draft builds), 51/0 at 1.25, 51/0 at 1.5; card and both questions without cut
  or overlapping text at all three. `t1` 8/0, `tnm` 37/0, `ux_lesson_ground` 16/0 at 1.0.
- Frames at 1.0 and 1.5: the card shows seven tiles in two rows (4 + 3) with the game textures, the chosen one
  lit; «Положить землю» the same row; snow and sand show on the ground after reopen.

## Next
- Hand the branch to the merger.
