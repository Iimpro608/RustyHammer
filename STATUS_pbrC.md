# Смеси земли с картами нормалей

## Сделано
- `src/doc.rs`:
  - `Doc::world_key_file` теперь читает ключ мира через `self.world_value_range(key)` (и в запасной ветке допускает блок `world` в самом начале файла), поэтому `world_key` (в том числе чтение `rh_ground_paints` в `paint::pairs_and_extras`) больше не теряет ключи в картах, начинающихся прямо с блока `world` без предшествующего перевода строки.
- `src/content/import.rs`:
  - `OWN_PBR_KEYS` расширен ключами двухслойных смесей (`$basetexture2`, `$surfaceprop2`, `$basetexturetransform`, `$basetexturetransform2`, `$bumpmap2`, `$mraotexture2`), поэтому `is_own_pbr_vmt` и `is_pbr_part` распознают парные `<смесь>_pbr.vmt` как служебные части материала (скрыты из окон выбора и группируются вместе со смесью).
- `src/vfs.rs` и `src/material.rs`:
  - Добавлены `Vfs::exists_without_project`, `Vfs::read_without_project`, `material::expanded_without_project`, `material::as_written_without_project` для чтения базовых материалов из игры и библиотеки без подмены проектом другой открытой карты.
- `src/collab/content.rs`:
  - Добавлена `path_taken_with_other_bytes(world, rel, bytes)` для проверки, занят ли путь в активной комнате другим содержимым.
- `src/paint.rs`:
  - Генератор смеси (`BlendLayer`, `BlendVmt`, `blend_shine`, `blend_vmt_of`):
    - Штатная смесь `WorldVertexTransition` никогда не пишет `$ssbump`, `$basealphaenvmapmask` с `$bumpmap`, немаскированный `$envmap` с `$bumpmap` или ключи `$basetexture[2]noenvmap`. Ключи `$envmap` / `$envmaptint` / `$normalmapalphaenvmapmask` пишутся только когда оба слоя с картами нормалей используют `$normalmapalphaenvmapmask`.
    - Смесь без карт нормалей побайтово совпадает с прежним цветным генератором (включая необязательные `$basetexturetransform` / `$basetexturetransform2` и без ключей `$envmap*`).
    - `$bumptransform` и `$bumptransform2` пробрасываются в штатную `WorldVertexTransition` для слоёв с собственной (не плоской) картой нормалей; в `PBR_Brush` не пишутся.
    - Плоская карта нормалей `flat_normal_vtf()` кодируется через `content::vtf::encode_normal_with_alpha` как 4×4 `BGRA8888` (`FLAG_NORMAL | FLAG_EIGHTBITALPHA`) с `(128, 128, 255)` и нулевой альфой (`0`).
    - Парный `<лист>_pbr.vmt` (шейдер `PBR_Brush`) и завершающий блок `>=DX120 { "$fallbackmaterial" ... }` пишутся когда хотя бы у одного слоя есть собственная карта MRAO (существующий `.vtf`, отличный от `dev/default_mrao`); второй слой без своей MRAO получает `dev/default_mrao` и свою или плоскую карту нормалей.
  - Защита занятых имён (`choose_flat_normal`, `choose_flat_normal_in`, `ensure_flat_normal`, `can_use_pbr_path`, `ensure_pbr_vmt`, `pick_free_blend_leaf`):
    - Редактор никогда не перезаписывает и не удаляет существующий файл смеси `.vmt` или парный `_pbr.vmt` (создаёт только новые файлы по свободным именам; `ensure_pbr_vmt` открывает файл с `create_new(true)`).
    - Поиск свободного имени плоской карты нормалей ограничен 64 кандидатами (`flat_normal` .. `flat_normal_64`), немедленно возвращает ошибку файловой системы (кроме `NotFound`) и в активной комнате пропускает пути, уже занятые другим содержимым через `path_taken_with_other_bytes`.
    - Если у пары занято только имя компаньона `<лист>_pbr.vmt`, `pick_free_blend_leaf` перебирает следующие свободные имена для всей пары целиком (до 64 кандидатов), и лишь при исчерпании кандидатов отказывается от компаньона.
  - Обновление устаревших смесей и подготовка к сборке (`parse_own_blend`, `upgrade_stale_blend`, `ensure_map_blend_files`):
    - Удалены перезапись на месте, удаление компаньонов и массовый перевод граней всей карты (`RefreshOutcome`, `refresh_blend_file`, `move_ground_material`, `apply_blend_updates`, `refresh_blend_in_world`, `refresh_blend`, `refresh_blend_with_stroke`, `refresh_map_blends`, `is_own_pbr_companion`, `is_own_pbr_blend`).
    - `upgrade_stale_blend` проверяет, устарела ли своя смесь, и при необходимости создаёт новую по свободному имени без изменения старых файлов.
    - `ensure_map_blend_files` перед сборкой только проверяет наличие вспомогательных файлов, названных используемыми смесями карты (плоской карты нормалей и отсутствующего парного `_pbr.vmt`), не меняя грани, документ, ревизию, признак изменений и историю отмены/повтора.
