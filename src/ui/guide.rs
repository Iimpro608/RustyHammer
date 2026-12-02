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
        &["Нажмите {mouse:left} по вещи — она выделится, справа появится её карточка.", "Зажмите {mouse:left} на вещи и тяните — она поедет по земле.", "Зажмите {mouse:left} на пустом месте и протяните рамку — выберется всё внутри.", "Нажмите {mouse:right} по вещи, не двигая мышь, — откроется меню именно для неё."],
        &["Shift + {mouse:left} — добавить или убрать из выбранного", "Alt + {mouse:drag} — тянуть копию", "Alt во время перетаскивания — выше или ниже", "Shift при перетаскивании — по прямой", "Ctrl — без привязки к сетке", "R — повернуть на 90°, Shift+R — на 45°", "{key:sel.duplicate}, сдвиньте или поверните копию — «Ещё так же» в карточке сделает ряд таких же; «Копии по кругу…» — вокруг точки, на которую нажмёте {mouse:left}", "«Расставить» → «Зеркально по высоте» — перевернуть выбранное вверх ногами на месте"],
    ),
    e(
        "tool.move",
        "Двигать выбранное только стрелками: точно вдоль одной оси или по земле, без рамки выбора.",
        &["Выберите вещь или блок.", "Зажмите {mouse:left} на цветной стрелке и тяните — вещь пойдёт вдоль неё; за синюю — вверх или вниз.", "Зажмите {mouse:left} на квадрате между стрелками и тяните — по земле или в стене."],
        &["Ctrl — без привязки к сетке", "Alt + {mouse:drag} — тянуть копию", "Esc или {mouse:right} — отменить перетаскивание"],
    ),
    e(
        "tool.rotate",
        "Повернуть, наклонить или завалить на бок выбранную вещь кольцами вокруг неё.",
        &["Выберите вещь.", "Зажмите {mouse:left} на кольце и тяните: одно кольцо поворачивает вокруг вертикали, два других наклоняют.", "Угол идёт шагами; число угла видно у мыши."],
        &["Ctrl — без шага, плавно", "Esc или {mouse:right} — отменить", "Alt + {mouse:left} по углу или по поверхности — повернуть вокруг этой точки (на ней жёлтый крестик); Esc — снова вокруг середины"],
    ),
    e(
        "tool.place",
        "Поставить на карту вещь из каталога: бочку, дерево, дом, забор — сколько угодно раз подряд.",
        &["Найдите вещь в каталоге справа и нажмите на неё.", "Наведите мышь на землю — призрак покажет, где она встанет.", "Нажмите {mouse:left} — вещь встанет; нажимайте дальше, чтобы ставить ещё.", "Нужно повыше — поставьте, потом зажмите {mouse:left} на стрелке над вещью и тяните вверх."],
        &["{mouse:wheel} или Z / X — повернуть", "R — на 90°, Shift+R — на 45°", "Ctrl — деталь набора не прилипает к соседним", "Esc — хватит"],
    ),
    e(
        "tool.scatter",
        "Кисть, которая раскладывает по земле выбранные модели вразброс: лес, траву, камни.",
        &["Отметьте одну или несколько моделей в каталоге справа.", "Зажмите {mouse:left} и ведите по земле.", "Радиус, плотность и разброс размера — в карточке кисти."],
        &["Ctrl + {mouse:wheel} — радиус кисти", "один мазок — один шаг отмены"],
    ),
    e(
        "tool.foliage",
        "Кисть растительности: рисует деревья, кусты и траву готовыми наборами, а «Заселить» — целую область.",
        &["Выберите набор в карточке или нажмите на растения в каталоге.", "Зажмите {mouse:left} и ведите по земле — растения ложатся по рельефу.", "Держите Shift и ведите так же — лишнее сотрётся.", "«Заселить область…» засаживает рамку, место, обведённое по точкам («По точкам»: {mouse:left} по каждому углу, {mouse:left} по первому — замкнуть), выделенную землю или всю карту."],
        &["{mouse:wheel} — размер кисти", "Shift — стирать", "Alt + {mouse:left} по растению — взять его модель в кисть или убрать"],
    ),
    e(
        "tool.erase",
        "Кисть, которая убирает с карты вещи выбранных видов: деревья, кусты, камни, мебель.",
        &["Отметьте в карточке, что стирать (деревья, растения, камни…).", "Зажмите {mouse:left} и ведите по земле."],
        &["Ctrl + {mouse:wheel} — радиус кисти", "один мазок — один шаг отмены"],
    ),
    e(
        "tool.measure",
        "Узнать расстояние и разницу высот между двумя точками, в единицах и метрах.",
        &["Нажмите {mouse:left} в первой точке.", "Нажмите {mouse:left} во второй — расстояние появится у линии и в карточке.", "Третье нажатие {mouse:left} начинает заново."],
        &["карту не меняет"],
    ),
    e(
        "tool.figure",
        "Поставить фигуру игрока ростом 1,4 м, чтобы прикинуть размер двери, стола или забора.",
        &["Нажмите {mouse:left} по земле — встанет фигура.", "«Убрать все фигуры» — в карточке."],
        &["в карту не пишется, только для глаза"],
    ),
    e(
        "tool.thing",
        "Поставить то, что работает в игре: точку появления игрока, звук, огонь, дым, пар, искры, свечение.",
        &["Выберите в карточке справа, что ставить.", "Для звука выберите в списке, что будет звучать.", "Нажмите {mouse:left} по месту на карте — вещь встанет там; нажимайте дальше, чтобы поставить ещё."],
        &["Z / X, R — на 90°, Shift+R — на 45° — повернуть", "{mouse:wheel} — повернуть точку появления", "Esc — хватит"],
    ),
    e(
        "build.room",
        "Комната одним движением: четыре стены, пол и потолок.",
        &["Зажмите {mouse:left} и протяните по земле прямоугольник — размер видно у мыши.", "Отпустите — комната готова.", "Стрелки на стенах сдвигают стену; высота и толщина — в карточке."],
        &["Ctrl — без привязки к сетке и углам", "Esc — шаг назад, потом выйти", "{key:edit.undo} — отменить постройку целиком"],
    ),
    e(
        "build.wall",
        "Стена или цепочка стен, которые сами сходятся в углах.",
        &["Зажмите {mouse:left} и тяните по земле — встанет одна стена.", "Или ставьте точки углов: {mouse:left} по каждому — получится цепочка стен.", "Закончить — {mouse:double}, Enter или {mouse:left} по первому углу: стены замкнутся."],
        &["Enter — закончить", "{mouse:right} — бросить цепочку", "Ctrl — без привязки", "Esc — шаг назад, потом выйти"],
    ),
    e(
        "build.floor",
        "Пол внутри стен или прямоугольный настил.",
        &["Нажмите {mouse:left} внутри построенных стен — пол ляжет на всю комнату.", "Или зажмите {mouse:left} и протяните прямоугольник — пол такого размера."],
        &["Ctrl — без привязки", "Esc — выйти"],
    ),
    e(
        "build.ceiling",
        "Потолок над комнатой — под верхом её стен.",
        &["Нажмите {mouse:left} внутри построенных стен — потолок закроет комнату.", "Или зажмите {mouse:left} и протяните прямоугольник."],
        &["Ctrl — без привязки", "Esc — выйти"],
    ),
    e(
        "build.opening",
        "Дверь, окно, арка или ворота в стене или в любом блоке; в полу и потолке — люк.",
        &["Выберите в карточке, что прорезать, и задайте ширину и высоту.", "Нажмите {mouse:left} по стене — проём появится там.", "Готовый проём можно сдвинуть: зажмите на нём {mouse:left} и тяните вдоль стены."],
        &["Delete — заделать проём под мышью", "Ctrl — без привязки"],
    ),
    e(
        "build.roof",
        "Крыша на стены комнаты; две комнаты буквой Г или Т получают одну общую крышу.",
        &["Выберите в карточке форму и уклон.", "Нажмите {mouse:left} по комнате — крыша встанет на её стены."],
        &["R — повернуть конёк", "Esc — выйти"],
    ),
    e(
        "build.stairs",
        "Прямая лестница на этаж или до порога двери.",
        &["Зажмите {mouse:left} там, где низ лестницы, и тяните к верху.", "Подъём и ширину выберите в карточке."],
        &["Ctrl — без привязки", "Esc — выйти"],
    ),
    e(
        "build.fence",
        "Ограда из жердей или частокол вдоль земли.",
        &["Зажмите {mouse:left} и тяните по земле — встанет прямой кусок.", "Или ставьте столбы: {mouse:left} по каждой точке; нажатие по первому столбу замыкает ограду.", "Вид, высота и калитка — в карточке."],
        &["Enter или Esc — хватит", "Ctrl — без привязки"],
    ),
    e(
        "build.found",
        "Каменный фундамент: основание, на которое потом встают стены.",
        &["Зажмите {mouse:left} и протяните прямоугольник по земле.", "Высоту над землёй выберите в карточке."],
        &["Ctrl — без привязки", "Esc — выйти"],
    ),
    e(
        "build.tower",
        "Башня: круглая, восьмигранная или квадратная.",
        &["Нажмите {mouse:left} в середине будущей башни.", "Не отпуская, тяните к краю — это её размер.", "Пол и площадка наверху — в карточке."],
        &["Ctrl — без привязки", "Esc — выйти"],
    ),
    e(
        "build.arch",
        "Отдельная арка на двух опорах — ворота или проход.",
        &["Зажмите {mouse:left} у одной опоры и тяните поперёк прохода к другой.", "Толщину опор выберите в карточке."],
        &["Ctrl — без привязки", "Esc — выйти"],
    ),
    e(
        "build.ramp",
        "Наклонный клин: пандус, откос, въезд.",
        &["Зажмите {mouse:left} внизу и тяните к верху.", "Подъём и ширину выберите в карточке."],
        &["Ctrl — без привязки", "Esc — выйти"],
    ),
    e(
        "build.edit",
        "Поправить готовую постройку: высоту, положение, концы стены.",
        &["Нажмите {mouse:left} по постройке.", "Зажмите {mouse:left} на маркере и тяните: верхний — высота, средний — сдвиг, крайние — концы.", "Числа можно поменять в карточке справа."],
        &["Delete — убрать эту часть", "Esc — выйти"],
    ),
    e(
        "tool.faces",
        "Поменять материал и текстуру отдельных граней: стены, пола, крыши.",
        &["Нажмите {mouse:left} по грани — она выделится.", "«Сменить…» в карточке — выбрать материал по картинке.", "Кнопки карточки двигают, поворачивают и подгоняют текстуру.", "«Кисть» — {mouse:left} или {mouse:drag} по граням — покрасить их; «Заменить везде на карте…» — один материал на другой во всей карте."],
        &["Shift + {mouse:left} — добавить грань", "Alt + {mouse:left} — пипетка: взять материал", "Esc — снять выбор"],
    ),
    e(
        "tool.block",
        "Новый блок по сетке: куб, клин, цилиндр, пирамида — основа своих построек.",
        &["Выберите форму и высоту в карточке справа.", "Зажмите {mouse:left} и тяните по земле — это основание блока.", "Отпустите кнопку — блок готов.", "Нужен выше или ниже — зажмите Alt и ведите мышь вверх-вниз: основание стоит, верх идёт за мышью."],
        &["Alt + мышь вверх-вниз — высота блока", "Ctrl с Alt — высота без шага", "Esc — хватит", "Блок любой формы — «По точкам» на карточке: {mouse:left} по каждому углу на земле, {mouse:left} по первому углу или Enter ставит блок; Backspace — убрать последний угол", "Точный размер — в карточке выбранного блока: ширина, глубина, высота, над землёй и поворот числами в метрах", "Цилиндр в игре выглядит гладким, без граней; круглая башня тоже"],
    ),
    e(
        "tool.vertex",
        "Менять форму блока: тянуть его углы и рёбра, делать скосы.",
        &["Нажмите {mouse:left} по блоку, чтобы выбрать его.", "Зажмите {mouse:left} на квадратике угла или точке на ребре и тяните по земле.", "С Alt тот же квадратик едет вверх или вниз."],
        &["Alt — вверх и вниз", "Esc — отменить перетаскивание"],
    ),
    e(
        "tool.clip",
        "Отрезать от блока часть по любой линии и под любым углом. Работает на любой грани, на нескольких блоках сразу и на блоках с проёмами.",
        &[
            "Выберите блок (Shift + {mouse:left} — добавить ещё) и нажмите на карточке «Отрезать по линии».",
            "Нажмите {mouse:left} на грани блока в начале и в конце линии — разрез пойдёт по ней прямо вглубь. Голубая и оранжевая — две будущие части.",
            "Ведите мышь вверх или вниз — разрез наклонится, шагом 15°, с Ctrl — свободно.",
            "Enter — разрезать и оставить обе части. Нажмите {mouse:left} по части — она уберётся, останется другая. {key:edit.undo} вернёт всё одним шагом.",
        ],
        &["Ctrl — без сетки", "{mouse:right} или Esc — начать линию заново"],
    ),
    e(
        "tool.bevel",
        "Срезать или скруглить угол блока вдоль ребра.",
        &[
            "Выберите блок и нажмите на карточке «Срезать угол».",
            "Наведите на ребро — оно подсветится жёлтым. Зажмите {mouse:left} и тяните поперёк грани: на сколько срезать.",
            "Отпустите — угол срежется. «Скруглить» на карточке делает скругление из нескольких граней, в игре оно гладкое.",
        ],
        &["Ctrl — без сетки", "{mouse:right} — отменить", "размер можно вписать на карточке и нажать «Срезать»"],
    ),
    e(
        "tool.hole",
        "Круглое, квадратное или арочное отверстие в блоке — насквозь или углублением.",
        &[
            "Выберите блок и нажмите на карточке «Отверстие…».",
            "Зажмите {mouse:left} в середине будущего отверстия на грани блока и тяните — у курсора виден размер.",
            "На карточке можно поправить форму, размер, глубину и число граней круга, затем «Вырезать отверстие».",
            "Стена перестроится ровными кусками без швов; {key:edit.undo} вернёт её одним шагом.",
        ],
        &["Ctrl — без сетки", "{mouse:right} или Esc — сбросить"],
    ),
    e(
        "tool.ladder",
        "Приставная лестница: игрок подходит к стене, жмёт «вперёд» и лезет вверх.",
        &["Наведите на низ стены, зажмите {mouse:left} и тяните вверх — зелёная лестница встанет вдоль неё.", "Оранжевая — лезть можно, но наверху тесно или некуда сойти; красная — так не выйдет.", "{mouse:left} по модели лестницы — подъём встанет прямо по ней."],
        &["Ctrl — без шага сетки", "{mouse:right} — бросить", "Esc — хватит"],
    ),
    e(
        "tool.decal",
        "Картинка на стену, пол или землю: знак, надпись, пятно, окно без проёма.",
        &[
            "Выберите картинку в карточке справа, поиск помогает; свои — в «Окна и свои картинки».",
            "Нажмите {mouse:left} по стене, полу или земле; не отпуская, потяните — так задаётся размер.",
            "Кружок над выбранной наклейкой поворачивает её.",
            "Картинку из браузера или снимок экрана можно вставить: скопируйте её и нажмите {key:edit.paste}.",
        ],
        &["{key:edit.paste} — картинка из буфера станет наклейкой", "Ctrl — без шага", "{key:edit.undo} — отменить", "Esc — хватит"],
    ),
    e(
        "tool.shapecut",
        "Вырезать в блоке форму: круглую дыру, окно, арку, люк или дыру своей формы по точкам — или оставить от блока только эту форму. Работает на любой грани блока: на стене, полу, потолке.",
        &[
            "Выберите блок, нажмите на его карточке «Вырезать форму…» и выберите форму. Для круга — гладкость: 8 — грубо, 32 — совсем круглый.",
            "Зажмите {mouse:left} в середине будущей дыры на грани блока и тяните — у курсора виден размер, он идёт по сетке. «По точкам» — ставьте углы: {mouse:left} по каждому; замкнуть — {mouse:left} по первой точке, Enter или {mouse:double}.",
            "Жёлтые линии покажут, на какие куски распадётся блок. На карточке выберите: «Вырезать дыру» — насквозь поперёк грани; «Оставить только это» — от блока останется только форма.",
            "Куски остаются одним целым: {mouse:left} по любому выбирает все, {key:edit.undo} возвращает блок одним шагом. Если форма заходит за край грани или слишком мала, карточка скажет, что поправить.",
        ],
        &["Ctrl — без сетки", "Backspace — убрать последнюю точку", "Enter — замкнуть точки", "{mouse:right} или Esc — сбросить форму, второй Esc — хватит"],
    ),
    e(
        "tool.terrain",
        "Лепить землю кистью: поднять холм, вырыть яму, сгладить, выровнять площадку, проложить тропу.",
        &["Выберите кисть в карточке: Поднять, Опустить, Сгладить, Выровнять…", "Зажмите {mouse:left} и ведите по земле.", "Размер кисти — {mouse:wheel}, сила — Shift + {mouse:wheel}; то же есть в карточке."],
        &["{mouse:wheel} — размер кисти", "Shift + {mouse:wheel} — сила", "Shift — сглаживать любой кистью", "Alt + {mouse:left} — взять высоту для «Выровнять»", "один мазок — один шаг отмены"],
    ),
    e(
        "terrain.paint",
        "Красить землю вторым слоем: трава, грязь, камень — плавно, как кистью.",
        &["Выберите в карточке, чем красить.", "Зажмите {mouse:left} и ведите по земле.", "«Авто-краска» сама покрасит склоны и низины."],
        &["{mouse:wheel} — размер кисти", "Alt + {mouse:left} — взять краску с земли", "один мазок — один шаг отмены"],
    ),
    e(
        "terrain.new",
        "Новый кусок земли, которую потом можно лепить и красить.",
        &["Выберите густоту сетки в карточке сверху.", "Зажмите {mouse:left} и протяните прямоугольник на земле.", "Если земля там уже есть, редактор спросит, заменить ли её."],
        &["Esc — отмена", "{key:edit.undo} — вернуть как было"],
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
        &["Задайте глубину в карточке сверху.", "Зажмите {mouse:left} и протяните прямоугольник на земле.", "Уровень воды потом можно поменять в её карточке."],
        &["Esc — отмена", "яма и вода — один шаг отмены"],
    ),
    e(
        "water.points",
        "Река, ручей или озеро любой формы: ставите точки по земле, редактор сам копает русло, кладёт воду и красит берег.",
        &[
            "Возьмите «Река по точкам» в группе «Земля», в карточке сверху задайте ширину, глубину и берег.",
            "Ставьте точки вдоль будущей реки: {mouse:left} по земле — у каждого отрезка видна его длина.",
            "Enter или {mouse:double} — река готова; {mouse:left} по первой точке — замкнуть контур, получится озеро.",
            "Потом нажмите {mouse:left} по воде: её точки снова видны — тащите их, и русло с водой пересоберутся.",
        ],
        &["Backspace — убрать последнюю точку", "{mouse:left} по линии — новая точка", "Esc — отмена", "русло, вода и берег — один шаг отмены"],
    ),
    e(
        "ground.flat_points",
        "Ровная площадка любой формы: под двор, дом или дорогу. Ставите углы — земля внутри становится плоской, края плавно сходят к склону.",
        &[
            "Возьмите «Площадка» в группе «Земля».",
            "Ставьте углы площадки: {mouse:left} по земле.",
            "{mouse:left} по первой точке или Enter — земля внутри выровняется по средней высоте.",
            "Нужна другая высота — снимите «средний по земле» и впишите свою.",
        ],
        &["Backspace — убрать последнюю точку", "Esc — отмена", "одна площадка — один шаг отмены"],
    ),
    e(
        "ground.road_points",
        "Дорога любой длины и с поворотами: ставите точки по земле, редактор сам кладёт полотно, выравнивает землю под ним и скругляет повороты.",
        &[
            "Возьмите «Дорога» в группе «Земля», в карточке сверху выберите ширину, покрытие (асфальт, грунт, булыжник, гравий) и края (бордюр или обочина).",
            "Ставьте точки, где пойдёт дорога: {mouse:left} по земле — у каждого отрезка видна его длина.",
            "Enter или {mouse:double} — дорога готова: на холме земля под ней станет ровной поперёк, края плавно сойдут к склону.",
            "Потом нажмите {mouse:left} по дороге: её точки снова видны — тащите их, и дорога с землёй пересоберутся. В карточке меняются ширина, покрытие и края.",
        ],
        &["Backspace — убрать последнюю точку", "{mouse:left} по линии — новая точка", "Esc — отмена", "дорога и земля под ней — один шаг отмены"],
    ),
    e(
        "build.fence_points",
        "Ограда с поворотами: ставите точки по земле, ограда идёт от точки к точке, углы сходятся сами.",
        &[
            "В «Строить → Ограда» выберите вид и высоту — по точкам берутся они же.",
            "Возьмите «Ограда по точкам» и ставьте точки, где она пойдёт: {mouse:left} по земле; у отрезков видна длина.",
            "Enter или {mouse:double} — построить; {mouse:left} по первой точке — замкнуть вокруг двора.",
        ],
        &["Backspace — убрать последнюю точку", "Esc — отмена", "вся ограда — один шаг отмены"],
    ),
    e(
        "tool.light",
        "Поставить источник света: фонарь, факел, свет из окна, уличный фонарь.",
        &["Выберите вид, яркость и дальность в карточке справа.", "Нажмите {mouse:left} по полу, стене или потолку — свет встанет там.", "Нужно выше или ниже — поставьте, потом зажмите {mouse:left} на вертикальной стрелке и тяните."],
        &["Esc — хватит"],
    ),
    e(
        "world.panel",
        "Свет и настроение всей карты: день или ночь, луна, туман, небо, звуки места.",
        &["Откроется вкладка «Мир» справа.", "Выберите погоду плиткой — или настройте луну, туман и небо по отдельности."],
        &["{key:edit.undo} — отменить изменение"],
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
        &["{key:edit.undo} — вернуть как было"],
    ),
    e(
        "opt.detail",
        "Мелкие блоки в стенах — ящики, ступени, балки — становятся деталью: выглядят так же, а карта считается проще.",
        &["Нажмите — редактор найдёт такие блоки и покажет их в панели справа.", "Снимите галочку с тех, что закрывают карту от пустоты.", "«Сделать деталью» — одним шагом отмены."],
        &["{key:edit.undo} — вернуть как было"],
    ),
    e(
        "opt.portal",
        "Портал в двери: когда она закрыта, игра не рисует комнату за ней.",
        &["Нажмите — редактор найдёт двери, где портал можно поставить.", "Пройдите по ним в панели справа и поставьте портал кнопкой."],
        &["{key:edit.undo} — убрать портал"],
    ),
    e(
        "opt.fade",
        "Мелкие модели без дальности получают её: вдали они пропадают, а не рисуются через всю карту.",
        &["Нажмите — редактор найдёт мелкие модели без дальности.", "В панели справа поставьте дальность всем или выбранным."],
        &["{key:edit.undo} — вернуть как было"],
    ),
    e(
        "opt.cordon",
        "Области сборки — коробки вокруг мест карты. Пока включена хоть одна, сборка берёт только то, что внутри них, и закрывает их небом — быстро проверить одно-два места.",
        &["{mouse:drag} по земле — появится область во всю высоту карты; ещё один прямоугольник — ещё одна область.", "Тяните квадратные ручки — сторона сдвинется; круглую — область переедет; треугольники — верх и низ.", "В панели справа у каждой области — имя, галочка, «Показать» и «Убрать»; «Собирать всю карту» выключает все разом."],
        &["Esc — отменить рисование, ещё раз Esc — готово", "{key:edit.undo} — вернуть как было"],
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
        &["Откроется окно со счётом: по видам, моделям, местам.", "Нажмите на строку — покажутся все такие вещи на карте."],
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
    v
}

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
        text.push_str(&cmds::fill(d.hint));
    }
    if let Some(e) = entry(it.id) {
        text.push(' ');
        text.push_str(e.about);
        for s in e.steps.iter().chain(e.keys) {
            text.push(' ');
            text.push_str(&cmds::fill(s));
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
                ui.add(egui::Label::new(egui::RichText::new(cmds::fill(e.about)).color(theme::TEXT)).wrap());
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
                        ui.add(egui::Label::new(cmds::fill(step)).wrap());
                    });
                }
                if !e.keys.is_empty() {
                    ui.add_space(2.0);
                    ui.add(egui::Label::new(theme::dim(cmds::fill(&e.keys.join(" · ")))).wrap());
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
