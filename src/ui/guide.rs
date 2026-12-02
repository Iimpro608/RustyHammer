//! «Справочник» (F1, «?» on the top bar, «Справочник» on the start screen, the command search): every tool of
//! the strip, in its group, with what it is for, how to use it in a few steps, its keys and «Показать», which
//! takes it. The list is the strip's own table [`toolgroups::TOOLS`], so a new tool shows up here by itself —
//! and a test fails until it has its words in [`ENTRIES`]. The keys and the map's icons are the window's
//! second part.

use bevy::prelude::*;
use bevy_egui::{EguiContexts, egui};

use super::toolgroups::{self, Group, ToolDef};
use super::{UiState, theme, windows};
use crate::cmds::{self, Cmd};
use crate::icons::{self, Icon};
use crate::settings::Settings;

/// The words of one tool: what it is for, how to use it, and the keys that work while it is in hand.
pub struct Entry {
    pub id: &'static str,
    pub about: &'static str,
    pub steps: &'static [&'static str],
    pub keys: &'static [&'static str],
}

const fn e(id: &'static str, about: &'static str, steps: &'static [&'static str], keys: &'static [&'static str]) -> Entry {
    Entry { id, about, steps, keys }
}

/// The strip's first tile («Двигать» in the simple layout, «Выбор» in the full one); it is in no group.
pub const SELECT: &str = "tool.select";

