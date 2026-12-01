# Branch light: status on 2026-11-30

## Метки, контекстное меню, предупреждение о масштабе (2026-12-01, вечер)
- Прямоугольник метки несёт масштаб того прохода, где его выложили (`theme::mark` читает его сам); отчёт
  умножает каждую метку на её масштаб. Ничего не выбрасывается: прежние `rects_zoom`/`marks_zoom` убраны.
- Контекстное меню: щелчок правой открывал меню, только если между нажатием и отпусканием прошло меньше
  0,9 с. Два медленных кадра (нагрузка, окно 2400×1350) съедали щелчок — меню не появлялось. Теперь
  отпускание через 4 кадра после нажатия — щелчок, сколько бы кадры ни шли.
- ux_slowclick «Копия рядом»: бочка ставится в 500 ед. перед камерой, а камера в начале прогона каждый раз
  в другом месте. На снимках провала правый щелчок попадал в дом или ель перед бочкой — редактор честно
  копировал их, бочек оставалось 25. Проверка теперь сама находит сторону, откуда луч щелчка видит бочку
  (`raycast`), и утверждает, что правый щелчок выбрал именно её. Такой же провал был в воротах в 04:41,
  до моих правок.
- Общие помощники ждут, пока прямоугольник устоится от кадра к кадру (меню у края окна сдвигается на
  второй кадр): `uxlib.Ed.mark`, `nmlib.Ed.wait_rect`, `lessonlib.Lesson.click`.
- Настройки → «Размер интерфейса»: при размере не 100 % под ползунком строка-предупреждение
  (метка `settings:scale_warn`).
- Сетка на земле при лепке: внутри мазка сетка не пересобирается (замер с отметками времени: между
  началом и концом мазка ни одной сборки); пересборка — сразу после отпускания. Провал в начале мазка
  есть и без сетки — это первые мазки самой кисти.
- Прогоны на 1.0, по два разом: ux_slowclick 3/3 (11 ok), world_light_tools 43/43, mech 64/64,
  newmap_builddialog 12/12, t2 ALL OK (средн. 50, мин. 29), t2 grid ALL OK (средн. 75, мин. 58).
  На 1.5 до смены правил: world_light_tools 43/43 дважды, ux_slowclick 1 из 2 (второй — ель перед бочкой,
  до поиска стороны). Строка-предупреждение прогоном не проверена.
- Найдено попутно: камера в начале ux-прогона — там, где её оставил прошлый прогон в той же песочнице
  (третий прогон начался с точки, откуда смотрел первый); обёртка сводящего это состояние не сбрасывает.

## Пачка 19 на 1.5 и скорость лепки (2026-12-01): c49a38e и следующий
`light` = `batch` 46b06a6 + свои правки. Проверки гонялись своей обёрткой со своими песочницами и портами
27965–27972; «1.5» — как у сводящего: `WF_SCALE=1.5 TER_SCALE=1.5` (окно с масштабом 1.5, не только интерфейс).
- Лепка 10–18 кадров вместо 60 (c49a38e). Каждый мазок менял `Editor.revision`; с выбранной бочкой
  `mech::prepare` на каждый мазок заново собирал указатель имён всей карты. В `Doc` три своих номера правок:
  сущностей (`heads_rev`), брашей (`solids_rev`), имён и связей (`links_rev`, без origin/angles). Линии
  механизмов — по `heads_rev`, указатель имён — по `links_rev` (тащить вещь стрелками его не пересобирает).
  Сетка на земле ждёт конца мазка, область ищет только после правки брашей. Подпись крыш для неба — по
  изменению `Ents`. t2 1.0: 10 → 62; t2 `grid`: 18 (только первая правка) → 58. Порог t2 поднят до 30.
  Крыши (lit.rs) мерой не проверены: t2 идёт в «Ровном свете».
- mech.py на 1.5: «Со створкой» лежит ниже края панели «Строить», щелчок проверки уходил мимо. Пользователь
  её прокручивает — правка в проверке: у прокрутки «Строить» метка `build:view`, `cclick` прокручивает к
  флажку и проверка утверждает, что он включён.
