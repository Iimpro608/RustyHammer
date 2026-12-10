//! Automatic "what is this" tags for catalogue models: kind, a more precise Russian noun, materials,
//! size class and a few properties. Computed once on a worker thread and kept in `tags.json`;
//! the owner's corrections live in prefs and win over the automatic result.
//!
//! Tag ids are the icon ids of the tag (`kind_tree`, `mat_wood`, `size_large`, `flag_static`).

use std::collections::{BTreeSet, HashMap};
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::vfs::Vfs;

/// Bump when the rules change so cached tags are recomputed.
pub const VERSION: u32 = 7;

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct Auto {
    pub tags: Vec<String>,
    /// Precise noun ("бочка", "меч"), when the name says it.
    #[serde(default)]
    pub noun: String,
    /// What the material guess came from, for the hover card.
    #[serde(default)]
    pub surfaceprop: String,
    #[serde(default)]
    pub skins: u32,
    /// Words of the textures it uses, for the search («bark», «leaf»).
    #[serde(default)]
    pub look: Vec<String>,
    /// Height from the model's own box, units; 0 when it has none.
    #[serde(default)]
    pub tall: f32,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Fix {
    #[serde(default)]
    pub add: BTreeSet<String>,
    #[serde(default)]
    pub remove: BTreeSet<String>,
}

pub struct Input {
    pub path: String,
    pub cat: String,
    pub static_prop: bool,
    pub lo: [f32; 3],
    pub hi: [f32; 3],
}

#[derive(Serialize, Deserialize, Default)]
pub struct Cache {
    pub version: u32,
    pub items: HashMap<String, Auto>,
}

pub const GROUPS: [(&str, &str); 4] = [("kind_", "Вид"), ("mat_", "Материал"), ("size_", "Размер"), ("flag_", "Свойства")];

/// Groups where a model has exactly one tag.
pub fn single(group: &str) -> bool {
    group == "kind_" || group == "size_"
}

pub fn group_of(tag: &str) -> &'static str {
    GROUPS.iter().find(|(p, _)| tag.starts_with(p)).map(|(p, _)| *p).unwrap_or("")
}

pub fn label(tag: &str) -> String {
    match crate::icons::Icon::from_id(tag) {
        Some(i) => i.meaning().split(" (").next().unwrap_or("").to_string(),
        None => tag.to_string(),
    }
}

/// Every tag the interface offers, in display order.
pub fn all_tags() -> Vec<&'static str> {
    crate::icons::Icon::ALL.iter().map(|i| i.id()).filter(|id| !group_of(id).is_empty()).collect()
}

fn kind_of_cat(cat: &str) -> Option<&'static str> {
    Some(match cat {
        "tree" => "kind_tree",
        "stump" => "kind_stump",
        "plant" => "kind_plant",
        "rock" => "kind_rock",
        "build" => "kind_building",
        "furn" => "kind_furniture",
        "ware" => "kind_ware",
        "gear" => "kind_gear",
        "light" => "kind_light",
        "grave" => "kind_grave",
        "camp" => "kind_camp",
        "paper" => "kind_paper",
        _ => return None,
    })
}