pub static ENTRIES: &[Entry] = &[
    e(
        SELECT,
        "Выбрать вещь или блок и передвинуть его мышью — с этого инструмента начинается любая правка.",
        &["Щёлкните вещь — она выделится, справа появится её карточка.", "Тяните вещь мышью — она поедет по земле.", "Протяните рамку по пустому месту — выберется всё внутри.", "Щелчок правой кнопкой, не двигая мышь, — меню именно для этой вещи."],
        &["Shift+щелчок — добавить или убрать из выбранного", "Alt при нажатии — тянуть копию", "Alt во время перетаскивания — выше или ниже", "Shift при перетаскивании — по прямой", "Ctrl — без привязки к сетке", "R — повернуть на 90°, Shift+R — на 45°"],
    ),
    e(
        "tool.move",
        "Двигать выбранное только стрелками: точно вдоль одной оси или по земле, без рамки выбора.",
        &["Выберите вещь или блок.", "Тяните цветную стрелку — вдоль неё; синюю — вверх или вниз.", "Тяните квадрат между стрелками — по земле или в стене."],
        &["Ctrl — без привязки к сетке", "Alt при нажатии — тянуть копию", "Esc или правая кнопка — отменить перетаскивание"],
    ),
    e(
        "tool.rotate",
        "Повернуть, наклонить или завалить на бок выбранную вещь кольцами вокруг неё.",
        &["Выберите вещь.", "Тяните кольцо: одно поворачивает вокруг вертикали, два других наклоняют.", "Угол идёт шагами; число угла видно у мыши."],
        &["Ctrl — без шага, плавно", "Esc или правая кнопка — отменить"],
    ),
    e(
        "tool.place",
        "Поставить на карту вещь из каталога: бочку, дерево, дом, забор — сколько угодно раз подряд.",
        &["Найдите вещь в каталоге справа и щёлкните её.", "Наведите мышь на землю — призрак покажет, где она встанет.", "Щёлкните — вещь поставлена; щёлкайте дальше, чтобы ставить ещё.", "Нужно повыше — поставьте, потом тяните вверх стрелку над вещью."],
        &["колесо или Z / X — повернуть", "R — на 90°, Shift+R — на 45°", "Ctrl — деталь набора не прилипает к соседним", "Esc — хватит"],
    ),
    e(
        "tool.scatter",
        "Кисть, которая раскладывает по земле выбранные модели вразброс: лес, траву, камни.",
        &["Отметьте одну или несколько моделей в каталоге справа.", "Ведите по земле с зажатой левой кнопкой.", "Радиус, плотность и разброс размера — в карточке кисти."],
        &["Ctrl+колесо — радиус кисти", "один мазок — один шаг отмены"],
    ),
    e(
        "tool.foliage",
        "Кисть растительности: рисует деревья, кусты и траву готовыми наборами, а «Заселить» — целую область.",
        &["Выберите набор в карточке или щёлкните растения в каталоге.", "Ведите по земле с зажатой кнопкой — растения ложатся по рельефу.", "Зажмите Shift и ведите — лишнее сотрётся.", "«Заселить область…» засаживает рамку, выделенную землю или всю карту за один раз."],
        &["колесо — размер кисти", "Shift — стирать", "Alt+щелчок по растению — взять его модель в кисть или убрать"],
    ),
    e(
        "tool.erase",
        "Кисть, которая убирает с карты вещи выбранных видов: деревья, кусты, камни, мебель.",
        &["Отметьте в карточке, что стирать (деревья, растения, камни…).", "Ведите по земле с зажатой кнопкой."],
        &["Ctrl+колесо — радиус кисти", "один мазок — один шаг отмены"],
    ),
    e(
        "tool.measure",
        "Узнать расстояние и разницу высот между двумя точками, в единицах и метрах.",
        &["Щёлкните первую точку.", "Щёлкните вторую — расстояние появится у линии и в карточке.", "Третий щелчок начинает заново."],
        &["карту не меняет"],
    ),
    e(
        "tool.figure",
        "Поставить фигуру игрока ростом 1,4 м, чтобы прикинуть размер двери, стола или забора.",
        &["Щёлкните по земле — встанет фигура.", "«Убрать все фигуры» — в карточке."],
        &["в карту не пишется, только для глаза"],
    ),
    e(
        "tool.thing",
        "Поставить то, что работает в игре: точку появления игрока, звук, огонь, дым, пар, искры, свечение.",
        &["Выберите в карточке справа, что ставить.", "Для звука выберите в списке, что будет звучать.", "Щёлкните по месту на карте — вещь встанет там; щёлкайте дальше, чтобы поставить ещё."],
        &["Z / X, R — на 90°, Shift+R — на 45° — повернуть", "колесо — повернуть точку появления", "Esc — хватит"],
    ),
    e(
        "build.room",
        "Комната одним движением: четыре стены, пол и потолок.",
        &["Тяните по земле прямоугольник — размер видно у мыши.", "Отпустите — комната готова.", "Стрелки на стенах сдвигают стену; высота и толщина — в карточке."],
        &["Ctrl — без привязки к сетке и углам", "Esc — шаг назад, потом выйти", "Ctrl+Z — отменить постройку целиком"],
    ),
    e(
        "build.wall",
        "Стена или цепочка стен, которые сами сходятся в углах.",
        &["Тяните по земле — одна стена.", "Или щёлкайте точки углов — получится цепочка стен.", "Закончить — двойной щелчок, Enter или щелчок по первому углу: стены замкнутся."],
        &["Enter — закончить", "щелчок правой кнопкой — бросить цепочку", "Ctrl — без привязки", "Esc — шаг назад, потом выйти"],
    ),
    e(
        "build.floor",
        "Пол внутри стен или прямоугольный настил.",
        &["Щёлкните внутри построенных стен — пол ляжет на всю комнату.", "Или тяните прямоугольник — пол такого размера."],
        &["Ctrl — без привязки", "Esc — выйти"],
    ),
    e(
        "build.ceiling",
        "Потолок над комнатой — под верхом её стен.",
        &["Щёлкните внутри построенных стен — потолок закроет комнату.", "Или тяните прямоугольник."],
        &["Ctrl — без привязки", "Esc — выйти"],
    ),
    e(
        "build.opening",
        "Дверь, окно, арка или ворота в построенной стене; в полу и потолке — люк.",
        &["Выберите в карточке, что прорезать, и задайте ширину и высоту.", "Щёлкните по стене — проём появится там.", "Уже готовый проём можно тянуть вдоль стены."],
        &["Delete — заделать проём под мышью", "Ctrl — без привязки"],
    ),
    e(
        "build.roof",
        "Крыша на стены комнаты; две комнаты буквой Г или Т получают одну общую крышу.",
        &["Выберите в карточке форму и уклон.", "Щёлкните по комнате — крыша встанет на её стены."],
        &["R — повернуть конёк", "Esc — выйти"],
    ),
    e(
        "build.stairs",
        "Прямая лестница на этаж или до порога двери.",
        &["Тяните от низа лестницы к верху.", "Подъём и ширину выберите в карточке."],
        &["Ctrl — без привязки", "Esc — выйти"],
    ),
    e(
        "build.fence",
        "Ограда из жердей или частокол вдоль земли.",
        &["Тяните по земле — прямой кусок.", "Или щёлкайте точки столбов; щелчок по первому столбу замыкает ограду.", "Вид, высота и калитка — в карточке."],
        &["Enter или Esc — хватит", "Ctrl — без привязки"],
    ),
    e(
        "build.found",
        "Каменный фундамент: основание, на которое потом встают стены.",
        &["Тяните прямоугольник по земле.", "Высоту над землёй выберите в карточке."],
        &["Ctrl — без привязки", "Esc — выйти"],
    ),
    e(
        "build.tower",
        "Башня: круглая, восьмигранная или квадратная.",
        &["Нажмите в середине будущей башни.", "Тяните к краю — это её размер.", "Пол и площадка наверху — в карточке."],
        &["Ctrl — без привязки", "Esc — выйти"],
    ),
    e(
        "build.arch",
        "Отдельная арка на двух опорах — ворота или проход.",
        &["Тяните поперёк прохода от одной опоры к другой.", "Толщину опор выберите в карточке."],
        &["Ctrl — без привязки", "Esc — выйти"],
    ),
    e(
        "build.ramp",
        "Наклонный клин: пандус, откос, въезд.",
        &["Тяните от низа к верху.", "Подъём и ширину выберите в карточке."],
        &["Ctrl — без привязки", "Esc — выйти"],
    ),
    e(
        "build.edit",
        "Поправить готовую постройку: высоту, положение, концы стены.",
        &["Щёлкните по постройке.", "Тяните её маркеры: верхний — высота, средний — сдвиг, крайние — концы.", "Числа можно поменять в карточке справа."],
        &["Delete — убрать эту часть", "Esc — выйти"],
    ),
    e(
        "tool.faces",
        "Поменять материал и текстуру отдельных граней: стены, пола, крыши.",
        &["Щёлкните грань — она выделится.", "«Сменить…» в карточке — выбрать материал по картинке.", "Кнопки карточки двигают, поворачивают и подгоняют текстуру."],
        &["Shift+щелчок — добавить грань", "Alt+щелчок — пипетка: взять материал", "Esc — снять выбор"],
    ),
    e(
        "tool.block",
        "Новый блок по сетке: куб, клин, цилиндр, пирамида — основа своих построек.",
        &["Выберите форму и высоту в карточке справа.", "Тяните по земле — основание блока.", "Отпустите кнопку — блок готов.", "Нужен выше или ниже — зажмите Alt и ведите мышь вверх-вниз: основание стоит, верх идёт за мышью."],
        &["Alt + мышь вверх-вниз — высота блока", "Ctrl с Alt — высота без шага", "Esc — хватит"],
    ),
    e(
        "tool.vertex",
        "Менять форму блока: тянуть его углы и рёбра, делать скосы.",
        &["Щёлкните блок, чтобы выбрать его.", "Тяните квадратик угла или точку на ребре — по земле.", "С Alt тот же квадратик едет вверх или вниз."],
        &["Alt — вверх и вниз", "Esc — отменить перетаскивание"],
    ),
    e(
        "tool.clip",
        "Разрезать блок на два куска отвесной плоскостью.",
        &["Щёлкните блок, чтобы выбрать его.", "Проведите линию поперёк блока.", "Отпустите — блок распадётся на два по этой линии."],
        &["Shift+щелчок — добавить блок к выбранным"],
    ),
    e(
        "tool.ladder",
        "Приставная лестница: игрок подходит к стене, жмёт «вперёд» и лезет вверх.",
        &["Наведите на низ стены и тяните вверх — зелёная лестница встанет вдоль неё.", "Оранжевая — лезть можно, но наверху тесно или некуда сойти; красная — так не выйдет.", "Щелчок по модели лестницы ставит подъём прямо по ней."],
        &["Ctrl — без шага сетки", "Правая кнопка — бросить", "Esc — хватит"],
    ),
    e(
        "tool.decal",
        "Картинка на стену, пол или землю: знак, надпись, пятно, окно без проёма.",
        &[
            "Выберите картинку в карточке справа, поиск помогает; свои — в «Окна и свои картинки».",
            "Щёлкните по стене, полу или земле; потяните, не отпуская, — размер.",
            "Кружок над выбранной наклейкой поворачивает её.",
            "Картинку из браузера или снимок экрана можно вставить: скопируйте её и нажмите Ctrl+V.",
        ],
        &["Ctrl+V — картинка из буфера станет наклейкой", "Ctrl — без шага", "Ctrl+Z — отменить", "Esc — хватит"],
    ),
    e(
        "tool.shapecut",
        "Вырезать в блоке форму: круглую дыру, окно, арку, люк или дыру своей формы по точкам — или оставить от блока только эту форму. Работает на любой грани блока: на стене, полу, потолке.",
        &[
            "Выберите блок, нажмите на его карточке «Вырезать форму…» и выберите форму. Для круга — гладкость: 8 — грубо, 32 — совсем круглый.",
            "Нажмите в середине будущей дыры на грани блока и тяните — у курсора виден размер, он идёт по сетке. «По точкам» — щёлкайте углы; замкнуть — щелчок по первой точке, Enter или двойной щелчок.",
            "Жёлтые линии покажут, на какие куски распадётся блок. На карточке выберите: «Вырезать дыру» — насквозь поперёк грани; «Оставить только это» — от блока останется только форма.",
            "Куски остаются одним целым: щелчок выбирает их все, Ctrl+Z возвращает блок одним шагом. Если форма заходит за край грани или слишком мала, карточка скажет, что поправить.",
        ],
        &["Ctrl — без сетки", "Backspace — убрать последнюю точку", "Enter — замкнуть точки", "правая кнопка или Esc — сбросить форму, второй Esc — хватит"],
    ),
    e(
        "tool.terrain",
        "Лепить землю кистью: поднять холм, вырыть яму, сгладить, выровнять площадку, проложить тропу.",
        &["Выберите кисть в карточке: Поднять, Опустить, Сгладить, Выровнять…", "Ведите по земле с зажатой кнопкой.", "Размер и силу настройте колесом или в карточке."],
        &["колесо — размер кисти", "Shift+колесо — сила", "Shift — сглаживать любой кистью", "Alt+щелчок — взять высоту для «Выровнять»", "один мазок — один шаг отмены"],
    ),
    e(
        "terrain.paint",
        "Красить землю вторым слоем: трава, грязь, камень — плавно, как кистью.",
        &["Выберите в карточке, чем красить.", "Ведите по земле с зажатой кнопкой.", "«Авто-краска» сама покрасит склоны и низины."],
        &["колесо — размер кисти", "Alt+щелчок — взять краску с земли", "один мазок — один шаг отмены"],
    ),
    e(
        "terrain.new",
        "Новый кусок земли, которую потом можно лепить и красить.",
        &["Выберите густоту сетки в карточке сверху.", "Тяните прямоугольник на земле.", "Если земля там уже есть, редактор спросит, заменить ли её."],
        &["Esc — отмена", "Ctrl+Z — вернуть как было"],
    ),
    e(
        "terrain.image",
        "Рельеф всей земли по серой картинке высот: белое — горы, чёрное — низины; и обратно — высоты в картинку.",
        &["«Выбрать картинку…» — серый файл PNG.", "Выберите, насколько высокие горы и сгладить ли.", "«Создать» — земля примет форму картинки."],
        &["одно создание — один шаг отмены"],
    ),
    e(
        "water.create",
        "Озеро или пруд: вода прямоугольником, на ровной земле яма роется сама.",
        &["Задайте глубину в карточке сверху.", "Тяните прямоугольник на земле.", "Уровень воды потом можно поменять в её карточке."],
        &["Esc — отмена", "яма и вода — один шаг отмены"],
    ),
    e(
        "tool.light",
        "Поставить источник света: фонарь, факел, свет из окна, уличный фонарь.",
        &["Выберите вид, яркость и дальность в карточке справа.", "Щёлкните по полу, стене или потолку — свет встанет там.", "Нужно выше или ниже — поставьте, потом тяните вертикальную стрелку."],
        &["Esc — хватит"],
    ),
    e(
        "world.panel",
        "Свет и настроение всей карты: день или ночь, луна, туман, небо, звуки места.",
        &["Откроется вкладка «Мир» справа.", "Выберите погоду плиткой — или настройте луну, туман и небо по отдельности."],
        &["Ctrl+Z — отменить изменение"],
    ),
    e(
        "mech.lever",
        "Кнопка или рычаг, который работает как выключатель: первое нажатие включает, второе выключает — и у каждого своё действие.",
        &[
            "Выберите блок и в карточке нажмите «Рычаг» — или «Кнопка» и потом «Вид: рычаг».",
            "«Нажимается: как выключатель» — появятся «Когда включили» и «Когда выключили».",
            "Для каждого — «Добавить действие…» и щелчок по вещи в окне: свет, огонь, дверь, сменяемое.",
            "«Показать движение» проиграет в окне, как рычаг повернётся.",
        ],
        &["игрок в игре нажимает E, глядя на рычаг"],
    ),
    e(
        "mech.acts",
        "Что кнопка, рычаг или зона делают с вещами: показать и спрятать модель, зажечь и потушить свет и огонь, запустить дым — сразу с несколькими вещами.",
        &[
            "Выберите кнопку, рычаг или зону; в «Что происходит» нажмите «Добавить действие…».",
            "Щёлкните в окне по вещи; с Shift — по нескольким, или «Ещё вещь…».",
            "Выберите, что сделать: «Показать», «Спрятать», «Зажечь», «Потушить», «Запустить»…",
            "Свет или огонь, который должен загораться только по кнопке: в его карточке «В начале игры: не горит».",
        ],
        &["строка читается как фраза: «Рычаг включили → Огонь 1: зажечь»", "× у строки — убрать действие"],
    ),
    e(
        "mech.swap",
        "Часть карты, которую кнопка или рычаг показывает и прячет целиком: стены, модели, свет и огонь. Вместо неё может быть видно другое — целая крепость вместо развалин.",
        &[
            "Выберите блоки и вещи; в карточке «Сменяемое» нажмите «Сделать сменяемым». Ещё части — «Добавить в …».",
            "«Показать в окне: когда спрятано» — и стройте на том же месте то, что видно вместо; на нём «Прятать вместо …».",
            "Кнопке или рычагу: «Добавить действие…», щелчок по любой части — «Показать», «Спрятать» или «Переключить».",
            "«В начале игры: видно / спрятано» — каким его увидит игрок при загрузке карты.",
        ],
        &["одна отмена убирает «Сменяемое» целиком", "показ в окне не меняет карту"],
    ),
    e(
        "mech.restore",
        "Разбитая стена, окно или ящик появляются снова целыми: через несколько секунд или когда нажмут кнопку.",
        &[
            "Выберите блок, в «Механизме» нажмите «Ломается».",
            "«Восстанавливается: через время» и число секунд — или «по кнопке».",
            "Для «по кнопке»: у кнопки или рычага «Добавить действие…», щелчок по разбиваемому — «Починить».",
        ],
        &["«Починить», пока оно цело, ничего не делает — второе не появится", "«никогда» убирает всё, что нужно для починки"],
    ),
    e(
        "mech.zones",
        "Зона, которая сама что-то делает с вошедшим: отнимает здоровье, выталкивает или переносит в другое место.",
        &[
            "Нарисуйте зону: «Строить» → «Блок», режим «зона», протяните по земле.",
            "В карточке зоны «Что делает»: «наносит урон», «выталкивает» или «переносит».",
            "Урон — сколько в секунду; толчок — сила и куда; перенос — «Точка прибытия — выбрать» и передвиньте её.",
            "Кнопка или рычаг может её «Включить» и «Выключить».",
        ],
        &["здоровье игрока — 100", "игрок окажется у точки прибытия лицом туда, куда она смотрит"],
    ),
    e(
        "mech.double",
        "Ворота или дверь из двух створок, которые открываются вместе: на петлях в разные стороны или разъезжаясь в стены.",
        &[
            "Выберите дверь и в карточке нажмите «Сделать двустворчатой» — или выберите блок и нажмите «Двустворчатая дверь».",
            "«Створки: на петлях / разъезжаются» — как они открываются; угол, скорость и замок общие для обеих.",
            "Щёлкните по любой створке в окне — выберутся обе; красные линии — петли.",
            "Кнопке или зоне хватит одного действия «Открыть»: откроются обе створки.",
        ],
        &["игрок нажимает E, глядя на любую створку, — открываются обе"],
    ),
    e(
        "mech.count",
        "Дверь, свет или что угодно срабатывает по счёту: когда нажаты все рычаги, или когда кнопку нажали несколько раз.",
        &[
            "Выберите то, что должно сработать, — например, ворота.",
            "В «По счёту» нажмите «Когда нажаты все…» и щёлкните в окне по каждой кнопке, рычагу или зоне, потом «Готово».",
            "Или «После нескольких нажатий…», щёлкните по кнопке и впишите, сколько раз.",
            "«Сбрасывать через … с» — не успели нажать всё за это время, счёт начнётся заново.",
        ],
        &["линии в окне ведут от каждой кнопки к тому, что откроется", "нажатая кнопка засчитана один раз"],
    ),
    e(
        "mech.spin",
        "Часть, которая крутится: вентилятор, колесо, мельница — всё время или по кнопке; или поворачивается на угол и останавливается, как вентиль или поворотный круг.",
        &[
            "Выберите блоки и нажмите «Крутится» или «Поворачивается».",
            "Вокруг вещи в окне — три кольца; щёлкните по кольцу, вокруг которого она должна крутиться.",
            "Скорость — в оборотах в минуту; «В начале игры: крутится / стоит».",
            "Кнопке или рычагу: «Добавить действие…» и щелчок по ней — «Запустить», «Остановить» или «Повернуть».",
        ],
        &["«Показать движение» проиграет вращение в окне"],
    ),
    e(
        "opt.heavy",
        "Что сильнее всего нагружает карту в игре и как это облегчить.",
        &["Соберите карту хотя бы черновиком — окно читает последнюю сборку.", "Откроется список тяжёлых мест, построек и моделей.", "«Показать» приведёт к месту, кнопка рядом предложит, как облегчить."],
        &["Esc — закрыть окно"],
    ),
    e(
        "opt.hidden",
        "Стороны блоков, которых игрок не увидит ни с какой точки, закрашиваются «пустотой»: игра их не рисует.",
        &["Нажмите — редактор сразу найдёт такие стороны и покажет их в панели справа.", "Стрелками в панели пройдите по ним, «Показать» приведёт камеру.", "«Закрасить» — одним шагом отмены."],
        &["Ctrl+Z — вернуть как было"],
    ),
    e(
        "opt.detail",
        "Мелкие блоки в стенах — ящики, ступени, балки — становятся деталью: выглядят так же, а карта считается проще.",
        &["Нажмите — редактор найдёт такие блоки и покажет их в панели справа.", "Снимите галочку с тех, что закрывают карту от пустоты.", "«Сделать деталью» — одним шагом отмены."],
        &["Ctrl+Z — вернуть как было"],
    ),
    e(
        "opt.portal",
        "Портал в двери: когда она закрыта, игра не рисует комнату за ней.",
        &["Нажмите — редактор найдёт двери, где портал можно поставить.", "Пройдите по ним в панели справа и поставьте портал кнопкой."],
        &["Ctrl+Z — убрать портал"],
    ),
    e(
        "opt.fade",
        "Мелкие модели без дальности получают её: вдали они пропадают, а не рисуются через всю карту.",
        &["Нажмите — редактор найдёт мелкие модели без дальности.", "В панели справа поставьте дальность всем или выбранным."],
        &["Ctrl+Z — вернуть как было"],
    ),
    e(
        "opt.cordon",
        "Рамка вокруг части карты: когда она включена, сборка берёт только то, что внутри, и закрывает рамку небом — быстро посмотреть одно место.",
        &["Нажмите и тяните по земле — рамка от угла до угла.", "Ручки на сторонах тяните — шире, уже, выше; круглая сверху переставляет рамку.", "«Собирать только внутри рамки» в панели справа включает и выключает её."],
        &["Esc — хватит править рамку"],
    ),
    e(
        "opt.limits",
        "Сколько карта уже взяла от пределов игры: грани, свет, вещи и другое.",
        &["Откроется окно со строкой на каждый предел.", "Красное — карта у самого предела, её надо облегчить, иначе она не соберётся."],
        &["Esc — закрыть окно"],
    ),
    e(
        "opt.stats",
        "Сколько чего стоит на карте: модели, блоки, свет.",
        &["Откроется окно со счётом: по видам, моделям, местам.", "Щелчок по строке покажет все такие вещи на карте."],
        &["Esc — закрыть окно"],
    ),
];

