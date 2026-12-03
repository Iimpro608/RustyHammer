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

## Review fixes (second commit)
- Stand-in: in %TEMP%/rh_gameview/g<pid>-<n>, a taken name is skipped and never cleaned; owned by a guard (removed
  on drop, also on a panic); its mark held open without sharing. Removal (`gameview::remove_tree`) unlinks every
  reparse point where it lies and never descends into one; refused for a link or a folder outside its parent.
  Sweep: exact name, a plain mark file, a day old and held by nobody. Work folders the same (mark held while the build
  runs, removed through `remove_tree`). Junctions made by FSCTL_SET_REPARSE_POINT, no shell; addons rh_01, rh_02 ….
- The compiler log is opened before the compiler starts. The light check validates the BSP header and lump ranges;
  an unreadable BSP fails the build with a plain sentence. `//` lines do not count as lights.
- newmap_gamefolder: size, time and first/last MB hash of garrysmod_000.vpk and of an addon file before and after
  both builds; stand-in and work folders gone after the failed one too.

## Review fixes (third commit)
- One owner type for stand-ins and work folders (`gameview::Owned`): made with its mark held, removed on drop (also
  on an error or a panic). Removal checks only the folder itself (a plain folder directly in a plain parent) and hands
  the walk to std's `remove_dir_all`, which works from open handles and unlinks links where they lie; the mark goes
  last. The hand-written walk is gone.
- Sweeps: exact names only (`g<pid>-<n>` for stand-ins, `<stamp>-<pid>-<k>` for work folders); the mark is claimed
  (opened without sharing, age checked through that handle) and held while the folder is removed.
- Junction: the new folder is opened without following a reparse point and checked through that handle to be a
  plain folder before it is turned into the link; the target is written from the path's own UTF-16 (a `\\?\` prefix
  dropped), refused past 16 KiB.
- `.rh_build`: refused, with a plain sentence, when it is a link or (resolved) lies in the game's install folder.
- Map content takes the first free `rh_NN` when the game already has an addon of that name.
- BSP header is 1036 bytes (with the map revision); versions 19–21 only.

## Review fixes (fourth commit)
- Names in a workshop package are the author's: `vfs::safe_rel` lets only plain relative parts through (no `.`/`..`,
  root, drive, `:` stream, device name such as `nul.mdl`/`COM1`, trailing dot or space). Unsafe names are not
  indexed; models unpacked for the compilers must also lie under models/ and are written with create_new.
- Sweep names: each number parsed and written back the same (no sign, no leading zero), the pid a u32, the slot
  within what the generator tries (stand-ins 0–49, work folders 0–99).

## Safety net: only a map with something to light (fifth commit)
- The light check also counts faces that take a lightmap (lump 7, else 58; texinfo lump 6 flags without
  SKY/SKY2D/NODRAW/NOLIGHT; every displacement). A map of only the sky shell and nodraw with a sun (ground deleted)
  has none, gets 0 bytes of light from vrad rightly and is no longer refused. Checks: cargo test --release 650 passed;
  newmap_gamefolder all ok (B still refused).

## Known limits
- Races that need a hostile local process (another program swapping folders under a running build) are outside
  what this protects against.
- The compilers get writable links to game files (junctions to its folders, hard links to its VPKs). Read-only is
  not enforced; the protection is that vbsp/vvis/vrad only read from the game folder, checked by the fingerprints of
  garrysmod_000.vpk and an addon file in newmap_gamefolder.
- An output folder inside the game's install folder is refused rather than moved to the temp folder: the finished
  map is published by a rename on the same disk.

## Checks (WF_TOOLSPP=none, own sandbox, ports 27960-27969)
- After the fourth commit: cargo test --release 650 passed; newmap_gamefolder all ok (A light 1 185 392 bytes, B
  refused, fingerprints unchanged, nothing left). The .gma unpacking is covered by a unit test only.
- After the third commit: cargo test --release 649 passed; newmap_gamefolder (A light 1 185 392 bytes, B refused
  with «Свет не посчитан…», fingerprints unchanged, nothing left), newmap_sizes (medium 1 184 768, large 4 739 072),
  newmap_buildsafe all ok.
- After the review fixes: cargo test --release 648 passed; newmap_gamefolder, newmap_sizes, newmap_builddialog,
  newmap_buildsafe all ok.
- cargo test --release: 646 passed.
- newmap_gamefolder, newmap_sizes (medium 1 184 768, large 4 739 072 bytes of light), newmap_builddialog,
  newmap_buildsafe, a small grass draft: all ok.

## Next
- Not proven by a run: a workshop (.gma) model through the stand-in; a game on another disk than the temp folder
  (hard links fail, file links need developer mode, then the work folder is tried).
