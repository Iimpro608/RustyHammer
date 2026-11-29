# Branch app: status on 2026-11-29 15:05

## Done (verified through input unless noted)
- Batch 1 (7943cb9): name Rusty Hammer, exe rusty-hammer.exe, «О программе», data folder %LOCALAPPDATA%/RustyHammer, start screen with recent maps, drag-and-drop, File menu, plain-map lossless save, Save As, unsaved-changes dialog.
- Batch 2 (e988328): «Проект» window, Сохранить версию, «Копии карты», export/import VMF, GMA mount, MCP tools.
- Batch 3 (63221b0): explain-in-place (why a thing cannot be selected).
- Batch 4 (this commit), main merged first (e5c9dca):
  - Emblem: `scripts/make_app_icon.py` builds `assets/app/rusty_hammer.ico` (16, 20, 24, 32, 40, 48, 64, 128, 256), `rusty_hammer.png` (256) and `rusty_hammer_small.png` (64, no plate) from `assets/brand/emblem.png`. 32 px and below use the drawing without the «IOBI» plate; 16–20 px also crop the tooth tips. build.rs embeds the .ico in every exe; the window icon comes from that resource. Start screen header 64 pt, About 96 pt, top bar 22 pt; the program scales the emblem to the exact pixel size (area average plus a light unsharp mask).
  - Self-sufficient exe: release builds are window programs (no console) and attach to the parent console when there is one. `app::resource_dir` finds `scripts/` and `assets/` next to the exe, then a few levels up (cargo), then the source tree. wf_export.py takes the Hammer tools folder as an argument (from the project's edits.py path), so it no longer depends on where the script lies.
  - Catalogue: Russian message, first-build note, «Повторить» button; the raw output (traceback) goes to the log once per failure, not every frame.
  - Install: `scripts/install.ps1` / `uninstall.ps1`, launcher `src/bin/rusty-hammer-launcher.rs` (installed as RustyHammer.exe). Layout `<target>/versions/<ver-stamp>/` + `current.txt`; a running copy keeps its folder; an old folder in use is kept (rename test), the rest pruned to the last two.
  - QA #5: «Файл → Пересобрать рабочую копию» and the same button under a start-screen error about the working copy; edits.py failure shows its own last line, the full output goes to the log. #26: status-line errors without a Russian wording say «действие не выполнено, подробности в журнале»; a few more wordings. #32: «Как пользоваться» opens by itself only on the very first start. #33: exit and «Сохранить изменения?» questions are modal (backdrop click does nothing, Esc cancels, hotkeys blocked); answers and saves are logged. #36: «Сбросить настройки» with a confirmation, outside the scroll; keeps the tour flag and «не проблема» marks; «Постройка везёт вещи» switch added.
  - Input rig: new step `"close_window"` (the window's close button).

## Verified (sandbox install, port 27800, --hidden, shots in scratchpad/app2/shots)
Installed copy via its launcher on fresh profiles: start screen with emblem (i1), About (i2), first catalogue build from the installed scripts (i3, log shows `versions/…/scripts/wf_export.py`), top bar (i4, i18), recent with picture and date (i5), second launch without help (i6), exit modal (i7, i17), settings reset (i11), catalogue failure with unwritable data folder → Russian text + Повторить → built (i12–i14), rebuild of the working copy from the File menu (i15, i16), install while running ×2, next start runs the new version, uninstall. Embedded icon extracted from the exe resources: scratchpad/app2/exeicon/exe_icon_{16,32,256}_view.png. 40 tests pass.

## Untested
Taskbar, Alt+Tab and Explorer view of the icon (hidden window; the owner sees it). Native file dialogs, GitHub link click, a real double-click on the shortcut, a console attached from cmd.exe (output went through redirected handles in tests). Shortcuts were written only into sandbox folders.

## Not merged into main
Merge needs the regression scripts in `wfedit/scripts/checks/` run afterwards. Inconsistency left from batch 3: with «Браши мира»/«Вода» off, brushes are invisible but still selectable (brushes.rs, wf-rust's area).
