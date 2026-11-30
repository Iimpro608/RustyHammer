# wfedit: status on 2026-11-30

## Follow-ups of the second review (11-30 late, wf-rust)

- batch ee6ed40 merged into main (fast-forward), then:
- Wall pieces (openings::pieces_of): after the first grouping, pieces join only on the plane of an opening, and not on a
  plane of a gap open at an end or the top (`is_opening`); wall_of no longer lists such gaps. A same-thickness platform
  under the wall is not cut by a door that reaches it. Known limit: a platform exactly as long as the wall, once a door
  is cut down to it, reads the same as a sill strip under a window: the card then takes it for wall and calls the door
  «окно» (s6c18 prints it as NOTE).
- reshape::dressed_like returns Err with a plain reason when a rebuilt side on the wall's outline covers old sides with
  different finishes; moving/filling is refused («С одной стороны у стены разная отделка…»), nothing is repainted.
- ui.rs HEIGHT_SNAP (0.001) on both block-bottom paths (top of a brush and sampled ground).
- s6c18: 49 ok at 1.0 and 1.5 (platform as long and longer than the wall, two finishes read back from the saved
  file, block on the grass from an off-grid camera). s6c17 1.0, s6c8–s6c16, brush_rt, carry pass.

## State on the evening of 11-30 (wf-rust, review of integration..batch, findings 1–15)

**Done, on main (not merged into integration/batch, not published):**
- a3d5016: batch d6aee0f merged (conflicts in src/ui.rs cat_rows and src/ui/terrain.rs comment: batch's side kept); builds.
- f715829 + the next commit: the review fixes. «Вычесть» widens only to the recognised wall (openings::pieces_of: boxes of the
  entity on one line with the same thickness, joined face to face; a floor tied into the same func_detail is not cut).
  Moving/filling an opening keeps the finish (reshape::dressed_like: each new side takes material and axes of the old side
  lying the same way) and refuses a step that merges openings. Door vs window by the wall's bottom (`hole_kinds` in
  `brush info`). Frame: blocks only when no things caught and Shift is not adding to things; empty frame clears; no 400 cap
  (one outline box over 400); blocks the terrain hides on every side are not taken (terrain only: walls under a roof are
  still taken). Stretch: reselects the returned ids; a side through the opposite one is refused (the grip says why);
  Brushes::height skips missing ids (the old build panicked there after a «Строить» stretch). Chimney samples the roof's
  edges and starts from the f64 hit (floor(z+1e-4)). Z arrow follows the pointer ray unless it is the drawn-up arrow seen
  from above (`z_on_screen` in the handles report; `Shape.zunit` gone). Texts: tool hint and kind_block label, icons README.
  s6c17 exits 1 on failures.
- Check s6c18 (new, sandbox scratchpad/sbrev, WF_CHECK_PORTS=27737-27739): 37 ok at 1.0 and 1.5. On the build without the
  fixes it failed for #1, #3, #4, #6, #8 (and crashed after the #5 stretch).
- Rerun on the final build at 1.0: s6c8–s6c16, brush_rt, carry pass (run_checks, sandbox sbq — run
  `sb8lib.install_copy()` first, run_checks does not refresh sbq/bin/wfqa.exe), s6c17 pass, cargo test 190 pass.

**Not covered:** #14's Shift-with-things case (code only); #2/#7/#10 not reproduced on the old build (its card did not
see a wall tied with the floor); #9 not reproduced on the old build (192 up came out right there), fixed by construction
and checked at 288; s6c17 at 1.5, fc, qa4, cx9 not rerun.

**Next:** hand main's hash to wf-merge.

## State in the afternoon of 11-30 (wf-rust, stage 6c, brush tools for beginners)

