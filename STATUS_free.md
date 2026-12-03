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
- Outline block as one block (538c50b).
  - Recipe: the owner keeps `rh_outline` = `outline1 p=x,y;… z=z0,z1` (`polyblock::{format, parse}`), the
    way built parts keep `rh_part`. Move, turn, mirror and copy carry it (`mech::carry_keys` →
    `polyblock::carry`; a tilt makes it `plain`). Every hand edit (cut by line, hole, bevel, shape cut,
    stretch, vertex…) goes through `apply_hand_edit` and sets it to `plain`. `polyblock::fits` (volume =
    area·height, corners on the two levels and inside the outline) guards any other path, so a recipe that no
    longer matches the pieces is never offered.
  - Card: «Блок по контуру», «{w} × {d} м, высота {h} м · material»; no «Слить в один», no «Вычесть», no red
    piece. «Размер и место» adds «Высота» (all pieces rebuilt together, one undo step) and «Повернуть»
    (whole block about its middle); lift and place X / Y as before. A cut or drilled one says it is now an
    ordinary build (right after the cut: «Ctrl+Z вернёт его») and offers no corner editing.
  - «Править углы» (chip, icon `act_block_outline`, variant a of three on the card at 1.0: the L block with
    corner dots; b's dashed dragged corner and c's base lines blur at chip size): handles on the top corners,
    drag a corner (grid, Ctrl free), click a side adds a corner, Backspace / Delete removes the one under the
    mouse (not below 3), Esc or «Готово» leaves. The ghost is green, red with the reason; a refused edit snaps
    back with «Так нельзя: …». Brush op `outline_edit` (from, dist): one undo step together with the recipe
    (`join_heads`), old piece ids reused, faces keep their paint where a face of the same direction remains
    (`polyblock::repaint`). Key panel state «Правка углов».
  - Height while drawing: press on the first corner, hold Alt and move the mouse — the same `ui/lift.rs`
    height as a new box (line, metres, Ctrl without step); release closes at that height; Esc cancels the
    height and keeps the corners (`Lift::cancel`).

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

### Proof of the outline round (02.12, same exe path, rebuilt)
- Unit tests 400 passed / 0 failed (2 ignored); after merging batch 6750dc6 (f31c8af, no conflicts)
  401 / 0.
- free_outline 111 ok / 0 fail: card (title, points, no merge / subtract / cutter, height 3 m one step, every
  top at 157); corners (paint front, drag a corner: area, one step, paint kept, the new slanted side not
  painted; click on a side, drag the new corner, Delete it; a crossing drag red with the reason and refused;
  Esc; Ctrl+Z / Ctrl+Y); Alt height on the first corner (line height = card height, Esc restores, release
  makes the block that high); move keeps the outline, turn 90 keeps it editable and the area, the copy's
  outline is shifted by the copy offset, a cut makes it plain, save → reopen keeps an editable outline and
  its height edit works.
- On the final build, all at 1.0: free_cut 48 / 0, free_hole 70 / 0, free_bevel 31 / 0, free_size 22 / 0,
  free_repeat 20 / 0, free_paint 17 / 0, free_mirror 9 / 0, free_smooth 12 / 0, ux_lesson_blocks 20 / 0,
  s6c15 19 / 0 (it typed heights in units; now metres, like s6c17 / s6c18), s6c17 29 / 0, s6c18 49 / 0.
  Logs `<scratchpad>/final_<check>.log`, shots `<scratchpad>/final_sb_<check>/shots`. On the build after
  the batch merge: free_outline 111 / 0, ux_lesson_blocks 20 / 0, free_cut 48 / 0.
- Frames looked at: card with «Править углы» (three icons), corner drag ghost, red crossing ghost with the
  reason, Alt height line with metres, plain-build note after the cut, the hut and the house from low.

### Outline block after review (02.12)
- «Зеркально по высоте» keeps the recipe: `polyblock::moved` takes a z flip (levels transformed and sorted,
  corners kept) and refuses only a real tilt; unit test in `the_recipe_follows_the_block`.
- A side pressed grabs a new corner under the mouse; let go without moving, nothing changes and no step is
  made (it used to stay drawn and vanish). Hints say «потяните сторону — появится новый угол».
- Deleting some pieces of an outline block sets its `rh_outline` to `plain` in the same undo step (brush op
  `delete`), so the rest is an ordinary build for the right reason.
