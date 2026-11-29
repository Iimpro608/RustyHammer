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

## Unverified
Absolute brightness against the game: every positioned game frame on disk is from 11-24 or earlier.
The baked view stays labelled «не сверено с игрой» until the frames below exist.

## Нужно от владельца
The capture list (setpos/setang) — to be written in part 2.

## Where to resume
Part 2: fire/sprite glows and tonemap, «Проверка света» buttons through input, sound preview, player-eyes
camera, the capture list.
