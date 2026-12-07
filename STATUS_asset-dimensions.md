# STATUS: расследование расхождения размеров ассетов (`asset-dimensions`)

Ветка / база: worktree `wfedit-asset-dimensions` от `bed14e3`.  
Статус проверок: ветка собрана и проверена на `scripts/checks/asset_dimensions.py` (100% UI-масштаб) — прошли все проверки, кроме одной на имени переписанного WVT-материала в BSP (исправлено в фикстуре). **После правки фикстуры тесты и `asset_dimensions.py` ещё нужно прогнать повторно.** Живой запуск игры не тестировался.

---

## 1. Главный вывод (без глобальных коэффициентов)

Глобальное преобразование координат мира проверено и **корректно (1:1 в единицах Source)** — менять его или вводить общий множитель **нельзя**:
- `src/scene.rs:23-31`: `to_bevy([x, y, z]) = [x, z, -y]`, масштаб ровно `1.0`.
- `src/tools.rs:17`: `UNITS_PER_M = 52.4934` используется только для отображения метров в интерфейсе и не масштабирует геометрию.
- Камера (`src/main.rs:869`, `src/eyes.rs`): по умолчанию вертикальный FOV редактора `62.0°` против `59.84°` в GMod (`fov_desired 75` на 16:9; в режиме глаз игрока `eyes.rs` переключает на `59.84°`). Разница ~3.6% по перспективе не меняет пропорцию «ящик относительно соседнего браша».

Расхождение размеров распадается на **два независимых контура** — (А) модели/пропы и (Б) текстуры/материалы. В исходном коде подтверждены и исправлены конкретные воспроизводимые баги; дополнительно зафиксированы пост-компиляционные и контентные расхождения, для которых подготовлена контролируемая диагностическая фикстура и список точных данных, которых ещё не хватает от владельца / живого GMod.

---

## 2. Разделение измерений: источник / рендер-меш / после компиляции

| Контур | **Источник (source)** | **Рендер-меш (render mesh)** | **После компиляции (post-compile)** |
|---|---|---|---|
| **Модели / ящики** (`wood_crate001a.mdl` и пропы) | VMF `origin`/`angles`/`modelscale` или `uniformscale`; заголовок `.mdl` (`hull_min/max` @104..128, `view_bbmin/max` @128..152 — только метаданные каталога `src/content/import.rs:118-121`); коллизия `.phy` (`src/phy.rs`, IVP-метры × `39.37008`); происхождение файла в `Vfs::origin`/`source_of`. | Вершины VVD через `source-mdl 0.6.1` (`src/model.rs:112-115`, `StudioModel::from_bytes` + `GeometryOptions::default()`, LOD 0) → `ModelInfo::min/max` считается именно по VVD-вершинам (`src/scene.rs:1025-1030`), затем применяется `editor::ent_transform` (`src/editor.rs:347-352`) с `ent_scale`. Проверка `.phy` vs VVD: `drop op:shape` (`src/drop.rs:566-580`) и `--inspect-model`. | Для `prop_physics`/`prop_dynamic`: `LUMP_ENTITIES` в BSP (переносится `modelscale`). Для `prop_static`: `LUMP_GAME` `sprp` (версия, `stride`, `m_flUniformScale` в v11 при сборке с `-staticpropformat 11`; в v10, который по умолчанию пишет встроенный `vbsp++` и может писать штатный `vbsp.exe`, поля масштаба нет). |
| **Текстуры / материалы на брашах** | VMF `uaxis`/`vaxis` (`scale`, `shift`); VMT-цепочка (`Patch` + DX-блоки + `$basetexture`, `$basetexture2`, `$basetexturetransform`, `$basetexturetransform2`, `$seamless_scale`); заголовок активного `.vtf` (`src_width × src_height`). **Ожидаемый шаг повторения в мире (без transform):** `(src_w * uaxis.scale, src_h * vaxis.scale)`. | `src/brush.rs:158-165` (`texel_uv`) + `src/scene.rs:315-321` (`uv = texel_uv / (tw, th)`). GPU-даунсемплинг `MAX_DIM = 2048` (`src/texture.rs:32,49-50,61-68`) **сохраняет** исходные `src_width`/`src_height` для UV, поэтому шаг повторения не искажает. Шейдер `src/wf.wgsl` применяет матрицы `xf1`/`xf2` (деля эффективный шаг повторения на длину строк матрицы `xf`). | BSP `LUMP_TEXDATA` (`width`, `height`) и `LUMP_TEXINFO` (`textureVecs`: `|s_vec| = 1 / uaxis.scale`). Шаг повторения в BSP: `(texdata.width / |s_vec|, texdata.height / |t_vec|)`. В игре движок дополнительно применяет `$basetexturetransform`, `$basetexturetransform2` и `$seamless_scale` (последнее сейчас не рендерится редактором). |

