# Статус: набор карт в «Своя текстура» и упаковка по любым ключам

## Сделано

### Распознавание набора (`src/content/texset.rs`)
- Создан модуль `src/content/texset.rs` и подключён в `src/content/mod.rs`.
- Реализованы `MapKind { Color, Normal, Roughness, Ao, Height, Metal, Arm }`, `TexSet`, `TexSet::to_maps()` и `discover(path: &Path) -> TexSet`.
- Поддержаны окончания Poly Haven (`_diff`, `_diffuse`, `_col`, `_color`, `_albedo`, `_basecolor`, `_nor_dx`, `_nor_gl`, `_nor`, `_normal`, `_rough`, `_roughness`, `_ao`, `_disp`, `_height`, `_displacement`, `_metal`, `_metallic`, `_metalness`, `_arm`), ambientCG (`_Color`, `_NormalDX`, `_NormalGL`, `_Roughness`, `_AmbientOcclusion`, `_Displacement`, `_Metalness`) и короткие (`_d`, `_n`, `_r`, `_ao`, `_h`, `_m`), регистронезависимо, с разделителями `_`, `-`, пробел и игнорированием токенов разрешения (`1k`/`2k`/`4k`/`8k`) после первого слова имени.
- При наличии одновременно DX- и GL-нормали выбирается DX; нормаль без пометки считается DirectX, если в имени нет `gl`/`opengl`. Нечитаемые форматы (`.exr`, `.hdr`) отфильтровываются через `import::IMAGE_EXT`.
- Написаны модульные тесты: Poly Haven, ambientCG, короткие имена, приоритет DX над GL, одиночная картинка, разделение двух наборов в одной папке.

### Запись карт набора в VTF (`src/content/vtf.rs`) и проверка чтения (`src/texture.rs`)
- Добавлены `SET_NORMAL_MAX_SIDE = 1024`, `FMT_BGRA8888 = 12`, `normal_set_side`, `fit_to`, `encode_normal_map`, `encode_normal_with_alpha`, `encode_data`.
- `encode_normal_map` переворачивает зелёный канал для OpenGL-нормалей (`g = 255 - g`), перенормализует каждый пиксель после масштабирования и на каждом mip-уровне, пишет `BGR888` (`FLAG_NORMAL`) без альфы и `BGRA8888` (`FLAG_NORMAL | FLAG_EIGHTBITALPHA`) с маской блеска в альфе; размер — степень двойки не больше 1024 и без увеличения сверх исходной картинки.
- `encode_data` упаковывает карты данных (MRAO, высота) в `DXT1` с полной цепочкой mip-уровней.
- Проверено, что `src/texture.rs` уже декодирует `ImageFormat::Bgra8888`, `Bgr888`, `Dxt1` и `Dxt5` в `load` и `load_rgba`.
- Написаны модульные тесты на сохранение векторов, переворот зелёного, сохранность альфы, флаги/формат заголовка, размер 300×200 -> 256×128 и число mip-уровней.

### Задание и сборка материала из набора (`src/content/import.rs`, `src/content/mod.rs`, `src/content/library.rs`)
- Добавлена структура `TexMaps` и поле `set: Option<TexMaps>` в `MaterialJob`; обновлены все литералы `MaterialJob`.
- В `Look` добавлено поле `has_set` (с `serde(default)` для совместимости со старыми `pack.json`); обновлены все литералы `Look`. Добавлена `look_of_material(root, text, material)`, восстанавливающая признак набора по `$mraotexture` или по `$bumpmap "<material>_normal"` вместе с сохранёнными исходниками набора; чужие и собранные вручную материалы читаются без изменений.
- В `Card` (`src/content/mod.rs`) добавлено поле `set: Option<import::TexMaps>`, проброшен путь данных через `new_card`, `edit_own`, `copy_stock`, `look_of_card`, `create`, `free_material` и `redraw_material`.
- Набор применяется только к `Use::Wall`. Карта нормалей набора побеждает автогенерацию рельефа (`job.relief`); `$bumptransform` при движении текстуры сохраняется.
- Штатный блеск (`LightmappedGeneric`): `gloss = 1 - roughness` пишется в альфу `<name>_normal.vtf`, добавляются `$normalmapalphaenvmapmask 1`, `$envmap env_cubemap` и `$envmaptint` по среднему блеску и металличности (шероховатый камень остаётся матовым около 0.05–0.15, полированный диэлектрик до ~0.50, металл отражает сильнее с оттенком базового цвета). Без карт шероховатости, металла и ARM ключи блеска не пишутся, кроме случая с галочкой `job.shiny`.
- Все поверхностные ключи стены пишутся одной функцией `surface_keys(job, names, stats)`: штатные ключи и `$mraotexture <name>_mrao` на том же шейдере `LightmappedGeneric`, без ключей `$parallax*`.
- Рядом с материалом пишутся `<name>_normal.vtf`, `<name>_mrao.vtf` (R — металличность, G — шероховатость, B — AO; значения по умолчанию 0, 0.8, 1.0; для Poly Haven ARM каналы R и B меняются местами) и `<name>_height.vtf` (при наличии карты высоты).
- Исходники набора сохраняются в `sources/<material>.set/` (с пометкой `normal_gl` для OpenGL), переносятся при обновлении пака в `library::keep_sources`, защищены `part_free` / `owns` / `make_held` от перезаписи чужих текстур (`_normal`, `_mrao`, `_height`, `_b`) и удаляются при пересборке без набора в `remake_held`.
- Написаны модульные тесты в `src/content/import.rs`.

