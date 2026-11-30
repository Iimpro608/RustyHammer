//! Models every Garry's Mod install has (its own archives and the Half-Life 2 / Counter-Strike: Source content it
//! ships in sourceengine/), with Russian names. The catalogue always offers them, so a new map and the lessons work
//! without any pack. One the mounted content lacks is hidden like any other model without a file.

/// Pack name of these models in the catalogue.
pub const PACK: &str = "stock";
pub const PACK_TITLE: &str = "Стандартные модели игры";

/// (path, name, catalogue category).
pub const MODELS: &[(&str, &str, &str)] = &[
    // мебель
    ("models/props_c17/furnituretable001a.mdl", "Стол круглый", "furn"),
    ("models/props_c17/furnituretable002a.mdl", "Стол деревянный", "furn"),
    ("models/props_c17/furnituretable003a.mdl", "Стол маленький", "furn"),
    ("models/props_wasteland/cafeteria_table001a.mdl", "Стол длинный", "furn"),
    ("models/props_forest/table_shed.mdl", "Верстак", "furn"),
    ("models/props_interiors/furniture_desk01a.mdl", "Письменный стол", "furn"),
    ("models/props_c17/furniturechair001a.mdl", "Стул деревянный", "furn"),
    ("models/props_c17/chair02a.mdl", "Стул", "furn"),
    ("models/props_c17/chair_stool01a.mdl", "Табурет", "furn"),
    ("models/props_interiors/furniture_chair01a.mdl", "Стул мягкий", "furn"),
    ("models/props_c17/furniturearmchair001a.mdl", "Кресло", "furn"),
    ("models/props_c17/furniturecouch001a.mdl", "Диван", "furn"),
    ("models/props_interiors/furniture_couch02a.mdl", "Диван старый", "furn"),
    ("models/props_c17/bench01a.mdl", "Скамья", "furn"),
    ("models/props_wasteland/cafeteria_bench001a.mdl", "Скамья длинная", "furn"),
    ("models/props_trainstation/benchoutdoor01a.mdl", "Скамейка уличная", "furn"),
    ("models/props_c17/furniturebed001a.mdl", "Кровать", "furn"),
    ("models/props_forest/bunkbed.mdl", "Кровать двухъярусная", "furn"),
    ("models/props_c17/furnituremattress001a.mdl", "Матрас", "furn"),
    ("models/props_c17/furnitureshelf001a.mdl", "Полка", "furn"),
    ("models/props_c17/shelfunit01a.mdl", "Стеллаж", "furn"),
    ("models/props_wasteland/kitchen_shelf001a.mdl", "Стеллаж кухонный", "furn"),
    ("models/props_c17/furniturecupboard001a.mdl", "Шкафчик настенный", "furn"),
    ("models/props_c17/furnituredresser001a.mdl", "Комод высокий", "furn"),
    ("models/props_c17/furnituredrawer001a.mdl", "Комод", "furn"),
    ("models/props_interiors/furniture_cabinetdrawer01a.mdl", "Тумбочка", "furn"),
    ("models/props_interiors/furniture_vanity01a.mdl", "Туалетный столик", "furn"),
    ("models/props_c17/furniturefireplace001a.mdl", "Камин", "furn"),
    ("models/props_c17/furniturestove001a.mdl", "Печь кухонная", "furn"),
    ("models/props_forest/stove01.mdl", "Печка-буржуйка", "furn"),
    ("models/props_c17/furnituresink001a.mdl", "Раковина", "furn"),
    ("models/props_c17/furniturebathtub001a.mdl", "Ванна", "furn"),
    // бочки, ящики, утварь
    ("models/props_c17/oildrum001.mdl", "Бочка железная", "ware"),
    ("models/props_c17/woodbarrel001.mdl", "Бочка деревянная", "ware"),
    ("models/props_borealis/bluebarrel001.mdl", "Бочка синяя", "ware"),
    ("models/props_junk/wood_crate001a.mdl", "Ящик деревянный", "ware"),
    ("models/props_junk/wood_crate002a.mdl", "Ящик деревянный длинный", "ware"),
    ("models/props_junk/plasticcrate01a.mdl", "Ящик пластиковый", "ware"),
    ("models/props_junk/wood_pallet001a.mdl", "Поддон", "ware"),
    ("models/props_junk/metalbucket01a.mdl", "Ведро", "ware"),
    ("models/props_junk/plasticbucket001a.mdl", "Ведро пластиковое", "ware"),
    ("models/props_junk/pushcart01a.mdl", "Тележка", "camp"),
    // свет
    ("models/props_c17/lamppost03a_off.mdl", "Фонарный столб", "light"),
    ("models/props_c17/lamp_standard_off01.mdl", "Торшер", "light"),
    ("models/props_interiors/furniture_lamp01a.mdl", "Лампа настольная", "light"),
    ("models/props_lab/desklamp01.mdl", "Лампа рабочая", "light"),
    ("models/props_c17/lampshade001a.mdl", "Абажур", "light"),
    ("models/props_c17/light_cagelight01_off.mdl", "Лампа в решётке", "light"),
    ("models/props_wasteland/prison_lamp001a.mdl", "Лампа подвесная", "light"),
    ("models/props_forest/light_outdoor.mdl", "Фонарь на стену", "light"),
    ("models/props_c17/light_floodlight02_off.mdl", "Прожектор", "light"),
    // заборы и ограды
    ("models/props_wasteland/wood_fence01a.mdl", "Забор деревянный", "build"),
    ("models/props_wasteland/wood_fence02a.mdl", "Забор из досок", "build"),
    ("models/props_forest/fence_trail_128.mdl", "Ограда жердевая короткая", "build"),
    ("models/props_forest/fence_trail_256.mdl", "Ограда жердевая", "build"),
    ("models/props_forest/fence_border_256.mdl", "Ограда низкая", "build"),
    ("models/props_c17/fence01a.mdl", "Забор сетчатый", "build"),
    ("models/props_c17/fence02a.mdl", "Забор сетчатый высокий", "build"),
    ("models/props_wasteland/exterior_fence001a.mdl", "Забор металлический", "build"),
    ("models/props_c17/door_fence01.mdl", "Калитка", "build"),
    ("models/props_c17/streetsign001c.mdl", "Указатель", "camp"),
    // деревья
    ("models/props_foliage/oak_tree01.mdl", "Дуб", "tree"),
    ("models/props_foliage/tree_deciduous_01a.mdl", "Дерево лиственное", "tree"),
    ("models/props_foliage/tree_deciduous_02a.mdl", "Дерево лиственное раскидистое", "tree"),
    ("models/props_foliage/tree_deciduous_03a.mdl", "Дерево лиственное тонкое", "tree"),
    ("models/props_foliage/tree_poplar_01.mdl", "Тополь", "tree"),
    ("models/props_foliage/tree_springers_01a.mdl", "Дерево молодое", "tree"),
    ("models/props_foliage/tree_pine04.mdl", "Сосна", "tree"),
    ("models/props_foliage/tree_pine05.mdl", "Сосна высокая", "tree"),
    ("models/props_foliage/tree_pine06.mdl", "Сосна молодая", "tree"),
    ("models/props_foliage/tree_pine_large.mdl", "Ель большая", "tree"),
    ("models/props_foliage/tree_cliff_01a.mdl", "Дерево на скале", "tree"),
    ("models/props_foliage/tree_dead01.mdl", "Сухое дерево", "tree"),
    ("models/props_foliage/tree_dead03.mdl", "Сухое дерево кривое", "tree"),
    ("models/props_foliage/tree_dry01.mdl", "Засохшее дерево", "tree"),
    // кусты и трава
    ("models/props_foliage/bush2.mdl", "Куст", "plant"),
    ("models/props_foliage/shrub_01a.mdl", "Кустарник", "plant"),
    ("models/props_foliage/shrub_small.mdl", "Кустик", "plant"),
    ("models/props_foliage/hedge_128.mdl", "Живая изгородь", "plant"),
    ("models/props_foliage/ferns01.mdl", "Папоротник", "plant"),
    ("models/props_foliage/fern01.mdl", "Папоротник одиночный", "plant"),
    ("models/props_foliage/grass_cluster01.mdl", "Трава", "plant"),
    ("models/props_foliage/grass_cluster02.mdl", "Трава густая", "plant"),
    ("models/props_foliage/small_cattails.mdl", "Камыш", "plant"),
    // пни и брёвна
    ("models/props_foliage/tree_stump01.mdl", "Пень", "stump"),
    ("models/props_foliage/fallentree01.mdl", "Упавшее дерево", "stump"),
    ("models/props_foliage/fallentree_dry01.mdl", "Упавшее сухое дерево", "stump"),
    ("models/props_forest/log.mdl", "Бревно", "stump"),
    ("models/props_forest/sawmill_logs.mdl", "Штабель брёвен", "stump"),
    ("models/props_foliage/tree_slice01.mdl", "Чурбак", "stump"),
    // камни
    ("models/props_foliage/rock_forest01.mdl", "Камень лесной", "rock"),
    ("models/props_foliage/rock_forest02.mdl", "Камень лесной плоский", "rock"),
    ("models/props_foliage/forestrock_cluster01.mdl", "Камни россыпью", "rock"),
    ("models/props_foliage/forestrock_single01.mdl", "Валун", "rock"),
    ("models/props_wasteland/rockgranite02a.mdl", "Гранитная глыба", "rock"),
    ("models/props_wasteland/rockgranite03a.mdl", "Гранитный камень", "rock"),
    ("models/props_wasteland/rockcliff01b.mdl", "Скала", "rock"),
    ("models/props_wasteland/rockcliff_cluster01a.mdl", "Скалы грядой", "rock"),
    ("models/props_junk/rock001a.mdl", "Камешек", "rock"),
];