/// (keys, noun, kind). Keys match a whole name token, its plural, or the start of a long token.
const NOUNS: &[(&[&str], &str, &str)] = &[
    // glued words whose first half would otherwise win ("wall" in "wallfern")
    (&["wallfern", "wallferns", "wallplant", "wallivy"], "трава", "kind_plant"),
    (&["armorholder", "armorstand", "armourstand", "weaponrack", "weaponholder", "mannequin"], "стойка", "kind_furniture"),
    (&["corpse", "corpses", "burntcorpse", "burntcorpses", "carcass"], "труп", "kind_grave"),
    (&["barrel", "keg", "cask"], "бочка", "kind_ware"),
    (&["crate", "box"], "ящик", "kind_ware"),
    (&["chest", "chestbig", "chestsmall"], "сундук", "kind_furniture"),
    (&["trough"], "корыто", "kind_ware"),
    (&["bucket", "pail"], "ведро", "kind_ware"),
    (&["sack", "bag", "itse"], "мешок", "kind_ware"),
    (&["basket"], "корзина", "kind_ware"),
    (&["jug", "pitcher", "amphora", "vase", "urn"], "кувшин", "kind_ware"),
    (&["bottle", "flask"], "бутыль", "kind_ware"),
    (&["cup", "mug", "goblet", "tankard", "chalice"], "кружка", "kind_ware"),
    (&["plate", "dish"], "тарелка", "kind_ware"),
    (&["bowl"], "миска", "kind_ware"),
    (&["pan", "panfull", "cauldron", "kettle"], "котёл", "kind_ware"),
    (&["pot"], "горшок", "kind_ware"),
    (&["itfo", "bread", "cheese", "apple", "meat", "mutton", "fish", "ham", "sausage", "food", "carrot", "cabbage"], "еда", "kind_ware"),
    (&["itpo", "potion", "elixir"], "зелье", "kind_ware"),
    (&["table", "desk"], "стол", "kind_furniture"),
    (&["chair", "stool", "throne"], "стул", "kind_furniture"),
    (&["bench"], "скамья", "kind_furniture"),
    (&["bed", "bedroll", "cot"], "кровать", "kind_furniture"),
    (&["shelf", "shelves", "rack"], "полка", "kind_furniture"),
    (&["cabinet", "cabinets", "cupboard", "wardrobe", "dresser"], "шкаф", "kind_furniture"),
    (&["fireplace", "hearth", "oven", "stove", "furnace", "kiln"], "очаг", "kind_furniture"),
    (&["anvil"], "наковальня", "kind_furniture"),
    (&["forge"], "горн", "kind_furniture"),
    (&["door", "doorframe", "gate"], "дверь", "kind_building"),
    (&["window", "shutter"], "окно", "kind_building"),
    (&["fence", "palisade", "railing"], "забор", "kind_building"),
    (&["wall", "smallwall", "walls"], "стена", "kind_building"),
    (&["roof"], "крыша", "kind_building"),
    (&["house", "farmhouse", "hut", "cottage", "shack", "barn", "home"], "дом", "kind_building"),
    (&["tower"], "башня", "kind_building"),
    (&["bridge"], "мост", "kind_building"),
    (&["stair", "stairs", "steps"], "лестница", "kind_building"),
    (&["ladder"], "приставная лестница", "kind_building"),
    (&["pillar", "column"], "колонна", "kind_building"),
    (&["arch"], "арка", "kind_building"),
    (&["ruin", "ruins", "rubble", "debris"], "руины", "kind_building"),
    (&["plank", "planks", "squareplanks", "board", "boards"], "доски", "kind_building"),
    (&["beam", "beams"], "балка", "kind_building"),
    (&["well"], "колодец", "kind_building"),
    (&["statue", "statuechunk", "bust", "decorativehead"], "статуя", "kind_building"),
    (&["altar", "shrine"], "алтарь", "kind_building"),
    (&["boat", "ship", "rowboat"], "лодка", "kind_camp"),
    (&["cart", "wagon", "carriage"], "телега", "kind_camp"),
    (&["wheel"], "колесо", "kind_camp"),
    (&["tent"], "шатёр", "kind_camp"),
    (&["banner", "flag"], "знамя", "kind_camp"),
    (&["sign", "signpost", "stonesignpost"], "указатель", "kind_camp"),
    (&["cage"], "клетка", "kind_camp"),
    (&["gallows", "pillory", "stocks"], "виселица", "kind_camp"),
    (&["haystack", "hay", "bale"], "сено", "kind_plant"),
    (&["candle"], "свеча", "kind_light"),
    (&["torch", "itlstorch"], "факел", "kind_light"),
    (&["lantern"], "фонарь", "kind_light"),
    (&["lamp", "chandelier"], "лампа", "kind_light"),
    (&["brazier"], "жаровня", "kind_light"),
    (&["campfire", "bonfire", "fire"], "костёр", "kind_light"),
    (&["sword", "blade"], "меч", "kind_gear"),
    (&["axe", "hatchet"], "топор", "kind_gear"),
    (&["mace", "hammer", "club"], "булава", "kind_gear"),
    (&["staff", "magestaff"], "посох", "kind_gear"),
    (&["spear", "halberd", "pike"], "копьё", "kind_gear"),
    (&["bow", "crossbow", "itrw"], "лук", "kind_gear"),
    (&["arrow", "bolt"], "стрела", "kind_gear"),
    (&["shield"], "щит", "kind_gear"),
    (&["itmw"], "оружие", "kind_gear"),
    (&["helmet", "helm"], "шлем", "kind_gear"),
    (&["armor", "armour", "itar", "cuirass"], "доспех", "kind_gear"),
    (&["itam", "amulet", "necklace"], "амулет", "kind_gear"),
    (&["itri", "ring"], "кольцо", "kind_gear"),
    (&["itru", "rune"], "руна", "kind_gear"),
    (&["itke", "key"], "ключ", "kind_gear"),
    (&["tool", "tools", "pickaxe", "shovel", "scythe", "sickle", "rake", "pitchfork", "saw", "tongs"], "инструмент", "kind_gear"),
    (&["itat", "trophy", "heart", "claw", "fur", "pelt"], "трофей", "kind_gear"),
    (&["itmi", "quartz", "pearl", "darkpearl", "gem", "nugget", "quicksilver", "coin", "coins", "gold"], "ценность", "kind_ware"),
    (&["book", "books", "tome"], "книга", "kind_paper"),
    (&["scroll", "itsc", "itwr", "letter", "map"], "свиток", "kind_paper"),
    (&["paper", "papers", "note", "photograph"], "бумага", "kind_paper"),
    (&["pine", "spruce", "fir", "conifer"], "ель", "kind_tree"),
    (&["oak"], "дуб", "kind_tree"),
    (&["birch"], "берёза", "kind_tree"),
    (&["aspen"], "осина", "kind_tree"),
    (&["willow", "elm", "maple", "beech", "hawthorn", "appleorchard", "orchard"], "лиственное дерево", "kind_tree"),
    (&["tree", "trees"], "дерево", "kind_tree"),
    (&["stump"], "пень", "kind_stump"),
    (&["log", "logs", "trunk", "driftwood", "branch", "root", "roots"], "бревно", "kind_stump"),
    (&["bush", "bushes", "shrub", "hedge", "psibushes"], "куст", "kind_plant"),
    (&["grass", "wheat", "reed", "reeds", "fern", "ferns", "farn", "weed"], "трава", "kind_plant"),
    (&["flower", "flowers", "rose"], "цветок", "kind_plant"),
    (&["mushroom", "mushrooms", "shroom", "fungus"], "гриб", "kind_plant"),
    (&["ivy", "vine", "vines", "moss"], "плющ", "kind_plant"),
    (&["itpl", "herb", "herbs", "plant", "plants"], "растение", "kind_plant"),
    (&["cliff", "cliffs"], "скала", "kind_rock"),
    (&["rock", "rocks", "stone", "stones", "boulder", "pebble"], "камень", "kind_rock"),
    (&["grave", "gravestone", "tombstone", "tomb", "headstone"], "могила", "kind_grave"),
    (&["cross"], "крест", "kind_grave"),
    (&["coffin", "sarcophagus"], "гроб", "kind_grave"),
    (&["skull", "ramskull"], "череп", "kind_grave"),
    (&["skeleton", "draugr", "deaddraugr"], "скелет", "kind_grave"),
    (&["bone", "bones", "ribcage", "hipbone", "legbone", "armbone"], "кость", "kind_grave"),
    (&["carving", "carvings"], "резьба", "kind_rock"),
];