- Unit tests 401 / 0 (2 ignored); free_outline 123 ok / 0 fail (new: side press-release no corner and no
  step, press-drag one step; mirror by height → still «Править углы», a corner drags after it; one piece
  deleted → outline dropped, Ctrl+Z brings it back), free_mirror 9 / 0, ux_lesson_blocks 20 / 0, all at 1.0.
  Frames looked at: the mirrored L with «Править углы», the card after a piece deleted.

### Outline block on a wall or slope (02.12, fb89fd9)
- «По точкам» on an upright or sloped face: the pointer over a side that is not a level top (more than about
  18° off level) takes that face (`blockpts::face_under`: the brush under the ray, its side whose plane
  matches the hit); corners are clicked in that plane on its grid, the block grows out of the face by
  «Толщина» (card and Alt drag, the line and the words by the pointer say thickness). `rh_outline` keeps the
  plane after `f=o;u;v;n` (`polyblock::Frame`); old values without it read as the ground's. «Править углы»
  works in the plane; move, turn, mirror and copy carry the frame (a tilt of a floor block now carries it
  too instead of going plain). A block on a wall is not called «висит» on the card.
- free_outline section 1e: arrow sign on an upright wall (7 corners, whole units, Alt thickness, card edits,
  turn, mirror) and a buttress on a 45° wedge slope (corners off the grid); both byte for byte after
  save → reopen, draft build clean.

### «Труба» and «Купол» (02.12)
- Two more forms in «Блок»: one drag of the footprint, a few numbers on the panel, nothing else. Module
  `src/roundblock.rs`, brush ops `round` (lo, hi, shape pipe|dome, sides, rings, wall, arc, dist) and
  `round_edit`; the owner is one func_detail with `rh_cut` and `rh_round` = `round1 k= r= h= n= m= t= a=
  f=o;u;v;n`, the same ownership as the outline block (one click picks all, one undo step, carried by
  move / turn / mirror / copy through `mech::carry_keys`, any hand edit or a deleted piece → `plain`).
- Труба: wedges between an outer and inner ring (ellipse of the drag), «Толщина стенки», «Сторон»
  8/12/16/24 (12), «Отрезок» целая / половина / четверть; corners rounded to whole units while the axis runs
  along a world axis (every face holds two lines along it, so it stays planar); joints nodraw, the ends of an
  open pipe show; curved faces in smoothing group 1, texture u runs on round the ring by arc length.
- Купол: round footprint, height half the width unless Alt gives one (panel «как половина ширины»),
  «Толщина стенки» 0 = solid (one frustum per ring), else 12 × 4 curved tiles; «Сторон», «Колец» 2–8.
  Corners stay off the grid (the faces are planar by symmetry only): proven by byte-for-byte reopen and a
  clean draft build. Heavy note on panel and card from `limits::DEFS` (brushes 21 845, brush sides
  131 072): shown above 0.4 % of either.
- Card «Труба» / «Купол» with its own icon (`act_block_pipe`, `act_block_dome`, variant a of three each:
  b's faceted tube and bell-like dome, c's cut-aways read worse at 40 px), size line, the numbers (each a
  rebuild in one step, paint kept where a face stays on its plane or way), turn; no «Слить в один», no
  «Сделать полым». A red ghost with the reason by the pointer when the numbers cannot make it.
- The editor's quick light view shades faces flat (it ignores smoothing groups); the round look is seen in
  «Как в игре (запечённый)» after a build, which the checks shoot.
- Brush `info` lists up to 256 ids (was 64), so a whole dome is listed.

### Proof of the wall outline, pipe and dome round (02.12, same exe path, rebuilt)
- Unit tests 407 passed / 0 failed (2 ignored).
- free_pipe 57 ok / 0 fail: panel, ghost, red ghost with the reason (wall over half the pipe), drag → 12
  closed convex wedges on whole units, volume near π(R²−r²)h, joints hidden face to face, curved faces
  smoothed, texture seam continuous; one step, one click picks all; card: wall, sides, half (arc wall, ends
  shown), quarter by Alt height; move / copy / delete as one; save → reopen byte for byte and still a pipe;
  draft build clean, 21 brushes in the BSP for 21 blocks; a cut makes it an ordinary build, Ctrl+Z back.
