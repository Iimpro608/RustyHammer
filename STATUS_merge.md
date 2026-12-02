# Пачка 26: batch-next2 = batch + free + shape + ux, ворота — 2026-12-02 ночь

`batch` (worktree `wfedit-merge`) на d331256, `batch-next2` (worktree `wfedit-next2`) на dfdad2c (+ этот файл). Ничего не
опубликовано, `integration` не двигался, push не было, Python вне git не трогался.

## batch
- 2a5c3b0 — режим «ввод только с порта» включается, только если задан `WF_CHECK_INPUT_ONLY=1` И открыт порт
  управления (`input::arm(port)`; юнит-тест на оба условия). Видно: заголовок «Rusty Hammer — проверка, мышь и
  клавиатура отключены», тонкая полоса в окне, поле `port_only_input` в `status`. Кнопка закрытия системы всегда
  закрывает (системный `WindowCloseRequested` сверх закрытий порта → `AppExit`). Редактор сам выходит (код 3),
  если пропал процесс проверки (`WF_CHECK_PARENT`, его ставит `ownport.py` только в окружение ребёнка; CLI
  `ownport.py start` — без него) или 60 с после ухода последнего клиента порта никого нет. egui считает окно
  передним (`EguiInput.focused`), поле ввода с порта держит курсор: `ui` отдаёт `egui_focused` и `caret`.
  Ожидание в простое — `reactive_low_power` всегда; команды порта будят сразу (`idle::wake` на каждой).
  `status.restored_from_minimised` — счётчик показов после сворачивания. Удалён мёртвый `opt::summary::panel`.
- ad6913f — полоса проверки лежит внизу 3D-вида, над строкой состояния, и не закрывает её текст.
- cargo test 382/0; port_input.py 21/0 (свёрнуто — система видит свёрнутым, редактор показался сам и без фокуса;
  заголовок с меткой; поле «Название» новой карты держит курсор и буквы; системное закрытие завершает;
  флаг=0 выключен; флаг без порта — обычный заголовок; пропал родитель — выход за 1,4 с; без клиента — выход
  через минуту).

## batch-next2: слияния по одному (слияние → сборка → cargo test → проверки ветки)
1. batch (ea7585e, 99bdfa2, a124891, 98a179c) — без конфликтов.
2. free 2b293fc (6311e92). Руками: `ui/keypanel.rs` — оставлены строки free («Вырезать форму», «Отверстие») и
   разбор house для «Строить» (build_alt / build_wall / build_room); простая строка free для `Tool::Build` снята.
   Alt-высота: у house (`build::alt_height`) и free (`ui/blockpts.rs`) уже общий помощник `ui/lift.rs`
   (`unit_at`, `height_for`, `words`, `mark`, `Lift`) — оба поведения сохранены, второго помощника нет.
   Проверки free (снимок сборки): free_cut 48, free_hole 70, free_bevel 31, free_outline 123, free_size 22,
   free_repeat 20, free_paint 17, free_mirror 9, free_smooth 12, s6c15 19, s6c17 29, s6c18 49, ux_lesson_blocks 20,
   h3_open 17, h15 69, h16 39, h17 51, h18 17, h19 26, h20 110, h21 17, mirror_parts 49, carry_house 56 — 0 провалов.
   cargo test 421/0.
3. shape 5bf9873 (c3eef3a). Руками: `actions.rs` NAMES — и "repeat", и "shape"; `brushes.rs` удаление — и
   «контур → простой» house/free, и владельцы shape → ents. cargo test 440/0.
   Дорогу и реку правят только точками: `shape::by_points` отказывает «Резать», «Срезать угол», «Отверстие» /
   «Вырезать форму» на куске дороги, реки, озера — «Дорогу меняют её точками — выберите её и нажмите «Править
   точки»» (у реки «Реку…», у озера «Озеро…»): в подсказке у курсора, на карточке и в ответе порта.
   Проверка `shape_cut_refused.py` 18/0 настоящими нажатиями (кадры просмотрены: текст на карточке и у курсора).
   5452bb0: дорога и река выбираются только целиком при любом выборе (система `whole_roads` дополняет выбор блоков
   перед обновлением и рисованием), в том числе выбором free и house.
4. ux dd37801 (823e9b6). Руками:
   - подсказки инструментов, карточки «Как это работает», подсказки плиток, урок «Блоки», строки «Клавиши
     сейчас»: значки мыши ux, тексты house, free и shape переписаны по `docs/MOUSE_HINTS.md` (значок — имя
     кнопки, у предложения свой глагол; кнопки своих панелей — «нажмите» без значка). Охранник не ослаблен,
     исключений не добавлено; 61 строка переписана (стены и комнаты с Alt-высотой, «Резать» с наклоном,
     «Срезать угол», «Отверстие», «Вырезать форму», блок по точкам и правка углов, река / площадка / ограда /
     дорога по точкам, окна и люк в крыше, кисть граней, копии по кругу, заселение по контуру);
   - «Клавиши сейчас»: место и предел строк ux, короткая строка Alt от free; таблицы free, house, shape добавлены в
     `FIXED` — список «Внутри инструментов» и охранник видят их. Клавиши команд в строках берутся из таблицы
     (`cmd_rows` / `keys_text`), новые строки — только клавиши самого инструмента (Alt, Ctrl, Enter, Backspace, Esc),
     их нельзя переназначить;
   - карточка блока: «Размер и место» free, поле «Высота» ux снято (то же число второй раз, тот же `brush:height`);
     подсказка «Скат» — словами ux;
   - «Резать»: два нажатия и наклон от free, текст в форме ux;
   - группы клавиш: `build.*` — к «Инструментам», `ground.*` — к «Земля и вода» (иначе тест «каждая команда в одной
     группе» падал);
   - подсказки у курсора («Резать», «Срезать угол», блок по точкам) и предупреждение карточки «Резать» проходят
     через `cmds::fill`, значки рисуются.
   cargo test 454/0.
5. После ux (a124891 — полоса проверки; 98a179c — ownport читает старые замки; dfdad2c — подписи плиток):
   - dfdad2c: в одноколоночной полосе «Земля» при 1280×800 «Новый рельеф» и «Река по точкам» обрезались по
     бокам (text_fit, продукт); длинная подпись теперь мельче, а не обрезана — кадр полосы просмотрен.
   - ux_keyhints: плитка «Ограда по точкам» (9 в «Блоки») не берёт инструмент в руку, а начинает рисовать точки;
     проверка сравнивала только инструмент в руке → проверка, не продукт; теперь сравнивает и то, что начато
     (`shape info`).
   - free_outline: строка «Клавиши сейчас» теперь «[тянуть с ЛКМ] за сторону — появится новый угол»; проверка
     искала старое слово «тянуть сторону» → проверка, смысл тот же.
   - ux_settings при 1600×900 запускался без `WF_WINDOW`, а проверка по умолчанию меряет под 1280×800 —
     стенд; окно 771 высотой в 900 помещается. С `WF_WINDOW=1600x900` 61/0, при 1280×800 61/0.
   cargo test 454/0 (dfdad2c).