fn surface_mat(sp: &str) -> Option<&'static str> {
    let s = sp.to_ascii_lowercase();
    let has = |k: &str| s.contains(k);
    Some(if has("wood") || has("plank") || has("crate") || has("ladder") {
        "mat_wood"
    } else if has("metal") || has("chain") || has("canister") || has("grenade") || has("roller") || has("popcan") || has("paintcan") {
        "mat_metal"
    } else if has("concrete") || has("rock") || has("stone") || has("brick") || has("boulder") || has("gravel") || has("plaster") || has("marble") {
        "mat_stone"
    } else if has("flesh") || has("zombie") || has("alien") {
        "mat_flesh"
    } else if has("bone") {
        "mat_bone"
    } else if has("glass") || has("ice") {
        "mat_glass"
    } else if has("pottery") || has("ceramic") || has("tile") || has("porcelain") {
        "mat_ceramic"
    } else if has("cloth") || has("carpet") || has("fabric") || has("rubber") || has("upholster") {
        "mat_cloth"
    } else if has("leather") {
        "mat_leather"
    } else if has("paper") || has("cardboard") {
        "mat_paper"
    } else if has("foliage") || has("grass") || has("hay") || has("straw") || has("watermelon") {
        "mat_plant"
    } else if has("dirt") || has("sand") || has("mud") || has("soil") {
        "mat_earth"
    } else if has("wax") {
        "mat_wax"
    } else {
        return None;
    })
}

