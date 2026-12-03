# lessons2: передача дел (03.12, вечер)

Ветка `lessons2` от `26076da`, копия `wfedit-lessons2`. Что сделано по существу — `STATUS_lessons.md`.
Голова ветки — последний коммит «Уроки: покрытие, выбор текстов и состояние ветки»; дерево чистое.

## Уроки
Готовы и проверены (своя проверка нажатиями зелёная при 1.0, «Показать» по всем шагам — `ux_lesson_show.py@id`):
opening, figures, road, turn, things, prefab, mech2, house2, areas, history, keys, together.

Готов, проверка урока зелёная, но «Показать» не проверен на последней сборке: **points**. На прошлой сборке
«Показать» на шагах 4–5 (отверстие) не попадал: инструмент брал только выбранный блок. Исправлено
(`src/ui/shapecut.rs`: мимо выбранных — любой блок под курсором; в уроке два Esc перед «Отверстием»), собрано,
cargo test зелёный, но `ux_lesson_points.py` и `ux_lesson_show.py@points` на этой сборке не запускались.

Не начато: нет. Чего нет в уроках и почему — `docs/LESSON_COVERAGE.md`.

## Проверки (песочница scratchpad/sb/ux, окно 1600×900, порт 27793)
- Все 30 `ux_lesson_*.py` при 1.0 без сбоев (числа ok): areas 22, back 37, blocks 20, build 27, copy 13, drop 11,
  faces 14, figures 26, game 13, ground 16, history 22, house2 29, keys 17, light 16, look 25, mech 13, mech2 22,
  new 14, offer 16, opening 25, place 19, points 25, prefab 24, resume 17, road 26, shapes 18, show 13, things 26,
  together 16, turn 26. Часть — на сборке до двух последних правок (подпись урока поверх окна, обрезка описания
  в списке, прокрутка руки, `drawing_areas`, вырез мимо выбора); после них перепрогнаны areas, points, figures,
  back, resume, show, together, offer, keys и все 13 `show@id`.
- `ux_lesson_show.py@id`: opening 10, figures 11, road 11, turn 10, things 10, prefab 12, mech2 12, house2 13,
  areas 9, history 10, keys 11, together 11 (шаг 6 — только прочитать, «Показать» не нужен); points — см. выше.
- Масштаб 1.5, пять первых уроков: look 25, place 19, build 27, blocks 20, ground 16 — ничего не ломается.
- text_fit.py 1280×800, ux_mousehints, ux_keybind bind и proof — без сбоев.
- cargo test: 625 прошли, 0 упали.

## Не запускалось
- `ux_lesson_points.py`, `ux_lesson_show.py@points` на последней сборке.
- `ux_keyhints.py`: прогон прерван на середине (107 строк ok, сбоев не было); `cut_shapes.py`, `free_cut.py`
  после правки выреза — не запускались.
- `ux_keybind.py again` и `broken`; text_fit при 1600×900; масштаб 1.25.
- Промежуточные коммиты (по уроку) по отдельности не собирались — собрано и проверено только итоговое дерево.