/// One line of the list: a tool of the strip, or its first tile.
#[derive(Clone, Copy)]
pub struct Item {
    pub id: &'static str,
    pub group: Option<Group>,
    pub cmd: Cmd,
    pub icon: Icon,
    pub label: &'static str,
    pub mode: Option<&'static str>,
}

impl Item {
    fn of(d: &'static ToolDef) -> Item {
        Item { id: d.id, group: Some(d.group), cmd: d.cmd, icon: d.icon, label: d.label, mode: d.mode }
    }
}

pub fn entry(id: &str) -> Option<&'static Entry> {
    ENTRIES.iter().find(|e| e.id == id)
}

/// Everything the list shows, in the strip's order.
pub fn items() -> Vec<Item> {
    let mut v = vec![Item { id: SELECT, group: None, cmd: Cmd::ToolSelect, icon: Icon::Select, label: "Двигать (Выбор)", mode: None }];
    // «Оптимизация» is not on the strip of «Всё», but its tools are still looked up here
    for g in Group::ALL.into_iter().chain([Group::Opt]) {
        v.extend(toolgroups::of(g).map(Item::of));
    }
    // mechanisms are made from the card of selected blocks, not with a tool of their own: «Показать» takes
    // the selecting tool
    v.extend(MECH_ITEMS.iter().map(|&(id, label, icon)| Item { id, group: Some(Group::Game), cmd: Cmd::ToolSelect, icon, label, mode: None }));
    v
}

