//! Kinds of things on the map for the layer switches, the entity list and the eraser.

use serde::{Deserialize, Serialize};

use crate::catalog::Catalog;
use crate::doc::Ent;
use crate::scene;

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize, PartialOrd, Ord)]
#[serde(rename_all = "snake_case")]
pub enum Layer {
    Trees,
    Plants,
    Rocks,
    Buildings,
    Furniture,
    Lights,
    Other,
    Brushes,
    Water,
}

impl Layer {
    pub const ALL: [Layer; 9] =
        [Layer::Trees, Layer::Plants, Layer::Rocks, Layer::Buildings, Layer::Furniture, Layer::Lights, Layer::Other, Layer::Brushes, Layer::Water];

    pub fn label(self) -> &'static str {
        match self {
            Layer::Trees => "Деревья",
            Layer::Plants => "Кусты и трава",
            Layer::Rocks => "Камни",
            Layer::Buildings => "Постройки-пропы",
            Layer::Furniture => "Мебель и утварь",
            Layer::Lights => "Свет",
            Layer::Other => "Прочие сущности",
            Layer::Brushes => "Блоки мира",
            Layer::Water => "Вода",
        }
    }

    pub fn code(self) -> &'static str {
        match self {
            Layer::Trees => "trees",
            Layer::Plants => "plants",
            Layer::Rocks => "rocks",
            Layer::Buildings => "buildings",
            Layer::Furniture => "furniture",
            Layer::Lights => "lights",
            Layer::Other => "other",
            Layer::Brushes => "brushes",
            Layer::Water => "water",
        }
    }

    pub fn from_code(s: &str) -> Option<Layer> {
        Layer::ALL.into_iter().find(|l| l.code() == s)
    }

    /// Layers that hold point entities (the eraser and the list work on these).
    pub fn is_entity_layer(self) -> bool {
        !matches!(self, Layer::Brushes | Layer::Water)
    }

    /// Trees and plants fade with distance when the fade is on.
    pub fn is_foliage(self) -> bool {
        matches!(self, Layer::Trees | Layer::Plants)
    }
}

fn by_cat(cat: &str) -> Option<Layer> {
    Some(match cat {
        "tree" | "stump" => Layer::Trees,
        "plant" => Layer::Plants,
        "rock" => Layer::Rocks,
        "build" | "grave" | "sky3d" => Layer::Buildings,
        "furn" | "camp" | "ware" | "paper" | "gear" | "light" => Layer::Furniture,
        _ => return None,
    })
}

fn by_name(path: &str) -> Layer {
    let name = path.rsplit('/').next().unwrap_or(path);
    let has = |keys: &[&str]| keys.iter().any(|k| name.contains(k) || path.contains(&format!("/{k}")));
    if has(&["bush", "shrub", "fern", "grass", "flower", "hedge", "ivy", "reed", "weed", "bulrush", "plant"]) {
        Layer::Plants
    } else if crate::editor::looks_like_foliage(path) {
        Layer::Trees
    } else if has(&["rock", "stone", "cliff", "boulder"]) {
        Layer::Rocks
    } else {
        Layer::Other
    }
}

/// Layer of a point entity: props by their catalogue row (or the model name), lights by class.
pub fn of(e: &Ent, cat: Option<&Catalog>) -> Layer {
    if let Some(m) = scene::prop_model(e) {
        if let Some(l) = cat.and_then(|c| c.item(&m)).and_then(|i| by_cat(&i.cat)) {
            return l;
        }
        return by_name(&m);
    }
    let c = e.class().to_ascii_lowercase();
    if c.starts_with("light") && c != "light_environment" {
        Layer::Lights
    } else {
        Layer::Other
    }
}

/// World geometry: water by material name, everything else is the brush layer.
pub fn of_world(material: &str) -> Layer {
    let m = material.to_ascii_lowercase();
    if m.contains("water") || m.contains("liquid") { Layer::Water } else { Layer::Brushes }
}