/// Keys matched inside texture and model names (substring, since texture names glue words together).
const MAT_WORDS: &[(&str, &[&str])] = &[
    ("mat_wood", &["wood", "plank", "bark", "timber", "beam", "lumber", "oak", "pine", "birch", "crate", "barrel"]),
    ("mat_metal", &["metal", "iron", "steel", "rust", "chain", "bronze", "copper", "brass", "silver", "gold", "nail", "rivet"]),
    ("mat_stone", &["stone", "rock", "brick", "cobble", "marble", "cliff", "granite", "masonry", "boulder", "slate", "concrete", "plaster"]),
    ("mat_cloth", &["cloth", "fabric", "canvas", "linen", "wool", "tent", "banner", "flag", "burlap", "sack", "carpet", "curtain", "rope", "rugs"]),
    ("mat_leather", &["leather", "hide", "pelt", "furs"]),
    ("mat_bone", &["bone", "skull", "skeleton", "ribcage"]),
    ("mat_plant", &["leaf", "leaves", "grass", "straw", "hay", "moss", "flower", "bush", "foliage", "thatch", "vine", "fern", "ivy", "needle", "wheat", "reed", "hedge"]),
    ("mat_glass", &["glass", "crystal", "bottle"]),
    ("mat_ceramic", &["clay", "ceramic", "terracotta", "pottery", "porcelain", "tile"]),
    ("mat_earth", &["dirt", "mud", "soil", "sand", "ground"]),
    ("mat_paper", &["paper", "parchment", "book", "scroll", "page", "letter"]),
    ("mat_wax", &["wax", "candle"]),
];

