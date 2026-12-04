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

### Tabs (part 2) — not in this branch, the plan
Decided: tabs are not shipped now. Copy between maps works without them: Ctrl+C in one map, «Открыть» the
other (the clipboard stays), Ctrl+V; or two editor windows side by side. Half-working tabs would lose work.

Why not now — the map is one global, and switching would have to swap all of it:
- the scene (`WorldPart`, `EntRoot`, `BrushLive` entities), `Editor`, `History`, `Selection`, `BrushSel`,
  `BrushView`, `Ents`, `Brushes`, `Terrain`, `tools::Groups`, `HideSteps`, `ViewState.hidden`, `work::*`;
- about 85 statics in 48 files, many of them per map: `crashcopy` (one copy per window), `objhist`,
  `prefab`, `repeat`, `pivot`, `visgroups`, `content` (project, VFS, shared files), `opt::*`, `cubemaps`,
  `leak`, `ready`, `bounds`, `textblock`;
- the project and its VFS: two maps from two projects see different files;
- the build job, lessons and «Править вместе» hold one map each.

How to do it (about a week with checks):
1. `tabs.rs`: `Tab { path, base_hash, diff (crashcopy::Snapshot), history, selection, brush_sel, hidden,
   hide_steps, camera, next_id, groups }`. A strip under the menu: name, a dot when unsaved, ×.
2. Leaving a tab: `crashcopy::snapshot` of the open map + the resources above, moved out (not cloned).
3. Going to a tab: `start_reload(path)`; when loaded, replay the diff like «Восстановить» does
   (`apply_mixed` / `apply_world_key`) without making an undo step, then put back its history, selection,
   camera, hidden things and groups; the crash-copy offer is not shown for the tab's own diff. If the file
   changed on disk meanwhile (`base_hash`), the diff is kept as a separate copy and the user is told.
4. Every per-map static above gets a reset on switch (today `close_map` already resets most): each one is
   checked by a test that opens A, edits, switches to B and back.
5. Limits: while «Править вместе» runs the tab cannot be left (the room belongs to it; said on the strip);
   a lesson ends when its tab is left; a running build keeps going and its window names its map.
6. Closing a tab with unsaved changes asks for that map only (`app::ask` with `After::CloseTab`).
7. Checks: two maps, an edit and undo in one leave the other alone; switching back keeps the edit, the
   undo list, the selection and the camera; closing asks; Ctrl+Tab.
## State

- [x] part 1 code: clipboard between maps, Ctrl+X, icon `act_clip_cut`, commit 1d8312d
- [x] unit tests: mapclip (3), prefab, mech — 26 passed
- [x] release build of 1d8312d: `target-tabs/release/rusty-hammer.exe`, no errors
- [ ] `cargo test --workspace`
- [x] `tabs_clip.py` 1.0 on the 1d8312d build: 21 ok / 0 fail (real Ctrl+C / Ctrl+V / Ctrl+Z / Ctrl+Y; two editors
      through the stand-in clipboard); map B compiled in the sandbox: vbsp++ exit 0, 0 problems
- [x] review: fixes in 57ba881 (Ctrl+X definition — its menu row crashed the 1d8312d build at 1.25 —, cut set,
      own copy vs. stale clipboard, picture vs. piece, pasted blocks selected, kept names reserved, ground
      start corner, safe file copy, counts from the piece)
- [ ] rebuild of 57ba881 (queued), then: `cargo test --workspace`, tabs_clip 1.0 again, frames 1.25 / 1.5,
      text_fit, keyhints, all `ux_lesson_*`
- Known, not fixed here: `doc::peek_id` gives the same id again once a shared-editing lease runs out
  with no next range (any big operation, not only paste); wildcard wires and rope names in a copied piece
  behave as in Ctrl+D and «Мои заготовки»; groups made by a paste are not part of its undo step.
- [x] part 2: the plan above; tabs not in this branch

For the merge: the `server` branch's viewer list must refuse `Cmd::Cut` / `Action::Cut` like Paste.
New strings for translation: «Вырезать», «Вырезать в буфер ({key:sel.cut})», «Скопировано: …»,
«Вставлено: …», «свои файлы перенесены в ресурсы этой карты: N», «в общей правке свои файлы другой карты
не переносятся — у остальных их нет», «На этой карте нет: … — вместо них видна заглушка. Подключите набор
или игру, где они есть», «Буфер пуст: сначала выберите и скопируйте (…)», «Наклейки копируются только вместе
с блоками, на которых лежат», «наклейки не копируются: они лежат на гранях блоков», «в буфере испорченный
кусок карты: …», «В буфере пустой кусок карты», вещь/вещи/вещей, блок/блока/блоков.