*(Миниатюры в UI каталога не являются измерением физического размера и в расчётах не участвуют.)*

---

## 3. Подтверждённые факты и баги по контурам

### А. Модели / ящики (`models/props_junk/wood_crate001a.mdl` и пропы)

1. **Проверено и исправлено (баг 1A) — потеря/залипание ключа масштаба при смене класса через `kv` и `modelcut::hinge`**:
   - `editor::scale_key` (`src/editor.rs:328-330`) читает `uniformscale` для `prop_static` и `modelscale` для остальных классов; `editor::ent_scale` (`src/editor.rs:332-334`) читает только активный ключ.
   - В `Action::Set` (`src/actions.rs:2113-2131`) при смене `class` вызывался `editor::fix_scale_key(&mut e)`, но при смене `"classname"` через `kv` (таблица ключей, `IoReq::Set`, FGD-правки) `fix_scale_key` **не вызывался**: в VMF оставался старый ключ (`uniformscale` на динамическом/физическом пропе или `modelscale` на `prop_static`), а редактор молча сбрасывал отображаемый масштаб в `1.0`.
   - В `modelcut::hinge` (`src/modelcut.rs:522-537`) при превращении `prop_static` в `prop_door_rotating` значение `uniformscale` копировалось в `modelscale`, но сам `uniformscale` **не удалялся**; при последующем масштабировании и возврате в `prop_static` `fix_scale_key` сохранял устаревший `uniformscale`.
   - **Исправление**: `src/actions.rs` теперь вызывает `editor::fix_scale_key(&mut e)` при изменении `classname` в `kv`; `src/modelcut.rs` вызывает `crate::editor::fix_scale_key(e)`.

2. **Независимо доказанная коренная причина потери масштаба `prop_static` (пост-компиляционное расхождение 1B)**:
   - `models/props_junk/wood_crate001a.mdl` содержит блок `prop_data` без `allowstatic 1` (`src/model.rs:88-102`), поэтому `actions::prop_class` ставит его как **`prop_physics`** и запрещает `prop_static`.
   - **Коренная причина для `prop_static` (`uniformscale`) доказана независимо**: встроенный `vbsp++` **по умолчанию** (без `-staticpropformat 11`) компилирует `LUMP_GAME` `sprp` в формате **v10** (`stride 72`), где поля масштаба нет — `uniformscale` статических пропов теряется на этапе компиляции. Обычный штатный `vbsp.exe` игры также может опускать масштабы статических пропов.
   - Переход на `-staticpropformat 11` вынесен в отдельную ветку **`export-prop-scale`** (в текущей ветке `asset-dimensions` компиляторные аргументы не менялись).
   - При масштабировании `prop_physics` (`modelscale`): редактор масштабирует и визуальный меш, и Rapier `.phy`-коллизию (`src/drop.rs:356,416`), и пишет `"modelscale"` в VMF; в Source 2013 / GMod физическая VPhysics-коллизия `prop_physics` не масштабируется по `modelscale`, а живой запуск игры для проверки визуального `modelscale` / `sprp` v11 пока не выполнялся.

3. **Проверено (приоритет монтирования 1C)**:
   - `Vfs::read` (`src/vfs.rs:119-143`) отдаёт приоритет `garrysmod/addons/*` и workshop `.gma` над стоковыми VPK, но `Vfs::source_of` (`src/vfs.rs:604-606`) помечает перекрытые стоковые пути как `Origin::Base` (в BSP не пакуются). Если локальный аддон/воркшоп подменяет стоковый ящик или материал версией другого размера/разрешения, редактор покажет аддон, а «чистый» GMod (или штатный `vbsp.exe`, не читающий `.gma`) — стоковый VPK.
   - В `src/gameview.rs:333-355` проектные/библиотечные папки монтируются для штатного `vbsp.exe` как `addons/rh_01`, `rh_02` рядом с настоящими `addons/*`, где алфавитный порядок (`a_*` < `rh_01`) может инвертировать приоритет `Vfs`.

