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
- **Matching** (`lang::translate`, memoised per string): exact entry (also the same words lower-cased inside a
  sentence or as an upper-case heading) → chips as tokens → a `format!` pattern of the whole text (blanks
  matched lazily and greedily; each filled part translated on its own; `{0|one|other}` for English plurals;
  blanks side by side `{}{}` load as one when the English keeps them together) → line by line → decoration
  stripped (icons, bullets, numbers, `:`, `…`) → a trailing `(…)` alone → split at every ` · `, `. `, ` — `,
  `; `, `: `, `, ` outside quotes and each part alone. A loose pattern (few Russian letters of its own) only
  counts when nothing Russian is left. Not found → Russian.
- **A word with two meanings** gets a place: `lang::tr_in("Отменить", "сборка")` reads «Отменить@сборка»
  (Cancel on a running build; Undo elsewhere).
- **Language setting**: «Язык / Language» first on «Настройки → Общее», Русский / English, applied at once
  (the next frame lays out in the new language), saved as `lang` in settings.json — the field is left out of
  the file while unset, so the control port's `settings` stays as before. First start: saved choice → `WF_LANG`
  → Russian when the settings file already existed (everyone who used the editor before) or under `--control`
  (checks) → otherwise the Windows display language: Russian if Russian, English for everything else.
- In Russian every entry point returns at once: no lookups, same text, same control-port answers.
- Numbers: `names::num` writes a decimal point instead of a comma in English.

## What it cannot catch (and what is done about it)

- Text glued from pieces no key covers: the separator split catches most; the rest shows in the Russian-free
  walk and gets a hand entry. Every walked screen is clean now; screens no walk reaches are covered only by the
  dictionary (0 strings missing), not by a run.
- Same Russian, two meanings: one English per key unless the site uses `tr_in` (done for the build's cancel).
- A pattern whose blanks sit around words it shares with its fillers can split at the wrong place
  («Пара {} {}» over a name with a space): the split that leaves no Russian wins; not seen on the walked screens.
- Status lines filled in one language stay so until replaced after a switch (one line, gone at the next action).
- Search: settings, command search and the guide match English words in English; catalogue tags and the
  sound list match Russian words only.
- User data (map names, typed names, peers' names) stays as typed, except a name that equals a dictionary key.
- 130 strings stay Russian on purpose (data the code matches against, file names, the language's own name).

## Tools

- `scripts/i18n.py static|missing|stats|painted` — every Russian literal (lexes Rust: comments, test modules,
  log macros skipped; `format!` strings as patterns; plural triples), and what the dictionary lacks.
- `text_fit.py` with `WF_LANG=en` — also collects every painted text with Russian letters on every walked
  screen into `WF_SHOTS/cyrillic.json` and fails on them (exceptions: the language names, user data).

## Numbers (dictionary at the last commit)

- Interface strings 7 710 (9 971 sites, 1 232 patterns): translated 7 580, kept Russian on purpose 130,
  missing 0. Plural triples 42 / 42. Entries in en.json: 8 119 text (with the pending branches' 406 new
  strings and «Отменить@сборка»), 44 plural.

## Proof (build of the branch, sandbox `en\sbux`, own port, real input)

| check | result |
|---|---|
| `text_fit` English, 1280x800, scale 1.0 / 1.25 / 1.5 — no overflow, no Russian on 46 walked places | green / green / green |
| lessons in English to the end: look (25 checks), place (19), blocks (20); Russian painted at their frames | green; none (only the search word the check types) |
| `text_fit` Russian 1280x800 | green |
| `ux_settings` Russian 1280x800 | green (61) |
| Russian on the control port, same steps on 4dab455 and on this branch (start, 4 menus, settings, limits, guide, 3 modes): painted lines and every named rect | identical, except the frame counter and the new «Язык / Language» row in «Настройки» |
| settings.json after a Russian run | byte-for-byte the same as on 4dab455 |
| `cargo test` | 640 passed |

Not run: the other ux_* checks in Russian (the change is the hook, which returns at once in Russian, plus the
settings row covered by `ux_settings`), the walks at 1600x900 in English, the game.

## Status

- [x] measured, design
- [x] mechanism + setting builds, first screens in English
- [x] extraction tool + Russian-free walk
- [x] dictionary (integration), lessons; pending branches' strings
- [x] layout at 1.0 / 1.25 / 1.5 in English (no overflow found: shorter words did it)
- [x] Russian unchanged, lessons in English, language review (8 parts) and code review — confirmed points fixed

Next: when a pending branch lands, `python scripts/i18n.py missing` lists what it adds that the dictionary lacks.