/// Mechanisms in the «Справочник»: id, name, icon.
const MECH_ITEMS: &[(&str, &str, Icon)] = &[("mech.lever", "Рычаг и выключатель", Icon::MechLever), ("mech.acts", "Действия: показать, зажечь, запустить", Icon::Play), ("mech.swap", "Сменяемое: целое и разрушенное", Icon::MechSwap), ("mech.restore", "Ломается и восстанавливается", Icon::MechRestore), ("mech.zones", "Зоны: урон, толчок, перенос", Icon::MechZoneCarry), ("mech.double", "Двустворчатая дверь", Icon::MechDouble), ("mech.count", "По счёту: все рычаги или N нажатий", Icon::MechCount), ("mech.spin", "Крутится и поворачивается", Icon::MechSpin)];

/// The keys that take the tool: only a tool with a command of its own (the kinds of «Строить» share theirs).
fn take_keys(it: &Item, s: &Settings) -> String {
    if it.mode.is_some() {
        return String::new();
    }
    cmds::keys_text(it.cmd, s)
}

/// Lower-case words of the query, each cut to a stem so that «стены», «травы», «высоту» find «стена», «трава»,
/// «высота».
fn stems(q: &str) -> Vec<String> {
    q.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| {
            let n = w.chars().count();
            let keep = if n >= 7 { n - 2 } else if n >= 5 { n - 1 } else { n };
            w.chars().take(keep).collect()
        })
        .collect()
}

