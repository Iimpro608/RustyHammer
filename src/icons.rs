//! Icons by id. A drawn set goes into `assets/icons/<id>.svg` or `<id>.png` (white on transparent:
//! the interface tints them); an id without a file falls back to the line drawing here, and ids
//! without a drawing (tags, settings sections) are shown as text only.
//! `assets/icons/README` is written from this table (`icons_readme` in the tests); keep them in step.

use std::collections::HashMap;
use std::path::PathBuf;

use bevy_egui::egui;

macro_rules! icon_table {
    ($($v:ident $id:literal $px:literal $mean:literal;)*) => {
        #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
        pub enum Icon { $($v),* }
        impl Icon {
            pub const ALL: &'static [Icon] = &[$(Icon::$v),*];
            pub fn id(self) -> &'static str { match self { $(Icon::$v => $id),* } }
            /// Size in pixels it is shown at (at interface scale 1); goes into the README.
            #[cfg_attr(not(test), allow(dead_code))]
            pub fn px(self) -> u32 { match self { $(Icon::$v => $px),* } }
            pub fn meaning(self) -> &'static str { match self { $(Icon::$v => $mean),* } }
        }
    };
}

icon_table! {
    // tool strip
    Select "tool_select" 24 "Выбор: нажатие по вещи, Shift — добавить, рамка — несколько";
    Move "tool_move" 24 "Переместить: стрелки гизмо";
    Rotate "tool_rotate" 24 "Повернуть: кольца гизмо";
    Place "tool_place" 24 "Поставить вещь из каталога";
    Light "tool_light" 24 "Поставить источник света";
    Scatter "tool_scatter" 24 "Рассыпать: кисть раскладывает модели по земле";
    Erase "tool_erase" 24 "Стереть: кисть убирает вещи выбранных видов";
    Measure "tool_measure" 24 "Линейка: расстояние и высота";
    Figure "tool_figure" 24 "Фигура игрока 72 единицы";
    GroupThings "grp_things" 24 "Группа «Вещи»: поставить, вращать, рассыпать, стереть";
    GroupBuild "grp_build" 24 "Группа «Строить»: стены, комнаты, грани";
    GroupGround "grp_ground" 24 "Группа «Земля»: рельеф и вода";
    GroupLight "grp_light" 24 "Группа «Свет»: источники и свет как в игре";
    GroupObjects "grp_objects" 24 "Объекты игры: каталог всего, что ставят на карту для игры";
    // kinds of the light tool
    LampLantern "lamp_lantern" 28 "Фонарь";
    LampTorch "lamp_torch" 28 "Факел";
    LampWindow "lamp_window" 28 "Свет из окна";
    LampStreet "lamp_street" 28 "Уличный фонарь";
    // actions: tool strip, card toolbar, menus
    Ground "act_ground" 18 "Поставить на землю";
    Align "act_align" 18 "Встать по склону земли";
    Mirror "act_mirror" 18 "Зеркально: отразить выбранное";
    MirrorZ "act_mirror_z" 18 "Зеркально по высоте: вверх ногами";
    LineUp "act_line_up" 18 "Выровнять края или середины по одной линии";
    Spread "act_spread" 18 "Расставить поровну: равные промежутки";
    Focus "act_focus" 18 "Показать: подлететь к выбранному";
    Hide "act_hide" 18 "Скрыть в редакторе";
    Show "act_show" 18 "Показать скрытое";
    Copy "act_copy" 18 "Копия рядом ({key:sel.duplicate})";
    RepeatAgain "act_repeat_again" 18 "Ещё так же: копии с тем же сдвигом и поворотом";
    RepeatRing "act_repeat_ring" 18 "Копии по кругу";
    ReplaceMat "act_replace_mat" 18 "Заменить материал везде на карте";
    ClipCopy "act_clip_copy" 18 "Копировать в буфер ({key:sel.copy})";
    Paste "act_paste" 18 "Вставить у курсора ({key:edit.paste})";
    ClipCut "act_clip_cut" 18 "Вырезать в буфер ({key:sel.cut})";
    Delete "act_delete" 18 "Удалить";
    GroundAll "act_ground_all" 18 "Выбрать всю землю";
    GroundMaterial "act_ground_material" 18 "Материал всей земли";
    GroundLay "act_ground_lay" 18 "Положить землю туда, где её нет";
    GroundAdd "act_ground_add" 18 "Добавить землю: рядом или ярусом";
    SkyPick "act_sky_pick" 18 "Выбрать небо карты";
    Group "act_group" 18 "Сгруппировать";
    Ungroup "act_ungroup" 18 "Разгруппировать";
    RandomYaw "act_random_yaw" 18 "Случайный поворот";
    RandomScale "act_random_scale" 18 "Случайный размер";
    SameModel "act_same_model" 18 "Выбрать все такие же модели";
    InRadius "act_in_radius" 18 "Выбрать всё в радиусе";
    Replace "act_replace_model" 18 "Заменить модель";
    Undo "act_undo" 18 "Отменить";
    Redo "act_redo" 18 "Вернуть";
    Save "act_save" 18 "Сохранить";
    Build "act_build" 18 "Собрать тестовую карту";
    ServerJoin "act_server_join" 22 "Онлайн: подключиться к постоянному серверу";
    RoomJoin "act_room_join" 22 "Онлайн: войти в комнату друга";
    Journal "act_journal" 18 "Кто что сделал";
    PeopleAdmin "act_people_admin" 18 "Люди сервера и приглашения";
    UploadMap "act_upload_map" 16 "Отправить карту на сервер";
    Invite "act_invite" 14 "Пригласить";
    More "act_more" 18 "Ещё: редкие действия";
    Play "act_play" 14 "Прослушать звук";
    Stop "act_stop" 14 "Остановить звук";
    Favorite "act_favorite" 14 "Избранное";
    Rename "act_rename" 14 "Переименовать по-русски";
    Reset "act_reset" 14 "Вернуть как было (снять ручную правку)";
    Close "act_close" 14 "Закрыть";
    // top bar and panel controls
    Places "view_places" 18 "Места на карте";
    Layers "view_layers" 18 "Слои: что показывать";
    ViewMenu "view_menu" 18 "Вид: дальность, сетка, ночь, значки";
    Minimap "view_minimap" 18 "Карта сверху";
    Night "view_night" 18 "Ночь";
    Sky "view_sky" 18 "Небо карты";
    Legend "view_legend" 18 "Легенда значков";
    Settings "view_settings" 18 "Настройки";
    Help "view_help" 18 "Справка";
    Lessons "view_lessons" 16 "Обучение: уроки по шагам на учебных картах";
    SrcCatalog "src_catalog" 18 "Источник: каталог моделей";
    SrcMap "src_map" 18 "Источник: что стоит на карте";
    TilesLarge "view_tiles_large" 14 "Плитка крупная";
    TilesSmall "view_tiles_small" 14 "Плитка мелкая";
    Rows "view_rows" 14 "Список с миниатюрой";
    Search "ui_search" 14 "Поиск";
    Filter "ui_filter" 14 "Фильтры по меткам";
    Clear "ui_clear" 14 "Очистить";
    Expand "ui_expand" 14 "Раскрыть";
    Collapse "ui_collapse" 14 "Свернуть";
    Recent "ui_recent" 14 "Недавние";
    // entity types: 3D view (size here; 40 in the card header, 16 in lists)
    EntProp "ent_prop" 26 "Вещь (prop_static, prop_dynamic)";
    EntLight "ent_light" 26 "Свет";
    EntSpot "ent_light_spot" 26 "Прожектор";
    EntSun "ent_light_environment" 26 "Солнце и небо";
    EntFire "ent_env_fire" 26 "Огонь";
    EntSound "ent_ambient_generic" 26 "Звук";
    EntSoundscape "ent_env_soundscape" 26 "Звук окружения";
    EntSprite "ent_env_sprite" 26 "Спрайт, ореол";
    EntSpawn "ent_info_player_start" 26 "Точка появления";
    EntRope "ent_rope" 26 "Верёвка";
    EntFog "ent_env_fog_controller" 26 "Туман";
    EntSkyCamera "ent_sky_camera" 26 "Камера 3D-неба";
    EntParticles "ent_particles" 26 "Частицы, дым, пар";
    EntSmoke "ent_env_smokestack" 26 "Дым";
    EntSteam "ent_env_steam" 26 "Пар";
    EntSpark "ent_env_spark" 26 "Искры";
    EntCubemap "ent_env_cubemap" 26 "Точка отражений";
    EntGeneric "ent_generic" 26 "Прочая сущность";
    EntWeapon "ent_weapon" 26 "Оружие на земле";
    EntAmmo "ent_ammo" 26 "Патроны";
    EntHealth "ent_health" 26 "Аптечка";
    EntArmor "ent_armor" 26 "Броня";
    EntCharger "ent_charger" 26 "Зарядник на стене";
    EntNpc "ent_npc" 26 "Житель или существо";
    EntTeleport "ent_teleport" 26 "Телепорт и его выход";
    EntHurt "ent_hurt" 26 "Опасная зона";
    EntPush "ent_push" 26 "Толкающая зона";
    EntText "ent_text" 26 "Надпись в воздухе";
    EntHint "ent_hint" 26 "Подсказка в зоне";
    EntMirror "ent_mirror" 26 "Зеркало на стене: отражает комнату, вещи и других игроков";
    EntCameraScreen "ent_camera_screen" 26 "Экран на стене: показывает, что видит камера";
    EntMore "ent_more" 26 "Любой объект игры: класс из описаний игры";
    EntDoorSlide "ent_door_slide" 26 "Дверь, которая едет";
    EntDoorSwing "ent_door_swing" 26 "Дверь на петлях";
    EntButton "ent_button" 26 "Кнопка";
    EntMover "ent_mover" 26 "Подвижная часть: платформа, ворота";
    EntBreak "ent_break" 26 "Ломается от ударов и выстрелов";
    PrefabSave "act_prefab_save" 18 "Запомнить выбранное как заготовку";
    Prefabs "cat_prefabs" 18 "Мои заготовки в каталоге";
    PhysDrop "act_phys_drop" 18 "Уронить: вещи падают и ложатся, как в игре";
    PhysScatter "act_phys_scatter" 18 "Набросать кучу вещей, которые падают и ложатся";
    // catalogue tags: kind
    KindTree "kind_tree" 14 "Деревья";
    KindStump "kind_stump" 14 "Пни, брёвна, коряги";
    KindPlant "kind_plant" 14 "Кусты, трава, цветы";
    KindRock "kind_rock" 14 "Камни и скалы";
    KindBuilding "kind_building" 14 "Постройки, стены, руины";
    KindFurniture "kind_furniture" 14 "Мебель";
    KindWare "kind_ware" 14 "Утварь, посуда, еда";
    KindGear "kind_gear" 14 "Снаряжение, оружие";
    KindLight "kind_light" 14 "Свет и огонь";
    KindGrave "kind_grave" 14 "Кладбище, кости";
    KindCamp "kind_camp" 14 "Лагерь, обоз, знаки";
    KindPaper "kind_paper" 14 "Книги, бумаги";
    KindOther "kind_other" 14 "Прочее";
    // catalogue tags: material
    MatWood "mat_wood" 14 "Дерево";
    MatMetal "mat_metal" 14 "Металл";
    MatStone "mat_stone" 14 "Камень, кирпич";
    MatCloth "mat_cloth" 14 "Ткань";
    MatLeather "mat_leather" 14 "Кожа";
    MatBone "mat_bone" 14 "Кость";
    MatPlant "mat_plant" 14 "Растение, солома";
    MatGlass "mat_glass" 14 "Стекло";
    MatCeramic "mat_ceramic" 14 "Глина, керамика";
    MatEarth "mat_earth" 14 "Земля, песок";
    MatFlesh "mat_flesh" 14 "Плоть";
    MatPaper "mat_paper" 14 "Бумага, пергамент";
    MatWax "mat_wax" 14 "Воск";
    // catalogue tags: size and properties
    SizeTiny "size_tiny" 14 "Мелочь (до 0,5 м)";
    SizeMedium "size_medium" 14 "Средняя (до 1,8 м)";
    SizeLarge "size_large" 14 "Крупная (до 7 м)";
    SizeHuge "size_huge" 14 "Огромная";
    FlagStatic "flag_static" 14 "Статичная (prop_static)";
    FlagDynamic "flag_dynamic" 14 "Подвижная (нет $staticprop)";
    FlagSkins "flag_skins" 14 "Есть окраски";
    FlagCollision "flag_collision" 14 "Есть столкновения";
    FlagLightSource "flag_light_source" 14 "Светит или горит";
    FlagOnMap "flag_on_map" 14 "Уже стоит на карте";
    // settings sections
    SetDisplay "set_display" 18 "Настройки: экран и кадры";
    SetCamera "set_camera" 18 "Настройки: камера и мышь";
    SetInterface "set_interface" 18 "Настройки: интерфейс и значки";
    SetAutosave "set_autosave" 18 "Настройки: автокопия";
    SetKeys "set_keys" 18 "Настройки: клавиши";
    SetHints "set_hints" 18 "Настройки: подсказки и обучение";
    SetWork "set_work" 18 "Настройки: работа с вещами";
    SetMarks "set_marks" 18 "Настройки: значки и сетка на карте";
    SetGame "set_game" 18 "Настройки: игра и папки";
    // commands added with the palette, menus and the problems list
    Isolate "act_isolate" 18 "Только выбранное, остальное спрятать";
    Natural "act_natural" 18 "Сделать естественно: поворот, размер, по земле";
    Where "act_where" 18 "Где на карте такие же";
    Next "act_next" 14 "Следующий найденный";
    Prev "act_prev" 14 "Предыдущий найденный";
    SelectAll "act_select_all" 18 "Выбрать все найденные";
    Teleport "act_teleport" 18 "Перелететь сюда";
    Color "act_color" 14 "Цвет света";
    Skin "act_skin" 14 "Окраска модели";
    Fix "act_fix" 14 "Исправить одним нажатием";
    Checkpoint "act_checkpoint" 18 "Сохранить вариант карты";
    Palette "view_palette" 18 "Найти команду ({key:view.palette})";
    Stats "view_stats" 18 "Статистика карты";
    Problems "view_problems" 18 "Проблемы на карте";
    History "view_history" 18 "История шагов и варианты";
    Bookmark "view_bookmark" 18 "Закладки камеры";
    Tour "view_tour" 18 "Знакомство с редактором";
    View2dTop "view_2d_top" 18 "2D-вид сверху";
    View2dFront "view_2d_front" 18 "2D-вид спереди";
    View2dSide "view_2d_side" 18 "2D-вид сбоку";
    GridSmaller "ui_grid_smaller" 14 "Сетка мельче";
    GridBigger "ui_grid_bigger" 14 "Сетка крупнее";
    Snap "ui_snap" 14 "Привязка к сетке";
    ViewGrid "view_grid" 18 "Сетка на земле: размер карты в метрах";
    ViewMarkers "view_markers" 18 "Значки сущностей над видом";
    CatalogBig "view_catalog_big" 18 "Каталог крупно, на месте 3D-вида";
    Kit "ui_kit" 14 "Мой набор моделей";
    // problem markers over the 3D view and in the list
    WarnFloating "warn_floating" 16 "Висит над землёй";
    WarnSunk "warn_sunk" 16 "Утонула в земле";
    WarnTwin "warn_twin" 16 "Двойник на том же месте";
    WarnBanned "warn_banned" 16 "Запрещённая модель";
    WarnNotStatic "warn_not_static" 16 "Статичная без $staticprop";
    WarnOutside "warn_outside" 16 "Далеко за краем карты";
    // brushes (stage 6)
    Brush "ent_brush" 40 "Блок: кусок постройки или стены (заголовок карточки)";
    Structure "act_structure" 18 "Вся постройка (двойное нажатие)";
    ReachMore "act_reach_more" 14 "Охват постройки больше ( ] )";
    ReachLess "act_reach_less" 14 "Охват постройки меньше ( [ )";
    Split "act_split" 18 "Отделить отсюда";
    TakeAlong "act_take_along" 14 "Вместе с вещами внутри";
    TurnLeft "act_turn_left" 18 "Повернуть на 90° влево";
    TurnRight "act_turn_right" 18 "Повернуть на 90° вправо";
    NameStructure "act_name_structure" 14 "Запомнить постройку под именем";
    ApplyHere "act_apply_here" 14 "Применить правку всё равно сюда";
    Forget "act_forget" 14 "Забыть правку";
    WarnStale "warn_stale" 16 "Правка блока не нашла свой блок";
    WarnHeight "warn_height" 16 "Постройка висит или утоплена";
    WarnGap "warn_gap" 16 "Щель у пола или потолка: свет пройдёт";
    CloseGap "act_close_gap" 14 "Прижать плиту к стене: щель закроется";
    // a thing's own history (the card)
    ObjHist "act_objhist" 14 "История вещи: что с ней делали";
    HistShow "act_hist_show" 14 "Показать, какой вещь была после записи";
    HistBack "act_hist_back" 14 "Вернуть вещь к виду после записи";
    // faces and materials (stage 6b)
    ToolFaces "tool_faces" 22 "Грани и материал";
    ToolVertex "tool_vertex" 22 "Вершины и рёбра блока";
    ToolClip "tool_clip" 22 "Разрезать блок";
    Eyedrop "act_eyedrop" 14 "Пипетка: взять вид грани";
    Fit "act_fit" 14 "Текстура по размеру грани";
    AlignWorld "act_align_world" 14 "Текстура по осям мира";
    AlignFace "act_align_face" 14 "Текстура в плоскости грани";
    // building (walls, rooms, floors)
    ToolBuild "tool_build" 22 "Строить: стены и комнаты";
    BuildWall "build_wall" 18 "Стена";
    BuildRoom "build_room" 18 "Комната";
    BuildHouse "build_house" 18 "Готовый дом: размер и комнаты на выбор";
    BuildFloor "build_floor" 18 "Пол";
    BuildCeiling "build_ceiling" 18 "Потолок";
    BuildOpening "build_opening" 18 "Проём, дверь, окно";
    ToolCut "tool_cut" 18 "Проём / вырез: дверь, окно, отверстие или своя форма";
    ModelCut "act_model_cut" 18 "Проём под модель: дверь или окно, вдвинутые в стену";
    BuildRoof "build_roof" 18 "Крыша";
    BuildStairs "build_stairs" 18 "Лестница";
    BuildFence "build_fence" 18 "Ограда";
    BuildFound "build_found" 18 "Фундамент";
    LevelUp "build_level_up" 14 "Этаж выше";
    LevelDown "build_level_down" 14 "Этаж ниже";
    Unplinth "act_unplinth" 14 "Отвязать цоколь от стены";
    RoofWindow "act_roof_window" 16 "Окно в скате крыши";
    RoofHatch "act_roof_hatch" 16 "Люк в скате крыши";
    Dormer "act_dormer" 16 "Слуховое окно на скате";
    LadderHatch "act_ladder_hatch" 16 "Люк в потолке с лестницей";
    // cutting a block to a shape
    ShapeCut "act_shape_cut" 18 "Вырезать форму: дыра насквозь или только форма";
    ShapeCircle "shape_circle" 16 "Форма: круг";
    ShapeRect "shape_rect" 16 "Форма: прямоугольник";
    ShapeArch "shape_arch" 16 "Форма: арка";
    ShapePolygon "shape_polygon" 16 "Форма: многоугольник";
    ShapePoints "shape_points" 16 "Форма: по точкам";
    Hole "act_hole" 18 "Отверстие в блоке: круглое, квадратное или арка, насквозь или на глубину";
    Join "act_join" 18 "Состыковать: последний выбранный блок обрезается по другому и встаёт к нему встык";
    Reach "act_reach" 18 "Дотянуть: блок вытягивается гранью до другого и встаёт к нему встык";
    EdgeStrip "act_edge_strip" 18 "Полоса вдоль края: тротуар, ограждение, обочина по краю блока или дороги";
    ToolBevel "tool_bevel" 22 "Срезать угол блока: ровно или скруглить";
    BlockOutline "act_block_outline" 18 "Блок по точкам: углы контура, их можно тянуть";
    BlockPipe "act_block_pipe" 18 "Труба: полый круглый блок из ровных кусков";
    BlockDome "act_block_dome" 18 "Купол: половина шара из ровных кусков";
    BlockFigure "act_block_figure" 18 "Фигуры: блок сразу нужной формы — звезда, арка, пирамида, шар";
    BlockText "act_block_text" 18 "Надпись: буквы из блоков — выпуклые, вырезанные или стоящие сами";
    // files, projects and the program
    FileOpen "file_open" 18 "Открыть карту";
    FileSaveAs "file_save_as" 18 "Сохранить как";
    FileVersion "file_version" 18 "Сохранить версию (имя_v012.vmf)";
    FileClose "file_close" 18 "Закрыть карту";
    FileBackups "file_backups" 18 "Резервные копии и автокопии";
    FileExport "file_export" 18 "Выбранное — в отдельный VMF";
    FileImport "file_import" 18 "Вставить карту VMF группой";
    TabNew "tab_new" 16 "Открыть ещё одну карту во вкладке";
    TabClose "tab_close" 14 "Закрыть вкладку";
    TabUnsaved "tab_unsaved" 10 "Во вкладке есть несохранённые правки";
    TabNext "tab_next" 18 "Следующая вкладка ({key:file.tab_next})";
    TabPrev "tab_prev" 18 "Предыдущая вкладка ({key:file.tab_prev})";
    MapSmall "map_small" 40 "Новая карта: малая — деревня или поляна";
    MapMedium "map_medium" 40 "Новая карта: средняя — несколько мест и дороги";
    MapLarge "map_large" 40 "Новая карта: большая — целый край";
    MapCustom "map_custom" 40 "Новая карта: свой размер — ширина и длина";
    Project "app_project" 18 "Проект: игра, контент, инструменты";
    About "app_about" 18 "О программе";
    LicenseCheck "act_license_check" 18 "Проверить и войти";
    LicenseChange "act_license_change" 18 "Заменить на другой";
    AppExit "app_exit" 18 "Выйти из программы";
    Folder "ui_folder" 14 "Папка";
    Game "ui_game" 14 "Игра, найденная в Steam";
    Up "ui_up" 14 "Выше в списке";
    Down "ui_down" 14 "Ниже в списке";
    Locked "ui_locked" 14 "Нельзя выбрать или изменить";
    // optimisation
    OptHidden "opt_hidden" 24 "Невидимые грани закрасить «пустотой»";
    OptOverlap "opt_overlap" 24 "Блоки друг в друге: обрезать спрятанное, убрать лишнее";
    OptDetail "opt_detail" 24 "Мелкие блоки в стенах сделать деталью";
    OptPortal "opt_portal" 24 "Портал в двери: за закрытой дверью не рисовать";
    OptFade "opt_fade" 24 "Дальность: мелкие вещи пропадают вдали";
    OptCordon "opt_cordon" 24 "Области сборки: собрать только часть карты";
    OptAreaAdd "opt_area_add" 16 "Добавить область сборки: протянуть по земле";
    OptAreaShow "opt_area_show" 16 "Показать область сборки в 3D-виде";
    OptAreaRemove "opt_area_remove" 16 "Убрать область сборки (карта остаётся)";
    OptAreaAll "opt_area_all" 16 "Собирать всю карту, а не только области";
    BuildNav "act_build_nav" 16 "Собрать навигацию: пути для ботов и NPC вместе с картой";
    BuildDraft "build_draft" 16 "Черновик: быстрая сборка, только посмотреть";
    BuildArea "build_area" 16 "Область: собрать часть карты вокруг камеры или выбранного";
    BuildFull "build_full" 16 "Полная сборка: настоящий свет и тени, можно отдавать";
    BuildAfter "build_after" 16 "После сборки: карта в игру";
    KeysNow "ui_keys_now" 14 "Клавиши сейчас: что работает у этого инструмента";
    // terrain and water
    KindTerrain "kind_terrain" 14 "Рельеф: земля карты";
    KindWater "kind_water" 14 "Вода";
    WaterPoints "tool_water_points" 22 "Вода по точкам";
    FlatPoints "tool_flat_points" 22 "Ровная площадка по точкам";
    FencePoints "tool_fence_points" 22 "Ограда по точкам";
    RoadPoints "tool_road_points" 22 "Дорога по точкам";
    KindBlock "kind_block" 14 "Часть постройки или стены";
    ViewTerrain "view_terrain" 18 "Показать рельеф и его участки";
    ToolTerrain "tool_terrain" 22 "Рельеф: кисть для земли";
    TerrainPaint "terrain_paint" 22 "Красить землю: второй слой текстуры кистью";
    // mechanisms
    MechLever "mech_lever" 14 "Рычаг: включили — выключили";
    MechSwap "mech_swap" 14 "Сменяемое: видно или спрятано по кнопке";
    MechRestore "mech_restore" 14 "Ломается и восстанавливается";
    MechZoneHurt "mech_zone_hurt" 14 "Зона наносит урон";
    MechZonePush "mech_zone_push" 14 "Зона выталкивает";
    MechZoneCarry "mech_zone_carry" 14 "Зона переносит в другое место";
    MechDouble "mech_double" 14 "Двустворчатая дверь: створки открываются вместе";
    MechCount "mech_count" 14 "По счёту: срабатывает после нескольких нажатий";
    MechSpin "mech_spin" 14 "Крутится всё время или по сигналу";
    MechTurn "mech_turn" 14 "Поворачивается на угол и останавливается";
    // each function its own picture (see `one_icon_one_function`)
    Foliage "tool_foliage" 22 "Растения: кисть рисует деревья, кусты и траву";
    Ladder "tool_ladder" 22 "Приставная лестница: лезть вверх по стене";
    BuildRamp "build_ramp" 18 "Клин: пандус, откос";
    BuildTower "build_tower" 18 "Башня";
    BuildArch "build_arch" 18 "Арка на двух опорах";
    Cutout "tool_cutout" 22 "Проём в стене своей формы: прямоугольник, арка, круг, овал";
    BuildEdit "build_edit" 18 "Править постройку: маркеры и значения";
    Props "act_props" 18 "Свойства выбранного";
    ToolDecal "tool_decal" 22 "Наклейка: картинка на стену, пол или землю";
    TerrainNew "terrain_new" 22 "Новый рельеф: прямоугольник земли";
    TerrainImage "terrain_image" 22 "Рельеф из картинки высот";
    Hollow "act_hollow" 18 "Сделать блок полым";
    Merge "act_merge" 18 "Слить блоки в один";
    Subtract "act_subtract" 18 "Вычесть блок из остальных";
    Tie "act_tie" 18 "Блоки в сущность (func_detail)";
    Heavy "view_heavy" 18 "Что тяжёлое: что нагружает карту";
    Limits "view_limits" 18 "Лимиты карты";
    Daylight "view_daylight" 18 "Править при ровном свете";
    World "view_world" 18 "Мир: луна, туман и небо";
    GroundDelete "act_ground_delete" 18 "Удалить всю землю";
    WarnNoModel "warn_no_model" 16 "Нет файла модели";
    WarnNoSpawn "warn_no_spawn" 16 "На карте нет точки появления";
    WarnSpawnStuck "warn_spawn_stuck" 16 "Точка появления в земле или в блоке";
    WarnBrokenLink "warn_broken_link" 16 "Действие ни к чему не ведёт";
    WarnTiltedHinge "warn_tilted_hinge" 16 "Петли двери стоят наискось";
    WarnPortal "warn_portal" 16 "Портал в двери не работает";
    WarnLostDecal "warn_lost_decal" 16 "Наклейке не на чем держаться";
}

