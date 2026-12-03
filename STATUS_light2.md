# light2: status on 2026-12-04

## Done
- Cause of the unlit «Большая» draft under the game's compilers: not a light-data limit. The game's vbsp did not find
  the map's own ground material (content/materials/rh_<map>/…), and vrad then wrote no light at all, without a
  word. Lightmap scale 16…64 and 256 pieces all gave 0; a stock material gave 4 739 072 bytes.
- `src/gameview.rs`: the game's vbsp/vvis/vrad read only their -game folder, its VPKs and its addons/*; gameinfo.txt
  paths outside it are ignored, vbsp has no -insert_search_path. A stand-in game folder: real folder's dirs as
  junctions, VPKs as hard links (file link as fallback), gameinfo.txt/lights.rad/detail.vbsp/steam.inf copied, real
  addons as junctions, every search folder (map content, library packs, project mounts, unpacked workshop models) as
  addons/rh_NN_*. It lives in the system temp folder: the compilers stop at 260 characters of path, and a stand-in
  under a long output path lost an addon material. Fallback: the work folder. Removed after every build (links first);
  marked stand-ins a day old are swept.
- `src/plainbuild.rs`: stand-in only when a stage uses the game's compilers and there is something to mount; tools++
  unchanged. Safety net: a map with light_environment/light/light_spot and 0 bytes of LDR+HDR light after vrad fails
  with «Свет не посчитан…», naming the missing material from vbsp's log (both the game's and vbsp++'s wording). A
  missing material on a map that still got light is a warning line. WF_TOOLSPP=none forces the game's compilers.
- `scripts/checks/newmap_gamefolder.py`: own / HL2 VPK / garrysmod.vpk / addon material, addon and stock model, light,
  cleanup; and the unlit map refused with the plain sentence.

## Checks (WF_TOOLSPP=none, own sandbox, ports 27960-27969)
- cargo test --release: 646 passed.
- newmap_gamefolder, newmap_sizes (medium 1 184 768, large 4 739 072 bytes of light), newmap_builddialog,
  newmap_buildsafe, a small grass draft: all ok.

## Next
- Not proven by a run: a workshop (.gma) model through the stand-in; a game on another disk than the temp folder
  (hard links fail, file links need developer mode, then the work folder is tried).