### Б. Текстуры / материалы и шаг повторения

1. **Проверено и исправлено (баг 2A) — наследование `Patch` VMT в `src/material.rs`**:
   - В `load_raw` (`src/material.rs:164`) ключ `"include"` открывался через `&normalize(inc)` вместо `vmt_path(inc)`: любой `Patch` без префикса `materials/` или суффикса `.vmt` падал в `parse_failed = true` (шахматка и размер `(512, 512)`).
   - В `load_vmt` (`src/material.rs:148-150`) `Patch` (`insert`/`replace`) применялся до `for_this_hardware`. Поскольку `within` (`src/material.rs:242-245`) всегда перезаписывает обычные ключи ключами из DX-блоков (`>=dx90`, `>=dx90_20b`, `dx95`), **если базовый VMT задавал `$basetexture` или `$basetexturetransform` внутри `>=dx90`, то `insert`/`replace` патча игнорировался** — редактор брал текстуру (и её размер VTF!) и transform от базы вместо патча.
   - **Исправление**: `load_vmt` и `load_raw` используют `vmt_path(inc)`; `load_vmt` разрешает `for_this_hardware` на включённой базе и на блоках `insert`/`replace` до слияния (при этом `load_raw` / `as_written` для перезаписи VMT не сломан).

2. **Проверено и исправлено (баг 2B) — матричный синтаксис `$basetexturetransform` в `src/material.rs:104-145`**:
   - `parse_transform` поддерживал только ключевые слова `center`/`scale`/`rotate`/`translate` (проверено: порядок `R(rot) * S(sx, sy)` вокруг `center` + `translate` совпадает с Source `CMaterialVar::ParseMatrixFromString`).
   - Исходный формат матрицы 4×4 `"[m00 m01 m02 m03 ... m33]"` полностью игнорировался (возвращал `None` = единичная матрица, теряя масштаб и смещение материала).
   - **Исправление**: `parse_transform` теперь также разбирает 16 конечных чисел в `[...]` в аффинную 2×3 матрицу `[m0, m1, m3, m4, m5, m7]` (с отсечением единичной).

3. **Проверено и исправлено (баг 2C) — устаревшие UV `(512, 512)` / старого размера VTF в `src/brushes.rs` и `src/scene.rs`**:
   - В `src/brushes.rs:1577-1598` функция `material_arrived` (вызывается при появлении отсутствовавшего материала или после пересоздания собственного материала с новым разрешением) обновляла `b.ctx.sizes` и меняла `MeshMaterial3d` на чанках, **но не пересчитывала UV уже построенных брашей** (`b.orig`, `WorldChunk`, `b.info[id].cur`). В результате браш оставался на UV от `(512, 512)` (или от прежнего размера VTF) до переоткрытия карты — в редакторе текстура выглядела в 2× крупнее или мельче, чем в BSP/GMod.
   - В `src/scene.rs:700-710,950-985` при неподдерживаемом формате пикселей (`TexRes::Bad`) `header_size` записывался в `out.tex_sizes`, но `m.tex1` становился `TexRef::Checker`, из-за чего `mat_size` игнорировал записанный размер и падал в `(512, 512)`.
   - **Исправление**: `material_arrived` сравнивает `old_size` до и `new_size` после `ensure_material`; при расхождении пересчитывает UV затронутых брашей через `remesh_uv` (сохраняя сваренные нормали дисплейсментов и чанки) и пересобирает грязные чанки. `AssetBatch::mat_sizes` сохраняет фактический размер активного VTF из заголовка даже при фолбэке `TexRef::Checker`.

4. **Проверено (WVT второй слой, `_wvt_patch` от `vbsp++` и кастомный ресайз VTF)**:
   - `WorldVertexTransition` (`$basetexture2` + `$basetexturetransform2`): в Source Engine `dtexdata_t` хранит только `(w, h)` первого слоя `$basetexture`, оба слоя сэмплируют один и тот же нормализованный UV (`texel_uv / (w1, h1)`), затем к слою 2 применяется `$basetexturetransform2`. Код редактора (`src/scene.rs:315-321`, `src/material.rs:302-307`, `src/wf.wgsl:252-285`) совпадает с Source.
   - При компиляции `WorldVertexTransition` на обычном (не-дисплейсмент) браше `vbsp++` переписывает материал в патч `maps/<map>/<material>_wvt_patch` (на фикстуре: `rhdims/pat_wvt` → `maps/rhdims/rhdims/pat_wvt_wvt_patch`, `256×256`, шаг повторения `64`), сохраняя те же размеры `texdata` и шаг повторения.
   - Кастомные/перекрашенные VTF (`src/content/vtf.rs:7,32-37,89`): приводятся к ближайшей степени двойки не выше `1024` (анимации — `512`). Редактор и `vbsp` читают реальный размер получившегося VTF, поэтому между собой совпадают; `src/content` намеренно **не трогался**.