- world_light_tools.py на 1.5: блок светлый (на снимке 132); проверка мерила снимок в пикселях окна по точке
  в логических — на 1.5 попадала в полосу «Свет», а в «Запечённом» она после правки на строку выше. Теперь
  множитель = ширина снимка / ширина камеры из `status`, и проверка утверждает, что точка не под полосой.
- newmap_builddialog.py на 1.5: первые кадры после запуска выложены при масштабе 1, а прямоугольники
  отдавались умноженными на новый масштаб: «Новая карта…» сообщалась на месте «Рабочей копии» (в песочнице
  сводящего так открылось Вдовье поле). Редактор теперь отдаёт прямоугольники в масштабе того кадра, где их
  выложили (стартовый экран и основной интерфейс), а метки кадра с неизвестным масштабом не отдаёт.
  Проверка ждёт, пока прямоугольник не устоится, и при отказе снимает окно.
- Не сделано: на 1.5 первый кадр после запуска всё ещё рисуется при масштабе 1 (вспышка на кадр);
  попытка задать масштаб до первого кадра не помогла и убрана.

## «Механизмы», шаг 2 (2026-12-01): 1b1e057, 240b1d9, 4f6da4f
Факты о сущностях — GMod `bin/base.fgd` (флаги дверей 32/256/2048, кнопки 1/1024, зоны 1/64; prop_door_rotating
opendir 0/1/2, returndelay −1, 2048 заперта).
- A, 1b1e057: ключи и `connections` любой сущности (точечной и блочной) через свой писатель; трогается только
  изменённое, чужие выходы байт в байт; одна правка — один шаг отмены. Порт: `io get/set/add/remove/list`.
- B–D, 240b1d9 (`src/mech.rs`, `src/ui/mech.rs`): дверь в проёме (door01_left), дверь едет / на петлях,
  кнопка, подвижная часть, «Показать движение»; «Что происходит» с выбором цели щелчком, линии связей, имена
  простыми словами с транслитом в targetname, переименование ведёт связи; «действие ни к чему не ведёт» в
  «Проблемах»; «Зона» через «Блок» (toolstrigger виден и выбирается). Порт: `mech make/zone/link/unlink/
  rename/hinge/links/broken/owner/preview/select`; объект — в поле `ent` (`id` занят номером запроса).
- Проверка `scripts/checks/mech.py <масштаб> [look]`: 1.0 и 1.5 — 58 из 58, 1.25 look — снимки смотрены.
  Сохранение только добавляет, открытие хранит связи, черновая сборка: дверь, кнопка с OnPressed →
  dver_u_vhoda,Open, дверь на петлях с origin, зона с OnStartTouch, prop_door_rotating — всё в BSP.
- Не доказано без игры: куда на деле открывается prop_door «от себя», ход двери на петлях в нужную сторону,
  нажатие кнопки игроком. `h3b_leaf.py` (ожидания сменены на door01) не запускался. «Дом целиком → Двери»
  проверкой не покрыт.
- E, 4f6da4f: урок «Дверь и кнопка» (`assets/lessons/door.json`), проверка `ux_lesson_door.py` через ux_run.sh
  с --start: 1.0 и 1.5 — все 9 шагов засчитаны сами, черновая сборка, в BSP дверь, кнопка и OnPressed → дверь,Open.
- Не сделано: конец хода «Подвижной части» задаётся направлением и числом «Насколько» (призрак показывает,
  где она встанет), перетаскивать сам призрак в окне нельзя. Проверкой «Подвижная часть» не покрыта.

### Второе чтение (2026-12-01): ffe86b9, 2d0e928, ab7e4ee
- ffe86b9: сдвиг, поворот, копия всех блоков механизма несут origin, movedir и ось петель (обратная ось и
  зеркало меняют направление); правка части блоков оставляет петли на том же краю. В том же шаге отмены.
  mech.py: дверь на петлях сдвинута на 256 и повёрнута на 90, петли в файле на её конце.
- 2d0e928: правка связи меняет только свою строку; новая строка — как соседняя (отступ, конец строки,
  запятая или ESC), новый блок — как в карте. Тест на чужой карте: прочие строки байт в байт.