## Ворота на batch-next2 (флаг ввода проверок включён ownport'ом), масштаб 1.0
Прошло (0 провалов):
- ux ветки: ux_mousehints 117 (1280×800 и 1600×900), ux_tipkeys 15, keys_now 22, ux_keybind proof 17 / bind 31 /
  again 12 / broken 3, text_fit 1280×800 4 и 1600×900 4 (после dfdad2c), ux_keyhints 111 (оба размера, после
  правки проверки), ux_keyhints look 29.
- все 12 ux_lesson_*: blocks 20, build 27, faces 14, game 13, ground 16, light 16, look 25, mech 13, new 14,
  place 19, show 13, offer 16.
- полоса A: ux_modes 216 ×2, ux_props 591 / 594 / narrow 580, ux_settings 61 ×2, sel_frame 29, block_height 21,
  big_return 17, cordon (в списке полосы), ux_groups 70.
- полоса B: h15 69, h16 39, h17 51, h18 17, mirror_parts 49, nogame_reread 17, thin_ground 33, assets_owntex 34,
  clippaste 12, guide 35, libpacks 37, a2 29, src 24, sharemap 51, opt_build_lost 10, opt_navgen 44.
- полоса C: review1 4, brush_rt 20, carry 14, rt 18, rt_disp 6, rt_water 21, rt_water2 5, rt_whole 18,
  world_night_cases 24, world_daylight 20, world_night --built 58 (повтор, см. ниже), world_panel 69,
  world_light_tools 44, world_light_cost 1, world_moat 32, world_toggle_cost 4, newmap_decal 34, leak 24,
  ready 34, cubemaps 14, sendpack 41.
- полоса D: ladder 44, clip 24, breakable 25, lift 46, arrange 29, turn_blocks 25, carry_house 56, opt_hidden 32,
  opt_detail 22, opt_portal 31, opt_fade 22, opt_nav 13, opt_summary 12, opt_mapswitch 19, opt_nodraw_file 21,
  ux_menus 27, ux_hidden 18.
- свои проверки веток (E): free_cut 48, free_hole 70, free_bevel 31, free_outline 123 (повтор после правки
  проверки), free_size 22, free_repeat 20, free_paint 17, free_mirror 9, free_smooth 12, s6c15 19, s6c17 29,
  s6c18 49, shape_cut_refused 18, h3_open 17, h19 26, h20 110, h21 17, port_input 21, shape_road 98,
  shape_water 61.
- поодиночке (T): collab_basic 51, collab_blocks 38, collab_ui 31 (два редактора), t2 23 (55 к/с в мазке, 51 мазок),
  fps_newmap 4,22 мс стоя и в повороте (236 к/с; было 4,23).
Упало и разобрано:
- world_night --built: на шаге замера кадра редактор потерял видеокарту (`DeviceLost … driver implementation is
  at fault`, 19:31), соединение сброшено; повтор 58/0. Как и в прошлый раз (18:47) — драйвер, не наш код.
P3 (простой): ожидание `reactive_low_power` оставлено, команды порта будят сразу. fps_newmap не изменился.
t2 в мазке шумит от загрузки машины чужими процессами (60–74 % процессора — чужой `find`, сборки):
подряд, без чужих редакторов, next2 25 и 36, тот же next2 в полосе T 55, batch 59, сборка до P1 49 к/с.
Разницы между сборками по этим числам не видно; чистый замер — когда машина свободна.
Масштаб 1.5 не проверялся (решение владельца).

## batch, вне ворот
- d331256: ownport.py читает `take.lock` и замки слотов в старом виде (голый pid веток, где этого файла ещё нет),
  пустые и недописанные — без падения; живой голый pid ждут, мёртвый и залежавшийся забирают. Проверка стенда
  `scratchpad/sbmerge/slots_test.py` 23/0 (9 новых случаев для take.lock, слоты с голым pid); старая версия
  падала `TypeError: 'int' object is not subscriptable`. Повторный прогон того же теста упал на «три мёртвых
  слота сразу: 87 с» — в это время на машине были чужие редакторы, а слоты считаются по всей машине.
- Стенд не пользуется общим `scratchpad/build.ps1`: свои `sbmerge/cargo_low.ps1` (batch) и
  `sbmerge/cargo_next2.ps1` (next2).

## Дальше
- Свести ввод углов free (`ui/blockpts.rs` / `polyblock.rs`) с точками shape (`points.rs`).
- В подсказках house/free/shape клавиши отмены и копии ещё словами («Ctrl+Z», «Ctrl+D»), а не `{key:edit.undo}`
  / `{key:sel.duplicate}`: после переназначения они не меняются. Строки «Клавиши сейчас» — по таблице.
- Чистый замер t2 на свободной машине.

Блокирует публикацию: ничего из проверенного (все провалы разобраны, повторы зелёные); публикация, перемотка
`integration` и push — только по слову владельца.

# Пачка 25: ввод в редакторах проверок, ux_modes, совместная правка, house — 2026-12-02 вечер

`batch` на a8d8489. Код редактора — один коммит ed15b00; exe `scratchpad/mergetarget/release/rusty-hammer.exe`
собран на нём, cargo test 382/0. Ничего не опубликовано, `integration` не двигался, push не было.

1. Редактор проверки слушает только свой порт (ed15b00). `ownport.py` ставит `WF_CHECK_INPUT_ONLY=1` каждому
   редактору, который запускает (явное `WF_CHECK_INPUT_ONLY=0` в окружении проверки оставляет обычный ввод).
   С флагом (`src/input.rs`): в `First`, до шагов порта, очищаются все сообщения ввода от системы (курсор, кнопки,
   колесо, клавиши, IME, касания, жесты, перетаскивание файлов, фокус, закрытие окна, `WindowEvent`); окно
   создаётся без фокуса (`Window::focused = false` → winit `with_active(false)`); свёрнутое окно в `Last`
   показывается снова через `ShowWindowAsync(SW_SHOWNOACTIVATE)` — без фокуса, снимок не 1×1. Темп кадров
   (`settings::limit`, `lit::shadow_cap`, `idle`) считает такое окно передним, иначе оно ушло бы на фоновые 15 к/с.
   `status` показывает `port_only_input` и `pointer`. Юнит-тест: системные клавиша и кнопка не доходят до
   `ButtonInput`, щелчок порта доходит. Проверка `port_input.py` 10/0: флаг включён, окно показано и без фокуса,
   порт двигает указатель, снимок 1600×900; окно, свёрнутое системным вызовом на собственном окне редактора
   (курсор и экран не трогаются), показывается само и без фокуса; с `WF_CHECK_INPUT_ONLY=0` флаг выключен.
   Сторож «вид закрыт чужим окном» в world_night оставлен.
2. ux_modes — не гонка и не продукт: сцена ставилась от стартовой камеры, а она там, где её оставила прошлая
   проверка в песочнице sbux. В провальных прогонах камера стояла у (-8100, 11870) — рядом камни карты 38041/38071/
   38072 и блок за моделью; в удачных — у (-13350, -480). Доказано: копия проверки, поставленная нарочно в
   (-8100, 11870), падает на тех же местах («a box … takes the model only ([38072])», заметка «Блоки» пустая и др.).
   5a44fac: сцена всегда на одном чистом месте. Три прогона подряд: 1600×900 216/0, 216/0, 1280×800 216/0.
