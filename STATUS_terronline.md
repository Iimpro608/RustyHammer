# Ground in «Онлайн» (`terronline`): status

Base: `batch-next2` at 7af0f66.

## Why ground did not work in «Онлайн»
- On joining, the editor put the «Земля» tool down («Рельеф пока недоступно…»); making new ground, ground from a
  picture and ground from blocks were refused with the same words.
- A stroke went out as the whole brush text every 100 ms, with the server's stale check on the whole brush: two
  people on one piece of ground had every stroke but the first refused and rolled back (seen on the old build:
  A 10 refused, B 11 accepted). Each batch carried the whole ground of the touched pieces.

## What travels now (protocol 5)
- `NetKey::Ground(id)` / `NetState::Ground(Cells)` (`src/ground_net.rs`, module `doc::ground`): only the numbers a
  stroke changed. `Cells { frame, sides: [Side { side, material, rows: { block: [(row, pos, value)] } }] }`.
  - `frame`: a hash of the brush text with every dispinfo row and every displaced side's material blanked. Numbers
    fit only a brush of the same make-up; a moved or rebuilt brush refuses them («Этот кусок земли уже передвинули
    или перестроили»).
  - Any dispinfo block made of `rowN` lines travels: distances, normals, offsets, offset_normals, alphas,
    triangle_tags and any new one (names: letters, digits, `_`, up to 32). A displaced side's `material` travels
    in `material`. Painting with own textures (branch `terrpaint`) needs nothing more if it writes the brush text
    through the usual stroke path; a new per-vertex block of `rowN` lines travels as is.
- The client turns a brush change that touched only such numbers into a Ground item (`net_item`), otherwise the
  whole brush goes as before. During a held stroke it sends once a second instead of 10 times; on release the rest.
  A stroke of a few hundred cells is a few KB in the server history.
- The server takes Ground items without the stale check: the last stroke it accepted wins per number. A Ground
  item next to the whole brush of the same id in one change is refused. Journal replay after a restart checks the
  frame only (strokes are made over others' numbers).
- Others' strokes on the same piece go in around one's own unsent numbers (`my_ground`); after the server's answer
  everyone has the server's text.
- Undo/redo of one's own stroke in «Онлайн» puts back only its own numbers over whatever others did since
  (`client::ground_step`, used by `editor::undo` and `undo_refusal`); refused only if the brush was rebuilt.
- Viewers: unchanged path, nothing is sent; the «Земля» tool is not given to a viewer.
- Old server or old room host (protocol below 5): the connection stops with a clear text that the server must be
  updated; a newer server keeps the old «нужна та же версия» text.

## Map server update
The protocol changed (4 → 5). The rh-server on the VPS (0.9.2) refuses new editors and new editors refuse it, with a
clear text. It has to be rebuilt from this branch and put on the server; its saved maps and journals are kept as
they are (no format change on disk; old journal lines still read).

## Checks
- `cargo test --workspace --release`: 864 passed, 0 failed (new: `ground_net` tests, server
  `ground_numbers_of_two_people_both_go_in_and_survive_a_restart`).
- `scripts/checks/collab_ground.py [scale]` (rh-server from the sandbox, two editors, real input, 1280×800): see
  the last run below.

## Next
- Translation of the new texts is in `assets/lang/en.json`.
- Merge, then rebuild and publish rh-server together with the editor.
