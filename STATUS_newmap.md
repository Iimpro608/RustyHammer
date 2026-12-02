# Branch newmap: status

Branched from `integration` (a33ed89).

## Done

1. **«Новая карта»** (`src/app/newmap.rs`, `src/ui/newmap.rs`). Start screen button «Новая карта…» under «Открыть карту…» (mark `start:new`) and «Файл → Новая карта…» (`file:new`) open one card: name, size (Малая 4096 / Средняя 8192 / Большая 16384), ground (6 swatches of GMod's own hl2_misc materials), time of day (Ночь / Сумерки / День), «Создать» (Enter) / «Отмена» (Esc). On short windows the tiles get lower so the card fits at scale 1.5 on 1600×900.
   - Writes `<maps>/<stem>/<stem>.vmf` (name transliterated to latin, `_2`… when taken; maps folder WF_MAPS_DIR or Documents/RustyHammer/maps) and `<stem>.rhproj` beside it (game through Steam, output `out`).
   - The VMF: ground squares of 512 (power 3, flat displacement on a 64-deep world brush, nodraw sides, shared corners), sky shell of five toolsskybox slabs plus a nodraw floor around the ground with head-room (3072 / 4096 / 6144), worldspawn skyname, light_environment, env_fog_controller, shadow_control, info_player_start at 0 0 8.
   - A recent-list entry with a first view from above a corner is written, then the file opens through `AppReq::Open` in the plain mode.
   - Control command `new_map` (name, size, ground, time, dir, force, dry).
2. **Build of a plain map** (`src/plainbuild.rs`, hooks in `buildjob.rs`). «Собрать» on a map that is not the working copy runs vbsp, vvis, vrad straight from the editor (no edits.py), below-normal priority, `-threads 6`, compilers from the project, else tools++ beside the editor, else the game's bin; `-game <gmod>/garrysmod`, the project's folder mounts as `-insert_search_path` for the ++ tools. Draft: `vvis -fast`, `vrad -ldr -fast -bounce 2 -noextra -fastambient`. Output WF_OUT_DIR/<stem> in tests, else the project's output. Leak and errors explained in the job window like the working copy's.
   - Modes as for the working copy: «Черновик», «Область», «Полная». «Область» (around the camera or the selection, radius slider) cuts the map in the editor (`plainbuild::cut_area`): brushes and things that reach into the box, whole-map entities (sun, fog, shadow, tonemap, color correction) moved inside it, a spawn at the camera, the 3D sky camera dropped, six toolsskybox walls around; then vbsp/vvis -fast/vrad draft.
   - «Положить в игру» (copies the BSP to `<game>/maps/<stem>.bsp`, a stage «В игру») and «Открыть в игре» (after it, or the «Открыть в игре» button of a finished build) are off every time the dialog opens; the dialog names the target and «заменит …» when a map lies there, and says «Не проверено в игре». WF_INSTALL_DIR moves the target, WF_LAUNCH_DRY stops the game start at a dry run: the checks use both, the real game folder is never touched and the game never started.
3. **«Настройки сборки»** (`src/ui/buildset.rs`): game, vbsp/vvis/vrad with where each came from, mounts (VPK/GMA marked as unseen by the build), output folder; a red Russian line per missing thing and «Найти…» (project pick dialogs). Opened from «Файл» (plain maps) and from the build dialog, which names what is missing and keeps «Собрать» off until it is found. Control command `build_settings` (show).
4. **«Границы мира»** (`src/bounds.rs`, `src/ui/bounds.rs`). «Файл → Границы мира…» opens a window with the map from above and from the side: the playable box (inside of the sky shell) in gold, the engine's ±16384 in red, where things stand in grey. Dragging the west/east/north/south knobs moves that edge by ground squares of 512, the sky knob moves the sky in steps of 256; the six shell slabs are rewritten and ground squares added (flat, the map's ground material) or removed along the edge; one drag is one undo step («Границы мира»). An edge never closes over things or passes ±16384, and says why. While the window is open the 3D view draws both boxes and the flat 2D views draw them too. «Лимиты движка → Размер карты» now has a live estimate (farthest brush corner or entity). Maps without a «Новая карта» shell get the box shown, not moved. Control command `bounds` (show, lo, hi, top, stroke).
   - Removed ground squares leave the 3D view: integration now keeps every brush, terrain too, as its own piece (`scene.rs`), which replaced this branch's own chunk-key fix in the merge.
   - New ground squares carry the edge on: each vertex takes the height of the nearest old square at the same power, so there is no step; the material is the one of the square they grow from.