/// Trees, bushes and grass for the foliage brush and «Заселить» on a map that has none of its own.
pub const FOREST: &[&str] = &[
    "models/props_foliage/tree_deciduous_01a.mdl",
    "models/props_foliage/tree_deciduous_02a.mdl",
    "models/props_foliage/tree_pine06.mdl",
    "models/props_foliage/tree_pine04.mdl",
    "models/props_foliage/tree_pine05.mdl",
    "models/props_foliage/tree_poplar_01.mdl",
];
pub const BUSHES: &[&str] = &[
    "models/props_foliage/bush2.mdl",
    "models/props_foliage/shrub_01a.mdl",
    "models/props_foliage/shrub_small.mdl",
    "models/props_foliage/ferns01.mdl",
];
pub const GRASS: &[&str] = &[
    "models/props_foliage/grass_cluster01.mdl",
    "models/props_foliage/grass_cluster02.mdl",
    "models/props_foliage/fern01.mdl",
    "models/props_foliage/small_cattails.mdl",
];
// the brushes lay prop_static: models with prop_data and no allowstatic (rock_forest01, rock001a) would be
// removed by vbsp, so they stay out of these sets
pub const ROCKS: &[&str] = &[
    "models/props_foliage/forestrock_single01.mdl",
    "models/props_foliage/forestrock_cluster01.mdl",
    "models/props_wasteland/rockgranite02a.mdl",
    "models/props_wasteland/rockgranite03a.mdl",
];

pub fn name(path: &str) -> Option<&'static str> {
    MODELS.iter().find(|m| m.0 == path).map(|m| m.1)
}

#[cfg(test)]
mod tests {
    #[test]
    fn sets_are_listed_and_unique() {
        let mut seen = std::collections::HashSet::new();
        for (p, n, c) in super::MODELS {
            assert!(seen.insert(*p), "{p} twice");
            assert!(p.starts_with("models/") && p.ends_with(".mdl") && *p == p.to_ascii_lowercase(), "{p}");
            assert!(!n.is_empty() && !c.is_empty());
        }
        for p in super::FOREST.iter().chain(super::BUSHES).chain(super::GRASS).chain(super::ROCKS) {
            assert!(seen.contains(p), "{p} is not in MODELS");
        }
    }
}
