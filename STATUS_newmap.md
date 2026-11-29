# Branch newmap: status

Branched from `integration` (a33ed89).

## Done

1. **«Новая карта»** (`src/app/newmap.rs`, `src/ui/newmap.rs`). Start screen button «Новая карта…» under «Открыть карту…» (mark `start:new`) and «Файл → Новая карта…» (`file:new`) open one card: name, size (Малая 4096 / Средняя 8192 / Большая 16384), ground (6 swatches of GMod's own hl2_misc materials), time of day (Ночь / Сумерки / День), «Создать» (Enter) / «Отмена» (Esc). On short windows the tiles get lower so the card fits at scale 1.5 on 1600×900.
   - Writes `<maps>/<stem>/<stem>.vmf` (name transliterated to latin, `_2`… when taken; maps folder WF_MAPS_DIR or Documents/RustyHammer/maps) and `<stem>.rhproj` beside it (game through Steam, output `out`).
   - The VMF: ground squares of 512 (power 3, flat displacement on a 64-deep world brush, nodraw sides, shared corners), sky shell of five toolsskybox slabs plus a nodraw floor around the ground with head-room (3072 / 4096 / 6144), worldspawn skyname, light_environment, env_fog_controller, shadow_control, info_player_start at 0 0 8.
   - A recent-list entry with a first view from above a corner is written, then the file opens through `AppReq::Open` in the plain mode.
   - Control command `new_map` (name, size, ground, time, dir, force, dry).
2. **Build of a plain map** (`src/plainbuild.rs`, hooks in `buildjob.rs`). «Собрать» on a map that is not the working copy runs vbsp, vvis, vrad straight from the editor (no edits.py), below-normal priority, `-threads 6`, compilers from the project, else tools++ beside the editor, else the game's bin; `-game <gmod>/garrysmod`, the project's folder mounts as `-insert_search_path` for the ++ tools. Draft: `vvis -fast`, `vrad -ldr -fast -bounce 2 -noextra -fastambient`. Output WF_OUT_DIR/<stem> in tests, else the project's output. Nothing is installed into the game; the dialog has no «Область» and no «Положить в игру» for such maps. Leak and errors explained in the job window like the working copy's.
3. **«Настройки сборки»** (`src/ui/buildset.rs`): game, vbsp/vvis/vrad with where each came from, mounts (VPK/GMA marked as unseen by the build), output folder; a red Russian line per missing thing and «Найти…» (project pick dialogs). Opened from «Файл» (plain maps) and from the build dialog, which names what is missing and keeps «Собрать» off until it is found. Control command `build_settings` (show).
4. **«Границы мира»** (`src/bounds.rs`, `src/ui/bounds.rs`). «Файл → Границы мира…» opens a window with the map from above and from the side: the playable box (inside of the sky shell) in gold, the engine's ±16384 in red, where things stand in grey. Dragging the west/east/north/south knobs moves that edge by ground squares of 512, the sky knob moves the sky in steps of 256; the six shell slabs are rewritten and ground squares added (flat, the map's ground material) or removed along the edge; one drag is one undo step («Границы мира»). An edge never closes over things or passes ±16384, and says why. While the window is open the 3D view draws both boxes and the flat 2D views draw them too. «Лимиты движка → Размер карты» now has a live estimate (farthest brush corner or entity). Maps without a «Новая карта» shell get the box shown, not moved. Control command `bounds` (show, lo, hi, top, stroke).
   - Fix in `scene.rs`/`brushes.rs`: displacement brushes were merged into chunks with no way back, so a removed or changed displacement stayed drawn under the new one. Their chunk keys are kept now; a chunk they leave is rebuilt and meshes its other displacements again from the document (once per brush, chunks are 4096 squares per material).
   - New ground squares are flat: a raised edge of the old ground next to them leaves a step until sculpted over.
5. **«С чего начать»** (`src/ui/starter.rs`): five tiles over a plain map that has only what «Новая карта» made: «Слепить рельеф» (terrain brush), «Налить воду» (water drawing), «Посадить лес» («Растения»), «Построить дом» («Строить», room), «Настроить небо и туман» (for now selects sun and fog into «Свойства»; to switch to wf-world's «Мир» panel once it is in). They step aside while a tool works or something is selected, are gone once the map has a thing of its own, «Убрать» hides them for the session.

## Checks (scripts/checks, sandbox scratchpad/sbnew, ports 27940–27959)

- `newmap_create.py [scale]`: card through input, file, plain mode, recent list, project file, contents. Passes at 1.0 and 1.5.
- `newmap_flow.py [scale]`: create → «Рельеф» dab → light (L + click) → Ctrl+S → File → Закрыть → recent card → «Собрать» → Черновик → BSP read back (64 displacements, sky faces, skyname, spawn/sun/fog/shadow entities, lightmaps, world lights, spawn on the ground; vbsp log without leak). Passes at 1.0 and 1.5; the small map builds in about 1 s.
- `newmap_bsp.py`: BSP lump reader used by the flow.
- Unit tests `app::newmap::tests`.

- `newmap_sizes.py`: medium and large maps build as drafts (2 s / 4 s), every displacement in the BSP.
- `newmap_settings.py [scale]`: game and vbsp pointed nowhere, reasons in the build dialog, «Настройки сборки…», red lines and «Найти…», answers through `project pick_result`, then the draft builds. 1.0 and 1.5.
- `newmap_bounds.py [scale]`: File → «Границы мира…», drag east (+2048, 96 squares, one undo, limits reach 4112), north (−1024, 72 squares), sky up, west stops at the things with the reason, Ctrl+Z, save, draft without leak, every square in the BSP. 1.0 and 1.5.
- `newmap_starter.py [scale]`: each tile opens its tool through a click; tiles hide while working, return after Esc, go when a crate is placed, back after undo, «Убрать». 1.0 and 1.5.

## Open

- «Настроить небо и туман» → wf-world's «Мир» panel when it lands.
- The limits window reads the last build of the working copy (rp_wf_edit) even on a plain map; plain maps' own BSP is not read there yet.
