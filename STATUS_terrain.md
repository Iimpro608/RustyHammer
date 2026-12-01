# Terrain and water branch (`terrain`): status

## Item 0: «На землю» / «По склону» (done, 2026-11-29)
- Cause: the probe started at the top of the thing's box and took the first hit down, entities included. From the
  top of a tree it met neighbouring crowns (trees jumped 300-860 units up); a crate under a roof met the roof;
  brush selections probed from 320 units above their bottom.
- Fix (`src/ground.rs`, used by `editor::ground_origin`, `tools::align_to_ground`, `Brushes::ground_z`): probe down
  from base + min(half height, 96); trees/plants and markers never carry things; a base sunk into a hill comes up
  (first surface above within the thing's height is terrain); nothing below keeps the height; footprint samples
  take the highest surface no more than the lift above the centre.
- Sweep over every 40th prop_static (port `ground`, setup only): 110 of 225 landed >24 units off the ground before, 5 after
  (a stone in a cliff, a candle on a table, a vine on a wall, a big rock and a cypress resting on the highest point of their footprint).
- Check `scripts/checks/g0.py` (terlib sandbox, port 27860): hump, buried barrel, steep slope beside trees, tree among
  trees, room under a roof, nothing below, По склону via Ctrl+K. Passes at WF_SCALE 1.0 and 1.5 (TER_SCALE=1.5).
- `list` entities now carry `box` (Source-space pick box) for checks.

## Item 1: «Что это?» and the «Рельеф» view (done, 2026-11-29)
- `src/terrain.rs`: every displaced side as a patch grid (built in parallel after `brushes::install`), its own ray pick,
  and the «Рельеф» view: one translucent tint mesh per 4096 cell (colour per patch, lifted 1.5 units), patch borders as
  gizmo lines within 6000 units of the camera.
- `src/ui/terrain.rs`: the surface under the cursor when no thing is there: «Рельеф · <материал>», «Вода», «Блок · <материал>»,
  as a label next to the cursor; `ui` reports `surface`, `surface_label`, `terrain_view`. Status-line text for terrain now
  starts with «Рельеф».
- Command `view.terrain` «Показать рельеф» (Ctrl+K, «Ещё» → Вид → Рельеф). New icons (vector placeholders):
  `kind_terrain`, `kind_water`, `kind_block`, `view_terrain`.
- Check `scripts/checks/t1.py` (input: cursor moves, rest, click, Ctrl+K): passes at 1.0 and 1.5.

## Item 2: the «Рельеф» brush and disp_edit (editor done; Python waiting for wf-rust, 2026-11-29)
- Tool «Рельеф» (`src/sculpt.rs`, `src/ui/terrain.rs`, icon `tool_terrain`): Поднять, Опустить, Сгладить, Выровнять,
  Шум, Краска (towards «a» or «b» of the patch's blend, names shown). Wheel: radius ×1.15; Shift+wheel: strength ±5.
  Ring at r and r/2 draped on the ground. A stroke is one undo step; «вещи идут за землёй» (on) moves point things
  standing on the changed ground in the same step.
- Which ground: floors (normal z ≥ 0.5) joined to the hit patch by shared borders inside the circle; walls and cave
  ceilings stop the walk; a vertex under another floor of the same surface (hill over a cave mouth) is left alone.
- Seams: border vertices at one spot (XY 0.05, Z 16) take one height; a finer border vertex inside a coarser edge
  is put back on that edge (T-junction), around the touched patches only. Gaps the generator left (up to ~15 units)
  are closed only where a stroke reaches.
- Writing: only the changed tokens of the touched rows, in the generator's format (distances 3 decimals, normals 6,
  alphas 2); untouched brushes byte for byte.
- disp_edit (`scripts/py/disp_edit_owner_edits.py`, `scripts/py/disp_edit_edits.py` patch the two Python files):
  one record per sculpted brush, each side by material + plane, the generator's dispinfo fingerprint `base` and the
  owner's full dispinfo. Replay splices it when the fingerprint matches; otherwise stale ('changed', 'power',
  'missing'), the record and its text kept, `force` on a side applies it (same power). Shaped back to the base: the
  side and then the record are dropped. Other disp changes keep the warning («Рельеф изменён не только кистью»).
  The editor lists such a record as «рельеф не наложен: …». «применить всё равно сюда» (`src/disp_stale.rs`) asks
  first («Наложить рельеф из правки?», says the generator's new ground and paint there are replaced and edges may
  not meet), then lays the stored dispinfo on the matching sides (same power, or a Russian refusal) in one undo
  step. A record none of whose sides lay on is forgotten on save, and the save writes a fresh record on the new
  ground. A partly laid record is kept, and brush_diff rebases each re-laid side. The stale view carries the
  stored sides and `partial`. Undo past a save that forgot it is refused, like any saved «забыть».
- Brush rate: Поднять/Опустить/Шум 1.6×strength units/s at the centre (56/s at 35) with cosine falloff. A press held
  without moving more than r/4 stops after 48 units. Shift held while sculpting = Сгладить (the chosen brush stays).
- Checks: `t2.py` (plateau strokes, undo, paint, follow, save; cave-mouth stroke; a 7 s stationary press: +44.5;
  Shift stroke takes the bump from 44.5 to 15), `t2t.py` (made map, 64 against 32 spacing: T-junctions stay on the
  edge), `t2s.py` (stale record: confirm, cancel, apply, undo byte-exact, save), `rt.py <tools dir>` (round trip
  on the patched copies, apply-anyway then replay on the reshaped generator output), `cut.py` (vbsp++ of a cut: sculpted, pristine and the T-junction map compile, no
  displacement errors, no leak). t2/t2t/t2s pass at 1.0 and 1.5; rt passes on the patched copies.
- Limits: the partly-laid path is not exercised (no brush of this map has two displaced sides).

## Item 4: water (done in the editor, 2026-11-29)
- `src/water.rs`. A click on water (Move tool) takes the whole body: water brushes whose boxes touch (1 unit). Card
  «Вода»: «Уровень воды» (drag or type; −16/+16) moves every top and keeps the bottoms, one undo step per drag or
  per typed value; «Размер» for a one-piece rectangular body; copy, delete; moving uses the structure handles.
- «Создать воду» (Ctrl+K, «Ещё» → Вода, the «Рельеф» card, the water card): drag a rectangle on the ground; the
  outline and hatched surface show through the ground while dragging. Level = lowest point of the rectangle's edge
  (so it does not spill), or typed; bottom = level − depth (128), lowered under the deepest ground inside (ground
  more than 576 under the probe, a cave mouth or a gap, does not count: the box would fill it). Top side
  gets the map's water material (most used on its water brushes), the other five nodraw.
- Warnings in the card, worded only as far as checked: parts of one body at different heights; other open-air water
  at another height within 6000 units (cave pools under ground are left out); edge points where the ground is below
  the level («гладь висит над землёй»), with a count. Each says the build lets it through.