/// Lowercase alphabetic words of a name: digits and separators split; trailing variant letters stay.
pub fn tokens(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut prev_lower = false;
    for ch in s.chars() {
        if ch.is_ascii_alphabetic() {
            // camelCase boundary
            if ch.is_ascii_uppercase() && prev_lower && !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
            prev_lower = ch.is_ascii_lowercase();
            cur.push(ch.to_ascii_lowercase());
        } else {
            prev_lower = false;
            if !cur.is_empty() {
                out.push(std::mem::take(&mut cur));
            }
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn key_hits(tok: &str, key: &str) -> bool {
    tok == key
        || tok.strip_suffix('s').is_some_and(|t| t == key)
        || tok.strip_suffix("es").is_some_and(|t| t == key)
        || (key.len() >= 4 && tok.len() > key.len() + 2 && tok.starts_with(key))
}

/// What a noun is usually made of, when neither the model nor its textures say.
fn noun_mat(noun: &str) -> Option<&'static str> {
    Some(match noun {
        "бочка" | "ящик" | "сундук" | "корыто" | "ведро" | "корзина" | "стол" | "стул" | "скамья" | "кровать" | "полка" | "шкаф" | "дверь" | "окно" | "забор"
        | "доски" | "балка" | "лодка" | "телега" | "колесо" | "приставная лестница" | "лук" | "стрела" | "посох" | "стойка" | "виселица" | "факел" | "ель" | "дуб"
        | "берёза" | "осина" | "яблоня" | "лиственное дерево" | "дерево" | "пень" | "бревно" | "гроб" => "mat_wood",
        "меч" | "топор" | "булава" | "копьё" | "щит" | "шлем" | "доспех" | "инструмент" | "ключ" | "кольцо" | "амулет" | "котёл" | "наковальня" | "фонарь" | "лампа"
        | "жаровня" | "клетка" | "ценность" | "оружие" => "mat_metal",
        "стена" | "башня" | "колонна" | "арка" | "руины" | "колодец" | "статуя" | "алтарь" | "могила" | "очаг" | "горн" | "скала" | "камень" | "резьба" | "лестница"
        | "указатель" => "mat_stone",
        "череп" | "скелет" | "кость" => "mat_bone",
        "труп" => "mat_flesh",
        "кружка" | "кувшин" | "тарелка" | "миска" | "горшок" => "mat_ceramic",
        "бутыль" | "зелье" => "mat_glass",
        "книга" | "свиток" | "бумага" => "mat_paper",
        "мешок" | "шатёр" | "знамя" => "mat_cloth",
        "трофей" => "mat_leather",
        "свеча" => "mat_wax",
        "сено" | "куст" | "трава" | "цветок" | "гриб" | "плющ" | "растение" | "еда" => "mat_plant",
        _ => return None,
    })
}

/// Precise noun and its kind from a model path: the file name decides first, then the folders.
pub fn noun_of(path: &str) -> Option<(&'static str, &'static str)> {
    noun_where(path).map(|n| (n.0, n.1))
}

/// As `noun_of`, plus whether the file name itself said it (true) or only a folder did.
fn noun_where(path: &str) -> Option<(&'static str, &'static str, bool)> {
    let file = path.rsplit('/').next().unwrap_or(path).trim_end_matches(".mdl");
    let dirs: Vec<&str> = path.split('/').collect();
    let mut groups: Vec<Vec<String>> = vec![tokens(file)];
    if dirs.len() > 2 {
        groups.push(dirs[1..dirs.len() - 1].iter().flat_map(|d| tokens(d)).collect());
    }
    // Gothic item codes (itmw, itar, itmi…) only say what an item roughly is: real words go first
    let code = |k: &str| k.len() == 4 && k.starts_with("it");
    for (g, toks) in groups.into_iter().enumerate() {
        // "apple" is food, but an apple tree is a tree (ac_appletree01, ah_apple_tree_single001, appleorchard02)
        let treeish = toks.iter().any(|t| t.ends_with("tree") || t.ends_with("trees") || t.contains("orchard"));
        if treeish && toks.iter().any(|t| t.starts_with("apple")) {
            return Some(("яблоня", "kind_tree", g == 0));
        }
        for codes in [false, true] {
            // the earliest dictionary entry wins over later ones, so specific nouns sit above generic ones
            for (keys, noun, kind) in NOUNS {
                if treeish && *noun == "еда" {
                    continue;
                }
                if toks.iter().any(|t| keys.iter().any(|k| code(k) == codes && key_hits(t, k))) {
                    return Some((noun, kind, g == 0));
                }
            }
        }
    }
    None
}

fn cstr(b: &[u8], at: usize) -> Option<String> {
    let s = b.get(at..)?;
    let end = s.iter().position(|&c| c == 0)?;
    std::str::from_utf8(&s[..end]).ok().map(|x| x.to_string())
}

fn i32le(b: &[u8], o: usize) -> Option<i32> {
    b.get(o..o + 4).map(|x| i32::from_le_bytes([x[0], x[1], x[2], x[3]]))
}

pub struct MdlInfo {
    pub surfaceprop: String,
    pub textures: Vec<String>,
    pub skins: u32,
    /// Height of the hull, else of the view box (z is up in Source).
    pub tall: f32,
}

/// The few studiohdr fields the tagger needs, read straight from the header.
pub fn mdl_info(b: &[u8]) -> Option<MdlInfo> {
    if b.get(0..4) != Some(b"IDST") {
        return None;
    }
    let numtex = i32le(b, 204)?.clamp(0, 256) as usize;
    let texidx = i32le(b, 208)? as usize;
    let skins = i32le(b, 224)?.max(0) as u32;
    let sp = i32le(b, 308)?;
    let surfaceprop = if sp > 0 { cstr(b, sp as usize).unwrap_or_default() } else { String::new() };
    let mut textures = Vec::new();
    for k in 0..numtex {
        let base = texidx + k * 64;
        if let Some(off) = i32le(b, base) {
            if let Some(n) = cstr(b, (base as i64 + off as i64).max(0) as usize) {
                textures.push(n.to_ascii_lowercase());
            }
        }
    }
    let f32le = |o: usize| i32le(b, o).map(|v| f32::from_bits(v as u32)).filter(|v| v.is_finite()).unwrap_or(0.0);
    let hull = f32le(124) - f32le(112);
    let view = f32le(148) - f32le(136);
    let tall = if hull > 0.5 { hull } else { view.max(0.0) };
    Some(MdlInfo { surfaceprop, textures, skins, tall })
}

/// `"surfaceprop" "wood"` from the text section of a .phy.
fn phy_surfaceprop(b: &[u8]) -> Option<String> {
    let t = String::from_utf8_lossy(b);
    let at = t.find("\"surfaceprop\"")?;
    let rest = &t[at + 13..];
    let q1 = rest.find('"')?;
    let q2 = rest[q1 + 1..].find('"')?;
    Some(rest[q1 + 1..q1 + 1 + q2].to_string())
}

pub fn size_tag(lo: [f32; 3], hi: [f32; 3]) -> Option<&'static str> {
    let d = (0..3).map(|k| hi[k] - lo[k]).fold(0.0f32, f32::max);
    if !(d > 0.0) {
        return None;
    }
    Some(if d < 24.0 {
        "size_tiny"
    } else if d < 96.0 {
        "size_medium"
    } else if d < 384.0 {
        "size_large"
    } else {
        "size_huge"
    })
}

pub fn tag_one(vfs: &Vfs, it: &Input) -> Auto {
    let mut a = Auto::default();
    let mut tags: Vec<String> = Vec::new();
    let found = noun_where(&it.path);
    let noun = found.map(|n| (n.0, n.1));
    // a noun in the file name knows better than the pack's catalogue row (a wall filed under wares)
    let kind = match found {
        Some((_, k, true)) => Some(k),
        _ => None,
    }
    .or_else(|| kind_of_cat(&it.cat))
    .or_else(|| noun.map(|n| n.1))
    .unwrap_or("kind_other");
    tags.push(kind.to_string());
    if let Some((n, _)) = noun {
        a.noun = n.to_string();
    }

    let mut mats: Vec<&'static str> = Vec::new();
    let mdl = vfs.read(&it.path).and_then(|b| mdl_info(&b));
    let phy_path = format!("{}.phy", it.path.trim_end_matches(".mdl"));
    let phy = vfs.read(&phy_path);
    let mut sp = mdl.as_ref().map(|m| m.surfaceprop.clone()).unwrap_or_default();
    if sp.is_empty() || sp.eq_ignore_ascii_case("default") {
        if let Some(p) = phy.as_deref().and_then(phy_surfaceprop) {
            sp = p;
        }
    }
    if let Some(m) = surface_mat(&sp) {
        mats.push(m);
    }
    a.surfaceprop = sp;
    // texture names, counted, plus the model name itself
    let mut score: HashMap<&'static str, u32> = HashMap::new();
    let mut names: Vec<String> = mdl.as_ref().map(|m| m.textures.clone()).unwrap_or_default();
    names.push(it.path.rsplit('/').next().unwrap_or("").to_string());
    for n in &names {
        let toks = tokens(n);
        // short keys hide inside unrelated words ("tile" in "textile"), so they must start a word
        let hit = |k: &str| if k.len() <= 4 { toks.iter().any(|t| t.starts_with(k)) } else { n.contains(k) };
        for (mat, keys) in MAT_WORDS {
            if keys.iter().any(|k| hit(k)) {
                *score.entry(mat).or_insert(0) += 1;
            }
        }
    }
    let mut ranked: Vec<(&'static str, u32)> = score.into_iter().collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    for (m, _) in ranked {
        if !mats.contains(&m) && mats.len() < 3 {
            mats.push(m);
        }
    }
    let nm = noun.and_then(|n| noun_mat(n.0));
    // bones carry whatever surfaceprop the pack gave them (often concrete)
    if nm == Some("mat_bone") || nm == Some("mat_flesh") {
        mats.retain(|m| *m != "mat_stone" && *m != "mat_metal");
        mats.retain(|m| Some(*m) != nm);
        mats.insert(0, nm.unwrap());
    }
    // packs mark plants as wood so they sound right when hit
    if kind == "kind_plant" {
        mats.retain(|m| !matches!(*m, "mat_wood" | "mat_bone" | "mat_metal"));
        if !mats.contains(&"mat_plant") {
            mats.insert(0, "mat_plant");
        }
    }
    if mats.is_empty() {
        if let Some(m) = nm {
            mats.push(m);
        }
    }
    // nature kinds without any hint are what they look like
    if mats.is_empty() {
        match kind {
            "kind_tree" | "kind_stump" => mats.push("mat_wood"),
            "kind_plant" => mats.push("mat_plant"),
            "kind_rock" => mats.push("mat_stone"),
            _ => {}
        }
    }
    tags.extend(mats.iter().map(|m| m.to_string()));

    if let Some(s) = size_tag(it.lo, it.hi) {
        tags.push(s.to_string());
    }
    tags.push(if it.static_prop { "flag_static" } else { "flag_dynamic" }.to_string());
    a.skins = mdl.as_ref().map(|m| m.skins).unwrap_or(0);
    a.tall = mdl.as_ref().map(|m| m.tall).filter(|h| *h < 100_000.0).unwrap_or(0.0);
    if let Some(m) = &mdl {
        for t in m.textures.iter().flat_map(|n| tokens(n.rsplit('/').next().unwrap_or(n))) {
            if t.len() >= 3 && !a.look.contains(&t) && a.look.len() < 16 {
                a.look.push(t);
            }
        }
    }
    if a.skins > 1 {
        tags.push("flag_skins".into());
    }
    if phy.is_some() {
        tags.push("flag_collision".into());
    }
    if kind == "kind_light" || matches!(a.noun.as_str(), "свеча" | "факел" | "фонарь" | "лампа" | "жаровня" | "костёр") {
        tags.push("flag_light_source".into());
    }
    a.tags = tags;
    a
}

/// Tags for every input, reusing a cache that has the same rule version.
pub fn run(vfs: &Vfs, inputs: &[Input], cache_file: &Path) -> (HashMap<String, Auto>, usize) {
    let mut cache: Cache = std::fs::read_to_string(cache_file).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
    if cache.version != VERSION {
        cache = Cache { version: VERSION, items: HashMap::new() };
    }
    let mut fresh = 0;
    for it in inputs {
        if !cache.items.contains_key(&it.path) {
            cache.items.insert(it.path.clone(), tag_one(vfs, it));
            fresh += 1;
        }
    }
    if fresh > 0 {
        let tmp = cache_file.with_extension("tmp");
        if std::fs::write(&tmp, serde_json::to_string(&cache).unwrap_or_default()).is_ok() {
            let _ = std::fs::rename(&tmp, cache_file);
        }
    }
    (cache.items, fresh)
}

/// Automatic tags with the owner's fix applied. Adding a kind or size replaces the automatic one.
pub fn effective(auto: Option<&Auto>, fix: Option<&Fix>, on_map: bool) -> Vec<String> {
    let mut v: Vec<String> = auto.map(|a| a.tags.clone()).unwrap_or_default();
    if let Some(f) = fix {
        v.retain(|t| !f.remove.contains(t));
        for t in &f.add {
            let g = group_of(t);
            if single(g) {
                v.retain(|x| group_of(x) != g);
            }
            if !v.contains(t) {
                v.push(t.clone());
            }
        }
    }
    if on_map {
        v.push("flag_on_map".into());
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nouns() {
        assert_eq!(noun_of("models/batrexus/gothic/shared/static/dt_crate_v1.mdl").unwrap().0, "ящик");
        assert_eq!(noun_of("models/props_farm/axe01.mdl").unwrap().0, "топор");
        assert_eq!(noun_of("models/batrexus/gothic/g2/static/itmw_045_1h_mace_04.mdl").unwrap().0, "булава");
        assert_eq!(noun_of("models/skyrimznalecc/lantern.mdl").unwrap().0, "фонарь");
        assert_eq!(noun_of("models/widowsfield/trees_gl/tree_pine05.mdl").unwrap().0, "ель");
        assert_eq!(noun_of("models/props_farm/ah_rect_hay_bale_lg001.mdl").unwrap().0, "сено");
        // "pot" must not swallow "potion"
        assert_eq!(noun_of("models/x/itpo_potion_01.mdl").unwrap().0, "зелье");
        // a real word beats the Gothic item code
        assert_eq!(noun_of("models/batrexus/gothic/g1/static/itar_scroll_20.mdl").unwrap().0, "свиток");
        assert_eq!(noun_of("models/niridious/props/structures/stone_furnace.mdl").unwrap().0, "очаг");
        assert_eq!(noun_of("models/batrexus/gothic/shared/static/oc_weapon_armorholder.mdl").unwrap().0, "стойка");
        assert_eq!(noun_of("models/skyrimznalecc/generic_burntcorpse2.mdl").unwrap().0, "труп");
        assert_eq!(noun_where("models/x/ow_misc_burned_wall_01.mdl").map(|n| (n.1, n.2)), Some(("kind_building", true)));
        assert_eq!(noun_mat("инструмент"), Some("mat_metal"));
        assert_eq!(noun_of("models/batrexus/gothic/g2/static/addon_plants_wallfern_03_468p.mdl").unwrap().1, "kind_plant");
        for p in ["models/props_foliage/ac_appletree01.mdl", "models/props_foliage/ah_apple_tree_single001.mdl", "models/props_foliage/appleorchard02.mdl"] {
            assert_eq!(noun_of(p), Some(("яблоня", "kind_tree")), "{p}");
        }
        assert_eq!(noun_of("models/x/apple01.mdl").unwrap().0, "еда");
    }

    #[test]
    fn camel_and_digits() {
        assert_eq!(tokens("WoodBarrel01_big"), vec!["wood", "barrel", "big"]);
    }

    #[test]
    fn sizes() {
        assert_eq!(size_tag([-5.0; 3], [5.0; 3]), Some("size_tiny"));
        assert_eq!(size_tag([-40.0; 3], [40.0; 3]), Some("size_medium"));
        assert_eq!(size_tag([-60.0; 3], [60.0; 3]), Some("size_large"));
    }

    #[test]
    fn fix_replaces_kind() {
        let a = Auto { tags: vec!["kind_other".into(), "mat_wood".into()], ..Default::default() };
        let mut f = Fix::default();
        f.add.insert("kind_ware".into());
        f.remove.insert("mat_wood".into());
        assert_eq!(effective(Some(&a), Some(&f), false), vec!["kind_ware".to_string()]);
    }
}