impl Icon {
    pub fn from_id(id: &str) -> Option<Icon> {
        Icon::ALL.iter().copied().find(|i| i.id() == id)
    }
}

/// Textures loaded from `assets/icons`, by id.
#[derive(Default)]
pub struct IconSet {
    pub tex: HashMap<&'static str, egui::TextureHandle>,
    pub dir: Option<PathBuf>,
    pub errors: Vec<String>,
    /// Screen pixels per point the drawings were rasterized for.
    pub ppp: f32,
    svg: HashMap<&'static str, std::sync::Arc<resvg::usvg::Tree>>,
    /// The drawings rasterized at the exact pixel size they are shown at, by (id, side).
    sized: std::sync::Mutex<HashMap<(&'static str, u32), egui::TextureHandle>>,
}

/// Up to this side (screen pixels) a drawing gets its own raster; larger ones use the 64-px one.
/// The GPU samples textures without mip levels: a 64-px raster shrunk to 16–24 px drops whole texels and the
/// lines come out ragged.
const SIZED_MAX: u32 = 56;

impl IconSet {
    /// Rasterized for another scale than the interface is drawn at now: load them again, or they blur.
    pub fn stale(&self, ctx: &egui::Context) -> bool {
        (self.ppp - ctx.pixels_per_point()).abs() > 0.01
    }