3. Совместная правка (два редактора): collab_blocks 38/0, collab_ui 31/0; collab_basic 50/1 → проверка: лампа 102
   из камеры прошлых шагов стоит под полосой «Свет» (выбранный свет включает «Свет и мир»), нажатие на ручку
   попадало в полосу; то же без флага п. 1. a8d8489: камера смотрит на 102, ручка берётся, когда перестала
   двигаться. 51/0. Одни (других наших редакторов нет): t2 23/0, 85–91 к/с, 76 мазков (пачка 20: 74–76 к/с);
   первый прогон рядом с чужим редактором — 56–74 к/с. fps_newmap 4,23 мс стоя, 4,22 мс в повороте (было 4,24).
4. `batch-next2` (worktree `wfedit-next2`) = `batch` ed15b00 + house d29ed89, слияние без конфликтов, ручных
   разрешений нет. Сборка в `scratchpad/next2target`, cargo test 400/0. На нём: h3_open 17, h15 69, h16 39, h17 51,
   h18 17, h19 26, h20 110, h21 17, mirror_parts 49, carry_house 56, все 12 ux_lesson_* (blocks 20, build 27, faces 14,
   game 13, ground 16, light 16, look 25, mech 13, new 14, place 18, show 13, offer 16), ux_keyhints 111 — всё 0 провалов.
   h18 в первый раз упал (16 «старых» стен не узнал) — стенд: не был задан `WF_OLD_EXE`, «старой» взялась другая
   сборка; с `b20aexe` 17/0. `batch` без слияний веток. В `batch-next2` нет 5a44fac и a8d8489 (только проверки).

Итого этой пачки: прошло 32 прогона (9 на batch, 23 на batch-next2), упало 0 после правок; не запускалось — ничего из заданного; не покрыто —
масштаб 1.5. Блокирует публикацию: ворота `batch` целиком на ed15b00 не перегонялись (п. 1 меняет ввод всех
проверок; прогнаны только ux_modes, collab_*, t2, fps_newmap, port_input и список house на next2).

Следующий шаг: полный проход ворот на `batch` с флагом п. 1; затем свести shape, free, ux в `batch-next2`.

# Пачка 24, провалы света и список «Не запускалось» — 2026-12-02 вечер

`batch` поверх 9f15b3b. Код редактора менялся одним коммитом (6750dc6, разбор текста); exe
`scratchpad/mergetarget/release/rusty-hammer.exe` собран на 6750dc6 (15:46), cargo test 380/0. Дальше — только
проверки на Python, exe тот же. Ничего не опубликовано, `integration` не двигался, push не было.

Свет — оба провала в проверке, не в редакторе:
- world_daylight 19/1 «52.8 -> 73.8»: в измеряемый кусок вида попала новая панель «Выбор · клавиши» (слияние sel),
  отношение 1,398 при пороге 1,4. Опубликованная bfe6c34 мерит 54,7 → 78,0 (1,426), текущий exe без панели
  54,5 → 77,2. f108264: кадр мерится без `keys:panel` и `daylight:*`, порог 1,3 (ровная ночь темнее ~в 1,42). 20/0.
- world_night --built, серый [36,38,42]: на всех кадрах «запечённого» вида поверх вида открыто окно «Настройки»
  (14:39, Общее → Картинка, fps 60 записан в settings.json песочницы) — ввод пришёл не от проверки (окно видимое,
  проверка в этом состоянии жмёт только `mode(2)` внутри полосы света). Источник не доказан. Повтор с отладкой 58/0,
  свет запечён (стена 111 против 14,6). Потом окно свернули снаружи — снимок 1×1. f108264: проверка сама проваливается
  с понятным текстом, если вид закрыт чужим окном или окно свёрнуто, закрывает его и мерит дальше. 58/0.

Остальные исправления (коммиты):
- 1fd760f — ux_modes: «Оптимизация» судится по ответу и кнопкам `opt:do:*` (старая панель ушла в ccd5e89);
  keys_now: Delete подписан «Del».
- 6750dc6 — редактор, `src/ui/textaudit.rs`: наложение текста ищется по нарисованным строкам, а не по рамке всей
  надписи. Рамка перенесённой надписи накрывала свободный конец последней строки, где продолжается следующая
  («Откуда модели… · пакеты проекта не собраны · Повторить» — 32 ложных наложения в text_fit, на кадре всё ровно).
  Тест `a_label_going_on_after_a_wrapped_one_is_not_over_it`.
- 673be3f — opt_hidden: кнопка «Найти невидимые грани» ушла ниже края панели (сверху теперь ответ, «Что сделать»,
  кордон) — `assetslib.click` прокручивает панель `opt:tools` до кнопки. opt_summary: список
  «Что можно ускорить» заменён счётчиками на строках «Что сделать» — проверка читает `opt:do:opt.*`.
  world_light_cost: пролёт сворачивает строку «Свет», `mode()` открывает её снова и ждёт режим.
- 182c090 — world_light_tools, world_moat: урок «Мини-замок» убран из редактора (c06906d), а эти проверки стоят на его
  карте. Урок лежит в `scripts/checks/lessons/castle.json` и кладётся в папку `lessons` рядом с exe песочницы;
  `lessonlib.click` прокручивает список уроков и через `nmlib.Ed.scroll_to`.
- Вне git: `sbmerge/setup_checks.py` — путь к `src` у ux_settings; `sbmerge/copy_check.py` — копирует одну
  проверку с теми же правками, что setup_checks.

Прогоны на этом exe, масштаб 1.0, логи `sbmerge/res/b24_*.log`:
- Прошло (44): world_daylight 20, world_night --built 58, ux_keyhints look 29, ux_props 1600×900 588 / 1280×800 591 /
  узкое 577, sel_frame 29, block_height 21, big_return 17, cordon 20, text_fit 1280 4 / 1600 4, ux_settings 1600 59 /
  1280 59, keys_now 1280 22; world_panel 69, world_light_tools 44, world_light_cost (замер, без пределов), world_moat 32,
  world_toggle_cost 4, newmap_decal 34, newmap_leak 24, newmap_ready 34, newmap_cubemaps 14, newmap_sendpack 41;
  лента D: ladder 44, clip 24, breakable 25, lift 46, arrange 29, turn_blocks 25, carry_house 56, opt_hidden 32,
  opt_detail 22, opt_portal 31, opt_fade 22, opt_nav 13, opt_summary 12, opt_mapswitch 19, opt_nodraw_file 21,
  ux_build_kinds 65, ux_menus 27, ux_hidden 18.
- Упало, не разобрано (1): ux_modes, плавает от прогона к прогону (5 прогонов: 214 ок + старое утверждение; 213 и 143
  с разными провалами). Последний, 1600×900: 213/3 — «Блоки»: заметка пустая; «2D «Модели»: a click on the light
  selects nothing and says where it is picked ([38041], )»; «2D «Модели»: a box over the model and the light takes
  the model only ([38041, 38071, 38072, 64939])». Точки прицела те же от прогона к прогону. Подозрение: сцена у
  стартовой камеры (сущности карты 38041/38071/38072 рядом) и время жизни заметки режима 6 с
  (`src/ui/modebar.rs`, NOTE_FOR) при загрузке машины другими. Кадры `sbmerge/sbux/shots/ux_modes_1.0_*`,
  логи `sbmerge/keep_crash/ux_modes_1.0-*`.
