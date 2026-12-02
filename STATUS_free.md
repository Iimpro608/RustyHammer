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
  - Icons `act_hole`, `tool_bevel` (variant a of three, compared on the block card); `tool_clip.svg` (variant
    b of three: the house block with a dashed slanted cut across it — reads as «cut along a line» at 20 px
    beside the hole and bevel boxes; a — tick marks lost at that size, c — two small halves read as a blob).
  - «Отверстие» and «Вырезать форму» are two modes of one tool (`tm` rows `hole` / `shape`,
    `toolgroups::mode_now` takes the hole flag): the strip, pinned tiles and the key panel light and
    describe the one in hand; key panel rows for both. The cut card's tilt reset reads «прямо».
  - Checks `free_cut.py`, `free_hole.py`, `free_bevel.py` (+ `freegeo.py`: corners, volume, closed/convex,
    draft build with clean compiler logs). They also prove: Esc drops a drawn line / a put-down hole / a
    bevel drag without cutting, the neighbour block stays byte for byte, the «Отверстие» tile is lit.

- Block of any outline («Блок» → «По точкам»), first version, see the plan below. `src/polyblock.rs`
  (geometry, 4 unit tests), `src/ui/blockpts.rs` (corners, ghost, hint), brush op `outline`, key panel
  rows, guide tip. Pieces share one func_detail with `rh_cut`, so a click picks the whole block.
  Check `scripts/checks/free_outline.py` (26 ok / 0 fail).
- Outline block after review: an outline whose sides touch (a corner on another side, one side along
  another) or that runs back along its own side is refused with a reason (red ghost), a corner in the
  middle of a straight side is still just dropped; at most 64 corners (`polyblock::MAX_CORNERS`, a plain
  message when reached); the check of the outline under the pointer runs only when the corners or the
  snapped pointer change. Unit tests: partition (pieces convex, cover the outline once, areas add up),
  touching / folding outlines. «Отверстие» ↔ «Вырезать форму» both start clean (card button and
  command). free_outline now also moves the L by the arrow, copies it (Ctrl+D) and deletes the copy (Del),
  cuts one piece by «Отрезать по линии» and drills «Отверстие» through one piece: the block stays one
  thing, each step one undo, save → reopen keeps it; it waits on the editor's state, not frame counts.
- Seen, not fixed: the card of a picked outline block reads «Постройка · 2 блока» and offers «Слить в
  один» / «Вычесть» (one piece drawn red as the one to subtract) — as for separate blocks. For a beginner
  the L is one block; the card should say so and hide «Вычесть» there.

### Block of any outline — plan (task 4, HAMMERPP_GAP #3)
- Where: «Блок» gets the form «По точкам» beside Блок / Клин / … on its card; no new tile.
- Input: a click on the ground (or a block top) puts a corner, snapped to the block grid (Ctrl — free);
  a click on the first corner or Enter closes; Backspace takes the last corner back; the right button or
  Esc starts over. The ghost: the outline so far, the pointer as the next corner, the whole block of the
  card's height in green (red with the reason when the outline cannot be a block: too few corners,
  crossing sides, too small).
- Geometry: `src/polyblock.rs` takes a plain list of corners and a height, cleans the outline (repeated and
  straight-through corners, any winding), refuses a crossing one in words, cuts a concave one at its inner
  corners with `build::room::convex_parts` and makes one solid per piece. All pieces get one func_detail
  owner: one click picks the whole block, one undo step, brush op `outline` (from = corners, dist =
  height, material).
- Reuse after the merge with `shape`: the UI state (`src/ui/blockpts.rs`) holds only a corner list with the
  same verbs as `points::Points` (press / pop / enter / closing on the first point), so it can be swapped
  for that module without touching `polyblock`.
- Check: `scripts/checks/free_outline.py`.
- Not in the first version: dragging a corner after closing, curved sides, outlines on a wall face, a
  height by dragging (the card's «Высота» is used).

### Proof on this build (02.12, exe `<scratchpad>/freetarget/release/rusty-hammer.exe`)
Scratchpad `C:/Users/user/AppData/Local/Temp/claude/7e752c86baaa9fb9/1339560a-df86-4801-857f-dec9546b114d/scratchpad`,
build script `free_build.ps1 build|test <filter>` there, own target `freetarget`. All at UI scale 1.0, one
editor at a time through ownport.
- Unit tests: 396 passed, 0 failed (2 ignored).
- free_cut 48 ok / 0 fail, free_hole 63 / 0, free_bevel 31 / 0, free_outline 26 / 0 (each: geometry after the
  change, one undo step, save → reopen, draft build: no .lin, compiler logs without leak / invalid lines).
- Regressions: free_size 22 / 0, free_repeat 20 / 0, free_paint 17 / 0, free_mirror 9 / 0, free_smooth 12 / 0
  (the hand-drawn cylinder draws: the edge-tolerance fix holds), ux_lesson_blocks 20 / 0 (through
  `free_uxrun.py`).
- Frames looked at: cut line, preview, tilted preview, red half, kept parts; round blind hole (12 sides, the
  bottom drawn, wall texture continuous), square hole through; bevel drag preview, flat chamfer, rounded
  edge close up; outline ghost, closing on the first corner, the L standing and picked whole. Shots in
  `<scratchpad>/free_sb_<check>/shots`, logs `<scratchpad>/free_sb_<check>_run.log`.
- The green three-sided frame seen inside the blind hole is the new map's player start hull standing inside
  the test wall (its face at y −16 is the hole bottom), not the hole.
- Not run: s6c15.py, s6c17/18; scale 1.5 (by decision). No second outside review of this round.
- After the review fixes (same exe path, rebuilt): unit tests 398 passed / 0 failed (2 ignored);
  free_outline 64 ok / 0 fail, free_cut 48 / 0, free_hole 70 / 0. Other checks not rerun this round.
  Frames looked at: the L under the move arrow, the round hole through one piece of the L.

Next step: a review read of the outline block and the mode change; then the outline block's next pieces
(drag a corner after closing, height by Alt-drag as the plain block, outlines on a wall or roof face) —
after the merge with `shape`, take `points::Points` for the corner input. Arches smoothing.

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

Proven on 02.12: free_smooth.py on this branch draws the cylinder by a hand drag (one undo step) and smooths its
upright sides. Not run: s6c15.

## Next
Arches smoothing.