- Water rules, what was checked locally (`scripts/checks/water_rules.py`, three sealed test rooms through vbsp++ and
  vvis++ -fast): two pools 64 apart in one room, a pool running through the hull into the void, a pool with an open
  edge. All three compile with exit 0, no leak, no warning but «no water_lod_control»; the BSP keeps one
  leafwaterdata per level (-96 and -32 in the first). No water rule is among the strings of vbsp++/vvis++/vrad++
  besides overlays and `-nowater`. No Source SDK sources on this disk. The generator keeps one level per area: the
  surface water is boxes over the cells below level+10, so their edges sink into the bank, and the cave lake is one box.
- НЕ ПРОВЕРЕНО ПО ДОКУМЕНТАЦИИ (the Valve wiki refuses automated reads): what two water heights in one view do in
  the game (one reflection per view is the usual rule) and how a hanging edge looks in the game. The card does not
  claim either.
- Round trip (`t4w.py` in the editor, then `rt_water.py <tools dir>` offline):
  - Editor steps: river up 32, a pool made and moved by its X arrow through real input, a cave pool deleted.
  - Records: 99 replace_solid (158 KB of JSON, 1.6 KB per brush), 1 add_solid, 1 remove_solid.
  - The replay on the untouched map gives the saved file byte for byte.
  - If the generator changes one river brush, its record goes stale and the other 98 land, so the river is split
    into two levels (-215 and -183). That is the case for a compact record per body level.
  - vbsp++ cuts of the raised river and of the pool compile without a leak. Their BSP water levels are -183 and 56.
- Check `scripts/checks/t4.py` (river body of 99 brushes, level drag/type/undo byte-exact, pool in a dip,
  spill warning after +16×2, size drag, delete, history of exactly five steps, Ctrl+Z×5 byte-exact): 1.0 and 1.5.
- The generator's river has 166 of 1270 edge points over lower ground (its east end runs off at x=14720); the card
  says so when the river is selected.

## Item 3: faces into terrain (editor done; Python patch waiting for wf-rust, 2026-11-29)
- `src/disp_make.rs`; hooks: `Action::Disp` / port command `disp` (ops info, power, make, remove, sew) in
  actions.rs, `disp_make::card` at the top of the faces card (faces.rs), terrain faces now pickable with «Грани»
  (faces.rs `pick` asks the terrain first when it is nearer), `WF_EDITS_PY` env override in scene.rs (sandbox only).
- Card block «Рельеф» in «Грани»: «Густота» 5×5 / 9×9 / 17×17 (power 2/3/4), «Сделать рельефом» (a box face longer
  than 512 is cut into squares of ≤512 first; the button says how many), «Сшить», «Убрать рельеф». One undo step each.
  New terrain is flat, start corner at min x+y+z like the generator, so rows run the generator's way.