- ab7e4ee: копия получает своё имя и хранит действия (строка состояния говорит); общее имя при
  переименовании связи не переписывает и сообщает об этом; маски «имя*» и «!цели» не трогаются; новые имена
  не попадают под маски карты. Ошибки связи без классов.
- Не сделано: кнопки «Зеркало» для блоков нет; через порт `brush transform` ключи несутся тем же кодом, но
  зеркальный случай ничем не проверен. Копия части блоков механизма несёт ключи целиком, без подгонки петель.
- Третье чтение: подбор имени ограничен и проверяет каждое имя и по занятым, и по маскам (голая «*» больше
  не вешает редактор); поворот, после которого петли легли наискось, ставит ближайшую ось (как в игре и в
  показе движения), пишет об этом в строке состояния и в «Проблемах» («петли стоят наискось», истинная ось
  в `rh_hinge_axis`, поворот обратно снимает метку); кнопка, скопированная вместе с дверью, открывает копию
  двери; удаление одной из двух одинаковых связей убирает именно ту строку. В интерфейсе поворот наискось
  руками не проверен — кнопки поворачивают на 90°, есть только юнит-тест.

## Stopped 2026-11-30 (token limit), head 1d34307, handed to wf-merge
Next step:
- After integration takes 1d34307, rerun light_walk at 1.5 night and 1.0 day, and cargo test (lamp, lit).
- Clean the passed sandboxes sbfol, sblw, sbbar and lmx in the scratchpad, keeping only their shots and logs (disk rule).
- Once newmap a794213 is in integration, check that Escape closes the finished build window. If it does, light_walk's «Закрыть» click becomes a fallback only.
- The «браш» wording was sent to wf-terrain; no reply yet.

## Open
- light_matrix random11_0 (baked, trees hidden) gave a 5.10 difference once with 0% of pixels over 24,
  0.00 on a rerun (wf-world, 2026-11-30). Likely a frame taken before the baked view redrew after the hide;
  check what the matrix waits on before the shot.