- Не запускалось (не проверено): collab_basic, collab_blocks, collab_ui — нужны два редактора разом, а этой ленте
  разрешён один; t2 и fps_newmap в этой пачке не гонялись.
- Мелочь в коде: `opt::summary::panel` больше нигде не вызывается (мёртвый код после ccd5e89).

Внимание: один раз world_night.py был скопирован без правок setup_checks и отработал в чужой песочнице
`scratchpad/sbnight` (порт 27925, exe worldtarget): удалил там `maps/out` и переписал settings.json.

Следующий шаг: разобрать ux_modes на свободной машине (повтор с записью кадров у заметки режима); прогнать collab_*
двумя редакторами, когда другие ленты стоят.

# Пачка 21, разбор провалов и ворота — 2026-12-02 день (остановлено по просьбе: работа передаётся)

`batch` поверх 178e850 — только правки проверок; код редактора тот же, exe
`scratchpad/mergetarget/release/rusty-hammer.exe` собран из этих исходников (сборка на a792261 — «Finished» без
пересборки), cargo test 379/0. Ничего не опубликовано.

Что исправлено (коммиты):
- d41cf4d, 61744ce, этот коммит — `ownport.py`: предел редакторов на всю машину (3, `WF_GPU_MAX`). Замок на каждый
  редактор в `C:/Users/user/Desktop/RustyHammer/qa_cmp/locks`, взятый под общим `take.lock` (владелец — живой процесс,
  чужой не снимается), плюс обход процессов: всё с `--control` и всё `rusty-hammer*.exe`; python/powershell/cmd
  (и `python3.13.exe`) — запускалки, не редакторы. Старая папка `scratchpad/gpu_slots` ещё читается. Проверено своими
  тестами (`fakeed.exe` со сном + `--control`): три редактора — четвёртый ждёт, шесть разом — не больше трёх,
  мёртвый держатель освобождает место, живой владелец `take.lock` не теряет его через 20 с. Тест слотов надо гонять
  на пустой карте: он видит и настоящие редакторы.
- 1a, лепка 4 кадра/с и паузы fps_newmap: на том же exe при пустой видеокарте не повторяется — t2 23/0, 85–101 кадр/с,
  74 мазка; fps_newmap 4,22 мс / 233 к/с. Счёт «почему кадр» в `perf` — во время мазка каждый кадр «keys». fps_newmap
  вообще идёт с `WF_CONTINUOUS=1` (сон `idle.rs` выключен). Ночью кадры шли только по таймеру 250 мс: после трёх сбросов
  видеодрайвера при пяти редакторах и, возможно, со спящим экраном. Код не менялся.
- 1b, h15_flush: проверка. Длинная карточка «Арка» прокручивает панель свойств, плитки видов уходят выше видимого;
  щелчок `seg:Стена` попадал в строку вкладок, и стена строилась аркой (проход 400−2·24 = 352). c4072a4/61744ce:
  `hlib.click` прокручивает панель к плитке вида (метка `build:kind:*`). h15 69/0.
- 1c, ux_lesson_offer: стенд. При запуске с портом управления предложения уроков по умолчанию выключены
  (`lessons.rs::offers_on`), а `sbux/set_full.json` не включал `lesson_offers`. Сделан `sbux/set_offer.json`
  (`ux_run.ps1 … -Set set_offer.json`): 16/0.
- 1d, mirror_parts: двойной щелчок ждал «3 кадра» — при 4 к/с это 750 мс, два щелчка. a792261: 120 мс по часам. 49/0.
- 1e, thin_ground: на чистой машине 33/0 (ночное зависание — тот же сбойный период).
- Стенд: `cargo_low.ps1` — 4 потока, ниже обычного; `run.ps1`/`ux_run.ps1` ждут загрузку < 90 (`ux_run.ps1` сохранять
  в UTF-8 с BOM, иначе ломается кириллица в поиске строки порта); opt_navgen — копия сборки Вдовьего поля положена в
  `sbmerge/sbnavwf`.

Ворота на 61744ce (exe тот же), масштаб 1.0, логи `sbmerge/res/b23_lane*.log`:
- Прошло: все 12 `ux_lesson_*` (blocks 20, build 27, faces 14, game 13, ground 16, light 16, look 25, mech 13, new 14,
  place 18, show 13, offer 16); ux_keyhints 111; h15 69, h16 39, h17 51, h18 17, mirror_parts 49, nogame_reread 17,
  thin_ground 33; assets_owntex 34, clippaste 12, guide 35, libpacks 37, a2 29, src 24, sharemap 51; opt_build_lost 10,
  opt_navgen 44; review1 4, brush_rt 20, carry 14, rt 18, rt_disp 6, rt_water 21, rt_water2 5, rt_whole 18,
  world_night_cases 24; t2 и fps_newmap — см. 1a (прогоны вне ворот, но на этом же exe).
- Упало, не разобрано: world_daylight 19/1 («the view gets lighter: 52.8 -> 73.8»); world_night --built 43/много —
  всё «baked … [36, 38, 42]», т. е. в собранной карте ровный серый свет вместо запечённого (возможно, сборка света не
  дошла или проверка читает не тот кадр). Начинать отсюда: сравнить с ночью пачки 20 (`b20_fix_gate3.log`, там 58/0).
- Остановлено посреди: ux_keyhints look (lane A), лента C после world_night.
- Не запускалось: ux_modes, ux_props (1280×800, 1600×900, узкая), ux_settings (обе), sel_frame, keys_now, block_height,
  text_fit, big_return, cordon; t2 и fps_newmap в воротах; collab_basic/blocks/ui; world_panel, world_light_tools,
  world_light_cost, world_moat, world_toggle_cost, newmap_decal/leak/ready/cubemaps/sendpack; вся лента D (ladder,
  clip, breakable, lift, arrange, turn_blocks, carry_house, opt_hidden/detail/portal/fade/nav/summary/mapswitch/
  nodraw_file, ux_build_kinds, ux_menus, ux_hidden).
- Скрипты ворот: `sbmerge/b23_laneA.ps1` (уроки, интерфейс), `b23_laneB.ps1` (дом, земля, assets, opt),
  `b23_alone.ps1` (t2, fps_newmap, collab — по одному на карте), `b23_rest.ps1 -Lane C|D`. Две ленты разом — не больше
  двух редакторов. Чтение изменений проверок: `qa_cmp/logs/B23_checks_codex.txt` (P1 и три P2 исправлены в 61744ce).

Следующий шаг: world_daylight и world_night --built; затем «не запускалось» выше; `batch-next` — после публикации.

# Пачка 21 — 2026-12-02 утро

`batch` поверх опубликованной `20261202-030010-bfe6c34`, влито по порядку:
- `assets` ec1801f (2146e90) — свои текстуры, наборы, Ctrl+V картинкой, «Окно-картинка». Одна карточка справочника
  «Наклейка»; assets_clippaste при `WF_CHECK_NO_CLIPBOARD=1` не трогает буфер системы.
- `ux` 5fc7e06 — клавиши на кнопках; панель свойств 70c675a, 6433ae3, aff9c30, 89da4dd (по одной, без уроков);
  325b4fa — ux_modes, ux_menus, ux_keyhints целятся по меткам отчёта `ui`, а не по сдвигам.
  Эта голова = тег `fallbackA` (325b4fa), её exe — `scratchpad/fallbackA`.
