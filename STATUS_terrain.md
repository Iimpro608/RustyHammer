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