**Stopped 11-30 evening (two-room house walk, lead's order):**
- edcbcc2 + merge of integration 9e67dde (builds): nearest-grid block sides; chimney on a slope goes to the roof's lowest point; frame selects blocks; `stretch:<side>` squares on a multi-selection (op=stretch); «Вычесть» cuts all pieces of the same wall; card «Проёмы» (op=hole_move/hole_fill, src/openings.rs), moved above «Охват» for 1.5; gable shape, op=height; face drag t0 at press; hover label via paint::name_of + owner titles. s6c17 passed at 1.0 except a float compare (fixed); 1.5 not yet rerun after the card move.
- Uncommitted, NOT built: src/ui/handles.rs `Shape.zunit` — the steep-view Z lift (by_px) now uses the arrow's on-screen length per unit instead of the horizontal unit (at 1.5 the window rose 32 for a 48 drag). s6c17 `lift_by_arrow` is strict now (one drag, within one grid step).
- Next: build; run s6c17 at 1.5 and 1.0 (look at shots); add s6c17 to OWN in run_checks.py; rerun s6c8–s6c16, fc, qa4, cx9, brush_rt, carry; commit; hand the hash to wf-merge; stuck-point list to wf-ux; report to the lead. Not done: wf-terrain was not told about the relief note text change (src/ui/explain.rs, mine now).
**Done, on main, handed to wf-merge:**
- 12616cf: hand edits release parts built this session too (they are `New` owners until a save; release_parts missed them, so the word «Постройка стала обычными брашами» never came). A released wall's door/window props lose `rh_leaf` in the same undo step; Ctrl+Z puts it back. Check s6c7.
- 335f209: `run_checks.py` runs the OWN checks from its own checkout (`scripts/checks/`), settings from `scripts/checks/fixtures/settings.json`. No scratchpad copies any more. Run in a second sandbox with `SB8_DIR`/`SB8_PORT` (mine: `scratchpad/sbq`, 27737).
- 1dc9dd0: «Блок» card: material by picture (material window, remembered); a side of the drawn block within half a grid step (4–32 units) of a neighbour's face lies on it; the size in units and metres over the drag. Grips: size and reach in UI points (6/12 pt); a face seen head-on (|n·ray| > 0.9) follows the pointer's height; a face or corner drag the brush would refuse is red with the reason before the release. Grips stay live while the pointer rests on a move handle (before, a block under a resting pointer showed no grips at all). «Грани»: Левее/Правее/Выше/Ниже (1/8 texture), ⟲/⟳ 90°, Крупнее/Мельче; with no face picked these and fit/align/justify/reset change every side of the selected brushes; numbers moved under «Точно, числами». Check s6c8.
- 1f48f44: «Слить в один» (card, palette, `brush op=merge`): brushes filling their convex hull exactly become one (volume test; gap, step and overlap refused plainly); same-kind entities merge into the first. A new block is `STONE/STONEWALL006A` by default. Check s6c9, unit tests in reshape.rs.
- Texture lock on move and turn already existed (`Rigid.lock`, default on); s6c9 shows the axes turning with «⟲ 90°». The shift after a turn is not wrapped to the texture size (e.g. −79104): harmless, untidy.

- cb1bab8: the flat views (2D: сверху/спереди/сбоку) edit the selected brush: drag inside it to move it; drag a square on its edge to move that side by grid steps (`brush op=face_toward`, a slanted side is refused plainly). «К выбранному» frames brushes too. Check s6c10.
- run_checks.py: LIVE checks (fc, qa4, hd, cx7…) had port 27735 and the sb7 paths hardcoded; `prepared()` now points them at its own W and PORT (before, with SB8_PORT set, they hung until TIMEOUT).
- 7671ec9: integration 15b16bb merged in (ui_report conflict, both kept).
- 999588e: «Вычесть» (card, palette, `brush op=subtract`): the brush clicked last is cut out of the other selected ones; each becomes convex pieces of only the two brushes' planes; refused when apart or a piece would be under 1 unit. Check s6c11 runs a vbsp area build after the restart: quiet.

- 2376317 (after the move to RustyHammer): «Блок» bottom goes to the lowest ground under the whole footprint (before: the lower of the two picked points, so a corner over a slope hung in the air). s6c8 and new s6c12 assert the card's ground probe max ≤ 1 and take low side shots; pass at 1.0 and 1.5.

- a61c616: flat views pick brushes by click (smallest under the pointer, Shift adds; things still win; a drag from an unpicked brush still box-selects). «Грани» with no face picked names the shared material of the selected brushes or «разные материалы». Check s6c13.
- b1580a9: a hut from blocks only on a new map (check s6c14, 1.0 and 1.5, draft build with vbsp quiet). Fixed on the way: a block started on a brush's top stands on it and bridges lower parts; its far corner stays on the start's level when the pointer meets something far above/below (no jump past a wall edge); a click near a face grip no longer moves the face a grid step; Shift+click over another brush passes the selected brush's handles.
- b13c0fd: integration bf16929 merged. On it: s6c4, s6c7–s6c14 pass.
- 6f55045: what a beginner had to know is now in the tools (check s6c15, 1.0 and 1.5): «Блок» tips a view flatter than 30° to 55°; a press on a brush's side goes through to the level it stands on and the far corner stays on the start's level; one brush with a level top has «Высота» on the card; «Скат» on the card gives top-only corners/edges dragged up and down without Alt; «Вычесть» shows the cut-out brush red with «Поменять». c3bbbe4: integration d2f706b merged; s6c4, s6c7–s6c9, s6c11–s6c15 pass.
- dbe3ed9: «Простой» brush card speaks of «Блок», «деталь»/«основа», material in Russian, «Сделать основой»/«Сделать деталью»; class names only in «Полный». «Сделать полым» draws the hollow through the walls for 3 s and the card says the inside is empty (check s6c16, 1.0 and 1.5). 04f6ed6: integration e2a624b (ownport) merged; s6c8, s6c9, s6c13–s6c16 pass. Not mine: the 3D hover label «Блок · stonewall006a» (ui/terrain.rs) still shows the file name.
- Not mine, failing on the published build 20261130-104252-8e9cbcb too: q16 (Ctrl+click on a wall with the brush layer on selects 0), hd («alt lifts»).
Proof on 999588e's build (sandbox `scratchpad/sbq`, port 27737): s6c1–s6c11, fc, qa4, brush_rt, carry, cx9, cx23, review1 pass; s6c7–s6c11 also at WF_SCALE=1.5; cargo test 136 pass.

**Not done:** a texture-lock switch in the UI (lock is always on for move/turn); wf-ux's findings from «Блоки с нуля» not received yet. 

**Next step:** wf-ux's findings first. Then picking brushes by click in the 2D views (`src/ui/ortho.rs`: `brushes` comes without ids; pass ids along `brush_boxes` in `ui.rs`).

## State at 04:30 on 11-30 (wf-rust, stage 6c) — superseded above

**Done, on main (a607f49, merge of integration 133297e):**
- The 6c brush tools «Блок», «Вершины», «Резать» are tiles of the «Строить» row (`src/ui/toolgroups.rs`, group:build → its «…»).
- Hand edits of a «Строить» part: vertex, clip, hollow, «В мир» / «В сущность», corner and face moves call `brushes::apply_hand_edit` → `release_parts`: the part drops `rh_part` and stays as a plain func_detail in the same undo step; Ctrl+Z gives it back to «Строить». The rh_leaf props of a released part are left as they are.
- review-23 fixes merged earlier (#23 patched BVH, #21 thumbnails, #11b outside writer); `edits.py` RecordLock (#11, real file, still there after wf-merge's 03:25 chain).
- Checks on the merged build (sandbox sbq, port 27737): reclock, s6c1, s6c3, s6c4, s6c5, s6c6 pass; earlier on the same merge review1, brush_rt, carry, ent18, cx11b, cx23, cx21t, s6c2 pass. cargo test: 100 pass.
- run_checks.py runs the OWN checks from `scratchpad/<name>.py`, not from the repo: copy a changed script there before a run.

**In progress:** s6c7 (built wall → «В сущность» from the card) passes every step except the notice: the part is released, one undo step «Браши в func_detail», owners func_detail, Ctrl+Z brings the wall back; but the message «Постройка стала обычными брашами…» does not show — toast/status say only «Готово».

**Exact next step:** `src/actions.rs` `finish()` turns `v["notice"]` into the toast, and the card button does reach it (it printed «Готово»), so the `tie` reply came without the notice. Check that the `tie` op in `brushes.rs` returns the value wrapped by `with_release(v, parts)`, not a reply built after it; fix, rebuild (CARGO_BUILD_JOBS=6), copy the script to `scratchpad/s6c7.py`, run `run_checks.py s6c7`, then send main's hash to wf-merge. After that, per wf-house: `release_parts` must also drop `rh_leaf` from the leaves of a released wall in the same undo step, or a later wall on the same line takes the prop as its own. For each released `Part::Wall(w)` and each `o` in `w.openings` with `o.leaf`, remove `build::leaf::KEY` from the point entity whose value equals `build::leaf::tag(w, o)` or `build::leaf::legacy_tag(w, o)` (as follow.rs:103 does on replace); the prop itself stays. Add that to s6c7 with a wall that has a door.

## Installed build

Rusty Hammer 0.9.0 in `tools/map-editor/RustyHammer/versions/0.9.0-20261130-012045` (`current.txt` points there; the two previous versions are kept), built from `main` at a16c90b: everything merged so far (terrain items 1 and 2, light, ux, app, 6c «Блок» and face grips) plus the review fixes listed below. `target/release/` holds the same build as `rusty-hammer.exe` and `wfedit.exe`.

Checks on that build: run_checks.py all green except cx34 (known), ux_run.sh 16/16 at 1.0 and 1.5. The real `edits.py` and `gen/owner_edits.py` carry terrain's disp_edit patch (copies before it: `py_history/*.2026-11-29_before-disp-edit`); `buildmodes.py` carries the «Область» fix below.

The sandbox project file (`widows_field.rhproj` beside the test settings) keeps layers per map: ux_run.sh deletes it before every check, or a check that switches a layer off leaks into the next one.

## Stage 6c (branch `stage-6c`, worktree in the session scratchpad)

- Step 1, «Блок» (d0f85ca): the strip tile in «Правка» (Hammer preset Shift+B) drags a base on the ground; the block is grid-snapped outward, its bottom at the lower ground height rounded down to a whole unit, 128 high, func_detail, material `DEV/DEV_MEASUREGENERIC01B`. One undo step «Новый блок». Port: `brush op=box lo hi [material] [detail]`. Check s6c1: input drag, undo/redo, save and record (`add_solid`), restart, area build through vbsp with no leak or brush complaint.
- Step 2, face grips (2c96e49, installed): a selected brush shows a square on each face turned to the camera; dragging it moves the face along its normal by the grid. A face that would turn the brush inside out or lose another face is refused. Port: `brush op=face_move brush side dist`. Check s6c2.
- Step 3, «Вершины» (929d673, Hammer Shift+V): corner and edge-midpoint grips; the drag moves on the ground plane, Alt for height, Esc cancels. The new hull must keep every corner (`reshape::move_corners`, refusals Merged/Flat/Concave). Port: `brush op=corners` / `op=corners_move brush from to`. Check s6c3.
- Step 4, «Резать» (caf11ad, Hammer Shift+X): a line drawn on the level of the selection splits every selected brush by an upright plane; both halves keep the owner. Port: `brush op=clip lo hi [ids]`. Check s6c4. The «box» op now loads the material, otherwise a new block had no faces until restart.
- Step 5, the card's «Форма» (4852e19): «Сделать полым» with a thickness (default 16, refused when the walls would fill the brush), «В мир», «В сущность» with func_detail / func_brush / func_illusionary; each one undo step, the moved brushes get new ids. Palette commands, Hammer Ctrl+T and Ctrl+Shift+W. Port: `op=hollow dist`, `op=to_world`, `op=tie class`. Check s6c5.
- Step 6, shapes of «Блок» (e55e7a9): block, wedge, cylinder (3–64 sides), pyramid and the height in the tool options; the drag outline is the shape. Port: `op=box shape sides`. Check s6c6.
- All six steps are merged into main (9d9ccd8, 963959c).

## «Область» with 0 brushes (fixed 11-29 evening)

Cause: `buildmodes.py cut_area` judged a brush by its plane points, which for terrain give only the brush body (down to z −2600); the displaced surface is lifted off it by `distances` and `elevation`. On open ground every patch missed the box, so the cut kept 0 brushes and the player had no floor. Now `solid_bounds` widens a displacement brush by its largest |distance| + |elevation| before the box test (world solids and brush entities). Copy before the change: `py_history/buildmodes.py.2026-11-29_before-area-disp`.

b2.py builds «Область» at three places picked through «Места» (marks `place:<key>`): field_o0 (20 ground patches kept, BSP 181 brushes / 20 displacements), hamlet_street (1171 / 16), crypt_hall_mid (2806 / 26); each with six sky walls, the map's light_environment and sky, one spawn inside the walls, sun and spawn in the compiled entities, no leak in vbsp.log.

## Session log, afternoon 11-29

Checks: `scripts/checks/run_checks.py` runs every script against a sandbox copy (`scratchpad/sb8`, port 27735, LOCALAPPDATA and all WF_* paths inside sb8, a renamed exe copy stopped by its own PID). `src/input.rs` is the full rig: every letter/digit/F-key, `text`, raw mouse motion.

**Step 1 (installed, b3873a5).**
- «Карта сверху» on a cold cache, through input (menu button): picture in 0.3 s after the click (render 120–160 ms), cache written; reopen 0.1–0.2 s; after a save and restart the outdated cached picture shows at once and is redrawn on open. Shots `sb8/shots/mm1_cold.png`, `mm2_after_save.png`.
  - The picture on show stays until a new one comes out right; a frame that is ≥97 % one colour is retried (8 captures), then reported in the window with «Ещё раз» (review #6). Not forced through input: an empty first frame did not happen in these runs; covered by a unit test only.
  - The cache is still keyed by VMF mtime, but an outdated picture is shown and redrawn instead of dropped. A picture of unsaved edits is written without a file stamp, so the next session redraws it; a save right after a draw restamps it.
- QA #6 body drag: through input, a 100×180 px drag moved the thing 115 units and its pivot ends 14 px from the cursor.
- QA #7: a press on the Z (or X/Y) arrow shaft where it crosses the selected thing's own body now drags the body; within 30 pt of the arrow tip the arrow still takes it. Reproduced on the old exe (grabbed `z`), passes on the new one. Script `q67.py`.
- All check scripts pass except cx34's known leftover (delete, save, undo leaves remove_solid + add_solid; see Known problems).
- `edits.py build` (outside git, copies in `tools/map-editor/py_history/`): the plain path now runs at normal priority on every core; `--gentle` keeps idle priority on half the cores, also for `--mode`.

**Step 2 (installed, 03fa6bc): `build` merged** (limits window, build modes dialog; branch commit 6d24eb0 made install opt-in).
- Through input (`b2.py`): the status-bar chip opens «Лимиты движка» with numbers (shot `b2_limits.png`); «Собрать» opens the dialog with Черновик / Область / Полная and estimates, nothing ticked (install, launch, gentle all off; `b2_dialog.png`); Черновик from the dialog: exit 0 in 20 s, BSP in `sb8/out`; F9 → Область: exit 0 in 5 s; Полная cancelled with the job window's «Отменить». The game's maps folder was not touched.
- The legacy `build` command and the MCP tool default to install=false; `gentle` added to both and to `compile`.
- Plain `edits.py build` in the sandbox: 59 s, `-threads 16`, no `-low` (it was ~13 min under load).
- Not run: a build with install, «Открыть в Garry's Mod», gentle mode timing; Область picked 0 brushes around that camera spot (149 entities) — not looked into.

**Step 5, QA items (committed through 2228a78, NOT installed: the owner had the installed Rusty Hammer open at 16:3x, so the build stays aside in the integrator's target dir).** Each reproduced on the previous build first where the check could run on it, then verified through input:
- #8 box select: skips sky_camera and anything whose origin is behind or under the world (`q8.py`; old build took sky_camera 8010).
- #9 card numbers: typed values apply on Enter/focus loss as one undo step, nothing moves while typing (`q9.py`; old build: 3 steps for «777»). Same for the light, sprite, sound and face-mapping number fields.
- #10 undo to the saved state clears «не сохранено» and «Моё»; redo, save, undo past the save all consistent (`q10.py`). `touched` is now «differs from how this session found it».
- #18 autosave is removed on a clean exit and put aside as `.discarded.vmf` on «Выйти без сохранения»; next start offers nothing (`q18.py`, two real window closes, 1-min autosave).
- #17 «Своё имя» field follows the selection; a clicked structure shows its remembered name; Ctrl+K finds named structures (`q17.py`).
- #20 Статистика → Мои правки → first row finds my edits (it already did on this build); the finder now says «мои правки» instead of `mine=true` (`q20.py`).
- #23 Alt+click copy over a tree crown lands on the ground straight below (`q23.py`; old build: z 611 in a crown).
- #19 covered by the build merge (install off, cancel, stage logs); the failure path's «Открыть журнал» not driven. #22 fixed on `app` (logged once per failure).
- All 24 check scripts pass except the known cx34 leftover; 51 unit tests pass.

**Step 4 (installed, 333e152): `app` merged** (merge 0772f7e). Conflicts: Cargo.toml (both deps), actions.rs (both command lists), wfedit-mcp.rs (app's tools + build's `build` description), input.rs (main's full key table kept; app's file-drop and close-window steps merged in).
- All 17 check scripts pass except the known cx34 leftover; `simple.py` now expects the «Файл» menu, sb8lib runs `rusty-hammer.exe`.
- Through input (`s4.py`, `--start`): start screen → «Рабочая копия Вдовьего поля» click → map loads; limits chip, build dialog (install off), light bar and the top-down map all work in the new shell.
- The installed version folder, run from a sandbox copy, finds its own scripts/assets and loads the working copy with the light bar and limits chip.
- Not checked: the owner's first start moving `%LOCALAPPDATA%/wfedit` to `RustyHammer` (only sandbox profiles), the real shortcuts, taskbar icon.

**Step 3 (installed, d314892): `light` merged.** The wip commit compiled; the leftovers uncommitted at the stop (terrain/soundscape accessors) were committed on `light`. Light's BSP reader is renamed `litbsp.rs` (build already had `bsp.rs` for limits).
- Through input (`l3.py`, vsync off, no background cap, 1600×900 hidden window): Ровный 7.6 ms/frame, Как в игре (быстро) 15.8 ms, запечённый 7.9 ms, overlay on 7.9–16.4 ms, back to flat 7.7 ms. Shots `l3_fast.png`, `l3_fast_overlay.png`, `l3_baked.png`, `l3_check_window.png`.
- The baked view's tooltip and status line now say «не сверено с игрой». It reads the generator's build of the map (read-only).
- The «Проверка света» window opens and the editor stays responsive; its probe, «самые тёмные места» and «ничего не освещают» buttons were not exercised. Fire/sprite glows (litglow) are on in the game-light views, not checked against the game.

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
- **Fixes from the review of 37aef68** (the code review list beside the repo):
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
- **QA report fixes** (`../QA_REPORT.md`):
  - **#3:** a structure keeps the set of things it carried when it was selected, so moving it never picks up more. A copy carries the copies of those things, so deleting the copy leaves the originals.
  - **#4:** Delete, Ctrl+D, H and «На землю» work on a brush selection (keys, strip button, `run`).
  - **#5:** `edits.py open` without `base/<map>.gen.vmf`: when the generator's build VMF predates every edit, it is used and copied as the base. The real folder only has the old `…b1.gen.vmf`.
  - **#2 and #11:** fixed by review #7.
- **edits.py:**
  - brushes are compared by their texture axes too, so a texture-only edit gets saved;
  - a brush that is both moved and recoloured is saved as `replace_solid`.

The Python files `maps_src/widows_field/gen/owner_edits.py` and `build_hammer/tools/edits.py` live outside this repository. Their changes are not in git.

## How each fix was checked

- **Through real `input` events** (mouse and keys in the editor window):
  - the 6b faces tool (fc.py, fc2.py, then a replay check);
  - QA #4 (Ctrl+D and Delete keys, qa4.py);
  - the regression scripts uxovl.py, hd.py and simple.py on the installed build.
- **Through the control port only:**
  - review #3 and #4 (cx34.py);
  - #8 (cx8.py);
  - #2 (cx2.py: crash, then restart);
  - #7 (cx7.py: set, save, replay);
  - QA #3 (qa3.py).
- **Python fixtures only:** review #1 and the replay additions (review1.py), QA #5 (open with an empty base folder against the real generator VMF, read-only).
- All the scripts are in `scripts/checks/`. Sandbox: sb7 on control port 27735, started with `sb7run.sh`.

## Branches

The merge state of `ux`, `app`, `build` and `light` is in the last section of this file.

## Known problems

- **Leftover from #3:** a brush deleted, saved, then brought back by undo is saved as `remove_solid` plus `add_solid`. The geometry is right, but the pair does not cancel out.
- **Texture comparison:** the new texture-axis check in `same_solid` has not been tried on a file saved by Hammer itself. If Hammer rounds the axes differently, untouched brushes would show up as changed. The shift tolerance is 0.05 texel.
- **Open review items (the code review list beside the repo):**
  - #5 and #6 (minimap) belong to wf-ux;
  - closed on 11-29, each with a check in `scripts/checks/`:
    - #10: headless, `where` and `problems` work, and `input`/`ui`/`explain` are refused (cx10);
    - #11: no save of the working copy while a build runs (cx11);
    - #12: a restore offer is dropped on opening another file, and an autosave from another generation of the map (over 10 % of things deleted, or over 25 % changed) is not offered (q12);
    - #13: one parser for `"id"` lines, with any spacing; keys and values with quotes or line breaks are refused (unit tests);
    - #14: edits.py forgives only the float32 rounding of point values, so a 0.05 move is recorded (q14). Brush coordinates keep 0.1;
    - #15, #29: the property cache and mass delete keep the exact ids;
    - #16 and switched-off layers: brushes and water are not picked in 3D, things are not taken by the 2D box, and 2D Top asks for its own picture (q16);
    - #22: «забыть» is an undo step and counts as unsaved (cx22);
    - #23a: parallel ray;
    - #28: a reload resets search results and problem bounds; catalogue requests before the first map answer instead of crashing (cx10).
  - closed on 11-29, second batch:
    - #9: delete, copy, hide and ground work on a brush selection from the tile, the key and the command palette (cx9);
    - #17: a structure turned by a free angle replays to the same brush texts, so its name still finds it (cx17);
    - #19: «моё» comes from the owner records found at open plus what changed this session, so it survives a restart and an undo past the save takes it off (cx19, q10);
    - #21: the catalogue's «on the map» flags follow placing, deleting and opening another map (cx21);
    - #24: a move that arrives in the release frame ends the drag where the cursor was let go (cx24);
    - #25: settings, groups and catalogue preferences are written atomically and report a failed write; take-along from the settings reaches the live selection; a refused group leaves groups alone; bookmarks refresh after any change (cx25);
    - #26: the context menu opens at the fresh pointer position;
    - #27: partial results say so, random size keeps the angles, the history counts brushes (cx27).
  - #20 in part: a still cursor over an unchanged scene reuses its ground hit and hover list. Still synchronous: scatter dabs, ground/align, problem scan, structure adjacency, remesh input, the VMF write, model import on placement.
  - closed on 11-30 (branch review-23, merged ecb6a61):
    - #18 was already closed by ent18 (a multi-solid brush entity replays as one entity);
    - #23: the world picking mesh tags each triangle with its brush; brushes changed since the input of the published mesh are passed over and tested as they are now until the background rebuild catches up, so a rebuild that ends after a newer edit no longer brings old geometry back (cx23; on the old build it lost a deleted block in one run of two);
    - #21 thumbnails: cached PNGs are decoded on a worker; a cached file that does not decode is drawn again once; a model still blank after its retries gets no picture; failed thumbnails are asked for again after two minutes (cx21t; the old build left the broken one «failed»);
    - #11: save, build and «Сохранить» over the open file refuse when another program changed the VMF since it was read or written here, and say so (cx11b). `edits.py save` takes a lock (`edit/.record.lock`, held by the process, waits up to 2 min), so two recorders no longer read one snapshot (reclock; copy before: `py_history/edits.py.2026-11-30_before-record-lock`).
  - Still open in #11: one immutable build input separate from the working copy; compile separated from publishing to the game (wf-build owns the build rework).

## Where to resume

- **Stage 6c** and the review list are merged into main (ecb6a61); full run 13 and install pending at the time of writing.
- **Then:** the 6d cost estimate, and the icon batch from the lead.
- **New icon ids from 6b** (vector placeholders, no frame): `tool_faces`, `act_eyedrop`, `act_fit`, `act_align_world`, `act_align_face`.
- **Regression scripts** are in the session scratchpad and may be gone: ovl.py, hd.py, simple.py, fc.py (faces), review1.py, cx34.py, cx8.py, cx2.py, cx7.py, brush_rt.py, carry.py. They run against a sandbox copy on control port 27735, never against the owner's files.

## Not done from the QA list

QA #9 (one undo step per keystroke in card fields), #10 (dirty flag and «Моё» after undo to the saved state), #18 (restore prompt offers undone changes), #19 (UI «Собрать» always passes --install; wf-build owns the build rework), #8 (box select takes sky_camera, sounds, sprites), #17, #20, #22, #23. The pick list, handle and minimap items are wf-ux's: see STATUS_ux.md.

## Merge state (06:27)

- `ux` is fully merged, up to 7872884. cargo test passes 29/29. uxovl.py, hd.py, simple.py, fc.py and qa4.py pass on the installed build.
  - The old ovl.py marker step is out of date by design: a click now takes the front thing, and the list opens on a right-click or on 2+ markers. Use uxovl.py.
  - The hd.py plane-square failure was in hit() and is fixed by 30e4515. It also failed on main without ux.
- A fallback worktree `tools/map-editor/wfedit-noux` (1636145 + the QA #3/#4 commit, without ux) was built for comparison only and is not installed. It can be removed with `git worktree remove`.
- `app` 7943cb9 is not merged. It renames the exe to rusty-hammer.exe, moves the data folder to %LOCALAPPDATA%/RustyHammer and adds the start screen. That is too large for the last window; merge it next session and run the regressions afterwards.
- `build` and `light` have no commits beyond main.

## Final decision (06:29)

- **Installed exe:** `target/release/wfedit.exe` (06:19:45) is built from d334873, which is main with ux merged up to 7872884, including the hd fix 30e4515. The commit after it, 726abb7, only adds this file.
- **Not merged, for next session:**
  - ux 5d34d86 (QA #6: body drag follows a flat plane);
  - build 1f8bcb6 + 4ba351e (limits panel, build modes; the dialog defaults to install);
  - light d40920b + 611f584 (game-light view);
  - app 7943cb9 + 9739df8.
  
  Each one needs the regression scripts run after it is merged.
- 06:34: main now also has ux 5d34d86 (QA #6 body drag). It also has the minimap stuck-busy fix: the UI marks a request as `queued` instead of `busy`, `request()` owns `busy`, and a timeout calls `minimap::cancel` so the button can try again. **Not installed, unverified**: built in a separate target dir only, with no regressions and no cold-cache check run before the shutdown. The installed exe is still the 06:19 build of d334873.
- app batch 2 (e988328 + merge 39901fa: projects, map copies, VMF export/import) is ready on `app` and not merged; merge it together with batch 1 next session.
