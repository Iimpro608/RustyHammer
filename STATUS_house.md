# Строить (branch `house`): status

## HANDOVER 2026-12-03, round 6 — re-check findings on b681c37..589369c, two icons

Each finding checked against the code; what was real is fixed, with a unit test and a check by input.
1. Part identity (3098022). The real loss was in `follow.rs`: moving, mirroring or turning a house in
   «Выбор» hands each part's brushes to a new entity, which got only the recipe, so names, outputs and the
   user's keys were dropped on a plain move. Shown on the batch exe: after a 50 m move both walls lost their
   names and lamps. Fixed: the new entity takes everything the old one had, with the recipe written anew
   (`carried_kv`). Identity there comes from the part itself (one for one), so in a mirror, where the east
   and west walls swap places, each keeps its own. In build-tool steps `Plan::from` carries the known
   identity: neighbours redrawn for joints, and the plinth and shared wall a removal keeps. Pairing by place
   is only the fallback. A tie (two new parts standing equally on a removed one) hands its name and outputs
   to neither and says so in a note. part_identity section 5 (45/0): two named, wired, windowed walls; moved
   2624 units by the arrow, mirrored from «Расставить», turned 90° from the card. Each wall keeps its name,
   window and lamp every time, after save + Ctrl+Z too, in the file, and reopened.
2. Undo checks the brush's owner (b5e388b). A step now records the owner a brush really has. Undo or redo
   of a brush now under another entity fails as a whole («карта с тех пор изменилась»).
   Unit `undo_leaves_a_brush_that_went_under_another_entity`. Not reachable by input without a file edited
   outside, so unit only.
3. Rollback restores `extras` (44e0234): `Back::Extra`, unit `a_failed_undo_takes_back_the_entity_it_wrote_again`.
4. Icons in «Как в игре» (1f4caba). A picked thing shows through walls. Others are not drawn through walls
   and are not clickable through them. The test point is where the icon is drawn (a spawn's box middle),
   10 units short. New check markers_game 9/0: a lamp in sight is drawn and picked by a click; one behind a
   wall is not drawn and a click on the wall does not pick it; picked from the list it shows; from inside
   the room it is drawn and picked. «Ровный свет» is unchanged (faint).
5. Roof openings (760d0ff). Unit `roof_openings_leave_no_hidden_or_doubled_face` covers a window and a
   dormer by the ridge and by the eave, two windows side by side, a window and a dormer side by side, a hip
   roof and an L. It checks that no nodraw face an opening leaves looks into the open (measured against the
   same roof without openings), that no two visible faces of different brushes share a plane the same way
   round, that the slope under a dormer is open into the attic through its whole thickness, and slope
   coverage. All pass with no change to the product. New check h24_roof_cases 31/0 builds the same cases on
   one map, saves, reopens and runs vbsp++: no leak, PROBLEMS 0, 354 t-junction edges mended. The L's
   dormer had to go on the long wing: the 192-wide wing is too narrow, and the editor refuses it with
   «Проём не помещается в скат». Not changed, noted: even without an opening, the four corner pieces on the
   wall tops have a nodraw mitre facing a small pocket above the wall corner. It compiles without a leak; not
   looked at in game.
6. Plinth cut-back (b64b3e4). One box per room still standing on the plinth, joined where they touch:
   - three rooms in a row, middle removed: two plinths, one under each room, each in its room's group (the
     plinth's own room keeps its entity);
   - a turned plinth is cut square to itself;
   - only walls standing on the plinth's top count, so a room on the storey above neither keeps nor claims it;
   - an L: removing the long room left the short wing open, because the wall it leans on is longer than
     the wing. Now the stretch it leans on is kept as the wing's wall, with the openings in it
     (`kept_shared`), and the plinth strip under it joins the wing's own plinth.
   h23 is now 31/0 with those four cases, each removed by the card with one Ctrl+Z back, plus save,
   reopen and compile. Units `a_plinth_cut_back_keeps_to_its_own_rooms` and
   `a_short_wing_keeps_the_stretch_of_wall_it_leans_on`. The walls of the room above are written again
   unchanged (same entities, new brush ids); h23 compares them by parts.
7. Icons (36cb741), drawn by Codex, judged at 16 px first, then in the real card. «Люк» is a slope line
   broken by a gap with a square lid flipped open, no arrow. «Люк с лестницей» is a ceiling line broken
   round a ladder of three rungs running up through it.
8. Delete in «Править» (1302f16): the build tool keeps the key while a part is picked, so the editor's own
   Delete no longer adds «Удалить: сначала выберите вещь». Checked in part_identity section 2.

## HANDOVER 2026-12-02, round 5 — review of undo after a save, seam under the slope, h16, grey circles

Review findings on d6fd000 / b681c37, each checked against the code and fixed:
- P1 `pair_entities` (befa291): a rebuilt part took over a removed part's entity by shared recipe words and
  list order. Now only within one kind and one room or house (`Built::group`), the pair whose boxes share the
  most first (`part_box`, `box_overlap`); parts that pair as well crosswise get entities of their own; the one
  part of its kind and room left on both sides is the same part moved. A split keeps the entity with the larger
  piece; keys and outputs of a removed part no one takes over go to the added part covering it most
  (`carried_heads`, `merged_conn`), nothing dropped. Windows are not separate entities (openings live in the
  wall's recipe), so «two equal windows» is the case of two equal walls. Unit tests
  `similar_parts_keep_their_own_entities`, `merged_outputs_keep_both`.
- P2 editor block on recreation (2c8fb0e): a step keeps one `Shell` per entity (`Group::shells`: head plus
  every child but brushes and connections, `Doc::shell`); undo writes it back through `Doc::set_extra`, after
  the connections. Outputs stay in `conn`, so removing the last output can no longer take the `editor` block
  with it. Unit test `emptied_entity_back_with_all_its_children`.
- P2 card reload while typing (f33b8b2): waits while a field has focus, the mouse is down, a handle is held,
  or a typed value has not been sent yet. The edit itself sends only the changed field onto the current recipe.
- P2 history size (2c8fb0e): `Group::bytes` counts heads and shells; one shell per entity per step, not one per
  brush. Unit test `history_counts_what_a_step_keeps_of_entities`.
- P2 owner identity, half-applied undo (2c8fb0e): a brush goes back under an existing entity only while its
  class is the one the step saw; otherwise «Этот шаг уже не отменить: карта с тех пор изменилась». Undo/redo
  applies a step whole or takes back what it did (`Back`), with that message. Unit test
  `undo_puts_a_brush_back_only_under_its_own_entity`. Not proven by input: a rebase onto a file changed
  outside (the editor reloads such a file and drops history), and a failing step (no way to make one by keys).
- P3 (2c8fb0e): in a map with no entity blocks a new one is written before `cameras` / `cordon(s)`. Unit test
  `new_entity_in_a_map_without_entities_goes_before_cameras`.
- Check `scripts/checks/part_identity.py` (23/0, by input): two walls named and wired to their own lamps keep
  both through a drag of the north wall's arrow, Ctrl+Z and the file; a wall with a Hammer-style `editor`
  block removed by Delete, saved, Ctrl+Z, saved: back with id, name, output and the whole block; «3» typed
  into «Высота» while the wall changes under the card goes onto the changed wall by Enter (157.48); a room in
  a map with no entities is written before cameras and cordons and opens again.
- Seen on the way, not fixed: Delete in «Править» removes the part and the general delete also answers
  «Удалить: сначала выберите вещь» (frame part_idb_3_typing.png).

h16 «after reopening the north wall moved» (cc79f85): the check, not the editor. From the camera it used
([-300,-1100,700], pitch 38) the north wall's arrow stood at y≈209, under the floating tool strip
(y 160–215); the press went to the strip. Probe on reopen: south, east, west arrows moved their walls, the
hint over the north one was the room's, not «тяните стрелку». The check now drags all four arrows after
reopening from a higher view, each with «тяните стрелку» under the mouse, the wall 64 out, the plinth side
with it, Ctrl+Z back: 50/0. Whether arrows should keep clear of the strip by themselves is open.

Grey circles over the roof (h20_5_out_sw.png of the earlier run, sbmerge copy) (4610855): the ladder hatch's
two `info_ladder_dismount` points (floor and attic floor), drawn as the faint «behind something» marker
through the roof. Projected to the same camera they fall on the circles: (771,395) and (818,475) for
(793,390) and (828,470) in the old frame. That frame was in the working light (the weather offer not taken).
Now: hidden in the game-light views (`lit.mode != Flat`), kept in «Ровный свет», where they help find a
hidden helper; frames circ_new_even.png (discs there), circ_new_game.png (gone). Not `even_now`: on a night
map that is false in «Ровный свет» too and hid them there.

Seam under the slope — experiment kept (the roof cut, `roof::cut`):
- Rule now: each side of an opening is a cut across its own slope only (not over the ridge into the other
  slope); a dormer's wall feet (`Place::stand`) are not cut at all. The first try (feet cut only within their
  own length) left the 8-unit cheek and sill strips: 3.4 % on the dormer slope; dropped.
- Measured on sbhouse/maps/seam.vmf (room, gable 40°, window south, dormer north, lamp in the attic), full
  compile vbsp/vvis/vrad -threads 6, light step across shared underside edges over the attic (bsp_edges.py):

  | | window slope worst / median | dormer slope worst / median | roof blocks | open edges above z 160 |
  |---|---|---|---|---|
  | before (whole-roof lines) | 5.1 % / 0.8 % | 5.3 % / 0.8 % | 74 | 46 |
  | feet cut within their length | 1.1 % / 0.3 % | 3.4 % / 0.4 % | 46 | 46 |
  | kept: own slope, feet not cut | 1.0 % / 0.3 % | 0.1 % / 0.0 % | 43 | 46 |

- No leak; vbsp log clean, as before (vrad's «31 degenerate» triangles the same). Open edges (bsp_open.py):
  46 before and after, the same segments (bsp_open_diff.py: 5 swap which face holds the unmatched side, all
  along the dormer's sill crease, y 357–365 z 175–182; the rest are the dormer's front, pane and frame).
  Every corner a cut leaves on a neighbour's edge is mended by vbsp: h20 finds as many mended corners in the
  compiled faces as such corners in the saved file (10 per gable dormer, 18 per hip one).
- Eyes: baked frames seamb_seam_*.png, crop seamB_crop_dormer.png: the bands are gone; the lines left are the
  texture's plank ends at its tile edge (the knots repeat across them, the brightness profile has no step).
  Fast view, close, inside and outside the cheeks and the front (jB_fast_*.png, even jB_even_*.png): no gap,
  no sparkle.
- Re-stated for the new rule, why: corners on the middle of a neighbour's edge are allowed now (vbsp mends
  them, measured above) but only on an opening's own lines and at a dormer wall's feet.
  - unit `slope_pieces_meet_corner_to_corner_and_keep_one_texture` → `slope_pieces_cover_their_slope_and_keep_one_texture`
    (pieces cover each slope once, no gap or overlap; a slope with no opening stays one piece; texture part unchanged);
  - unit `a_dormer_meets_the_slope_corner_to_corner` → `a_dormer_stands_on_the_slope_and_into_nothing`
    (the sampling that no point is inside two brushes stays; the t-junction count is gone);
  - h20 `judge_roof`: «a corner on the middle of an edge only on the lines of an opening or the feet of dormer
    walls», «the pieces of the dormer meet each other corner to corner»; the compiled check: «every corner
    vbsp mended that the roof without the dormer has not is on the lines of the dormer or the feet of its walls».
  h20 196/0, h3_open 17/0 on the new rule.

«Убрать» of a room with a shared wall (46cad6f), new check h23_remove_shared 17/0. Two rooms side by side on a
plinth (the second drawn against the first: one wall between them, one plinth under both, in the first room's
group), a door in the shared wall, one roof. «Править» → «Вся комната» → «Убрать» on the first room: the
second keeps four walls. The shared wall goes over to it as its outer wall (`room::kept_shared`) with the door
still in it: the door was a way into that room, and filling it would quietly change a room nobody asked to
change; it is an outside door now. Its floor and ceiling are untouched and the roof is fitted to it alone.
What the check found: the plinth went over to the second room but kept its outline under the removed one, a
bare slab 256 wide where the room had stood. Fixed by `plinth::fitted_after`, which cuts a kept plinth back to the
walls still on it with the same ledge (−266…266 → −10…266). One Ctrl+Z restores all 13 parts; Ctrl+Y, save,
reopen give the same 8; vbsp++ no leak, PROBLEMS 0. Unit test in `a_joined_plinth_carries_both_rooms`. Only for
a plinth square to the axes; a turned one keeps its outline (not covered).

Roof-opening icons redrawn per docs/ICON_RULE.md (drawn by Codex in three rounds, picked from 3+3+3 takes at
16/20/26 px beside the old ones and the neighbours, then looked at in the real «Проём» card at scale 1.0):
each has its own silhouette now. «Окно в крыше» is a tilted frame with four panes, filling the box. «Люк» is a
slope with a gap, its lid standing up and an arrow out. «Слуховое окно» is a pointed gable with a window
standing on the tilted slope. «Люк с лестницей» is a ceiling line with a ladder, nothing roof-like. The old
ones were small inside the box, and the window and dormer both read as a square inside a square. `_sheet.png`
is not rebuilt (no script makes it; it dates from the baseline).

The checks that delete were rerun on the new build: h3_open 17/0, h3b 12/0, h6_edit 26/0, h6b 12/0, h16 50/0, h20 196/0,
h21 26/0, h_follow 14/0, carry_house 56/0, undo_after_save 46/0, part_identity 23/0.

h8_castle (34ff4e3): the wall rebuilt with a gate keeps its entity now (pairing by place), the check looked for a
new entity. The check is fixed; the product is right.

Final rerun on 46cad6f: h1 20/0, h2 24/0, h3_open 17/0, h3b 12/0, h4 20/0, h5 21/0, h6_edit 26/0, h6b 12/0,
h6c 12/0, h7 8/0, h8_castle 27/0, h8_face 16/0, h8_house 20/0, h9 167/0, h10 16/0, h11 9/0, h12 22/0, h13 7/0,
h14 50/0, h15 69/0, h16 50/0, h17 51/0, h18 17/0, h19 26/0, h20 196/0, h21 26/0, h22 24/0, h23 17/0,
h_follow 14/0, h_plinth 12/0, carry_house 56/0, mirror_parts 49/0, undo_after_save 46/0, part_identity 23/0;
cargo test 406/0. (h1…h22 ran on 0cb1709, before the plinth change; it touches only the delete op.)

## HANDOVER 2026-12-02, round 4 — undo after a save

Found (real Ctrl+S / Ctrl+Z, sandbox copies, `repro_undo.py`): after a save Ctrl+Z of a wall move or a door
was refused with «блок N: его объект-владелец M уже убран из файла» on all three builds — house, batch and
the published 20261202-030010-bfe6c34. Room, plain block and thing went back. Cause: a house rebuild gave
every part a new func_detail entity; the save re-reads the file (`Doc::rebase`), the emptied old entity is
not in it, and undo would not put brushes into an entity the file no longer has. Any step that empties a
brush entity (deleting a part or a func_detail block, the brush tool moving parts) hit the same wall.

What changed in the save path, for review:
- `Doc::rebase` (doc.rs): the fresh document keeps `next_id` = max(its own, the old one). Before, ids of
  entities the save dropped (the highest ones, often) were handed out again after the save, so an undo step
  bringing one back could clash with something new.
- `SolidChange` (editor.rs) gets `head`: the keyvalues and outputs of the brush's entity as they were before
  the step, taken in `apply_mixed_stroke` (the one place steps are made). `SolidChange::owner_now`: when
  undo or redo puts a brush back and its entity is no longer in the file, the brush goes in as
  `SolidOwner::New { id: <the old entity id>, kv, conn }` from that head, so the entity comes back with its
  own id, class, keys and outputs. Only a brush whose entity is gone and whose step has no head (none
  today) is still refused, now with «Этот шаг уже не отменить: часть, к которой он относится, убрана из
  файла при сохранении».
- `build::commit` (build/mod.rs): a part built anew keeps the entity of the part it replaces
  (`pair_entities`: same kind, the removed part whose recipe shares the most words, best pairs first). Its
  brushes go in under `SolidOwner::Entity(e)`, the new recipe goes in by a head change (`rh_part` only, other
  keys kept) joined to the same undo step. So editing a wall, a door, a roof window and so on keeps the
  block in place in the file and the saved diff small, and undo after a save needs no recreating.
- Not changed: the writer itself. A brought-back entity is written like any new brush entity, at the end of
  the entities. The brush tool's path (`follow.rs`: moving, mirroring, rotating parts) still gives parts new
  entities; it now undoes across a save through the recreation above.

What differs byte-wise: Ctrl+Y followed by a save gives the file as first saved, byte for byte, every step.
Ctrl+Z after a save gives the same blocks with the same text, but an entity the save had dropped (a removed
wall, all parts after «Расставить» › mirror) stands at the end of the entity list instead of its old place;
no text inside any block differs. `undo_after_save.py` compares both ways and names those steps.

Proven how: `undo_after_save.py` 46/0 — room drawn by the mouse, wall moved, door, roof by a click, window in
the roof by a click, ladder hatch by a click, plinth taken off, a wall removed, plain block, thing, whole house
mirrored by «Расставить», each saved; Ctrl+Z ×11 saving after each, Ctrl+Y ×11 saving after each; reopened:
same parts, every id once, no part entity without brushes; a sculpt stroke on a new map the same way.
`repro_undo.py` on the fixed build: all five cases go back. Unit tests: `emptied_entity_back_after_save_with_its_id`,
`rebuilt_parts_keep_their_entities`; all 400 pass. Round-trip set from an own rig (sbhrt, copies of
sbmerge/py and the terrain sandbox): rt 18/0, brush_rt 20/0, review1 4/0, carry 14/0 (Python chain; they do
not start the editor). h20 session e takes the dormer back with Ctrl+Z after the save again.

Follow-up to entity reuse (build/edit.rs): the part card re-read the part only when its entity went away, so
with the entity kept it showed the old recipe after «Убрать непоместившиеся», undo or redo (h20 caught it:
the drop button stayed). `Sel` now keeps the recipe it was loaded from (`built`) and loads the part again
when the recipe changes.

h16 fails one check («after reopening the north wall moved…»: the drag on the north wall's arrow after
reopening does nothing). The batch build fails it the same way, with the same script, so it is older than
this round. Not looked into yet.

Checks after the card fix: h20 196/0 (session e takes each dormer back with Ctrl+Z after the save), h21 26/0,
h22 24/0, h3_open 17/0, h15 69/0, h16 38/1 (above), h17 51/0, h18 17/0, h19 26/0, carry_house 56/0,
mirror_parts 49/0, undo_after_save 46/0; unit 400/0. Not run: an independent review of this round; scale 1.5.

Slope underside in baked light (sandbox map seam.vmf: room, gable 40°, a window on the south slope, a dormer
on the north one, a lamp in the attic, the test map's daylight; vbsp/vvis/vrad -threads 6 below normal, no
editor running; shots sbhouse/shots/seamb_seam_*.png, crops seamb_crop_*.png): a seam shows, faint — thin
bands along the dormer's cheek feet and light steps at the lines of the cut. From the BSP (scratchpad
bsp_faces.py / bsp_edges.py): every underside face of a slope has the same normal, the same texture and
lightmap axes and scale 16; the offsets of the pieces differ by whole texture periods (4096 on a 512×128
texture) and whole luxels, and the luxel grids line up. One near-copy plane on the south slope under the
window (d off by 0.004). What differs is the light itself across face edges: read bilinearly along each
shared edge over the attic, the step is median 0.8 %, worst 5 %, and every edge over 4 % belongs to an 8-unit
strip — the lines along the dormer's cheek feet and sill. Those lines are cut across the whole roof, through
both slopes (round 3, so every corner meets a corner), so the strips run from eave to ridge and along the
whole slope. A/B: vrad -final changes nothing; lightmap scale 8 or 4 on the slivers only makes it worse (8 %:
the coarse neighbour is the inexact one); scale 4 on all the underside brings the worst to 3.8 % at 16× the
lightmap. Not fixed: the cause is the strips, and taking them out means cutting the stand lines only where
the dormer stands, which brings t-junction points back (vbsp mends them) — a change of the round-3 rule.