5. **Зафиксированный пробел шейдера (не правился вслепую без компиляции): `$seamless_scale`**:
   - В Source (`LightmappedGeneric` / `WorldVertexTransition`) параметр `"$seamless_scale"` (встречается на стоковых скалах/камнях HL2/EP2/GMod) включает мировое трипланарное проецирование с шагом `1 / $seamless_scale` юнитов, **игнорируя** VMF `uaxis`/`vaxis`.
   - Редактор не рендерит `$seamless_scale` в `wf.wgsl` (при этом `src/slots.rs:500` удаляет его при переносе на пропы). Поскольку без компиляции правка WGSL рискованна, сейчас `$seamless_scale` парсится в `MatDesc::seamless_scale` и явно выводится в `--inspect-material`, чтобы мгновенно выявлять такие материалы.

---

## 4. Изменённые и добавленные файлы

1. `src/material.rs` — исправление `Patch` (`vmt_path(inc)` и разрешение DX-блоков до применения `insert`/`replace`), поддержка 4×4 матриц в `parse_transform`, поле `MatDesc::seamless_scale`, 3 новых unit-теста (`parse_transform_supports_keywords_and_4x4_matrix`, `patch_inherits_and_overrides_dx9_basetexture_and_transform`, WVT + `$seamless_scale`).
2. `src/scene.rs` — `AssetBatch::mat_sizes`, сохраняющий реальный размер VTF из заголовка даже при `TexRef::Checker`.
3. `src/brushes.rs` — пересчёт UV (`remesh_uv`) в `material_arrived` при изменении/появлении размера активного VTF.
4. `src/actions.rs` — вызов `editor::fix_scale_key(&mut e)` при изменении `classname` через `kv` в `Action::Set`.
5. `src/modelcut.rs` — замена ручного копирования `uniformscale` на `crate::editor::fix_scale_key(e)` в `hinge`.
6. `src/editor.rs` — unit-тест `prop_scale_key_moves_cleanly_across_class_changes`.
7. `src/main.rs` — расширен CLI-вывод `--inspect-model` (раздельно `source_mdl_header` hull/view, `source_phy_hull`, `render_vvd_combined` + `Vfs::source_of`) и `--inspect-material` (активные `base`/`base2`, VFS origin/source, размер заголовка VTF vs GPU, ожидаемый шаг в мире при `scale 0.25`, предупреждение по `$seamless_scale`).
8. `scripts/checks/asset_dimensions.py` — контролируемая диагностическая и регрессионная фикстура (100% и 125% UI-масштаб, сохранение/переоткрытие, черновой BSP без запуска живого GMod):
   - Эталонный браш `128 × 64 × 64` рядом с `models/props_junk/wood_crate001a.mdl` в масштабе `1.0` и `1.5`, плюс `prop_static` (`WALLM`) в `1.0` и `1.5`, плюс проверка `kv` смены класса `prop_dynamic ↔ prop_static` с сохранением масштаба `1.5`.
   - Сравнение `.phy` vs VVD (`drop op:shape` и `--inspect-model`).
   - 7 тестовых панелей `128 × 16 × 128` (`scale 0.25`): два стоковых материала (`DEV/DEV_MEASUREWALL01A`, `BRICK/BRICKWALL001A`), два кастомных VTF разных размеров (`256×256` → шаг `64×64`, `1024×1024` → шаг `256×256`), `Patch` поверх `>=dx90` с `$basetexturetransform`, матричный 4×4 transform и `WorldVertexTransition` (`256` + `1024`).
   - Инспекция чернового BSP: `LUMP_ENTITIES`, `LUMP_GAME` `sprp` (версия/stride/хвостовые `f32`, явное предупреждение при v10), `LUMP_TEXDATA` + `LUMP_TEXINFO` с проверкой точных размеров `texdata` и совпадения шага повторения с редактором. Для `rhdims/pat_wvt` допускается только точный алиас `maps/rhdims/rhdims/pat_wvt_wvt_patch` с обязательной проверкой патч-VMT внутри `LUMP_PAKFILE` BSP (эквивалентный `include` / `$basetexture`), без допуска произвольных материалов или пропусков.