    fn sized(&self, ctx: &egui::Context, id: &'static str, side: u32) -> Option<egui::TextureId> {
        let tree = self.svg.get(id)?;
        let mut cache = self.sized.lock().ok()?;
        if let Some(t) = cache.get(&(id, side)) {
            return Some(t.id());
        }
        let img = render_svg(tree, side).ok()?;
        let t = ctx.load_texture(format!("icon_{id}_{side}"), img, egui::TextureOptions::LINEAR);
        let tid = t.id();
        cache.insert((id, side), t);
        Some(tid)
    }
}

/// Where `assets/icons` is: WF_ICONS, beside the program or any folder above it (cargo's target folder sits
/// two levels under the project), then the source tree the program was built from.
pub fn icon_dir() -> Option<PathBuf> {
    let mut c = Vec::new();
    if let Some(d) = std::env::var_os("WF_ICONS") {
        c.push(PathBuf::from(d));
    }
    if let Some(exe) = std::env::current_exe().ok().and_then(|p| p.canonicalize().ok().or(Some(p))) {
        for d in exe.ancestors().skip(1).take(6) {
            c.push(d.join("assets/icons"));
        }
    }
    if !crate::app::version::published() {
        c.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/icons"));
    }
    // a folder with the README is the full set; a bare folder only when nothing better is found
    c.iter().find(|d| d.join("README").is_file()).or_else(|| c.iter().find(|d| d.is_dir())).cloned()
}

/// Side of an icon's raster at 100 %; a larger interface gets as many more pixels.
const RASTER: u32 = 64;

fn raster_for(ppp: f32) -> u32 {
    ((RASTER as f32 * ppp.max(1.0)).round() as u32).min(RASTER * 4)
}

fn parse_svg(bytes: &[u8]) -> Result<resvg::usvg::Tree, String> {
    resvg::usvg::Tree::from_data(bytes, &resvg::usvg::Options::default()).map_err(|e| e.to_string())
}

fn load_svg(bytes: &[u8], side: u32) -> Result<egui::ColorImage, String> {
    render_svg(&parse_svg(bytes)?, side)
}

fn render_svg(tree: &resvg::usvg::Tree, side: u32) -> Result<egui::ColorImage, String> {
    let size = tree.size();
    let mut pm = resvg::tiny_skia::Pixmap::new(side, side).ok_or("pixmap")?;
    let s = (side as f32 / size.width()).min(side as f32 / size.height());
    resvg::render(tree, resvg::tiny_skia::Transform::from_scale(s, s), &mut pm.as_mut());
    Ok(egui::ColorImage::from_rgba_premultiplied([side as usize, side as usize], pm.data()))
}

pub(crate) fn load_png(bytes: &[u8]) -> Result<egui::ColorImage, String> {
    use bevy::asset::RenderAssetUsages;
    use bevy::image::{CompressedImageFormats, Image, ImageSampler, ImageType};
    let img = Image::from_buffer(bytes, ImageType::Extension("png"), CompressedImageFormats::NONE, true, ImageSampler::Default, RenderAssetUsages::all())
        .map_err(|e| e.to_string())?;
    let dynimg = img.try_into_dynamic().map_err(|e| e.to_string())?;
    let rgba = dynimg.to_rgba8();
    Ok(egui::ColorImage::from_rgba_unmultiplied([rgba.width() as usize, rgba.height() as usize], rgba.as_raw()))
}

pub fn load(ctx: &egui::Context) -> IconSet {
    let mut set = IconSet { dir: icon_dir(), ppp: ctx.pixels_per_point(), ..Default::default() };
    let side = raster_for(set.ppp);
    let dir = set.dir.clone();
    let mut built_in = 0;
    for icon in Icon::ALL {
        let id = icon.id();
        let svg = dir.as_ref().map(|d| d.join(format!("{id}.svg"))).filter(|p| p.is_file());
        let png = dir.as_ref().map(|d| d.join(format!("{id}.png"))).filter(|p| p.is_file());
        let mut from_svg = |b: &[u8]| {
            parse_svg(b).and_then(|t| {
                let img = render_svg(&t, side)?;
                set.svg.insert(id, std::sync::Arc::new(t));
                Ok(img)
            })
        };
        let r = if let Some(svg) = svg {
            std::fs::read(&svg).map_err(|e| e.to_string()).and_then(|b| from_svg(&b)).map_err(|e| format!("{}: {e}", svg.display()))
        } else if let Some(png) = png {
            std::fs::read(&png).map_err(|e| e.to_string()).and_then(|b| load_png(&b)).map_err(|e| format!("{}: {e}", png.display()))
        } else if let Some((_, b)) = EMBEDDED.iter().find(|(e, _)| *e == id) {
            built_in += 1;
            from_svg(b).map_err(|e| format!("{id}.svg (в программе): {e}"))
        } else {
            continue;
        };
        match r {
            Ok(img) => {
                let t = ctx.load_texture(format!("icon_{id}"), img, egui::TextureOptions::LINEAR);
                set.tex.insert(id, t);
            }
            Err(e) => {
                crate::wlog!("значок не прочитан: {e}");
                set.errors.push(e);
            }
        }
    }
    if !set.tex.is_empty() {
        let from = dir.map_or_else(|| "программы".to_string(), |d| d.display().to_string());
        crate::wlog!("значки из {from}: {}, из них встроенных {built_in}", set.tex.len());
    }
    set
}

/// The drawings of `assets/icons` built into the program: a copy of the exe without its folder (a test rig, a
/// shortcut target moved elsewhere) still draws every icon instead of blank buttons. A file in the folder wins.
static EMBEDDED: &[(&str, &[u8])] = include!(concat!(env!("OUT_DIR"), "/icons_embedded.rs"));

/// Icons of the tool strip, its groups and the top bar that would be drawn without a picture: blank buttons or
/// two letters of their meaning. Reported on the control port for the checks.
pub fn missing_art(set: &IconSet) -> Vec<&'static str> {
    use crate::ui::toolgroups::{Group, TOOLS};
    let mut v: Vec<Icon> = TOOLS.iter().map(|t| t.icon).chain(Group::ALL.into_iter().map(|g| g.icon())).collect();
    v.push(Icon::Snap);
    v.sort_by_key(|i| i.id());
    v.dedup();
    v.into_iter().filter(|i| !has_art(*i, set)).map(|i| i.id()).collect()
}

