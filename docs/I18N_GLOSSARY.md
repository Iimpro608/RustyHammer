# English interface: glossary and rules

The Russian text in the code is the source. English lives in `assets/lang/en.json`:

```json
{
  "plural": { "блок|блока|блоков": "block|blocks" },
  "text":   { "Сохранить": "Save", "Выделено {} из {}": "{0} of {1} selected", "Русский": null }
}
```

- `text` — key: the Russian string exactly as the code writes it (`\n` included). A key with `{}` is a
  `format!` string; its blanks are numbered in the English: `{0}`, `{1}`… (any order), `{}` takes the next one.
  `{0|block|blocks}` writes the word for the number in blank 0. A blank that holds Russian is translated on its
  own (a name the dictionary knows), numbers and user names stay.
- `null` — deliberately left as it is (the language names, text that never reaches the screen).
- `plural` — the three Russian forms given to `names::plural` / `time::plural` / `names::count`, English
  singular and plural.
- Tokens `{key:…}` and `{mouse:…}` stay exactly as in the Russian, each one.
- Keep line breaks, leading and trailing spaces and the punctuation frame (`: `, ` — `, `…`).
- After a merge: `python scripts/i18n.py missing` lists the strings without an entry; `text_fit.py` with
  `WF_LANG=en` walks the interface and fails on any painted Russian (`WF_SHOTS/cyrillic.json`).

## Style

Plain, friendly English for someone who has never made a map. Short imperative buttons in sentence case
(«Сохранить карту» → “Save map”). No engine jargon where the Russian avoids it: no “brush”, “entity”,
“displacement”, “func_detail”, “hammer units”. Source terms stay only where the Russian shows them too
(`areaportal`, `prop_static`, `info_player_start`, VMF, BSP). «» → “”. Units: м → m, ед. → units,
мин → min, с → s.

## Terms

| Russian | English | note |
|---|---|---|
| блок | block | any solid piece of the map; never “brush” |
| вещь | object | anything placed: a model, a lamp, a sound, a spawn point |
| объект (точечный) | object | |
| модель | model | |
| земля | ground | |
| рельеф | terrain | the shaped ground |
| заготовка | prefab | |
| область (сборки) | area | |
| карта | map | |
| сборка, собрать | build, build (the map) | compiling into a playable map |
| «Строить» (группа), строить | “Construct”, construct | walls, rooms, houses; kept apart from “build” |
| грань | face | |
| сторона | side | |
| стена / комната / дом / крыша | wall / room / house / roof | |
| постройка | building | |
| проём | opening | door, window, arch in a wall |
| лестница | stairs (ladder for a climbing ladder) | |
| ограда, забор | fence | |
| фундамент | foundation | |
| материал / текстура | material / texture | |
| наклейка | decal | |
| надпись | lettering | 3D text made of blocks |
| вырезать, разрез | cut, cut | |
| режим | mode | |
| инструмент | tool | |
| карточка | card | the panel of the selected thing |
| панель / окно | panel / window | |
| слой | layer | |
| набор (моделей) | pack | |
| каталог | catalogue | |
| ресурсы | resources | |
| свет, лампа, источник света | light, lamp, light source | |
| точка появления | spawn point | |
| игрок | player | |
| механизм, действие | mechanism, action | |
| зона | zone | |
| рычаг, кнопка | lever, button | |
| верёвка | rope | |
| растения, рассыпать, стереть | plants, scatter, erase | |
| кисть | brush (painting tool) | only the painting tool |
| вода, туман, небо, погода | water, fog, sky, weather | |
| дорога | road | |
| выделение, выбрать | selection, select | |
| отменить / вернуть | undo / redo | «Отменить» on a running build: Cancel (`Отменить@сборка`) |
| «Показать» | “Show” | flies to the selection, and shows hidden things |
| «Повторить» | “Retry” | |
| «Вернуть к этому виду» | “Back to this state” | history of an object |
| Esc — хватит | Esc — done | |
| окраска (модели) | skin | |
| служебный блок, служебная грань | helper block, helper face | |
| размыть / обветрить (кисть земли) | soften / erode | |
| сетка, привязка к сетке | grid, snap to grid | |
| вид, вид сверху | view, top view | |
| подсказка | hint | |
| урок, «Обучение» | lesson, “Learn” | |
| «Справочник» | “Guide” | |
| проблемы, лимиты | problems, limits | |
| оптимизация | optimization | |
| навигация (ботов) | navigation | |
| общая правка, «Править вместе» | shared editing, “Edit together” | |
| автокопия | auto-backup | |
| ЛКМ / ПКМ / колесо | LMB / RMB / wheel | mouse chips |

A word with two meanings in Russian gets a place: the code asks `lang::tr_in("Отменить", "сборка")`, the
dictionary holds «Отменить@сборка»; without that entry it falls back to the plain word.
