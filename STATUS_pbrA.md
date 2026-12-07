# Статус: набор карт в «Своя текстура» и упаковка по любым ключам

## Сделано

### Безопасность файлов пользователя и владение частями материала (`src/content/import.rs`, `src/content/mod.rs`)
- Усилено правило владения частями материала (`owns`, `part_free`, `remake_held`, `owns_pbr_companion`, `is_own_pbr_vmt`):
  - `<material>_pbr.vmt` считается своим только если он состоит ровно из одного блока `PBR_Brush` с исключительно строковыми ключами из списка `OWN_PBR_KEYS` (`$basetexture`, `$bumpmap`, `$mraotexture`, `$envmap`, `$surfaceprop`, `$parallax`, `$parallaxdepth`, `$parallaxcenter`), а базовый `<material>.vmt` ссылается на него из условного DirectX-блока (`>=DX120`, `==DX120`, `>=DX110` и др., `vmt_dx_fallbacks`); рукописный `_pbr.vmt` никогда не перезаписывается и не удаляется, а попытка создать поверх него набор завершается сообщением о занятом имени;
  - для `.vtf`-частей упоминание проверяется через разобранные ключи `kv::parse` (`vmt_names_tex`), а не подстрокой по тексту (имя в `//`-комментарии не считается владением);
  - `.vtf`-часть, на которую ссылается любой другой `.vmt` пака (по любому ключу через `vmt_refs_with`, функция `textures_used_by_other_vmts`), считается общей и никогда не удаляется при пересборке и при удалении материала (`AssetsReq::Remove`).
- Уточнено правило скрытия компаньона `is_pbr_part(material, read_vmt)`: скрывается только свой `<material>_pbr.vmt`, соответствующий `is_own_pbr_vmt`, на который базовый `<material>.vmt` ссылается из условного DirectX-блока; рукописный `_pbr.vmt` и материал из обычного (не DirectX) `$fallbackmaterial` остаются видимыми в списках (`faces.rs`, `decal.rs`, `library.rs`, `content/mod.rs`).
- Добавлены модульные тесты в `src/content/import.rs` (`ownership_protects_handwritten_pbr_comment_mentions_and_shared_vtfs`), `src/content/mod.rs` (`group_keeps_handwritten_pbr_visible_and_does_not_claim_loose_anykey_textures`) и `src/faces.rs` (`browser_list_hides_own_pbr_companion_but_keeps_handwritten_pbr`).