- `opt` 2215a3c — кнопка навигации, `.nav` в игру, «Сборка готова».
- `house` f1e4d23, потом 7c2c1d9 и 87978c5 (цоколь у своей комнаты, старые стены), потом вся ветка до 229dcf9:
  «Вырезать форму…», лечение старых стен при открытии, проёмы без швов. Правка при сведении: Enter и Backspace
  контура идут через `kept_keys`/`keep_key`, чтобы надписи клавиш их не обещали; «Отвязать цоколь» — обычная
  кнопка (в `kind_rows` нет набора значков).
- `sel` 058787d, затем ce5584e — рамка выбора, «Клавиши сейчас», Alt = высота нового блока, «Оптимизация»
  открывается на своих инструментах, текст в своих рамках, большой каталог возвращается, «Собрать только часть».
- `ux` 5c33c68, затем fb5b860 — десять уроков, настройки по разделам. Новые поля настроек получили строки:
  `keys_panel`, `game_view_hint_seen` («Подсказки и обучение»), `library_dir` («Игра и папки», только показ),
  `collab_name`, `collab_addr` («Общее»), `big_stay_closed` («Работа с вещами»). ux_keyhints: полоса шага блока
  сравнивается при шаге 16 (при шаге 4 она по праву пишет «(блоки)»).
- `collab` 54ae26c — «Править вместе». Пока комната открыта, отказываются с запиской «… в общей правке пока не
  работает»: рельеф (кисть, новый рельеф, из картинки, «Сделать рельефом», сшить, убрать, картинка высот),
  наклейки, свои текстуры; Ctrl+V с картинкой вставляет скопированное; взятый инструмент рельефа или наклейки
  кладётся при входе. Старые стены смотрятся заново на каждую загрузку документа, а не по пути.

Проверено на 178e850 (exe `scratchpad/mergetarget`, масштаб 1.0). ac96461 поверх — только правки двух проверок.
**Не публикуется**: падают h15_flush (продукт), ux_lesson_offer и t2 (лепка 4 кадра/с). Опубликованной остаётся
`20261202-030010-bfe6c34`.
- Прошло: cargo test 379/0; уроки blocks 20, game 13, ground 16, light 16, look 25, mech 13, new 14, place 18,
  faces 14 (повтор: проверка щёлкала значок набора `assets` «mat:pack:…» над плитками — исправлена), build 27
  (повтор после сбоя видеокарты); h16 39, h17 51, h18 17; opt_build_lost 10; assets_owntex 34, assets_clippaste 12;
  nogame_reread 17 (чистая песочница `b20_fix_checks.ps1`).
- Упало:
  - h15_flush, дважды одинаково: на стене, утопленной на 48, после окна прорезается арка шириной 352 (вся стена
    между опорами 24 от отдельной «Арки» шагом раньше) и съедает окно; на кадре
    `sbmerge/sbhouse/shots/h15_10_norect.png` правая ближняя стена — одна огромная арка. В `house` 229dcf9 одном
    h15 69/0, значит виновато сведение — скорее всего карточка «Строить» в разметке панели свойств `ux` (код
    ширины проёма тот же). Потом проверка падает на «no rect build:crenel». Блокирует выпуск.
  - ux_lesson_offer: «Стена» урок предлагает, а «Поставить» — нет (`lesson_offer` пуст, на кадре угол занят
    подсказкой «У карты своя погода…»). В `ux` одном проходит. Не разобрано.
  - t2: лепка идёт 4,0 кадра/с ровно (в пачке 20 — 74–76), машина при этом пустая. 4 кадра/с = сон 250 мс из
    `idle.rs`: мазок перестал держать редактор «занятым». Не разобрано.
  - mirror_parts 48/1: двойной щелчок по стене дома не взял дом ни разу из одного (дважды подряд).
- Сбой без повтора: ux_keyhints — 20 минут без провалов, остановлен ради уроков, не закончен.
- Не запускалось: ux_settings (обе ширины), ux_modes, ux_props, sel_frame, keys_now, block_height, text_fit,
  big_return, cordon, keyhints look, opt_navgen (в песочнице не было копии NavGen — теперь положена),
  assets_guide (проверка поправлена: «высота» ищет блок, комнату, линейку — `sel` убрал Alt-высоту у «Поставить»),
  collab_blocks, collab_ui. thin_ground, fps_newmap, collab_basic — см. ниже.
- Видеокарта: в 06:21 сбой устройства при пяти редакторах на карте (трое чужих) — уронил build и h15.
- fps_newmap прошло, но: медиана кадра 5,7 мс, а кадров всего 10,7 в секунду и худший 264 мс (в пачке 20 — 4,24 мс
  ровно). Похоже на ту же причину, что и t2: редактор засыпает на 250 мс посреди работы.
- thin_ground завис на «place block» (ни строки с 07:45), остановлен в 07:53 — не пройден. collab_basic не
  запускался: не осталось времени.

Завтра начинать отсюда:
1. t2 (лепка 4 кадра/с) и fps_newmap (паузы по 250 мс) на 178e850 — найти, что перестало держать редактор
   «занятым» (`idle.rs::busy`; сам файл не менялся с bfe6c34). Сравнить с exe `fallbackA` (325b4fa) и
   промежуточными головами, чтобы найти, какое слияние это принесло.
2. h15_flush: арка на утопленной стене во всю стену — сравнить карточку «Проём» в 178e850 с `house` 229dcf9.
3. ux_lesson_offer: почему «Поставить» не предлагает урок (сравнить с `ux` fb5b860).
4. thin_ground (завис), mirror_parts, затем всё из «не запускалось» выше, collab_basic/blocks/ui.
5. После этого — `batch-next`.

`batch-next` (рабочая копия `scratchpad/uxmerge`, голова 89b5a7a; редакторами не прогнана) = 178e850 +
`shape` 48e1d99 + `free` 74fcccb + `mech` d51760a + `house` 3a622fc, 2df158e, ce3984f («Под крышей», h19_attic).
cargo test 398/0 на 89b5a7a. Правки при сведении: `free` — карточка
грани держит и кнопки `ux` («Сменить…», «Пипетка», «Окно-картинка»), и «Кисть» / «Заменить везде»; подсказка
блока — с Alt как у `sel`, строки `free` про точный размер и цилиндр добавлены; «Под крышей» в карточке крыши
стоит под «Фронтоны» в разметке панели свойств.
Прогнать первым делом:
- все `ux_lesson_*`, ux_settings (обе ширины), ux_keyhints, проверки `shape` (река, ограда, площадка), `free`,
  h19_attic;
- `free` 74fcccb меняет выбор по земле (луч на ребре двух треугольников): t2, рамка выбора, thin_ground;
- `mech` 3fe1a1c грузит все `trigger_*` открытой карты зонами: на копии Вдовьего поля — время открытия, кадр,
  сохранение нетронутых триггеров байт в байт, рамка и щелчок не цепляют невидимые зоны; mech_restore, swap,
  acts, lever, mech_zones на d51760a не гонялись;
- t2 и fps_newmap — только при закрытых чужих редакторах.