## Beginner walk of «Свет» (scripts/checks/light_walk.py <scale> day|night)
New small map, «Дом целиком», a lamp of each kind inside and in the yard, sliders, «Осветить», three modes,
undo/redo, save, reopen, draft build. Passes at 1.0/1.5 × day/night: room 8–15 → 75–82 with lamps, every
lamp in open air (room box or 4–400 over ground outside the house), baked view loads this build's BSP and
agrees with fast within 5 %. Fixed on the way: torch snapped into the wall, lamp into the ceiling, bar over
the view at 1.5, jargon on the lamp card and in «Проверка света», baked view never finding a new map's build
(it looked beside the VMF; builds land in the project's out folder). Not mine: «браш» in the terrain hover
status; Escape does not close the finished build window.

## Built-in sets on a new map reach the BSP (scripts/checks/foliage_bsp.py)
Sets take the map's models, the project's own folder, else stock game models; never addons or export packs
(those are .gma: the build unpacks them for vbsp, players without the subscription would not have them).
Check by result: a stroke of every set, save, draft build, each planted model is a static prop and is in the
game's VPKs or the BSP pakfile. 1.0 and 1.5: 17 of 17, missing 0.

## Plants on a new map (ad4bd92)
A set takes the map's models, else this install's catalogue by kind tag (project folder, then the pack with
most fitting models, topped up from the next), else `stock.rs` (wf-assets). The card says where the models
came from; an empty set says why and opens the catalogue on its kind. `scripts/checks/foliage_newmap.py`
passes at 1.0 and 1.5: no grey tile, stroke on the ground by box bottom, Ctrl+Z byte-exact, «Лес с опушкой»
175 laid on the ground, reopen, draft build exit 0 (with vbsp++ found at RustyHammer/toolsplusplus).
Empty sets: scripts/checks/foliage_empty.py (--gmod on an empty folder): one warning line above the tiles
names the empty sets and why, «Выбрать в каталоге» opens the catalogue on the kind; seen at 1.0 and 1.5.

## Baked view against the game (327c074, aa4e56d)
Models: plain per-vertex float light (no lightmap toe), lit at origin + illumposition, black when that is in
solid. The black table in hamlet_house_in (oc_table_v1, angles 0 180 90) stays faintly lit in the editor: its
lighting origin is in an open leaf (7292, cluster 3270), its material is plain VertexLitGeneric. Cause open.
In the game (sv_cheats 1): `setpos -770 -10776 34.2; setang 1.6 -148.7 0` (hamlet_house_in), the table is at
-880 -10890 -6. `mat_fullbright 1` — still black means the material/texture, lit means the light; then
`r_drawlightinfo 1` and `r_drawlightcache 1` show what light the prop gets at its lighting origin.
mill_inside: game 1.1, editor 1.7 of 255 — near black on both, not pursued further. In the game:
`setpos 9537 9190 -21; setang -3.2 98.1 0`, `mat_fullbright 1` against `0` and `r_drawlightinfo 1` on the brightest prop.

## Light tool for new maps (b4ac5c7): `scripts/checks/lamp_newmap.py`, 1.0 and 1.5.
## Perf, fast light «высокое» (measured, window visible, focused, not occluded; scripts/checks/perf_light.py)
- Places with 3 shadowed lamps (auto-cut 12 -> 3): 45–56 fps, p50 18–21 ms; same places «без теней» 195–223 fps.
- GPU main opaque pass 0.2–2.75 ms; shadow passes are not in Bevy's GPU timings. CPU summed over cores
  goes 9–10 -> 28–35 ms per frame: the cost looks CPU-side, per shadow view (6 per lamp). Not proven: a
  `--features trace` profile build was stopped by the pause.
- Profile 2026-11-30 (trace build, wood_3 q3, 12 shadowed lamps before the cut = 72 cube faces, window
  visible; script lit2/trace_sum.py over the last 6 s, 5 frames). Per frame: render world ~110 ms, main
  world ~10 ms (egui 1.5). Core3d runs ~74 times a frame (one per view) at ~0.85 ms each. Biggest parts:
  Bevy's per-view GPU-preprocess setup (unpack_bins 11.6, shadow pass 6.1, build_indirect 4.2,
  early_gpu_preprocess 3.4, clear_indirect 2.2 ms), write_binned_instance_buffers for the light views 14 ms,
  queue_submit ~16 ms. All of it scales with the number of shadow views, not with our code; the GPU
  itself is idle (main pass ~1 ms). Trace overhead inflates absolute numbers ~3x.
- Lamps outside the view frustum + reach already get no shadow (`shadow_lights`). Experiment: every model
  part as NotShadowCaster (env switch, not kept) gave 54/35/50 -> 47/66/54 fps at wood_3/camp_b_fire/
  hamlet_street, inside the run-to-run noise: the cost is the fixed per-view overhead, not the props.
  What is left: static cube maps rendered once and reused (not in Bevy 0.19, our own render-graph node),
  or fewer faces per lamp.
- Shadowed lamps forced (no trace, window visible), fps at camp_b_fire / hamlet_street / wood_3:
  0 lamps 86/98/164, 1 lamp 63/80/73, 2 lamps 52/82/61, 4 lamps 35/–/54. Nearest-N with a fade cannot
  bring «Высоко» to 60: only one shadowed lamp does. «Высоко» stays as it is (35–54 fps).
- Proposal for the owner (not started): cache lamp shadow cubes. A lamp's six faces are drawn once and
  redrawn only when the lamp or the geometry within its reach changes (an edit, a placed prop). Expected:
  the frame with N shadowed lamps costs about the 0-lamp frame (86–164 fps here) while nothing moves; an
  edit near a lamp costs one slow frame. Work: our own render-graph node and shadow-map storage next to
  Bevy's, 1–2 days, plus checks that edits refresh the right cube.
# Branch light: status on 2026-11-29 (evening)

`light` is merged into `main` (d314892); this branch continues from `main`.

## Light state has one owner (fix of the owner's report «день/ночь ломает тени»)
Cause: three places switched the same moon, fog, ambient, clear colour and sky. `env::set_night` despawned
and respawned the moon without shadows; `lit::set_mode` saved and restored «Ночь» in `night_before`
(stale after N inside the game view, lost on reopening a map); `apply_moon` ran only on buffer rebuilds;
`sky_level` patched the sky brightness after whichever ran last; the baked view kept the previous map's
build after another map was opened and never noticed a finished build.