## HANDOVER 2026-12-02, round 3 — dormer corners, opening tiles, «Убрать» with a shared wall

Done:
- Dormer: the slope is cut along the dormer's feet too (`Place::stand`: cheeks and sill), the front is
  split where the cheeks meet it, the dormer roof slabs where the front's peak and the cheek's end touch
  them, a wedge carries the slab top on past the valley. Unit test `a_dormer_meets_the_slope_corner_to_corner`:
  all three presets on gable and hip, 0 t-junction points, no overlap.
- «Проём» card: roof and ceiling kinds are full tiles with icon + label, as tall as «Дверь» and the
  column's width (`prop::icon_choice`). New icons act_roof_window / act_roof_hatch / act_dormer
  (two rounds of variants, shot at 16 px in the card; picked: window in a roof plane, lid raised, gable
  with a small dormer).
- Hints for roof openings, ladder hatch and Alt height name the mouse action as a full sentence with its
  verb (no «щелчок» alone), ready for the mouse tokens.
- Ctrl+click on a house takes all of it again: the first-pick cap (120) counts a built part as one thing
  (brushes.rs). A roof cut round a dormer has 100+ pieces and stepped the reach down to 256 (70 of 126).

Proven how: unit 398/0; h20 196/0 (new session e: each preset on gable and hip, saved, 0 t-junction points,
cheeks/crack/through checks, vbsp clean, the compiled BSP has no face corner mended by vbsp that the roof
without the dormer lacks; game-light shots h20e_11_*); h21 26/0 (new section 3: two rooms sharing a wall,
«Править» › «Вся комната» › «Убрать»: the neighbour keeps the wall and is closed, one undo step, Ctrl+Z/Ctrl+Y,
save → reopen with four walls in one room); h22 24/0 (new: the card at 1280×800 and 1600×900); text_fit
1280×800 and 1600×900 0 cut / 0 overlap; h3_open 17/0, h4_roof 20/0, h19_attic 26/0, carry_house 56/0,
mirror_parts 49/0.

Open:
- vbsp's own counter «edges added by tjunctions» is still 4–7 higher with a dormer (gable 54 → 58/61/58,
  hip 50 → 54/57/54) even with every dormer brush taken out of the file, yet no written face carries an
  extra mended corner (checked in the BSP faces). Where vbsp counts them is not found.
- Shading seam on the slope underside: not texture axes or the 4096 shifts (A/B with all shifts taken back
  into one period looks the same), planes, lightmap scale and smoothing are equal. What the attic frame
  shows at the hole's sides is the dormer's own ceiling in another plane. In game light the attic is dark
  (moon only), so the seam was not seen there; a baked-light look is still to do.
- Found, not fixed (core undo, editor.rs): after a save Ctrl+Z of a house edit is refused («блок N: его
  объект-владелец M уже убран из файла») — every rebuild gives the part a new func_detail entity and a
  save drops the old slot. h20 session e removes the dormer with Delete for that reason.
- Not run: Codex review of this round; scale 1.5 (by decision).

## HANDOVER 2026-12-02 — roof openings, ladder hatch, dormer, Alt wall height, turned plinth

Commits on `house` after 1934289: 72c2f50 (Alt height, Esc, keys panel), 456a54a (h20 + fixes),
14b2725 (turned-room plinth, shared plinth on brush delete, h21), faa0372 (roof hatch icon), this STATUS.

Done:
- Alt in «Строить» (Стена / Комната): height line from the foot, readout in metres, Ctrl — no grid step,
  release keeps it, Esc gives the height back (Alt ignored until let go), one undo step; keys panel
  states «Стена», «Комната», «Высота стен».
- Roof openings (window, hatch, dormer presets) and ladder hatch: drag to move (`move_hole` for the ceiling
  hatch, ladder goes with it), Delete fills in without the «Удалить: сначала выберите вещь» toast
  (`UiState.build_delete` → `kept_keys`). Openings keep their world place when a Room arrow moves a wall
  under the roof (room.rs). Dormer cheeks end square at the hole's back corners.
- `plinth::refit` works in a turned room's own axes (kept corners keep their saved points). A brush-tool
  delete of a room hands a shared plinth to the room still standing on it (follow.rs via `kept_alone`).
- Icons compared in the editor at 1.0 (`WF_ICONS=set_x`): act_roof_hatch → variant b (raised lid shows
  at chip size); act_roof_window, act_dormer, act_ladder_hatch stay a. At ~12 px the three slope icons
  are close to each other; the label carries the meaning.

Proven how:
- Unit tests 394 passed / 0 failed (2 ignored).
- `scripts/checks/h20_roof_openings.py` 83 ok / 0 fail: real input at 1.0, openings in their slope and
  through, no new slope t-junctions, dormer on the slope, ladder floor→hatch + func_useableladder + 2
  dismounts, pitch change / wall move follow, drag, Delete, undo, save → reopen, byte-stable re-save,
  vbsp++ rc 0, entities in the BSP, Alt height for wall and room.
- `scripts/checks/h21_plinth_turned.py` 14 ok / 0 fail (turned room arrow, shared plinth, reopen, vbsp).
- Reruns: h15 69/0, h16 39/0, h17 51/0, h18 17/0, h19_attic 26/0, mirror_parts 49/0, carry_house 56/0,
  h4_roof 20/0, h3_open 16/1 before the check fix below.

Review fixes (commit after 26d4087):
- Recipes: a bad `ho=` opening, or a bad slab hole / ladder entry, is dropped on its own; the roof or
  ceiling stays a part. Ladders are renumbered to the holes kept; `hatch::edge_of` refuses an empty or
  degenerate hole (no `% 0`).
- New or moved roof openings are checked (`roof::hole_check`): not fitting its slope →
  «Проём не помещается в скат», over another or pushing one out of the layout → «Здесь уже есть проём»;
  red outline (`GhostLines.bad`), nothing saved. Openings left unbuilt by a later pitch or size change are
  told on the roof card in «Править» with «Убрать непоместившиеся» (op `drop_roof_holes`, one undo step).
- Brush tool (follow.rs): copy, mirror, move and delete of a ceiling with a ladder hatch write its
  func_useableladder and dismounts again from the recipe (new tags per copy, old ones removed; a copy of
  the entities themselves is dropped). A ceiling let go as plain blocks keeps them as plain entities.
- Deleting a whole room (house tool or brush tool) keeps a wall the next room was built against: it goes
  over to that room (`room::kept_shared`), one undo step.
- h3_open `3e_arch_low`: a check problem, not the product (the frame shows the wall whole over the arch;
  it failed since the arch colour test was added on a dark map sky, one stone block against one other).
  The check now compares a patch over the crown with the same band on both sides: 17/0.
- Ladder markers: only the selected ladder is drawn through walls and roofs; the others are drawn with
  depth (ladder.rs).

Checks after the fixes: unit 397/0; h20 109/0 (new: refused drag/new/too long with red outline; the
card's «Убрать непоместившиеся» + undo; Ctrl+D, mirror, move of the house with undo/redo, save → reopen,
ladder entities counted and in their holes, tags unique, vbsp of that map and its BSP ladder); h21 17/0
(the shared wall stays, closed second room, undo/redo); h3_open 17/0; carry_house 56/0; mirror_parts 49/0.
Not covered by real input: the house-tool «Убрать» of a room with a shared wall (unit test only).
Known, not fixed: 8 dormer–slope t-junction points (vbsp patches them); faint shading seam on a slope
underside joint.

Not run: Codex review of this branch's diff; UI scale 1.5 (not checked by decision).

Next step: hand 72c2f50..HEAD to the merger; Codex review of roofhole.rs, hatch.rs, follow.rs plinth regroup.

## How built parts are stored

Every part (one straight wall for now) is its own `func_detail` brush entity. Its key `rh_part` says what it is:

    wall1 a=x,y b=x,y z=bottom,base,top t=12 mo=OUTER mi=INNER me=EDGE [g=GROUP] [o=kind,at,w,z0,h,arch[,leaf]|...]
    slab1 k=floor|ceiling p=x,y;... z=z0,z1 mt= mb= mr= [g=]
    roof1 k=gable|hip|shed|flat p=x,y;x,y;x,y;x,y s=SIDE z=ZB a=PITCH ov=OVER th=8 wt=WALL f=0|1 mr= mu= me= mo= mi= [g=]
    stair1 a=x,y b=x,y w=WIDTH z=bottom,z0,z1 mt=TREAD ms=SIDE [g=]
    fence1 k=rail|stake a=x,y b=x,y z=bottom,base h=HEIGHT m=MAT [o=at,w|...] [g=]
    ramp1 a=x,y b=x,y w=WIDTH z=bottom,z0,z1 mt=TOP ms=SIDE [g=]
    (a foundation is slab1 with k=found; a wall with battlements has bt=HEIGHT)

- The brushes are always made again from that line (`src/build/geom.rs`). An edit removes the old entity and adds a new one in one `apply_mixed` step, because edits.py does not record changed keys of an existing brush entity.
- edits.py writes `add_solid` with `entity` = all keyvalues, and owner_edits.py replays it as a new brush entity with the same keys. No Python change was needed.
- vbsp++ merges `func_detail` into the world and drops the entity: `h_vbsp.py` finds no `rh_part` in the BSP.
- A part without the key is an ordinary brush entity: the tool simply does not see it.
- A door, window or gate leaf is a prop with the key `rh_leaf` = `ax,ay;bx,by;at` (the wall's ends and the opening's place). Whenever a wall is written again its leaves are matched by that key: unchanged ones are left alone, moved ones replaced, gone ones removed, in the same undo step. vbsp++ drops the key (no warning, not in the BSP).

## Done