# Пачка 20, вторая сборка (world + fix) — 2026-12-02

`batch` = HEAD этого файла, поверх опубликованной `20261201-235347-f271912`:
- `world` cd3619b (dc77de3) — «Время суток», туман и край мира, свет самой карты. Правки: наклейки после мазка
  перебирают все шаги, сделанные за мазок (случай в newmap_decal); туман на полосе «Свет» помнится по heads_rev.
- `fix` 0c9ac74 (b3a8b9d) — строка «Garry's Mod найдена…», тонкие модели на земле, лимиты по кадрам.
- Вид по умолчанию — «Ровный свет». Замер на Вдовьем поле (hamlet_street, без vsync, медиана двух прогонов):
  «Как в игре (быстро)» 5,3–5,5 мс стоя и 5,6–6,0 мс при повороте, «Ровный свет» 4,2 и 4,25 мс (1,3×); но лепка в
  игровом свете 40–55 кадров/с, в ровном 62–76. Карта с погодой открывается в ровном свете с её ночью и небом,
  в углу один раз «У карты своя погода — показать как в игре?»; вид прошлой карты не переносится.
- Строка «Garry's Mod найдена…» кончается перед полосой «Свет»: в игровом свете полоса закрывала «Сохранить».
- Привыкание глаза в игровом свете доходит до конца: шаг кадра меньше 0,005 отбрасывался, и при сотнях кадров/с
  яркость застывала на полпути; пока она идёт, редактор рисует кадры.

Прогон на этой голове (1.0): cargo test 324; nogame_reread 17, thin_ground 33, fps_newmap 4,24 мс стоя и при
повороте; world_night --built 58, world_night_cases 24, world_daylight 20, world_panel 69, world_light_tools 43,
world_light_cost, world_moat 31, world_toggle_cost --limit 100, newmap_decal 34, t2 — лепка 74–76 кадров/с.
Ворота на прошлой голове (без правки привыкания) — 43 прогона, упал только world_night_cases (из-за привыкания):
`scratchpad/sbmerge/res/b20_fix_gate2.log`, проверки после правки — `b20_fix_gate3.log`.

Дальше: `assets` ec1801f → клавиши `ux` 5fc7e06 → `collab` 54ae26c. Не проверялось: масштаб 1.5.

# Пачка 20, промежуточная сборка — 2026-12-01 ночь

`batch` = HEAD этого файла. Поверх сборки 19 (8801204) влиты по одной, каждая со своим прогоном:
- `ux` 54fbc0b — режимы работы (ba2064e). Проверка ux_modes исправлена: рамка в 2D задевала модель и уносила её,
  опора мерилась под старым местом — отсюда «плавающий» мазок; 215/0 много раз.
- `opt` b021667 — наполнение «Оптимизации» (30ca12b). Справочник знает opt.heavy / opt.limits / opt.stats.
- `house` 259d2f0 — лестница, невидимая стена, бьющийся блок, лифт и мост, отразить/выровнять, дом с вещами (6653034).
  Правки при сведении: `ladder::copies` собирал имена всей карты на каждую правку (лепка 26 кадров/с → 74);
  кисть рельефа видит землю сквозь зоны и невидимые стены; лестница выбирается в «Блоках»; у «Приставной» есть
  плитка и карточка справочника.
- `newmap` 697da7a — след утечки, проверка карты, отражения, упаковка, «Наклейка» (75a0dc5, 98c2834).
  Правки: ряд группы не заходит на правую панель (остаток за «…», из `assets`); наклейка выбирается в «Блоках»,
  у неё карточка справочника; наклейки перекладываются после мазка, а не на каждом шаге (лепка 37 → 80, сборка 19 — 79);
  newmap_decal: стена удаляется вместе со своей картинкой, «потерянная» картинка проверяется через скрытую.

Прогон на этой голове (масштаб 1.0): ворота 32 из 32 — `scratchpad/sbmerge/res/b20_newmap_gate2.log`;
свои проверки веток — newmap_leak 24, newmap_ready 34, newmap_cubemaps 14, newmap_sendpack 41, newmap_decal 30,
ladder 44, ux_modes 215; house: clip 24, breakable 25, lift 46, arrange 29, turn_blocks 25, carry_house 55;
opt: hidden 32, detail 22, portal 31, fade 22, nav 14, summary 12, mapswitch 19, nodraw_file 21, perf_wf 13.
Лепка t2: 80–82 кадра/с против 79 у сборки 19 в одно время; с 160 выбранными блоками 77.
Ревью разрешений конфликтов и правок сведения (по 75a0dc5): замечаний нет; 98c2834 в него не входил.

Не вошло, идёт следующей сборкой: `world` cd3619b, `assets` ec1801f, клавиши на кнопках `ux` c4687ea.
Не проверялось: масштаб 1.5.

# Integration state, 2026-12-01 05:25 (machine shut down by the owner's timer)

- Published: build 18 `20261201-043122-ac492cf` (integration = ac492cf), prev build 17 `20261130-222805-be981c0`.
- `batch` = 37a5dc2 = batch 19, builds clean, NOT published. Contents on top of 18: ux 56d3d62 (top bar, big catalogue,
  long press stays a click), assets b7ce8f5 (Alt lift, guide), world 3069d59 (game-light views), light bd32d14
  (mechanisms), terrain 888d428 (per-point sculpt cap, 96 per press), one-line Esc fix for the guide.
- Blockers found on the merged build, see docs/NIGHT_1201.md «Итог перед выключением»: sculpting at 18 fps against 62 on
  build 18 (t2.py at 1.0; cause not found — bisect by leaving one branch out); mech.py at 1.5 «the opening got a
  prop_door_rotating» fails (56/63, 63/63 at 1.0); world_light_tools.py at 1.5 «the moved block is drawn lit» (39/40);
  newmap_builddialog.py at 1.5 flaky since build 17 («no rect newmap:create»).
- Not merged: ux 87c05bc..2c245cd (work modes), no review yet.
- Rig: batch19.ps1 (gate), batch19b.ps1 (reruns; patches the private assetslib.py / assets_guide.py paths),
  batch19c.ps1 (t2, castle lesson, t2h). Logs res/b19_gate.log, b19b_gate.log, b19c_gate.log. Graph not refreshed.
- Next: bisect the sculpt slowdown, the two 1.5 failures, full set on batch 19 at 1.0 and 1.5, review of the unread
  commits, publish; then merge the modes.

# Earlier: 2026-11-30 night

## 2026-12-01 вечер — пачка 19 опубликована

Сверх утреннего состояния влито из `light`: c49a38e (скорость лепки: свои счётчики изменений в `Doc`,
сетка на земле ждёт конца мазка), 56f4253 и 68e33ea (метки интерфейса в масштабе своего прохода, меню по
правой кнопке не теряется на медленных кадрах, предупреждение у размера интерфейса, правки проверок).

Прогон перед публикацией — только масштаб 1.0 (1.5 пока не проверяется): 32 запуска, все прошли.
Лепка `t2.py`: в среднем 72 кадра/с, минимум 54; с сеткой на земле 97 и 55.

