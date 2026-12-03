# Ground as one thing (`ground2`): status

Branch `ground2` from `integration` d3bb4fb, worktree `wfedit-ground2`.

## The owner's complaint
On a new map the look of the whole ground cannot be changed at once (only by painting with the brush); the
ground cannot be clicked, selected or deleted.

## What exists (found before coding)
- Ground of a new map (`src/app/newmap.rs vmf_text`): n×n world brushes of 512 (`disp_make::TILE`), 64 deep,
  top side a power-3 displacement in the preset's material (Трава BLENDDIRTGRASS001A at alpha 255, Земля
  BLENDDIRTDIRT001A 0, Грязь BLENDMUDMUD001A 0, Камень BLENDROCKDIRT008C 255; Песок and Снег are the map's own
  two-texture blends written into the project folder), other five sides nodraw. Around it a sealed sky shell:
  six slabs, the floor slab is nodraw under the ground (its top 64 below the ground's top).
- The paint tools (`src/paint.rs` «Красить», `src/autopaint.rs` «Авто-краска» with «Покрасить всю землю…»,
  `src/trail.rs`): they move the blend alpha per vertex and, where a swatch needs it, put a square on another
  blend of the map (`sculpt::write_as`, uv rescaled by `paint::keep_factor`). «Покрасить всю землю…» paints by
  slope/height/water rules among the blends the map already has; it never changes the ground's material to
  another one. No tool sets one material on all the ground.
- Picking: `brushes::pickable`, `Brushes::cast`, the column grid and the adjacency all skip `geo.disp`, so a
  click on the ground selects nothing; `explain::why` then says «Рельеф — это земля карты, её не выбрать. Лепят
  её в «Земля»» — the refusal is deliberate, not a bug. Frame selection (`ui/frame.rs`) goes through the same
  `pickable` and skips the ground too. `modes::Thing::Ground` exists («Земля» mode picks water and ground) but
  only water was ever pickable.
- Ground faces can be picked one by one with «Грани» (`faces::pick` asks the terrain first), and
  «Убрать рельеф» there flattens a face. Choosing 64–1024 faces by hand is not a way a beginner changes the
  whole ground, and there is no delete of ground as a thing.
- Nothing in the old `terrain` branch selects ground as a thing. So this is not a hidden twin: the selection,
  the card, the whole-ground material and delete are new; they reuse `matrow::row` (the ordinary material
  picker), `sculpt::write_as`, `editor::apply_mixed`, `water::box_text` / `disp_make::with_disp_rows`.

## Decisions (for a beginner)
- A click on the ground with «Выбор»/«Переместить» (modes «Всё» and «Земля») takes the ground when nothing
  pickable stands in front: a model or a block on the ground is still taken first (entities are tried before
  brushes, a block nearer than the terrain wins). Frame selection does not take the ground.
- What one click takes: when all of the map's ground is one sheet of world squares whose displaced side faces
  up and whose boxes join (what «Новая карта» and «Новый рельеф» make), the whole ground. Otherwise (a foreign
  map: caves, cliffs, ceilings, ground in several parts) the clicked piece, and the card offers «Вся земля
  карты (N кусков)» as the next step.
- Selected ground: a light tint over it and a bright outline of its outer border; not the per-brush boxes.
- «Материал всей земли»: chips Трава / Земля / Грязь / Камень (stock materials of the new map) and «Свой…»
  (the material window). Changes the base layer: every piece in the most common ground material. Places the
  brush painted keep their paint (the blend alpha is mapped so the base shows the new ground and a fully
  painted spot shows the new material's other texture); squares the brush put on another blend keep it.
  «и закрашенное тоже» repaints those squares too and wipes the paint: one even ground. One undo step.
- Delete: Delete key, the card, the right-click menu, the command search; a question first that says how big
  it is, what happens to the map (closed underneath or a hole the build stops on) and how to get it back.
- «Положить землю…»: fills the map's sky shell floor with flat squares (material chips as above), only where
  no ground lies. A map without a recognised shell is told to use «Новый рельеф».

## Done (commit 401678a)
- `src/groundsel.rs`: selection, click rule, card, delete question, «Положить землю», tint + outline.
  Hooks: actions (`ground_sel` port command, Delete/Select routing), ui click, hotkeys (Esc), card, right-click
  menu, command search (4 commands), collab (laying is not shared), explain text.
- Icons `act_ground_all`, `act_ground_material`, `act_ground_lay` (variants in `assets/icons/_variants/ground`).
- Check `scripts/checks/tgs.py` (stages sel, mat, del, lay, open, build): 41/41 at 1.0 with two draft builds,
  39/39 at 1.25 and 1.5 (no builds there). Card and both questions have no cut or overlapping text at all three.
- `t1.py` now expects the new behaviour (a click takes the ground, no «её не выбрать»); t1, t2, t5p, t7s, t8p,
  tnm, tpa, ux_lesson_ground green; cargo test 627 passed.
- Read-only review: one finding (lay plan was cells × squares and recomputed on every stroke) fixed — a cell
  grid, and the card is not recomputed while a sculpt or paint tool is in hand.

## Known limits
- A save between Delete and Ctrl+Z writes the file anew; the brushes the undo brings back then go to the end of
  the world block (same text, other order). Without a save in between the file is byte for byte the same.
- Sand and snow (the new map's own blends) are not among the ready chips; they can be picked with «Свой…».
- «Положить землю» needs the sky box «Новая карта» makes; on other maps it says to draw ground with «Новый рельеф».

## Next
- Hand the branch to the merger.
