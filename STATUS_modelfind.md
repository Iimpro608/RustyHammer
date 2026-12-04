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
- The stand-in failed when the game is on another disk than %TEMP% and the build folder (VPK hard links cannot
  cross disks; a gameinfo line to the VPK is ignored by GMod's vbsp — tested). `gameview::make` now tries, in
  order: %TEMP%/rh_gameview; `<Steam library>/rh_gameview` (beside `steamapps`, outside the game's tree);
  `<game disk root>/rh_gameview`; the build's work folder; and last %TEMP% with the VPKs copied. Junctions cross
  disks without admin rights, so only the VPKs need the same disk. A folder of ours on the game's disk is made
  only when reached and removed with the stand-in. The build window's note is left for when every way fails
  (full disk), and says so.
  Costs here (SSD, GMod's 6 VPKs, 888 MB): hard links 20 ms, 20 junctions 38 ms, whole stand-in 38 ms;
  copying the VPKs 1.1 s (warm cache, same disk; from a hard disk expect ~10 s) and 0.9 GB free in %TEMP%.
  Checks on a one-disk machine: `WF_GAME_OTHER_DISK=1` refuses links everywhere but on the game's disk,
  `WF_GAME_DISK_DIR` stands for the folders there; `nmlib.other_disk_checks()` asserts where each stand-in went
  (`WF_STANDIN_WANT=near|copy`) and that nothing is left.
- A loose .mdl whose .vvd / .vtx come from a package: parts are unpacked one by one, not by the .mdl's origin.

## Checks
- `cargo test --workspace` (release): green. `what_the_view_shows_the_build_finds` fails when `in_package`
  forgets foreign VPKs (tried).
- `scripts/checks/newmap_modelfind.py`, game compilers and tools++: green. The same check on the 0.9.1 exe:
  «Нет модели» for both whole models, empty static prop list, nothing in the pak.
- `newmap_addonpack.py`, game compilers and tools++: green.
- Game on another disk (`WF_GAME_OTHER_DISK=1`, game compilers): `newmap_modelfind` and `newmap_addonpack`
  green both with the stand-in on the game's disk (23–38 ms) and with the VPKs copied (0.2–1.2 s); nothing left.
- `assets_addons`, `assets_workshop`, `newmap_noproblems`: green. `newmap_workshop` on gm_construct_rainy: the draft
  leaked because the check moved a world block (4155, a wall slab): the untouched map builds clean (`--plain`), the
  published dev build 0c57136 leaks the same way at the same hole. A chunky world block (4589) on the outer shell
  leaked too, so the check now moves only `func_detail` blocks (never seal the map); with that the walk is clean
  (block 18555 moved, draft built, no findings). gm_bigcity not run.

## One icon, one function
- `icons::tests::one_icon_one_function` walks the command table, the tool rows (a row with a mode is its own
  function, a plain row is its command), the tool groups and every «Проблемы» kind; one icon for two functions
  fails. Allowed with a reason (`SAME_FUNCTION`): «Выровнять» ×7, «Зеркально» ×2, «Расставить поровну» ×2 (axes of
  one action), «Объекты игры» = its only tool, the catalogue, «Оптимизация» = «Что тяжёлое» (its command).
  A stale allowance fails too, and so does a plain tool row whose icon is not its command's.
- The same functions outside the tables got the new icons too: the build card (башня, клин, арка, править,
  приставная), «Проём…» and «Наклейка…» chips, the optimisation panel, «Править при свете» and «Ровный»,
  the Props/World tabs, the «С чего начать» forest and sky tiles, the «Оптимизация» mode.
- `icons::tests::no_two_files_draw_the_same`: no two files byte-equal or with the same drawing body.
- Found 21 icons serving more than one function (60 rows); 4 allowed, 17 resolved with 27 new drawings:
  tool_foliage, tool_ladder, tool_cutout, tool_decal, build_ramp, build_tower, build_arch, build_edit,
  terrain_new, terrain_image, act_props, act_hollow, act_merge, act_subtract, act_tie, act_ground_delete,
  view_heavy (also the «Оптимизация» group), view_limits, view_daylight, view_world, warn_no_model,
  warn_no_spawn, warn_spawn_stuck, warn_broken_link, warn_tilted_hinge, warn_portal, warn_lost_decal.
  Three takes each, picked on a sheet at 16/24 px beside neighbours.
- Not covered: the vector-only pairs drawn by one `paint_vector` arm (ToolBuild/BuildRoom,
  KindTerrain/ViewTerrain) have no files, so the file test does not see that they look alike; icons outside the four
  tables (cards, menus, modes, mechanisms) are not walked. Left as they were: «Готовый дом» and «Комната» share
  build_room on the build card; lesson pictures are vector-only (the ladder/decal lesson shows the stairs);
  `terrain.paint` uses the eyedropper. The file test compares text, not the rendered picture.

## Not covered
- A gma model whose files are all there and consistent that vbsp still refuses (seen: `models/sal/buffalo.mdl`,
  only `.sw.vtx`, refused even with `.dx90.vtx`): the words now say «на месте, но программа сборки её не приняла».
- A real second disk: this machine has one; the other-disk path is run through the switch above. Whether a
  Steam library root or a disk root takes a new folder without admin rights is not tried on a real D:
  (the copy covers both refusing).
- `no_model` is skipped while only the project folder and library packs are loaded (`file_count()` counts the
  game's index); a marker stays until the next rescan after a missing part is added.
- A model named `x.mdl.mdl`: `model_gap` names `x.vvd`. An addon that shadows a stock path is said «из игры».
- A second GMod install mounted by hand: its garrysmod VPK counts as stock and is not unpacked.
- The check reads «Проблемы» through `cmd problems` (fresh scan); the view marker and the «Проверить карту» row
  are not asserted.