- free_dome 40 ok / 0 fail: solid 4 rings, hollow 48 tiles (empty inside), 6 rings, height 3 m, 24 × 8 heavy
  by the limits, five Ctrl+Z back, a second dome by Alt height; corners off the grid read back byte for
  byte; draft build clean, 58 brushes for 58 blocks; one piece deleted → ordinary build, Ctrl+Z back.
- Whole set at 1.0: free_cut 48 / 0, free_hole 70 / 0, free_bevel 31 / 0, free_outline 167 / 0, free_size
  22 / 0, free_repeat 20 / 0, free_paint 17 / 0, free_mirror 9 / 0, free_smooth 12 / 0, ux_lesson_blocks
  20 / 0, s6c15 19 / 0, s6c17 29 / 0, s6c18 49 / 0.
- Frames looked at: pipe and dome cards with their icons, half pipe, red ghost, hollow and heavy dome, both
  in the baked light of their build (the pipe's side shades evenly round, no facet steps). Not explained:
  black patches on the ground beside the dome in that baked frame (ground, not the dome).

### After review of 6b2212f (02.12)
- Pipe corners snap in the pipe's own frame (whole offsets from its middle along its own axes; a new
  pipe's middle goes to a whole unit, so a square pipe is whole in the world). Each wedge is a prism over
  four snapped corners, its faces flat at any turn; a rebuild after any rigid motion gives back the turned
  pieces exactly. World snapping after a 30° turn grew a 12-sided pipe's volume by 4 % (outer corners round
  out, inner in) and moved every corner. A pipe whose snapped outline would not be strictly convex keeps
  exact corners. Unit tests: every combination of sides / cut / wall at radius 10…1000 gives closed convex
  wedges whose corners are exactly the eight they were made from; turned 30° then taller and thicker,
  every corner is the turned snapped corner and within a unit of the turned circle; the dome and the
  outline block (ground and wall) after 30° still fit their recipes and rebuild.