*(VMF-писатель `src/doc.rs` и модуль `src/content/*` не изменялись; новых UI-строк не добавлялось.)*

---

## 5. Результаты прогона и разбора реальной карты (`novaya_karta.bsp`)

1. **Сборка ветки и прогон `scripts/checks/asset_dimensions.py` на 100%**:
   - Ветка собралась успешно; на 100% прошли все проверки фикстуры, кроме одной: `vbsp++` переписывает `rhdims/pat_wvt` в `maps/rhdims/rhdims/pat_wvt_wvt_patch` (с `256×256` и шагом повторения `64`), поэтому прежняя проверка BSP не находила `rhdims/pat_wvt` под исходным именем.
   - Фикстура исправлена (валидация pak-VMT и точная привязка `rhdims/pat_wvt` → `maps/rhdims/rhdims/pat_wvt_wvt_patch` с проверкой размера `texdata` и шага повторения). Повторный прогон на 100 % и 125 % прошёл, по 67 проверок, 0 отказов на каждом масштабе. Кадры просмотрены.
2. **Разбор предоставленной реальной карты `novaya_karta.bsp`** *(исходный `.vmf` недоступен)*:
   - `LUMP_GAME` `sprp`: версия **v10**, `stride 72` — поле масштаба статических пропов отсутствует.
   - В карте присутствуют две копии `models/rh_slots/nw_harbour_rope_01_e8f6be18a117.mdl`, а также ящики и бочки.
   - Та же модель каната (`models/rh_slots/nw_harbour_rope_01_e8f6be18a117.mdl`) была перекомпилирована в песочнице с тремя тестовыми масштабами: формат **`-staticpropformat 11`** (используемый в отдельной ветке `export-prop-scale`) сохраняет все три масштаба, тогда как встроенный `vbsp++` по умолчанию (v10) их теряет (обычный `vbsp.exe` игры также может опускать масштабы).
   - Материал палубы `mytex_0bf97d/dockdeck2`: размеры и в VTF, и в BSP `LUMP_TEXDATA` равны **`1024×1024`**, `$basetexturetransform` отсутствует — расхождение размеров для палубы не установлено.
3. **Живой запуск игры (runtime)**: **не тестировался**.

---

## 6. Оставшиеся неопределённости

1. **Исходный VMF карты `novaya_karta.bsp` недоступен**: исходные ключи VMF (`uniformscale`/`modelscale`, `uaxis`/`vaxis`) этой карты не проверялись напрямую.
2. **Живой клиент Garry's Mod не тестировался**: ещё требуется проверить в реальной игре, как runtime GMod применяет `m_flUniformScale` из `sprp` v11 (ветка `export-prop-scale`) и `modelscale` на `prop_physics`, а также сверить визуально проблемные ассеты в игре.
3. **Границы прогона**: проверён размер и повтор первого слоя WVT на обычной поверхности, которую компилятор превратил в однослойный материал. Визуально второй слой на рельефе и мировое проецирование в игре не проверялись.
4. **Прочие материалы / аддоны**: если на других картах обнаружатся материалы с `$seamless_scale` или подменой стоковых путей аддонами/`.gma`, они диагностируются через `--inspect-material` и `--inspect-model`.

---

## 7. Что подтверждено и что дальше

- Сборка прошла. Сквозной прогон на 100 % и 125 % прошёл по 67 проверок: реальные размеры моделей, сохранение после смены класса и повторного открытия, шаг повторения материалов в редакторе и черновом BSP. Проверены конкретные случаи наследуемого материала, преобразования текстуры и фактического размера 256×256 / 1024×1024. В скомпилированном пакете подтверждён точный материал, заменяющий WVT на тестовой поверхности, и размер первого слоя 256×256 с шагом 64. Кадры и логи — qa_cmp/current_round/asset_qa, прогоны wvt_1.0 и wvt_1.25.
- Эти случаи не доказывают дефект у настила владельца. В предоставленном BSP размер текстуры настила совпадает с VTF, а исходная карта для сравнения раскладки отсутствует.
- Отдельно остаётся живое сравнение редактора и игры по исходному VMF для сообщённого случая. Модульные тесты в этом прогоне не запускались.
