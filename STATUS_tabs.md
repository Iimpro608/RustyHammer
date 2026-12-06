# STATUS_tabs — copy between maps, tabs

Branch `tabs` (worktree `wfedit-tabs`), from `integration` 86613c0.

## What there is today (study)

- **Ctrl+C / Ctrl+V** (`tools::copy` / `tools::paste`): point entities only, held in the `tools::Clip`
  resource of this window. Blocks cannot be copied at all: `Cmd::Copy` counts only the thing selection, so
  with blocks selected Ctrl+C says «сначала выберите вещь». Paste keeps the names as they were (two lamps
  named the same), puts the piece's bottom middle at the cursor, ropes are rebuilt on the copies.
- **Ctrl+D** (`Action::Duplicate`, `brushes` op `duplicate`): the full copy inside one map — blocks with the
  plinths and mech pairs they take, the things they carry, built parts with their recipes moved and own room
  groups, fresh names shared where the originals shared one, wires between copies retargeted, ropes.
- **«Мои заготовки»** (`prefab.rs`): the same thing across maps through a file — `Parts::of` takes the
  selection (things, blocks, the brush entities' keys), writes a VMF standing on its bottom middle, and
  `place` puts it down in any map with new ids, fresh names, retargeted wires, new room groups, leaf tags,
  ropes, and tells about wires that point at nothing. This is the basis for the clipboard.
- **Export / import of a VMF** (`app/history.rs`): the selection to a file and a whole file into the map;
  no names, no buildings, no placing at the cursor.
- **Groups** (Ctrl+G): `tools::Groups`, a side file `.<map>.wfgroups.json` keyed by point ids. **Layers**
  («Слои»): Hammer visgroups read from the file, `editor { "visgroupid" }` of each thing. **Places**
  («Места»): the map's bookmarks. Decals lie on face ids and cannot move on their own.
- **The document is one global**: `Editor` (doc), `History`, `Selection`, `BrushSel`, `BrushView`, `Ents`,
  `Brushes`, `Terrain`, `Groups`, the scene entities, plus many per-map statics (`repeat`, `pivot`, `faces`,
  `objhist`, `prefab::ALSO`, `crashcopy`, `content::shared`, the project and its VFS, lessons, the build
  job, shared editing). Opening another map (`AppReq::Open` → `start_reload`) builds a new scene in a
  background thread and replaces all of it; the old map is gone, and its unsaved work must be saved or
  dropped first (`ask`).

## Design (chosen)

### Copy between maps (part 1)
- One clipboard text of our own: `RUSTYHAMMER-CLIP 1`, one JSON line (from which map, counts, the own
  resource files with their paths on disk, the user groups among the copied things), then the piece as a
  VMF standing on its bottom middle — the prefab format. Kept in the window (`tools::Clip`) and put in the
  system clipboard, so it survives closing the map and reaches a second running editor. Text that does not
  start with our line is ignored quietly. Tests use `WF_CLIPBOARD_TEXT_FILE` in place of the system
  clipboard.
- **Ctrl+C** takes what Ctrl+D would copy: selected things, selected blocks with their pairs, plinths and
  what they carry, ropes whole; with only ground pieces selected, the ground pieces. Decals stay (said so).
- **Ctrl+V** puts the piece's bottom middle where the cursor points (else where the view centre meets the
  ground), as one undo step «Вставка», and selects it. Same code as placing a prefab: new ids (from the
  shared-editing lease when sharing), fresh names, wires inside the piece aimed at the copies, buildings stay
  buildings (recipes moved, own room groups, door leaves follow). User groups are made again among the
  pasted things. From another map, layer and Hammer-group marks are dropped (they name the other map's
  layers).
