# Ground in «Онлайн» (`terronline`): status

Base: `batch-next2` at 7af0f66.

## Why ground did not work in «Онлайн»
- On joining, the editor put the «Земля» tool down, and every ground action was refused as «Рельеф» («…пока
  недоступно»): brushes, palette, path, ramp, stamp.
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
- Open in «Онлайн»: «Лепить» (all brushes), «Красить» (palette, own tiles `paint_add` as the world key
  `rh_ground_paints`), path, ramp, stamp over existing ground. Still refused with a clear name: «Новый рельеф»
  (new/replace/draw), «Рельеф из блоков» (make/remove/sew), «Рельеф из картинки», «Песок и снег».
- A side that takes another blend changes `material` and `uaxis`/`vaxis`: all three travel as cells (`axes`).
- Viewers: unchanged path, nothing is sent; the «Земля» tool is not given to a viewer.
- Old server or old room host (protocol below 5): the connection stops with a clear text that the server must be
  updated; a newer server keeps the old «нужна та же версия» text.

## Map server update
The protocol changed (4 → 5). Nothing mixes: a new editor stops at an old server (or old room host) with «Сервер
карт старее вашего редактора… обновить его до версии …», an old editor stops at a new server with the old «нужна
та же версия» text; no change goes in either way. The rh-server on the VPS (0.9.2) must be updated together with
the editors. It has to be rebuilt from this branch and put on the server; its saved maps and journals are kept as
they are (no format change on disk; old journal lines still read).

## Checks (after merging batch-next2 3291b20 with `terrpaint`)
| what | result |
|---|---|
| `cargo test --workspace --release` | 866 passed, 0 failed |
| `collab_ground.py 1.0` (rh-server in the sandbox, two editors, real input, 1280×800) | 44 of 44 |
| `collab_ground.py 1.25` (WF_SCALE) | 44 of 44 |
| frames | looked at: raise seen in B, B's paint, A's red brick stroke in B, both strokes, restart |

`collab_ground.py` rows: raise in A → B same heights (one batch, ~3 KB of ground numbers in the server history);
B paints from the palette → A same blend; A makes an own texture, adds the tile, paints → B same materials and
alphas on every square, B reads the blend file with the texture; A and B on one piece at once and on the same spot
→ nothing refused, both keep their work, same maps; A's Ctrl+Z / Ctrl+Y → only A's numbers back in B; viewer can't
sculpt; B cut off sculpts and returns; server killed and started → ground kept; stop → saved file heights → opens
to the same map.

Not covered: old 0.9.2 server against a new editor by a real run (the refusal text is code-only, by protocol
number); «Новый рельеф» and the other still refused actions.

## Next
- Merge; rebuild and publish rh-server together with the editor.
