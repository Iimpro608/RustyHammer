# Строить (branch `house`): status

## How built parts are stored

Every part (one straight wall for now) is its own `func_detail` brush entity. Its key `rh_part` says what it is:

    wall1 a=x,y b=x,y z=bottom,base,top t=12 mo=OUTER mi=INNER me=EDGE [g=GROUP] [o=kind,at,w,z0,h,arch|...]

- The brushes are always made again from that line (`src/build/geom.rs`). An edit removes the old entity and adds a new one in one `apply_mixed` step, because edits.py does not record changed keys of an existing brush entity.
- edits.py writes `add_solid` with `entity` = all keyvalues, and owner_edits.py replays it as a new brush entity with the same keys. No Python change was needed.
- vbsp++ merges `func_detail` into the world and drops the entity: `h_vbsp.py` finds no `rh_part` in the BSP.
- A part without the key is an ordinary brush entity: the tool simply does not see it.

## Done

**Item 1, «Стена»** (commit after 600c484):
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

## Checks

- `scripts/checks/h1_wall.py [1.0|1.5]`: all real input, on a sealed test map under `scratchpad/sbhouse`. 19 checks pass at WF_SCALE 1.0 and 1.5: drag, chain, closing, right click, Esc, a T, Ctrl+Z, Ctrl free ends, a slope, browser pick, save, reopen. Shots in `sbhouse/shots/h1_10_*`, `h1_15_*`.
- `scripts/checks/h_vbsp.py <vmf>`: vbsp++ into `sbhouse/vbsp`. On the room plus the slope wall: exit 0, no leak or bad-brush lines, 1 brush and 6 sides per wall.
- Unit tests in `build::geom` and `build::parts`: mitre, T, door and window splitting, arch wedges, closed room, diagonal, key round trip.
- Engine limits: `limits::scan` counts `doc.solids()`, so built brushes are counted with no extra hook.

## Not yet / known limits

- Openings are in the geometry and the key (doors, windows and arches split into convex pieces, unit-tested), but have no tool yet. That is item 3.
- The walls of a closed chain are separate parts (no `g`) until the room tool (item 2).
- Not driven on the Widows Field working copy, so the generator replay is not run yet.
- New icon ids (vector placeholders): `tool_build`, `build_wall`, `build_room`, `build_floor`, `build_ceiling`, `build_opening`, `build_level_up`, `build_level_down`.