- `src/sculpt.rs`:
  - `Stroke::upgraded_blends` заменил `checked_blends`; в `dab` устаревшие смеси граней, которых касается текущий мазок, готовятся до изменения `Terrain` и подменяются через обычный путь планирования `Plan::Swap` вместе с альфами. Один короткий мазок на устаревшей грани переводит только задетые грани, наносит краску и целиком откатывается одной отменой.
- `src/buildjob.rs`:
  - Перед сборкой вызывается `paint::ensure_map_blend_files(world)` вместо `refresh_map_blends`.
- `src/groundsel.rs` и `src/app/newmap.rs`:
  - Убран вызов `refresh_blend` из `ground_material`; выбор имени плоской карты нормалей использует `choose_flat_normal_in` / `choose_flat_normal` с возвратом ошибок, `can_use_pbr_path` проверяет отсутствие файла.
- Юнит-тесты в `src/paint.rs` и `src/app/newmap.rs`:
  - `blend_shine_table`, `unbumped_blend_stays_byte_identical_to_colour_only_writer`, `blend_normals_and_flat_fallback`, `blend_ssbump_rules`, `pbr_blend_writes_trailing_dx12_block_and_companion_pbr_brush_file`, `flat_normal_vtf_is_4x4_bgra8888_zero_alpha_normal_pointing_straight_out`, `read_layer_resolves_patches_fallbacks_and_filters_missing_vtfs`, `upgrade_stale_blend_never_rewrites_or_deletes_existing_files_and_skips_hand_made`, `one_short_dab_on_stale_blend_swaps_and_paints_and_undo_restores_both`, `build_prep_leaves_clean_map_with_stale_blend_unchanged_and_restores_missing_assets`, `flat_normal_search_is_bounded_returns_fs_error_and_skips_room_collisions`, `foreign_companion_advances_the_whole_pair_before_falling_back_to_stock_only`, `pbr_blend_with_custom_mrao_and_underscore_normal_packs_and_transfers`, `blend_leaf_for_hashes_every_layer_input_and_source_material`, `reserved_flat_normal_and_pbr_paths_never_overwrite_foreign_files`, `two_materials_sharing_one_albedo_stay_separate_in_extras_and_blends`, `save_as_switches_project_root_before_resolving_layers`, `pbr_companion_requires_real_mrao_not_pbr_bump_alone`, `bump_transforms_pass_through_to_stock_blend_not_pbr_companion`.
- Проверки:
  - `scripts/checks/terr_normal.py`: обновлены ожидания для подмены смеси старым цветным текстом (после мазка задетые грани переходят на новый файл смеси с картами нормалей, старый файл побайтово не тронут, далёкие незадетые грани сохраняют старый материал; сборка после подмены не меняет ни файл смеси, ни файл карты и не помечает карту изменённой, а в BSP лежат байты с диска).
  - `scripts/checks/collab_ground_normal.py`: на этапе 2 проверяется, что компаньон указан именно в завершающем блоке `>=DX120`; на этапе 3 проверяется, что задетые мазком грани у гостя совпадают с хостом по новому материалу, файлы переданы побайтово и нанесённая альфа присутствует у обоих.

## Решения и почему
- **Таблица правил штатной смеси `WorldVertexTransition`**:
  - Карты нормалей: самозатеняемые (`$ssbump`) отбрасываются и `$ssbump` никогда не пишется; если обычная нормаль есть у обоих слоёв — пишутся `$bumpmap` и `$bumpmap2`; если только у одного — второму подставляется `flat_normal`; если ни у одного — ключи нормалей не пишутся.
  - `$bumptransform` / `$bumptransform2`: переносятся в штатную `WorldVertexTransition` только для слоёв с собственной (не плоской) картой нормалей. В `PBR_Brush` не пишутся, так как у `PBR_Brush` нет параметров `$bumptransform` / `$bumptransform2`.
  - Блеск (`$envmap`):
    - Смесь без карт нормалей: ключи `$envmap*` не пишутся (поведение как до добавления нормалей).
    - Смесь с картами нормалей, оба слоя с `$normalmapalphaenvmapmask`: пишутся `$envmap "env_cubemap"`, `$envmaptint` (поканальный минимум), `$normalmapalphaenvmapmask "1"`.
    - Все остальные сочетания с картами нормалей (включая один блестящий слой в паре с матовым или плоской картой нормалей, `$basealphaenvmapmask`, немаскированный `$envmap`, отдельный `$envmapmask`, разные типы масок): ключи `$envmap*` не пишутся.
