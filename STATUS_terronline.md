# Ground in «Онлайн» (`terronline`): status

Base: `batch-next2` at fe545b9 (published build 3291b20; batch-next2 past fe545b9 is long lessons, not yet published, not merged).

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

## After review (base now `batch-next2` fe545b9)
- Others' cells that come in also go into the noted state of the brush (`Doc::apply_net`), so the next own batch
  does not carry them back as one's own; during a held stroke they also go into that stroke's undo step, so Ctrl+Z
  does not take them back.
- The server makes the `before` of ground cells itself from its own text (`own_numbers`); the client's `before` is
  not written anywhere. A batch with nothing left to change gets an Ack without a history entry. A failed change is
  taken back by the brush's whole text (`take_back`).
- Ground checks: axis values must be `[x y z shift] scale` with finite numbers (`numbers_ok` too); empty sides,
  empty rows and a place twice are refused.
- An owner's take-back of someone's ground: the brush's own id no longer counts as «taken by something else».
- A refused ground batch: the brush is asked from the server again once nothing of it is on the way (before, the
  next accepted batch dropped the request and the sender kept a map nobody else had).
- After a reconnect with a fresh map, unconfirmed ground cells go again only where the map still has what they were
  made over (`ground::rebase`); places others wrote meanwhile are left to them and counted in the «не легло» note.
- Autosave waits for 2 s of quiet at most 30 s past its time, so constant sculpting is still saved.

- Another's whole-brush change, skipped while this editor has ground of its own on the way for that brush, puts
  the brush in `need_facts`: it is asked once that settles. Before, a change that kept the make-up (owner changed,
  brush removed and brought back) stayed lost here until a reconnect.
- A thing whose facts never settle is asked 5 times (every 2 s), then logged and left until the next map.
- Texture axes are read as the engine reads them: `[x y z shift] scale`, any spaces, finite numbers, no size
  limit. 366 map files on this machine (36 million axis lines) all have the plain form; none would be refused.

## Commit 3c3e314
Its message says «Новый рельеф» and the other ground-making actions are open in «Онлайн». They are not; the
list above («Still refused…») is what the code does.

## Map server update
The protocol changed (4 → 5). Nothing mixes: a new editor stops at an old server (or old room host) with «Сервер
карт старее вашего редактора… обновить его до версии …», an old editor stops at a new server with the old «нужна
та же версия» text; no change goes in either way. The rh-server on the VPS (0.9.2) must be updated together with
the editors. It has to be rebuilt from this branch and put on the server; its saved maps and journals are kept as
they are (no format change on disk; old journal lines still read).

Rolling the server back to an older build: first save the map in every room (stop or «Сохранить»). An older
server reads the journal only up to the first ground line and drops everything after it.

## Checks after review (fe545b9 merged, fixes above)
| what | result |
|---|---|
| `cargo test --workspace --release` | 878 passed, 0 failed (after the second reading: skipped brush, facts tries, axes) |
| new tests with the fixes taken out | 7 + 3 of them fail (own cells, held-stroke undo, refused batch, server's before, owner take-back, axis numbers / places twice, autosave) |
| `collab_ground.py 1.25` | 49 of 49, one pass; again 49 of 49 on 88a9482 |
| `collab_basic.py` | 51 of 51, one pass |
| frames | held step: B's mound at its place, A's ground flat after A's Ctrl+Z |

New `collab_ground.py` step: A and B hold strokes about 3 s each on overlapping ground at once, then A presses
Ctrl+Z → same maps in both, A's centre back to the start, B's centre unchanged.

Not covered by a test that failed before: take-back by the brush text on a failed change, and the reconnect replay
through `ground::rebase` (both have tests, but those were not run against the old code).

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