/// Whether the item's searchable text answers every word of the query.
fn hits(text: &str, words: &[String]) -> bool {
    words.iter().all(|w| text.contains(w.as_str()))
}

#[cfg(test)]
fn matches(it: &Item, q: &str) -> bool {
    hits(&search_text(it), &stems(q))
}

/// Everything the search looks through for one item, lower-cased.
fn search_text(it: &Item) -> String {
    let mut text = format!("{} {} {}", it.label, it.group.map_or("", |g| g.label()), cmds::def(it.cmd).words);
    if let Some(d) = toolgroups::def(it.id) {
        text.push(' ');
        text.push_str(d.hint);
    }
    if let Some(e) = entry(it.id) {
        text.push(' ');
        text.push_str(e.about);
        for s in e.steps.iter().chain(e.keys) {
            text.push(' ');
            text.push_str(s);
        }
    }
    text.to_lowercase()
}

#[derive(Default)]
pub struct GuideUi {
    pub query: String,
    /// The keys and icons part is shown instead of the tools.
    pub keys: bool,
    focus: bool,
    was_open: bool,
    /// Every item with its searchable text, made once.
    texts: Vec<(Item, String)>,
    /// The items the query finds, and the query they were found for.
    found: Vec<Item>,
    found_for: Option<String>,
}