### Безопасность импорта перетащенных `.vmt` (`src/content/import.rs`)
- В `plan()` (`find_material_rec` и ветка `"vmt"`) добавлена проверка конфликтов (`dep_conflict`) и допустимости путей (`unsafe_vmt_path`, `unsafe_vmt_deps`, `crate::vfs::safe_rel`):
  - зависимость, найденная по `$fallbackmaterial` или ключам текстур, никогда не перезаписывает существующий файл проекта или игры с другими байтами (прежний файл сохраняется, конфликт попадает в `plan.refused`, рекурсия в конфликтующий `.vmt` не идёт);
  - пути с `..`, ведущим `/` / `\` или буквой диска отклоняются, не копируются и попадают в `plan.refused`; `push` и `copy_all` дополнительно проверяют `crate::vfs::safe_rel`.
- Добавлен модульный тест `drop_plan_keeps_existing_project_files_and_refuses_unsafe_dependency_paths`.

### Пересборка набора без исходных картинок и перенос исходников (`src/content/import.rs`, `src/content/mod.rs`, `src/content/library.rs`, `src/ui/resources.rs`)
- В `Card` добавлено поле `set_locked`: если у материала есть свои файлы набора (`has_own_set_files`), но `sources/<material>.set/` отсутствует (пак пришёл с другого компьютера), карточка показывает простое пояснение «Карты поверхности нельзя изменить: их исходных картинок нет на этом компьютере», отключает кнопки выбора/очистки карт, «Объёмная поверхность» и «Блестит», а `AssetsReq::Card` игнорирует изменения карт.
- При сохранении такой карточки `write_material` через `preserved_set_vmt` сохраняет существующие `_normal.vtf`, `_mrao.vtf`, `_normalh.vtf`, штатные ключи поверхности (`$bumpmap`, `$normalmapalphaenvmapmask`, `$envmap`, `$envmaptint`), блок `>=DX120` и `<material>_pbr.vmt` (обновляя `$surfaceprop` в обоих `.vmt`).
- В `src/content/library.rs` функция `keep_sources` теперь сравнивает не только базовый `<m>.vtf`, но и все файлы частей из `PART_SUFFIXES` (`_normal.vtf`, `_normalh.vtf`, `_mrao.vtf`, `_b.vtf`, `_pbr.vmt`), чтобы при изменении любой карты в новом паке старые исходники в `.set/` не переносились.
- Добавлены модульные тесты `remake_without_set_sources_preserves_maps_and_companion_while_updating_surfaceprop` (`import.rs`) и расширен `kept_pictures_follow_only_unchanged_textures` (`library.rs`).

### Разбор ключей материалов и ссылок на текстуры (`src/content/sendpack.rs`, `src/content/import.rs`, `src/content/mod.rs`)
- `material_keys` в `src/content/sendpack.rs` переписан с построчного разбора на обход дерева `crate::kv::parse` (с пропуском блока `Proxies`), так что корректно обрабатываются однострочные блоки, ключи не с начала строки и комментарии с кавычками. Расширен тест `water_names_its_other_materials`.
- В `vmt_refs_with` (`src/content/import.rs`):
  - имена, начинающиеся с `_`, считаются рендер-таргетами только без `/` и `\` (`_rt_camera`), так что папки вроде `_shared/mask` обрабатываются нормально;
  - исключены не-текстурные ключи (`$surfaceprop`, `$surfaceprop2`, `$bottommaterial`, `$underwateroverlay`, `$crackmaterial`, `$fallbackmaterial`), компиляторные ключи `%*` (кроме `%tooltexture`) и блок `Proxies`;
  - условные блоки (включая `>=DX120`) обходятся для всех ссылок на текстуры (для упаковки и обмена ресурсами), при этом редактор в `src/material.rs` по-прежнему игнорирует `>=DX120` / `==DX120` / `>=DX110`.
- В `group()` (`src/content/mod.rs`) для группировки и удаления к материалу привязываются только текстуры известных ключей (`vmt_refs`) и собственные части `PART_SUFFIXES`, а не случайные текстуры под произвольными ключами (упаковка через `material_files` и `sendpack` продолжает забирать их все).
- Добавлен модульный тест `vmt_refs_with_allows_underscore_folders_skips_non_texture_keys_and_reads_dx12_known_keys`.

### Формат `_mrao.vtf`, пиковая память и набор «цвет + высота» (`src/content/vtf.rs`, `src/content/import.rs`)
- `encode_data` в `src/content/vtf.rs` переведён с DXT1 на несжатый `BGR888` (`format = 3`) с полной цепочкой mip-уровней и ограничением стороны `MRAO_MAX_SIDE = 512`, чтобы три независимых канала (металл R, шероховатость G, затенение B) не смешивались блочным сжатием. Добавлен модульный тест `mrao_data_map_is_uncompressed_bgr888_capped_at_512_with_no_channel_bleed`.
- В `write_material` декодирование карт переведено на пошаговую обработку с немедленным уменьшением до рабочего размера (`fit_color`, `encode_fitted`, `load_fitted`, `load_normal_fitted`): в памяти не держатся одновременно несколько полноразмерных исходников. Добавлен тест `large_set_maps_are_fitted_on_decode_and_mrao_is_capped_at_512`.
- Поддержан набор «цвет + высота» без отдельной карты нормалей: из карты высоты по `RELIEF_DEFAULT` строится штатная `_normal.vtf` и компаньонная `_normalh.vtf` с картой высоты в альфе (а в `_pbr.vmt` выставляются `$bumpmap <m>_normalh` и `$parallax 1`). Добавлен тест `colour_plus_height_without_normal_derives_normal_and_normalh`.

### Распознавание и скорость перетаскивания папок (`src/content/texset.rs`)
- Токен разрешения (`1k`, `2k`, `4k`, `8k`) теперь извлекается только в конце имени (`rock_diff_1k`) или непосредственно перед токеном вида карты (`brick_1k_diff`), а токен в середине имени (`brick_2k_dark`) остаётся частью базового имени.
- В `collect_cards` наборы разделяются по ключу `(папка, база, разрешение)`, а подбор карт предпочитает то же разрешение > без токена > другое разрешение (`res_rank`).
- Добавлен кэш `DirIndex` на папку: перетаскивание папки с десятками файлов читает и сортирует каталог один раз вместо повторного `read_dir` на каждый файл.
- Добавлены тесты `resolution_token_separates_sets_prefers_same_then_none_then_other_and_keeps_middle_token` и `folder_drop_reads_the_directory_only_once`.

### Интерфейс карточки, браузер материалов, локализация и сквозная проверка (`src/ui/resources.rs`, `src/faces.rs`, `src/ui.rs`, `assets/lang/en.json`, `scripts/checks/texset_own.py`)
- В `src/ui/resources.rs`:
  - галочка «Блестит» отключается (отмечена, с пояснением «Блеск берётся из карт поверхности»), когда в наборе есть шероховатость, металл или общая ARM-карта (`set_locks_shine`);
  - галочка «Объёмная поверхность» отключается и для набора «цвет + высота» без карты нормалей («Используется карта высоты из набора», `set_locks_relief`);
  - добавлено отображение заблокированных карт поверхности при отсутствии исходников (`card:set:locked`) и модульный тест `shine_and_relief_locks_match_surface_maps`.
- В `src/faces.rs` и `src/ui.rs` добавлен отчёт текущего состояния окна «Материалы» (`actions.ui_report["mat_browser"]`: `open`, `query`, `total`, `items`).
- Все новые видимые русские строки и тексты отказов добавлены с английскими переводами в `assets/lang/en.json`.
- В `scripts/checks/texset_own.py`:
  - проверка `_mrao.vtf` обновлена на несжатый `BGR888` (`format == 3`), сторону `<= 512` и точные каналы M/R/AO;
  - добавлен третий синтетический набор «цвет + высота» без карты нормалей (`heightonly_diff.png` + `heightonly_disp.png`) с проверкой производных `_normal.vtf`, `_normalh.vtf`, `$parallax "1"` и `BGR888` `_mrao.vtf`;
  - проверка скрытия `_pbr` в браузере материалов переведена на реальный ввод в `mat:search` (`<m1>_pbr` даёт 0 результатов, `<m1>` показывает базовый материал без `_pbr` в `mat_browser`).

## Решения и причины
- **Несжатый `BGR888` (макс. 512×512) для `_mrao.vtf`**: три независимых скалярных канала в DXT1 ложатся на одну прямую в RGB-пространстве и портят друг друга (например, угол шероховатости 0/255 и AO 0/255 непредставимы одновременно в одном блоке 4×4); 512×512 `BGR888` с mip-уровнями занимает около 1 МБ и точно сохраняет каналы.
- **Строгий список ключей `OWN_PBR_KEYS` для владения `_pbr.vmt`**: если пользователь дописал в `<m>_pbr.vmt` собственные параметры (например `$emissiontexture`, `$mraoscale`) или использовал другой шейдер, файл считается рукописным — редактор его не скрывает, не перезаписывает и не удаляет.
- **Сохранение карт при пересборке без исходников**: когда пак пришёл с другого компьютера без `sources/<m>.set/`, пользователю всё равно нужно менять звук шагов, свечение или зернистость, не теряя готовые `.vtf`-карты поверхности и DX12-компаньон.
- **Токен разрешения только на краю / перед видом карты**: позволяет отличать `brick_1k_diff` от `brick_4k_diff` и при этом не склеивать разные материалы с токеном внутри собственного названия (`brick_2k_dark` и `brick_dark`).

## Что не покрыто и что делать дальше
- Смешивание двух слоёв земли (`WorldVertexTransition` / `PBR_Brush` с `$basetexture2`) в наборе карт пока не реализовано (набор работает для `Use::Wall`).
- Предпросмотр шероховатости, металличности и параллакса во вьюпорте редактора (`src/wf.wgsl`) в этот объём не входит.
- Следующий шаг: собрать проект (`cargo check`), прогнать все модульные тесты (`cargo test --release`) и выполнить `scripts/checks/texset_own.py` (включая масштаб 1.25).

## Не проверено
- Сборка (`cargo check`), модульные тесты (`cargo test --release`) и сквозная проверка `scripts/checks/texset_own.py` в этой среде не запускались.
- **Внешний вид под модом `shaderapidx12` не проверен в игре.** Рецепт проверки: собрать тестовую карту с текстурой из набора на стене и источником света рядом; в обычной игре стена выглядит как раньше, а `mat_reloadallmaterials` ничего не пишет про этот материал; при запуске с `-shaderapi shaderapidx12` та же стена показывает физически корректный вид (отражения следуют карте шероховатости, глубина по карте высоты), а `mat_reloadallmaterials` не выводит ошибок для `<material>_pbr`.
