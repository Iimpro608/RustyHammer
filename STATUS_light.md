# Branch light: status on 2026-11-29 06:40

Written by the lead at stop; the last commit `wip:` holds unfinished items 2–3 (src/litglow.rs, src/litcheck.rs, changes in lit.rs/litbake.rs) and was not verified to compile.

## Done (d40920b, driven through input in the sandbox)
- View switch «Ровный свет» / «Как в игре (быстро)» / «Как в игре (запечённый)», «Освещённость» overlay with legend, shadow quality list, build-age line in the status bar.
- Exact, checked against data: lightmaps on world faces (meshes re-cut along compiled faces), displacements per vertex, 223 light entities vs BSP world lights (rel. error 2e-7, `--light-check`), moon value/direction, decoding (lightmaps c·2^e/255; leaf ambient cubes c·2^e).
- Approximate: props (leaf ambient cube + 4 strongest visible lights; no VHV in this map, per-vertex path untested), fog and 2D sky from map entities. 20.6 % of editor surface area has no baked data (hatched).
- Frame time 1920×1080, RTX 5070 Ti: flat 2.07 ms, baked 2.23 ms, fast 6.1 ms, + moon shadows 6.5 ms, + 4 light shadows 14.5 ms, + 12 light shadows 20.6 ms.

## Unverified
Absolute brightness against the game: every positioned game frame on disk is from 11-24 or earlier (different moon/ambient, clouds blocked the moon). Side-by-sides: `../qa_1129/light_sbs/`.

## Needed from the owner
About 10 in-game frames of the current build/out BSP with gen/capture.py and shots.json, LDR client: open field, forest, hamlet street, house interior, fort yard, crypt hall, cave hall, campfire. The exact setpos/setang list was not delivered before the stop.

## Where to resume
Items 2–3 (fire and sprite glows, tonemap, probe, darkest walkable places, lights that light nothing), item 4 (sound preview: «Слушать здесь», soundscape zone overlay), then the player-eyes camera. The compiled edit map is `build_hammer/out/rp_wf_edit.bsp`.

## Not merged into main
Merge needs the regression scripts in `wfedit/scripts/checks/` run afterwards.