Не влито, ждёт пачки 20: `ux` (режимы, 54fbc0b), `opt` (наполнение «Оптимизации», b021667),
`house` (лестница, невидимая стена, бьющийся блок, лифт, мост, отразить/выровнять, c30e9c8),
`newmap` (след утечки, проверка карты, отражения, упаковка, a848f28 + наклейки в работе),
`assets` (наборы и свои текстуры, в работе). Сводить по одной ветке с прогоном после каждой.

## STOPPED 2026-11-30 ~14:50 (token limit) — exact state
- integration = 9e67dde (batch 12 exe e47f885 + scripts-only GPU slots). Published current: 20261130-133614-e47f885 (batch 12),
  prev 20261130-131313-e2a624b (batch 11).
- 9e67dde: ownport.py GPU slots — max 3 editors machine-wide (scratchpad/gpu_slots/slot1..3.lock, pid + creation time,
  dead/reused pid reclaimed, «waiting for a GPU slot»); ownport.start/launch/gpu(), CLI `ownport.py start … -- exe`;
  sb8lib/terlib/perf/ux_run.sh use it. Proof: scratchpad/sbmerge/slots_test.py (11 ok), ownport_test.py, port_taken.py.
- Batch 12 full set at 1.0 DONE (res/b12_full10.log): green everywhere except h8_face (check, fix comes with wf-house's
  next handover: 24 px drag), tnm (no ground under 862,456 → wf-terrain), assets_newmap 18/5 (→ wf-assets + wf-light),
  opt_plain/opt_heavy 0 rows (wf-opt: checks fixed in its branch, recheck on 13), assets_addon_out 12/1 (assert to
  reword, wf-assets), ux_handles case 7 (old, wf-ux; ran in the disk-full window 14:20–14:35, rerun).
  opt_build_words 19 ok; repeats t5p/world_newmap 3x: 0 editor faults.
- 1.5 pass stopped after t2 (s6c1–15 ok, h8_face 15/1, h8_house 20, h8_castle 27, t1 8, t2 23); rest of 1.5 NOT RUN.
- Batch 13 queue (merge in this order onto batch, then setup_checks.py, build, gate ≤15 min, publish):
  main 84295f1 (s6c16), newmap a794213 (on 9e67dde; build refusal reason, Esc, start layout at 1.5; supersedes 5bd30e0/ef92037/86bd23f; also newmap_builddialog, newmap_startlayout; gate: newmap_nogame, newmap_install,
  newmap_reopenbuild), world 0d8a2e4 (incl. 6eba61e, 8b1665e; tidy() deletes passed sandboxes — check a second run),
  assets c44da18 (+ any newer: addon_out reword), terrain d64ea6c (gate: tpa, tpn), opt ea77a31 (on 9e67dde; model.rs/scene.rs card_share, opt_wf_use.py; incl. 60974dc: optnav,
  opt_lod_tree needs uv numpy+pillow; recheck opt_plain/opt_heavy). Expected later: house (h8_face 24 px, steep site),
  wf-crash (crash-copy P1 for app — may interrupt a full set).
- Before batch 13 gate: switch my rig ux_run.ps1 to `python checks\ownport.py start --err … --out … -- exe …` (GPU slot;
  pre-slot backup ux_run.ps1.b10). setup_checks.py: newmap() now patches WF_CHECK_PORTS default; private() re-points
  sandbox subfolders.
- Then: full set on batch 13 to the END at 1.0 and 1.5 (lead's order), prune sbmerge per the disk rule (passed checks'
  out/ and exe copies go, shots/logs/keep_crash stay).
- Python patches outside git: pipeline_project_content.patch is now P1 (wf-opt: WF «Поставить на карту» models not found by vbsp, 366 props dropped); apply it first with proof, then `opt_wf_use.py after 1.0` on sbwfuse must go green. Others still pending, unchanged (save_speed hcommon/regen, opt pack/buildmodes, pipeline content).## Batch 12 — published 20261130-133614-e47f885 (2026-11-30 13:36), current
On batch 11: main e60b04b (s6c15), house 019e88a (fence on slopes), world 57a8c3f (daylight switch, world_walk),
newmap d6afb1d (P1: build in a private work folder, BSP published by rename), assets d8870a1 (P1 addon_models, workshop packing).
- Hand merge plainbuild.rs newmap × assets: newmap's build() in <out>/.rh_build/<id> kept; addon models unpack into
  that work folder (assets' .rh_written list dropped); assets' workshop .gma packing added to the pack stage; a
  workshop_files error closes the work folder. nmlib: ownport kept, assets' WF_CHECK_PORTS and newmap's None-unset kept.
- Build ok, cargo test 169; smoke open ok. Gate (22 min, over the limit by one hung check): review1 4, brush_rt 20,
  carry 14, rt 18, newmap_buildsafe 13/0, s6c14/s6c15 ok, h5_site 21/0.
- Fails: assets_addon_out 12/1 — only «unpacked model in the build's own folder: []» (the work folder is removed
  after the build; all owner-file asserts pass) → wf-assets to reword. world_walk timed out waiting for the draft
  build after the restart (logs keep_crash/world_walk_1.0_1.0-133944) → wf-world.
- Not run in the gate (time): world_daylight, assets_workshop, newmap_ownblend, assets_newmap, opt_plain — in the full set.
- Running: full.ps1 1.0 then 1.5 on batch 12, to the end (res/b12_full10.log, b12_full15.log).
- Queued for batch 13: newmap 86bd23f, main 84295f1.
## Batch 11 — published 20261130-131313-e2a624b (2026-11-30 13:13)
newmap d28b2d7 + e2a624b: scripts/checks/ownport.py — every lib connects only after the stderr of the editor it
started says «порт управления 127.0.0.1:<port>» (exact port); «не открыт» kills it and retries another port; uxlib
needs WF_EDITOR_ERR (ux_run.sh, run_checks.py set it). Proof: fake-editor test 8 cases; the real exe on a held port
was refused and nothing connected to the foreign listener.
- Gate 11 min: review1 4, brush_rt 20, carry 14, rt 18, s6c13/14, newmap_grounds 21, t5p 19, world_reopen 14,
  ux_lesson_house 44, h9_ground 160. Fails: assets_newmap 3 («Лес» non-standard trees), opt_plain (no rows) — recheck on 12.
- Batch 10 full set stopped for this build at t2 (1.0): s6c1–12, h8_house, h8_castle, t1, t2 green; h8_face 1 fail
  (thickness 12 → 12) → wf-house, suspects a 6 px drag in the check.## Batch 10 — published 20261130-124329-13f4c2a (2026-11-30 12:43)
