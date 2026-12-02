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
  many in all, ghosts, «Готово» — one undo step. Blocks, built parts and things; named things get names of
  their own counted on from the original (box_a, box_a_2, box_a_3…), shared names stay shared in each copy.
  A plain Ctrl+D of a named thing now renames the copy too. Module `src/repeat.rs`, command `repeat`
  (count, ring, pick, centre, info). Check `scripts/checks/free_repeat.py`.

- #4 Paint faces. In «Грани» the card has «Кисть»: with it on, a click on a face paints it with the picked
  material, a drag across faces paints each one it passes, one undo step per stroke; Alt+click takes a face's
  material into the brush; with no material yet «Кисть» opens the catalogue first. On a face's card «Заменить
  везде на карте…»: pick the new material, the card says how many faces of the map change, «Заменить» does it
  in one undo step. Face ops `paint_mode`, `paint`, `replace_from`, `replace_all`, `count`; `info` reports
  `paint` and `replace`. Check `scripts/checks/free_paint.py` (17 ok / 0 fail).

## Running the checks
`WF_FIX_EXE=<rusty-hammer.exe> WF_FIX_SB=<sandbox> python scripts/checks/<check>.py` (fixlib.py).

## Next
#11 «Зеркально по высоте» and the turning point, #14 smoothing groups on round shapes.
