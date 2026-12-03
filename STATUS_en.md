# STATUS_en — English interface

Branch `en` (worktree `wfedit-en`), from `integration` 4dab455.

## Measured on integration 4dab455 (`python scripts/i18n.py stats`)

- Russian string literals in `src/` and the lessons: 10 439 sites, 7 954 distinct; 168 of them only in log
  lines (not shown). Interface strings: **7 708 distinct at 9 971 sites**, of them **1 231 `format!` patterns**
  with blanks, plus **42 plural triples** given to `names::plural` / `time::plural` / `names::count`.
- About 286 000 characters / 47 600 words of Russian. Lessons: 27 JSON files, 301 strings (`say`, `title`,
  `about`, `part`, `learned`).
- How text reaches the screen: almost all through egui widgets (`label`, `button`, `RichText`, tooltips,
  `Window::new`, `ComboBox`, `painter.text`) with literals or `format!` at ~10 000 call sites in ~200 files;
  hints and lessons through `cmds::fill` (tokens `{key:…}`, `{mouse:…}`); plurals through three helpers;
  status lines and errors from deeper layers as `String`s that end up in a label. There is no label helper that
  all text passes, but every one of them ends in one function: epaint `FontsView::layout_job`.
- Outside egui: native file dialogs (rfd titles and filters, 25 literals) and the window title (no Russian).

## Design

- **Russian stays the source.** Nothing in the code is rewritten; other branches merge as before. English is
  `assets/lang/en.json` (`text`: Russian → English or null; `plural`: "one|few|many" → "one|other"),
  built into the program; `WF_LANG_FILE` reads another copy without a rebuild.
- **Three catch points**:
  1. `vendor/epaint` — epaint 0.36.2 with one hook (`set_text_hook`) at the start of `layout_job`, wired by
     `[patch.crates-io]`. `lang::hook` rewrites the job's text there; every label, button, tooltip, window
     title and painter text passes it. A `TextEdit`'s own text (the only layout with
     `keep_trailing_whitespace`) is skipped: user input is never touched and the caret stays right.
  2. `cmds::fill` — a hint or lesson sentence is translated whole with its tokens before keys and mouse chips
     are put in; mouse chips have English labels (LMB / RMB / wheel). A chip laid out without `fill` is turned
     back into its token by the hook (`mouse::unfill`).
  3. `lang::plural` — the three plural helpers ask the dictionary for the English pair.
- **Matching** (`lang::translate`, memoised per string): exact entry → chips as tokens → line by line →
  decoration stripped (icons, bullets, `:`, `…`) → `format!` patterns (blanks matched, each filled part
  translated on its own, `{0|one|other}` for English plurals, numbers and names kept) → a trailing
  `(…)` alone → split at ` · `, `. `, ` — `, `; `, `: `, `, ` and each part alone. Not found → Russian.
- **Language setting**: «Язык / Language» first on «Настройки → Общее», Русский / English, applied at once
  (the next frame lays out in the new language), saved as `lang` in settings.json — the field is left out of
  the file while unset, so the control port's `settings` stays as before. First start: saved choice → `WF_LANG`
  → Russian when the settings file already existed (everyone who used the editor before) or under `--control`
  (checks) → otherwise the Windows display language: Russian if Russian, English for everything else.
- In Russian every entry point returns at once: no lookups, same text, same control-port answers.
- Numbers: `names::num` writes a decimal point instead of a comma in English.

## What it cannot catch (and what is done about it)

- Text built by gluing pieces (`push_str`, `+`) that no single key covers: the separator split catches most;
  the rest shows in the Cyrillic walk and gets a hand entry.
- Text cut to fit by the code before egui sees it (an elided name): the cut Russian has no entry.
- A blank between two blanks with nothing between them (`{}{}`): skipped (cannot be split).
- Native dialogs: wrapped with `lang::tr` by hand (25 literals). Search: the settings search also matches the
  English labels; other searches (catalogue tags, command search) match Russian words only — not covered.
- User data (map names, typed names) stays as typed; a user name that equals a dictionary key is translated.

## Tools

- `scripts/i18n.py static|missing|stats|painted` — every Russian literal (lexes Rust: comments, test modules,
  log macros skipped; `format!` strings as patterns; plural triples), and what the dictionary lacks.
- `text_fit.py` with `WF_LANG=en` — also collects every painted text with Russian letters on every walked
  screen into `WF_SHOTS/cyrillic.json` and fails on them (exceptions: the language names, user data).

## Status

- [x] measured, design
- [ ] mechanism + setting builds, first screens in English
- [ ] extraction tool + Cyrillic check
- [ ] dictionary (integration), lessons
- [ ] pending branches' strings
- [ ] layout at 1.0 / 1.25 / 1.5 in English
- [ ] Russian checks unchanged, lessons in English, reviews