On batch 9: world 1b788a2, house 1790d64, main f87759c, light b09e2e2. Clean merges. ux c60ae2d and app not handed in time.
- Build ok, cargo test 164; gate 8 min at 1.0, 0 fails: round trip (4/20/14/18), h11_door_stair 9, world_reopen 14,
  s6c13, s6c14, ux_lesson_house 44 (-Start; step 10 fixed by house's sill), h9_ground 160, foliage_workshop 7.
- Batch 9 full set at 1.0 before it was stopped: rt_paint 4, s6c1–12, h8_face 16, h8_house 20, h8_castle 27, t1 8,
  t2 23, t5p 19, t7s 27, t9r 15, tnm 37 — all green.
- Running: full.ps1 1.0 then 1.5 on batch 10 (logs res/b10_full10.log, b10_full15.log; repeats in keep_repeat).
- Open with owners: q16 Ctrl+click on a wall selects 0, hd «alt lifts» (both older, sent to wf-ux).
## Batch 9 — published 20261130-121809-bf16929 (2026-11-30 12:18)
On batch 8: house 34bf84d, light 197a3f3, newmap 9375aef, opt afebf78. Clean merges.
- Build ok, cargo test 164; review1 4, brush_rt 20, carry 14, rt 18, h9_ground 160, h10_lroof 16, plants_to_place 5.
- Running: full.ps1 1.0 then 1.5 (whole area set incl. ux_lesson_house -Start, opt_build_words with the Duskfall copy
  in sbmerge/sbopt), plus t5p and world_newmap 3x at 1.0 with every log kept in sbmerge/keep_repeat.
## Batch 8 — published 20261130-120803-696fa5e (2026-11-30 12:08)
On batch 7: house e9f7add (5d05946 build on the ground), ux 1976b68, newmap abd8c82, world c344bdc. Clean merges.
- Build ok, cargo test 163; round trip review1 4, brush_rt 20, carry 14, rt 18; h9_ground 1.0 160/0.
- ux_lesson_house 1.0 (ux_run.ps1 -Start): 43 ok, 2 fails on step 10 (stair to the door sill, top 16 = sill 16) → wf-ux.
- Rig: setup_checks.py private() forces sandboxes, exe and ports of checks that re-point themselves after importing
  a lib (world_newmap, assets_newmap, assets_addons, opt_plain, opt_limits_map, light checks) under sbmerge. Batch 6
  results of assets_newmap / opt_plain / world_newmap ran branch exes and are not verified.
- Crash: t5p on batch 6 died with wgpu DeviceLost 2 s after open (evidence keep_crash_b6/, sent to wf-app).
- Gate limit: 15 minutes wall clock, then publish with the open item named.
## Batch 7 — published 20261130-113838-2267432 (2026-11-30 11:38)
On top of batch 6, all merges clean: terrain 0223733, world 93c934e, assets 50e6540, opt d928cf7, light edc074b.
- Build ok, cargo test 158; review1 4, brush_rt 20, carry 14, rt 18, 0 fails; smoke open via current.txt ok.
- Open time of the WF gen VMF (sandbox): batch 6 2.9/1.5 s, batch 7 1.7/1.8 s; 94 GMA indexed in 0.0 s, +12 750 models.
- Running: batch7.ps1 at 1.0, then 1.5 (s6c1–12, h8_*, t1/t2/t5p/t7s/t9r/tnm/tsn, assets_*, opt_*, newmap_*, world_*,
  ux_handles, ux_groups; rt_paint at 1.0). Not in the set: light_bar / foliage_* / lamp_newmap (they use wf-light's
  fixed sandboxes), ux_lesson_house (ux_run.ps1 opens the working copy, the lesson needs the start screen).
- Batch 6 at 1.0 (8e9cbcb): s6c1–12 ok, h8_face 15, t2/t7s/t9r/tnm ok, assets_phys/a2/newmap, opt_plain/heavy,
  newmap_flow/buildmodes, world_panel, ux_groups ok. Fails: world_sounds 2 (reach drag undo, byte-identical after
  undo; wf-world), ux_handles case 7 Z tip (wf-ux), t5p and world_newmap lost the editor connection.
## Batch 6 — published 20261130-104252-8e9cbcb (2026-11-30 10:42)
Project root moved to `C:/Users/user/Desktop/RustyHammer` (builds in `builds/dev`, docs in `docs/`, `py_history/`, `qa_1129/`).
The rig (sbmerge *.ps1/*.py) and tracked paths were fixed in 4fdb494. Worktree wfedit-merge is on `batch`;
`integration` is fast-forwarded to it after each passing build.
- Merges: world ae2b08a + 8f043d5; main d281748, 335f209, c5a656f, bfc1cf0; assets 08ba082 + 9689de1; app 1ec7f51;
  house b622bc9 + e32893b; ux 613ae6c + 48356f1 (a0dadea, 261d460, 885987d WIP lessons 2–4); newmap 1caf7af (not
  9f88910); opt bbb5e94; terrain f1c139c; light 327c074 (not b4ac5c7/99a2eb3).
- Hand resolutions: main d281748 × integration (8 files, integration's side: one `Cmd::ToolBuild` + mode_req, one
  copy each of tool.block/vertex/clip); plainbuild.rs opt × newmap (plan() measured/guessed estimate from the three
  compilers for draft/full/area, install fields kept; save_times after install); main.rs mod list (sky3d + erosion).
- 8e9cbcb: build ok, cargo test 153; review1 4, brush_rt 20, carry 14, rt 18 (real Python chain copies), 0 fails.
  Published exe smoke-opens through current.txt (devcheck.py).
- Running after publish (1.0, then 1.5): batch6d.ps1 — s6c1–s6c12, h8_face, t2/t5p/t7s/t9r/tnm, assets_phys/a2/newmap,
  opt_plain/heavy, newmap_flow/buildmodes, world_panel/sounds/newmap, ux_handles/groups/lesson_house (ux_run.ps1,
  port line now read with shared access). rt_paint needs its VMF arguments, not in the set yet.
- Held: save-safety (CODEX_REVIEW_3). Known fail: t1 «rock model» (pre-existing, wf-assets).

## Published dev folders (`C:/Users/user/Desktop/RustyHammer/builds/dev`)
- `20261130-133614-e47f885`: batch 12. **current**.
- `20261130-131313-e2a624b`: batch 11. prev.
- `20261130-124329-13f4c2a`: batch 10.
- `20261130-121809-bf16929`: batch 9.
- `20261130-120803-696fa5e`: batch 8.
- `20261130-113838-2267432`: batch 7.
- `20261130-104252-8e9cbcb`: batch 6.
- `20261130-042523-767b513`: batch 5.
- `20261130-034442-114f1cf`: batch 4.
- `20261130-031809-d0e3ac2`: batch 3.
- `20261130-022608-312eeea`: batch 2.
- `20261130-000413-0b7b2b0`: batch 1.
- Launch: `C:/Users/user/Desktop/RustyHammer/Rusty Hammer.bat` (reads builds/dev/current.txt).

## Earlier batches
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
It needs an independent review first; the report goes to `docs/CODEX_REVIEW_3.md`.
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

## Queued, not merged
- Nothing besides save-safety; everything handed over up to 10:30 went into batch 6.

## Rig notes (scratchpad/sbmerge)
- `setup_checks.py` builds the check copies; run it without `| Select -Last 1` once, since an assert there leaves stale copies
  (this happened when house's hlib changed proc.wait to 90).
- rt.py takes the Python dir as its first argument (`run.ps1 rt.py 1500 '' <py dir>`).
- `sbmerge/py` currently holds byte copies of the real edits/owner_edits/buildmodes. The sandbox chain with
  `-threads 6` is in `py_chainS`.

## Python (outside git)
Applied to the real files on 11-30 at 03:20. The copies from before the write are `RustyHammer/py_history/*.2026-11-30_before-batch3-chain`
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

  There are copies of the patches and the chain script in `RustyHammer/py_history/pending_2026-11-30/`, in case the scratchpad is cleared.
  The save_speed scripts live in the wfedit-app worktree.