- Own resources (textures, models, sounds from the source map's project or a pack) that the target map
  cannot see are copied into the target's project folder; what still is missing is said plainly. In a shared
  map nothing is copied (the others would not have it), it is only said.
- **Ctrl+X** = copy, then the same delete as the Del key (blocks may ask what to do with what stands on them); one undo step brings the cut things back.
- A viewer of a shared map cannot paste: `Paste` is already among the viewer's refused edits in the
  `server` branch; `Cut` must be added there on merge.

### Tabs (part 2) — simplified, in this branch
Owner's choice: tabs «как в Chrome», one map loaded at a time.
- **Strip** above the view: a tab per map (name, an orange dot when unsaved, × on hover), «+» opens
  «Открыть карту…» into a new tab. A click switches, middle click closes. Icons `tab_new`, `tab_close`,
  `tab_unsaved`, `tab_next`, `tab_prev` (drawn by Codex per ICON_RULE, one of three variants kept each).
- **Switching** loads the other map from its file. The map left is *parked* (`tabs::leaving`, called in
  `poll_loader` when the new scene is ready, before the old one goes): unsaved work → `<data>/tabs/<key>.parked.vmf`
  (whole map + the crash-copy ident block, `crashcopy::park`), never the user's file; camera, pick, undo list,
  «my edits» marks kept in memory. Coming back (`tabs::arrived`): `crashcopy::load` against the file, the
  difference laid over as one step (`changes_between` / `lay_back`, the same code as «Восстановить»), then the
  kept undo list replaces it if the file is the one it was made against; camera and pick back.
- **Restart / crash**: `tabs.json` and parked copies stay; after a restart the work comes back as one undo
  step and a note says so once. The parked copy stays until the map is saved or undone to its file
  (`tabs::clean` from `autosave`), so a crash right after a switch loses nothing; the crash copy of a parked
  map is removed when it is parked (it would offer the same work twice).
- **File changed on disk while parked**: the work is not laid over it; it is written as `<map>_copy.vmf`
  beside it (as «Восстановить» does for an old crash copy) and the user is told.
- Opening another map (menu, «+», recent) no longer asks to save: the current one is parked. A forced open
  (control port `force`, «Не сохранять») drops changes as before.
- Ctrl+Tab / Ctrl+Shift+Tab; Ctrl+W and «Закрыть карту» close the tab (the usual question if unsaved), and
  the neighbour tab takes the window. × on a tab not on screen with parked work asks: «Открыть вкладку» /
  «Закрыть без сохранения» / «Отмена».
- **«Онлайн»**: while editing together the tab cannot be left — a click or Ctrl+Tab says «Сейчас вы правите
  карту вместе с другими. Чтобы перейти на другую вкладку, сначала выйдите из совместной правки: «Онлайн» →
  «Отключиться…» (в своей комнате — «Закрыть комнату…»)». Leaving
  the room silently would surprise a beginner; parking a shared map is meaningless (the server keeps it).
- Lessons, the build and the clipboard: unchanged. A lesson or a build belongs to the map on screen; the
  clipboard outlives a switch, so Ctrl+C in one tab and Ctrl+V in another needs nothing extra.
- Control port: `tabs` op state / switch (index|path) / next (back) / close (index|path, choice).
- Not kept across a switch: the current tool, hidden things, the working copy's «not recorded for the
  generator» flag (the map stays unsaved; saving it records as usual).
- While a map loads, the strip shows «Открываю <карта>…» with a spinner, and the target tab spins. Many tabs
  narrow down to fit (name cut with «…», the full path in the hint). In a short view (1.5 on 1280×800)
  «С чего начать» has lower tiles so the keys panel and the light switch fit above it.
- Nothing parked is deleted by a fix-up: a parked copy that cannot go back, the parked work of a file that
  «Сохранить как» wrote over, and crash copies older than parked work go aside in `<data>/tabs/*.kept*.vmf` /
  `*.older*.vmf`. A failed parking keeps the last good parked copy and writes the crash copy at once.
- The kept undo list comes back only on the same file content (size, time and hash) and only when the work it
  ends on came back too; laid-back work (states, blocks, brush-entity keys, world keys, build areas) is one
  undo step.

- **Two windows**: one window keeps the tab list and the parked copies. It holds `<data>/tabs/tabs.lock`
  open for as long as it runs (the file holds its process id, for the log); no other window can open it for
  writing meanwhile, and the system lets go of it however the window ends, so a crashed window's lock is
  taken by the next one. Shots, benches and headless runs never claim it. A second window says on its strip
  (and on the start screen) «Вкладки открыты в другом окне редактора — здесь только эта карта», shows only
  its own map, never reads or writes the list or a parked copy, and opening another map there asks the usual
  question about saving.
- **Lessons**: a lesson's practice map (file `urok_…`, made for it) is marked in the list and shown on the
  strip only while open or holding unsaved work. «Закончить» and «Закрыть» on the end card save it, close it
  and bring back the map the person was on before the lesson (in a second window too). Begun from the start
  screen there is nothing to go back to and it stays the one map open; left behind with nothing unsaved it
  drops out of the list at the next switch. A save that fails leaves it open. A lesson on the person's own
  empty map («С чего начать») does not mark it.
- **Start screen**: «Открытые вкладки:» above the recent maps, an orange dot on those with unsaved work; a
  click opens the tab and its parked work comes back; middle click or the right-click «Закрыть вкладку»
  closes it (a parked one asks first).
- **Crash copy over laid-back work**: when a map comes back from its tab with work laid over it, a crash copy
  another window left for the same file is not laid over that work (it was made without it); it is offered
  as a map of its own (`<map>_copy.vmf`), as an old copy is.
- **Closing after the picture**: a close waits a few frames for the recent-list picture; an edit made in
  them is no longer dropped — the close asks about it.
- **Lesson asked for its map while the open map's question is up**: it waits; «Отмена» drops the lesson
  instead of starting it on the person's map. «Дальше» in a second window keeps the way back to the map
  before the first lesson.
- Saving writes through a temporary file per process (`<map>.vmf.<pid>.wfedit-tmp`).
- **Pick**: the editor keeps one kind picked at a time (a thing picked ends a block pick, `brushes::system`),
  so a mixed pick cannot exist; a switch brings back the blocks with the block the pick grew from and its
  reach («больше / меньше» go on from there), else the things.
- **Undo after a save** (the rare refusal): the block's owner was checked by its class against the shell the
  step kept; when the same step had changed the class (func_detail → func_brush) the check saw another entity
  and refused. Now the entity counts as the same when its keys and outputs equal one side of the step's own
  change; a different entity with the same id and class still does not take the block. Two tests.
- **Switch time** (item for the log): each switch logs «… прочитана и собрана через N с после нажатия». For
  Widows Field (29 MB, 24 unsaved changes) → the small map at 88 % CPU: the small map is read and built in
  0.14–0.18 s in the background; parking the Widows Field being left takes 61–2027 ms on the main thread
  (the whole map with its work written to the parked copy); laying the small map's work back ~0.1 s. The
  earlier 3.5–10 s readings were the same parking plus the loader and frames starved under full load (the
  editor runs below normal priority), with the crash-copy writer of the big map competing on its own
  thread. The window shows the spinner meanwhile; only the parking holds it.

Open (known, not fixed here):
- A failed parking cannot refuse the switch any more (the new map is already loaded): the crash copy has the
  work instead and the user is told.
- The disk check runs on the bytes the loader read; a save by another program in between is not seen.
- Parking a big map holds the window up to ~2 s under load (whole-map write on the main thread).
- Outside Windows there is no exclusive file lock: two windows would both keep the list.
- Two windows saving the same file at the same moment: each checks the disk, then writes; the check and the
  write are not one step (older than tabs; the second save then wins).
- Undo puts a block back under its entity when the entity has the same class even if its name or outputs
  changed since (a renamed entity is still the same one; only a class change is taken as another entity).
- A room's map shows its cache file name on the tab («shared-…»).
## State

- [x] part 1: clipboard between maps, Ctrl+X, icon `act_clip_cut` (1d8312d … 4be279b)
- [x] review of part 1, fixes in 57ba881; regression test `every_command_has_a_definition` (eb6a391)
- [x] on the 57ba881+ build: `cargo test --workspace` 658 ok / 0 failed; `tabs_clip` 1.0 ALL OK, 1.25 / 1.5
      exit 0 (1.25 menu frame looked at: Копировать / Вырезать, no crash); keyhints 1.0: 110 ok; text_fit 1.0 /
      1.25 / 1.5: 8 ok each; all 30 `ux_lesson_*` 1.0 green
- [x] part 2 code: d227dc4 (tabs); after two reviews df3f8a8, f806041, 6c51cf3; spinner 8f52754; short view
      f629567; narrowing tabs ec2e350; checks 6cbb35d, 4805b13 and the last tabs_speed commit
- [x] on ec2e350: `tabs_switch` 1.0 ALL OK; text_fit 1.0 / 1.25 / 1.5: 8 ok each. On 6c51cf3: tabs_switch
      1.25 / 1.5 frames (strip, «Закрыть вкладку?») looked at; tabs_clip 1.0 ALL OK; keyhints 110 ok;
      28 of 30 `ux_lesson_*` green, turn and back failed on the check's geometry (see the reruns below)
- [x] `cargo test --workspace` 660 ok / 0 failed (6c51cf3 tree)
- [x] on ec2e350 with the fixed checks: `ux_lesson_turn` 26 ok, `ux_lesson_back` 37 ok
- [x] switch time (Widows Field copy, 29 MB, sandbox), four runs: to Widows Field 1.6–2.8 s on a quiet
      machine (3.3–3.9 s at full load), to a small map 0.2–0.5 s (0.3 s by the clock at full load; the
      editor's own number then reads 3.5–10 s because frames wait); the 24 unsaved changes came back every
      time. Over a second the strip says «Открываю …» with a spinner and the status bar shows the load stage
      (frame `tabspeed_switching_to_wf`)
- [x] merged `batch-next2` 8fb574c (f7a9cf8); two windows, lessons, start screen, undo, pick: 0563f64 … af5337b
- [x] on af5337b: `cargo test --workspace` 742 ok / 0 failed; i18n missing 0; `tabs_switch` 1.0 ALL OK (pick
      with its reach back, menu 5 rows inside); `tabs_two` ALL OK (19 checks, start-screen frame with the dot
      looked at); `ux_lesson_offer` 18 ok, `ux_lesson_back` 37 ok, `ux_lesson_mech` 13 ok
- [x] on e9479de: `tabs_switch` 1.25 / 1.5 ALL OK (whole walk, menu inside the window, frames looked at),
      1.0 «Простой» ALL OK; `ux_lesson_look` 25 ok; `tabs_room` all ok (refusal in words, frame looked at;
      after «Отключиться» the click opens the map); `tabs_speed` ALL OK at 88 % CPU (stages above)
- [x] merged `batch-next2` 7866df6 (3610a04). One conflict, `assets/lang/en.json` (both sides added entries at
      the end; both kept, no duplicate keys). Everything else merged on its own. Added on top: the ground size
      and «Добавить землю» windows drop their found piece, drag, draft and question when another map takes the
      window (`groundsize::map_replaced`, from `drop::map_replaced`): `Editor.revision` starts at 0 on every map,
      so a piece found on one map could match on the next.
- Per-map state after the merge: added ground, tiers, a model part's material (`rh_mat<k>` keys) and the sky
  live in the map and come back with the tab and its unsaved work. Step/snap and the build card's plinth switch
  (`BuildUi`, for new buildings) are tool settings and stay global; a built plinth is part of its house.
  The viewer refusals of the new commands come with batch-next2 (`collab::client::viewer_cmd` / `viewer_action`);
  a second window holds one map and edits it as any editor does, so it has nothing extra to refuse.
- [x] on the merged build (3610a04, «Простой», 1280×800): `cargo test --workspace` 785 ok / 0 failed; i18n missing
      0 of 8464; `tabs_state` ALL OK (18 checks: added ground 64 → 68, tier 68 → 69, part material, sky; all back
      after B and back, undo list kept, each step undoes and redoes, save → close → open keeps them; frame looked
      at); `tabs_start_fit` 1.0 / 1.25 / 1.5 Russian and English ALL OK (five long names, the dot, nothing cut
      or overlapping, the list above «Последние проекты», no Russian in English but map names; 1.5 frame looked
      at); `tabs_switch` 1.0 «Простой» ALL OK (32); `tabs_two` ALL OK (19); `tabs_clip` 1.0 ALL OK (21);
      `tabs_room` all ok; `tabs_speed` ALL OK (to Widows Field 1.7–2.4 s, to the small map 0.24–0.36 s);
      in «Простой»: `ux_lesson_offer` 18 ok, `ux_lesson_back` 37, `ux_lesson_look` 25, `ux_lesson_mech` 13
- [x] with the side-id fix on top: `cargo test --workspace` 786 ok / 0 failed; `tabs_state` 1.0 ALL OK
- [x] merged `batch-next2` aeff8c3 with the tool column and panels (7a06eba, clean). Fixed (ac794ae, 83b7b3c):
      when another map takes the window, nothing of the old one acts on it — a held side / corner / handle
      drag or press, rope and shape point drags, the selection press, a ramp's first point, the «удалить много»
      question, an armed «Создать воду» / «Новый рельеф» drawing and its question, a running erosion pass (its
      result went to the new map's ground); the «Строить» found-parts cache and «Добавить землю»'s own material
      are dropped. Section titles are translated before capitals (35a5e87: «МАТЕРИАЛЫ МОДЕЛИ · 1» in English).
      Merged `batch-next2` ffbc1c7 (c161240, clean: scale limit, ownport slots together).
- [x] new checks: `tabs_drag` (the held drag through Ctrl+Tab; fails on the build before the fix, passes after),
      `tabs_column` (each group's column below the tab strip and inside the window, tabs unmoved and working);
      `tabs_state` also checks «Добавить землю» closed on B and where the ground lies, not only the count.
- [x] round 4, 1280×800, on 83b7b3c / 35a5e87 (1.5 dropped: the scale stops at 125 %):
      «Простой»: `tabs_switch` 1.0 / 1.25 ALL OK (32), `tabs_state` 1.0 / 1.25 ALL OK (20), `tabs_drag` 1.0 / 1.25
      ALL OK (9), `tabs_column` 1.0 / 1.25 ALL OK (9), `tabs_clip` 1.0 ALL OK (21), 1.25 menu frame looked at.
      «Полный»: `tabs_switch` 1.0 / 1.25 ALL OK, `tabs_state` 1.0 ALL OK, `tabs_drag` 1.0 / 1.25 ALL OK,
      `tabs_column` 1.0 / 1.25 ALL OK (frame looked at), `tabs_clip` 1.0 ALL OK.
      `ux_column` 1.0 / 1.25 in «Простой» and «Полный»: 272 ok each. `text_fit` Russian 1.0 / 1.25: ALL OK;
      English 1.0 after the heading fix ALL OK (11). `cargo test --workspace` 792 ok / 0 failed (35a5e87).
- [x] round 5 (06.12): merged `batch-next2` 38e1d38 (bafcfda; one conflict in `ui/starter.rs`: the lower tiles
      under the tab strip kept, the title and buttons on two lines from batch-next2). 652457c is not in
      batch-next2 yet. `tabs_gestures` (new, 0ff9766 / 2505523): a cut line, a road by points and a plant stroke
      carried through Ctrl+Tab leave B as it was; on the build before the map-change rule (35a5e87) the road was
      built on B and the stroke planted there (5 FAIL), on 2505523 ALL OK.
      On bafcfda+ (1280×800): «Простой» — `tabs_drag` 1.0 / 1.25 ALL OK (9), `tabs_gestures` 1.0 / 1.25 ALL OK
      (24), `tabs_start_fit` Russian and English 1.0 / 1.25 ALL OK, `tabs_clip` 1.25 menu frames, `tabs_room`
      ALL OK (8), `tabs_two` ALL OK (19); «Полный» — `tabs_state` 1.25 ALL OK (20), `tabs_drag` 1.0 / 1.25 ALL OK,
      `tabs_gestures` 1.0 / 1.25 ALL OK; English `text_fit` 1.25 ALL OK (11). No lost video device this time.
      `cargo test --workspace` 799 ok / 0 failed on bafcfda. Logs and frames: `scratchpad/tabs/keep`.
- [x] round 6 (06.12): merged `probe-1206` e461aca (1ce89d7; conflicts in `cmds.rs` — Paste keeps the shared-editing
      and piece-in-clipboard checks — and `ui/decal.rs` — `drop_held` and the new `held` side by side). Tab and cut
      icons redrawn in the set's style, the main shape tinted under its outline (acfb2c6); icon README brought up to
      the table (5b28767). Low review points a person sees: on a map change «Положить землю» closes and the ground
      selection goes (`groundsel::map_replaced`), the card's model-material pictures and brush marks are read again
      (`CardUi::forget_pictures`) — ce54d5d, with tests. The see-through context menu was already fixed in probe
      (7a2ba4e). `cargo test --workspace` 849 ok / 0 failed (ce54d5d).
      On ce54d5d, 1280×800, «Простой» then «Полный», 1.0 and 1.25: `tabs_column` (9), `tabs_gestures` (24),
      `tabs_drag` (9), `tabs_state` (20) ALL OK in all eight; `tabs_clip` 1.0 ALL OK (21) both modes, 1.25 menu frame
      looked at; `tabs_room` (8) and `tabs_two` (19) ALL OK both modes; `tabs_start_fit` Russian / English 1.0 / 1.25
      ALL OK. `text_fit` Russian and English 1.0 / 1.25 ALL OK on acfb2c6 (the build before the two map-change lines).
      No lost video device. Logs and frames: `scratchpad/tabs/keep/r6`.
- [x] round 7 (06.12): merged `batch-next2` 004b526 (0.9.2, lesson «Назад» fix a2912a5, access keys behind
      `licensed`) — 9446413, one conflict in `ui.rs` (`pub(crate) mod start` with `mod tabstrip`).
      `cargo test --workspace --release` 857 ok / 0 failed. On 9446413, 1280×800, scale from WF_SCALE only (the
      settings keep ui_scale 1.0): «Простой» 1.25 and «Полный» 1.0 — `tabs_gestures` (24), `tabs_drag` (9),
      `tabs_state` (20), `tabs_column` (9) ALL OK; `tabs_room` (8), `tabs_two` (19) ALL OK; `tabs_start_fit` Russian /
      English 1.25 ALL OK; `text_fit` Russian / English 1.0 / 1.25 ALL OK; `ux_lesson_back` 1.25 «Простой» ALL OK (37).
      No lost video device. Logs: `scratchpad/tabs/keep/r7`.- Seen, not tabs: at 1.25 in «Простой» the weather offer still stands at the view's right edge half way down, not
  top right, and the road panel covers its switch row (`keep/r6/offer_125_s_road.png`, `offer_125_s_start.png`;
  rects in `offer_125_s.txt`), on ce54d5d with e461aca.
Next, in order:
1. Done in round 6 (652457c came with probe-1206).
2. The second review's points are fixed by one rule (unit tests; proved with the editor by `tabs_drag` and `tabs_gestures`, round 5):
   when another map is put in place (`drop::map_replaced`, from the loader before the new document goes in, and
   on close), everything the old map holds or has waiting ends without doing anything —
   - the hand lets go: held mouse buttons and keys are released in the input state (Ctrl, Shift, Alt stay, so
     Ctrl+Tab, Tab goes on), so no held stroke, release or Enter of the old map reaches the new one;
   - map edits the interface queued for the old map and still waiting behind the load (a confirm pressed while
     the next map opened) are dropped; the control port's commands and requests without a map stay
     (`Actions::drop_old_map`, `Pending.from_view`);
   - «Выбор» in hand, and every tool drops its unfinished gesture: cut line and bevel, hole, shape outline,
     block outline, figure, text, rope, ladder, decal, wire pick, road / path by points (`ShapeDraw`), the
     scatter / erase stroke and its tally, the sculpt stroke record, the area to populate, `UiState.drag`;
   - the ground follow-up reads only patch numbers the ground has (`sculpt::follow_ground`);
   - erosion's stop flag is cleared with the pass.
   Tests: `a_confirm_pressed_for_the_old_map_does_not_run_on_the_new_one`, `the_hand_lets_go_of_the_old_map_but_ctrl_stays_down`,
   `unfinished_lines_cuts_and_roads_of_the_old_map_are_dropped`, `a_stroke_held_over_a_map_change_is_forgotten`,
   `the_old_grounds_patch_numbers_are_not_read_on_new_ground`, `a_stop_pressed_for_the_old_erosion_does_not_stop_the_next_maps_first`.
   `cargo test --workspace` 799 ok / 0 failed.
- The lost video device in `tabs_state` 1.25 «Полный» (21:44): the editor started at 21:44:40 after waiting
  2520 s for a slot, opened the small test map B at 21:44:42 and lost the device at 21:44:45, before the check's
  first input («СБОЙ видеокарты: DeviceLost Device is lost», bevy «Caught DeviceLost error: Unknown»). The log
  has no video memory figures (only the adapter: RTX 5070 Ti, driver 621.01, Vulkan). Editors on the machine
  just before the slot was given: three (a `ux_column` 1.25 of this branch, a `lessons3` lesson check, a
  `wfcollab` editor), one of them leaving to free the slot; other executors' runs were starting and stopping
  around it. If it happens again after the pause, it is a finding of its own.
3. Open, low: a viewer's dry ground preview may write a project material file (not the shared map).
- Known, not fixed here: `doc::peek_id` gives the same id again once a shared-editing lease runs out
  with no next range (any big operation, not only paste); wildcard wires and rope names in a copied piece
  behave as in Ctrl+D and «Мои заготовки»; groups made by a paste are not part of its undo step.
For the merge: the `server` branch's viewer list must refuse `Cmd::Cut` / `Action::Cut` like Paste.
New strings for translation: «Вырезать», «Вырезать в буфер ({key:sel.cut})», «Скопировано: …»,
«Вставлено: …», «свои файлы перенесены в ресурсы этой карты: N», «в общей правке свои файлы другой карты
не переносятся — у остальных их нет», «На этой карте нет: … — вместо них видна заглушка. Подключите набор
или игру, где они есть», «Буфер пуст: сначала выберите и скопируйте (…)», «Наклейки копируются только вместе
с блоками, на которых лежат», «наклейки не копируются: они лежат на гранях блоков», «в буфере испорченный
кусок карты: …», «В буфере пустой кусок карты», вещь/вещи/вещей, блок/блока/блоков.
Tabs, new strings for translation: «Следующая вкладка», «Предыдущая вкладка», «Открыть ещё одну карту в новой
вкладке», «Закрыть вкладку», «Есть несохранённые правки», «Закрыть вкладку?», «В карте … есть несохранённые
правки. Чтобы их сохранить, откройте вкладку и нажмите «Сохранить».», «Открыть вкладку», «Закрыть без
сохранения», «Правки вкладки на месте», «Несохранённые правки карты «…» вернулись.», «Прежние шаги отмены этой
карты после перезапуска не сохраняются: отмена вернёт карту сразу к сохранённому файлу.», «Правки до перехода на
другую вкладку», «Правки не отложены», «Правки не вернулись», «Карта изменилась», the «Онлайн» and lesson
refusals, «Карта ещё открывается.», icon meanings `tab_*`.