5. **«С чего начать»** (`src/ui/starter.rs`): five tiles over a plain map that has only what «Новая карта» made: «Слепить рельеф» (terrain brush), «Налить воду» (water drawing), «Посадить лес» («Растения»), «Построить дом» («Строить», room), «Настроить небо и туман» (wf-world's «Мир» window, `Cmd::WorldPanel`). They step aside while a tool works, something is selected, or «Мир» / «Границы мира» is open, are gone once the map has a thing of its own, «Убрать» hides them for the session.
6. **Times of day = «Мир» weathers.** Ночь/Сумерки/День of the card take light, ambient, sun height, fog and shadow from `crate::world::PRESETS` (moon_night / dusk / grey_day); only the sky name and card colour stay in `TIMES`.
7. **«Рельеф из карты высот»** (`src/heightmap.rs`, `src/ui/heightmap.rs`). Opened by «Из картинки высот…» in the «Новая карта» card (after the map is up), by «Земля → Из картинки» and the palette (`terrain.image`). PNG 8/16 bit (colour read as grey) or RAW 16-bit square. The picture is sampled once into one vertex grid over all ground squares (bilinear), so neighbouring squares share edge heights; power 2–4 by the picture's detail, squares stay 512. A shaded 3D look turns by dragging; «Высота гор» Низкие/Средние/Высокие (256/768/2048) and a slider up to the sky minus 256; «Сгладить» Нет/Немного/Сильно (3×3 passes 0/2/6); «Участков рельефа X из 16 384», refused over the limit. «Создать» replaces the ground squares, one undo step «Рельеф из картинки»; then «Авто-краска →» takes the terrain tool's auto brush (wf-terrain). «Сохранить высоты в картинку…» writes a 16-bit PNG at the ground's vertex grid, black = ground level, white = the highest point, and keeps that height in the PNG (text chunk «RustyHammer height»): taken back in, the picture fills «Высота гор» by itself and rebuilds the same ground. Control command `heightmap` (info, load, set, create, export, sample, pick, pick_result).

8. **Maps made elsewhere** (`src/doc.rs`, `src/foreign.rs`, `src/ui/foreign.rs`). A survey of 17 VMFs on this disk (game Hammer examples, VMF crate samples, BSPSource decompiles, Hammer++ saves up to 37 MB): every file that is a map opens in 3–6 s, saves untouched byte for byte, and an edit of one entity and one brush leaves every other byte as it was. A changed entity is now written back into its own block (only changed values, removed lines, new keys after the head), so keys Hammer wrote after `connections`, odd spacing and unknown children stay. A note «Неизвестное, сохранено как есть» (top left of the view, «Что именно?» / «Понятно») lists what the editor neither draws nor edits: func_instance contents, info_overlay, infodecal, Hammer-hidden things, Hammer groups, entities without an id, cordon frames (the empty `cordons` block every map has does not count) and other blocks (Hammer++ `*_plus`). Maps made by «Новая карта» get no note. Control command `foreign` (close).
9. **Visgroups in «Слои»** (`src/visgroups.rs`). A Hammer map's visgroups appear under «Группы из Hammer» in the «Слои» menu with their colour, nesting and size; a switch hides the group's things and brushes (brush entities by their brushes) in the view only, like Hammer's eye; a child turned on inside a switched-off parent brings the parent on and keeps the siblings off; «Показать всё» turns them all on. The file is not touched. Control command `visgroups` (list, hide, show, only, all).
10. **First view of a map without info_player_start** (`src/main.rs` `overview`, `frame_overview`, `frame_box`, `refit_overview`; `src/scene.rs` `SPAWN_CLASSES`; `src/sky3d.rs` `room_box`). The view stands at info_player_start, else at info_player_deathmatch, info_player_terrorist, info_player_counterterrorist or info_player_teamspawn (DM, TTT, CS:S, TF2 maps). Without any of them: from the south-west, 40° down, over the box of all brushes and terrain (displacements count), without tool brushes and without the 3D sky room around sky_camera; the distance is fitted to height and width so every corner lands inside the 3D view, and the box's middle is the view's middle (the eye moved sideways, the panels taken into account). Opened from the start screen, the first frame still has the start screen's layout: for 3 s the overview is framed again once the map's panels are up, unless the camera was moved. `status` reports `camera_view` (field of view, window size) for the checks.
11. **«С чего начать» under a modal card**: the tiles are off the screen while egui has a modal layer (the «Новая карта» card is an `egui::Modal`, which the window test did not see). Clicks under the card were already blocked by egui; the tiles were drawn under the dimmed backdrop.

## Checks (scripts/checks, sandbox scratchpad/sbnew, ports 27940–27959)

- `newmap_create.py [scale]`: card through input, file, plain mode, recent list, project file, contents. Passes at 1.0 and 1.5.
- `newmap_flow.py [scale]`: create → «Рельеф» dab → light (L + click) → Ctrl+S → File → Закрыть → recent card → «Собрать» → Черновик → BSP read back (64 displacements, sky faces, skyname, spawn/sun/fog/shadow entities, lightmaps, world lights, spawn on the ground; vbsp log without leak). Passes at 1.0 and 1.5; the small map builds in about 1 s.
- `newmap_bsp.py`: BSP lump reader used by the flow.
- Unit tests `app::newmap::tests`.

- `newmap_sizes.py`: medium and large maps build as drafts (2 s / 4 s), every displacement in the BSP.
- `newmap_settings.py [scale]`: game and vbsp pointed nowhere, reasons in the build dialog, «Настройки сборки…», red lines and «Найти…», answers through `project pick_result`, then the draft builds. 1.0 and 1.5.
- `newmap_bounds.py [scale]`: File → «Границы мира…», drag east (+2048, 96 squares, one undo, limits reach 4112), north (−1024, 72 squares), sky up, west stops at the things with the reason, Ctrl+Z, save, draft without leak, every square in the BSP. 1.0 and 1.5.
- `newmap_heightmap.py [scale]`: card «Из картинки высот…» opens the window on the new map; a generated 16-bit ramp + hill picture; preview turned by a drag; height tiles and slider, smoothing; 64 of 16 384; «Создать» = one undo step, heights at 7 grid points within 1 unit; «Авто-краска»; «Земля → Из картинки»; export 129×129 holds the heights; Ctrl+Z flat; the export rebuilds the same ground (0.00); save, draft without leak, 64 displacements in the BSP. 1.0 and 1.5. Dialogs answered through `pick_result`.
- `cargo test`: `heightmap::` (picture rows, ramp ground vertex by vertex, refusal over the limit), `newmap::times_are_world_weathers`.
- `newmap_buildmodes.py [scale]`: the three modes offered, «Положить в игру» / «Открыть в игре» off and «Открыть» locked until «Положить» is ticked; «Область» + both: cut (50 brushes in the box), sealed, no leak, one spawn at the camera, copied into the sandbox install folder (bytes equal), the game start stopped at the dry run; next dialog off again and knows the file is there; «Полная» into the game only, then the «Открыть в игре» button; the real game maps folder unchanged. 1.0 and 1.5.
- `newmap_foreign.py`: the survey table (opens, seconds, entities, untouched save, edit touches only its own blocks, displacement powers, visgroups, instances, overlays/decals, cordons, hidden, groups, entities with the generic icon, what the note lists). Exits nonzero on any data change.
- `newmap_foreign_ui.py [scale]`: rp_duskfall copy: the note with overlays/decals/cordons, «Что именно?», «Понятно»; 86 groups; the top group off hides 51 things and 761 brushes in 0.2 s; Chapel back on brings the parent on, siblings off; no unsaved mark; saved under a new name = the original byte for byte. 1.0 and 1.5.
- `newmap_starter.py [scale]`: the tiles are off the screen under the «Файл → Новая карта…» card, a click where a tile stood changes nothing, Esc brings them back; each tile opens its tool through a click; tiles hide while working and under «Мир» / «Границы мира», return after Esc, go when a crate is placed, back after undo, «Убрать». 1.0 and 1.5.

- `newmap_overview.py [scale]`: small sandbox maps written by the check: a tower 8000 high (every box corner inside the 3D view), terrain only in a tool shell (the ground inside the view and over 35% of its width, not at the default place), a playable part plus a sky room around sky_camera (the editor finds that room; the playable part inside the view, centred on it, over 35% of its width; the room out of the view), the same with info_player_deathmatch and info_player_teamspawn (the view at the deathmatch spawn, eye height, its yaw). 1.0 and 1.5 pass; the published build 6e62143 fails 8 of them.

## Checks of the batch 41c84a0 (2026-11-30)

Run one by one on the release exe of 22a9cb1 (41c84a0 merged with integration), checks as in 09eb4df, sandbox scratchpad/sbnew:

| check | 1.0 | 1.5 |
|---|---|---|
| newmap_buildmodes | ok (24) | ok (24), the dialog fits, shot nmbm15_dialog_area.png looked at |
| newmap_heightmap | ok (24) | ok (24), height from the picture 579, shot nmh15_reload_height.png looked at |
| newmap_foreign_ui | ok | ok |
| newmap_foreign | OK, 17 files | — |
| newmap_flow | ok | ok |
| newmap_starter | ok | ok |
| newmap_bounds | ok | ok |
| newmap_create | ok | ok |
| newmap_settings | ok | ok |
| newmap_sizes | ok | — |

- 09eb4df fixes two checks: they counted the empty `cordons` block every Hammer map has; the editor (rightly) does not list it.

## Batch after the folder move (2026-11-30)

Release exe of the newmap branch merged with integration f0fcf5b, sandbox scratchpad/sbnew. `cargo test --release`: 158 passed, 0 failed.

| check | 1.0 | 1.5 |
|---|---|---|
| newmap_grounds (new) | ok (14): the six grounds against the game's material files; grass on screen [77,85,52] | ok (14), [79,86,52] |
| newmap_bounds | ok (19), grass alpha 255 kept on grown squares | ok (19), nmb15_3d.png looked at |
| newmap_heightmap | ok (25), grass alpha 255 on squares from the picture | ok (25) |
| newmap_buildmodes | ok (28): «Область» spawn on the ground (z 8 under a camera at 1400), BSP spawn there; «Щадящий режим»: vbsp/vrad seen at idle priority with `-threads cores/4` | ok (28), nmbm15_dialog_full.png looked at |
| newmap_foreign_edits (new) | ok (30): rp_duskfall 36.8 MB and complex.vmf, move/delete/add of a prop and a brush (world and func_detail) touch only their block | ok on complex.vmf, names no longer overlap |
| newmap_foreign | OK, 18 files, m.vmf with a `//` line opens, saves byte for byte, edits stay in their blocks | OK |
| newmap_foreign_ui | ok | ok |
| newmap_pace (new) | ok: the next command answers within 1 s after a new map, an open of rp_duskfall and a save; the picture is still written | ok |
| newmap_flow / starter / create / settings / sizes | ok | ok |

- Grounds: «Трава» was BLENDDIRTGRASS001A at alpha 0, which shows nature/dirtfloor012a (dark dirt). It is written at 255 now (dirtfloor006a, green). The other five show their own texture at 0 (or are not blends). Heightmap and bounds copy the ground's alpha onto new squares. wf-terrain needs no change.
- Slow opens in a series: after every new map, open of another map and save, the start screen's picture (a 960×540 shot) waited 3 s for the scene to warm up (8 s offscreen) inside the command queue, and every command waited behind it; under load longer. It is now taken beside the queue. rp_duskfall 1.6–1.9 s per open in a series of four (was 4.6–11 s), the small map 0.2–0.3 s (was 2.8–3.4 s). Once, under other builds, an open took 24 s with the loader at 1.3 s: the main thread was held 21 s between the scene build and the catalogue pass; not reproduced in 12 more opens, cause not found.
- tools++ is found again at RustyHammer/toolsplusplus (copied there after the move): proven without any override from the published builds/dev/20261130-113838-2267432 and from the worktree exe, vbsp.log starts «Breadworks - vbsp++». Without tools++ and without a compiler set in «Настройки сборки» the build window now says that toolsplusplus is missing; the game's own vbsp is used only when chosen there (it refuses several stock skies). `WF_TOOLSPP` can name another tools++ folder; the checks no longer set it.
- Opening «Собрать карту» closes the window of the last finished build (buildmodes asserts it).

### Grounds the game has no blend for: the map's own blend (2026-11-30)

- «Камень» is NATURE/BLENDROCKDIRT008C at 255 (cliffface002a); BLENDROCKDIRT008A is LightmappedGeneric cliffface001a and drew as stripes.
- «Снег» and «Песок» get their own WorldVertexTransition file in the project content, `content/materials/rh_<slug>/ground_<key>.vmt`, stock textures only. Snow is dirtfloor012a | snowfloor001a. Sand is dirtfloor004a | sandfloor009a; BLENDSANDSAND008A's second texture is grass-like, so its path showed nothing (B6-14). The squares are at alpha 255, and «Тропа» or the brush paints toward 0. The file is titled with the ground's label in `content/names.json`, and the surface label shows «Рельеф · снег».
- The pack stage packs the file into the BSP. No vtf of ours goes in.
- `GroundPreset.own` is the general way: any ground without a usable stock blend names two stock textures there.

| check | 1.0 | 1.5 |
|---|---|---|
| newmap_grounds | ok (25): own blends, a single file plus names.json, both textures in the game | ok (25) |
| newmap_ownblend (new) | ok (18): new map by input, «Рельеф · снег/песок» under the cursor, «Черновик» exit 0, the vmt in the BSP pakfile byte for byte, still named after save/close/reopen | ok (18), sand15 card/built/reopen looked at |
| wf-terrain tpn.py sand snow (my exe, own port) | ok: 23/23 inside, 0 stray, colour diff sand 50, snow 224 | ok with pixel scaling in a copy (sand 48, snow 220); their tpn.py samples logical coords on a physical-pixel shot, reported to wf-terrain |

- nmlib port guard: a port answers only when the editor's log shows its own pid with that port; otherwise the run stops and kills its editor.

### Build safety, review 4 P1 (2026-11-30)

- Plain builds run in a new folder `<out>/.rh_build/<ms>-<pid>-<k>` (marked `.rh_job`, removed when the build ends). The cut map of «Область», the compilers' files and addon models (`.rh_addon_models`) live only there. The BSP is renamed over the last good one only when whole, and the logs are moved out. Install copies beside the game's map and renames over it.
- An output folder that is the map's folder, above it, or its content is refused in plain Russian, in the build window (`Missing` key `output`) and in «Настройки сборки». `.plaintimes.json` stays in `<out>`.
- newmap_buildsafe: 7 of 7 failed on the old exe (source vmf overwritten; a cancelled full build deleted the last BSP). It passes at 1.0 and 1.5; buildmodes and ownblend pass at 1.0.

### «Проблемы» on an empty map

- A new map listed its sun, sun disc, fog and shadows as «далеко за краем карты» (4 on every size): they stand at sky/2, and the bounds came from the drawn world without the sky walls. «Outside» now means outside the box of all brushes, sky included, and also past the drawn world's bounds. Whole-map classes are never counted.
- newmap_noproblems: every size shows 0 at 1.0 and 1.5, and a crate written above the sky is still the one problem. It failed (4 per size) on the old exe.

### Heightmap export and «Положить в игру» (2026-11-30)

- Heightmap export takes only a .png name (adds the extension when there is none). It refuses the map and its project, and a folder. An existing file is replaced only when the save dialog asked; the system save dialog asks by default, and a direct `export` call needs `replace: true`. It writes `*.png.rh_part`, then renames. Covered in newmap_heightmap; the old exe replaced a picture silently.
- Game-folder reasons name the button and the folder («Нажмите «Найти…» в строке Garry's Mod… выберите папку GarrysMod»). Picking the inner `garrysmod` folder is taken as its GarrysMod.
- A failed install gives the reason in Russian by error kind; the system text goes to the log. A failed game start says to type `map <name>` in the console. `WF_GMOD=""` simulates a machine without Steam.
- newmap_install (none / wrong / inner garrysmod / right game; blocked maps folder) passes at 1.0 and 1.5, shots looked at.

### No Garry's Mod: the line and «Найти…» (2026-11-30)

- Start screen: a line across the top «Игра Garry's Mod не найдена — материалы и модели не видны» with «Найти…»; the emblem shrinks by its height so the buttons stay put. 3D view of a map whose project has no game (and takes game content): the same line over the view. Once found but the map was read without it: «Перечитать» (only when saved).
- «Найти…» asks for the GarrysMod folder (`project pick what=gmod`). A folder without the game is refused under the line; the inner `garrysmod` folder counts as its GarrysMod. The choice is kept in `gmod.txt` beside settings.json for every map without its own game folder, a project with a wrong game folder takes it, and a saved open map is read again.
- `WF_PICK_DRY=1` makes «Найти…» only note what was asked (`project asked`), so a hidden check never puts a system dialog on the desktop.
- newmap_nogame: passes at 1.0 and 1.5, shots looked at (checker → ground after the pick, no line after a restart). The start screen's left column ends above the version line with the line shown.
- Seen, not mine: at 1.5 without any line, «или перетащите файл .vmf» runs into the version line on the start screen.

### Batch-12 world_walk «Черновик» stall

- Not reproduced on the same exe: world_walk (own sandbox) and newmap_reopenbuild (default new map → save → restart → «Последние проекты» → draft) pass at 1.0 and 1.5. In the stalled run no work folder was made and no error was logged, so start() was never reached; the GPU had reset several times minutes before.

### Foreign maps (newmap_foreign.py, 17 files)

| file | from | MB | opens | s | untouched save = file | edit touches only its blocks | visgroups | note lists |
|---|---|---|---|---|---|---|---|---|
| ttt_traitorcheck / ttt_traps / ttt_weaponcheck | GMod TTT Hammer examples | 0.03–0.14 | yes | 3–5 | yes | yes (after the entity splice fix; before, a changed key moved above `connections`) | 0 | decals, Hammer groups ×5 (traps), cordons |
| crate complex / displacements / valid / instance_tower / kv_smoll | source-vmf / source-kv samples | ≤0.4 | yes | 3–4.5 | yes | yes | 1 | func_instance ×15, info_overlay ×14, hidden, groups, Hammer++ `*_plus` blocks |
| crate instances root / invalid / empty | samples without `world` / empty | 0 | refused with a Russian reason, nothing written | | | | | |
| ruins_camp_prefab, nodraw_material_test | Hammer, project | ≤0.01 | yes | 3–4 | yes | yes | 0 | — |
| wildwest2_mines_d, ruined_forest_temple_d, bremergard_decompiled | BSPSource decompiles | 4.5–18 | yes | 3.4–5.3 | yes | yes | 3 / 0 / 3 | info_overlay ×122 / ×51, infodecal ×45 |
| rp_duskfall | Hammer++ | 36.8 | yes | 6.3 | yes | yes | 86 (8090 refs, nested) | overlay ×173, decal ×45 |

Displacement powers seen: 2, 3, 4 only; no patches exist in Source VMF.

## Open

- Foreign maps: func_instance contents, info_overlay and infodecal are outlines with names only (not real geometry); Hammer groups select brush by brush, cordons are not shown. A file without a `world` block is refused as before, nothing is written.
- The limits window reads the last build of the working copy (rp_wf_edit) even on a plain map; plain maps' own BSP is not read there yet.

## Workshop maps, pass 1 (2026-12-01)

Report for the owner: `RustyHammer/docs/WORKSHOP_MAPS_1.md`. Published build be981c0, sandbox `scratchpad/sbws`
(SteamCMD, `bsp/<id>`, `vmf/` with BSPSource logs), walk copies and `results.jsonl` in `sbnew/ws`, shots `sbnew/shots/ws*`.

- 12 maps, all downloaded anonymously (GMod 8, TF2, L4D2, Portal 2, CS:GO), all decompiled by BSPSource 1.4.8.
- New check `scripts/checks/newmap_workshop.py <scale> <vmf>...` (`--plain` builds the untouched map, `--drop` drags
  a .bsp/.gma in): drag in, fly with frame rate, a prop and a small block clicked and carried by the handle, a sculpt
  stroke on the playable ground, Ctrl+S, block-by-block byte compare (linear, fine on 35 MB), reopen, draft.
- All 12 open in 0.7–2 s, no crash, no hang, no data change outside the touched blocks (things carried by a block or
  riding sculpted ground are expected). Drafts: 8 built; dfd_3 and gm_k9 leak only because the walk moved an outer wall
  piece (reverting that one block removes the leak); rp_downtown_v2 leaks on its own; rp_southside fails vbsp
  «Too many brushes in one leaf» untouched.

Findings (ranked in the report):
1. Content inside the .bsp pakfile or the .gma is not seen: checkerboards (southside 722 materials, minecraft 84, bigcity 67, k9 44).
2. Dropping .bsp / .gma is a dead end; the .gma text says «Это не карта».
3. gm_fork: sculpt in the 3D sky room (z ≈ -15000) shows the ring, changes nothing, no undo step, no message (1.0 and 1.5).
4. «Текст сущностей» limit 384 KB is false: vbsp++ wrote 931 KB for rooftops; red 115–514% on maps that build.
5. vbsp «Too many brushes in one leaf» gets only «vbsp завершился с ошибкой — подробности в журнале».
6. Night maps open nearly black in «Как в игре»; gm_fork fog whitens the view from 700 units.
7. Overlay/decal labels cover the view on maps with hundreds of them.
8. A prop dragged off a roof edge drops silently (788 → 404); «сохранено только что» right after open.

Not verified: clicking props on rp_downtown_v2 (0/8) and blocks on dm1_suburbs (0/10). Not run: game, full builds, 1.5 beyond gm_fork.

## Foreign-map walk (task 3), stopped mid-way 2026-11-30

- Done: a794213 (build dialog refusal/log/Esc/wording/first estimate; start screen layout), handed to wf-merge.
- New: scripts/checks/newmap_walk.py: drag .vmf in, look around, click+carry a prop, sculpt on a displacement, Ctrl+S, diff blocks, reopen, draft build. Maps: ttt_traitorcheck (game sample), gm_wildwest2_mines_d, rp_ruined_forest_temple_d (decompiled), sandbox copies in sbnew/walk.
- traitorcheck: passes (open 2 s, only the moved door changed, draft 4 s).
- Found and fixed (src/main.rs, compiled, not yet re-walked): a foreign map without info_player_start opened at the first Widows Field place (2200,-11846), an empty grey view. Places now apply only to the working copy; other maps get an overview of all brushes (`overview`).
- Next: run `python -I -X utf8 scripts/checks/newmap_walk.py 1.0` (all three maps), look at the shots (opened view of each map), report the findings list to team-lead, send others to owners. Notice «Неизвестное, сохранено как есть» (cordon) shows on the TTT map; judge whether it is too scary.
- Disk rule: delete the sandbox when a check passes.

## Workshop maps, fixes (2026-12-01)

Only the general problems the pass showed, the ones that also hurt a person's own map.

- «Текст сущностей» in «Лимиты движка» is no longer red past 384 КБ: that figure is from old Source, bspfile.h of the 2013 SDK has no such limit, vbsp++ writes more and Garry's Mod plays 2 МБ (rp_southside). The row has no limit, «проверено до 2 МБ», yellow beyond, never in the headline.
- A failed build says in words what vbsp said (`plainbuild::SAID`: too many brushes in one leaf, a model that must be dynamic, a missing model, bad planes and sides, MAX_MAP_* overflows, out of memory, a file that does not open), the name of the brush or model when the line has one; lines it does not know are quoted, not hidden behind «подробности в журнале». Known lines of a build that went through show as yellow notes in the build window.
- Sculpting: a press just off the ground used to start nothing even when dragged onto it (seen in gm_fork's 3D sky room from 700 units, where the patch is small on screen). The press now arms the brush, the stroke begins as soon as the brush is on the ground, and while it is not the cursor says why («Здесь нет земли…» / «Земля здесь закрыта блоком…»).
- Clicks on props and blocks: not an editor fault. The check clicked the middle of the free view, the camera looks at the middle of the window (136 px apart at 1600×900); on dm1 the small blocks lie under a func_detail roof, which a click rightly picks. The check now clicks the window middle and accepts any small block it picks.
- Overlay and decal names: written only within 700 units or under the cursor (90 px), at most 12; the rest are dots. `foreign` reports `drawn.dots`.
- A map just opened reads «без изменений», not «сохранено только что» (the file's own time is not a save).
- A prop carried off a roof edge still lands on what is below (the drag is «по земле», and things hanging in the air are the worse surprise), but a drop of more than 96 units is said in the status line with the height and «Вернуть — Ctrl+Z».
- .bsp / .gma refusal texts say what to do: open the .vmf, or decompile the .bsp with BSPSource (third-party, close to the author's source, not it).
- Mounting a map's own packed content (item 1 of the list) is parked on branch `newmap-mapcontent` (0eab8a6): compiles, never run on maps, not merged.

Dark night maps and fog (not done): «Как в игре» should apply the map's tonemap (env_tonemap_controller / auto exposure) instead of a fixed exposure, so a moon-lit map reads as in the game; and fog in the editor view should start no nearer than the camera's working distance, or be switched off while editing with a toggle «Туман как в игре», since gm_fork's fog_end of a few hundred units whitens everything from 700.
- An areaportal leak («--- AREAPORTAL LEAKED ---») is told as a portal that does not close its doorway, with the brush number, not as a hole to the void.

Proof (build from fbb6310, `WS_EXE=… newmap_workshop.py`, sandbox sbnew, 1.0 and 1.5): rp_downtown_v2, dm1_suburbs, gm_fork, ttt_rooftops_2016_v1 open with «Текст сущностей» yellow-free (215–831 КБ, level ok) and the status «без изменений»; prop click+carry on all four, block click+carry on all four (dm1 after the candidate spread), sculpt one undo step with the cursor note on a press off the ground (downtown, gm_fork at 1.5 seen in the shots); drafts of dm1, gm_fork, rooftops build with yellow notes for physics models set as static. rp_southside `--plain`: «В одном месте карты слишком много блоков…» in the build window. `fallprobe` (scratch): rooftops handrail carried off the roof lands 2368 units below with the status line saying so, 1.0 and 1.5.
Known, not fixed: downtown and k9 leak as decompiled (not ours); dm1's draft after the check moves a roof piece hits an areaportal leak (the check's own move); the rooftops' only displacement lies under the map and is not reached by the walk; gm_fork's sky-room stroke changes 14 tiny patches, over the walk's «a few» threshold.

## Getting the map into the game (2026-12-01)

Task list: leak trail, readiness check, cubemaps, full packing, decals — one commit each.

1. **Leak trail** (`src/leak.rs`, `src/ui/leak.rs`; `plainbuild::explain`, the build window). A plain build that leaks
   keeps vbsp's pointfile (`<map>.lin`) as a trail: from the thing that leaked (vbsp's «Entity … leaked» line, named in
   words) to the hole, which is the first trail point, walking out, that leaves the box of all brushes. The build
   window says «В карте дыра наружу…» and «Показать, где»: the trail is drawn over the walls (pink inside, dim past
   the hole, yellow ball at the hole, green at the thing), the view stands on the trail 160 units before the hole and
   looks at it; a hole in the outer shell (within 32 of the box side) is looked at from 192 units inside that side.
   The build window steps aside, a card over the view («Дыра наружу», «К дыре», «Скрыть») stays with the trail. The
   trail lives until the next build of any mode or «Скрыть», only over the map it was built from; the starter tiles
   step aside while it shows. An areaportal leak names the portal's brush and offers «Выбрать блок N». Control
   command `leak` (state, show, hide).
   - `newmap_leak.py [scale]`: new map, east sky wall lifted 256 (a slit along the ground), Ctrl+S, «Собрать» →
     «Черновик» by input: «дыра наружу» and the spawn named, trail of 8 points, the hole point inside the slit, the view
     267 units from it, pink trail and yellow marker in the middle of the shot, card «К дыре» brings the view back,
     «Скрыть» clears both; Ctrl+Z, Ctrl+S, the next draft has no leak, no trail, no pink; close → reopen, no trail.
     Passes at 1.0 and 1.5, shots `nml10_leak_shown/card`, `nml15_leak_shown` looked at. Unit tests `leak::`.
   After the review: the 3D sky room is left out of the box the hole is measured against; the card names a portal
   gap differently and has «Окно сборки» back to the result. A thing standing in the void (vbsp also calls it a
   leak) gets its own words: «Вещь … стоит снаружи карты», the view stands 160 units from it on the map's side, the
   card offers «Выбрать её» (the selection's own «Удалить» then does the rest).

2. **«Проверить карту»** (`src/ready.rs`, `src/ui/ready.rs`; «Файл → Проверить карту…», the top of «Собрать карту»).
   One row per fact, red stops the build or breaks the game, yellow spoils it; a click goes to the place:
   a hole / a thing in the void / an areaportal gap (from `plainbuild::hole_test`: vbsp alone on a copy of the map,
   0.1–0.4 s on a small map, answer kept for that map state, «Карта менялась после проверки дыр» after an edit), no
   spawn, spawn stuck, links to missing names, areaportals waiting for a door nobody has, things outside the map,
   past ±16384, missing models / materials (faces selected and framed, ground squares too) / sounds, no light at
   all, limits close or over (rescanned when the limits chip changes), unsaved. The build dialog shows the first 4
   and «Ещё N — «Проверить карту»». Control command `ready` (state, scan, open, holes, close).
   - No light measured: vrad++ with no light entity writes every lightmap sample at (204,204,204, exp −11), about a
     tenth of full light — the map is evenly dim, not black and not fullbright. The row says so.
   - `newmap_ready.py [scale]`: clean new map → nothing and «sealed»; a block whose material is nowhere (put in the
     saved file while closed, as a foreign map has it), spawn sunk, a prop's model swapped for one that is nowhere,
     an output to «nobody_here», the sun deleted, the east sky wall lifted → the hole row leads to the hole (267);
     a crate at x 17000 → the leak row names it, view 172 from it, «Выбрать её» selects it; every one of the 10 rows
     present and no other; each row clicked by input (scrolling the list with the wheel) goes to its place; build
     dialog shows 4 + «Ещё»; undo all → only the file's material and «не сохранена», sealed; redo all, save, close,
     reopen → the same rows; a real material on the faces → its row goes. Passes at 1.0 and 1.5, shots looked at.
   - Only unit-tested: areaportal rows (`portal_without_its_door`; the portal leak and lonely-portal parsing come
     from vbsp's text, not run on a real portal map).

3. **Reflections** (`src/cubemaps.rs`, `src/ui/cubemaps.rs`; two rows of «Проверить карту»).
   - Research (read-only, sandbox vbsp runs): tools++ has no cubemap builder (bspzip++ only extracts or deletes
     them). vbsp++ «fixes up env_cubemap materials» (patched VMTs `materials/maps/<map>/<mat>_x_y_z.vmt`) and writes
     «blank default cubemaps»: `c<x>_<y>_<z>.vtf` and `cubemapdefault.vtf`, 32×32, every byte 0 (black). With no
     env_cubemap only the blank default is written. The pictures are rendered by the engine (`buildcubemaps`). Without
     the game it could only be done by rendering the six faces in the editor's own renderer and writing VTFs — not
     done: the editor's preview light is not vrad's, the reflections would not match the game.
   - Rows: «Блестящее без точки отражений: «…»» (brush materials whose VMT, or its `patch` include, has `$envmap
     env_cubemap`; no env_cubemap on the map) → the thing tool with the reflection point; «Отражения не собраны:
     точек N» (the built map's c*.vtf are all blank) → «Собрать отражения…».
   - «Собрать отражения»: a window says what will happen (map into the game's maps folder, Garry's Mod windowed on
     it, buildcubemaps, it closes, the map comes back) and waits for «Запустить игру и снять» / «Отмена». The run:
     refuses when gmod.exe is already running; copies the map; starts `gmod.exe -windowed -w 1280 -h 720 -novid
     -buildcubemaps +sv_cheats 1 +map <name>`; waits up to 10 min for it to exit; takes the map back only when its
     c*.vtf hold pictures (`take_back`, unit-tested on a synthetic BSP). Control command `cubemaps`.
   - **The game was never started.** `newmap_cubemaps.py [scale]` runs the dry path (WF_LAUNCH_DRY, maps folder in
     the sandbox): shiny tile block → row names it → the row's tool, a click in the view puts the point → row gone →
     draft build: the BSP pak holds one placeholder, every byte the same → «Отражения не собраны» → the window,
     «Отмена» changes nothing, «Запустить» copies the map to the sandbox maps folder and shows the line. Passes at 1.0
     and 1.5, shots looked at. Not verified: that `-buildcubemaps` with `+map` builds and quits in GMod's engine
     branch, LDR vs HDR (the game builds the pictures for its own HDR setting), how long it takes.
   After the review: «Запустить» runs only while the window asks about the open map (the control command cannot
   skip it; another map's window or result is not shown); a map with HDR light gets two passes (`+mat_hdr_level 2`,
   then `0`) and is taken back only when every point holds a picture in both sets; the row says «собраны не
   везде: N из M» for a half-built map; only all-zero bodies count as placeholders; a compressed pak entry is not
   read as blank; shiny detection follows nested `patch` includes and is forgotten when the content changes. Kept
   against the review: `-buildcubemaps` is a launch option of the Source engine (build on map load, then quit), not
   only the console command; unverified here because the game is not started.
   Readiness review fixes: `light_dynamic` and `point_spotlight` no longer count as light (vrad bakes neither); «in
   the void» only when the thing is outside every brush including the sky room and a displacement's reach, else the
   ordinary hole; the hole test can be stopped («Остановить», op `stop`) and gives up after 5 min; a start that
   fails stays in the window with its reason; lonely portals and stuck spawns past 3 get an «И ещё N» row.

4. **«Упаковать карту для отправки»** (`src/content/sendpack.rs`, `src/ui/sendpack.rs`; «Файл → Упаковать карту для
   отправки…»; control command `send_pack`: state, open, refresh, pack, close).
   - What the map uses is read from the built BSP itself (texdata materials except tools/, static props, entity
     models, `skyname` → six sides and the HDR set when it exists, `detailmaterial`, overlay/decal `material`/
     `texture`, sound file names in any key, `effect_name`), so a foreign map is judged the same way. Each is
     followed: model → parts (vvd, vtx, phy, ani) → the MDL's texture folders → VMT → its textures (more keys than
     before: `$detail2`, `$dudvmap`, `$envmap` files, …), `patch` includes, water's `$bottommaterial` and the like.
   - Everyone has: a file of the game's own VPKs (even when an addon here shadows it). Everything else — the
     project folder, mounted folders, loose files in garrysmod/, addon folders and .gma packages — is listed with
     its size, where it is read from and where the map uses it; files found nowhere are listed apart with what
     names them. Particle files of the map's own folders go in when they hold an effect the map names, with a
     `maps/<map>_particles.txt` manifest; effects not found in them are named as «если это эффекты игры, всё в
     порядке» (the game's own particle names are not checked).
   - «Упаковать» puts the files into the built map's pak (stored zip, as vbsp does) and lists again.
   - `newmap_sendpack.py [scale]`: a sandbox folder plays an addon only this computer has (the game's crate model
     under another name with all parts, a wall material and texture, a six-sided sky, a sound, a particle file),
     mounted in the project; the map uses all of them (the sky through the saved file) plus a sound that is nowhere.
     Before a build the window says to build first; after «Черновик» it lists every own file with its real size, the
     addon's name and the use, the missing sound with the thing, nothing of the game; «Упаковать» → the BSP's pak
     lump read back in Python holds each file byte for byte and the manifest, the build's own entries stay; «Проверить
     снова» and close → reopen: nothing left to put in, the missing sound still named.
   - Found while checking: a workshop .gma on this computer shadowed the game's `detail/detailsprites` — it was
     listed as the map's own. Fixed: the game's VPKs win for the question «does the player have it».
   - Not covered: a .gma or folder output instead of the pak (the pak is what a player downloads with the map);
     compressed pak entries written by other tools are kept but not read; the game was not started with the packed
     map.
   After the review (NM_PACK1): particle files inside .gma packages are found through the content (not only loose
   folders); a model already in the map's pak still has its parts and materials followed; packing and «Собрать
   отражения» refuse while a build runs, and a map rebuilt while the game took pictures is not overwritten by the
   old one; the pak reader decodes the game's LZMA entries (a compressed placeholder is no longer counted as a
   picture; an entry it cannot read is not a picture), and a rewrite keeps other tools' zip data descriptors
   (unit test with a hand-made LZMA entry); the check compares the build's own pak entries byte for byte.

Final reader over 725c7bb..a3cbce1 (`qa_cmp/logs/NM_FINAL1_carbon.md`, 13 findings). Fixed: a displacement grows the
leak box only up and down; a leak from inside the 3D sky room is judged against the sky room; rows of brush things
(doors, buttons, areaportals) select their blocks and frame them, lonely-portal rows frame too; saving keeps the
hole test's answer (the save gives the document a new epoch); closing a map closes «Проверить карту», «Упаковать»,
hides the leak trail and stops a running hole test; reflections: no start without points in the built map, the
32-bit `gmod.exe` / `hl2.exe` are found too, a game left open 10 min is closed, the second pass is skipped when the
first did not finish, plain words instead of HDR/LDR; the zip reader errors instead of panicking on a cut table;
sprites, rope materials and HDR sky textures are followed; plural for «файл». Kept: the areaportal leak names the
brush vbsp calls lonely (that line is the reason vbsp gives); mounted VPKs count as the game (a project that
mounts another game's VPK expects players to have that game). Not done from the list: a per-test stop flag (one
global flag, tests do not overlap), refusing builds while reflections run (the map rebuilt during the run is
detected and not overwritten instead), kv-parser for VMT shiny/patch detection, `content::refs` over brush things'
sounds and the sky, wider check coverage. From now on checks run at UI scale 1.0 only (owner's rule, 2026-12-01).

5. «Наклейка» (2026-12-01). One tool, `info_overlay` underneath (sized and turned, unlike `infodecal`).
   - Ways in: the bar over a picked block («Наклейка…»), the «Строить» group's tile, the command search.
   - The card lists the decal and overlay pictures of the game and the mounted content (`materials/decals/`,
     `materials/overlays/`) with previews and a search. A press on a wall, floor or terrain lays the picked one there;
     a drag while pressed sets its size (the picture's proportions kept); a click alone gives the natural size
     (texture pixels × `$decalscale`, a half when unset). The knob above the chosen picture turns it (15° steps, Ctrl
     free); the card has width, height and turn; a picture clicked on the card while one is chosen changes it.
     Each is one undo step. It is drawn on the surface at once, cut to the faces under it as the game cuts it, and on
     terrain it follows the ground.
   - Bound to the faces under it by side id (world and func_detail blocks; doors and lifts do not hold one). After
     every edit the pictures it touched are bound again in the same undo step: an opening, a clip or a rebuild gives
     the faces round it; a face pushed or a block moved along its normal takes the picture with it; a copy elsewhere
     leaves it alone. A picture whose faces are all gone is in «Проблемы» (`lost_decal`, «прикрепить заново»), and the
     card says so with the same button: it lays the picture on the surface just in front of or behind it, size and
     turn kept.
   - `newmap_decal.py` at 1.0: real clicks and drags for the bar, the picker, laying, turning, the width field and
     «Прикрепить заново»; the opening, the push, the copy and the delete go through the control port. Asserts: one
     undo step each; the face ids (one face, then the four pieces round the opening, back with Ctrl+Z, again with
     Ctrl+Y); the ground picture bound to two terrain faces (read from the saved VMF); the lost one listed and
     re-laid 4 units back with its turn; save → close → reopen keeps both; the draft build has both in the BSP's
     overlay lump with the material and 1 and 2 faces.
   - Not covered: the game was not started, so how the picture faces in the game (not mirrored, top up) follows
     Hammer's rule (V = N × U, top towards +V) and is not seen; `$decalscale` sizes are not compared with the game;
     a block moved sideways leaves the picture where it was (bound to whatever is still under it); pictures of maps
     made elsewhere with non-rectangular corners are drawn by their bounding rectangle.
   Also in this round: a build is refused while the game takes reflections (`plainbuild::start`).
   After the review (NM_DECAL1): the drawn pictures follow which things are hidden (not only how many); a press
   released off the viewport still lays the picture or ends the turn. Kept: a picture over two coplanar blocks is
   bound to both (a picture across two wall blocks must hold on both; a covered face is dropped by vbsp itself).