- Refused in Russian (button hidden, reason shown, the port refuses too): a brush of an entity (func_detail etc.),
  TOOLS/* faces (nodraw), non-quad faces, a face that is already terrain, power outside 2..4.
- What the compiler does (`scripts/checks/disp_rules.py`, vbsp++ on a sealed room): a box whose top is a displacement
  compiles with exit 0, one displacement, and the box's other faces are gone (32 → 17 faces). The hover text says
  the other faces of that brush are not seen in the game.
- «Сшить»: border vertices of the chosen terrain meet neighbours within 32 units of height (same spot → mean; a
  vertex inside another patch's edge → onto that edge). Ground farther than 32 away is left alone.
- Saving needs `scripts/py/disp_solids.py` on edits.py + owner_edits.py (on top of the disp_edit patches): brush
  records keep each side's dispinfo; a brush from a replace_solid/add_solid record goes through that record even with
  terrain on it (without this, saving such a brush failed with KeyError 'sides' and undoing a made square left a
  duplicate add_solid). A face of a generator brush made into terrain becomes a replace_solid.
- Checks: `t3.py` (through input: refusals for a triangle, nodraw and func_detail face; a 1024×512 top → two squares
  of power 3; a second top power 4; «Сшить» closes all 17 meetings and changes only the two sewn squares; «Убрать
  рельеф» gives the brush back byte for byte; Ctrl+Z×4 byte-exact, Ctrl+Y×4), `rt_disp.py <tools dir>` (fold and
  replay byte for byte: 2 replace_solid + 1 add_solid, all carrying terrain).
- Not done: «Новый рельеф» by drawing a rectangle on the ground (use «Создать воду»-style drawing later); a
  replace_solid record whose brush came back to the generator's text stays (replays the same brush).

## Item 6: terrain in the limits window (done, 2026-11-29)
- `src/limits.rs`: the document scan counts displacement vertices (2^p+1)² and triangles 2·4^p from each power;
  «Вершины рельефа» and «Треугольники рельефа» now get an estimate like «Displacement-поверхности» (last build +
  change since). A count saved before this has no vertex numbers: those two rows then show no estimate.
- The formula matches vbsp++: one power-3 displacement wrote 81 vertices and 128 triangles (disp_rules.py BSP).
- Check `scripts/checks/t6.py`: a power-4 face made through input adds 1 / 289 / 512, Ctrl+Z takes them back, the
  window opened from the status chip; 1.0 and 1.5. Unit test `limits::tests::disp_estimate`.

## Water level as one record; replace_solid back to the generator (Python patches waiting for wf-rust, 2026-11-29)
- `scripts/py/water_level.py <edits.py> <owner_edits.py>`: a level change of a water body is one `water_level`
  record (key of its largest brush, a point inside it, old and new level; 360 bytes for the river instead of 99
  replace_solid, 158 KB). Replay after the other brush records: body found by the key, else by the point at the old
  level, else the nearest water at the old level within 512; every touching water brush gets its top moved by
  new − old. Water already at the new level there = applied; nothing at either = stale, record kept, the editor
  lists it («уровень воды не применён…», no «применить»). Later saves fold into the same record; back at the
  generator's level drops it; a body brush changed in another way becomes a replace_solid keyed by its generator
  shape. Old per-brush records replay as before.
- `scripts/py/replace_back.py <edits.py>`: a replace_solid whose brush is back to the generator's base text is
  dropped.
- `scripts/py/disp_edit_force.py <edits.py>`: the «применить всё равно» delta of item 2, separate because
  disp_edit_edits.py does not run twice. Real main lacks it.
- `rt_water.py <tools dir>`: compact record byte-exact; per-brush records byte-exact; one river brush changed by the
  generator (one level with water_level, split with per-brush); river reshaped (key brush cut back past the point,
  another longer; found 64 units away); generator already at the new level (applied); river gone (stale, kept,
  in the editor's list); five saves in a row (+32, +48, back, +32, +32 with one brush longer) each replay
  byte-exact. `rt_disp.py`: B made into terrain then back → record dropped.

## «Новый рельеф» (done in the editor, 2026-11-29)
- `src/disp_new.rs`; `Cmd::TerrainNew` («Новый рельеф», id `terrain.new`, Ctrl+K, «Ещё», button in the «Рельеф»
  panel; for wf-ux's «Земля» group), port `disp` ops `draw` (on/off) and `new` (rect, at).
- Drag a rectangle on the ground (snapped to the grid): squares of ≤512 of the chosen density (5×5/9×9/17×17 in the
  floating panel), each a world brush 64 deep, top a displacement, other sides nodraw. Border vertices take the
  terrain height on the border line itself (exact, so they lie on the neighbour's edge), else the ground just
  outside, else the drag height; the inside is a Coons blend of the four borders. Material: the one most of the
  terrain just outside has. One undo step; the new squares are selected for «Грани».
- While dragging the panel shows the squares, the added vertices and the dispinfo count against 16 384; over the
  limit the release is refused.
- Over existing ground: the part over the uppermost floor terrain is hatched red while dragging, with the line
  «здесь уже есть земля — лепите её кистью (красное)»; the release is refused (replacing that ground waits).
- Check `t3n.py`: first a drag that runs 256 onto the neighbour (red part exactly that strip, refused, no undo
  step); then the hole drawn over through Ctrl+K and a real drag: on the grid exactly over the hole, power 3, all
  32 border vertices on the neighbour surface with no gap (no size filter; a vertex lifted 20 on a copy is
  caught), one undo step, Ctrl+Z gives the file back in raw bytes with one entity in CRLF; 1.0 and 1.5.

## Review 2 (CODEX_REVIEW_2.md), terrain items (2026-11-29)
Each was reproduced first; each check fails on the code before the fix.
- N20: see t3n above. `src/doc.rs`: new blocks take the line ends most of the file has (one CRLF block made them
  all CRLF before). rt_disp/rt_water compare raw bytes. Replay always writes LF; the generator's output is LF with
  no blank lines between blocks (counted), so that is not a loss in practice.
- N21: every terrain check exits 1 on a failure (rt_disp and rt_water exited 0 with FAIL lines).
- N04 + N05: `scripts/py/disp_whole.py` (edits.py + owner_edits.py, after disp_solids, water_level,
  replace_back). Generator terrain taken off, re-sided or deleted is a whole-brush record with `disp_base`, replayed
  only onto the same generator terrain, else stale 'changed'; nothing is skipped and then saved past. A face cut
  into several squares is one replace_solid with `parts`, added only when the source resolves. Checks
  `rt_whole.py` (fixtures incl. source moved/gone, part reshaped/deleted), `t3r.py` (through input).
- N06: `scripts/py/water_check.py` (after water_level.py). Key brush, then water over the point, then near it;
  water at the new level wins; two old-level bodies are ambiguous; another material, members rewritten to another
  level by other records, tops below bottoms: stale, nothing moves. Check `rt_water2.py`.
- N09 (sculpt part): a visible non-water brush nearer than the terrain hides it from the «Рельеф» brush. `t2b.py`.
  The carry/hidden-chair and openings parts are not terrain code.
- N10: `src/ground.rs` buried only in an up-facing displacement whose brush reaches the probe; the normal is the
  terrain's. `g1.py` (floor under a displaced ceiling; sunk into the hill). `brushes.rs ground_z` has the same
  upward rule and was left (wf-rust's).
- N14: one `disp_new::budget` for «Сделать рельефом» and «Новый рельеф», before any id is taken. `t3b.py` fills a
  sandbox map to 2 under 16 384: 3 squares refused, 2 fill it exactly, then a new rectangle is refused.

## «Красить»: palette of the map's blends (done in the editor, 2026-11-29)

- `src/paint.rs`: the palette comes from the WorldVertexTransition materials in the folders the map's terrain
  materials live in (10 blends, 8 textures on Вдовье поле). Swatch names come from the file name; textures that
  share a name get a colour word from their mean colour; «grass» that is not green is «лесная подстилка».
- Painting a swatch: if the face's blend has it, the alpha moves toward it. If only one of the face's textures
  shows, the face takes another blend of the map that pairs the swatch with the shown texture. If both show, the card
  asks which to replace (the swap is per face, and the question says so). If the map has no such blend, a one-line
  note. Soft/hard edge; Alt+click takes the texture under the cursor. One stroke = one undo step.
- `terrain.rs weld_alpha` now averages alpha only between faces of the same two textures (turned over when their
  order is swapped).
- Fixed on the way:
  - `sculpt.rs`: alpha painted toward its own value moved off it (`f64::signum(0.0)` is 1.0); unit test
    `paint_stops_at_its_target`.
  - `scene.rs` (wf-rust's file): terrain brushes had no per-brush pieces, so an edited terrain brush was drawn
    over its stale merged chunk. Lowered ground and a changed blend did not show until reload (seen in the
    `palface_lowered_low` shot before the fix, a pit after).
- Checks:
  - `t5p.py` drives everything through input; ALL OK at 1.0 and 1.5, ×2 each.
  - `rt_paint.py <py>`: ALL OK with the patched Python; fails with `py_pre_whole` (a blend change needs disp_whole).
  - vbsp++ cut over the three painted faces: CUT OK.
  - Regression after the change: t1, t2, t3, t3n, t4, t4w, t6, g0, g1, t2b, t3r all pass; cargo test 63.

## «Авто-краска» (done in the editor, 2026-11-30)

- `src/autopaint.rs`, a seventh brush «Авто-краска» in «Рельеф». Three roles, each a texture of the map's palette
  chosen on the card (by default: «камень» on slopes, «земля зелёная» on flat ground, «земля тёмная» by water).
  Slope comes from vertex normals (rock from cos 0.90 to 0.74); «by water» means within 192 units of a water brush's
  box, up to 64 above its surface, or anywhere on the bed under it.
- Each face takes the map blend whose two textures best cover what its vertices want, with alpha set from the
  weights and faded by the brush falloff. Vertices outside the circle keep showing what they showed.
- Hovering shows the result over the ground before anything is written (rock grey, flat green, water brown, faded
  by the falloff). A click paints the circle as one undo step.
- «Покрасить выделенную землю…» plans for the selected faces and shows «Применить» / «Отмена»: Apply is one step;
  Cancel writes nothing.
- Writes use `sculpt::write_as` (material and alpha, as «Красить» does): a blend change needs the disp_whole patch.
- Checks:
  - `t5a.py`: ALL OK at 1.0 and 1.5.
    - Roles from the palette; hovering shows a plan with nothing written; a click is one step.
    - By the river 18/18 vertices show dark earth; on the mountain side 24/24 show rock (roles worked out in the
      check from grid slope, apart from the editor).
    - Role chooser; selection with Cancel and Apply; 162/162 vertices show the chosen flat texture; undo returns
      the file byte for byte.
  - `rt_paint.py <py> sbter/autopainted_sel.vmf`: ALL OK with the patched Python; fails with `py_pre_whole`.
  - vbsp++ cuts at the river, the mountain side and the selection: CUT OK.
  - t1, t3, t4w and t5p (1.0/1.5) pass again; cargo test 66.

## «Площадка», «Размыть», «Склон», «Штамп» (done in the editor, 2026-11-30)

- New brushes in «Рельеф»; the row now holds 11 brushes, in three rows on the card.
- «Площадка» (sculpt.rs): ground under the stroke goes to the height where the stroke began. It is full over the
  inner 65% of the radius and slopes off to the rim. It works from the ground as the stroke found it, so going
  back over the stroke's own path changes nothing. A new stroke over the same place widens the slope.
- «Размыть» (sculpt.rs): one whole Taubin pass (λ 0.6, μ −0.63), mixed in by the brush weight each frame.
  - The first version scaled both steps down. That amplifies bumps (unit test `blur_keeps_broad_forms`: the old
    way took the roughness from 4477 to 5338). The test now runs the brush's own way.
- `src/shapes.rs`: «Склон» and «Штамп» are laid with clicks.
  - «Склон»: the first click sets the start and the second the end. The ground between them gets an even slope,
    full across the width and fading over a shoulder. Width has its own slider; the wheel sets it. Esc drops the
    start and keeps the tool. A preview strip runs from the start to the cursor.
  - «Штамп»: Холм, Курган, Яма, Воронка, Канава. A ghost of rings and spokes shows the shape pressed into the
    ground. R turns it 45° (Shift+R back) instead of opening the ruler. The wheel sets the size; «Высота» (the
    strength) sets the height, a third of the radius at 35.
  - Both only move existing vertices, close seams, take things standing on the ground along, and are one undo
    step.
- Hooks:
  - main.rs: `mod shapes` and `shapes::add`.
  - disp_make.rs: op `shapes` (report).
  - ui.rs, three spots: wheel sets the ramp width; Esc drops the ramp start; R turns the stamp.
  - sculpt.rs: SculptUi fields; `follow_ground` is pub(crate).
  - ui/terrain.rs: «Склон» shows width instead of radius and strength; «Штамп» shows its shapes, «Размер» and
    «Высота».
- Checks:
  - `t7s.py`: ALL OK at 1.0 (×3) and 1.5 (×2).
    - Hill: top raised by h; ground past the stamps untouched. Ditch turned 90° runs north–south. Crater: bowl
      and rim.
    - Plateau: 12 vertices level, spread 0.00.
    - Blur on a roughened hill: roughness 14.0 → 5.4. The hill lost 22 units against 69 with «Сгладить» on a
      twin hill.
    - Ramp: 24 vertices on the slope, worst 0.78; past the shoulders untouched.
    - No displacement added; undo all gives the file back byte for byte.
  - `rt_paint.py <py> sbter/shaped.vmf`: ALL OK (6 disp_edit, 1 change for a thing that followed the ground).
  - vbsp++ cut of the six changed brushes: CUT OK.
  - t1, t2, t3, t4w, t5p, t5a pass; cargo test 69.
- `terlib.Ed` now removes the sandbox's autosaves before starting. Periodic autosaves of earlier runs opened the
  recovery window and t2 failed under it.
- Seen twice, not reproduced since: PermissionError on the map file when a check started right after a crashed
  run.

## «Тропа» (done in the editor, 2026-11-30)

- `src/trail.rs`: brush «Тропа» (code `path`) in «Рельеф».
- Points:
  - A click on the ground adds a point; a press near a point grabs it, and dragging moves it.
  - Backspace takes the last point back and Esc drops them all; the tool stays.
  - Points write nothing. A ghost shows the middle and both edges along a Catmull-Rom curve, and a ring at each
    point.
- Laying it:
  - Enter or «Проложить тропу».
  - The ground is levelled across the width and eased into the slope beside it (shoulder = half the width, at
    least 64).
  - Along the path the height follows the ground, evened out over about the width.
  - The texture covers the inner 60% of the width with a soft edge.
  - One undo step, things on the ground follow, the points clear. Only existing vertices move.
- Texture:
  - Chosen on the card, or «сама подберётся».
  - The automatic one is the palette texture whose colour differs most from what the path covers. It counts only
    faces that take it without losing a texture elsewhere on the face.
  - First version took the texture that changed alphas most. On this field both textures of FIELD_G are almost
    one colour, so the path did not show. Unit test `the_default_path_shows`; t8p checks the screen.
  - With a chosen texture on a face that shows both of its textures, the path replaces the one it covers less on
    the whole face. The card says so.
- Limit seen on Вдовье поле: on FIELD_G faces showing both textures, the only texture that goes on without
  loss is the other dirt. The path then shows faintly (screen change 8 levels of grey, 0 beside it). A path in
  a texture of another blend is a choice on the card.
- Hooks:
  - main.rs: `mod trail` and `trail::add`.
  - disp_make.rs: op `path`.
  - paint.rs: the palette report has `rgb`.
  - ui.rs: wheel sets the path width; Esc drops the points; Enter and Backspace while points exist.
  - sculpt.rs: `Brush::Trail`, SculptUi path fields, viewport route.
  - ui/terrain.rs: card and report.
- Checks:
  - `t8p.py`: ALL OK at 1.0 and 1.5.
    - Clicks, drag, Backspace, Esc.
    - Across a hill flank that tilted up to 50, the path is level to 2.1. Bend along ≤ 0.6 per 16 units.
    - One texture down the middle (34/34). Colour off the covered ground 0.10. Screen band changed.
    - Ground beside untouched (1169 vertices). A chosen texture: 34/34.
    - No displacement added; undo all gives the file back byte for byte.
  - `rt_paint.py <py> sbter/pathed.vmf`: ALL OK.
  - vbsp++ cut: CUT OK.
  - t1, t2, t3, t4w, t5p, t5a, t7s pass; cargo test 73.

## Checks at any frame rate; «Новый рельеф» over ground; paint question outline

- Checks under the reactive frame loop (200+ fps, sleeps when idle):
  - t2's "brush 70 units off" was the checks' window centre. They took it from the largest ui rect, and
    clipped catalogue tiles report rects below the window (988 > 900). `terlib.Ed.window()` / `centre()`
    now read the size from a window shot; all checks use them.
  - The brush maths were already time-based (`s·RATE·dt`, dt ≤ 0.1 s).
  - input.rs: `{"sleep": ms}` and `{"drag": {"to": …, "ms": …}}` count wall time; frame steps are unchanged.
    t1 rests 600 ms, t2 holds 4 s.
  - Reproduced on an integration build (133297e + this input.rs): t1, t2 fail before, ALL OK after, at 1.0 and 1.5.
- Things on the ground now join the step of the shape that moved them. `follow_ground` takes the label: history
  joins only the same id and label, so «Штамп», «Склон», «Тропа» under a thing made two undo steps.
  t7s (barrel on the hill) failed before; t8p has a barrel on the path.
- «Новый рельеф» over ground:
  - Releasing over ground asks «Заменить её?» and keeps the red part drawn. «Заменить землю» (or Enter)
    moves the vertices inside to the Coons blend of the border: what new land would start as. «Не надо»,
    Esc or a new drag answer no; Esc does not also close the tool.
  - Nothing is added; paint stays; border and outside stay; things follow; one undo step.
  - Only the uppermost ground near the drag height moves. Where part of the rectangle has no ground, nothing
    appears there and the question says to draw that part separately (tiles would cut across the edge).
  - Goals are taken from the ground as it was, before any vertex moves: a moved twin on the next patch would
    otherwise hide the vertex and the seam would be averaged half way.
  - Handles no longer take presses while it is armed (a corner press dragged the selected barrel).
  - `t9r.py`: ALL OK at 1.0 and 1.5. Inside within 0.000 of the blend computed from the file;
    outside 0.0000; alphas unchanged; no seam opened; the barrel stays on the ground; Ctrl+Z byte for byte.
    rt_paint on replaced.vmf ALL OK; vbsp++ cut CUT OK.
  - t3n: the partly-empty rectangle asks, Esc keeps the drawing on.
- «Красить» question: the square that the answer changes is outlined on the ground while it is up.
  Report `ask_square`; t5p checks it against the face.
- t7s: the blur/smooth strokes get an explicit time (24 steps of 200 ms). Their old 5-frame steps were
  calibrated on a slower frame rate. In ms at 83 ms a step the stroke was too short for the 0.6 threshold
  (11.19 -> 7.31). With 200 ms: blur 11.21 -> 5.75, top 85 -> 65; smooth 10.57 -> 1.11, top 81 -> 16.
- t5p with ms strokes on the integration exe (133297e + input.rs): the alpha check passes (5 vertices
  below 200). Its one failure, `ask_square`, is new in 6d81ec8, so that exe cannot pass it.

## State at 2026-11-30 03:45

- Done and committed: everything above, up to 6d81ec8 plus the t7s timing commit. Batch 4 (a65118d)
  has 6d81ec8. On the tip, all ALL OK: t1, t2, t3, t3n, t4w, t5p, t5a, t7s, t8p, t9r; cargo test 73.
- In progress: nothing.
- Next, in this order:
  1. «Красить» before any hover: show the picture+name swatches as «Авто-краска» does, not
     file-name chips (wf-ux, integration 312eeea, ux_walk.py stage 5).
  2. «Авто-краска» click that writes nothing (ground already matches): say «здесь уже так» on the card
     (wf-ux repro: near place:baggage_o0 after raise/smooth).
  3. The rest of the UE5-style list from the lead, after «Тропа».

## Walk on a new map and the UE5-style comforts (2026-11-30)

- «Красить» on a new map: the swatch row with pictures and plain names shows before any hover. The palette
  takes only blends that pair with a texture now showing on the ground (4 on «Новая карта»: земля тёмная,
  земля зелёная, скала бурая, скала серая). It is rebuilt when the ground's materials or what shows change.
  Names have more words (бетон, асфальт, кирпич, плитка, доски, металл, штукатурка, пол); the fallback is
  «покрытие», never a file name. File-name chips show only when the palette is empty.
- Live view after a material swap: `brushes::live_mesh` merged faces by material only and built meshes
  without vertex colours, so a detached displacement showed only its first texture. A «Красить» stroke that
  switched a square to another blend turned the whole square into rock until reopen. The key now keeps the
  displacement flag.
- «Авто-краска»: a click that changes nothing writes nothing and says «Здесь уже так — земля покрашена по
  этим правилам» (mark `auto:said`). Fourth role «Вершины» (above a height; Alt+click takes it), slider
  «Склон от» (15–60°), «Покрасить всю землю…» (floors only, preview, then Применить = one step).
- Water: a rectangle whose level is taken from the rim sits 4 units under the rim. On flat ground (hollow
  under 24 units) a bowl is dug first, in the same undo step; one vertex step along the border stays at the
  rim, so the bank closes (no «Край воды выше берега»). Hint text says so.
- «Склон» between two equal heights writes nothing and says why (`ramp_said`). Stamp and ramp at the map edge:
  one step each.
- «Новый рельеф»: a drag within 64 units of a neighbour's edge snaps onto it; the border vertices take the
  neighbour's heights (worst step 0.00 beside raised ground).
- Brush «Край» as five picture tiles (плавный, ровный, купол, остриё, во весь круг), `terrain:falloff:<code>`;
  the inner ring sits where the chosen edge halves. «Зеркало» off / X / Y / both about the ground's middle;
  mirrored rings and the axis drawn; one undo step. «Выровнять»/«Площадка»: «высота: начало мазка / N ед.»
  and a pipette (or Alt+click). Wheel and Shift+wheel show «Радиус N» / «Сила N» by the cursor for 1.2 s.
- «Обветрить» (`src/erosion.rs`): thermal erosion on a background thread (talus 0.6, 4 s limit, Esc or
  «Остановить» cancels and writes nothing); result applied as one step if the ground did not change meanwhile.
- Checks: `scripts/checks/tnm.py` (new map in a sandbox, stages 1–7: palette, auto «уже так», water flat and
  in a dip, edge stamp/ramp, new ground over a hole beside raised ground, falloff/wheel/mirror/pipette/erosion/
  whole-map auto paint, save and reopen): all pass at 1.0 and 1.5. cargo test 135.
- On the tip after merging integration 15b16bb: tnm ALL OK at 1.0 and 1.5; t2, t2b, t2s, t2t, t3, t3b, t3n,
  t3r, t4, t4w, t5a, t5p, t6, t7s, t8p, t9r ALL OK; cargo test 135; rt_paint on painted.vmf and
  autopainted.vmf ALL OK; vbsp++ cut of the walked new map (64 squares, 2 ponds) CUT OK, no leak.
- t1 fails on «rock model»: the cursor lands between the stones of a rock cluster and reads «Рельеф».
  It fails the same way on integration without this branch's changes; not from this batch.
- Not verified through input: Esc during an erosion pass (the pass ends in milliseconds on these sizes; the
  unit test `cancel_leaves_nothing` covers the cancel path).
## Owner's bug: creases along the 512 squares, a whole square changing its look (2026-11-30)

- Creases: shading only. Edge heights of neighbouring squares were already equal after every tool (0.000 in the
  file and as drawn). The drawn normals were not: `scene::mesh_solid` summed each displacement vertex's normal
  from its own square's triangles, so the two sides of a border were lit with normals 13–45° apart.
  Now each displacement mesh keeps its vertices' own fan sums (`Acc::fan`), and `scene::weld_disp_normals` lights
  every point that squares share with the sum over all of them. At load: across all squares. After an edit
  (`brushes::weld_around`): the changed squares and every square touching them; the neighbours are redrawn too.
  Re-welding reads each square's own fan, so repeated strokes do not drift.
- Whole square changing its look: the editor drew a sculpted (detached) square without its blend alphas
  (`brushes::live_mesh`, fixed in f1c139c), so it showed the blend's first texture over the whole square.
  The file was never changed. Shots with the owner's build 767b513 against this build: flip_old_2_ramp /
  flip_new_2_ramp.
- Port `disp op:seams rect:[x0,y0,x1,y1]`: over drawn floor displacements, the points squares share, largest
  height gap and largest angle between their lit normals.
- Check `scripts/checks/tsn.py new|wf`: Лепить, Склон, Шум, Сгладить, Размыть, Выровнять, Площадка, Штамп,
  Тропа, Обветрить, Заменить землю over a 4-square corner by input; after each: file heights equal at shared
  points, drawn heights equal, drawn normals within 1°, no square's material/alphas changed (except Тропа), a
  low side shot with trees hidden. Before the fix (same code, weld off): 11 fails, 13–45°. After: ALL OK on a new
  map and on Вдовье поле at 1.0 and 1.5 (worst 0.04°). cargo test 137 (two weld tests).
- Saved maps: nothing to repair. Normals are not stored; the editor welds on every load, and the game smooths
  displacement normals across neighbours itself. The pristine and the edited Вдовье поле have only two unequal
  shared points, both the generator's known ~15-unit gaps at (-768, 4224) and (-1408, 4352).
- Rerun after the change: tnm, t2, t2t, t3n, t5p, t7s, t8p, t9r ALL OK. t7s once ran past the 10 s shutdown
  wait of terlib (checks all passed); the same timeout was seen before this change.
## «Тропа» on a new map, port requests for lessons (2026-11-30)

- Path edge: the paint fades over at least one vertex step centred on the path's border (`trail::weights` takes
  the face's vertex spacing). Before, the fade was 32 units on a 64-unit grid, so vertices went fully on or off.
  The look stays as coarse as the ground's grid: a 160-wide path covers 2–3 vertices of a power-3 512 square,
  and the game blends vertex alpha the same way. Finer paths need finer squares under them (not done).
- When the ground has no texture to paint the path with, the card now says so; before, «Проложить» did nothing
  silently. New-map grounds «Камень» (BLENDROCKDIRT008A, not in the game content; drawn as stripes) and «Снег»
  (SNOWFLOOR001A, not a blend) cannot be painted: materials passed to wf-newmap.
- Port, same functions as the clicks, one undo step with the clicks' label; values given are set on the card:
  `disp op:path_apply points:[[x,y],...] width?` («Тропа», 2+ points),
  `disp op:ramp_apply points:[[x0,y0],[x1,y1]] width?` («Склон»),
  `disp op:stamp_apply kind:hill|mound|pit|crater|ditch pos:[x,y] size? turn? strength?` («Штамп»).
  Heights are the topmost ground under each point. Returns `moved` (and `painted`, `note`), `steps`.
- Checks: `tpn.py [ground...]` lays a path by input on each new-map ground: inside painted, outside looks as it
  did, the path differs in colour from the ground beside it on a top shot, or the card says why. Grass, dirt,
  mud, sand pass at 1.0; grass, sand, rock at 1.5; rock and snow give the note. `tpa.py`: each request against
  the same clicks — 0 vertices differ, same label, one step, undo gives the file back; 1.0 and 1.5 ALL OK.
  Rerun: t7s, t8p, tsn new ALL OK; cargo test 155.

## Tester pass 2: water, grass patches; power 4 under the path (2026-11-30)

- New water was invisible until reopen (B8-08 = B6-07): a map without water had never loaded the water material,
  and a brush whose material is not loaded is not drawn. `water.rs` loads it on creation. Check `twl.py`: a pond on
  flat ground and water across a dug trench, bank shots live and after save+reopen (failed first: 34.7 and 18.3,
  now 0.0 and 2.2; 1.0, 1.5, rock).
- Grass beside the path in square patches (B8-05): BLENDDIRTGRASS001A draws its grass with
  `$basetexturetransform2 scale 4`, BLENDSANDGRASS008A with scale 1, so a square swapped to the other blend showed
  the same grass four times coarser. On a swap (`write_as`, so every tool) the face's uaxis/vaxis are rescaled to
  keep the shared texture's tiling (`paint::keep_factor`); the other texture of the new blend tiles accordingly.
  `tpn.py` compares the ground beside the path on the squares it crossed with a shot before the path (failed
  first on grass: grain 8.3, now 0.9).
- «Проложить тропу» takes the floor squares its paint reaches from power 3 to 4 in the same undo step, so the edge
  falls on vertices 32 apart; the card says «Земля под тропой стала точнее: N квадратов», the port `refined`.
  The new vertices are taken exactly off the old triangles (both diagonals of each old cell are edges at twice the
  density), so heights, blend and things on the ground do not move. Over the engine's cap of displacement
  vertices (16 384 × 289) nothing is refined and the card says so. A power change rewrites the whole dispinfo
  (`disp_make::rewrite_disp`); links are rebuilt before the path moves anything.
- Finer against coarser borders: a finer square's point inside a coarser edge takes the edge's height (as before),
  its blend (`weld_alpha`) and the normal the coarser square shades that edge with (`scene::disp_tjoins`);
  `disp op:seams` measures those points too (`tjoins`). vbsp++ already compiles mixed powers (t2t, cut).
- Checks: `tp4.py` (rough ground, 8 barrels beside the path on the squares it crosses: barrels and ground move
  0.0000; file and drawn seams 0.000, 0.04°; Ctrl+Z byte for byte; reopen; draft build exit 0; top shots) 1.0
  and 1.5; `tsn.py new` checks T-junctions in the file and the card after «Тропа» (1.0, 1.5); tpn, tpa ALL OK.
- «Поднять», «Опустить», «Шум» work by the distance the brush travels, not by time: one pass over a spot lifts it
  by strength × 72/35 at the centre (a person's height at the default 35), at any speed. Only after 0.2 s at rest
  does the old time rate apply, still capped at 48. Before: a pass at 1000 units/s lifted 16, at 200 units/s 80,
  and slower without limit. The reported 1544 did not reproduce on the code before this change (the castle
  lesson's stroke gave 117, four 3 s strokes over 900 × 900 gave 63); it predates the 48 cap. Check `tup.py`:
  slow 75.9, fast 75.7, the 900 × 900 walk 94, the castle stroke 219; 1.0 and 1.5.
- B6-05 ramp notch: «Склон», «Штамп», the brushes and «Тропа» decided which vertices are hidden under another
  floor square by square, while moving them. A square already moved stood over its neighbour's shared border,
  that border counted as hidden and stayed put, and the seam closing left a straight trench along the border.
  The masks are now decided for all squares before anything moves. `trp.py wide|moderate` drives both tester
  recipes through input (stamp card by wheel and slider, ramp width on its slider): without the fix the wide one
  is 195 units off its line at (696, -520) next to the border y = -512; with it 0.0 at 1.0 and 1.5 for both,
  Ctrl+Z/Ctrl+Y, reopen, draft build exit 0. `tsn.py new` lays the wide recipe through the port at the end.
- B6-08 auto-paint rectangles. Two causes. (1) A square that took another blend got the other material's texture
  scale, so its whole square looked different: fixed by 03e07b1 (texel size kept on a swap). (2) A vertex outside
  the circle showing both textures of its blend snapped to one of them when the square took another blend, so the
  change ran on to the square's border: now such a vertex keeps the square on its own blend (`remap` takes only
  vertices within 8/255 of one texture). The tester's map ground is now pure grass, so (2) is shown by the unit
  test `a_mixed_vertex_outside_the_circle_keeps_the_face_on_its_blend`; `tap.py` drives the tester's recipe
  (green patch, raised, one click at its edge): 2 squares take the rock blend, outside the circle 0.2/255 in the
  file and 0 changed screen cells at 1.0 and 1.5. A square on the rock blend shows its own grass, about 4/255
  apart along its border on screen. B6-14 was already marked fixed in batch 8.
- «Красить» for a newcomer (wf-ux): paint moved only by time (8 × strength alpha/s), so a quick stroke moved the
  blend ~26–85 of 255 and did not show. Now each frame takes the larger of the time rate and a by-distance rate
  (one pass moves the centre 170 at strength 35). With no swatch on a fresh Grass map (already all second
  texture) a stroke that changes nothing says «Выберите цвет в палитре справа» next to the cursor. `tpv.py`:
  without the change 85 of 255, silent; now 239, screen colour difference 106 at 1.0 and 107 at 1.5, the words
  shown. t5p, tap OK. Note for checks: input and the circle are in window points, shots in pixels (×scale).
- Barrels in tp4_10_side_after.png lean because the port `place` stood them on «Шум» ground; follow_ground
  only moves things up or down.
- Next: wf-merge asks to rerun tnm on integration (look_down «no ground under 862,456») and hand the fix for batch
  13 — not started. wf-light: «Рельеф (браш N)» in src/ui/explain.rs is not my line; to forward to its owner.
- Batch 15 fails, both in the checks. tsn wf: the Widows Field squares at the test corner are power 4 already
  (the map: 944 at power 4, 111 at 3, 184 at 2), so the path refines none and says nothing — expected; the check
  now asks for refining only where power-3 squares lie under the path. tnm stage 5: the view's centre is not the
  camera's axis (the panel covers the right), so look_down's second hover 200 px right of the centre landed in
  the hole the camera looks down at; it now tries the other side too. tnm and tsn wf ALL OK at 1.0 and 1.5.
## «Канава» led by the mouse; brush ring readable on any ground; hold cap from a low camera (2026-12-01)

- «Канава» (`src/shapes.rs`): press and drag, the ditch follows the cursor; release digs it. The drag's points
  (kept every quarter of the ditch's width) are rounded twice (Chaikin, ends kept); each vertex is lowered once by
  the stamp's own cross-section at its distance to the nearest part of the line, so bends are round, the ends
  round, and a crossing or a leg that comes back is never deeper than one depth. Width 0.6 r, depth 0.6 × height,
  as the one-piece ditch (`ditch_dz` is shared with `stamp_dz`). Distance lookups go through `Near` (runs of 32
  segments with boxes), so a long thin ditch does not ask every segment for every vertex.
  - A press without a drag (less than a quarter of the width) still sets one turned piece (R) as before.
  - While held: an outline on the ground where it will be dug (edges inside the ditch are not drawn) and the
    middle line, two-tone; the brush ring hides. Nothing is written until release.
  - One undo step labelled «Штамп», like the clicked ditch: the castle lesson counts its steps by that label.
  - Only the ditch is elongated among the stamps (hill is only slightly oval), so the others stay click-only.
  - Card: «Зажмите кнопку и ведите мышь — канава пройдёт по следу…» when «Канава» is chosen; brush tip updated.
  - Report `disp op:shapes`: `ditches`, `ditch_len`, `leading` (points while held).
- Brush ring (`src/sculpt.rs`): a 2.5 px bright line over a 6 px dark band (two gizmo groups, the bright one
  biased nearer), widths × window scale factor (gizmo widths are physical pixels). Inner ring dashed at full
  colour instead of faint; the centre tick two-tone. `two_tone` is shared with the ditch preview.
- Hold cap: rest and the hold anchor are judged by the cursor's ray, not by the ground point under it; from a low
  camera the rising ground slid that point along the ray, which read as movement (pass rate, uncounted) and could
  reset the anchor. t2's 10 s stationary press: +62.6 before, +45.1 (1.0) / +45.4 (1.5) after.
- Checks:
  - `t10d.py` (new): L drag that comes back over its second leg on Вдовье поле. Preview while held, nothing
    written; one undo step; 31 vertices on the legs within 2.44 of the cross-section (depth 94); deepest 93.92;
    corner dug; ground away unchanged (1624 vertices, 0.000); one Ctrl+Z byte for byte; redo; reopen stands on the
    ditch. ALL OK at 1.0 and 1.5.
  - `tring.py` (new): fresh grass, rock, snow (and mud) maps; top and low views; ring vs no-ring shots, luminance
    change along 72 rays, worst tenth. Old build (be981c0) at 1.0: rock 13/9, snow 45/17, grass 69/42 (outer/
    inner). Now: rock 84–91/58–71, snow 111/87, grass 74–80/61–70, mud 110–118/95–106 at 1.0, 1.25, 1.5. ALL OK.
  - Regression at 1.0 and 1.5: t2, t7s, tpa, tnm, trp, t8p, tsn new all OK; none assumed click-only behaviour
    (t7s and the castle lesson click the ditch, which still sets one piece). cargo test 196.
  - Not run: ux_lesson_castle (taps the ditch; same click path as t7s), rt_paint/vbsp cut of a led ditch
    (it writes through the same `write_as` as the stamp).

### Follow-up: interrupted ditch drags; hold cap with the view moving (2026-12-01)

- `shapes::guard_lead` (PreUpdate, after input): right button or Esc during a drag drops it (nothing written,
  preview gone, «Канава отменена — ничего не выкопано» by the cursor) and is consumed, so Esc does not close the
  tool and the right press does not open the menu. Leaving the tool or the ditch, the window losing focus,
  another map (Terrain re-added) or a release the tool did not see drop it too: a path is never dug later than the
  release that ended it. While drawing, a label by the cursor: «Отпустите — выкопать · ПКМ или Esc — отмена»;
  the card says it too. Report `ditch_dropped`.
- Release over the panel: what was drawn over the map is dug at that release. The user drew it and let go on
  purpose; the panel only happened to be under the hand.
- Hold cap: what a shaping brush adds near its anchor (within r/4) now counts whether the brush rests or moves,
  so a cursor or a view jiggled in place cannot pass the cap; strokes re-anchor every r/4 (≤ 18 units at 35),
  so ordinary strokes are not capped. Moving the view far moves the brush to new ground: a new allowance there.
- Checks: `t10d` adds Esc, right button, tool switch (Q) mid-drag + click elsewhere, release over the panel:
  26/26 at 1.0 and 1.5. `t2h.py` (new): left held, cursor still, right held with W/S tapped for 4 s: +46.4
  (1.0) / +46.5 (1.5), cap 48; base build be981c0 +69.4. t2 (+45.2), t7s, tsn new, tpa, t8p ALL OK at 1.0 and 1.5.

### Hold cap: the total stops at the cap; a slow rub (2026-12-01)

- The dab that reaches the cap applies only the allowance left, so the total is never more than 48.
- A slow rub in place (cursor ±30 units, 12 s) rose 84.6 even with that clamp: raised ground under an oblique
  camera slid the hit point toward the camera, past r/4 from the anchor, and each reset gave a new allowance. The
  distance to the anchor is now taken off the cursor's ray (point-to-ray), so the raised ground does not count as
  the hand moving away; moving away still resets (along the view after about r/4 / sin(pitch)).
- `t2h.py` adds the slow rub; t2 and t2h now ask for ≤ 48.05. t2h 1.0: still +45.80, rub +45.44; 1.5: +45.8,
  +45.44. t2 +44.97 / +44.99. t2, t7s, tsn new ALL OK at 1.0 and 1.5.

### Hold cap: travel measured on the ground plane at the press (2026-12-01)

- Point-to-ray distance understated travel along the ground for a stroke straight away from or toward the camera,
  so such strokes stayed inside one allowance. The cursor's travel and its distance from the anchor are now
  read where each cursor ray crosses the level plane through the anchor (its height at the press); a ray near
  parallel to that plane falls back to the ground hit. Raised or sunk ground under the brush does not move
  those points, so a rub in place still counts as one place.
- `t2h.py`: second session, low camera (pitch 15), «Опустить» strength 70, 400-unit strokes across, away and
  toward. Cross-section drop at a quarter, half, three quarters: across [104, 120, 118], away [73, 101, 106],
  toward [133, 113, 48]; ground taken away 14.3 / 16.7 / 20.1 M cubic units. Checks: across > 80 everywhere,
  away and toward take ≥ 0.8 of across, every quarter > 0.35 of across. The far end of a toward stroke is
  shallower because the brush slides along the view as the ground sinks under it (same without the cap).
- Still press with W/S +45.9, slow rub +45.4 (≤ 48). t2h 24/24, t2 23/23, t7s 27/27, tsn new 67/67 at 1.0 and 1.5.

### Hold cap: a limit per ground point, not per cursor travel (2026-12-01)

- Travel-based «same place» could still be fooled (plane vs real ground on cliffs, a jump at the plane/ground
  switch, a flying camera, slow drift in steps just over r/4). Replaced: during one press the stroke keeps, per
  touched patch, each vertex's limit = 48 × the highest brush weight it has had in this press, and never moves it
  further than that from where the press found it (`within`, `Stroke::allow`; dropped at release, only patches
  the stroke reached). With the falloff in the limit, a held press makes a smooth bump with its top at 48 (no
  mesa with a step at the rim); a stroke makes a band 48 deep along its middle, falling off smoothly to its edges.
  Raise, Lower and Noise; Smooth/Flatten/Paint unchanged. Travel (for the stroke rate) is the ground point's,
  zero while the cursor is still. The anchor, plane and hold code is gone.
- When the limit holds the middle of the brush, the cursor says «Здесь предел одного нажатия. Отпустите кнопку и
  нажмите снова, чтобы поднять выше» (опустить ниже / продолжить). A second press gets a fresh limit.
- Unit test `one_press_moves_a_point_at_most_the_cap` (held, drift in 0.26 r steps, long stroke).
- `t2h.py` 1.0: still + flying view +47.7, second press +47.7 (+95.5 in all), rub +47.7, drift in 0.3 r steps
  +47.99 over a 1120-unit strip; strokes at the quarters: across 47.9–48.0, away 47.3, toward 47.2–47.3, up a
  45° slope 46.7–47.4. The toward stroke's far end is now as deep as the rest.
- 1.5: same numbers (drift +48.00). The hint by the cursor was seen during the held press at 1.0 and 1.5.
- Through ownport.py, 1.0 and 1.5: t2h 34/34, t2 23/23 (held press +46.9), t7s 27/27, tsn new 67/67; unit tests
  in `sculpt::` 3/3.
- Not covered: Noise brush under the cap with real input (unit-level only); mirror copies under the cap.

### Per-point cap: robustness (2026-12-01)

- The press record checks each patch entry against the patch as it is now (face, side, vertex count) and starts
  that entry again on mismatch; a changed patch count drops the whole record; a vertex past the record gets no
  room. The press-start height is used only when its snapshot still fits the patch. No indexing can panic here.
- Patches that seam closing moves but the brush did not touch get their pre-dab heights as baseline, so a seam
  shared by two patches moves at most 48 from where the press found it on both sides.
- Rule for Shift during a press: smoothing does not count against the limit. When shaping resumes, the limit is
  measured from the press-start height as before; a point already outside it is never taken further out, it can
  only move back in.
- The «предел» hint shows only when the limit changed the target of the middle of the brush (Noise included).
- A press ends as a release would (one undo step) when the tool changes, on Esc, when the window loses focus,
  when the button is up without the brush seeing it, or is dropped when the map is replaced (`guard_stroke`).
- Unit tests: record mismatch, seam baseline, shaping after smoothing (sculpt:: 6/6). t2h now also checks every
  stroke for seam vertices moved, the deepest change ≤ 48 and no gap at seams.

### Cap 96 per press; the castle lesson's hill (2026-12-01)

- With 48 per press the castle and nature lessons (step «Рельеф», `rise: 72`) could not be done: holding and
  circling in one press can never reach 72 when every point stops at 48, and one quick pass at the default
  strength (72) was cut to 48 too. The limit is now 96 per press: above one default pass, so strokes and the
  lesson's hold-and-circle make a full hill; a long hold in one place still stops (at 96, a broad bump over the
  radius, not a spike). Numbers above at 48 are from before this change.
- `t2h.py`: the lesson's stroke (raise, strength 35, hold 1.5 s, circle ±150 with 1.5 s at each corner) must make
  72..96; strokes use strength 100 so a pass is past the cap; t2 expects a long hold to stop at ≤ 96.
- Merged `batch` (3069d59). t2h 1.0 and 1.5: hold+fly +95.5, second press +95.5 (+190.9), rub +95.5, drift
  +95.98, lesson stroke +96.0; strokes at the quarters: across 95.6/95.2/92.3, toward 94.5, slope 96.0/94.9/94.2,
  away 70.5/86.8/87.2 (a stroke away from a low camera covers far ground in few dabs; check now asks > 0.7 of
  the cap and 0.7 of the across volume). Seams: 30–80 seam vertices moved per stroke, gap 0.000.
- t2 on the merged tree: hold +93.8 ok; FAIL «dabs 18–19» and «frame rate while sculpting» mean 12–13 fps at 1.0
  and 1.5. The batch exe 0a2043a (without these fixes) shows the same 11–15 fps and dabs 20 on t2, so the
  slowdown came in with the merge, not from the cap; not investigated yet.