Now:
- `env::sync` (runs every frame after `lit::drive`, does nothing unless an input changed) derives moon,
  its shadows, ambient, fog, clear colour and sky from: the light mode, «Ночь» and «Небо карты» (choices
  of the flat view only), shadow quality, the map and its revision.
- Game-light views are always night with the sky, as the game plays this map. «Ночь» (N, toolbar button,
  «Вид» menu) and «Небо карты» are disabled there with a tooltip; the N key says why in the status line.
  The flat view keeps the owner's own choice untouched.
- Start screen: moon, fog, sky and shadowed lights go; the mode stays for the next map.
- Baked light follows the file: working copy — the newest of the editor's own build
  (`<out>/rp_wf_edit.bsp`) and the generator's (`build/out/<map>.bsp`); a plain VMF — `<name>.bsp`
  beside it, else «нет собранной карты». Checked every 2 s in the baked view; a finished build is read
  and laid on the uncut meshes (kept per entity, so rebuilt brush or terrain meshes are cut again).
- Status JSON: `light.exposure`, `busy`, `bsp`, `moons`, `shadow_lights`; `env.night_choice`,
  `sky_choice`, `game`; `ui.view_rect`. Marks: `view:night`, `view:sky`, `tool:night`, `light:q0..3`.

Check: `scripts/checks/light_matrix.py` (see its header), real input only; frames compared with the
same state reached by the shortest path in a fresh editor, moon shadows by a lit/shadowed probe pair.

## Done earlier (d40920b, driven through input in the sandbox)
- View switch, «Освещённость» overlay with legend, shadow quality list, build-age line.
- Exact, checked against data: lightmaps on world faces, displacements per vertex, 223 light entities vs
  BSP world lights (rel. error 2e-7, `--light-check`), moon value/direction, decoding.
- Approximate: props (leaf ambient cube + 4 strongest visible lights), fog and 2D sky from map entities.
  20.6 % of editor surface area has no baked data (hatched).

## Light tools (part 2, `scripts/checks/light_tools.py`, all through input, sound volume 0)
- Glows of env_fire / env_sprite / light flames in «Как в игре (быстро)»: hidden in «Ровный свет», under
  the overlay and with their layer off (the layer case is in code, not in the check); brightness follows the auto exposure (status `light.glows`).
- Auto exposure stays in the map's env_tonemap_controller range 0.8–1.2 (aim 2/level); on this night map
  it sits at 1.2 even beside a campfire. That matches the rule, not a bug.
- «Проверка света» (`light:check`): probe under the cursor (`light_check.probe_reading`), darkest walkable
  places with «Встать» (camera at eye height over the spot), lights that light nothing with a select
  button (`light:bad:{k}`; 37 on Widows Field, most of them under the ground).
- «Глазами игрока» (`light:eyes`, `src/eyes.rs`): camera 64 above the ground under it, steps of 18
  climbed, vertical fov 59.84° (game fov 75 at 4:3); fly keys walk on the ground. Status `eyes`.
- «Звук окружения» (`listen:open`, `src/listen.rs`): «Слушать здесь» picks the soundscape the game would
  (nearest in radius with a clear brush trace, the previous one kept outside every range), loops looped,
  random parts every 4–14 s; volume from WF_SOUND_VOLUME. «Зоны на земле» marks walkable ground: one
  soundscape (calm hues), none (red), several in range (yellow), with «Встать» per 512-unit cell.
  Widows Field: 77 cells without a soundscape, 313 where two compete. Status `listen`.

## Unverified
- Absolute brightness against the game: every positioned game frame on disk is from 11-24 or earlier.
  The baked view stays labelled «не сверено с игрой» until the frames below exist.
- Sound is checked by state only (volume 0); nobody has listened to it. The random-part timing is a
  fixed 4–14 s, not each soundscape's own `time` range.
- «Глазами игрока» does not collide sideways: walls are passed through, only the height follows.

