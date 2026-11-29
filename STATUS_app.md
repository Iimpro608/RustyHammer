# Branch app: status on 2026-11-29 06:40

Written by the lead at stop; the last commit `wip:` holds unfinished batch 3 (src/ui/explain.rs) and was not verified to compile.

## Done (verified through input unless noted)
- Batch 1 (7943cb9): name Rusty Hammer, exe rusty-hammer.exe, «О программе», data folder copy to %LOCALAPPDATA%/RustyHammer, start screen with recent maps, drag-and-drop, File menu, plain-map lossless save, Save As, unsaved-changes dialog. Launchers open_wfedit.bat / open_rusty_hammer.bat in build_hammer.
- Batch 2 (e988328): «Проект» window (mounts, per-map settings, relative paths), Сохранить версию, «Копии карты» with diff and restore, export selection / import VMF (control commands only), GMA mount, MCP tools project/save_version/backups/export_vmf/import_vmf.

## Not done
- Emblem `assets/brand/emblem.png` (owner's logo, committed in the wip commit) → embedded exe icon (.ico 16–256), window icon, start screen, About, top bar.
- Exe self-sufficient outside cargo's tree: `catalog.rs:178` compiles in the path to scripts/wf_export.py, so a moved exe has no catalogue (QA rig note).
- Install script to a stable folder (e.g. tools/map-editor/RustyHammer/) with Start-menu and Desktop shortcuts «Rusty Hammer»; the owner wants to start an exe/shortcut, not a .bat.
- Batch 3: explain-in-place for things that cannot be selected, and the plain list of what cannot be selected and why (the owner asked); MCP parity.
- QA items in this area: #5 (no UI way to rebuild the working copy), #26, #32, #33, #36.

## Untested
Native file dialogs, taskbar icon in a visible window, GitHub link click, launchers with the real exe.

## Not merged into main
Merge needs the regression scripts in `wfedit/scripts/checks/` run afterwards.
