# fix — three reports of the owner on build 20 (f271912)

Branch `fix` from `integration` f271912. Build: own target `fixtarget` in the session scratchpad.

## Done
- ecc77ba — the line «Garry's Mod найдена… Перечитать» on every map: it compared a key cached from the first map
  of the session. Now the map remembers the game it was read with; a saved map is read again by itself with a quiet
  note, an edited one offers «Сохранить». Check `scripts/checks/nogame_reread.py` (17 ok / 0 fail; needs a fresh sandbox, part 2 relies on the game not being known yet).
- 379b30f — frame rate: `limits::track_target` worked out the whole build setup every frame on maps of their own
  project (12-15 ms a frame). New map 1920x1080 vsync off: 12.5-21 ms -> 4.2-5.7 ms. Checks
  `scripts/checks/fps_newmap.py` (2/0; build 20 fails it), `scripts/checks/fps_builds.py` (builds side by side).
- f6a5c4b — thin flat models (a face looking up within 1 unit of the bottom) rest 0.5 unit above the surface, by
  their whole footprint: End / «На землю», catalogue click, drag with sliding, «По склону», scatter, planting.
  Check `scripts/checks/thin_ground.py` (33/0; build 20: 17 fail).

## Running the checks
`WF_FIX_EXE=<rusty-hammer.exe> WF_FIX_SB=<sandbox> python scripts/checks/<check>.py` (fixlib.py: own sandbox, free
port of WF_CHECK_PORTS, GPU slot through ownport).

## Next
Hand the commits to the merge.