- **Только создание новых файлов и локальное обновление в мазке**:
  - Существующие файлы смесей и компаньонов никогда не перезаписываются и не удаляются. При покраске по устаревшей своей смеси новая смесь создаётся по свободному имени до изменения `Terrain` и применяется через обычный `Plan::Swap` только к граням текущего мазка в одной отменяемой правке. Сборка никогда не меняет карту и не делает её изменённой.
- **Двухфайловая схема для `shaderapidx12` v1.1.3**:
  - Штатная смесь содержит только штатные ключи и завершающий блок `>=DX120 { "$fallbackmaterial" "<смесь>_pbr" }`; парный `<смесь>_pbr.vmt` использует `PBR_Brush` с `"dev/default_mrao"` для слоя без MRAO, без `$parallax` и `$bumptransform`.

## Как проверено и что не проверено
- Тесты редактора в release после правки чтения world от начала файла: 936 прошло, 0 упало, 2 пропущено. Прошёл тест двух материалов с одной картой цвета. Сквозные проверки после именно этой правки ещё не повторялись.
- `$blendmodulatetexture` по карте высот и `$parallax` в смесях земли не реализованы; двухслойное смешивание у `PBR_Brush` на земле (при заданном `$basetexture2`) по строкам DLL вероятно, но в игре не доказано.
- Внешний вид под модом в игре не проверялся. Рецепт проверки для владельца: собрать тестовую карту с текстурой из набора на стене и лампой рядом; в штатной игре стена выглядит как раньше и `mat_reloadallmaterials` ничего не печатает про материал; при запуске с `-shaderapi shaderapidx12` та же стена показывает физически корректный вид (отражения следуют шероховатости, глубина по карте высот), и `mat_reloadallmaterials` не печатает ошибок для `<material>_pbr` (для смеси земли дополнительно проверить переход двух слоёв под `PBR_Brush` и отсутствие ошибок для `<blend>_pbr`).

## После слияния
- Текстуры в корне `materials/` с именем, начинающимся с подчёркивания (`_rock_n.vtf`), сейчас отфильтровываются как служебные render-target имена.
- Если файл карты MRAO удалить уже после создания смеси, упаковка и проверка отсутствующих файлов не сообщат о битой ссылке в парном `_pbr.vmt`.
- Замена файла текстуры по тому же пути во время активной комнаты не подменяет уже принятый файл у подключённых участников.
- При переполнении палитры земли сверх 12 добавленных текстур вытесненная запись теряет привязку к исходному материалу при совпадении цветной текстуры.
- При создании новой карты переиспользуемый `Vfs` может сохранять игровые источники предыдущего проекта (если у того не было дополнительных монтирований, но другой путь к игре).
- В штатном двухслойном шейдере `WorldVertexTransition` вторая карта нормалей может читаться с UV-преобразованием первого слоя.
- Парный `_pbr.vmt` пишется для всей смеси, даже если набор карт есть только у одного из двух слоёв (так задумано по принятому правилу).
- Старые неиспользуемые файлы смесей со временем накапливаются в папке проекта и в списке содержимого долгоживущей комнаты.
- Очень старые смеси с многострочными значениями `$basetexturetransform` внутри кавычек не распознаются построчной проверкой `parse_own_blend`.
- «Сохранить как» без копирования папки содержимого проекта может оставлять рассогласование между путями ресурсов в карте и новой папкой проекта.
- Старые списки `rh_ground_paints`, хранившие имена текстур без `.vmt`, не преобразуются автоматически в имена материалов.

## Следующий шаг
1. Собрать исполняемый файл редактора и сервера, учесть текущую integration, затем прогнать `cargo test --release`.
2. Прогнать `scripts/checks/terr_normal.py`, `scripts/checks/collab_ground.py` и `scripts/checks/collab_ground_normal.py` на масштабах `1.0` и `1.25`.
3. Проверить собранную карту с текстурой из набора и смесью земли в Garry's Mod без мода и с `-shaderapi shaderapidx12`.
