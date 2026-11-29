# Branch app: status on 2026-11-29 06:40

Written by the lead at stop. The `wip:` commit 63221b0 holds batch 3 (src/ui/explain.rs) complete: checked after the commit, it compiles, 40 tests pass, and it was verified through input (shots b3_* in the sandbox). The list of what cannot be selected and why went to the lead in the batch 3 report.

## Done (verified through input unless noted)
- Batch 1 (7943cb9): name Rusty Hammer, exe rusty-hammer.exe, «О программе», data folder copy to %LOCALAPPDATA%/RustyHammer, start screen with recent maps, drag-and-drop, File menu, plain-map lossless save, Save As, unsaved-changes dialog. Launchers open_wfedit.bat / open_rusty_hammer.bat in build_hammer.
- Batch 2 (e988328): «Проект» window (mounts, per-map settings, relative paths), Сохранить версию, «Копии карты» with diff and restore, export selection / import VMF (control commands only), GMA mount, MCP tools project/save_version/backups/export_vmf/import_vmf.

## Not done
- Emblem `assets/brand/emblem.png` (owner's logo, committed in the wip commit) → embedded exe icon (.ico 16–256), window icon, start screen, About, top bar.
- Exe self-sufficient outside cargo's tree: `catalog.rs:178` compiles in the path to scripts/wf_export.py, so a moved exe has no catalogue (QA rig note).
- Install script to a stable folder (e.g. tools/map-editor/RustyHammer/) with Start-menu and Desktop shortcuts «Rusty Hammer»; the owner wants to start an exe/shortcut, not a .bat.
- Batch 3 leftovers: the tool-texture brush reason is untested in the app. Brushes stay clickable with the «Браши мира»/«Вода» layer off (brushes::click and Brushes::ray ignore layers_off; brushes.rs belongs to wf-rust).
- Main not merged into app since 63221b0.
- QA items in this area: #5 (no UI way to rebuild the working copy), #26, #32, #33, #36.

## Untested
Native file dialogs, taskbar icon in a visible window, GitHub link click, launchers with the real exe.

## Not merged into main
Merge needs the regression scripts in `wfedit/scripts/checks/` run afterwards.

## Update 06:41: batch 3 is done
Commit 63221b0 is the final batch 3 code: it compiles, 40 tests pass (per the branch author). Explain-in-place: the status line shows a lock icon, the reason and a fix button; control/MCP `explain {at:[x,y]}`. Untested: a tool-texture brush.

What cannot be selected and why:
1. Hidden with H (editor.rs:579). 2. Layer switched off (main.rs:863). 3. «Только мои правки» on. 4. Past the foliage limit. 5. Something nearer in front; clicking again steps to the next. 6. Box selection takes only visible things whose origin is inside the frame, never brushes (ui.rs:955).
7. Displacements: never selectable or editable (brushes.rs:405, 1162). 8. Brushes with tools/ on every side (scene.rs:348, brushes.rs:412). 9. Brushes hidden with brush «hide». 10. A brush with a displacement or the ground more than 1 unit in front (brushes.rs:1561). 11. A brush entity has no marker of its own. 12. Undo of a brush whose owning entity left the file after a save is refused (editor.rs:503).
Inconsistency, not fixed: with «Браши мира» or «Вода» off, brushes are invisible but still selectable (`brushes::click`, `Brushes::ray` ignore `layers_off`).