/// Draws the icon; false when there is neither a file nor a line drawing for it.
pub fn paint(p: &egui::Painter, r: egui::Rect, icon: Icon, c: egui::Color32, set: &IconSet) -> bool {
    let uv = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
    let k = p.ctx().pixels_per_point();
    let side = (r.width().min(r.height()) * k).round() as u32;
    if (8..=SIZED_MAX).contains(&side) {
        if let Some(t) = set.sized(p.ctx(), icon.id(), side) {
            // whole screen pixels: a raster of the exact size drawn half a pixel off blurs like a shrunk one
            let min = (r.center().to_vec2() * k - egui::vec2(side as f32, side as f32) / 2.0).round() / k;
            p.image(t, egui::Rect::from_min_size(min.to_pos2(), egui::vec2(side as f32, side as f32) / k), uv, c);
            return true;
        }
    }
    if let Some(t) = set.tex.get(icon.id()) {
        p.image(t.id(), r, uv, c);
        return true;
    }
    paint_vector(p, r, icon, c)
}

pub fn has_art(icon: Icon, set: &IconSet) -> bool {
    thread_local! {
        // a throwaway painter: paint_vector reports whether it has a drawing for the icon
        static DRY: egui::Painter = egui::Painter::new(egui::Context::default(), egui::LayerId::background(), egui::Rect::NOTHING);
    }
    set.tex.contains_key(icon.id()) || DRY.with(|p| paint_vector(p, egui::Rect::NOTHING, icon, egui::Color32::WHITE))
}