## Сверка с игрой, 2026-11-30
`scripts/checks/light_capture.py game|editor|compare`: the local client (one run with the owner's
go-ahead, test map name `wf_light_1129`, nothing overwritten, all removed afterwards) and the editor's
«Как в игре (запечённый)» at the same ten points of `build/shots.json`, same build
`build/out/rp_widowsfield_a1.bsp`. Brightness per screen cell (8×5), median editor / game:

| point | exposure 1.2 | exposure 1 | + LDR lightmap byte |
|---|---|---|---|
| b_field | 1.18 | 1.08 | 1.13 |
| camp_b_fire | 1.14 | 1.06 | 1.08 |
| wood_0 | 1.11 | 1.03 | 1.06 |
| hamlet_street | 1.07 | 0.99 | 1.04 |
| hamlet_house_in | 0.55 | 0.52 | 1.05 |
| fort_yard | 1.08 | 0.99 | 1.09 |
| crypt_hall_mid | 1.00 | 0.91 | 1.01 |
| cave_hall1 | 1.00 | 0.91 | 0.98 |
| ruins_hall | 1.08 | 0.99 | 1.01 |
| mill_inside | 0.81 | 0.80 | 1.23 (1.7 vs 1.1 of 255) |

Mean |log ratio| 0.126 → 0.067.

- The owner's client runs `mat_hdr_level 0`: it draws the LDR lightmaps with no auto exposure, so the
  map's env_tonemap_controller (0.8–1.2) does nothing there. The editor drew the LDR set ×1.2; now ×1
  (`LDR_VIEW` in lit.rs). Players with HDR on see the HDR set with exposure, which the editor does not show.
- Near-black rooms: the LDR lightmap is a byte of 127.5·L^(1/2.2) (mathlib `lineartolightmap`,
  overbright 2) read back through an sRGB sampler, whose linear toe below byte 10 lifts it.
  `ldr_lightmap()` in wf.wgsl does the same for baked light in the game view. Four candidates were
  captured against the same game frames (`<WF_SB>/cap_v*`): the plain sRGB multiply (0.126), a 2.2 output
  (rooms fixed, outdoors +11–25 %), texture byte × gamma lightmap (the same), and this one (0.067).
- Left: outdoors 4–13 % brighter (the game draws detail grass and fog particles over the ground), one
  prop in hamlet_house_in black in the game and lit in the editor (static prop lighting in LDR).
- Not light: the game draws the fire particles and detail grass, the editor does not.
- Sheets: `<WF_SB>/capture_1129/cmp_*.jpg`, numbers in `report.json` (`report_srgb.json` before).

## «Заселить», 2026-11-30
`src/populate.rs`, card in `ui/foliage.rs`, check `scripts/checks/populate.py` (input at 1.0 and 1.5).
- Recipes Лес с опушкой / Редколесье / Каменистый склон / Берег / Луг / свой рецепт (rows: set, layout
  группами / по краю / вразброс, density, rule chips). Area: dragged rectangle, selected ground, whole map.
- Plan on its own thread from a ground snapshot, deterministic by seed; keeps off things, water, buildings
  and painted paths (path side of a blend read from `$surfaceprop`/`$surfaceprop2`, then texture names).
- Preview rings by row, count line against 16 384, «Другой вариант», density 0.25–3×.
- «Применить» lays in portions (96 a frame, 8 ms) joined into one undo step by a shared stroke id; a map
  change meanwhile stops it with the count laid. Over the limit: refused with the reason.
- Measured: whole map 6 292 things, planner 0.1–0.25 s, laid in 2.2 s with frames as idle; undo byte-exact;
  owner_edits replay 0 differences; vbsp++ cut with all props in sprp.

## Status at 03:20, 2026-11-30
- Done and handed to wf-merge: «Заселить» (09e9d6a, efc1e1a), dark rooms (e39b47b), merges of main.
- In progress: nothing open.
- Next step: static props in LDR. In hamlet_house_in one box is black in the game and lit in the editor.
  Static props get per-vertex light through `lineartovertex` (pow 1/2.2 × 0.5, mathlib
  color_conversion.cpp); compare `prop_light` in wf.wgsl against that with the same four-variant capture
  (`<WF_SB>/lit2/variants.ps1` pattern, game frames in `capture_1129/game`, no new game run needed).