- A refused pipe or dome no longer raises a toast: the reason stays by the pointer for 4 s (`round.refused`).
  Toasts in general rise above the keys panel, the light switch with its offers, the lesson cards and the
  starter tiles (`ui::toast_bottom`, last frame's area rects). text_fit has the case.
- The bar over a selection goes above the selection's whole box on screen (all eight corners) and its
  handles, under it when there is no room, beside it when there is none below; never over the box
  (`extra::bar_place`, both bars; mark `bar:area`). Check `free_bar.py`.
- Black bands on the ground in «Как в игре (запечённый)» beside any block standing on the grass ground (not
  the dome's doing: a plain block shows them, and so does `batch`'s build). The compiled lightmap is right:
  only the luxels the block covers are black (163–169 of 1156 on each of the 4 tiles under it, the rest lit,
  no black luxel without the block; `<scratchpad>/bsp_lux.py`), and the view's grid mapping of a
  displacement's lightmap puts every black luxel under the block (`<scratchpad>/bsp_disp_map.py`). The
  fault was the lookup: `litbake.rs` kept one displacement per vertex position, so a ground triangle with a
  corner on the edge between two tiles found no displacement shared by its three corners and fell to the
  plain-face path, whose lightmap axes on this ground run the other way along y: those triangles took the
  luxels from the mirrored rows, the dark ones under the block, and drew black bands along the tile edges.
  Now a vertex on an edge belongs to both displacements and the triangle takes the one all three share
  (a few lines). Frames after: a block and two domes on the grass ground, baked, from the side and from
  above — no bands, the soft shadows beside them stay. Shots `<scratchpad>/probe_sb_fix2_*/shots`.
- Seen, not mine, not fixed: on a new map the keys panel («Выбор · клавиши») lies over the left of the
  «С чего начать» tiles (`final_sb_text_fit_1600/shots/text_fit_fit_toast.png`).
- Proof, all at 1.0 on the rebuilt exe: unit tests 410 / 0 (2 ignored); free_pipe 73 / 0 (new: turned 30°
  and then «Высота» 3 m, every corner on its turned snapped place; a copy turned 30° with a 0.5 m wall,
  corners off the grid, byte for byte after save → reopen, still a pipe, in the clean draft build; after a
  refused drag the reason stays by the pointer and no toast), free_dome 53 / 0 (turned 30° and lower, every
  corner on its half ball; a second dome kept turned through save → reopen and the build), free_outline
  179 / 0 (the L turned 30° then 4 m; the sign turned 30° then 0.5 m thick, its plane turned; a turned copy
  of the sign byte for byte through the file), free_bar 41 / 0 (block, house wall, pipe; above, front,
  close: bar clear of the box and handles, the topmost grip dragged while the bar shows), text_fit
  1600×900 5 / 0 and 1280×800 5 / 0 (new toast case: raised above the starter tiles), ux_lesson_blocks
  20 / 0. Other free_* and s6c* not rerun after this round (they ran clean on 6b2212f).

Next step: after the merge with `shape`, take `points::Points` for the corner input. Arches smoothing.

### After review of c7eac4d (02.12)
- A refused pipe or dome no longer shows its old reason after a good one: `round.refused` is cleared when
  a drag starts and when the shape is made. free_pipe 1b: refused, wall back to 16, a good pipe made 0.8 s
  later by real input, `refused` stays empty.
- Baked view: a displacement vertex keeps its single displacement inline (`DispAt::One`), a list only on a
  border between tiles. 256 tiles of power 3 (16 641 vertices, 3 645 shared), draft BSP: load 9.0 → 6.9 ms
  median, memory per loaded view 20.05 → 19.13 MB, the cut of all 32 768 ground triangles unchanged
  (7.4–9.8 ms, noise).
- Pipes saved before c7eac4d with corners snapped to the world: the feature was in no published build, so
  no such maps exist; nothing to convert.
- On a new map «Клавиши сейчас» stood over «С чего начать». The keys panel now stands on top of the starter
  tiles when they reach its corner (1280×800 and 1600×900 checked by shots). text_fit missed it because it
  compares text rows inside one box only; it now checks the panels over the view pair by pair (keys, starter
  `starter:panel`, light switch, lesson cards, toast) on the start screen and with the toast up.
- The bar over a selection is hidden in «Оптимизация» and while a cordon, new water or new ground is being
  drawn (drawing tools already hid it). free_bar: pipe picked → Alt+7 no bar, Alt+1 bar back, cordon and
  water drawing no bar, bar back after each.
- Proof: cargo test 410 / 0 (2 ignored), free_pipe 75 / 0, free_dome 53 / 0, free_bar 48 / 0, text_fit 1600×900
  7 / 0 and 1280×800 7 / 0.

### Second reading of roundblock.rs / polyblock.rs (03.12)
Each finding first got a unit test on 57f7a1a; 9 of the new tests failed there, all pass now.
- P1-1 / P1-2 real: `fits` of both now rebuilds the recipe and matches piece for piece
  (`polyblock::same_pieces`: count, each piece's volume, corners both ways). Tests: a 256 block in two
  halves, a 1024 slab with a 64 hole, a dome missing a top tile with another split through its corners,
  a pipe with wedge 0 replaced by a copy of wedge 1 — all used to fit. In the editor itself every cut,
  hole, reshape and delete already marks the block plain (`apply_hand_edit`, delete); the stale recipe was
  reachable through a file edited elsewhere or «Применить правку блока», not by our own tools.
- P1-3 real: a piece thinner than 1 unit across a face, or with corners nearer than 1, is refused
  (`MIN_PIECE`). A dome where fewer rings would fit says «…для 8 колец — поставьте не больше 3»;
  otherwise «низкий» (solid) or a wall line (hollow). Chosen over silently cutting the rings: the panel
  and the card keep showing what was asked. free_dome 1b: 16 wide with 8 rings refused by the pointer.
- P1-4 partly wrong: 1280 × 16, wall 2, 24 sides snaps to wedges 1.01 thick, not 0.045 (that is the
  unsnapped geometry). The same thickness guard now covers every pipe; the unit sweep over flat pipes
  finds nothing under a unit. No inward offset made: refusal with a plain reason instead.
- P2-5 real: `parse` of both drops non-finite numbers, sides outside 3..64, rings 1..32, arc 1..360,
  negative wall, non-unit axes; outline points are cleaned on read. Counts and the ghost are total.
  free_pipe 8: a copy of the map with every pipe's `n=0` opens and the pipes are plain.
- P2-6 partly wrong: new and edited recipes were already stored cleaned. Real for a recipe with a corner
  on a side from a file: straightness is now the corner's distance off its neighbours' line (< 0.01).
- P3-7 real: a hollow dome's top tiles have 5 sides; `side_count` is the count made (test).
- P3-8 real: a mirrored pipe/dome rebuilt its curved faces mirrored (u × v · n was +1); the frame's
  handedness now turns the texture. The seam: `angle` wraps on a whole circle, the corners there are
  bit-identical (the old ones differed by ~4e-15).
- s6c15 clicked the wall's top above the door, where the bar over the door now stands; it clicks the
  wall beside the door.
- Proof: cargo test 419 / 0 (2 ignored), free_pipe 79 / 0, free_dome 55 / 0, free_outline 179 / 0,
  free_bar 48 / 0, s6c15 19 / 0.

## «Фигуры» (round of 03.12)
- «Применить правку блока» (hand edit of a block's own size in the card) goes through the same step as the
  other hand edits: a recipe block it touches becomes plain in the same undo step (9146036, check
  `free_stale.py`: 5 fails on the old exe, 0 on the new).
- «Блок» → «Фигуры»: a gallery of 13 shapes with pictures (треугольник, ромб, трапеция, клин, многоугольник,
  звезда, стрелка, крест, сектор, арка, пирамида, усечённая пирамида, конус, шар). One drag draws the
  footprint, Alt sets the height; on the ground, a block top, an upright wall or a slope. Flat shapes are
  `rh_outline` recipes (polyblock), solid ones `rh_round` (roundblock: Cone / Ball with exact `fits`, a
  minimum thickness and strict parse), the shape itself `rh_figure`. Module `src/figure.rs`, UI
  `src/ui/figdraw.rs`. The card shows the shape's own numbers and rebuilds live (one undo step each);
  «Сменить фигуру» keeps place and size; «Править углы» turns it into a free outline, one way, with a hint.
  Pieces stay few: the arrow is 3 blocks, the star n + 1, a cone 1. Icon `act_block_figure` (variant b of three).
- Check `scripts/checks/free_figure.py` (see Proof).

## «Текст на блоке» (round of 03.12)
- «Блок» → «Надпись»: type the words, point at a face (wall, floor, a block's side) and click. Ways:
  «Выпуклый» (letters stand out of the face by «Выступ»), «Вырезанный» (cut into the block; the block keeps
  a back wall in its own id; at the block's full thickness the wall goes and the text is a stencil),
  «Отдельно» (letters stand on an upward face, turned to the camera, snapped to 8 directions; refused on
  walls). Card: words, font (Fira Sans or Hack, both with Cyrillic, open licences in «О программе»),
  height in metres (24 units at least), depth, spacing, alignment, turn, letter paint and «фон» plate paint
  (11 plain paints made into «Мои текстуры» on first use). Live ghost and «Из N блоков (на всю карту можно
  21 845)» with a warning over 400 and «проще»; characters the font lacks are boxes and are named.
- Geometry `src/textblock.rs`: ttf-parser outlines flattened with a tolerance tied to the height, corners on
  the unit grid, holes bridged, ear clipping, Hertel–Mehlhorn merge, slivers under 1 unit dropped (at most
  5 % of a letter's area below 48 units high, 1.5 % above). Letters are func_detail with the recipe
  `rh_text` (escaped). A cut text rebuilds only its own block. One text is one object: a click picks it all,
  Delete removes it and gives a cut block its face back, every edit is one undo step; a cut text cannot be
  switched to raised (make a new one).
- The rule for moving: a text goes with a selected block it touches (the wall it is written on, the block it
  is cut into), and with a text that goes; a selected text alone takes no other text along. A mirror makes
  a text plain blocks.
- Check `scripts/checks/free_text.py` (see Proof).

## Proof of the round of 03.12 (all at scale 1.0, real input, one editor at a time)
- cargo test 434 passed / 0 failed (2 ignored); on the figures commit alone 426 / 0.
- free_figure 189 ok / 0 fail: triangle, rhombus, star, arch, pyramid, cone each drawn by a drag (one undo
  step, blocks as the panel said), a number on the card (one step, volume against the formula), switched
  (trap, poly, cross, sector, frustum, ball: place and size kept), corners edited, turned 30°, mirrored,
  copied and deleted, cut by a line (the saved file has the recipe as `plain`), Ctrl+Z / Ctrl+Y per step; a star
  drawn on a wall; saved, opened again byte for byte, still the shapes; draft build clean, every block a
  brush in the BSP. Volumes: exact for triangle, rhombus, pyramid, cone (0.01 %); star and arch within
  0.4 % (whole-unit corners; the check's bound is the rounding of the outline, 1.7–2.5 %).
- free_text 82 ok / 0 fail: «ВХОД 24» and «Склад №3» raised and cut on a wall and on a slab, «ВХОД 24»
  standing on the slab; words, height, depth, turn and paint edited on the card (one step each, Ctrl+Z
  back exactly, Ctrl+Y forward again); cut right through (no back wall, Ctrl+Z gives it back byte for byte); the wall moved 128
  with what is on it, both texts went along and stay editable; Delete gives the wall its face and material
  back, Ctrl+Z brings the text back; «"}{\» ё й № % ; = kept exactly; a missing character (☃) named;
  saved, opened again byte for byte (441 pieces), still texts and editable, saved again unchanged; draft
  build clean, no leak, 449 brushes for 449 blocks. Blocks: «ВХОД 24» raised 50, standing 50; «Склад №3»
  cut 99 + its back wall; the hostile line 93. Typing 30 characters: frames p50 4.2 ms, p99 4.8 ms, max
  7.9 ms, none over 50 ms.
- Seen then, fixed in 86a75f1: Ctrl+Y selection of a text edit; status after «Сохранить как» (`file`).
- Regressions: free_stale 12 / 0, free_outline 179 / 0, free_pipe 79 / 0, free_dome 55 / 0, free_bar 48 / 0.
- Not run: scale 1.5 (by decision), the game. No outside review of this round yet.

## Plate, colour and recipe checks (round of 03.12, 86a75f1)
- «Фон» under raised letters is a plate: card and panel have «Поля таблички» (margin past the letters,
  default 15 % of the height, at least 2) and «Толщина таблички» (default 2); letters stand on it. Recipe
  keys `bm=` / `bt=`, written only when set.
- Colour: 11 flat paints, plus «свой…» — a colour picker and «Взять этот цвет»; the colour is written once into
  «Мои текстуры» as `cvet_<rrggbb>` (flat VTF + LightmappedGeneric VMT), works for letters and plate alike.
- Ctrl+Y of a text edit picks the whole text again. Height of figure, dome, pipe wall in metres.
- Refused when read back: NaN / inf / out-of-range gap and turn, a frame not unit and square or off the map
  (±32768), figure sizes over 65536. Characters the font cannot show in a line (tab, newline, combining
  marks, right-to-left, bidi controls) are refused with «В шрифте нет …».
- Delete of a block together with the text cut into it: both go, nothing comes back. A through-cut is
  refused in a block of an entity other than func_detail (door, breakable): it could not come back with its
  owner. A world or func_detail block cut through comes back as world on Delete.
- A text over the map's block limit (limits table, 21 845) is refused with a plain line.
- A text goes with a block only when it lies on the block's face (raised on it, or a cut text on its back
  wall); bounding boxes that merely touch no longer carry it.
- `status` has `file`: where Ctrl+S writes (after «Сохранить как» the new file); `map` stays the opened map.
- Seen, not fixed: the colour picker shows egui's own «U8» label and R/G/B fields.
- Not done: switching a cut text to raised — a raised text has no block of its own to give back the face;
  make a new one.

### Proof (03.12, scale 1.0, real input)
- free_text 97 ok / 0 fail (second run; the first failed only typing speed, p99 77 ms, with three other
  editors on the machine; second p50 7.5 ms, p99 25.5 ms, none over 50 ms). New: Ctrl+Y picks 66 of 66
  pieces; plate grey, 0.5 m margin (26 past the letters each side), 0.1 m thick, letters on it; own colour
  `cvet_c8783c` with its VMT; through-cut on the func_detail wall; wall and its cut text deleted together,
  nothing put back; a text on a block in front of the wall stays when the wall moves. Frames card_plate and
  own_colour looked at.
- free_figure 189 / 0 (star and arch volume bound 0.6 %), free_pipe 79 / 0. cargo test 436 passed / 0 failed (2 ignored).
- ownport.py (36c1dd9): take.lock left behind by a remove that failed while another taker read the file
  (Windows sharing violation, swallowed) — the same process then waited on its own lock and blocked every
  launch. Remove is retried; a file of one's own is taken over.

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
upright sides. s6c15 / s6c17 / s6c18 ran later the same day, see the outline round's proof.

## Next
Arches smoothing.