/// Placeholder line drawings.
pub fn paint_vector(p: &egui::Painter, r: egui::Rect, icon: Icon, c: egui::Color32) -> bool {
    let w = (r.width() / 11.0).clamp(1.2, 2.4);
    let s = egui::Stroke::new(w, c);
    let ctr = r.center();
    let u = r.width().min(r.height()) / 2.0 * 0.82;
    let pt = |x: f32, y: f32| egui::pos2(ctr.x + x * u, ctr.y + y * u);
    let arrow = |a: egui::Pos2, b: egui::Pos2| {
        p.line_segment([a, b], s);
        let d = (b - a).normalized();
        let n = egui::vec2(-d.y, d.x);
        p.line_segment([b, b - d * u * 0.35 + n * u * 0.25], s);
        p.line_segment([b, b - d * u * 0.35 - n * u * 0.25], s);
    };
    let rect = |a: (f32, f32), b: (f32, f32)| {
        p.rect_stroke(egui::Rect::from_min_max(pt(a.0, a.1), pt(b.0, b.1)), 1.0, s, egui::StrokeKind::Middle);
    };
    let arc = |cx: f32, cy: f32, rad: f32, a0: f32, a1: f32| -> Vec<egui::Pos2> {
        let n = 20;
        (0..=n).map(|k| {
            let t = a0 + (a1 - a0) * k as f32 / n as f32;
            pt(cx + rad * t.cos(), cy + rad * t.sin())
        }).collect()
    };
    let head = |pts: &[egui::Pos2]| {
        let end = pts[pts.len() - 1];
        let prev = pts[pts.len() - 3];
        let d = (end - prev).normalized();
        let nn = egui::vec2(-d.y, d.x);
        p.line_segment([end, end - d * u * 0.35 + nn * u * 0.3], s);
        p.line_segment([end, end - d * u * 0.35 - nn * u * 0.3], s);
    };
    let eye = |slash: bool| {
        p.add(egui::Shape::line(arc(0.0, 0.9, 1.25, -2.4, -0.74), s));
        p.add(egui::Shape::line(arc(0.0, -0.9, 1.25, 0.74, 2.4), s));
        p.circle_stroke(ctr, u * 0.28, s);
        if slash {
            p.line_segment([pt(-0.8, 0.8), pt(0.8, -0.8)], s);
        }
    };
    use std::f32::consts::PI;
    match icon {
        Icon::Select => {
            let pts = vec![pt(-0.5, -0.8), pt(-0.5, 0.6), pt(-0.1, 0.25), pt(0.2, 0.85), pt(0.4, 0.75), pt(0.1, 0.15), pt(0.6, 0.1)];
            p.add(egui::Shape::closed_line(pts, s));
        }
        Icon::Move => {
            arrow(ctr, pt(0.9, 0.0));
            arrow(ctr, pt(-0.9, 0.0));
            arrow(ctr, pt(0.0, 0.9));
            arrow(ctr, pt(0.0, -0.9));
        }
        Icon::Rotate | Icon::Reset => {
            let pts = arc(0.0, 0.0, 0.7, 0.4, 5.6);
            p.add(egui::Shape::line(pts.clone(), s));
            head(&pts);
        }
        Icon::Undo => {
            let pts = arc(0.1, 0.15, 0.6, -0.2, -PI - 0.3);
            p.add(egui::Shape::line(pts.clone(), s));
            head(&pts);
        }
        Icon::Redo => {
            let pts = arc(-0.1, 0.15, 0.6, -PI + 0.2, 0.3);
            p.add(egui::Shape::line(pts.clone(), s));
            head(&pts);
        }
        Icon::Place => {
            rect((-0.7, -0.2), (0.3, 0.8));
            p.line_segment([pt(0.55, -0.9), pt(0.55, -0.2)], s);
            p.line_segment([pt(0.2, -0.55), pt(0.9, -0.55)], s);
        }
        Icon::Light | Icon::EntLight => {
            p.circle_stroke(pt(0.0, -0.15), u * 0.45, s);
            p.line_segment([pt(-0.2, 0.45), pt(0.2, 0.45)], s);
            p.line_segment([pt(-0.15, 0.7), pt(0.15, 0.7)], s);
        }
        Icon::EntSpot => {
            p.add(egui::Shape::closed_line(vec![pt(-0.25, -0.8), pt(0.25, -0.8), pt(0.7, 0.6), pt(-0.7, 0.6)], s));
            p.line_segment([pt(-0.4, 0.85), pt(0.4, 0.85)], s);
        }
        Icon::EntSun => {
            p.circle_stroke(ctr, u * 0.35, s);
            for k in 0..8 {
                let t = k as f32 / 8.0 * 2.0 * PI;
                p.line_segment([pt(0.55 * t.cos(), 0.55 * t.sin()), pt(0.85 * t.cos(), 0.85 * t.sin())], s);
            }
        }
        Icon::EntFire => {
            let pts = vec![pt(0.0, -0.9), pt(0.45, -0.1), pt(0.55, 0.35), pt(0.3, 0.8), pt(-0.3, 0.8), pt(-0.55, 0.35), pt(-0.3, -0.2), pt(-0.1, 0.1)];
            p.add(egui::Shape::closed_line(pts, s));
        }
        Icon::EntSound | Icon::EntSoundscape => {
            p.add(egui::Shape::closed_line(vec![pt(-0.8, -0.25), pt(-0.45, -0.25), pt(0.0, -0.7), pt(0.0, 0.7), pt(-0.45, 0.25), pt(-0.8, 0.25)], s));
            for k in [0.35f32, 0.65] {
                p.add(egui::Shape::line(arc(0.1, 0.0, k, -0.9, 0.9), s));
            }
            if icon == Icon::EntSoundscape {
                p.line_segment([pt(-0.9, 0.85), pt(0.9, 0.85)], s);
            }
        }
        Icon::EntSprite => {
            p.add(egui::Shape::closed_line(vec![pt(0.0, -0.9), pt(0.2, -0.2), pt(0.9, 0.0), pt(0.2, 0.2), pt(0.0, 0.9), pt(-0.2, 0.2), pt(-0.9, 0.0), pt(-0.2, -0.2)], s));
        }
        Icon::EntSpawn | Icon::Figure => {
            p.circle_stroke(pt(0.0, -0.65), u * 0.22, s);
            p.line_segment([pt(0.0, -0.42), pt(0.0, 0.3)], s);
            p.line_segment([pt(-0.5, -0.15), pt(0.5, -0.15)], s);
            p.line_segment([pt(0.0, 0.3), pt(-0.35, 0.9)], s);
            p.line_segment([pt(0.0, 0.3), pt(0.35, 0.9)], s);
        }
        Icon::EntRope => {
            p.circle_filled(pt(-0.8, -0.5), u * 0.12, c);
            p.circle_filled(pt(0.8, -0.5), u * 0.12, c);
            p.add(egui::Shape::line(arc(0.0, -1.4, 1.35, 0.95, PI - 0.95), s));
        }
        Icon::EntFog => {
            for y in [-0.45f32, 0.0, 0.45] {
                let pts: Vec<egui::Pos2> = (0..=16).map(|k| {
                    let x = -0.85 + 1.7 * k as f32 / 16.0;
                    pt(x, y + 0.12 * (x * 6.0).sin())
                }).collect();
                p.add(egui::Shape::line(pts, s));
            }
        }
        Icon::EntSkyCamera => {
            rect((-0.8, -0.4), (0.4, 0.5));
            p.add(egui::Shape::closed_line(vec![pt(0.4, -0.1), pt(0.85, -0.35), pt(0.85, 0.45), pt(0.4, 0.2)], s));
            p.circle_stroke(pt(-0.45, -0.7), u * 0.2, s);
            p.circle_stroke(pt(0.05, -0.7), u * 0.2, s);
        }
        Icon::EntParticles => {
            for (x, y, r) in [(-0.4, 0.4, 0.3), (0.3, 0.2, 0.25), (-0.1, -0.3, 0.22), (0.45, -0.5, 0.15), (-0.55, -0.6, 0.1)] {
                p.circle_stroke(pt(x, y), u * r, s);
            }
        }
        Icon::EntSmoke => {
            for (x, y, r) in [(0.0, 0.55, 0.28), (0.15, 0.0, 0.24), (-0.1, -0.45, 0.2), (0.2, -0.8, 0.12)] {
                p.circle_stroke(pt(x, y), u * r, s);
            }
            p.line_segment([pt(-0.5, 0.9), pt(0.5, 0.9)], s);
        }
        Icon::EntSteam => {
            p.line_segment([pt(-0.8, 0.8), pt(-0.8, -0.1)], s);
            for y in [-0.6f32, 0.0, 0.6] {
                let pts: Vec<egui::Pos2> = (0..=10).map(|k| {
                    let x = -0.6 + 1.5 * k as f32 / 10.0;
                    pt(x, y * 0.6 - 0.1 + 0.1 * (x * 7.0).sin())
                }).collect();
                p.add(egui::Shape::line(pts, s));
            }
        }
        Icon::EntSpark => {
            p.add(egui::Shape::line(vec![pt(-0.1, -0.9), pt(-0.35, 0.0), pt(0.1, 0.0), pt(-0.15, 0.9)], s));
            for (a, b) in [((0.35, -0.5), (0.8, -0.75)), ((0.4, 0.0), (0.9, 0.0)), ((0.35, 0.5), (0.8, 0.75))] {
                p.line_segment([pt(a.0, a.1), pt(b.0, b.1)], s);
            }
        }
        Icon::EntCubemap => {
            p.circle_stroke(ctr, u * 0.8, s);
            p.add(egui::Shape::line(arc(0.0, 0.0, 0.8, 0.15, PI - 0.15).into_iter().map(|q| egui::pos2(q.x, ctr.y + (q.y - ctr.y) * 0.35)).collect(), s));
            p.circle_filled(pt(-0.3, -0.35), u * 0.14, c);
        }
        Icon::EntGeneric => {
            p.add(egui::Shape::closed_line(vec![pt(0.0, -0.8), pt(0.8, 0.0), pt(0.0, 0.8), pt(-0.8, 0.0)], s));
            p.circle_filled(ctr, u * 0.15, c);
        }
        Icon::EntProp => {
            p.add(egui::Shape::closed_line(vec![pt(0.0, -0.85), pt(0.75, -0.45), pt(0.75, 0.45), pt(0.0, 0.85), pt(-0.75, 0.45), pt(-0.75, -0.45)], s));
            p.line_segment([pt(-0.75, -0.45), pt(0.0, -0.05)], s);
            p.line_segment([pt(0.75, -0.45), pt(0.0, -0.05)], s);
            p.line_segment([pt(0.0, -0.05), pt(0.0, 0.85)], s);
        }
        Icon::Ground => {
            arrow(pt(0.0, -0.9), pt(0.0, 0.4));
            p.line_segment([pt(-0.9, 0.75), pt(0.9, 0.75)], s);
        }
        Icon::Align => {
            p.line_segment([pt(-0.9, 0.8), pt(0.9, 0.1)], s);
            let a = (-0.7f32).atan2(1.8);
            let (sn, cs) = a.sin_cos();
            let q = |x: f32, y: f32| pt(-0.1 + x * cs - y * sn, 0.35 + x * sn + y * cs);
            p.add(egui::Shape::closed_line(vec![q(-0.4, -0.05), q(0.4, -0.05), q(0.4, -0.85), q(-0.4, -0.85)], s));
        }
        Icon::Mirror => {
            p.line_segment([pt(0.0, -0.95), pt(0.0, 0.95)], egui::Stroke::new(s.width * 0.6, c));
            p.add(egui::Shape::closed_line(vec![pt(-0.2, -0.6), pt(-0.9, 0.6), pt(-0.2, 0.6)], s));
            p.add(egui::Shape::closed_line(vec![pt(0.2, -0.6), pt(0.9, 0.6), pt(0.2, 0.6)], s));
        }
        Icon::LineUp => {
            p.line_segment([pt(-0.85, -0.95), pt(-0.85, 0.95)], s);
            rect((-0.6, -0.7), (0.7, -0.2));
            rect((-0.6, 0.2), (0.2, 0.7));
        }
        Icon::Spread => {
            for x in [-0.75f32, 0.0, 0.75] {
                rect((x - 0.2, -0.5), (x + 0.2, 0.5));
            }
            p.line_segment([pt(-0.9, 0.85), pt(0.9, 0.85)], s);
        }
        Icon::Focus => {
            p.circle_stroke(ctr, u * 0.5, s);
            for (a, b) in [((0.0, -0.95), (0.0, -0.6)), ((0.0, 0.6), (0.0, 0.95)), ((-0.95, 0.0), (-0.6, 0.0)), ((0.6, 0.0), (0.95, 0.0))] {
                p.line_segment([pt(a.0, a.1), pt(b.0, b.1)], s);
            }
            p.circle_filled(ctr, u * 0.12, c);
        }
        Icon::Hide => eye(true),
        Icon::Show | Icon::ViewMenu => eye(false),
        Icon::Copy => {
            rect((-0.8, -0.8), (0.3, 0.3));
            rect((-0.3, -0.3), (0.8, 0.8));
        }
        Icon::ClipCut => {
            rect((-0.6, -0.6), (0.6, 0.85));
            rect((-0.25, -0.85), (0.25, -0.5));
            p.circle_stroke(pt(-0.22, 0.5), u * 0.14, s);
            p.circle_stroke(pt(0.22, 0.5), u * 0.14, s);
            p.line_segment([pt(-0.12, 0.38), pt(0.25, -0.15)], s);
            p.line_segment([pt(0.12, 0.38), pt(-0.25, -0.15)], s);
        }
        Icon::ClipCopy | Icon::Paste => {
            rect((-0.6, -0.6), (0.6, 0.85));
            rect((-0.25, -0.85), (0.25, -0.5));
            if icon == Icon::Paste {
                p.line_segment([pt(-0.3, 0.0), pt(0.3, 0.0)], s);
                p.line_segment([pt(-0.3, 0.4), pt(0.3, 0.4)], s);
            } else {
                arrow(pt(0.0, 0.55), pt(0.0, -0.1));
            }
        }
        Icon::Delete | Icon::Close => {
            let k = if icon == Icon::Close { 0.5 } else { 0.6 };
            p.line_segment([pt(-k, -k), pt(k, k)], s);
            p.line_segment([pt(-k, k), pt(k, -k)], s);
        }
        Icon::Clear => {
            p.circle_stroke(ctr, u * 0.8, s);
            p.line_segment([pt(-0.35, -0.35), pt(0.35, 0.35)], s);
            p.line_segment([pt(-0.35, 0.35), pt(0.35, -0.35)], s);
        }
        Icon::Save => {
            p.rect_stroke(egui::Rect::from_min_max(pt(-0.75, -0.75), pt(0.75, 0.75)), 2.0, s, egui::StrokeKind::Middle);
            p.rect_stroke(egui::Rect::from_min_max(pt(-0.4, -0.75), pt(0.4, -0.25)), 0.0, s, egui::StrokeKind::Middle);
            p.rect_stroke(egui::Rect::from_min_max(pt(-0.45, 0.15), pt(0.45, 0.75)), 0.0, s, egui::StrokeKind::Middle);
        }
        Icon::Build | Icon::Play => {
            p.add(egui::Shape::closed_line(vec![pt(-0.45, -0.7), pt(0.7, 0.0), pt(-0.45, 0.7)], s));
        }
        Icon::Stop => rect((-0.55, -0.55), (0.55, 0.55)),
        Icon::Scatter => {
            for (x, y) in [(-0.6, -0.5), (0.1, -0.7), (0.6, -0.2), (-0.3, 0.1), (0.3, 0.45), (-0.65, 0.6), (0.7, 0.75)] {
                p.circle_filled(pt(x, y), u * 0.12, c);
            }
        }
        Icon::Erase => {
            p.add(egui::Shape::closed_line(vec![pt(-0.8, 0.3), pt(0.1, -0.6), pt(0.8, 0.1), pt(0.0, 0.9), pt(-0.4, 0.9)], s));
            p.line_segment([pt(-0.35, -0.15), pt(0.35, 0.55)], s);
        }
        Icon::Measure => {
            p.line_segment([pt(-0.85, 0.5), pt(0.85, -0.5)], s);
            for k in 0..5 {
                let t = -0.85 + 1.7 * k as f32 / 4.0;
                let y = -t * 0.5 / 0.85;
                p.line_segment([pt(t, y), pt(t + 0.12, y + 0.22)], s);
            }
        }
        Icon::Minimap => {
            p.add(egui::Shape::closed_line(vec![pt(-0.85, -0.6), pt(-0.3, -0.8), pt(0.3, -0.6), pt(0.85, -0.8), pt(0.85, 0.6), pt(0.3, 0.8), pt(-0.3, 0.6), pt(-0.85, 0.8)], s));
            p.line_segment([pt(-0.3, -0.8), pt(-0.3, 0.6)], s);
            p.line_segment([pt(0.3, -0.6), pt(0.3, 0.8)], s);
        }
        Icon::Rows | Icon::Legend => {
            for y in [-0.6f32, 0.0, 0.6] {
                if icon == Icon::Legend {
                    p.rect_stroke(egui::Rect::from_center_size(pt(-0.65, y), egui::vec2(u * 0.3, u * 0.3)), 1.0, s, egui::StrokeKind::Middle);
                } else {
                    p.circle_filled(pt(-0.7, y), u * 0.1, c);
                }
                p.line_segment([pt(-0.35, y), pt(0.85, y)], s);
            }
        }
        Icon::TilesLarge => {
            for (x, y) in [(-0.85, -0.85), (0.1, -0.85), (-0.85, 0.1), (0.1, 0.1)] {
                rect((x, y), (x + 0.75, y + 0.75));
            }
        }
        Icon::TilesSmall => {
            for i in 0..3 {
                for j in 0..3 {
                    let (x, y) = (-0.85 + i as f32 * 0.6, -0.85 + j as f32 * 0.6);
                    rect((x, y), (x + 0.45, y + 0.45));
                }
            }
        }
        Icon::Layers => {
            for y in [-0.45f32, 0.05, 0.55] {
                p.add(egui::Shape::closed_line(vec![pt(0.0, y - 0.35), pt(0.85, y), pt(0.0, y + 0.35), pt(-0.85, y)], s));
            }
        }
        Icon::Night => {
            p.add(egui::Shape::line(arc(0.0, 0.0, 0.75, 0.9, 5.4), s));
            p.add(egui::Shape::line(arc(0.3, -0.15, 0.55, 1.6, 4.7), s));
        }
        Icon::Sky => {
            p.add(egui::Shape::line(arc(-0.35, 0.15, 0.35, PI * 0.5, PI * 1.5), s));
            p.add(egui::Shape::line(arc(0.05, -0.1, 0.45, PI, PI * 2.0), s));
            p.add(egui::Shape::line(arc(0.5, 0.2, 0.3, -PI * 0.5, PI * 0.5), s));
            p.line_segment([pt(-0.35, 0.5), pt(0.5, 0.5)], s);
        }
        Icon::Group | Icon::Ungroup => {
            if icon == Icon::Group {
                p.rect_stroke(egui::Rect::from_min_max(pt(-0.9, -0.9), pt(0.9, 0.9)), 3.0, egui::Stroke::new(1.0, c), egui::StrokeKind::Middle);
                rect((-0.6, -0.6), (0.05, 0.05));
                rect((-0.05, -0.05), (0.6, 0.6));
            } else {
                rect((-0.85, -0.85), (-0.1, -0.1));
                rect((0.1, 0.1), (0.85, 0.85));
            }
        }
        Icon::RandomYaw => {
            let pts = arc(0.0, 0.0, 0.75, -2.6, 1.6);
            p.add(egui::Shape::line(pts.clone(), s));
            head(&pts);
            for (x, y) in [(-0.2, -0.2), (0.2, 0.2)] {
                p.circle_filled(pt(x, y), u * 0.11, c);
            }
        }
        Icon::RandomScale => {
            rect((-0.85, 0.05), (-0.15, 0.75));
            rect((0.0, -0.85), (0.85, 0.0));
            p.circle_filled(pt(0.45, 0.5), u * 0.11, c);
            p.circle_filled(pt(-0.5, -0.5), u * 0.11, c);
        }
        Icon::SameModel => {
            for x in [-0.45f32, 0.45] {
                p.add(egui::Shape::closed_line(vec![pt(x, -0.75), pt(x + 0.35, 0.4), pt(x - 0.35, 0.4)], s));
                p.line_segment([pt(x, 0.4), pt(x, 0.8)], s);
            }
        }
        Icon::InRadius => {
            p.circle_stroke(ctr, u * 0.85, s);
            p.circle_filled(ctr, u * 0.12, c);
            arrow(ctr, pt(0.6, -0.6));
        }
        Icon::Replace => {
            let a = arc(0.0, 0.0, 0.7, PI + 0.3, 2.0 * PI - 0.1);
            p.add(egui::Shape::line(a.clone(), s));
            head(&a);
            let b = arc(0.0, 0.0, 0.7, 0.3, PI - 0.1);
            p.add(egui::Shape::line(b.clone(), s));
            head(&b);
        }
        Icon::More => {
            for x in [-0.55f32, 0.0, 0.55] {
                p.circle_filled(pt(x, 0.0), u * 0.14, c);
            }
        }
        Icon::Favorite => {
            let pts: Vec<egui::Pos2> = (0..10).map(|k| {
                let t = -PI / 2.0 + k as f32 * PI / 5.0;
                let r = if k % 2 == 0 { 0.9 } else { 0.4 };
                pt(r * t.cos(), r * t.sin())
            }).collect();
            p.add(egui::Shape::closed_line(pts, s));
        }
        Icon::Rename => {
            p.add(egui::Shape::closed_line(vec![pt(0.45, -0.85), pt(0.85, -0.45), pt(-0.35, 0.75), pt(-0.8, 0.85), pt(-0.7, 0.4)], s));
        }
        Icon::Places => {
            p.add(egui::Shape::line(arc(0.0, -0.3, 0.45, PI * 0.85, PI * 2.15), s));
            p.line_segment([pt(-0.4, -0.1), pt(0.0, 0.85)], s);
            p.line_segment([pt(0.4, -0.1), pt(0.0, 0.85)], s);
            p.circle_filled(pt(0.0, -0.3), u * 0.13, c);
        }
        Icon::Settings => {
            p.circle_stroke(ctr, u * 0.3, s);
            for k in 0..8 {
                let t = k as f32 / 8.0 * 2.0 * PI;
                p.line_segment([pt(0.5 * t.cos(), 0.5 * t.sin()), pt(0.85 * t.cos(), 0.85 * t.sin())], egui::Stroke::new(w * 1.6, c));
            }
            p.circle_stroke(ctr, u * 0.6, s);
        }
        Icon::Help => {
            p.circle_stroke(ctr, u * 0.85, s);
            p.add(egui::Shape::line(arc(0.0, -0.25, 0.3, PI, PI * 2.4), s));
            p.line_segment([pt(0.09, 0.03), pt(0.0, 0.25)], s);
            p.circle_filled(pt(0.0, 0.55), u * 0.09, c);
        }
        Icon::SrcCatalog => {
            rect((-0.75, -0.85), (0.75, 0.85));
            p.line_segment([pt(-0.75, -0.3), pt(0.75, -0.3)], s);
            p.line_segment([pt(-0.75, 0.25), pt(0.75, 0.25)], s);
            p.line_segment([pt(0.0, -0.85), pt(0.0, 0.85)], s);
        }
        Icon::SrcMap => {
            p.add(egui::Shape::closed_line(vec![pt(-0.85, -0.6), pt(-0.3, -0.8), pt(0.3, -0.6), pt(0.85, -0.8), pt(0.85, 0.6), pt(0.3, 0.8), pt(-0.3, 0.6), pt(-0.85, 0.8)], s));
            p.circle_filled(pt(0.0, 0.0), u * 0.2, c);
        }
        Icon::Search => {
            p.circle_stroke(pt(-0.2, -0.2), u * 0.5, s);
            p.line_segment([pt(0.17, 0.17), pt(0.8, 0.8)], egui::Stroke::new(w * 1.4, c));
        }
        Icon::Filter => {
            p.add(egui::Shape::closed_line(vec![pt(-0.85, -0.75), pt(0.85, -0.75), pt(0.15, 0.1), pt(0.15, 0.8), pt(-0.15, 0.6), pt(-0.15, 0.1)], s));
        }
        Icon::Expand => {
            p.add(egui::Shape::line(vec![pt(-0.6, -0.25), pt(0.0, 0.35), pt(0.6, -0.25)], s));
        }
        Icon::Collapse => {
            p.add(egui::Shape::line(vec![pt(-0.25, -0.6), pt(0.35, 0.0), pt(-0.25, 0.6)], s));
        }
        Icon::Recent => {
            p.circle_stroke(ctr, u * 0.8, s);
            p.line_segment([ctr, pt(0.0, -0.5)], s);
            p.line_segment([ctr, pt(0.4, 0.2)], s);
        }
        Icon::Isolate => {
            p.circle_filled(ctr, u * 0.3, c);
            p.rect_stroke(egui::Rect::from_min_max(pt(-0.85, -0.85), pt(0.85, 0.85)), 1.0, egui::Stroke::new(1.0, c.gamma_multiply(0.5)), egui::StrokeKind::Middle);
        }
        Icon::Natural => {
            p.add(egui::Shape::closed_line(vec![pt(0.0, -0.85), pt(0.6, 0.2), pt(-0.6, 0.2)], s));
            p.line_segment([pt(0.0, 0.2), pt(0.0, 0.85)], s);
            p.line_segment([pt(-0.9, 0.85), pt(0.9, 0.6)], s);
        }
        Icon::Where => {
            p.circle_stroke(pt(-0.15, -0.15), u * 0.55, s);
            p.line_segment([pt(0.25, 0.25), pt(0.85, 0.85)], egui::Stroke::new(w * 1.4, c));
            p.circle_filled(pt(-0.15, -0.15), u * 0.15, c);
        }
        Icon::Next | Icon::Prev => {
            let k = if icon == Icon::Next { 1.0 } else { -1.0 };
            p.add(egui::Shape::line(vec![pt(-0.3 * k, -0.6), pt(0.3 * k, 0.0), pt(-0.3 * k, 0.6)], s));
        }
        Icon::SelectAll => {
            for (x, y) in [(-0.5, -0.5), (0.5, -0.5), (-0.5, 0.5), (0.5, 0.5)] {
                p.circle_filled(pt(x, y), u * 0.15, c);
            }
            p.rect_stroke(egui::Rect::from_min_max(pt(-0.9, -0.9), pt(0.9, 0.9)), 2.0, s, egui::StrokeKind::Middle);
        }
        Icon::Teleport => {
            arrow(pt(-0.8, 0.6), pt(0.5, -0.5));
            p.circle_stroke(pt(0.5, -0.5), u * 0.3, s);
        }
        Icon::Color => {
            p.circle_stroke(ctr, u * 0.8, s);
            p.circle_filled(pt(-0.3, -0.25), u * 0.15, c);
            p.circle_filled(pt(0.3, -0.25), u * 0.15, c);
            p.circle_filled(pt(0.0, 0.3), u * 0.15, c);
        }
        Icon::Skin => {
            rect((-0.75, -0.75), (0.75, 0.75));
            p.line_segment([pt(-0.75, 0.75), pt(0.75, -0.75)], s);
        }
        Icon::Fix => {
            p.add(egui::Shape::line(vec![pt(-0.7, 0.0), pt(-0.2, 0.55), pt(0.75, -0.6)], s));
        }
        Icon::Checkpoint | Icon::Bookmark => {
            p.add(egui::Shape::closed_line(vec![pt(-0.55, -0.85), pt(0.55, -0.85), pt(0.55, 0.85), pt(0.0, 0.4), pt(-0.55, 0.85)], s));
            if icon == Icon::Checkpoint {
                p.line_segment([pt(-0.25, -0.35), pt(0.25, -0.35)], s);
            }
        }
        Icon::Palette => {
            rect((-0.85, -0.55), (0.85, 0.55));
            p.line_segment([pt(-0.55, -0.15), pt(-0.25, 0.1)], s);
            p.line_segment([pt(-0.55, 0.3), pt(-0.25, 0.1)], s);
            p.line_segment([pt(0.0, 0.3), pt(0.5, 0.3)], s);
        }
        Icon::Stats => {
            for (x, h) in [(-0.6f32, 0.5f32), (-0.1, 1.1), (0.4, 0.8)] {
                rect((x - 0.18, 0.8 - h), (x + 0.18, 0.8));
            }
            p.line_segment([pt(-0.9, 0.8), pt(0.9, 0.8)], s);
        }
        Icon::Problems => {
            p.add(egui::Shape::closed_line(vec![pt(0.0, -0.85), pt(0.9, 0.75), pt(-0.9, 0.75)], s));
            p.line_segment([pt(0.0, -0.3), pt(0.0, 0.25)], s);
            p.circle_filled(pt(0.0, 0.5), u * 0.09, c);
        }
        Icon::History => {
            let pts = arc(0.0, 0.0, 0.75, -2.8, 2.6);
            p.add(egui::Shape::line(pts.clone(), s));
            head(&pts);
            p.line_segment([ctr, pt(0.0, -0.45)], s);
            p.line_segment([ctr, pt(0.35, 0.15)], s);
        }
        Icon::Tour => {
            p.add(egui::Shape::closed_line(vec![pt(-0.85, -0.6), pt(0.0, -0.4), pt(0.85, -0.6), pt(0.85, 0.7), pt(0.0, 0.9), pt(-0.85, 0.7)], s));
            p.line_segment([pt(0.0, -0.4), pt(0.0, 0.9)], s);
        }
        Icon::View2dTop | Icon::View2dFront | Icon::View2dSide => {
            rect((-0.85, -0.85), (0.85, 0.85));
            match icon {
                Icon::View2dTop => {
                    p.circle_stroke(ctr, u * 0.35, s);
                }
                Icon::View2dFront => {
                    p.line_segment([pt(-0.5, 0.5), pt(0.5, 0.5)], s);
                    p.line_segment([pt(0.0, 0.5), pt(0.0, -0.4)], s);
                }
                _ => {
                    p.line_segment([pt(-0.5, 0.5), pt(0.5, 0.5)], s);
                    p.line_segment([pt(-0.3, 0.5), pt(0.3, -0.4)], s);
                }
            }
        }
        Icon::GridSmaller | Icon::GridBigger | Icon::Snap => {
            let n = if icon == Icon::GridBigger { 1 } else { 2 };
            for k in 1..=n * 2 - 1 {
                let t = -0.85 + 1.7 * k as f32 / (n * 2) as f32;
                p.line_segment([pt(t, -0.85), pt(t, 0.85)], egui::Stroke::new(1.0, c));
                p.line_segment([pt(-0.85, t), pt(0.85, t)], egui::Stroke::new(1.0, c));
            }
            rect((-0.85, -0.85), (0.85, 0.85));
            if icon == Icon::Snap {
                p.circle_filled(pt(0.0, 0.0), u * 0.22, c);
            }
        }
        Icon::ViewGrid => {
            // a ground plane in perspective with lines across it
            let q = |x: f32, y: f32| pt(x * (0.55 + 0.45 * (y + 0.8) / 1.6), y);
            p.add(egui::Shape::closed_line(vec![q(-1.0, -0.8), q(1.0, -0.8), q(1.0, 0.8), q(-1.0, 0.8)], s));
            for k in [-0.5f32, 0.0, 0.5] {
                p.line_segment([q(k, -0.8), q(k, 0.8)], egui::Stroke::new(1.0, c));
            }
            for y in [-0.3f32, 0.25] {
                p.line_segment([q(-1.0, y), q(1.0, y)], egui::Stroke::new(1.0, c));
            }
        }
        Icon::ViewMarkers => {
            // a light marker pinned over the ground
            p.circle_stroke(pt(0.0, -0.3), u * 0.5, s);
            p.circle_filled(pt(0.0, -0.3), u * 0.16, c);
            p.line_segment([pt(0.0, 0.2), pt(0.0, 0.85)], s);
            p.line_segment([pt(-0.5, 0.85), pt(0.5, 0.85)], s);
        }
        Icon::CatalogBig => {
            // corners of a whole screen around four small tiles
            for (x, y) in [(-1.0f32, -1.0f32), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                p.line_segment([pt(x, y), pt(x * 0.45, y)], s);
                p.line_segment([pt(x, y), pt(x, y * 0.45)], s);
            }
            for (x, y) in [(-0.5, -0.5), (0.08, -0.5), (-0.5, 0.08), (0.08, 0.08)] {
                rect((x, y), (x + 0.42, y + 0.42));
            }
        }
        Icon::Kit => {
            rect((-0.8, -0.3), (0.8, 0.8));
            p.add(egui::Shape::line(vec![pt(-0.35, -0.3), pt(-0.35, -0.7), pt(0.35, -0.7), pt(0.35, -0.3)], s));
        }
        Icon::WarnFloating => {
            p.line_segment([pt(-0.9, 0.85), pt(0.9, 0.85)], s);
            rect((-0.4, -0.85), (0.4, -0.15));
            p.line_segment([pt(0.0, 0.05), pt(0.0, 0.6)], egui::Stroke::new(1.0, c));
        }
        Icon::WarnSunk => {
            rect((-0.4, -0.4), (0.4, 0.6));
            p.line_segment([pt(-0.9, -0.05), pt(0.9, -0.05)], egui::Stroke::new(w * 1.6, c));
        }
        Icon::WarnTwin => {
            rect((-0.7, -0.7), (0.3, 0.3));
            rect((-0.4, -0.4), (0.6, 0.6));
        }
        Icon::WarnBanned => {
            p.circle_stroke(ctr, u * 0.8, s);
            p.line_segment([pt(-0.55, -0.55), pt(0.55, 0.55)], s);
        }
        Icon::WarnNotStatic => {
            p.circle_stroke(pt(0.0, -0.6), u * 0.2, s);
            p.line_segment([pt(0.0, -0.4), pt(0.0, 0.25)], s);
            p.line_segment([pt(-0.75, -0.25), pt(0.75, -0.25)], s);
            p.line_segment([pt(0.0, 0.25), pt(-0.3, 0.85)], s);
            p.line_segment([pt(0.0, 0.25), pt(0.3, 0.85)], s);
        }
        Icon::WarnOutside => {
            rect((-0.85, -0.85), (0.3, 0.3));
            arrow(pt(0.0, 0.0), pt(0.9, 0.9));
        }
        Icon::WarnStale => {
            // the ghost box: dashed, with the spot it lost
            let (a, b) = (-0.8f32, 0.8f32);
            for k in 0..4 {
                let t0 = a + (b - a) * (k as f32 * 2.0) / 7.0;
                let t1 = a + (b - a) * (k as f32 * 2.0 + 1.0) / 7.0;
                p.line_segment([pt(t0, a), pt(t1, a)], s);
                p.line_segment([pt(t0, b), pt(t1, b)], s);
                p.line_segment([pt(a, t0), pt(a, t1)], s);
                p.line_segment([pt(b, t0), pt(b, t1)], s);
            }
            p.circle_filled(ctr, u * 0.22, c);
        }
        Icon::ToolFaces => {
            // a box with one face filled in
            p.add(egui::Shape::convex_polygon(vec![pt(-0.8, -0.3), pt(0.2, -0.3), pt(0.2, 0.8), pt(-0.8, 0.8)], c.gamma_multiply(0.45), s));
            p.add(egui::Shape::line(vec![pt(-0.8, -0.3), pt(-0.3, -0.8), pt(0.7, -0.8), pt(0.2, -0.3)], s));
            p.add(egui::Shape::line(vec![pt(0.7, -0.8), pt(0.7, 0.3), pt(0.2, 0.8)], s));
        }
        Icon::Eyedrop => {
            p.line_segment([pt(-0.75, 0.75), pt(0.25, -0.25)], egui::Stroke::new(w * 1.6, c));
            p.circle_filled(pt(0.45, -0.45), u * 0.32, c);
            p.line_segment([pt(-0.85, 0.85), pt(-0.65, 0.65)], s);
        }
        Icon::Fit => {
            rect((-0.85, -0.85), (0.85, 0.85));
            arrow(pt(-0.3, 0.0), pt(-0.75, 0.0));
            arrow(pt(0.3, 0.0), pt(0.75, 0.0));
        }
        Icon::AlignWorld => {
            p.line_segment([pt(-0.8, 0.8), pt(0.8, 0.8)], s);
            p.line_segment([pt(-0.8, 0.8), pt(-0.8, -0.8)], s);
            for k in [-0.3f32, 0.2] {
                p.line_segment([pt(-0.8, k), pt(0.8, k)], egui::Stroke::new(1.0, c));
                p.line_segment([pt(k + 0.1, -0.8), pt(k + 0.1, 0.8)], egui::Stroke::new(1.0, c));
            }
        }
        Icon::AlignFace => {
            p.add(egui::Shape::closed_line(vec![pt(-0.85, 0.5), pt(0.2, 0.85), pt(0.85, -0.5), pt(-0.2, -0.85)], s));
            p.line_segment([pt(-0.5, 0.1), pt(0.5, 0.45)], egui::Stroke::new(1.0, c));
            p.line_segment([pt(-0.3, -0.45), pt(0.65, -0.1)], egui::Stroke::new(1.0, c));
        }
        Icon::KindTerrain | Icon::ViewTerrain => {
            // two hills on a base line
            p.add(egui::Shape::line(vec![pt(-0.9, 0.6), pt(-0.45, -0.2), pt(-0.1, 0.25), pt(0.35, -0.6), pt(0.9, 0.6)], s));
            p.line_segment([pt(-0.95, 0.75), pt(0.95, 0.75)], s);
            if icon == Icon::ViewTerrain {
                p.line_segment([pt(-0.1, 0.25), pt(-0.1, 0.75)], egui::Stroke::new(1.0, c));
            }
        }
        Icon::ToolTerrain => {
            // a hill with an arrow lifting it
            p.add(egui::Shape::line(vec![pt(-0.95, 0.75), pt(-0.45, 0.2), pt(0.0, 0.45), pt(0.45, -0.05), pt(0.95, 0.75)], s));
            p.line_segment([pt(0.0, 0.15), pt(0.0, -0.85)], s);
            p.add(egui::Shape::line(vec![pt(-0.3, -0.55), pt(0.0, -0.85), pt(0.3, -0.55)], s));
        }
        Icon::KindWater => {
            for y in [-0.35f32, 0.15, 0.65] {
                p.add(egui::Shape::line((0..=12).map(|k| {
                    let x = -0.9 + 1.8 * k as f32 / 12.0;
                    pt(x, y + 0.15 * (x * 5.0).sin())
                }).collect(), s));
            }
        }
        Icon::ToolVertex => {
            let corners = [pt(-0.75, -0.25), pt(-0.25, -0.75), pt(0.75, -0.75), pt(0.75, 0.25), pt(0.25, 0.75), pt(-0.75, 0.75), pt(0.25, -0.25)];
            p.add(egui::Shape::closed_line(corners[..6].to_vec(), egui::Stroke::new(1.0, c)));
            p.line_segment([corners[0], corners[6]], egui::Stroke::new(1.0, c));
            p.line_segment([corners[6], corners[2]], egui::Stroke::new(1.0, c));
            p.line_segment([corners[6], corners[4]], egui::Stroke::new(1.0, c));
            for q in corners {
                p.rect_filled(egui::Rect::from_center_size(q, egui::vec2(u * 0.36, u * 0.36)), 0.0, c);
            }
        }
        Icon::ToolClip => {
            // a box split by a dashed cut, its two halves apart
            p.add(egui::Shape::closed_line(vec![pt(-0.9, -0.5), pt(-0.15, -0.5), pt(-0.35, 0.75), pt(-0.9, 0.75)], s));
            p.add(egui::Shape::closed_line(vec![pt(0.15, -0.5), pt(0.9, -0.5), pt(0.9, 0.75), pt(-0.05, 0.75)], s));
            for k in 0..4 {
                let t0 = -0.95 + k as f32 * 0.5;
                p.line_segment([pt(0.2 - t0 * 0.16, t0), pt(0.2 - (t0 + 0.25) * 0.16, t0 + 0.25)], egui::Stroke::new(1.0, c));
            }
        }
        Icon::BlockOutline => {
            // an L-shaped outline with a handle on each corner
            let corners = [pt(-0.8, -0.75), pt(0.1, -0.75), pt(0.1, 0.0), pt(0.8, 0.0), pt(0.8, 0.75), pt(-0.8, 0.75)];
            p.add(egui::Shape::closed_line(corners.to_vec(), s));
            for q in corners {
                p.rect_filled(egui::Rect::from_center_size(q, egui::vec2(u * 0.36, u * 0.36)), 0.0, c);
            }
        }
        Icon::BlockPipe => {
            // two rings at the top of an upright tube
            p.add(egui::Shape::ellipse_stroke(pt(0.0, -0.6), egui::vec2(u * 0.75, u * 0.25), s));
            p.add(egui::Shape::ellipse_stroke(pt(0.0, -0.6), egui::vec2(u * 0.4, u * 0.12), s));
            p.add(egui::Shape::line(vec![pt(-0.75, -0.6), pt(-0.75, 0.6), pt(0.0, 0.8), pt(0.75, 0.6), pt(0.75, -0.6)], s));
        }
        Icon::BlockFigure => {
            p.add(egui::Shape::closed_line(vec![pt(0.0, -0.8), pt(0.25, -0.25), pt(0.8, -0.2), pt(0.35, 0.15), pt(0.5, 0.75), pt(0.0, 0.4), pt(-0.5, 0.75), pt(-0.35, 0.15), pt(-0.8, -0.2), pt(-0.25, -0.25)], s));
        }
        Icon::BlockText => {
            // a raised «Т» on a plate
            p.add(egui::Shape::closed_line(vec![pt(-0.8, -0.8), pt(0.8, -0.8), pt(0.8, 0.8), pt(-0.8, 0.8)], s));
            p.add(egui::Shape::closed_line(vec![pt(-0.5, -0.5), pt(0.5, -0.5), pt(0.5, -0.25), pt(0.12, -0.25), pt(0.12, 0.55), pt(-0.12, 0.55), pt(-0.12, -0.25), pt(-0.5, -0.25)], s));
        }
        Icon::BlockDome => {
            p.add(egui::Shape::line(vec![pt(-0.8, 0.6), pt(-0.6, 0.0), pt(-0.3, -0.45), pt(0.0, -0.6), pt(0.3, -0.45), pt(0.6, 0.0), pt(0.8, 0.6)], s));
            p.add(egui::Shape::line(vec![pt(-0.8, 0.6), pt(0.0, 0.8), pt(0.8, 0.6)], s));
            p.line_segment([pt(-0.6, 0.0), pt(0.6, 0.0)], s);
        }
        Icon::KindBlock => {
            p.add(egui::Shape::closed_line(vec![pt(-0.7, -0.3), pt(-0.2, -0.75), pt(0.75, -0.75), pt(0.75, 0.3), pt(0.25, 0.75), pt(-0.7, 0.75)], s));
            p.add(egui::Shape::line(vec![pt(-0.7, -0.3), pt(0.25, -0.3), pt(0.75, -0.75)], s));
            p.line_segment([pt(0.25, -0.3), pt(0.25, 0.75)], s);
        }
        Icon::WarnHeight => {
            rect((-0.85, -0.45), (0.15, 0.45));
            p.line_segment([pt(-0.95, 0.15), pt(0.3, 0.15)], egui::Stroke::new(w * 1.4, c));
            arrow(pt(0.65, 0.0), pt(0.65, -0.85));
            arrow(pt(0.65, 0.0), pt(0.65, 0.85));
        }
        Icon::WarnGap => {
            // a slab over a wall with light through the joint
            rect((-0.85, -0.75), (0.85, -0.4));
            rect((-0.85, -0.15), (-0.45, 0.85));
            p.line_segment([pt(-0.2, -0.27), pt(0.6, 0.5)], s);
        }
        Icon::CloseGap => {
            rect((-0.85, -0.85), (0.85, -0.5));
            rect((-0.85, 0.05), (-0.45, 0.85));
            arrow(pt(0.35, -0.1), pt(0.35, -0.45));
            arrow(pt(0.35, 0.75), pt(0.35, 0.1));
        }
        Icon::ToolBuild | Icon::BuildRoom => {
            // a wall corner seen from above-front: two courses of blocks
            p.add(egui::Shape::closed_line(vec![pt(-0.85, 0.8), pt(-0.85, -0.3), pt(0.0, -0.75), pt(0.85, -0.3), pt(0.85, 0.8)], s));
            p.line_segment([pt(0.0, -0.75), pt(0.0, 0.8)], s);
            p.line_segment([pt(-0.85, 0.25), pt(0.85, 0.25)], egui::Stroke::new(1.0, c));
            p.line_segment([pt(-0.42, 0.25), pt(-0.42, 0.8)], egui::Stroke::new(1.0, c));
            p.line_segment([pt(0.42, -0.3), pt(0.42, 0.25)], egui::Stroke::new(1.0, c));
        }
        Icon::BuildWall => {
            rect((-0.9, -0.5), (0.9, 0.5));
            p.line_segment([pt(-0.9, 0.0), pt(0.9, 0.0)], egui::Stroke::new(1.0, c));
            p.line_segment([pt(-0.3, -0.5), pt(-0.3, 0.0)], egui::Stroke::new(1.0, c));
            p.line_segment([pt(0.3, 0.0), pt(0.3, 0.5)], egui::Stroke::new(1.0, c));
        }
        Icon::BuildFloor | Icon::BuildCeiling => {
            let y = if icon == Icon::BuildFloor { 0.55 } else { -0.55 };
            p.add(egui::Shape::closed_line(vec![pt(-0.9, y), pt(-0.4, y - 0.35), pt(0.9, y - 0.35), pt(0.4, y)], s));
            p.line_segment([pt(-0.8, -y), pt(-0.8, y)], egui::Stroke::new(1.0, c));
            p.line_segment([pt(0.8, -y), pt(0.8, y - 0.35)], egui::Stroke::new(1.0, c));
        }
        Icon::BuildRoof => {
            p.add(egui::Shape::line(vec![pt(-0.95, 0.1), pt(0.0, -0.75), pt(0.95, 0.1)], s));
            p.add(egui::Shape::line(vec![pt(-0.65, -0.1), pt(-0.65, 0.8), pt(0.65, 0.8), pt(0.65, -0.1)], s));
        }
        Icon::BuildStairs => {
            p.add(egui::Shape::line(vec![pt(-0.85, 0.8), pt(-0.85, 0.35), pt(-0.3, 0.35), pt(-0.3, -0.1), pt(0.25, -0.1), pt(0.25, -0.55), pt(0.85, -0.55), pt(0.85, 0.8)], s));
        }
        Icon::BuildFence => {
            for x in [-0.7, 0.0, 0.7] {
                p.add(egui::Shape::line(vec![pt(x, 0.8), pt(x, -0.55), pt(x + 0.12, -0.8)], s));
            }
            p.line_segment([pt(-0.95, -0.2), pt(0.95, -0.2)], s);
            p.line_segment([pt(-0.95, 0.35), pt(0.95, 0.35)], s);
        }
        Icon::BuildFound => {
            rect((-0.9, 0.15), (0.9, 0.75));
            p.line_segment([pt(-0.3, 0.15), pt(-0.3, 0.75)], s);
            p.line_segment([pt(0.4, 0.15), pt(0.4, 0.75)], s);
            p.add(egui::Shape::dashed_line(&[pt(-0.7, 0.15), pt(-0.7, -0.75), pt(0.7, -0.75), pt(0.7, 0.15)], egui::Stroke::new(1.0, c), 2.5, 2.0));
        }
        Icon::BuildOpening => {
            rect((-0.9, -0.8), (0.9, 0.8));
            p.add(egui::Shape::closed_line(vec![pt(-0.35, 0.8), pt(-0.35, -0.2), pt(0.0, -0.45), pt(0.35, -0.2), pt(0.35, 0.8)], s));
        }
        Icon::LevelUp | Icon::LevelDown => {
            let up = icon == Icon::LevelUp;
            p.line_segment([pt(-0.85, 0.75), pt(0.3, 0.75)], s);
            p.line_segment([pt(-0.85, -0.05), pt(0.3, -0.05)], s);
            if up { arrow(pt(0.65, 0.6), pt(0.65, -0.8)) } else { arrow(pt(0.65, -0.6), pt(0.65, 0.8)) }
        }
        _ => return false,
    }
    true
}

