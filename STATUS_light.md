# Branch light: status on 2026-11-29 (evening)

`light` is merged into `main` (d314892); this branch continues from `main`.

## Light state has one owner (fix of the owner's report «день/ночь ломает тени»)
Cause: three places switched the same moon, fog, ambient, clear colour and sky. `env::set_night` despawned
and respawned the moon without shadows; `lit::set_mode` saved and restored «Ночь» in `night_before`
(stale after N inside the game view, lost on reopening a map); `apply_moon` ran only on buffer rebuilds;
`sky_level` patched the sky brightness after whichever ran last; the baked view kept the previous map's
build after another map was opened and never noticed a finished build.

Now:
- `env::sync` (runs every frame after `lit::drive`, does nothing unless an input changed) derives moon,
  its shadows, ambient, fog, clear colour and sky from: the light mode, «Ночь» and «Небо карты» (choices
  of the flat view only), shadow quality, the map and its revision.
- Game-light views are always night with the sky, as the game plays this map. «Ночь» (N, toolbar button,
  «Вид» menu) and «Небо карты» are disabled there with a tooltip; the N key says why in the status line.
  The flat view keeps the owner's own choice untouched.
- Start screen: moon, fog, sky and shadowed lights go; the mode stays for the next map.
- Baked light follows the file: working copy — the newest of the editor's own build
  (`<out>/rp_wf_edit.bsp`) and the generator's (`build/out/<map>.bsp`); a plain VMF — `<name>.bsp`
  beside it, else «нет собранной карты». Checked every 2 s in the baked view; a finished build is read
  and laid on the uncut meshes (kept per entity, so rebuilt brush or terrain meshes are cut again).
- Status JSON: `light.exposure`, `busy`, `bsp`, `moons`, `shadow_lights`; `env.night_choice`,
  `sky_choice`, `game`; `ui.view_rect`. Marks: `view:night`, `view:sky`, `tool:night`, `light:q0..3`.

Check: `scripts/checks/light_matrix.py` (see its header), real input only; frames compared with the
same state reached by the shortest path in a fresh editor, moon shadows by a lit/shadowed probe pair.

## Done earlier (d40920b, driven through input in the sandbox)
- View switch, «Освещённость» overlay with legend, shadow quality list, build-age line.
- Exact, checked against data: lightmaps on world faces, displacements per vertex, 223 light entities vs
  BSP world lights (rel. error 2e-7, `--light-check`), moon value/direction, decoding.
- Approximate: props (leaf ambient cube + 4 strongest visible lights), fog and 2D sky from map entities.
  20.6 % of editor surface area has no baked data (hatched).

## Light tools (part 2, `scripts/checks/light_tools.py`, all through input, sound volume 0)
- Glows of env_fire / env_sprite / light flames in «Как в игре (быстро)»: hidden in «Ровный свет», under
  the overlay and with their layer off (the layer case is in code, not in the check); brightness follows the auto exposure (status `light.glows`).
- Auto exposure stays in the map's env_tonemap_controller range 0.8–1.2 (aim 2/level); on this night map
  it sits at 1.2 even beside a campfire. That matches the rule, not a bug.
- «Проверка света» (`light:check`): probe under the cursor (`light_check.probe_reading`), darkest walkable
  places with «Встать» (camera at eye height over the spot), lights that light nothing with a select
  button (`light:bad:{k}`; 37 on Widows Field, most of them under the ground).
- «Глазами игрока» (`light:eyes`, `src/eyes.rs`): camera 64 above the ground under it, steps of 18
  climbed, vertical fov 59.84° (game fov 75 at 4:3); fly keys walk on the ground. Status `eyes`.
- «Звук окружения» (`listen:open`, `src/listen.rs`): «Слушать здесь» picks the soundscape the game would
  (nearest in radius with a clear brush trace, the previous one kept outside every range), loops looped,
  random parts every 4–14 s; volume from WF_SOUND_VOLUME. «Зоны на земле» marks walkable ground: one
  soundscape (calm hues), none (red), several in range (yellow), with «Встать» per 512-unit cell.
  Widows Field: 77 cells without a soundscape, 313 where two compete. Status `listen`.

## Unverified
- Absolute brightness against the game: every positioned game frame on disk is from 11-24 or earlier.
  The baked view stays labelled «не сверено с игрой» until the frames below exist.
- Sound is checked by state only (volume 0); nobody has listened to it. The random-part timing is a
  fixed 4–14 s, not each soundscape's own `time` range.
- «Глазами игрока» does not collide sideways: walls are passed through, only the height follows.

## Нужно от владельца
Night frames of the current generator build at ten points from `maps_src/widows_field/build/shots.json`.
With the game and the local server closed:

    WF_SHOTS=b_field,camp_b_fire,wood_0,hamlet_street,hamlet_house_in,fort_yard,crypt_hall_mid,cave_hall1,ruins_hall,mill_inside python maps_src/widows_field/gen/capture.py light_1129

The script installs `build/out/rp_widowsfield_a1.bsp` (the generator's build, not the editor's
`rp_wf_edit.bsp`) and writes `maps_src/widows_field/shots/light_1129/night/*.png`. The same points by hand
(console, `sv_cheats 1`):

| name | setpos | setang |
|---|---|---|
| b_field | -11264 -4608 -85.8 | -1 23 0 |
| camp_b_fire | -11434 -4528 -89.8 | 4.9 -20.7 0 |
| wood_0 | -8384 4416 263.3 | 2 45 0 |
| hamlet_street | -1494.2 -10732.3 -36.5 | -1.2 2.4 0 |
| hamlet_house_in | -770 -10776 -29.8 | 1.6 -148.7 0 |
| fort_yard | -8404 11988 650 | -8.5 142.1 0 |
| crypt_hall_mid | 1898 -8252 -564.9 | -8.7 41.6 0 |
| cave_hall1 | 300 4534 -314.3 | 3 167.8 0 |
| ruins_hall | 11344 -1116 -554.1 | -4.4 169.7 0 |
| mill_inside | 9537 9190 -85 | -3.2 98.1 0 |

## Where to resume
Compare the editor's baked view at these ten points with the owner's frames; until then the label stays.
