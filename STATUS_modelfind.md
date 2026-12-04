# modelfind — models the editor shows go into the build

Branch `modelfind` from `batch-next2` (1c1a8f7), copy `wfedit-modelfind`, target dir `target-modelfind`.

## Cause (tester's «Нет модели …», release 0.9.1 = 26b1add)
- 0.9.1 unpacks a workshop .gma model the map uses into `<work>/.rh_addon_models`, but passes that folder only to
  tools++ (`-insert_search_path`). The release ships without tools++, so the game's own vbsp runs with
  `-game garrysmod` alone and reads only that folder, its VPKs and its `addons/*`: every static prop whose model is
  only in a .gma is dropped («Error loading studio model STATIC …» → «Нет модели …»). The window shows five such
  lines at most. «Модели мастерской: 119 файлов» is counted from the editor's references, not from vbsp.
- Reproduced with GMod's `bin/vbsp.exe` on a box map with `models/aoc_architecture/statue_crusader01.mdl`
  (only in `cache/workshop/754059901.gma`): as 0.9.1 runs it — error, empty static prop list; through a stand-in
  game folder (as batch-next2 runs it) — in the BSP; vbsp++ with the search path — in the BSP.
- batch-next2 already gives the game's compilers the stand-in (`gameview`), so the main case is fixed there.

## Left on batch-next2, fixed here
- Models from a VPK the project mounts (another game) were shown but never unpacked for the compilers:
  `Vfs::in_package` now also takes a non-stock VPK. One lookup for both: `unpack_models` reads every part
  through the same `Vfs` the view draws with (`UNPACKED_PARTS`, the same parts as `model::load`).
- A model whose .mdl is there and .vvd / every .vtx is not: drawn as a box, dropped by the build with the false
  words «её файла нет ни в игре». Now «Проблемы» lists it per thing (`no_model`, marker in the view, which file and
  «из дополнения «…»»), «Проверить карту» has a row (`broken_model`), and after a build vbsp's line about a model
  the editor reads says what is wrong with it (`refused_model`).
- The stand-in fails when the game is on another disk than %TEMP% and the build folder (VPK hard links cannot cross
  disks; a gameinfo line to the VPK is ignored by GMod's vbsp — tested). Not fixable without writing on the game's
  disk; the build window now says so and what to do (build folder on the game's disk).

- A loose .mdl whose .vvd / .vtx come from a package: parts are unpacked one by one, not by the .mdl's origin.

## Checks
- `cargo test --workspace` (release): green. `what_the_view_shows_the_build_finds` fails when `in_package`
  forgets foreign VPKs (tried).
- `scripts/checks/newmap_modelfind.py`, game compilers and tools++: green. The same check on the 0.9.1 exe:
  «Нет модели» for both whole models, empty static prop list, nothing in the pak.
- `newmap_addonpack.py`, game compilers and tools++: green.

## Not covered
- A gma model whose files are all there and consistent that vbsp still refuses (seen: `models/sal/buffalo.mdl`,
  only `.sw.vtx`, refused even with `.dx90.vtx`): the words now say «на месте, но программа сборки её не приняла».
- The cross-disk case could not be reproduced: this machine has one disk.
- `no_model` is skipped while only the project folder and library packs are loaded (`file_count()` counts the
  game's index); a marker stays until the next rescan after a missing part is added.
- A model named `x.mdl.mdl`: `model_gap` names `x.vvd`. An addon that shadows a stock path is said «из игры».
- A second GMod install mounted by hand: its garrysmod VPK counts as stock and is not unpacked.
- The check reads «Проблемы» through `cmd problems` (fresh scan); the view marker and the «Проверить карту» row
  are not asserted.
