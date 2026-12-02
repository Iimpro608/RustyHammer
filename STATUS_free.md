# free — free-form editing from the gap list (HAMMERPP_GAP top 15: #5, #1, #4, #11, #14)

Branch `free` from `integration` bfe6c34. Build: own target `freetarget` in the session scratchpad.

## Done
- #5 Exact size and place of a block. The block card has «Размер и место»: width, depth, height, turn (one block),
  «Над землёй» and «Место X / Y» (any selection), numbers in metres with the units quiet beside. Width and depth
  go along the block's own turn, the middle stays, the bottom stays down; an unturned block keeps whole units.
  Each typed field is one undo step. Brush op `resize` (brush, size), `info` reports `own` {turn, size}.
  Check `scripts/checks/free_size.py` (22 ok / 0 fail). `s6c17.py`, `s6c18.py` now type the height in metres
  (not run tonight).

- #1 Many copies. After Ctrl+D (and moving or turning the copy) the card offers «Ещё так же» with a count:
  ghosts show where the copies go, one click makes them as one undo step; each copy is shifted by the same
  offset and turned by the same angle about its own middle. «Копии по кругу…»: click the centre, choose how
  many in all, ghosts, «Готово» — one undo step. Blocks, built parts and things. Names (also on a plain
  Ctrl+D of things): a copy gets a name of its own, counted on from the original (box_a, box_a_2, box_a_3…),
  only when its name is unique and it drives others by its links, or it is copied together with what drives
  it; links inside the copied batch then aim at the copies. A name several things share, or one that only
  receives links, stays: the copy joins the set. Module `src/repeat.rs`, command `repeat` (count, ring, pick,
  centre, info). Check `scripts/checks/free_repeat.py` (21 ok / 0 fail).

- #4 Paint faces. In «Грани» the card has «Кисть»: with it on, a click on a face paints it with the picked
  material, a drag across faces paints each one it passes, one undo step per stroke; Alt+click takes a face's
  material into the brush; with no material yet «Кисть» opens the catalogue first. On a face's card «Заменить
  везде на карте…»: pick the new material, the card says how many faces of the map change, «Заменить» does it
  in one undo step. Face ops `paint_mode`, `paint`, `replace_from`, `replace_all`, `count`; `info` reports
  `paint` and `replace`. Check `scripts/checks/free_paint.py` (17 ok / 0 fail).

- #11 «Зеркально по высоте» in «Расставить» next to «по X» / «по Y»: blocks flip upside down in place, things
  hang upside down (roll 180), one undo step. The turning point: with the «Вращать» tool, Alt+click on the
  selection puts the point there (a corner of the selection within 24 units wins), a small yellow cross and the
  rings stand on it, the turn buttons and rings turn about it; Esc puts it back in the middle; a new selection
  or another map forgets it. Module `src/pivot.rs`. Check `scripts/checks/free_mirror.py`.
- #14 Smoothing groups: a cylinder made by the brush op `box` gets group 1 on its upright sides; walls of a
  ring of 10 or more equal walls (the round tower) get group 1 on their long outer and inner faces, ends,
  reveals and caps stay 0, square rooms stay 0. The VMF keeps them, the draft build compiles that file.
  Check `scripts/checks/free_smooth.py`. Not covered: arches (cut by `cutout.rs`) stay faceted.

- Free cutting (batch merged in at 347ad05 first).
  - «Отрезать по линии» replaces the old drag-across «Резать» (tile and command id stay `tool.clip`; the block
    card has the chip). Two clicks on any face of the picked blocks draw the line; the plane goes through it
    square to the face, a vertical drag tilts it (15° steps, Ctrl 1°). Preview: cyan and orange halves set
    apart, the one under the pointer red. Enter keeps both, a click on a half drops it; the card has the same
    and the tilt. Several blocks at once; blocks the plane misses stay untouched. One undo step. Geometry in
    `src/freecut.rs` (`line_plane`, `split`, `fault`), UI in `src/ui/cutline.rs`, brush op `clip`
    (lo, hi, normal, deg, keep). The lesson «Блоки» step and `ux_lesson_blocks.py` now press Enter.
  - «Отверстие» (tile `tool.hole`, chip «Отверстие…»): «Вырезать форму» in hole mode. Press the middle on a
    face and drag — size; card: Круг / Квадрат / Арка, Насквозь / На глубину (depth), size, sides of the
    circle («авто» from the size, or 8–32), «Вырезать отверстие». A blind hole splits the block at the depth,
    cuts through the front slab and cuts the back slab along the same cells (round the hole nodraw, inside
    it the drawn bottom), then staggers texture shifts. `shapecut::cut_to_depth`, `hole_outline`.
  - «Срезать угол» (tile `tool.bevel`, chip): hover an edge, press and drag across the face; flat (one face)
    or «Скруглить» (several faces, smoothing group 1, sides auto or 2–8). Size can be typed. Brush op `bevel`.
  - Icons `act_hole`, `tool_bevel` (variant a of three, compared on the block card).
  - Checks `free_cut.py`, `free_hole.py`, `free_bevel.py` (+ `freegeo.py`: corners, volume, closed/convex,
    draft build with clean compiler logs).
  - Not done: a block of any outline (task 4). The hole mode lights the «Вырезать форму» tile, not «Отверстие».