### Упаковка по любым ключам (`src/content/import.rs`, `sendpack.rs`, `workshop.rs`, `mod.rs`, `addonpack.rs`)
- Рядом с `vmt_refs` добавлена функция `vmt_refs_with(text, exists)`, возвращающая объединение значений под известными ключами `TEX_KEYS` (существующих или нет — пропавшие известные текстуры продолжают попадать в отчёт о недостающих) и значений любых других ключей на любой глубине вложенности, для которых `exists("materials/<value>.vtf")` истинно. Числа, векторы, цвета, `env_cubemap`, имена на `_` и переменные на `$`/`%` отсеиваются до вызова предиката.
- `vmt_refs_with` подключена в `Walk::material` (`src/content/sendpack.rs`, покрывает и упаковку BSP, и обмен ресурсами в «Онлайн» через `sendpack::closure`), в `material_files` и `group` (`src/content/mod.rs`), в `workshop::material` (`src/content/workshop.rs`) и в `import::plan` (`src/content/import.rs`).
- Добавлены модульные тесты в `src/content/import.rs` и `src/content/addonpack.rs` (проверка `sendpack::plan`, `sendpack::closure` и `content::material_files` для `$mraotexture` и несуществующего произвольного ключа).

## Решения и причины
- **Ambient Occlusion в штатном материале**: принято решение мягко подмешивать AO в `$basetexture` с силой 50% (`k = 1 - 0.5 * (1 - ao)`), оставляя исходник цвета в `sources/` без изменений и записывая полную карту AO в канал B файла `_mrao.vtf`. Причина: лайтмап VRAD затеняет только крупную геометрию, тогда как мелкие швы и трещины в штатном Garry's Mod без AO выглядят плоско; сила 50% добавляет глубину щелям, не превращая тени в чёрные пятна и не вызывая сильного двойного затемнения, если DX12-мод применит канал B из `$mraotexture`.
- **Однобуквенные суффиксы в `texset`**: `_d`, `_n`, `_r`, `_h`, `_m` распознаются только при наличии хотя бы одного слова базового имени перед ними, чтобы одиночные файлы с однобуквенным именем не теряли базовое имя.
- **Масштабирование карт данных и нормалей**: в `fit_to` используется `FilterType::Triangle` (с предварительным делением вдвое при сильном уменьшении), чтобы избежать выбросов Lanczos на векторах нормалей и границах масок.
- **Хранение исходников набора**: выбрана папка `sources/<material>.set/` по аналогии с `sources/<material>.frames/`, что исключает пересечение имён с другими текстурами, упрощает очистку устаревших файлов при пересборке и перенос исходников в `library::keep_sources`.
- **Владение `_height.vtf`**: поскольку ключи `$parallax*` не пишутся в `.vmt`, `owns()` определяет принадлежность `<material>_height.vtf` по наличию сохранённого исходника высоты в `sources/<material>.set/` (при отсутствии отдельного `<material>_height.vmt`).

## Что не покрыто и что делать дальше
- Интерфейс карточки «Своя текстура» для показа распознанных карт набора, ручной подстановки/очистки отдельных карт, переключения DirectX/OpenGL и уведомления о приведении размера (`src/ui/resources.rs` + перевод новых видимых строк в `assets/lang/en.json`).
- Автоматический вызов `texset::discover` при открытии карточки / перетаскивании набора файлов в `src/content/mod.rs` и поддержка набора в команде порта управления `AssetsReq::Card`.
- Автоматический проверочный сценарий `scripts/checks/texset_own.py`.

## Не проверено
- Сборка и прогон тестов (`cargo check`, `cargo test --release`) в этой среде не запускались.
- Подхватывает ли мод `shaderapidx12` ключ `$mraotexture` на штатном шейдере `LightmappedGeneric`, по строкам DLL не доказано — нужна проверка в игре с модом. Рецепт проверки: собрать тестовую карту с одной текстурой из набора на стене и источником света рядом, запустить игру с параметром `-shaderapi shaderapidx12`, осмотреть стену под движущимся светом (фонариком), сравнить при `mat_fullbright 0` / `mat_specular 1` и ту же карту без этого параметра запуска; в консоли выполнить `mat_reloadallmaterials` после ручной правки шейдера в `.vmt` на `PBR_Brush`, чтобы увидеть полный PBR-вид для сравнения.