**Item 1, «Стена»** (93f04bd):
- Tool «Строить» (K): in both strip layouts, and in the palette.
- Drag on the ground draws a wall. The ghost shows the real textured brushes with an outline, and the cursor label shows length in m and units plus the angle.
- Clicks chain corners; clicking back on the first point closes the loop. Double click or Enter ends the chain. Esc drops the chain, a second Esc leaves the tool. A right click drops the drag or the chain; the context menu is off in this tool. Undo and redo end the chain. A drag that starts away from the chain's end is a wall of its own.
- Snapping, strongest first: ends and corners of built walls (a green marker, and the new wall takes that wall's base and top), the line of a built wall (blue, makes a T), 0/45/90° from the last point with the length on the grid, then the grid. Ctrl turns snapping off.
- Joints:
  - two walls at an end meet with a mitre on the bisector; each stays one convex prism, with no overlap and no gap;
  - a wall ending on another wall's line stops at its face (butt);
  - at three or more walls, the straight pair runs through and the rest butt against it;
  - below 25° the ends stay square;
  - neighbours are made again in the same undo step.
- Faces: mitre and butt faces, and the buried bottom, are nodraw. The outer and inner faces use the card's materials, mapped along the wall and carried on along a chain round corners. The top, free ends and reveals use the edge material. Scale is 0.25.
- Ground:
  - the top is level: base = ground at the first point, or the snapped wall's base;
  - the bottom goes to the lowest ground under the wall (sampled every 16 units on the axis and both faces), minus «в землю на»;
  - one brush per piece, no steps, because floors and openings need a level top.
- Card:
  - height, thickness and depth, each with ready presets (nothing to type);
  - three material slots that open the existing «Материалы» browser (`FaceUi.target`), which also shows recent picks;
  - level: «Этаж выше / ниже / По земле» (the working level is a plane for the cursor).
- A wall that would lie along another wall, or would come out degenerate, is refused while it is a ghost; the reason shows by the cursor.
- Control port: `house` op `info | wall | delete | settings | cancel | screen` (screen gives window positions of points, for checks).

**Item 2, «Комната», «Пол», «Потолок», «Этаж выше»:**
- «Комната»: drag (or two clicks) a rectangle and get 4 walls, a floor and a ceiling. They share one group `g=rN` and form one undo step. Checkboxes on the card turn the floor and ceiling on or off. The readout reads «7,32 × 6,10 м · 384 × 320 ед.».
- A side that already has a wall along it at the same height is left to that wall, so rooms side by side share walls. A side that only partly lies on a wall is refused, with the reason shown.
- Arrows on the middle of room walls, at the top: drag one to move the wall along its normal on the grid (Ctrl = free). The room's walls that end on it stretch, the corners of its floors and ceilings on that side follow, and openings keep their place in the world. All of this is one undo step.
- «Пол» and «Потолок»:
  - a click inside a closed loop of walls fills it (loops are found in the plan graph; T-joints split the walls);
  - the fill sits inside the faces, and a concave room is cut at its reflex corners into convex brushes (an L gives 2);
  - a drag lays a rectangle;
  - a second floor or ceiling in the same place is refused.
- Floor: top at base + 4. On the ground it goes 12 down with a nodraw bottom; on an upper storey it is a 4-unit board with the ceiling material underneath.
- Ceiling: 8 thick, its top flush with the wall tops, with the floor material on top.
- «Этаж выше» sets the working level to the last top. Walls and rooms on a level stand on it (bottom = base, no foot into the ground), and walls of different storeys do not joint with each other.
- New ops: `room`, `slab` (kind floor/ceiling; a,b or at), `move_wall` (ent, by). `info` also returns handles, grab and fill.

**Item 3, «Проём»:**
- Ready sizes:
  - Дверь 56×112;
  - Окно 40×48 at 48 above the floor;
  - Арка 64×120 with a round top;
  - Ворота 128×128 with a round top.
- On the card: width, height and «от пола», each with chips, and «Полукруглый верх».
- Hovering a built wall: the cursor's ray meets the wall's centre plane, so a hole already in the wall counts too. The ghost (the wall's new pieces as outlines) slides along the wall on half the grid (Ctrl = free), kept clear of the corners. The readout gives the distance left and right.
- A click cuts the opening: the wall is made again from piers, a sill or threshold, and a lintel. An arch gets wedges whose bottoms are chord planes. The neighbours' joints are made again in the same step.
- Hovering an opening outlines it. Dragging slides it along the wall. Delete fills it in, and the wall goes back to one brush when nothing is left in it.
- Ops: `opening` (ent, u, kind door/window/arch/gate, w, h, z0, arch), `move_opening` (ent, idx, u), `remove_opening` (ent, idx).
- Arches are rounder: up to 8 chords per quarter for openings wider than 96, fewer for narrow ones, each wedge at least 2 units high. The crown is closed: a unit test samples points above the curve, and h3 compares pixels over the crown with the wall beside it from outside, inside and low down. The «hole» in the earlier shot was the view through the opening over the far wall of a room with no ceiling.
- «Со створкой» (off by default; not for an arch): a leaf model stands in the opening and the opening takes its size. Models are from the content the map mounts (hammer_game mount.cfg), because players would see a missing-model error for anything else:
  - дверь `models/props/cs_italy/it_doora.mdl` (50×104);
  - окно `models/props/de_dust/du_window_6x8_shutters.mdl`;
  - ворота `models/props/cs_militia/sheddoor01.mdl`.
  The Gothic, Skyrim and niridious models from the catalogue are not mounted for the map, so they cannot be used. The leaf slides with the opening, goes when the opening is filled in, and is one undo step with the wall. A model built as a static prop is placed as prop_static, otherwise prop_dynamic. The `opening` op takes `leaf`.

**Item 4, «Крыша»:**
- Shapes: Двускатная, Четырёхскатная, Односкатная, Плоская. Pitch chips 25/35/40/45/55°, overhang chips none/8/16/32, «Заложить фронтоны». Materials: Кровля (default WOOD/SHINGLES004), Изнанка, Торец и верх.
- Hover a rectangular room of walls: the ghost shows the roof on the walls' top; a click builds it. R turns the ridge (for the single-pitch roof, the low side); in the build tool R no longer switches to «Линейка». A second roof on the same room is refused. A room that is not a rectangle is refused, with the reason shown.
- Slopes are 8 thick, lifted so their underside rests on the outer top edge of the walls. Ridge and hip faces are nodraw; eaves and verges use the edge material.
- Gable ends and the high wall of a single-pitch roof are filled with brushes over the wall ring, clipped under each slope, with the walls' outer and inner materials.
- Brushes: gable 8, hip 8, single-pitch 5, flat 1 (46/42/29/6 sides on the test map).
- The roof joins the room's group; moving a wall by its arrow drags the roof's edge with it, all in one undo step.
- Wall arrows now show only on the room under the cursor (or the one whose wall it is next to), so arrows of a neighbouring room no longer catch a press at a corner. The «Строить» kinds sit in rows of three, so the card keeps its width.
- Op: `house` `roof` (at, kind=shape, idx=side, by=pitch, w=overhang, floor=gables).

**Item 5, «Лестница», «Ограда», «Фундамент»:**
- The «Строить» kinds are now nine, in rows of three. Stairs and fences draw like a wall: drag, or two clicks; snapping to 0/45/90° from the start; a right click drops the drag; Esc backs out.
- «Лестница»:
  - drag from the bottom to the top end; rise chips 48 / 96 / «на этаж» (the wall height), width 32–96;
  - the steps are solid boxes, one brush each; riser ≤ 12 units. Engine step height: a player walks up 18 units without jumping (sv_stepsize 18), which the hint and card state;
  - a stair started on a floor or foundation starts on its top; on bare ground the steps go down under the lowest ground;
  - shallower than a 6-unit tread is refused while dragging («слишком круто…»);
  - the readout shows steps, riser, tread and length.
- «Ограда»:
  - «Жерди»: 6×6 posts at most 64 apart, plus two rails (posts + 2 brushes);
  - «Частокол»: stakes about 10 wide, their tops cut on alternating slants so they read as points, plus a binding rail on the inner side (about one brush per 10 units of length);
  - height chips 32–96; posts go under the lowest ground along the fence.
- «Фундамент»:
  - drag a rectangle: a stone block from under the lowest ground to its height (chips 8–48) above the highest ground under it;
  - materials STONE/STONEFLOOR002 on top and STONE/STONEWALL013 on the sides;
  - afterwards the working level is its top, so rooms and walls stand on it with no foot. A second foundation in the same place is refused.
- Ops: `house` `stair` (a, b, h=rise, w), `fence` (a, b, kind, h), `slab` with kind `found` (a, b, h).

**Map seams (t-junctions, BSP lump 39):** Widows Field uses 64 959 of 65 536 primindices.
- Parts keep their corners off the edges of neighbouring faces (`geom::RECESS` = 0.5):
  - wall pieces no longer stand back: since 2026-12-02 they are flush and meet corner to corner (see «Flush openings» below);
  - floor and ceiling corners are bevelled 0.5 (`geom::clear_corners`);
  - ceilings sit 1 under the wall tops;
  - a wall in a T at both ends (between two rooms) is 0.5 short at top and bottom;
  - gable fills skip the eave wedges.
- Two roofs over a shared wall both stop on its centreline (roof key `st=` lists those rect edges); the second roof rewrites the first.
- Cost on a copy of Widows Field (`h_cost.py`, full vbsp++, primindices):

  | Step | Before | After |
  |---|---|---|
  | foundation | −210 | −210 |
  | 2 rooms | +42 | +63 |
  | 2 doors + 4 windows | +201 | −33 |
  | 2 gable roofs | +255 | +69 |
  | stair | 0 | 0 |
  | 512 palisade | 0 | 0 |
  | whole house | +288 | −111 |

  - **The same house without the foundation:** the «+99» reported earlier (and in commit 0a1e4b9) was the table above with the foundation's −210 left out, not a measurement. Measured (`h_cost.py --nofound`): rooms +270, openings +303. At that point vbsp hits the limit (65 532, «t-junctions limit!»), and the later steps say nothing.

  - Vertexes: the palisade adds 416 (lump at 80 %).
- Where the generator's own patches sit (`bsp_tjunc.py --grid 2048` on the real build; it counts 57 165 of the lump on faces):
  - **by material:**
    - `WOOD/MILBEAMS003`: 15 432, mostly sides, then tops; the generated houses' timber frames.
    - `CS_ITALY/STONEWALL02`: 5 829.
    - `DARKSOULS/DS_BRICKS12` and `DS_BRICKS03`: 8 193 together.
    - `DE_CBBLE/OUTWALL01BMOSS`: 3 138.
    - `DE_PIRANESI/CASTLE02A`: 2 904.
    - `STONE/STONEWALL013`: 3 105.
    - `METAL/METALWALL061F`: 2 604.
  - **by place (2048 cells):**
    - the village cells x −2048…2048, y −12288…−8192 hold about 22 000, half of it milbeams003;
    - x 8192, y 8192: 5 364, of which 3 654 is milbeams003;
    - x −10240, y 12288: 3 741, castle02a;
    - x 10240, y −2048: 3 669, stonewall013 and ds_bricks12;
    - x 4096, y 10240: 3 294, metalwall061f.
  - Cutting the beams' Ts in the generator would free the most; that is the owner's call.
- **Built parts as world brushes instead of func_detail** (the same house, `to_world.py` variant): primindices +546 instead of −111; nodes and leaves +345, faces +608. func_detail stays.
- **Bare ground** (`h_cost.py --nofound [--sink 0]`): two rooms cost +270 with the 16-unit foot and +462 with none. The walls' outer faces meet the ground's world brushes and vbsp patches their joints. The house then overflows the lump (65 532, vbsp prints «t-junctions limit!»). On a foundation the same rooms cost +63, and the foundation itself −210, since it covers the ground faces. A house on Widows Field needs a foundation or the plinth (below).
- Card: «Швы карты: N %. Места примерно на … комнат или … крыш» from the last build plus `seam_cost` of parts since: wall/slab 6, opening 1, roof 40. The «Лимиты» primindices row shows the same estimate. Check: `scripts/checks/h_seams.py` (after `h_cost.py`).

**Review 2 (N09, N12, N13, N21):**
- **N12, ordinary brush tools on built parts** (`build::follow`, called from the brush move, turn, transform, drag, copy and delete):
  - a whole part moved or turned about the vertical takes its recipe and leaves along in the same undo step; its brushes move to a new entity with the new `rh_part`, and the selection follows;
  - a copy of a whole part is a part of its own at the new place;
  - a whole part deleted takes its leaves;
  - a whole part mirrored keeps its recipe too (see «Mirror of built parts» below);
  - anything else (part of a part, a tilt) leaves plain func_detail brushes with no recipe, and their leaves become plain props; the answer and the card say how many parts became plain blocks;
  - face and material edits keep the recipe, so a rebuild of that part brings back the recipe's materials;
  - check: `scripts/checks/h_follow.py`.
- **N13, the leaf tag carries the storey:** `ax,ay;bx,by;at;base`. The old three-field tag is still matched when its wall is rebuilt. `h_resave.py` builds a second room straight above the first, with a door at the same place, and checks that both leaves survive saving and replay.
- **N09, the opening tool goes by what is seen:** walls whose brushes are all hidden are skipped, and a wall with another visible brush in front of it is not picked. Check: `scripts/checks/h_vis.py`.
- **N21:**
  - every `h*.py` check exits 1 on a failure;
  - `h_vbsp.py` parses the BSP entity lump and checks the editor keys separately in the compile input and in that lump;
  - a prop_dynamic leaf does carry `rh_leaf` into the entity lump (reproduced), because `buildmodes.build` strips only `wf_edit`. Asked wf-rust for `buildmodes.compile_text` that strips `rh_*`; until then `h_vbsp.py` reports the keys in the compile input.

**«Цоколь», the plinth** (`build::plinth`):
- On by default in the «Стена» and «Комната» cards on the ground; chips 8 and 16 (top above ground), material slot «Цоколь» (stone).
- A room gets a `found` slab a ledge of 4 past its walls' outer faces: top = highest ground under the footprint + the chip, bottom = lowest ground − «В землю на». The room is built on its top as on a foundation (walls not sunk, the working level stays on the ground).
- A room touching an existing plinth takes its top if that is higher. When the two rectangles join into one, the old slab is replaced by the joined one in the same undo step; otherwise the new slab is trimmed against the old one.
- A free-standing wall gets a strip under it, t/2 + 4 to each side and 4 past its free ends; a wall ending on a plinth takes that plinth's top.
- Off: walls go into the ground as before, and the seam line adds «без цоколя: около N швов» (room 156, wall 36); on a map never built the line shows only that.
- Cost on a copy of Widows Field, the same house with no foundation (`h_cost.py --nofound`, primindices):

  | Step | Plinth 16 | No plinth |
  |---|---|---|
  | 2 rooms | −96 | +270 |
  | 2 doors + 4 windows | −33 | +303, lump full (65 532) |
  | 2 gable roofs | +72 | — |
  | stair | −12 | — |
  | 512 palisade | +132 | — |
  | whole house | +63 | overflow |

  The palisade has no plinth and still stands in the ground; on a foundation it cost 0. The checks about sunk walls (h1–h4, h_replay) turn the plinth off.
- Check: `scripts/checks/h_plinth.py [1.0|1.5]`.

**Item 6, «Править»** (`build::edit`), the tenth kind on the card:
- A click on a built part picks it and outlines it; the card shows that part's own values (height, thickness, materials; roof shape, pitch, overhang, gables; stair width and rise; fence kind and height; foundation height). A click on nothing drops it.
- A wall, stair or fence has handles: both ends (they snap like drawing), the middle (moves it whole on the grid), and for a wall the top (height). The ghost shows the result while dragging; a right click drops the drag.
- Changing a card value writes it into the part as soon as the field is let go; each change is one undo step, and after undo the pick finds the part again by its place.
- A part of a room: «Эта часть / Вся комната». The whole room takes height (walls, ceiling and roof move up together; refused if a storey stands on it) and materials for walls, floor, ceiling and plinth.
- Raising or lowering a foundation carries everything standing on it, rooms whole.
- «Убрать» or Delete removes the part, or the room.
- Ops: `house` `select` (ent, room), `edit` (ent, room, set = {a, b, height, thick, mats by card slot, shape, pitch, over, gables, width, rise, fence, fence_h, found_h}), `delete` takes `room`; `settings` takes `kind` by code; `info` gives `sel`, `ehandles`, `egrab`, `card`.
- Check: `scripts/checks/h6_edit.py [1.0|1.5]`.
- Holes in floors and ceilings (slab key `h=`, convex polygons; the brushes are the slab minus its holes, cut into convex pieces, slivers under a unit dropped):
  - a stair that rises through a floor or ceiling cuts a stairwell in it, in the same undo step: from where the head (80 clear) would hit its underside to the stair's top, 2 wider than the stair on each side;
  - «Проём» over a floor or ceiling cuts a hatch of the card's «Ширина» (across) and «Высота» (along), square to the slab; over a hole Delete fills it in. Whichever of wall and slab is nearer along the ray wins, so a hole can be picked while a wall shows through it;
  - ops `hole` (ent, at, w, h) and `remove_hole` (ent, idx); `info` lists each slab's holes;
  - check `scripts/checks/h6b_hole.py [1.0|1.5]`; vbsp++ on its map: exit 0, no problems, the ceiling with the stairwell is 4 brushes.
- «Считать стеной»: in «Править» a click on a plain world brush puts «Простой брусок» on the card.
  - A brush is adopted if it is a box with six faces, a level top and bottom, an upright rectangular plan, at most 128 thick, and taller than it is thick.
  - a–b run through the middle of the long side. Its long faces give the outer material (right of a→b) and the inner one; its top gives the edge.
  - Its foot stays where it was; its base is the ground at its middle when that lies between foot and top − 16.
  - The brush is removed in the same undo step (`Plan.drop_solids`), and the new wall is picked.
  - Ground, floors and anything lower than it is thick are not picked at all. Other refusals show the reason under a disabled button.
  - op `adopt` (ent = solid id); `info.plain` = {solid, refused}; check `scripts/checks/h6c_adopt.py [1.0|1.5]`.
- «Крыша» picks the room by marching along the ray: the first room it enters below its walls' tops (roofs are passed through, so a ray can go over a roofed room to the next one). The ground point looks through built walls and used to roof the room behind. Covered by the last case in h4_roof.
- Checks enter «Строить» via `group:build` + `tool:Стена` (integration's tool row); the kinds are `seg:<name>` on the card.
- Item 7 (expert mode), first piece — exact ends:
  - In «Полный» (`BuildUi.expert` = !simple, set by ui.rs before the card), «Править» on a single wall, stair or fence shows «Точно»: x and y of A and B (`build:end:<a|b>:<x|y>`).
  - The value goes out like the other card fields: once the field lets go and the mouse is up (`Vals.ends` → `EditSet.a/b`).
  - A wall end moved alone (field or handle) takes along the walls that meet it on the same level, so a corner moves as one. A neighbour left shorter than 8 is refused.
  - `info.card.ends` and `info.card.expert`; check `scripts/checks/h7_exact.py [1.0|1.5]`.

**Item 8, lessons «Дом с комнатами, улица и дорога» and «Мини-замок»** (stock materials only):
- Recipes added (all changed by «Править», all one undo step):
  - **Зубцы** (`wall1 … bt=H`): a wall field, merlons 24 wide with 16 gaps, recessed 0.5. A wall up to 20 thick gets full-thickness merlons; a thicker one gets an outer parapet (35 % of the thickness, 8–16), so a walkway is left behind it. Checkbox with 16/24/32 on «Стена», «Комната», «Башня», «Арка», and in «Править» for a wall or a room. Thickness chip «с ходом» = 64.
  - **«Башня»**: press at the centre, drag the radius. Круглая (12 sides), Восьмигранная, Квадратная; «Пол», «Площадка наверху». It is a group of ordinary walls and slabs (`tower.rs`, `ring_of` reads radius and sides back), so doors, battlements, stairwells and arrows work as on a room. «Править» → «Вся комната» on a tower: shape chips and «Радиус»; openings move to the nearest new wall.
  - **«Арка»**: a free-standing wall with one round-top opening between two piers (chips 16–48).
  - **«Клин»** (`ramp1 a= b= w= z=bottom,z0,z1 mt= ms=`): drag from the low end; rise chips 16/32/48/96/«на этаж», width 16–128. The readout gives the slope; past 45° it warns that a player slides. One brush on a floor, 5–6 sides.
  - **Калитка** in a fence (`fence1 … o=at,w|…`): «Калитка» on the «Ограда» card, a click on a fence cuts a 48 gap, a click on a gap fills it. The fence is picked by the cursor ray at its mid height. A fence moved by its ends keeps its gates in proportion.
  - **Ограда round a yard**: clicks chain fences post to post; a click on the first post closes and ends the chain. Each fence follows the ground.
- **«Дом целиком»** (`house.rs`): size from three plan tiles (Маленький 4,9×3,7 м, Средний 7,3×4,9, Большой 9,8×6,1) and 1–4 rooms from tiles; roof shape; «Двери и ставни». The ghost follows the cursor, R turns the front, a click puts down rooms, the doors between them, the front door, windows on outside walls of 112+ and a roof per room, as one undo step. The normal ops are staged on a copy of the parts, so everything is an ordinary recipe for «Править».
- **«Копия дома»** («Править», on any part of a house): the whole house (groups joined by shared walls or plinths, plus loose stairs, wedges, walls, roofs and slabs inside its box) follows the cursor; R turns it by 90°; a click puts it down with fresh groups. Ctrl+D / brush copy of a room now also gets fresh groups (`follow.rs`), so a copy is edited apart from the original.
- Fixed on the way: a roof on the second of two rooms sharing a wall took a group of its own (the shared wall belongs to the first room); it now takes the group of most of its walls.
- The four new kinds are on the card, not in the tool strip: with them the strip ran past the viewport over the card.
- Checks: `scripts/checks/h8_castle.py [1.0|1.5]` (26 checks) and `h8_house.py [1.0|1.5]` (19 checks) pass at both scales; vbsp++ on all four maps: exit 0, 0 problems. h1–h7, h_follow, h_plinth rerun at 1.0: all pass. Unit tests in `build::` pass (24).
- Not done: one roof over an L-shaped house (it stays two roofs stopping on the shared wall); a round tower is 12 flat walls, not a true cylinder; no spiral stair in a tower (a straight stair cuts its hatch in the deck).

**Storage when parts switch between func_detail and world geometry** (decision for the lead, not built):

| Option | How | Cost |
|---|---|---|
| A. Recipe only on the func_detail entity (today) | «В мир» on a built part releases it: plain world brushes, recipe gone, notice on the card | Nothing new. The part can no longer be changed by «Править». |
| B. Keep built parts func_detail; «В мир» not offered for them | The 6c button is disabled on a built part with the reason | One check in the 6c tool. Measured: the same house as world brushes costs +546 primindices instead of −111, faces +608, so world brushes are worse for Widows Field anyway. |
| C. Editor-only point entity next to the brushes | `info_null`-like entity holds `rh_part` and the ids of its world solids | New entity kind, ids must follow every renumber (copy, replay by owner_edits), vbsp must drop it; a lost link turns the brushes plain without notice. About 2–3 days with checks. |
| D. Solid-level editor data (visgroup per part or the solid's `editor` block) | The recipe rides in the VMF solid | Hammer++ shows a visgroup per part; edits.py and owner_edits must carry the `editor` block through add_solid; unclear whether vbsp++ keeps quiet. About 2 days plus Python changes on wf-rust's side. |
| E. Sidecar file `map.vmf.rh.json` keyed by solid id | Recipes outside the map | Breaks on any replay or rename; has to travel with the map. Not recommended. |

Recommendation: B, with A as what «В мир» does if the owner still wants it for a single part.

## Checks

- `scripts/checks/h1_wall.py [1.0|1.5]`: all real input, on a sealed test map under `scratchpad/sbhouse`. 19 checks pass at WF_SCALE 1.0 and 1.5: drag, chain, closing, right click, Esc, a T, Ctrl+Z, Ctrl free ends, a slope, browser pick, save, reopen. Shots in `sbhouse/shots/h1_10_*`, `h1_15_*`.
- `scripts/checks/h2_room.py [1.0|1.5]`: 23 input checks pass at both scales: room, undo/redo, arrow move and undo, shared wall, right click, L-shaped floor and ceiling fill, a refused duplicate, a storey, save and reopen. vbsp++ on its map (24 parts): exit 0, no problems.
- `scripts/checks/h3_open.py [1.0|1.5]`: 12 input checks at both scales: door, window, ghost sliding, near a corner, drag, undo/redo, Delete, arch, save and reopen. vbsp++ on its map: exit 0, no problems.
- `scripts/checks/h4_roof.py [1.0|1.5]`: 15 input checks at both scales: four rooms; gable, hip, single-pitch, flat by clicks; R turns the ridge; duplicate refused; wall arrow carries the roof; one undo; save and reopen. vbsp++ on its map: exit 0, no problems.
- `scripts/checks/h5_site.py [1.0|1.5]`: 20 input checks at both scales: foundation and level, room on it, undo, a stair from a floor up 144 in 12 steps, the step-height hint, the too-steep refusal, the readout, a ground stair by two clicks, rail fence (7 brushes), right click, palisade by clicks, save and reopen. vbsp++ on its map: exit 0, no problems; brushes: stair 12 (72 sides) and 4 (24), rails 7 (42), palisade 27 (162).
- `scripts/checks/h_replay.py`: on a sandbox copy of Widows Field (WF_EDIT_* in sbhouse), build a room and a wall, save through edits.py, then replay with owner_edits.apply_text. Result: 7 add_solid records, each with rh_part in its entity; 7704 brushes, the same as the saved copy; nothing stale; the replayed map opens with the same 7 parts.
- `scripts/checks/h_vbsp.py <vmf>`: vbsp++ into `sbhouse/vbsp`. On the room plus the slope wall: exit 0, no leak or bad-brush lines, 1 brush and 6 sides per wall.
- Unit tests in `build::geom`, `build::room`, `build::roof` and `build::parts`: mitre, T, door and window splitting, arch wedges, closed room, diagonal, key round trip.
- `scripts/checks/h3b_leaf.py [1.0|1.5]`: 11 input checks at both scales: leaf off by default, door with a leaf cut to the model, the leaf in the opening, window leaf, dragging the door carries its leaf and one undo puts both back, Delete takes the leaf, a plain door has none, save and reopen. vbsp++: exit 0, no warnings, no `rh_` in the BSP.
- `scripts/checks/h_resave.py`: three sessions on a sandbox copy of Widows Field through edits.py. Session 1 builds a room with a door and its leaf; sessions 2 and 3 move a wall and the door. The owner edits file stays at 1 `add` + 9 `add_solid` every time, with no remove or replace records; the replay gives the saved brushes (7706) and the same parts and leaf.
- `scripts/checks/h_stats.py [1.0|1.5]`: statistics list built parts by kind and their brushes; the limits estimate names their parts, brushes and sides, which are already inside the brush and side counts; the leaf counts as a static prop; clicking the limits line selects exactly the built brushes.
- Engine limits: `limits::scan` counts `doc.solids()`, so built brushes are in the counts; it also returns `built` (parts, brushes, sides), shown as a line in «Лимиты движка». «Статистика карты» → «Мои правки» lists built parts by kind with their brushes. Parts are found by `rh_part`, so they show after reopening too.

## One roof over an L-shaped house (2026-11-30)

- A click with «Крыша» on a room that makes an L with a neighbouring room (shared wall, same wall top, neither roofed) puts one roof over both; a room whose own walls make an L gets it the same way. `room::l_union` finds the outline of the two rectangles (a six-corner one only; two rooms in a row, a T or a U keep a roof per room as before).
- Gable: the wider wing's roof runs its full length, the narrower one runs into it and ends on the two valleys where its slopes go under the wider wing's slope (`roof::l_slopes`). Equal pitches make every seam a vertical plane over a straight line, as on a hip; the gable fill follows the slopes over the outer walls. With equal wings R picks which runs through (`side % 2`). Flat: two slabs. Hip and single pitch on an L are refused with the reason.
- Unit test `l_roof_covers_once_and_meets_at_seams`: four L outlines, both R choices; every point under the eaves is under exactly one slope and the surface has no step. Check `scripts/checks/h10_lroof.py [1.0|1.5]` (16 checks) passes at both scales; vbsp++ exit 0, 0 problems; shots `sbhouse/shots/h10_10_*`, `h10_15_*` (low from outside, the inner corner, the valley from above, the underside from inside). h4_roof at 1.0 and 1.5, h8_house, h2_room, h9_ground pass on the same build.

## Exact state and next step (2026-11-30, afternoon)

- Branch at 579ff33 = 3c4d34c (B6-06, level chip, woodfloor005a, h8_face 24-px drag) merged with integration e2a624b; compiles. Not yet handed to wf-merge.
- Proven before the merge: h12_steep 0 fails at 1.0 and 1.5 (8 before the fix), h13_level_chip 0 at 1.0 and 1.5 (fails before), shots looked at. On the merged build a run of h12 1.5, h8_face 1.0/1.5, h13 1.5, h12 1.0, h5 1.0, h11 1.0, h9 1.5 was started in the background; its result is not read — treat as not verified.
- Next: (1) merge integration 9e67dde (GPU slots) and wrap the Popen in sbhouse/hlib.py with `ownport.start(lambda: subprocess.Popen(...), tag)` (import ownport from scripts/checks); (2) rerun only h12, h13, h8_face at 1.0 and 1.5 plus h5, h9 1.5, h11 one at a time; (3) hand the branch to wf-merge with the h8_face verdict (check, not product: b1580a9 counts a grip drag from the press point, 6 px is under half a grid step); (4) draft build of a lesson-1 house with sky_day01_01 to confirm no shine on the floor; (5) then «Калитка» as a fence kind and «Зубцы» on the ghost/hint.
- sbhouse pruned to about 1.5 GB (cost sandbox and old exes removed).

## Tester findings, batch 6 (2026-11-30)

- **B6-02, stairs to a door.** A stair dragged up to a wall ends at its outer face, its top step level with a door's threshold (`door_sill`: openings with sill ≤ 48 and height ≥ 64, the top end within 72 of the face and 24 of the door along the wall). Check `h11_door_stair.py`; fails on the build before.
- **B6-11, fence on a slope.** The recipe keeps the ground every 32 along the fence (`gz=`); each post goes 12 into the ground under it and stands the fence's height over it; rails and the palisade's binding run sloped, broken where the slope changes. Flat ground and storeys keep the old flat fence. `h9_ground` checks every post (bottom in the ground, top at least ¾ of the height above it), with a long fence dragged up a 128/512 slope; 2 failures before, 0 after at 1.0 and 1.5.
- **B6-06, steep site.** A room, tower or «Дом целиком» on the ground whose ground falls more than 96 (1,8 м) under it is refused: «здесь крутой склон: земля под домом падает на N м …». From a fall of 32 on, the card shows «Склон» with «Выровнять площадку под дом» (`build:level_site`, op `level_site`): the ground under the footprint and 32 around it goes to the middle height, easing back into the slope over max(128, 2 × fall); one undo step. Walls and fences are not refused (fences follow the ground). Check `h12_steep.py`.
- **Working level in sight.** While a level is on, the bottom-left corner of the 3D view says «этаж на высоте N м» with «На землю» (`build:level_chip_ground`), in both modes; the card's button is «На землю» too. Check `h13_level_chip.py`.
- **Default materials without `$envmap`.** Of the generic set only the floor carried one (woodfloor008a: `$envmap env_cubemap` with `$normalmapalphaenvmapmask`, which in a draft build without cubemaps shows as a shine); it is now woodfloor005a, plain LightmappedGeneric. The Widows Field set still has woodfloor007a (also `$envmap`); left as it is until the lead says otherwise.
- Found on the way, not mine to fix: a pick ray running exactly along a terrain mesh edge (camera straight down a vertex column) can miss both triangles (`pick.rs` `tri_hit`), so the build tool says «наведите на землю» on that one pixel line.

## Built in the air on a new map (2026-11-30, evening)

- **Cause.** The working level (`BuildUi.level`, set by «Этаж выше» or by a foundation) outlived the map: it was never cleared when another map opened, nor when undo took away what it stood on. With a level set, `raw_point` intersected the cursor ray with the plane at that height and nothing else, so over the sky (camera below the plane) it still gave a point, the ring was drawn in the air, a drag over the sky built there, and every part got `upper` (no plinth, bottom = base). In simple mode the card showing «этаж на высоте N» is not on screen. The owner's map has both rooms at base 183 (`z=183,183,327`), the ground under them is 0. Reproduced in h9_ground part A on the build before the fix: level 160 from the first map, a drag over the sky builds a room at 160.
- A second fault found by the same check: a room started on the corner of a room with a plinth took `upper` from it (its walls have bottom = base), so it got no plinth and its own walls hung 16 units over the ground.
- **Fix** (`build/mod.rs`, `build/house.rs`, `ui/build.rs`):
  - opening another map clears the level, `last_top`, `last_base` and the chain;
  - the level counts only where something holds it: `holds(p, z)` looks for the top of a built part, a floor or the ground at that height within 24 units of the point (`level_at_point`); the plane hit is used only there and only when the camera is above it; everywhere else the tool goes to the ground. This applies to the cursor, `start_level`, the room/fence/stair/wedge/foundation/tower ops, «Дом целиком» and «Копия дома»;
  - no ground under the cursor (sky, past the map's edge): the hint says «наведите на землю», no marker, a press does nothing;
  - the marker gets a dashed line down to the ground and the hint «над землёй N» whenever the start is above it;
  - joining a room with a plinth: `upper` only for walls not on a plinth, so the new room's stretch of plinth joins the old one at the same top;
  - slope rule on the card (`build:slope`): with a plinth, its top goes over the highest ground under the part and its bottom under the lowest; without one, a room or tower floor goes by the highest ground, a wall stands at its first point and digs down to the lowest. The plinth row is shown whether a level is set or not.
- **Check** `scripts/checks/h9_ground.py [scale] [exe]` (160 checks), using `relief.py` to rewrite displacement cells of a «Новая карта» map into raised (+96), lowered (−80) and two sloped squares. Every part's underside is probed along its footprint against the known ground and the other parts' tops, and against the editor's own `gap` probe; roofs on wall tops; room floors not under the slope; save and reopen with the same heights. On the build before the fix: 18 failures, among them «Новая карта» level 160 and a room built over the sky. After: 0 failures at 1.0 and 1.5. vbsp++ on both maps: exit 0, 0 problems. Shots: `sbhouse/shots/h9_10_*`, `h9_15_*`, before the fix `shots/prefix/`.
- **All house checks now assert where parts stand**: `scripts/checks/onground.py` (`stands(ed, check, label)`) is called before saving in h1–h8. The earlier checks only asserted that parts appeared with the right count, kind and recipe fields; they started on a test map with no level set and never opened a second map, so neither fault could show.
- New control ops for checks: `house op=ground_z` (the ground under points, built parts left out), `op=gap` (air under a part at points), `op=ray_at` (what the tool takes as the ground under window positions).

## «Проём» in any block (2026-12-01)

- **Where:**
  - «Проём…» on the block card next to «Материал и текстура…» (`brush:cut`);
  - in the bar over selected blocks (`bar:cut`, new `ui/extra.rs::brush_bar`, shown with the float-bar setting);
  - in the command search: «Проём в стене: прямоугольник, арка, круг, овал» (`tool.cutout`).
  - All three open the tool `Tool::Cutout` (`src/ui/cutout.rs`). The control port takes `tool name=cutout`.
- **Tool card:**
  - shape: Прямоугольник / Арка / Круг / Овал (`cut:shape:<code>`);
  - for round shapes, sides: «само», 8, 12, 16 or 24 (`cut:sides:<n>`);
  - «Готово» (`cut:done`);
  - a «Своей формой» section that explains «Вычесть» and has its button (`cut:subtract`).
- **Drag on an upright face of a block:**
  - Green outline on both faces while dragging. The cursor label shows the shape, size in m and units, and height above the wall's bottom.
  - On the grid; Ctrl turns snapping off. A circle stays square.
  - The hole is kept 4 units inside the wall. A bottom within 4 units of the wall's bottom goes right down to it, as a door.
  - A right press drops the drag, Esc leaves the tool; the context menu is off in the tool.
  - On release: brush op `cut_add` (normal, two corners on the face, shape, sides) cuts it through.
- **Geometry** (`src/cutout.rs`):
  - The hole outline is a convex polygon with whole-unit corners.
  - Circle and oval: corners at half steps, so top, bottom and sides are flat. They are pushed out by 1/cos(π/n) so the flat sides lie on the box dragged.
  - Arch: a rectangle under a half ellipse (rise = min(half width, height)).
  - «Само» sides: the fewest multiple of 4 between 8 and 24 that keeps the curve within 1.5 units of the true one. That gives 64 → 12, 96–128 → 16, 256 → 24.
  - Each piece the hole touches is split by upright planes square to the wall: left of the hole, right of it, and one column per sloped or flat edge on the far side of that edge. That makes sides + 2 convex pieces at most, then neighbours that merge into one convex brush are merged.
  - Pieces under 0.5 cubic units are dropped, a piece under 1 unit thick refuses the cut.
- **Finish:**
  - Faces on the old faces' planes take the material and axes of the old face they cover (`dress`). A wall face with mixed finish where a new face would straddle it is refused.
  - Faces in the hole take the wall's edge material: existing reveals first, then the top, then the ends, never a tool texture.
- **Reading holes back:** no extra keys in the VMF.
  - The pieces of one slab (same owner, same thickness, touching) are cut at mid-thickness. The 2D hull minus the pieces gives the holes; a gap open to the top or the sides is a notch, not a hole.
  - The hull is checked by volume.
  - The hole's shape and sides come from the outline (`classify`).
- **Card «Проёмы»** (one list for box walls and for walls with round holes): «круг · 1,83 × 1,83 м», then:
  - ◀ ▶ ниже выше, «Заделать»;
  - ширина / высота / от пола fields, applied on release or Enter;
  - sides 8/12/16/24 for round ones.
  - Box-only walls keep `openings.rs` (`hole_move`, `hole_fill`, new `hole_size`). Any other wall goes through `cut_move`, `cut_fill`, `cut_size`, which rebuild the wall from its hull and its other holes.
  - Each is one undo step.
  - A cut on a part made with «Строить» makes it plain blocks, as «Вычесть» does, with the card notice.
  - With the pieces of a wall with holes selected, «Вычесть»/«Поменять» and the red cutter are hidden.
- **Check** `scripts/checks/cut_shapes.py [scale] [look]` on a new map, through real input, one 256×16×192 block per shape with brick outside and plaster inside:
  - each of the three ways in;
  - a drag on the face;
  - one undo step;
  - pieces valid, convex, whole units, ≥1 thick;
  - 3072 sample points: none in the hole, one elsewhere;
  - outer finish unchanged; hole faces in the edge material;
  - Ctrl+Z gives the block back byte for byte; Ctrl+Y;
  - right press cancels; a drag off the block stays 4 inside;
  - ▶ moves the circle 16, the width field makes it 128 wide, «Заделать» fills the oval;
  - save → reopen lists the same openings;
  - vbsp++ quiet.
  - Results: 78 passed, 0 failed at 1.0 and at 1.5; at 1.25 the tool card, the drag label and the card fit (shots looked at). s6c18 passes at 1.0 and 1.5 (49), s6c17 at 1.0 (29), 199 unit tests pass.
- **Walls at an angle** (2026-12-01, later):
  - A hole goes through along `d`, the whole-unit level direction nearest the wall's normal (components up to 64; on a wall along an axis, the normal itself). `t`, along the wall, is square to `d`.
  - Every plane the cut adds goes through whole-unit points: a hole corner's (x, y) on the line along `d` at its u, its z, and that point plus `d`. Corners are moved along the wall to the nearest u such a point has (`Frame::snap_u`, `fit`). At 45° that is within 0.36 unit, at 30° and 17° within a few hundredths.
  - The block's own sides are kept exactly as they were. A rotated block keeps its rotated, fractional planes; the corners of the pieces are fractional there, because they are where those planes meet.
  - Where a shape cannot keep its corners on such points without denting, the cut is refused: «На косой стене проём такой формы ровно не вырезать — сделайте его побольше или выберите меньше сторон». The same guard sits in `cut_piece` before any plane is made.
  - The volume check uses the length through the wall along `d` (`Frame::through`).
  - Fixed on the way: `hull2` now drops repeated corners before sorting. On a 45° wall, the same corner from two faces could differ in the last digits and collapse a section.
  - Card size fields show whole units.
  - Unit test `holes_in_turned_walls_stand_on_whole_unit_planes`: 45°, 30° (26:15), 17° (245:75) and both axes, four shapes each. It asserts whole-unit planes, valid pieces, volume, sampled union, and read-back.
  - Check `cut_shapes.py` adds twelve blocks turned 45°, 30° and 17° with brush `rotate`, one per shape, then drags on each through real input. It asserts: one undo step; the card lists the shape at the dragged size; every added plane on whole-unit points; valid convex pieces; sampled union; outside finish unchanged; Ctrl+Z exact (17° oval); ▶ moves the 30° circle 16 along its wall; save → reopen lists all; vbsp++ quiet.
  - Results: cut_shapes.py 172 passed, 0 failed at 1.0 and at 1.5 (frames looked at: 17° drag, 45° arch, 30° circle moved, 17° reopened at 1.5); vbsp++ 0 problems; 205 unit tests pass. The refusal for a shape that would dent is not reached by these sizes and was not driven through the editor.
- **Square through thick walls** (2026-12-01, evening):
  - The through direction `d` is now the exact whole-number direction of the wall's normal when it has one with components up to 1024. The search runs over every denominator to 1024 and keeps the smallest exact pair. Otherwise it takes the nearest such direction.
  - `Frame::shift()` is how far the hole at the back face lies from the hole at the front: thickness × tan of the angle between `d` and the normal. `plan_add` and `plan_edit` refuse at half a unit or more: «Стена стоит под таким углом, что проём в ней вышел бы косым — поверните стену на ровный угол (например, кратный 5°) или сделайте её тоньше».
  - With the old 64 limit, a 256-thick wall with normal (128, 1) went through along (64, 1), 2 units off at the back. Now it goes along (128, 1), with no shift.
  - Twelve random turned walls 16, 64 and 256 thick, written with thousandths as a free turn writes them, come out at 5e-7 to 2.4e-4.
  - A wall exactly 256 thick plus rounding is no longer refused (`MAX_THICK + EPS`).
  - Unit test `a_hole_runs_square_through_turned_walls_of_any_thickness`. It measures the shift at the back face from the planes the cut wrote, against the prediction, and checks the old (64, 1) case comes out at 2 units.
  - `cut_shapes.py`: one 256-thick block turned 23° with a circle; every turned block's added planes are checked for the shift between the front face and the back face; Ctrl+Z on the thick one.
  - Results: cut_shapes.py 193 passed, 0 failed at 1.0 and at 1.5 (largest shift 0.0001 across 256, 0.0000 on the 16-thick blocks; frame of the 23° thick block looked at); vbsp++ 0 problems; 208 unit tests pass.
- **Blocks turned with «Повернуть» keep fractional sides.** `brushedit::transform` (src/brushedit.rs, free turns: `free_turn`, `corner_points`, `tf_points` with 4 decimals) writes each side through three of its face corners, turned and rounded to 4 decimals. gen/owner_edits.py (`transform_solid_text`, `corner_points`) replays the same moves and must give the same text, because later edits find brushes by hash.
  - Snapping those corners to whole units is not a small or safe change there.
    - Each side is defined by only three of its corners; rounded on their own they tilt the sides by up to about 1/256. Opposite faces stop being parallel, a thin block can lose a face, and a wall stops being one slab for «Проём».
    - It changes the text the Python replay must produce, so recorded owner edits after a turn would no longer match.
  - The safe fix: snap the turn, not the corners.
    - Turn to the nearest whole-number direction (a, b) and write each upright side through whole-unit points along it, as the cut does. Opposite sides then stay exactly parallel and every plane is whole-unit; only the corners stay fractional.
    - Change both brushedit.rs and owner_edits.py together (anchored patch with a copy before), and offer it as the default turn with Ctrl for the exact angle.
- **A shape chip lost on a busy machine** (2026-12-01, night). In the merge gate the 30° block got a circle instead of a rectangle.
  - Cause: egui counts a click only when the button comes up within 0.8 s of the press, by its own frame clock. One slow frame between press and release (a loaded machine) turns the click into nothing, and the old shape stays. A user's click is lost the same way. The layout is not the cause: the chips stay at the same place on every frame after «Проём…» (measured frame by frame under a cargo build).
  - Reproduced: a press held 1000 ms on a chip left the old shape; 0 and 300 ms took it.
  - Fix: the shape and «Сторон» chips, «Проём…» on the card and on the bar over the selection act on the press itself (`ui::cutout::taken`). Other buttons in the editor still use egui's click; the same could hit them (a ux matter: egui `max_click_duration`, or acting on press).
  - `cut_shapes.py`: «Проём…» pressed once, no retry; it waits until the editor reports the tool on and asserts it. Every shape is picked by `pick_shape`, which waits for the editor to report that shape and asserts it before the drag. The 30° rectangle is picked with a press held 1000 ms.
  - Results: cut_shapes.py 219 passed, 0 failed, 3 times at 1.0 and 3 times at 1.5, each while a cargo release build ran at below-normal priority on 4 jobs (frame of the 30° circle moved at 1.5 looked at).
- **Not yet:**
  - a block without a parallel back face, or thicker than 256 units, is refused («Этот блок толще 256 ед. или это не простой блок»);
  - a sloped face, a displacement, or a hole across the joint of two separate walls is not supported;
  - a round hole on a «Строить» wall turns it into plain blocks, so its card no longer edits it as a wall.

## Missing pieces (2026-12-01)

**Ladder** (`src/ladder.rs`, `src/ui/ladder.rs`):
- `func_useableladder` (base.fgd) with `point0`/`point1` = the player's feet at the bottom and top, a hand (17 units) off the wall, and an `info_ladder_dismount` (`target` = the ladder's name) in front at the bottom and behind the top face. Chosen over the brush `func_ladder`: two points are what a beginner drags, and the editor can trace the player's box at them the way the engine does.
- Found at: the block card «Приставить лестницу…», «Строить» → «Ещё: Приставная лестница», the command search («Приставная лестница»). Drag up a wall from the bottom (grid; Ctrl free; the wall's top pulls the end); a click on a ladder model (a prop whose model has «ladder») fits the climb in front of it.
- Shown: the climb line with arrows, the player's box at both ends, pink rings where he steps off; the ghost is green / orange (warning) / red (refused). Warnings: nothing to step onto at the top, cramped at the top, the path goes through a block (with its height). The ladder's card: height, the same warnings, «Убрать лестницу»; «Что происходит» has «Когда залезли / слезли», others can «Включить / Выключить» it.
- One undo step each. Moving the ladder moves its points and step-offs; deleting it deletes them; a copy (Ctrl+D, paste, a row) gets its own name, shifted points and its own step-offs (`ladder::follow`, called by `editor::apply_full` / `apply_mixed_stroke`).
- Check `scripts/checks/ladder.py [1.0|1.5]`: passes at both. Wall drag, undo/redo, the thin wall warning, the blocked warning while dragging, right press drops, card marks, move follows, Ctrl+D copy, model fit, remove + Ctrl+Z, save (only gains), reopen, draft BSP has the ladders with their points and the step-offs aimed at them.
- Not proven without the game: that the player actually gets on with W/E, climbs and is put down at the step-offs.

**Invisible wall** (`MechReq::Clip`, `ui/mech.rs` `clip_block`, `layers::Layer::Helpers`):
- A selected block's card, section «Невидимая стена»: «Сделать невидимой: только игроков» (`tools/toolsplayerclip`) or «…: игроков и NPC» (`tools/toolsclip`) on every side; on such a block the chips switch who it stops and «Сделать видимой» gives back the «Блок» material. One sentence: not seen in the game, cannot be walked through, bullets and thrown things pass. `tools/toolsclip` was chosen for «игроков и NPC» over npcclip+playerclip: one texture, and the BSP has both PLAYERCLIP and MONSTERCLIP contents for it.
- «Блок» tool: «Невидимая стена здесь» with the same two chips draws one directly (the material picker is hidden then).
- Drawn see-through like zones (clip faces are no longer skipped in `scene.rs`), picked by a click. New layer «Невидимое в игре: стены и зоны» (`helpers`) holds clips and zones: the card's checkbox «Показывать в редакторе невидимые стены и зоны» and the «Слои» menu hide them; hidden, they are not picked or hovered. Ground probes (`Brushes::ground_z`) now pass through zones and invisible walls: nothing stands on them in the game.
- Check `scripts/checks/clip.py [1.0|1.5]`: passes at both. Card → players, undo/redo, players and NPC, click pick, hide (not picked) / show, «Блок» draw, «Сделать видимой», save (only gains), reopen, draft BSP brush contents: one PLAYERCLIP-only brush and one PLAYERCLIP|MONSTERCLIP.
- Not proven without the game: that players and NPCs really stop at it and bullets pass.

**Breakable** (`func_breakable`, mech key `break`, `ui/mech.rs` `breakable`):
- The block card's «Механизм» row has «Ломается». What it is made of is guessed from the textures (glass/window → стекло, metal → металл, wood/plank/crate → дерево, concrete/brick/plaster → бетон, stone/rock → камень), with a first strength to match.
- Card «Ломается»: «Из чего» (стекло, дерево, металл, бетон, камень, плитка потолка = `material` 0, 1, 2, 4, 8, 5), «Прочность» in words (с одного удара 1, от нескольких ударов 40, крепкий 150, очень крепкий 600 = `health`) plus the exact number, one sentence of what happens in the game, «Сделать похожим на стекло» for glass that does not look like glass (`glass/glasswindow007a` on every side, one undo step), «Показать, как разобьётся» (the block flies apart in eight pieces in the view, coloured by material). «Что происходит» has «Когда разбили» (OnBreak) and «Когда ударили» (OnTakeDamage); others can «Разбить» it.
- `func_breakable_surf` is not offered: it needs exactly one glass face on a four-sided flat block with every other side nodraw, otherwise the compile rejects it or the glass misbehaves; `func_breakable` with «стекло» shatters with glass sound and shards on any block shape.
- Check `scripts/checks/breakable.py [1.0|1.5]`: passes at both. Card → «Ломается» (stone guessed), undo/redo, «стекло», the glass look, «с одного удара», «Когда разбили» → lamp → «Включить», the break preview frame, save (only gains), reopen, draft BSP has the func_breakable with its brush model, material 0, health 1 and OnBreak → the lamp.
- Not proven without the game: the sound and pieces, and how many hits each strength takes with GMod weapons.

**Lift and drawbridge** (mech keys `lift`, `bridge`; `ui/mech.rs` `lift`, `bridge`, `end_grip`):
- The block card's «Механизм» row has «Лифт» and «Подъёмный мост»; the mechanism is told apart by `rh_mech`.
- «Лифт» is a `func_door` going up (`movedir -90 0 0`, `wait -1`, Toggle only, no use or touch). `func_movelinear` was not taken: it has only Open/Close/SetPosition, so one button cannot send it either way. `func_tracktrain` was not taken either: it needs `path_track`s and has no toggle.
- How high it goes is found by `lift_plan`: the nearest block top beside the platform that is open to the sky; else 128 units. The way is written as `lip` = span − travel.
- Two `func_button` posts are made in the same undo step: one beside the platform at the bottom, one on the found floor at the top. Each has `OnPressed` → the lift `Toggle`, and its own name («Лифт N: кнопка внизу/наверху»).
- The lift card: «Поднимается на» (units), speed, «Показать движение».
- «Подъёмный мост» is a `func_door_rotating` hinged on the top edge at one end of the long side, about X or Y. The reverse flag is set so the free end rises (`bridge_hinge`). Use Opens is on: the player presses E.
- The bridge card: «Петли у этого края / у того края» (hinge and flags rewritten), angle, speed, «Показать движение».
- The selected sliding or turning mechanism shows where it ends up: a blue frame of its blocks, with a grip. Dragging the grip moves that end, along the slide line or on the turn's plane (grid 8 units / 5°, Ctrl free).
  - The release writes `lip` (func_door), `movedistance` (func_movelinear) or `distance` + the reverse flag (func_door_rotating), as one undo step. Esc drops the drag.
  - The grip works only with the selecting tools and not while a motion plays.
- Check `scripts/checks/lift.py [1.0|1.5]`: passes at both.
  - Lift: platform beside a ledge → a lift up to the ledge, both buttons picked by click, one undo takes all three, redo, the grip dragged to 184, one undo.
  - Bridge: the hinge on its end with the free end rising, «у того края» plus undo, the grip dragged to 45°.
  - Save (only gains) and reopen; the draft BSP has the lift's lip, both buttons' OnPressed → the lift Toggle, and the bridge's distance, hinge and flags.
- Not proven without the game: that the lift stops flush with the ledge and both buttons send it, and that the bridge rises the side shown.

**Mirror, line up, space out** (`src/arrange.rs`, `Action::Arrange { op }`, `brushes::commit_moves`):
- Found at: «Расставить» on the bar over selected blocks and over selected things; and in the command search («Зеркально вдоль X…», «Выровнять вдоль Y: к хвосту зелёной стрелки», «Расставить поровну вдоль X», …).
- What it offers:
  - Mirror along X or Y, about the middle of the selection.
  - Line up along X or Y: to the tail of the arrow, the middles, or the tip.
  - «низ к низу».
  - Equal gaps along X or Y: the first and last stay.
  - Each is one undo step. The menu greys out what needs two (line up) or three (space out).
- What counts as one piece:
  - A thing.
  - A mechanism with all its blocks.
  - Every other block alone.
- Blocks stay on whole units.
- A mirror keeps the planes facing out: two plane points swap under a matrix with a negative determinant (`Rigid::mirrors`). Texture axes move with the face, so the texture is mirrored with it.
- A mirror keeps mechanisms working: a hinged door's hinge is mirrored and its reverse flag flips, so it opens the mirrored way. A sliding door's direction is mirrored. Outputs and names stay.
- Things carried along and things mirrored alone get their place and facing (yaw) mirrored. A ladder's climb points and its step-off points are mirrored too. Models are not turned inside out: an unsymmetric model stands turned, not mirrored.
- A built part taken whole stays a part under a mirror (see «Mirror of built parts»). One taken only in part becomes plain blocks; the answer and the card say so, and Ctrl+Z brings it back.
- Check `scripts/checks/arrange.py [1.0|1.5]`:
  - Blocks: three blocks picked by click and Shift+click; «к хвосту» along Y, where the lamp on a moved block goes with it and the one on the block that stays does not, then one undo; «Поровну вдоль X».
  - Mirror: a hinged door and a block, mirrored from the command search. Both stand mirrored and closed (8 corners each), the hinge is mirrored and the free edge's turn is mirrored. Undo and redo.
  - Things: three lights picked by clicks; «низ к низу»; «Зеркально по Y» mirrors places and yaw.
  - Save and reopen; the draft BSP has the mirrored door with its hinge and flags.
- Unit tests: planes face out after a mirror on every axis, with textures kept on the surface; ops by name; line-up and spacing numbers; mirrored doors (Z, X and Y hinges, sliding) move as the mirror image; mirrored facings and ladder points.

## Where it stands (2026-11-30, later)

- Item 8 (lessons) and the «Дом целиком» starter done, see above; storage options written down for the lead.
- Integration (with main 335f209, `release_parts`) merged into house.
- **Face grips on a built wall go through the recipe** (`build::edit::face_set`, called first in the brush op `face_move`): the top grip changes the height, an outer or inner face the thickness with the other face kept in place, a square free end the length. Each is one undo step «Править»; the part stays a part, its new brushes stay selected. Any other face (reveal, sill, mitre, foot) and every other hand edit still release the part as before.
- **Card notices** (brush card in «Свойства»): on a built part, a faint line says which grips change its measurements and what turns it into plain brushes (`brush:built`); right after a release, a warning line says it became plain brushes and that Ctrl+Z brings it back (`brush:released`, `BrushSel.released`). `brush info` reports `built` and `released`.
- Check `scripts/checks/h8_face.py [1.0|1.5]` (15 checks) passes at both scales: pick by click, the built notice, top/front/end grips by drag, one undo step, a corner drag in «Вершины» releases with the notice, Ctrl+Z, save and reopen.

## Earlier (2026-11-30, 03:20)

- Done:
  - items 1–5, seams, Review 2, plinth;
  - item 6, «Править»: stage A (pick, handles, card), B (holes in floors and ceilings), C («Считать стеной»);
  - roof room pick (wf-ux finding); integration merged into house;
  - item 7, first piece: exact ends in «Полный» (6a69e4b), and a corner moves as one.
- In progress: item 7, expert mode.
  - Block, face grips, «Вершины», «Резать», «Сделать полым» and «В мир»/«В сущность» already exist as wf-rust's stage 6c, in integration since batch 3. Do not build them again.
  - My part is to make these tools coexist with recipe-managed parts, and to add only what is missing.
- Exact next step:
  1. Find where stage 6c's tools act on a solid (integration: `src/brushedit.rs` and the 6c files). For a solid owned by a built part (`BuiltCache` lookup by solid id), either:
     - route the change through the recipe: a move or resize of a wall's face → `EditSet` a/b/height/thick, like the «Править» handles; or
     - when it cannot be expressed (a vertex move, a clip, hollow), turn the part into plain brushes first, with a notice on the card: «станет простыми брашами: маркеры и стыки пропадут», and one undo step.
     - Releasing is done on wf-rust's side (wfedit main fd13fa6, `brushes::release_parts` / `apply_hand_edit`). Any hand edit, including a face or corner move, releases the part into a plain func_detail in one undo step. Their leaf props stay where they are; I asked wf-rust to strip their `rh_leaf` in the same step. What is left for me: routing a face move on a wall through the recipe instead of releasing it, plus a notice on the card.
  2. Then only the missing primitives as recipes: cylinder (n sides), wedge, arch (n pieces), drawn like «Фундамент», stored as an `rh_part` kind of their own so «Править» can change them.
  3. The func_detail switch for built parts needs the storage decided first: the recipe lives on the func_detail entity.
- Default materials:
  - Any map gets a set from the game's own archives (hl2_misc, garrysmod): stonewall006a, plasterwall003a, woodbeam001a, woodfloor005a, milbeams001, woodwall003a (roof), concretewall001a, concretefloor001a.
  - Only a map whose file name contains `widowsfield` gets the Widows Field set (cs_italy walls, shingles004, milbeams003, stonefloor002), because it ships that content.
  - Applied when the open map changes (`BuildUi.preset_for`, `default_materials` in build/mod.rs). content_cstrike_dir / content_hl2_dir are not relied on.

## Not yet / known limits

- Stairs are straight runs only (no landings or turns); the fence is one straight run per drag.
- Roofs only go on rectangular rooms; an L-shaped house needs two rooms, each with its own roof, and the valley between them is not joined. Deleting one of two roofs over a shared wall leaves the other without its overhang there (undo restores both).
- The sandbox checks pick a free control port and connect only once their own editor's log says it holds that port (another sandbox once held 27880).

- Walls drawn by hand as a chain have no group, so they have no arrows; a floor filled inside them gets a group of its own.
- The milbeams003 thumbnail is dark because the texture is: the map ships its own `content-build/iobi_map/materials/wood/milbeams003` (plain LightmappedGeneric, opaque DXT1, mean colour 67,63,52) instead of the HL2 one. Not a thumbnail bug.
- New icon ids (vector placeholders): `tool_build`, `build_wall`, `build_room`, `build_floor`, `build_ceiling`, `build_opening`, `build_roof`, `build_stairs`, `build_fence`, `build_found`, `build_level_up`, `build_level_down`.

## Turning blocks by a step (2026-12-01)

- The ring of «Вращать» turns blocks by a step of their own (`Settings.block_turn`, default 15°); things keep the global angle step. The step strip shows the chips 5° 15° 45° 90° for blocks (`step:turn:<n>`, brush op `turn_step`) instead of −/+. Ctrl turns freely, as everywhere.
- The readout by the cursor says «поворот +N°», and «не прямой угол: углы не на сетке» when the turn is not a multiple of 90°. The ground label by the cursor no longer shows during a drag (it covered the readout).
- Pivot (`brushes::turn_pivot`): the middle of the selection's bottom on the block step; the rings are drawn there, so the preview is the result. A selection still standing exactly where the last turn left it turns about the same pivot again, so four quarter turns give the block back byte for byte (both the ring and ⟲/⟳ 90°).
- A free turn whose rounded planes would cost a block a face is refused («Так не повернуть: у блока пропала бы грань…»); quarter turns are exact and not checked. A selected block off the right angle gets a faint line on its card (`brush:off_turn`, `info.off_turn`).
- Not offered: turning about a picked point (the pivot is always the selection's middle); snapping a free turn to whole-number directions (needs owner_edits.py to change with it, see «Blocks turned with «Повернуть» keep fractional sides»).
- Check `scripts/checks/turn_blocks.py [scale]` (25 checks) passes at 1.0: strip chips, 15° default, ring drag ends on a multiple of 15° and is one undo step, Ctrl free, 4 × 90° by ring byte-identical with whole-unit corners each time, 15° readout warning, texture coordinates at all 24 face corners unchanged (texture lock), card line, save → reopen, vbsp++ quiet and the BSP has the four 15° planes. Brush op `text` returns a brush's text for checks.

## A house goes with everything in it (2026-12-01)

- Blocks moved (arrows, ring, ⟲/⟳ 90°, «Расставить» mirror), copied (Ctrl+D) or deleted take along what is in and on them (`src/carry.rs`, `brushes::carried`): models, lights, game things, overlays lying on their faces, ladders with their step-off points, and other blocks and mechanisms — a brush entity whole or not at all.
- The rule: a thing inside the plan's outline (hull of the selected boxes, walls around it) or standing on top goes; a thing within 8 units of a wall goes only when nothing unselected (ground, another block) is under it — a lamp on the wall goes, a barrel on the ground by the wall stays. A block or mechanism goes when its middle is inside and all of it lies within the outline grown by 16 units; one half out stays where it is (said in the tip). Terrain under the house stays (out of scope).
- Selection bar: chip «с вещами внутри: N» (`bar:carry`) switches it off and on; the card has the same switch (`brush:take_along`). Hovering either, or dragging, draws faint boxes on what goes along.
- Turn: positions and facings turn about the same pivot; a ladder's climb points too. Mirror: overlays are mirrored with their basis.
- Copy: named copies get names of their own; links among the copies aim at the copies (outputs and parent/target-like keys), links to things left behind stay. Overlays on copied faces lie on the copied faces.
- Delete from the editor (Delete, card bin) asks first when something goes along: «Удалить всё» / «Только блоки» / «Отмена», with the counts; the control port deletes at once. Each is one undo step.
- Fixed on the way: after moving a built part the selection used to shrink to the blocks the part did not rewrite (selection remapped before the apply); the carried list is worked out again when the map changes, so an undo does not leave a stale list. The off-angle card line now looks at the sides' directions, not at corner coordinates (built walls were flagged).
- Check `scripts/checks/carry_house.py [scale]` passes at 1.0: house with a door opening and leaf, hinged door, button → door, lamp, table, barrel by the east wall and one further off; double click picks the house; chip off/on; move arrow drag, ⟳ 90°, Ctrl+D, Delete each one undo step; relative positions and angles kept; barrels stay; the copy's button opens the copy's door; save → reopen; draft build has both doors and both outputs.

## Lift / drawbridge: second reader's findings (2026-12-01)

Eight findings on aee9f8e (`qa_cmp/logs/HOUSE_LIFT3_carbon.md`), each checked against the code:
1. real — a func_movelinear grip dragged against its way wrote a negative `movedistance`; now movedir turns round and the length stays positive (a sliding door the same, by its lip). A lift grip dragged down kept going below its bottom; a lift now goes up at least 8.
2. partly — the card already picks lift/bridge by `rh_mech`; the words did not: a bridge was named «Дверь N» and listed as «Дверь №…». `mech::word_of` matches the kind first.
3. real — a lift under a roof took the roof's top as its top stop. A stop with a block over the platform below it or within a head's height (72) above it is not taken; with no stop, the lift stops 72 under whatever is over it.
4. real — the grip dragged past the horizon took a point behind the eye; now nothing there.
5. real — a door turning about its own middle had no grip arm; the grip goes to the farthest corner, and the angle is read on the grip's plane, not the hinge's.
6. real — a press and release on the grip in place moved the way to the grid; the way changes once the pointer moves. Ctrl now frees the slide to 1 unit.
7. real — while a link's target was picked, a click on the grip dragged it; the grip was drawn in tools that do not drag it. Both gated.
8. real — a new lift after a renamed one could reuse the name its buttons still had; the number is taken free for the lift and both buttons.
Check `lift.py` gained cases 3b–3f and two after reopen; passes at 1.0.

## A house with its things: second reader's findings (2026-12-01)

Eight findings on 025656f (`qa_cmp/logs/HOUSE_CARRY1_carbon.md`), each checked against the code:
1. real — Delete removed every overlay with empty `sides` on the map (an empty list «all lies on deleted faces») and hidden decals and step-offs, unasked, even with «Только блоки». Now `delete_plan` is the one list both the question and the delete use: decals with no faces never go, hidden things stay, and the question shows whenever anything beyond the selected blocks goes — with a second line for what goes even with «Только блоки» (decals lying only on these blocks, a built wall's door leaf).
2. real — the list was worked out again after each step of a move, so a house moved in two steps picked up what it passed over. The list is now fixed while the selection lasts: later edits only look at things made after it was found (ids from a mark), so a lamp put inside goes along and a lamp the house was moved onto does not. A fresh pick judges anew.
3. real — a copied brush entity kept `parentname`/`filtername` aimed at the original; now aimed at the copy.
4. real — things sharing one name got one new name each; now they share one new name in the copy.
5. real — a mirror flipped an overlay's U without its corners: the decal slid 48 units along the wall in the check. Corners' U negated and reversed, StartU/EndU swapped.
6. real — the yard of a U-shaped house or a courtyard counted as inside. Inside now also needs a selected floor under or roof over the thing; walled in but open is shown as staying (red boxes in the hover outline, `doubtful_ids` in info).
7. real — a cellar lamp hanging under a selected floor went along; a thing under a block is not «on» it.
8. real — each edit anywhere with a house selected ran the whole search and put every brush of the map in a map. World brushes are culled by the box first, and later edits only judge new things. `info.carried_ms` gives the time of the last search.
Check `carry_house.py` gained section 8 (two-step move, lamp put in, cellar, U and courtyard, delete with empty-sides / counted / hidden decals, shared names and parentname on copy, mirrored wall decal); passes at 1.0. Not covered by input: a thing added while the house stays selected — placing selects the new thing, so the house is picked anew.

## Mirror of built parts (9812fee, b69b948)

- A built part taken whole (double click or Ctrl+click on the house) stays a part under «Расставить» → «Зеркально вдоль X/Y»: its brushes keep the mirrored text (one undo step, decals stay on their faces) and its recipe is mirrored to match, so the next build edit rebuilds the same thing where it stands, the same way round.
  - Wall: walked the other way (inside stays on the left), openings counted from the other end. A door, window or gate leaf is a model and cannot be mirrored: it is turned round instead, and the opening remembers it (leaf field `2` in `rh_part`; a reader that knows only `1` keeps the wall and drops just the leaf).
  - Slab: outline and holes reversed. Roof: outline reversed from its lowest corner, ridge side and stopped edges remapped; an L swaps which wing runs through. Stair and ramp: their ends mirrored (they climb the mirrored way). Fence: walked the other way, gates and ground mirrored; with an odd number of stakes the slants start the other way (`sl=1`).
  - Mechanisms, ladders and decals were already mirrored by `arrange` and `mech::carry_keys`.
- A part taken only in part still becomes plain blocks under a move, turn or mirror; now the answer and the card say how many and how to keep them (take the whole house), Ctrl+Z brings them back. Built pieces no longer get the off-the-grid hint on the card.
- `house op=rebuild_preview` (read only): the brushes the recipes would write now, as plane points, for checks.
- Unit tests: `a_mirrored_recipe_builds_the_mirror_image` (every part kind incl. L and T roofs, both axes: rebuilt from the mirrored recipe = mirror of the original, by vertical-column sampling and face sets; mirrored twice = original), `a_mirrored_door_hangs_on_the_mirrored_side`.
- Check `scripts/checks/mirror_parts.py`: 49/49 at 1.0. A room with door leaf and window, floor, ceiling with a stairwell, stair, gable roof, loft with a ladder, a lift with buttons, a drawbridge; mirrored by input; every part still a part and where the mirror puts it, recipes mirrored, rebuild preview fills exactly what stands (15 631 columns); leaf, ladder, step-offs, lift, bridge mirrored and working the same way; a real top-grip drag rebuilds the wall with the door gap and outer material in place; one pier mirrored alone says so; save → reopen; draft BSP has the mirrored leaf, ladder and lift.
- Review (`qa_cmp/logs/HOUSE_MIRROR1_codex.txt`): stake slants with an odd count — fixed (`sl=1`); flip as a separate eighth field — rejected, an old reader drops a wall with eight opening fields, `2` keeps it; stale module comment — fixed.

## One roof over two joined rooms (a4ccf2f)

- «Крыша» on a room next to another of the same wall height: one roof over both when they make an L or a T. The newcomer gets one roof per house to pick and edit, not two roofs to line up.
- T: gable or flat. The wing with the higher ridge runs through (the crossbar, or the stem carried through it when the stem is wider than the crossbar is deep); the others run into its slopes and end along the valleys. Hip and single-pitch on a T are refused with the reason, as on an L.
- A room roofed alone first: clicking the room drawn on next to it grows that roof over both, in one undo step, keeping its look. Only a plain roof over just that room grows (gable or flat, nothing stopped short); otherwise the two roofs stay apart with the shared edge stopped, as before. A single room's roof is untouched.
- Limit seen: the room tool refuses a room whose side lies partly on a shorter wall («сторона частично ложится на стену — поставьте угол на её конец»), so a T is drawn crossbar first.
- Unit test `t_roof_covers_once_and_meets_at_seams` (four T outlines, gable and flat).
- Check `scripts/checks/h14_joined_roof.py`: 50/50 at 1.0. A bare T by one click; a wide-stem T and an L whose first room had its roof already; each roof judged from its brushes column by column: nothing below the wall tops inside, every spot under the eaves covered once, no slope under another, no step, nothing past the eave line; save → reopen the same.
- Review (`qa_cmp/logs/HOUSE_ROOF2_codex.txt`): no P1/P2; P3 a mirror flipped `side` on a T, where it means nothing — now left as is.

## A carried house: the cases left out (7ac816d)

- Check `scripts/checks/carry_more.py`: 28/28 at 1.0 (carry_house 56/56). A lamp placed inside while the house is selected: placing selects the lamp, the house taken again carries it, an arrow drag moves it along. The house mirrored with a wall decal, a ladder and a door leaf: one step, the decal on the mirrored wall, ladder and step-offs mirrored, kept after reopening. Delete → «Только блоки»: the blocks go with the decal and the leaf the question counted («Без этих блоков не останутся наклейки и двери на них: 2 вещи»), lamps, table and ladder stay.
- Checks now fall back to Ctrl+click when a slow frame splits the double click (it showed as a flaky carry_house case 8); each still fails unless at least one double click took the house by itself.
- Review (`qa_cmp/logs/HOUSE_CARRY3_codex.txt`): the fallback could hide a broken double click — fixed as above; whole house not proven selected before the mirror and the delete — fixed (every part's blocks must be in the selection); leaf checked only along X — now place across the wall, height and the half turn; ladder looked up after a fixed pause — now waited for. The question's wording matches what «Только блоки» takes (read in `src/ui/extra.rs`).

## Flush openings (2026-12-02)

- Cause of the seams around openings: sills, lintels and arch wedges stood `RECESS` = 0.5 behind and below the piers. The lintel top sat 0.5 under the wall top (the notch on the top edge) and its face 0.5 back, which bared a strip of the pier's reveal beside the arch.
- Now a wall with openings is cut in its elevation into convex pieces that tile the wall minus the openings exactly (`geom::wall_pieces`): 45° joints from opening corners to the top or the foot, steeper near a neighbour or the wall end, an arch cut upright at its corners. Every piece takes its faces from the wall's own planes, every corner of a piece is a corner of its neighbours (no t-junction for vbsp to patch), corners stay on whole units, and the texture runs on across joints and round the arch soffit.
- Battlements are flush with the faces. The body is cut upright under each merlon edge, joints that would land under a merlon move to its edge (or the merlon is parted there), a thick wall is also cut lengthwise at the parapet's back, so no top corner sits inside a merlon foot.
- vbsp merges coplanar faces of one texinfo across brushes and drops the corners between them, which makes t-junctions again. Pieces meeting in one plane get texture shifts whole periods of 4096 texels apart (`stagger`): the picture is the same, the texinfo differs. Texture axes are written with 6 decimals (3 left 0.2–0.5 texel jumps at joints).
- «Проём…» on a plain block cuts the same way: joints from every hole corner to the block edge, one piece per hole edge, several holes side by side cut from the whole with fences between them; a new hole in a block that has holes re-cuts the whole. Joints between pieces are nodraw. Falls back to the old column cut when joints cannot be laid.
- Cost (`flushcost`, primitive indices of a draft BSP over the plain map, cumulative): thin wall with battlements, thick with battlements, thin with openings, thick gate with battlements, a room — 0 at every step (the old build: +18, +18, +48, +108, 0). More brushes: 217 against 79 for that set (bands and merlon cuts).
- Unit tests `walls_are_one_surface` (every opening kind on thin, thick, crenellated, plinth, sunk walls: union = wall minus openings, no gaps or overlaps, zero t-junctions, texture continuous modulo the period, coplanar neighbours on different shifts) and `pieces_meet_corner_to_corner_and_the_texture_runs_on` (8 hole shapes and two holes side by side on a block, the same plus no pair vbsp would merge).
- Check `scripts/checks/h15_flush.py` (library `flushlib.py`): built by input — a thin wall with a door and window, a 64 wall with battlements and an arch (the 16.png case), a gate, a sunk wall, a room on a plinth, «Проём…» on a plain block. In the saved map: union sampled against the wall minus openings, t-junctions among wall pieces 0, outer faces coplanar, texture continuous, no merging pair; grazing frames looked at; draft compile clean. FAILS 0.
- Limits: holes stacked over one another in one block fall back to the column cut (t-junctions there). A wall of several plain blocks without holes is cut per block. The floor and plinth meeting a wall's foot keep their old t-junctions. A texture whose size is not a power of two could show the 4096 shift.
- Checks brought up to date: the card keeps plinth and battlements per kind, so `h2_room`, `h3_open`, `h4_roof` turn the plinth off after choosing «Комната», `h8_castle` and `h_plinth` set them on the kind they build. The two `h4_roof` failures on b15c159 were this (the roof stood on walls raised by the plinth), not the roof.
### Fewer blocks under battlements (2026-12-02)

- Under the merlons the wall was cut upright at every merlon edge through its whole height, and a thick wall was also cut lengthwise: the 16.png wall (64 thick, 384 long, battlements, an arch) took 92 blocks against 21 before the flush work.
- Now the piece whose top runs under a merlon edge is split there by one cut down to a corner it already has, or to a new one on the foot, which is never seen; no other piece is touched. On plain wall the two cuts under a merlon meet on the foot, so the column narrows to a point and the merlon makes one convex block with it (its corners on the top are the column's own). A wall takes a block per merlon and one per gap. Merlons at a wall's end, and on turned walls (planes written to a thousandth would move the corners), stay blocks of their own as before.
- A thick wall keeps its lengthwise cut under battlements: the walkway behind the parapet is a seen face, and without the cut every merlon edge would put a corner on its edge (a t-junction vbsp patches out of lump 39). The merged parapet's back is drawn; below the top it lies against the inner band and vbsp drops it.
- Brushes / primitive indices of a draft compile (`brushcost.py`, each case alone on the test map; before the flush work → flush → now):
  - thin wall 384 with a door and a window, on its plinth: 7 / 0 → 7 / 0 → 7 / 0;
  - the 16.png wall: 21 / 84 → 92 / 0 → 60 / 0;
  - a room 320×256 on its plinth: 7 / 0 → 7 / 0 → 7 / 0;
  - «Дом целиком» (default size, roof): 39 / 276 → 39 / 0 → 39 / 0.
- Houses that fit: by blocks 8192 / 39 ≈ 210 under the SDK 2013 limit (65 536 / 39 ≈ 1680 under the limit the editor's «Лимиты» panel uses); by lump 39 the house measured 0 now, against 276 before (≈ 237 houses in an empty map, 2 in the ≈ 577 indices Widows Field has left).
- The «Швы карты» line counts lump 39 only (`seam_cost`, constants measured on Widows Field before the flush work); it does not depend on block counts. Against these measurements it over-counts (a house: about 100 expected, 0 measured on the test map), so it errs on the safe side; it was not re-measured on Widows Field.
## The plinth goes with its object (2026-12-02)

- Link rule (`build::plinth`: `links`, `of_wall`, `of_group`, `riders`, `taken_along`, `deleted`, `refit`): a «found» slab belongs to the walls standing on it — wall base = its top (±0.5), the wall's middle over it. A block alone in its group («Фундамент», or a plinth let go with «Отвязать цоколь») is a foundation of its own: walls stand on it, it never follows them; raising it still lifts them. A block joined under two rooms (plinth.rs `under_room` keeps the old room's group) carries the walls of both, so each room's card finds it; it follows only when every wall on it goes.
- «Править»: moving (Mid), an end (A/B), the thickness (card or brush grip) of a free wall lays its strip again (same top and stone, bottom from the ground there); a room wall moved by handles or by the Room-tool arrow moves each plinth side that stood a ledge past the walls (`room::move_wall` no longer touches «found» slabs — its t/2 test never matched them). Delete of a free wall takes the strip; «Эта часть» of a room wall leaves it; «Вся комната» keeps a block that still carries another room. Openings, height and battlements leave the plinth alone. The wall's card shows «Цоколь» (stone edits reach the plinth) and «Отвязать цоколь» (op `unplinth`); the picked wall's outline includes its plinth. All in the same undo step.
- Brush tool: a wall or room taken whole takes its plinth in `commit_moves` (move, turn, mirror, align/spread), `duplicate` and `delete`; the delete question does not count it. «Расставить» keeps a room (one group) and its plinth as one piece.
- Battlements: a field of the wall recipe, carried by every path. Sunk part (`bottom < base`): refitted by «Править» end edits and Room arrows; brush moves shift it rigidly with the base, which is consistent (the move is a 3D move), left as is.
- Check `scripts/checks/h16_plinth_follow.py` (by input): 39 ok, 0 fail. Unit tests: 284 pass. Rerun at 1.0: h_plinth 12/0, h_follow 14/0, h6_edit 26/0, h2_room 24/0, h8_house 20/0, h5_site 21/0, mirror_parts 49/0, h3_open 16/1 (3e_arch_low judged by colour: crown 41,46,52 vs wall 34,40,45 vs sky 50,52,55 in a dark low view; the frame shows the wall whole over the arch; the check passes 2 of 3 views; walls there have no plinth, so no new code runs).
- Not done: «Копия дома» is still offered only for grouped parts (a free wall copies with Ctrl+D). The drag preview of a brush move shows only the selected blocks; the plinth jumps along on release. A wall moved off a let-go block keeps its base (hangs over bare ground), as with walls on «Фундамент».

## «Вырезать форму…» (2026-12-02)

- **Where:**
  - «Вырезать форму…» on the block card (`brush:shapecut`);
  - strip «Строить» → «Вырезать форму» (`tool.shapecut`), also in the command search;
  - guide card (F1);
  - the control port takes `tool name=shapecut`.
- **Tool card** (`src/ui/shapecut.rs`):
  - outline: Круг / Прямоугольник / Арка / Многоугольник / По точкам (`shape:kind:<code>`);
  - smoothness 8–32 (`shape:smooth:<n>`), sides for the polygon (`shape:sides:<n>`);
  - result: «Вырезать дыру» / «Оставить только это» (`shape:do:hole|keep`); hovering one shows its pieces in yellow;
  - «Заново», «Готово».
- **Drawing:**
  - Ready shapes: press at the centre, drag; on the grid, sizes by the cursor.
  - Points: click corners. It closes with a click on the first point, Enter, or a double click. Backspace takes the last point back; Esc or a right press resets.
  - Opened from a block's card, only the selected block's faces take points.
  - Any face, slanted ones too.
- **Geometry** (`src/shapecut.rs`, brush op `shape_cut`):
  - The outline is tidied to whole units and counter-clockwise.
  - Crossing or touching lines, under 3 or over 32 points, too small, or off the face are refused in plain words.
  - Each piece is the block clipped by planes square to the face through the cell edges. Hole edges get a drawn side; joints are nodraw.
  - Convex hole in a convex face: one piece per hole edge, joints straight out of each corner to the block's rim (`split_radial`). The triangulated split left slivers that vbsp cut into extra triangles (lump 39 +54..+216).
  - Other outlines: ear clipping plus joining while strictly convex, with several bridges tried (`split_ring`). No T-junctions, the texture shift is staggered (`cutout::stagger`).
  - Volume is checked against the block; at most 64 pieces.
  - One undo step. A lone detail block becomes one func_detail marked `rh_cut`; a click on a piece takes them all. World blocks stay world blocks, so they are not grouped.
- **Checks:**
  - unit tests in `shapecut.rs`;
  - `scripts/checks/h17_cut_shape.py` (circle, rectangle, L by points, «Оставить только это»; save → open; compile, lump 39 per case): FAILS 0.
- **Not yet:** «Отрезать по линии».
## Walls of an older version (2026-12-02)

- An existing map's walls do not heal by themselves: a wall is written again from its recipe only when it is touched (an opening, a move, a height, any card edit), together with the walls it meets.
- When a map is opened the editor now looks for built walls with openings or battlements whose blocks are not what the recipe writes now (`src/build/heal.rs`).
  - It counts them as an older version when the saved blocks fill what the recipe's pieces fill. The test samples points over the wall; points within 2 units of a recipe face are skipped, and 1 in 100 may differ. The blocks must also stay inside the wall's box and use no material the recipe does not. The volume is not tested: the older pieces fall short of the recipe near openings (7 696 of 638 976 on a wall with a door and a window) while filling the same space at every sampled point.
  - Anything else counts as changed by hand. Older walls that meet such a wall are left alone too, because rebuilding a wall also rebuilds the walls it meets.
- It offers once per opening: «На карте N стен со швами от старой версии — выровнять все? M изменены вручную — не тронуты.»
  - «Выровнять все» rebuilds them as one undo step.
  - «Не сейчас» leaves the same button at the top of «Проблемы» (Alt+P).
  - House ops `stale` (with `why` per wall) and `heal`.
- Check `scripts/checks/h18_heal.py`: the older build (`basetarget`, before the flush work) builds three walls; one block of the third is moved in the file. This build must offer the two, rebuild them flush, keep the third, undo in one step, and offer nothing after reopening.
- Codex read (HOUSE_HEAL): three findings, all fixed:
  - a hand edit read as old;
  - the neighbours of a hand-changed wall;
  - the cost of building every wall on each opening.
- Not covered: a texture whose side does not divide 4096 (for example 768) would show a step between pieces, since neighbouring pieces' texture shifts differ by 4096 texels. The sizes of the stock wall materials were not checked.

## The plinth: second reader's findings (HOUSE_PLINTH)

- Fixed (7c2c1d9): deleting the room whose group a shared plinth carried left the plinth alone in that group, so it stopped following the room still on it. The «Править» delete now hands it to that room's group.
- Open: the same through a brush-tool delete of that room.
- Open: a room or tower turned off the axes in the brush tool keeps its plinth in place when a wall is moved by a Room arrow (`refit` handles rectangles on the axes only).
### Next: what is under a roof (design, not started)

What a newcomer wants under a roof is one of three things; the roof's card offers them as one plain choice, «Под крышей: чердак / закрыто / открыто до крыши», changeable after the roof is built.

- **Recipe.** `roof::Roof` gets `attic: Attic` with three values: `Walk`, `Shut`, `Open`. It is saved in `rh_part` like the other fields. Old maps read as `Walk` when the room has a ceiling under the roof, otherwise `Open`.
- **Changing it rebuilds three parts of the same room in one plan, so it is one undo step:**
  - the ceiling slab under the roof (kind "ceiling" of the group at `zb`);
  - the gable infill (`fill`);
  - the roof's inner faces (`under`).
- **Чердак** (an attic one can walk in), as today:
  - The ceiling is the attic floor (top drawn, wood).
  - Gables are drawn inside and out.
  - Under-faces are drawn.
  - «Люк» is an opening kind in a ceiling slab: `Slab.holes` already exist, cut flush with `cutout`. A ladder or stair from the hatch is a later step.
  - A dormer is a later step: a small gable roof on a wall opening in the slope.
- **Закрыто** (nobody goes in; it should cost nothing):
  - The ceiling's top, the gables' inner sides and the roof's under-faces become nodraw.
  - The attic volume must not stand as an empty leaf the game draws and lights.
  - Options to measure with a draft compile on the test map and on a copy of Widows Field:
    - (a) nodraw inside only. Cheapest in brushes, but the empty air is still a vis leaf behind world brushes.
    - (b) fill the attic with one or a few convex blocks of nodraw under the slopes (a prism per roof part, func_detail). This removes the leaf from vis and lighting. It costs some blocks, and the slopes' corners must meet the fill's corners to stay seam-free.
    - (c) like (b) but world (not detail) so it seals vis. Then the roof blocks touching it must not leave t-junctions on the outer faces.
  - Choose by measured faces, leaves, lump 39 and lightmap size, and by vrad time.
- **Открыто до крыши** (no attic):
  - The ceiling slab is dropped.
  - The gable walls continue up to the slopes (`fill` on, inner faces drawn with the room's wall material).
  - Under-faces are drawn with the ceiling material.
  - The walls' tops under the eaves stay as they are.
  - Openings in gables stay possible.
- **Seams.** All three keep the flush rules of the wall pieces: corners meet corners on seen faces, and neighbouring pieces get staggered texture shifts. Run `flushlib` (t-junctions, merging) on every variant of gable, hip and single-pitch roofs.
- **Cut into a roof slope** (hatch, skylight, damage hole): the cut-to-shape tool (`src/shapecut.rs`) works on a face's plane. Roof blocks are slanted convex prisms, so the tool must:
  - take a slanted face;
  - cut through along the face normal;
  - keep the pieces flush with the slope's neighbours.
  - A built roof keeps its recipe through the cut: a hole list on the roof, like `Wall.openings`, read back the way `cutout` reads holes from pieces.
- **Checks.** A new h-check by real input:
  - each choice on gable, hip and single-pitch roofs;
  - switching back and forth with one-step undo;
  - save → open;
  - a draft compile with 0 new lump-39 indices;
  - for «Закрыто», no visible attic leaf (leaf count and faces before/after);
  - frames from inside the room and the attic.

## Where the night ended (2026-12-02, 05:50)

- Done and committed:
  - task 1, seams around openings;
  - task 2, the plinth goes with its object, with «Отвязать цоколь»;
  - healing walls built before the seam work;
  - task 3, «Вырезать форму…», without «Отрезать по линии».
- Checks:
  - h15 69/0, h16 39/0, h17 51/0, h18 17/0;
  - unit tests 291/0;
  - h3_open 16/1. The fail is `3e_arch_low`, a colour sample in a dark view; the start commit f1e4d23 fails the same way.
- Codex reads: HOUSE_FLUSH2 none; HOUSE_PLINTH 2 (1 fixed, 2 open, listed above); HOUSE_HEAL 3 fixed; HOUSE_SHAPECUT none.
- Tomorrow, in order:
  1. Rerun `h10_lroof.py` on the build with 2df158e. Its last run died of a GPU DeviceLost (five editors on the card), not a fail of its own. Then run h19 on an L and a T roof: the ceiling search takes any outline, but a ceiling laid anew follows the wall loop under the roof's inner point.
  2. Openings in roof slopes with «Вырезать форму…»:
     - the slope's recipe keeps a hole list, like `Wall.openings`;
     - the pieces stay flush with the neighbouring slope;
     - the check compiles it.
  3. A ladder up through the attic hatch: the «Приставная лестница» under a ceiling hole, from the room's floor to the hatch.
  4. Keep a ceiling's holes through «открыто до крыши» and back, so it need not be refused: store them on the roof's recipe while the ceiling is gone.
  5. «Отрезать по линии».
  6. Group the pieces of a world block cut to a shape, so that one click takes them all.
  7. Whole-unit points on slanted faces.
  8. The plinth gaps from HOUSE_PLINTH: a turned room's plinth; a delete with the brush tool.
  9. Check the stock wall texture sizes against the 4096 shift.
  10. Dormers, later: a small gable roof on a wall opening in the slope.
## «Под крышей» on the roof card (2026-12-02, 3a622fc 2df158e)

- **The card row:** «Под крышей: чердак / закрыто / открыто до крыши» on the roof card (`build:attic:0|1|2`), with a plain line under it saying what each one does.
  - It is chosen before building and changed later in «Править».
  - Recipe: `Roof.attic`, saved as ` at=shut|open`. Absent means an attic, as for roofs saved before the choice.
  - The card shows an older roof with no ceiling under it as open.
- **Открыто до крыши:**
  - The ceiling under the roof is removed.
  - The gables are forced on and close the ends.
  - The roof's underside is drawn.
  - Refused, with the reason, while that ceiling has a hatch or a stairwell: a ceiling laid again would come back without them.
- **Закрыто:**
  - The ceiling stays, its top nodraw.
  - The roof's underside and the gables' inner faces are nodraw.
  - The gables are forced on, so the nodraw underside never shows from outside.
  - The attic is left as an empty leaf with no faces in it. That is the cheapest option:
    - a detail fill does not seal vis;
    - a world fill would cost blocks, and its corners would meet the slopes off their corners (t-junctions).
  - Measured on the test map:

| Choice | Faces | Leaves | Lump 39 |
|---|---|---|---|
| Чердак | 199 | 65 | 144 |
| Закрыто | 192 | 65 | 144 |
| Открыто до крыши | 193 | 65 | 144 |

- **Чердак:**
  - A ceiling is laid where there is none (wall loop at the roof's level); its top is the room's floor material.
  - Built with «чердак» chosen, a roof leaves the room as it was.
  - A hatch into the attic is the existing «Проём» over the ceiling.
- Each switch is one undo step: the ceiling change goes into the roof's plan.
- **Checks:**
  - unit tests in `attic.rs`, `roof.rs` and `parts.rs`;
  - `scripts/checks/h19_attic.py`:
    - built open by a click; Ctrl+Z / Ctrl+Y;
    - attic, then closed, in «Править»;
    - a hatch, after which open is refused;
    - each state saved; reopened;
    - draft compiles of the three;
    - frames from inside looking up: `sbhouse/shots/h19_*_up.png`.
- **Codex HOUSE_ATTIC:** two real findings, both fixed: closed with the gables off, and a ceiling with holes lost.
- **Not done:**
  - openings in the slopes;
  - a ladder from the hatch;
  - dormers;
  - L and T roofs were not tried in h19. The ceiling search works on any outline, but the ceiling laid anew follows the wall loop under the roof's inner point.
