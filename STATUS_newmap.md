# Branch newmap: status

Branched from `integration` (a33ed89).

## Done

1. **«Новая карта»** (`src/app/newmap.rs`, `src/ui/newmap.rs`). Start screen button «Новая карта…» under «Открыть карту…» (mark `start:new`) and «Файл → Новая карта…» (`file:new`) open one card: name, size (Малая 4096 / Средняя 8192 / Большая 16384), ground (6 swatches of GMod's own hl2_misc materials), time of day (Ночь / Сумерки / День), «Создать» (Enter) / «Отмена» (Esc). On short windows the tiles get lower so the card fits at scale 1.5 on 1600×900.
   - Writes `<maps>/<stem>/<stem>.vmf` (name transliterated to latin, `_2`… when taken; maps folder WF_MAPS_DIR or Documents/RustyHammer/maps) and `<stem>.rhproj` beside it (game through Steam, output `out`).
   - The VMF: ground squares of 512 (power 3, flat displacement on a 64-deep world brush, nodraw sides, shared corners), sky shell of five toolsskybox slabs plus a nodraw floor around the ground with head-room (3072 / 4096 / 6144), worldspawn skyname, light_environment, env_fog_controller, shadow_control, info_player_start at 0 0 8.
   - A recent-list entry with a first view from above a corner is written, then the file opens through `AppReq::Open` in the plain mode.
   - Control command `new_map` (name, size, ground, time, dir, force, dry).
2. **Build of a plain map** (`src/plainbuild.rs`, hooks in `buildjob.rs`). «Собрать» on a map that is not the working copy runs vbsp, vvis, vrad straight from the editor (no edits.py), below-normal priority, `-threads 6`, compilers from the project, else tools++ beside the editor, else the game's bin; `-game <gmod>/garrysmod`, the project's folder mounts as `-insert_search_path` for the ++ tools. Draft: `vvis -fast`, `vrad -ldr -fast -bounce 2 -noextra -fastambient`. Output WF_OUT_DIR/<stem> in tests, else the project's output. Nothing is installed into the game; the dialog has no «Область» and no «Положить в игру» for such maps. Leak and errors explained in the job window like the working copy's.
3. **«Настройки сборки»** (`src/ui/buildset.rs`, started): game, vbsp/vvis/vrad with where each came from, mounts, output folder; a red Russian line per missing thing and «Найти…» (project pick dialogs). Opened from «Файл» (plain maps) and from the build dialog when something is missing. Control command `build_settings` (show).

## Checks (scripts/checks, sandbox scratchpad/sbnew, ports 27940–27959)

- `newmap_create.py [scale]`: card through input, file, plain mode, recent list, project file, contents. Passes at 1.0 and 1.5.
- `newmap_flow.py [scale]`: create → «Рельеф» dab → light (L + click) → Ctrl+S → File → Закрыть → recent card → «Собрать» → Черновик → BSP read back (64 displacements, sky faces, skyname, spawn/sun/fog/shadow entities, lightmaps, world lights, spawn on the ground; vbsp log without leak). Passes at 1.0 and 1.5; the small map builds in about 1 s.
- `newmap_bsp.py`: BSP lump reader used by the flow.
- Unit tests `app::newmap::tests`.

## Next

4. «Границы мира», 5. starter tiles; build settings driven through input with a missing game/tool.
