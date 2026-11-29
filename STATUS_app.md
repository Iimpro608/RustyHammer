# Branch app: status on 2026-11-29 21:50

## Done (verified through input unless noted)
- Batch 1 (7943cb9): name Rusty Hammer, exe rusty-hammer.exe, «О программе», data folder %LOCALAPPDATA%/RustyHammer, start screen with recent maps, drag-and-drop, File menu, plain-map lossless save, Save As, unsaved-changes dialog.
- Batch 2 (e988328): «Проект» window, Сохранить версию, «Копии карты», export/import VMF, GMA mount, MCP tools.
- Batch 3 (63221b0): explain-in-place (why a thing cannot be selected).
- Batch 4 (this commit), main merged first (e5c9dca):
  - Emblem: `scripts/make_app_icon.py` builds `assets/app/rusty_hammer.ico` (16, 20, 24, 32, 40, 48, 64, 128, 256), `rusty_hammer.png` (256) and `rusty_hammer_small.png` (64, no plate) from `assets/brand/emblem.png`. 32 px and below use the drawing without the «IOBI» plate; 16–20 px also crop the tooth tips. build.rs embeds the .ico in every exe; the window icon comes from that resource. Start screen header 64 pt, About 96 pt, top bar 22 pt; the program scales the emblem to the exact pixel size (area average plus a light unsharp mask).
  - Self-sufficient exe: release builds are window programs (no console) and attach to the parent console when there is one. `app::resource_dir` finds `scripts/` and `assets/` next to the exe, then a few levels up (cargo), then the source tree. wf_export.py takes the Hammer tools folder as an argument (from the project's edits.py path), so it no longer depends on where the script lies.
  - Catalogue: Russian message, first-build note, «Повторить» button; the raw output (traceback) goes to the log once per failure, not every frame.
  - Install: `scripts/install.ps1` / `uninstall.ps1`, launcher `src/bin/rusty-hammer-launcher.rs` (installed as RustyHammer.exe). Layout `<target>/versions/<ver-stamp>/` + `current.txt`; a running copy keeps its folder; an old folder in use is kept (rename test), the rest pruned to the last two.
  - QA #5: «Файл → Пересобрать рабочую копию» and the same button under a start-screen error about the working copy; edits.py failure shows its own last line, the full output goes to the log. #26: status-line errors without a Russian wording say «действие не выполнено, подробности в журнале»; a few more wordings. #32: «Как пользоваться» opens by itself only on the very first start. #33: exit and «Сохранить изменения?» questions are modal (backdrop click does nothing, Esc cancels, hotkeys blocked); answers and saves are logged. #36: «Сбросить настройки» with a confirmation, outside the scroll; keeps the tour flag and «не проблема» marks; «Постройка везёт вещи» switch added.
  - Input rig: new step `"close_window"` (the window's close button).
- Batch 5 (this commit):
  - Start screen redrawn: emblem and title column with the filled main action (Открыть карту, or the working copy when there are no recent maps), the latest map as a large picture card with «Продолжить · Enter», the rest as a grid of picture cards (name, folder with the end kept, date, counts, «рабочая копия» chip); hover and keyboard selection; right click: Открыть / Показать в папке / Убрать из списка. Arrows move the selection, Enter opens it, the mouse moving onto a card selects it. Empty state: «С чего начать», three steps. Background: the latest map's view blurred and darkened; without maps a faint warm glow. Version and «О программе» in the bottom-left corner. Map pictures are now 960×540.
  - Loading from the start screen: card with the map picture, «Открываю …», stage, bar (counted stages fill, the rest run back and forth), seconds, the previous finished line. The last stage «Расставляю объекты на сцене» is shown before the main-thread build (1–2 s on big maps) holds the window.
  - Crash fix: the first catalogue build finishing after the map was closed panicked in `editor::relayer` (no Editor).
  - Rig: `window_shot` runs while a map loads; `WF_WINDOW=WxH` sets the window size; ArrowLeft/ArrowRight keys.

## Speed (d6e12cf, 7d6c351, d7a5d33, 05034fd)
Measured with `scripts/checks/perf.py` (release, `--hidden`, rp_widowsfield_a1 working copy: 9592 entities, 7692 brushes; `perf_table.py A.json B.json` prints runs side by side). The `perf` control command reports frame times (p50/p99/p99.9, 1 % / 0.1 % lows, hitches over 50 ms, worst frames), process CPU, RAM and GPU memory, and what kept the editor drawing; `status` has `load_stages`. `cargo build --features trace` writes a Chrome trace per run.

| | before | now |
|---|---|---|
| idle (nothing moves) | 37 fps, 1.5 cores | 4 fps by timer, 0.9–6 % of one core |
| flight, flat light (forest / hamlet / above) | 30 / 30 / 31 fps, 1 % low 22–27 | 194 / 201 / 206 fps, 1 % low 152–160 |
| flight, «Как в игре (запечённый)» | – | 198–212 fps |
| flight, «Как в игре (быстро)», default shadows | – | 40–45 fps (Низко 204, Средне 134) |
| «Небо карты» on, worst frame | 102 ms | 42 ms |
| minimap render | 372 ms | 117 ms |
| everything selected (9592) | 16 fps | 100–135 fps |
| «Рельеф» stroke (90 frames) | first frame 190–370 ms, ~13 ms per frame | 145 fps, worst frame 31 ms; undo 4 ms |
| 99 brushes move / undo / redo, worst frame | 284 / 272 / 238 ms | 21 / 18 / 16 ms |
| start screen cold / warm | 2.3 / 1.3 s | 1.4 / 1.0 s |
| open map warm: usable / everything | 1.4 / 4.4 s | 1.4 / 4.3 s |
| RAM / GPU allocated | 1.0 GB / 304 MB | 0.9 GB / 262 MB |

Fixes: the unsaved-changes check compared every entity and brush each frame (now cached until the next change); the height check after a brush edit cast its rays against all brushes (now a column index), the limits scan re-parsed every brush (now cached by text version); winit sleeps unless something is busy (`src/idle.rs`: keys, camera glide, loading, commands, catalogue, light, minimap, brush jobs, builds; the control port wakes it; bevy_egui's every-frame modifier event is filtered so egui does not keep it awake; `WF_CONTINUOUS=1` restores the old loop). Settings: «Скорость» line (fps, frame ms, RAM, video memory) and «Качество картинки» Низко/Средне/Высоко (draw distance, trees and bushes, shadows of the fast light mode).

Stroke: seam links for the terrain are built on a thread after loading (were built on the first dab); changed entities and brushes are kept as sets updated by each edit; the crash copy is taken at most twice a second.

Open: «Как в игре (быстро)» shadows (wf-light told: moon cascades plus 4 point-light cubes redraw ~9000 props); save holds one frame: a plain 28 MB map 160–175 ms, of which re-reading the written text as the new original (`Doc::rebase`) is ~75 %; the working-copy save was not measured (the sandbox has no edits.py snapshot). Catalogue thumbnails: no frame over 15 ms cold or warm while scrolling the grid (111 rendered). Box selection: no slow frame (worst 6–15 ms); the command reply takes 200–380 ms because it waits for frames.

## Verified (sandbox install, port 27800, --hidden, shots in scratchpad/app2/shots)
Installed copy via its launcher on fresh profiles: start screen with emblem (i1), About (i2), first catalogue build from the installed scripts (i3, log shows `versions/…/scripts/wf_export.py`), top bar (i4, i18), recent with picture and date (i5), second launch without help (i6), exit modal (i7, i17), settings reset (i11), catalogue failure with unwritable data folder → Russian text + Повторить → built (i12–i14), rebuild of the working copy from the File menu (i15, i16), install while running ×2, next start runs the new version, uninstall. Embedded icon extracted from the exe resources: scratchpad/app2/exeicon/exe_icon_{16,32,256}_view.png. 40 tests pass.
Batch 5 (build exe, not the installer): 0/1/6 recent maps at scale 1.0, 1.5 and a 2560×1440 window (m{0,1,6}_{s10,s15,2560}.png), arrows/hover selection (status `selected`), right-click menu and «Убрать из списка» (s6_menu, s6_removed), Enter opens the selected map, loading of a 190 MB map (s7_loading_*, s7_sheet), the catalogue-after-close crash reproduced and gone.

## Untested
Taskbar, Alt+Tab and Explorer view of the icon (hidden window; the owner sees it). Native file dialogs, GitHub link click, a real double-click on the shortcut, a console attached from cmd.exe (output went through redirected handles in tests). Shortcuts were written only into sandbox folders. «Показать в папке» (opens Explorer; not clicked in tests). The frame during the main-thread build itself cannot be shot (the window is held).

## Not merged into main
Merge needs the regression scripts in `wfedit/scripts/checks/` run afterwards. Inconsistency left from batch 3: with «Браши мира»/«Вода» off, brushes are invisible but still selectable (brushes.rs, wf-rust's area).
