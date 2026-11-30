# Integration state, 2026-11-30 night

## Batch 6 — merged, NOT published (paused for the folder move)
Worktree wfedit-merge is on branch `batch`; `integration` was fast-forwarded to it after each passing build.
Merges: world ae2b08a, main d281748 (conflicts in 8 files resolved to integration's side: one `Cmd::ToolBuild` +
mode_req, one copy each of tool.block/vertex/clip; the block tile takes main's shape wording), assets 08ba082,
app 1ec7f51, house b622bc9, ux 613ae6c, then main 335f209. terrain, opt, light had nothing new.
- Held: newmap 09eb4df (its STATUS_newmap.md still says the final-exe checks were not run; asked wf-newmap to commit
  the results). save-safety stays out (CODEX_REVIEW_3).
- Build and cargo test 132 pass on both 6f7003b and the 335f209 merge.
- 6f7003b exe: review1 4, brush_rt 20, carry 14, rt 18 (real Python copies), all 0 fails.
- 335f209-merge exe: brush_rt 20; run_checks reclock, s6c1, s6c3–s6c7 ALL OK; assets_phys 6 ok (the a08a017 fix works);
  assets_catmiss 4; world_panel 57, 0 fails (WF_EDITS_PY = sbmerge/py/edits_sb.py → byte copy of the real chain).
- Not run: ux_handles (new sbmerge/ux_run.ps1 never saw the port line: fix its wait, the editor may log the port to
  stdout or in another form), ux_lesson_house (stopped by the pause), the 1.5 runs. carry/rt not re-run on 335f209.
- Next: fix ux_run.ps1, run ux_handles (case 7) and ux_lesson_house, publish, then the Python queue below.

## Published dev folders (`tools/map-editor/RustyHammer/dev`)
- `20261130-042523-767b513`: batch 5. **current**.
- `20261130-034442-114f1cf`: batch 4. prev.
- `20261130-031809-d0e3ac2`: batch 3.
- `20261130-022608-312eeea`: batch 2.
- `20261130-000413-0b7b2b0`: batch 1.
- Launch: `maps_src/widows_field/build_hammer/open_rusty_hammer.bat` (current) and `open_rusty_hammer_prev.bat` (prev).

## Branch `integration` = 767b513 (`batch` points at the same commit)
Batch 3 merges: light 7541146, main fac2468, ux b3961ba, terrain dd675f7, house 3a1165a, world 4c061b9,
newmap f2b4038, opt 61518fa, app fc84860, assets c662441 (d0e3ac2).

Batch 4 merges: light 910c9ee, house 6a69e4b, ux a55f272, opt 4f4411d, terrain 6d81ec8 + 1869e2d (the last is checks only).
The published exe is built from a65118d; 114f1cf adds only t7s.py and STATUS_terrain.md.

Batch 5 merges: assets 9986f3c (scene.rs ModelInfo keeps both physics_only and lods), house d9666db, ux 3074277
(which includes 81f103c and 7e35c90).
- fa1f98f (the app merge before assets) does not compile. Since then, batch work is done on `batch` and
  `integration` is fast-forwarded only after the build passes.
- The one tool mechanism is ux's mode rows: one `Cmd::ToolBuild` / `Cmd::ToolTerrain` + `tg.mode_req`. The per-kind
  Build commands are gone. The Build arm in ui/extra.rs also clears `BuildUi.plain` (house).

## Checks (sandbox, below normal, 1.0)
Batch 5 (767b513): cargo test 132; review1 4, brush_rt 20, rt 18, assets_b1 13, h2_room 23; smoke open 2.0 s.
- assets_phys: 1 FAIL «the drum goes in as prop_physics: []» (the first click places nothing). wf-assets fixed the check in a08a017 (queued).
- ux_lesson_house: not run. The rig hit AttributeError 'Ed' has no 'sock' in uxlib (it could not connect to the port).
  Run it first next session with house d9666db; its vbsp log should have no «Failed to find material».

Batch 4 (exe a65118d): cargo test 132; review1 4, brush_rt 20, carry 14, rt 18, h6b_hole 11, h6c_adopt 11,
h6_edit 25, opt_heavy_area 3, t5p 19, t9r 15, assets_a2 29. Smoke open of the published exe: 1.8 s.
- t7s: the first run had 1 FAIL from the check's stroke length. With 1869e2d it passes, 27 ok; the ms-stroke t5p passes, 19 ok.
- ux_lesson_house: 1 FAIL «step 15 counts itself: trees behind the house». It is the foliage step on a new map. Owner: wf-assets.

Batch 3 (d0e3ac2): the suite's fails were t5p, t7s, rt_paint and assets_a2. They ran without a scale argument, and on the
branches' own exes at 1.0 they all pass. On batch 4 at 1.0, t5p and a2 pass. The cause was frame-counted strokes
(fixed by terrain 6d81ec8). ux_walk had 2 fails:
- «hidden:plate:back» on screen (wf-ux);
- item 7 «Проверка света». This is check timing, not light (wf-light). The fix goes in ux_walk.py on ux: wait on
  `status.light_check.dark_busy` instead of a frame count.

## FIRST next session: save-safety (wf-app). Not in tonight's batches or the real Python files
It needs an independent review first; the report goes to `tools/map-editor/CODEX_REVIEW_3.md`.
- Branch `save-safety` (worktree scratchpad/wt_safe) holds 3 commits on integration d0e3ac2: fff928f, 11651f1, 020621e. app-save-async
  is folded into it.
  - N02: a build starts only from a saved and recorded revision, read from out/.build_input.vmf (buildjob.rs, actions.rs).
  - N07: the id high-water mark is kept across saves, plus a whole-step undo check (doc.rs, editor.rs).
- Python: two anchored patches for build_hammer/tools/edits.py, both in wfedit-app scripts/py:
  - undo_removal_edits.py (N03)
  - one_generation_edits.py (N01)

  Apply them after the batch-3 chain already in the real file (world_key … vpk_index). The two can go in either order.
  Make a py_history copy first.
- Required proof before merge and before writing the real file:
  - wf-app's 14 save cases are byte-identical (c4_delete only gains a `_gone` tombstone);
  - the crash fixtures pass (save_undo_removal.py, save_stops.py with fault_ed.py and run_ed.py);
  - review1, brush_rt, carry, rt, rt_disp, rt_water, rt_water2 and rt_whole pass;
  - cx34 passes, and cx34 #3 passes only once undo_removal is in the real edits.py.

## Queued, not merged (take in this order)
- assets a08a017, wf-assets' final for tonight: 899e8a8, 322f3bb («физ.» mark), a7a5ee7 (ghost box for an Alt-copy) and the a08a017 assets_phys
  timing fix (move, a few frames, then click). It sits on top of 9986f3c, which is in batch 5. 899e8a8: the catalogue leaves out models the mounted content has no file for (kept aside,
  not dropped; catalog.rs, main.rs catalog_poll). Check: assets_catmiss.py, b3, src.
- assets 9986f3c (ready, already merged on top of integration d0e3ac2; it includes caf3e0b): B3/B4 build strip, Alt-copy, ux_lift's
  Alt after the press, and models with prop_data and no allowstatic placed as prop_physics (vbsp used to delete them as statics).
  Checks: assets_a2, src, b1–b3, altcopy, assets_phys, ux_handles, ux_lift, ux_deck.
- (in batch 5) house d9666db (on top of 6a69e4b; it includes 997420d): default materials come from the game's archives, chosen per map
  (base hl2/garrysmod; the Widows Field set only for `*widowsfield*`), plus `info` builds `card` separately. Also h7_exact.
  Checks: h2, h_plinth, h4 + vbsp, h7_exact.
- (in batch 5) ux 81f103c (on top of a55f272): «Обучение» opened from «Как пользоваться» and from «С чего начать»; long titles wrap.
- world 18ae88f (on top of 4c061b9, which is in integration): 976c906 («Мир» as the third right-panel tab, sky fog, moon disc,
  colour table picker) and beaa1a8 («Звуки места»: soundscape zones in 3D and the top view, with an additive listen.rs API).
  env.rs: keep both moon_short and the world fields. Checks: world_panel, world_sounds, ux_groups.
- main fd13fa6 (on top of integration 133297e): «Блок», «Вершины» and «Резать» become tiles in the «Строить» row. A hand edit of an rh_part
  drops the recipe and keeps the brushes as a plain func_detail in the same undo step. toolgroups.rs: keep one copy each of
  tool.block, tool.vertex and tool.clip (light added them too).
  Checks: reclock, s6c1, s6c3–s6c6 pass; s6c7 fails on the release notice only. run_checks.py takes the s6c* scripts from
  scratchpad/<name>.py, so copy them there from the repo first.

## Rig notes (scratchpad/sbmerge)
- `setup_checks.py` builds the check copies; run it without `| Select -Last 1` once, since an assert there leaves stale copies
  (this happened when house's hlib changed proc.wait to 90).
- rt.py takes the Python dir as its first argument (`run.ps1 rt.py 1500 '' <py dir>`).
- `sbmerge/py` currently holds byte copies of the real edits/owner_edits/buildmodes. The sandbox chain with
  `-threads 6` is in `py_chainS`.

## Python (outside git)
Applied to the real files on 11-30 at 03:20. The copies from before the write are `tools/map-editor/py_history/*.2026-11-30_before-batch3-chain`
(edits, owner_edits, hcommon, regen).
- edits.py 678FB4D8270A → A5D3E9E59E5A. Changes: world_key (sbworld/world_key_patch.py), a status line for world_key,
  sbopt/to_entity_edits.diff (with `check`), wfedit-app save_speed_edits.py, vpk_index_edits.py.
- owner_edits.py 9EED8D412338 → 022786F72265. Changes: world_key, sbopt/to_entity_owner_edits.diff.
- buildmodes.py, hcommon.py and regen.py are unchanged.
- Proof before the write: the sandbox ran these exact contents (edits differs only by the sandbox `-threads 6` line).
  review1, opt_fix, brush_rt, carry and rt* all passed. After the write, byte copies of the real files gave review1 4,
  brush_rt 20, carry 14 and rt 18, all with 0 fails. The batch 4 round trip ran on them too.
- Not applied. Take them in this order, through `scratchpad/sbmerge/py_chain.ps1 -Out <dir>`, which applies the chain to copies
  and refuses on the first failed anchor:
  1. wfedit-app scripts/py/save_speed_hcommon.py → build_hammer/tools/hcommon.py
  2. save_speed_regen.py → regen.py

     Both are untested in place: hcommon resolves paths from `__file__`, so the sandbox never ran them. Test them
     in place after a py_history copy.
  3. sbopt/build_pack.diff → pack.py and sbopt/build_buildmodes.diff → buildmodes.py (opt; check opt_build.py)
  4. sbassets/pipeline_project_content.patch → pipeline.py (WF_PROJECT_CONTENT)

  There are copies of the patches and the chain script in `tools/map-editor/py_history/pending_2026-11-30/`, in case the scratchpad is cleared.
  The save_speed scripts live in the wfedit-app worktree.