impl GuideUi {
    fn found(&mut self) -> &[Item] {
        if self.texts.is_empty() {
            self.texts = items().into_iter().map(|it| (it, search_text(&it))).collect();
        }
        if self.found_for.as_deref() != Some(self.query.as_str()) {
            let words = stems(&self.query);
            self.found = self.texts.iter().filter(|(_, t)| hits(t, &words)).map(|(it, _)| *it).collect();
            self.found_for = Some(self.query.clone());
        }
        &self.found
    }
}

/// The window, on the start screen as well as over a map.
#[allow(clippy::too_many_arguments)]
pub fn system(
    mut contexts: EguiContexts,
    mut u: ResMut<UiState>,
    mut g: Local<GuideUi>,
    mut settings: ResMut<Settings>,
    session: Res<crate::app::Session>,
    loaded: Res<crate::Loaded>,
    ed: Option<Res<crate::editor::Editor>>,
    ents: Option<Res<crate::editor::Ents>>,
    mut actions: ResMut<crate::actions::Actions>,
) -> Result {
    let ctx = contexts.ctx_mut()?.clone();
    let u = &mut *u;
    if ctx.data_mut(|d| d.remove_temp::<bool>(egui::Id::new("wf_open_guide"))).unwrap_or(false) {
        u.help = true;
    }
    // opened on one tool's card (from the end of a lesson)
    if let Some(q) = ctx.data_mut(|d| d.remove_temp::<String>(egui::Id::new("wf_guide_query"))) {
        g.query = q;
        g.keys = false;
    }
    if !u.help {
        g.was_open = false;
        if actions.ui_report.is_object() {
            actions.ui_report["guide"] = serde_json::Value::Null;
        }
        return Ok(());
    }
    if !g.was_open {
        g.was_open = true;
        g.focus = true;
    }
    let ready = !session.start && loaded.done && ed.is_some();
    let (shown, took) = window(&ctx, u, &mut g, &settings, ready, ed.as_deref(), ents.as_deref());
    // «Простой» has no tile for this tool: it would be in hand with no button showing it
    if let Some(it) = took.filter(|it| settings.simple && !toolgroups::in_simple(it.id)) {
        settings.simple = false;
        actions.last_ui = Some(format!("«{}» есть только в полном виде — включён «Полный»", it.label));
    }
    if actions.ui_report.is_object() {
        actions.ui_report["guide"] = serde_json::json!({"query": g.query, "keys": g.keys, "shown": shown, "ready": ready});
        actions.ui_report["help"] = serde_json::json!(u.help);
    }
    Ok(())
}