/// The text of `assets/icons/README`.
#[cfg_attr(not(test), allow(dead_code))]
pub fn readme() -> String {
    let mut s = String::from(
        "Значки редактора. Файл <id>.svg или <id>.png в этой папке заменяет нарисованную\n\
         заглушку с тем же id; без файла рисуется заглушка, а у меток и разделов настроек\n\
         заглушки нет — там остаётся только подпись. Рисовать белым по прозрачному: интерфейс\n\
         сам тонирует значок. SVG растрируется в 64×64, PNG берётся как есть (лучше 64×64).\n\
         Значки читаются при запуске.\n\
         \n\
         Колонка «пкс» — размер на экране при масштабе интерфейса 1. Значки сущностей\n\
         показываются в 3D-виде (26, уменьшаются до 13 с расстоянием), в шапке карточки (44)\n\
         и в списках (16); рисовать их надо так, чтобы читались и в 13 пикселях.\n\n",
    );
    for i in Icon::ALL {
        s.push_str(&format!("{:<26} {:>3}  {}\n", i.id(), i.px(), crate::cmds::fill(i.meaning())));
    }
    s
}

#[cfg(test)]
mod tests {
    #[test]
    fn icons_readme() {
        let p = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/icons/README");
        if std::env::var_os("WF_WRITE_README").is_some() {
            std::fs::write(&p, super::readme()).unwrap();
        }
        let have = std::fs::read_to_string(&p).unwrap_or_default().replace("\r\n", "\n");
        assert_eq!(have, super::readme(), "assets/icons/README is out of date: write icons::readme() to it");
    }