### Where the free-cutting work stopped (handover)
Committed as one unfinished commit. The last edits were made after the last successful build and are NOT
compiled yet:
- `src/ui/cutline.rs`: after review — the cut applies to the blocks the preview was made for (`CutUi.ids`,
  `Halves.len`, `targets()`), the preview refreshes when the selection or a block changes (`card_keep`);
  bevel state is cancelled when another tool is taken (`draw`); `hover` added to the `bevel` ui report.
- `src/shapecut.rs`: `cut_to_depth` marks the front slab's back side nodraw by plane (`nodraw_facing`),
  not by side index.
- `src/ui/guide.rs`: guide entries for tool.clip (new text), tool.bevel, tool.hole.
- `scripts/checks/free_hole.py`: clicks «Насквозь» for the square; new asserts on the faces toward the front
  (wall face drawn, hole bottom drawn, faces between the slabs nodraw).
- `scripts/checks/free_cut.py`: Shift+click (not Ctrl) to add the second block; the tilt test measures a
  tilted horizontal plane.

Results on the build before those edits (exe `<scratchpad>/freetarget/release/rusty-hammer.exe`, scratchpad
`C:/Users/user/AppData/Local/Temp/claude/7e752c86baaa9fb9/1339560a-df86-4801-857f-dec9546b114d/scratchpad`,
build script `free_build.ps1 build|test <filter>` there, own target `freetarget`):
- Unit tests: all 392 passed (2 ignored), including the new freecut and shapecut ones
  (`a_hole_to_a_depth_leaves_a_bottom`, `plain_holes_round_square_arch_and_their_sides`, 8 in freecut).
- free_cut.py: the straight cut, Enter, volumes, textures, one undo, Ctrl+Z, tilt 15°, half picking, save,
  reopen, draft build with clean logs — ok; 5 fails were the check's own (Ctrl+click instead of Shift+click,
  wrong slant test), fixed in the script, not rerun. Sandbox `<scratchpad>/free_sb_cut` (kept, shots inside).
- free_hole.py: round hole 16 deep — 25 closed convex pieces, volume, empty to the depth and full behind,
  one undo; square through: pieces ok; 3 fails because the card remembers «На глубину» (check now clicks
  «Насквозь»), not rerun. Draft build clean. Sandbox `<scratchpad>/free_sb_hole`.
- free_bevel.py: flat 32×32 at 45° exact volume, textures kept, one undo; round between quarter round and
  flat, 4 smoothed faces; save/reopen; draft build clean. 2 fails: `hover` missing from the ui report (added,
  not rerun). Sandbox `<scratchpad>/free_sb_bevel`.
- Frames looked at: cut preview (cyan/orange halves, red half under the pointer), tilted preview, hole
  preview and result, bevel drag preview and result — all as intended.
- Not run: ux_lesson_blocks.py (lesson step now needs Enter; launcher `<scratchpad>/free_uxrun.py
  scripts/checks/ux_lesson_blocks.py` written, never run), free_smooth.py, s6c15.py.
- Codex review: `qa_cmp/logs/FREE_CUT_REVIEW_codex.txt` — its 3 points are the edits listed above.

Next step: `free_build.ps1 test ::` then `free_build.ps1 build`, fix compile errors if any; rerun free_cut,
free_hole, free_bevel (`WF_FIX_EXE=<exe> WF_FIX_SB=<sandbox> python scripts/checks/<check>.py`), then
ux_lesson_blocks (through free_uxrun.py), free_smooth, s6c15; a second Codex read; then task 4.

## Running the checks
`s6c17.py` / `s6c18.py` (nmlib) on one's own build: `WF_NM_SB=<sandbox> SBH_EXE=<exe> python s6c17.py`.

`WF_FIX_EXE=<rusty-hammer.exe> WF_FIX_SB=<sandbox> python scripts/checks/<check>.py` (fixlib.py).

## The cylinder that a drag did not draw
Not a cylinder problem. A press whose ray hits the ground exactly on an edge between two triangles of the
ground found no ground (the triangle test in `pick.rs` had no tolerance, the ray slipped between both
triangles), so the drag started nowhere and nothing was drawn; any block shape, the published build
20261202-030010-bfe6c34 too. free_smooth's points at y -64 land exactly on such an edge; (-400,-200) and
(-700,-64) drew fine. Fixed with a small edge tolerance in `pick.rs` and `terrain.rs`; unit test
`pick::tests::ray_on_a_shared_edge_hits` fails without it. free_smooth.py now fails when the hand drag draws
nothing (no fallback to the brush command).

Not yet run with the editor (editors were stopped for the integrator's run). To do next:
- `free_smooth.py` on this build: expect «the drag drew one block» ok and the cylinder's upright sides smoothed.
- A pass by hand: new small map, camera pos [0,-1400,1000] ang [38,90], «Блок», «Цилиндр»,
  drags (-400,-64)->(-272,64), (-400,-64)->(-272,-8), (600,-64)->(728,64) on the ground: each adds one undo step.
- s6c15.

## Next
Arches smoothing.