/// Draws «Справочник»; returns the ids of the tools listed and the one «Показать» took.
fn window(ctx: &egui::Context, u: &mut UiState, g: &mut GuideUi, s: &Settings, ready: bool, ed: Option<&crate::editor::Editor>, ents: Option<&crate::editor::Ents>) -> (Vec<&'static str>, Option<Item>) {
    let work = if ready { theme::work_rect() } else { ctx.content_rect() };
    let w = (work.width() - 40.0).clamp(320.0, 760.0);
    let h = (work.height() - 40.0).max(240.0);
    let mut open = true;
    let mut lessons = false;
    let mut take: Option<Item> = None;
    let mut listed = Vec::new();
    let r = egui::Window::new("Справочник")
        .id(egui::Id::new("help"))
        .constrain_to(work)
        .collapsible(false)
        .resizable(false)
        .fixed_size(egui::vec2(w, h - 60.0))
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .open(&mut open)
        .show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                let field = egui::TextEdit::singleline(&mut g.query).hint_text("Найти: стена, трава, свет, высота…").desired_width((w - 330.0).max(180.0));
                let r = ui.add(field);
                theme::mark(ui.ctx(), "guide:search", r.rect);
                if std::mem::take(&mut g.focus) {
                    r.request_focus();
                }
                if r.changed() {
                    g.keys = false;
                }
                let b = ui.selectable_label(g.keys, "Клавиши и значки").on_hover_text("Все сочетания клавиш и что значат значки на карте");
                theme::mark(ui.ctx(), "guide:keys", b.rect);
                if b.clicked() {
                    g.keys = !g.keys;
                }
                let b = ui.button("Обучение по шагам").on_hover_text("Короткие уроки: каждый — одна вещь руками, на своей учебной карте");
                theme::mark(ui.ctx(), "help:lessons", b.rect);
                if b.clicked() {
                    ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new("wf_open_lessons"), true));
                    lessons = true;
                }
            });
            ui.add_space(4.0);
            let room = ui.available_height().max(120.0);
            if g.keys {
                windows::keys_and_icons(ui, &u.icons, ed, ents, s, room - 30.0);
                return;
            }
            let all: Vec<Item> = g.found().to_vec();
            if all.is_empty() {
                ui.label(theme::dim("Ничего не нашлось. Попробуйте другое слово: «дом», «дерево», «вода», «свет»."));
                return;
            }
            if !g.query.trim().is_empty() {
                ui.label(theme::faint(format!("Найдено: {}", all.len())));
            }
            let links = crate::lessons::links(ui.ctx());
            let list = egui::ScrollArea::vertical().id_salt("guide_list").max_height(room).auto_shrink([false, false]).show(ui, |ui| {
                let mut last: Option<Option<Group>> = None;
                for it in &all {
                    if last != Some(it.group) {
                        last = Some(it.group);
                        group_head(ui, u, it.group);
                    }
                    let lesson = links.iter().find(|(t, _, _)| t == it.id).map(|(_, id, title)| (id.as_str(), title.as_str()));
                    match card(ui, u, it, s, ready, lesson) {
                        Some(Pick::Take) => take = Some(*it),
                        Some(Pick::Lesson(id)) => {
                            crate::lessons::ask(ui.ctx(), &id);
                            lessons = true;
                        }
                        None => {}
                    }
                    listed.push(it.id);
                }
            });
            theme::mark(ui.ctx(), "guide:list", list.inner_rect);
        });
    if let Some(r) = &r {
        theme::mark(ctx, "guide:window", r.response.rect);
    }
    // with the search field in focus the key table never sees Esc; it has not been spent on a menu or the command search
    if ctx.input(|i| i.key_pressed(egui::Key::Escape)) && !u.esc_done && u.extra.palette.is_none() && u.extra.ctx.is_none() {
        open = false;
    }
    if let Some(it) = take {
        u.extra.cmds.push(it.cmd);
        u.tg.mode_req = it.mode;
        open = false;
    }
    if !open || lessons {
        u.help = false;
    }
    (listed, take)
}

