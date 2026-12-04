# STATUS_plinth — «Цоколь» on the card

## What it was (integration 86613c0)
- Made in `src/build/plinth.rs`: `under_room` (room, tower, each room of «Дом целиком») and `under_wall`
  (free wall, arch). Called from `wall_plan` and the `room` / `tower` ops in `src/build/mod.rs`.
- Size: the block went `t/2 + LEDGE` past the wall centrelines, `LEDGE = 4` units (about 8 cm) past the
  walls' faces on every side, also past the free ends of a free wall. On a slope its top stands `plinth_h`
  (16) over the highest ground under it, its bottom `sink` under the lowest.
- Material: its own stone — sides `stone` (STONE/STONEWALL013, on Widows Field the map preset), top
  `stone_top` (CONCRETE/CONCRETEFLOOR001A), never the walls' material. Hence the visible step of another
  colour round every new building.
- UI: one switch «Цоколь» with heights 8/16 in the «Низ» section of the wall / room / tower / arch card; a
  material row «Цоколь» in «Материал». The «Дом целиком» card had no plinth row at all (it used whatever
  the last wall-like card had). Nothing said it stands out or why.
- Following: `refit` / `fitted_after` and the tower's `reshape` rebuilt the block with the fixed `LEDGE`.

## What it is now
- Card (wall, room, tower, arch and now «Дом целиком»), section «Низ»:
  - «Цоколь» switch stays (lessons tick it off by `build:plinth`); off = no plinth, with one line saying
    what it was for.
  - «Край»: «Вровень со стенами» (default) / «Выступает на 0,08 м» (`build:plinth_edge:flush|out`).
- «Материал» → «Цоколь»: «Как стены» (default: sides and top take the walls' outer material) / «Свой»
  (`build:plinth_mat:same|own`), «Свой» shows the stone row («Кладка»). In «Править» the old stone row of
  the picked building stays as it was.
- Old buildings: nothing is saved about the mode. A plinth's ledge is read off its outline against the
  walls on it (`plinth::ledge_of`: a side 4 past the walls' faces → ledge, a side flush → flush, neither →
  ledge, as all plinths before this change had). So saved buildings are not changed on open, and keep
  their ledge (or flushness) when their walls move, are cut back or the tower is reshaped. Only new
  buildings take the new default.
- Control port: `house settings` takes `plinth_out`, `plinth_own`; `info` gives them and `stone`; slab
  parts give `rim`.

## Decisions
- The switch stays a switch plus a two-choice edge row rather than one three-choice row: the lesson
  «Дом подробнее» points at and ticks `build:plinth`, and lessons are not mine to change. The three modes
  are all there: on + flush, on + out, off.
- «Как стены» also puts the walls' outer material on the plinth's top: on a flush plinth the top is under
  the walls and the floor; on one that stands out it reads as a step of the same wall.
- Each wall-like kind keeps its own edge choice (part of `Shape`, like height and the switch).
  «Дом целиком» now keeps the numbers of «Комната» (it is built of rooms) instead of whatever kind was
  open before it.
- A flush strip under a free wall or arch stops at the wall's ends (the wall's end face is there); one
  that stands out still goes round the ends, as before.
- A room built against an existing plinth takes that plinth's edge, so the two still join into one block
  (an old ledged house extended with the new default stays ledged, a flush one stays flush).

## Known limits (not fixed, rare)
- `ledge_of` decides by any side: a plinth with one side that happens to be 4 past a wall face and the
  rest flush (two rooms of different wall thickness joined, a diagonal partition) is taken as ledged.
- Square plinth under a round/octagonal tower: its corners stand past the diagonal walls even flush (as
  before). A flush tower turned 45° and then reshaped gets the ledge back.
- A turned room whose saved corners drifted past 0.01 is not refitted at all (as before this change).
- The free-wall preview shows the wall only, without its strip (as before).
- «Править» has no edge switch for a building already standing: delete and build again, or «Отвязать
  цоколь».

## Checks
- New `scripts/checks/h25_plinth_mode.py [scale]`.
- `h16_plinth_follow.py` now runs flush by default and with `out` for the ledge.
- `h21_plinth_turned.py`, `h23_remove_shared.py` pinned to `plinth_out=True` (they measure the ledge).
- `h_plinth.py` expects the flush default.

## New Russian strings (for translation)
- «Край»
- «Где край цоколя: вровень со стенами или шире них»
- «Вровень со стенами»
- «Цоколь не шире стен: снаружи стена просто продолжается вниз до земли»
- «Выступает на {размер}» (e.g. «Выступает на 0,08 м»)
- «Цоколь шире стен: вокруг дома виден бортик»
- «Без цоколя стены уходят прямо в землю: на склоне снизу могут остаться щели, а карте нужно больше швов.»
- «Основание под стенами на голой земле: …» (the switch tip lost the word «Каменное»)
- «Из чего цоколь новой постройки»
- «Как стены», «Цоколь того же материала, что стены снаружи»
- «Свой», «Выбрать материал цоколя отдельно»
- «Кладка», «Бока цоколя; верх — как у фундамента»
- «Низ» (now also on the «Дом целиком» card)

## Results (release build of this branch, sandbox, 1280×800)
- `cargo test --workspace`: 655 passed, 0 failed (new: `a_flush_plinth_stays_flush_and_an_old_one_keeps_its_ledge`,
  `the_plinth_choice_on_the_card`).
- `h25_plinth_mode` 1.0 / 1.25 / 1.5: passed (35 asserts each; frames looked at).
- `h16_plinth_follow` (flush) and `h16_plinth_follow out`: passed. `h_plinth`, `h21_plinth_turned`,
  `h23_remove_shared`, `h17_cut_shape`, `h19_attic`, `same_blocks`, `same_plinth`, `ux_lesson_build`: passed.
- `ux_lesson_house2` (step 4, the shed) and `ux_lesson_opening` (step 4, the hatch) fail — and fail the same
  way on the published integration build 20261204-051130-86613c0 in a separate sandbox: not from this branch.
- Old map with a plinth that stands out: covered by h25 (built with «Выступает», saved, opened with a fresh
  flush card: unchanged, and keeps its ledge when its wall moves) and h16 `out`; not tried on a map made
  by an older build.

- Merged `integration` 247d6de in (845ecc8): `cargo test --workspace` 666 passed, 0 failed. The editor
  checks above ran before that merge and were not run again after it.
- `scripts/i18n.py missing` after the merge: exactly the 14 new strings of `src/ui/build.rs` listed above
  have no English entry yet (`assets/lang/en.json` belongs to the English branch).

## Next
- Integrator: merge `plinth`; the lesson failures above are older than it. English entries for the 14
  strings.