    /// A registered _a drawing can have _b and _c alternatives. They must rasterize too.
    /// Files starting with "_" (the contact sheet) are not icons.
    #[test]
    fn drawn_set_complete() {
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/icons");
        let ids: std::collections::HashSet<&str> = super::Icon::ALL.iter().map(|i| i.id()).collect();
        let mut alternatives = std::collections::HashSet::new();
        for id in &ids {
            if let Some(base) = id.strip_suffix("_a") {
                assert!(dir.join(format!("{id}.svg")).is_file(), "missing selected drawing: {id}");
                alternatives.extend([format!("{base}_b"), format!("{base}_c")]);
            }
        }
        let mut bad = Vec::new();
        let mut extra = Vec::new();
        let mut have = std::collections::HashSet::new();
        for e in std::fs::read_dir(&dir).unwrap().flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            let Some(id) = name.strip_suffix(".svg") else { continue };
            if id.starts_with('_') {
                continue;
            }
            if let Err(err) = super::load_svg(&std::fs::read(e.path()).unwrap(), super::RASTER) {
                bad.push(format!("{name}: {err}"));
            }
            if !ids.contains(id) && !alternatives.contains(id) {
                extra.push(name.clone());
            }
            have.insert(id.to_string());
        }
        let missing: Vec<&str> = ids.iter().copied().filter(|i| !have.contains(*i)).collect();
        if have.is_empty() {
            return;
        }
        assert!(bad.is_empty(), "not rasterized: {bad:?}");
        assert!(extra.is_empty(), "drawings without an id: {extra:?}");
        // ids added after the set was ordered draw with the placeholder until their art arrives
        eprintln!("icons without a drawing yet: {missing:?}");
    }

    /// Icons that stand for one function shown in several rows; everything else has its own.
    const SAME_FUNCTION: &[(super::Icon, &[&str], &str)] = &[
        (super::Icon::LineUp, &["sel.align_x_min", "sel.align_x_mid", "sel.align_x_max", "sel.align_y_min", "sel.align_y_mid", "sel.align_y_max", "sel.align_z_min"], "«Выровнять»: какой край и по какой оси — выбор внутри одного действия"),
        (super::Icon::Mirror, &["sel.mirror_x", "sel.mirror_y"], "«Зеркально» по одной из двух осей"),
        (super::Icon::Spread, &["sel.spread_x", "sel.spread_y"], "«Расставить поровну» по одной из двух осей"),
        (super::Icon::GroupObjects, &["group.game", "tool.thing"], "в группе «Объекты игры» один инструмент, её кнопка и строка — каталог объектов"),
        (super::Icon::Heavy, &["group.opt", "view.heavy"], "«Оптимизация» открывается «Что тяжёлым»: её команда — Cmd::Heavy"),
    ];

    /// Every function of the command table, the tool rows, the tool groups and «Проблемы» has an icon of its own.
    /// A function is a command (a tool row that only takes its command is that command), a row that takes a tool
    /// in one of its modes, or a kind of problem.
    #[test]
    fn one_icon_one_function() {
        use crate::ui::toolgroups::{Group, TOOLS};
        use std::collections::{BTreeMap, BTreeSet};
        let id_of = |c: crate::cmds::Cmd| crate::cmds::DEFS.iter().find(|d| d.cmd == c).map(|d| d.id.to_string()).unwrap_or_else(|| format!("{c:?}"));
        let mut by: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
        for d in crate::cmds::DEFS {
            by.entry(d.icon.id()).or_default().insert(d.id.into());
        }
        for t in TOOLS {
            if t.mode.is_some() {
                // a row may share an id only with its own command, and then draws the same
                assert!(crate::cmds::DEFS.iter().all(|d| d.id != t.id || (d.cmd == t.cmd && d.icon == t.icon)), "tool row {} has another command's id", t.id);
                by.entry(t.icon.id()).or_default().insert(t.id.into());
            } else {
                let own = crate::cmds::DEFS.iter().find(|d| d.cmd == t.cmd).map(|d| d.icon);
                assert!(own.is_none_or(|i| i == t.icon), "tool row {} draws {} but its command {}", t.id, t.icon.id(), own.unwrap().id());
                by.entry(t.icon.id()).or_default().insert(id_of(t.cmd));
            }
        }
        for g in Group::ALL.into_iter().chain([Group::Opt]) {
            let own = crate::cmds::DEFS.iter().find(|d| d.cmd == g.cmd()).map(|d| d.icon);
            let key = format!("group.{}", g.code());
            if own != Some(g.icon()) || id_of(g.cmd()) != key {
                by.entry(g.icon().id()).or_default().insert(key);
            }
        }
        for t in crate::work::Trouble::ALL {
            by.entry(t.icon().id()).or_default().insert(format!("trouble.{}", t.code()));
        }
        let mut repeats = Vec::new();
        for (icon, fns) in &by {
            if fns.len() < 2 {
                continue;
            }
            let allowed = SAME_FUNCTION.iter().find(|(i, _, _)| i.id() == *icon);
            if !allowed.is_some_and(|(_, list, _)| fns.iter().all(|f| list.contains(&f.as_str()))) {
                repeats.push(format!("{icon}: {fns:?}"));
            }
        }
        assert!(repeats.is_empty(), "one icon for several functions: {repeats:#?}");
        // an allowance for a pair that no longer shares its icon is stale
        for (i, list, _) in SAME_FUNCTION {
            assert!(by.get(i.id()).is_some_and(|f| f.len() > 1 && list.iter().all(|x| f.contains(*x))), "stale allowance: {}", i.id());
        }
    }

    /// No two icon files are the same picture: byte for byte, or the same drawing in another wrapping.
    #[test]
    fn no_two_files_draw_the_same() {
        let dir = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("assets/icons");
        let mut bytes: std::collections::HashMap<Vec<u8>, String> = Default::default();
        let mut drawn: std::collections::HashMap<String, String> = Default::default();
        let mut same = Vec::new();
        for e in std::fs::read_dir(&dir).unwrap().flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with('_') || !(name.ends_with(".svg") || name.ends_with(".png")) {
                continue;
            }
            let b = std::fs::read(e.path()).unwrap();
            if let Some(o) = bytes.insert(b.clone(), name.clone()) {
                same.push(format!("{o} = {name}"));
            }
            if name.ends_with(".svg") {
                // what is drawn: the elements after the <svg> tag, spacing aside
                let t = String::from_utf8_lossy(&b);
                let body: String = t[t.find('>').map_or(0, |k| k + 1)..].split_whitespace().collect::<Vec<_>>().join(" ");
                if let Some(o) = drawn.insert(body, name.clone()) {
                    same.push(format!("{o} draws as {name}"));
                }
            }
        }
        assert!(same.is_empty(), "icon files that are the same picture: {same:?}");
    }

    /// The program draws its tool strip without the icon folder beside it: every id has a built-in drawing that renders.
    #[test]
    fn every_icon_built_in() {
        let lacking: Vec<&str> = super::Icon::ALL
            .iter()
            .map(|i| i.id())
            .filter(|id| !super::EMBEDDED.iter().any(|(e, b)| e == id && super::load_svg(b, 24).is_ok()))
            .collect();
        assert!(lacking.is_empty(), "icons without a built-in drawing: {lacking:?}");
    }

    #[test]
    fn ids_unique() {
        let mut seen = std::collections::HashSet::new();
        for i in super::Icon::ALL {
            assert!(seen.insert(i.id()), "{}", i.id());
        }
    }
}