fn group_head(ui: &mut egui::Ui, u: &UiState, g: Option<Group>) {
    ui.add_space(8.0);
    let (icon, title, about) = match g {
        Some(g) => (g.icon(), g.label(), g.about()),
        None => (Icon::Select, "Главное", "Выбрать и передвинуть то, что уже стоит"),
    };
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(egui::vec2(22.0, 22.0), egui::Sense::hover());
        icons::paint(ui.painter(), r, icon, theme::ACCENT, &u.icons);
        ui.label(egui::RichText::new(title).strong().size(16.0).color(theme::ACCENT));
        ui.label(theme::dim(about));
    });
    ui.add_space(2.0);
}

enum Pick {
    Take,
    Lesson(String),
}

/// One tool's card: «Показать» takes the tool, «Урок» starts the lesson about it.
fn card(ui: &mut egui::Ui, u: &UiState, it: &Item, s: &Settings, ready: bool, lesson: Option<(&str, &str)>) -> Option<Pick> {
    let e = entry(it.id)?;
    let mut show = false;
    let mut learn = None;
    let r = egui::Frame::new().fill(theme::SURFACE).corner_radius(theme::RADIUS).inner_margin(egui::Margin::same(8)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            let (r, _) = ui.allocate_exact_size(egui::vec2(32.0, 32.0), egui::Sense::hover());
            icons::paint(ui.painter(), r, it.icon, theme::TEXT, &u.icons);
            ui.vertical(|ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(it.label).strong().size(15.0));
                    let keys = take_keys(it, s);
                    if !keys.is_empty() {
                        ui.label(theme::faint(format!("клавиша {keys}")));
                    }
                });
                ui.add(egui::Label::new(egui::RichText::new(e.about).color(theme::TEXT)).wrap());
            });
        });
        // the steps, keys and the button in one column under the name, so wrapped lines keep the indent
        ui.horizontal_top(|ui| {
            ui.add_space(40.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 3.0;
                for (n, step) in e.steps.iter().enumerate() {
                    ui.horizontal_top(|ui| {
                        ui.label(egui::RichText::new(format!("{}.", n + 1)).color(theme::ACCENT));
                        ui.add(egui::Label::new(*step).wrap());
                    });
                }
                if !e.keys.is_empty() {
                    ui.add_space(2.0);
                    ui.add(egui::Label::new(theme::dim(e.keys.join(" · "))).wrap());
                }
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    let b = ui
                        .add_enabled(ready, egui::Button::new(egui::RichText::new("Показать").color(theme::TEXT)).fill(theme::ACCENT_BG).stroke(egui::Stroke::new(1.0, theme::ACCENT)))
                        .on_hover_text("Взять этот инструмент")
                        .on_disabled_hover_text("Сначала откройте или создайте карту");
                    theme::mark(ui.ctx(), format!("guide:show:{}", it.id), b.rect);
                    show = b.clicked();
                    if let Some((id, title)) = lesson {
                        let b = ui.button(format!("Урок: {title}")).on_hover_text("Пройти это руками за несколько минут, на своей учебной карте");
                        theme::mark(ui.ctx(), format!("guide:lesson:{}", it.id), b.rect);
                        if b.clicked() {
                            learn = Some(id.to_string());
                        }
                    }
                });
            });
        });
    });
    theme::mark(ui.ctx(), format!("guide:item:{}", it.id), r.response.rect);
    ui.add_space(4.0);
    match learn {
        Some(id) => Some(Pick::Lesson(id)),
        None => show.then_some(Pick::Take),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tool_has_words() {
        let missing: Vec<&str> = items().iter().filter(|it| entry(it.id).is_none()).map(|it| it.id).collect();
        assert!(missing.is_empty(), "tools without a «Справочник» entry: {missing:?}");
        let extra: Vec<&str> = ENTRIES.iter().filter(|e| !items().iter().any(|it| it.id == e.id)).map(|e| e.id).collect();
        assert!(extra.is_empty(), "entries for tools that are not on the strip: {extra:?}");
        for e in ENTRIES {
            assert!((2..=4).contains(&e.steps.len()) || e.id == "tool.figure", "{}: {} steps", e.id, e.steps.len());
            assert!(!e.about.is_empty());
        }
    }

    #[test]
    fn plain_words_find_tools() {
        let find = |q: &str| items().into_iter().filter(|it| matches(it, q)).map(|it| it.id).collect::<Vec<_>>();
        assert!(find("стены").contains(&"build.wall"));
        assert!(find("трава").contains(&"tool.foliage"));
        assert!(find("свет").contains(&"tool.light"));
        assert!(find("высота").contains(&"tool.block"));
        assert!(find("озеро").contains(&"water.create"));
        assert!(find("крыша").contains(&"build.roof"));
        assert!(find("ыыыы").is_empty());
    }

    #[test]
    fn simple_layout_tiles() {
        assert!(toolgroups::in_simple("tool.place"));
        assert!(toolgroups::in_simple(SELECT));
        assert!(!toolgroups::in_simple("tool.block"));
        // the sixth simple tool of «Вещи» goes behind «…» as well
        assert!(!toolgroups::in_simple("tool.measure"));
    }

    #[test]
    fn search_finds_from_the_cache() {
        let mut g = GuideUi { query: "крышу".into(), ..Default::default() };
        let ids: Vec<&str> = g.found().iter().map(|it| it.id).collect();
        assert!(ids.contains(&"build.roof"), "{ids:?}");
        g.query.clear();
        assert_eq!(g.found().len(), items().len());
    }
}
