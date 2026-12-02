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

## Running the checks
`s6c17.py` / `s6c18.py` (nmlib) on one's own build: `WF_NM_SB=<sandbox> SBH_EXE=<exe> python s6c17.py`.

`WF_FIX_EXE=<rusty-hammer.exe> WF_FIX_SB=<sandbox> python scripts/checks/<check>.py` (fixlib.py).

## Next
Arches smoothing; the block tool's cylinder drawn by hand in free_smooth.py.
