use std::sync::OnceLock;

use super::*;

fn d() -> &'static Dict {
    static D: OnceLock<Dict> = OnceLock::new();
    D.get_or_init(|| Dict::parse(BUILTIN))
}

fn model(path: &str, title: &str, tags: &[&str]) -> Meaning {
    let tags: Vec<String> = tags.iter().map(|t| t.to_string()).collect();
    d().meaning(&Facts { path, title, tags: &tags, ..Default::default() })
}

/// Tier of every word of `q` (AND): the worst one, None when a word does not match.
fn tier(m: &Meaning, q: &str) -> Option<u8> {
    let q = Query::new(q, d());
    q.words.iter().map(|w| d().tier(m, w).map(|t| t.0)).try_fold(0u8, |a, t| t.map(|t| a.max(t)))
}

/// Real paths of this machine's catalogue (stock HL2 / GMod, workshop packs, the Gothic and Witcher sets).
const OAK: &str = "models/props_foliage/oak_tree01.mdl";
const PINE: &str = "models/props_foliage/tree_pine04.mdl";
const EFT_PINE: &str = "models/eft/tree/pine01.mdl";
const TANNE: &str = "models/batrexus/gothic/g2/phys/nw_nature_tanne_100p.mdl";
const PALM: &str = "models/batrexus/gothic/g2/phys/addon_plants_palm_bend_01_199p.mdl";
const ASH: &str = "models/props_foliage/ah_ash_tree_small001.mdl";
const STUMP: &str = "models/batrexus/gothic/g2/phys/nw_nature_baumstumpf_02_115p.mdl";
const BARREL: &str = "models/batrexus/gothic/shared/phys/oc_barrel_v1.mdl";
const CRATE: &str = "models/props_junk/wood_crate001a.mdl";
const TABLE: &str = "models/props_c17/furnituretable001a.mdl";
const TRASH: &str = "models/props_trainstation/trashcan_indoor001a.mdl";
const SAW: &str = "models/batrexus/gothic/g2/phys/baumsaege_1.mdl";

#[test]
fn a_word_finds_trees_by_any_name() {
    for p in [OAK, PINE, EFT_PINE, TANNE, PALM, ASH] {
        let m = model(p, "", &[]);
        assert!(tier(&m, "дерево").is_some_and(|t| t <= 5), "дерево → {p}");
        assert!(tier(&m, "tree").is_some(), "tree → {p}");
        assert!(tier(&m, "baum").is_some(), "baum → {p}");
        assert!(tier(&m, "árbol").is_some(), "árbol → {p}");
    }
    // a Russian title answers an English word, and the kind the tagger gave answers too
    assert!(tier(&model("models/x/a01.mdl", "дерево лиственное", &[]), "tree").is_some_and(|t| t <= 2));
    assert!(tier(&model("models/x/a01.mdl", "", &["kind_tree"]), "tree").is_some_and(|t| t <= 2));
    assert!(tier(&model("models/x/a01.mdl", "", &["kind_tree"]), "дерево").is_some_and(|t| t <= 2));
}

#[test]
fn kinds_are_found_under_their_kind_not_the_other_way() {
    let oak = model(OAK, "", &[]);
    assert!(tier(&oak, "дуб").is_some_and(|t| t <= 2));
    assert!(tier(&oak, "eiche").is_some());
    // «сосна» is a pine, not every tree
    assert!(tier(&model(PINE, "", &[]), "сосна").is_some());
    assert!(tier(&oak, "сосна").is_none());
    assert!(tier(&model(TANNE, "", &[]), "пихта").is_some());
    // a saw with «baum» glued in front is a saw
    let saw = model(SAW, "", &[]);
    assert!(tier(&saw, "пила").is_some_and(|t| t <= 2));
    assert!(tier(&saw, "дерево").is_none_or(|t| t >= 7), "{:?}", tier(&saw, "дерево"));
    assert!(tier(&model(STUMP, "", &[]), "пень").is_some_and(|t| t <= 2));
}

#[test]
fn barrel_both_ways() {
    let b = model(BARREL, "", &[]);
    assert!(tier(&b, "бочка").is_some_and(|t| t <= 2));
    assert!(tier(&b, "бочки").is_some());
    assert!(tier(&b, "бочек").is_some());
    assert!(tier(&b, "fass").is_some());
    let ru = model("models/x/bt.mdl", "бочка", &[]);
    assert!(tier(&ru, "barrel").is_some_and(|t| t <= 2));
    assert!(tier(&ru, "barrels").is_some());
    assert!(tier(&model(CRATE, "", &[]), "ящик").is_some_and(|t| t <= 2));
    assert!(tier(&model(TABLE, "", &[]), "стол").is_some_and(|t| t <= 2));
}

#[test]
fn word_forms() {
    for (a, b) in [("дерево", "деревья"), ("дерево", "деревьев"), ("дерево", "дерева"), ("бочка", "бочек"), ("мешок", "мешка"), ("стул", "стулья"), ("дверь", "двери"), ("ель", "ели"), ("ёлка", "елки")] {
        assert_eq!(key(&norm(a)), key(&norm(b)), "{a} / {b}");
    }
    for (a, b) in [("стол", "столб"), ("дуб", "дубль"), ("бочка", "тумбочка"), ("дерево", "деревянный")] {
        assert_ne!(key(&norm(a)), key(&norm(b)), "{a} / {b}");
    }
    for (a, b) in [("trees", "tree"), ("boxes", "box"), ("benches", "bench"), ("berries", "berry")] {
        assert_eq!(key(a), key(b));
    }
    assert_eq!(key("glass"), "glass");
    assert_eq!(key("bus"), "bus");
}

#[test]
fn other_layout_and_latin_letters() {
    let tree = model(OAK, "", &[]);
    assert!(tier(&tree, "lthtdj").is_some(), "lthtdj is дерево typed in the English layout");
    let b = model(BARREL, "", &[]);
    assert!(tier(&b, ",jxrf").is_some());
    assert!(tier(&b, "bochka").is_some());
    assert!(tier(&model("models/x/bt.mdl", "бочка", &[]), "ифккуд").is_some(), "barrel typed in the Russian layout");
    assert_eq!(QWord::new("lthtdj", d()).read_as.as_deref(), Some("lthtdj = дерево"));
}

#[test]
fn typos_and_unfinished_words() {
    let b = model(BARREL, "", &[]);
    assert!(tier(&b, "barel").is_some());
    assert!(tier(&model(OAK, "", &[]), "дервео").is_some());
    // short words are not guessed at: «дуб» is not a typo of anything
    assert!(tier(&model("models/x/dubl.mdl", "дубль", &[]), "дуб").is_none());
    // while typing, «дере» already shows trees, after everything that has the letters
    assert!(tier(&model(OAK, "", &[]), "дере").is_some_and(|t| t >= 10));
}

#[test]
fn several_words_narrow() {
    let big = model("models/harvest/tree/tree_big.mdl", "", &[]);
    let small = model("models/harvest/tree/tree_small.mdl", "", &[]);
    assert!(tier(&big, "дерево большое").is_some());
    assert!(tier(&small, "дерево большое").is_none());
    let wood_barrel = model(BARREL, "", &["kind_ware", "mat_wood"]);
    let iron_barrel = model("models/props_c17/oildrum001.mdl", "", &["kind_ware", "mat_metal"]);
    assert!(tier(&wood_barrel, "бочка деревянная").is_some());
    assert!(tier(&iron_barrel, "бочка деревянная").is_none());
    assert!(tier(&iron_barrel, "бочка").is_some());
}

#[test]
fn rank_order() {
    let exact = model("models/x/tree01.mdl", "", &[]);
    let other = model("models/x/baum01.mdl", "", &[]);
    let kind = model("models/x/oak01.mdl", "", &[]);
    let folder = model("models/eft/tree/xyz01.mdl", "", &[]);
    let t = |m: &Meaning| tier(m, "tree").unwrap();
    // the word itself in the file name, then the same thing in another language, then a folder, then a kind of it
    assert_eq!((t(&exact), t(&other), t(&folder), t(&kind)), (0, 2, 3, 4));
    assert_eq!((tier(&other, "дерево"), tier(&folder, "дерево"), tier(&kind, "дерево")), (Some(2), Some(3), Some(4)));
    // a pine file is a direct hit for «сосна», a narrower one for «дерево»
    let pine = model(EFT_PINE, "", &[]);
    assert!(tier(&pine, "сосна").unwrap() < tier(&pine, "дерево").unwrap());
}

#[test]
fn no_false_friends() {
    // «ash» the tree is a whole word: trash and ashtray are not ash trees
    let trash = model(TRASH, "", &[]);
    assert!(tier(&trash, "ash").is_none() && tier(&trash, "ясень").is_none());
    assert!(tier(&model("models/x/ashtray01.mdl", "", &[]), "ясень").is_none());
    assert!(tier(&model(ASH, "", &[]), "ясень").is_some());
    assert!(tier(&trash, "мусор").is_some(), "trashcan is a trash can");
    // the tree is not wood: a wooden table is found for «дерево» only after the trees
    let table = model(TABLE, "", &["kind_furniture", "mat_wood"]);
    assert!(tier(&table, "дерево").is_some_and(|t| t >= 6));
    assert!(tier(&model("models/x/fireplace01.mdl", "", &[]), "ель").is_none());
    assert!(tier(&model("models/x/stoneplate01.mdl", "", &[]), "тарелка").is_none());
    assert!(tier(&model("models/props_c17/oildrum001.mdl", "", &[]), "машина").is_none());
}

#[test]
fn texture_and_size_guesses() {
    let tags: Vec<String> = Vec::new();
    let look = vec!["bark".to_string(), "leaves".to_string()];
    let m = d().meaning(&Facts { path: "models/x/decor_big01.mdl", look: &look, tags: &tags, ..Default::default() });
    assert!(tier(&m, "дерево").is_some());
    let tall = d().meaning(&Facts { path: "models/props_foliage/ah_fol_07.mdl", tall: 600.0, tags: &tags, ..Default::default() });
    assert!(tier(&tall, "дерево").is_some());
    let short = d().meaning(&Facts { path: "models/props_foliage/ah_fol_07.mdl", tall: 60.0, tags: &tags, ..Default::default() });
    assert!(tier(&short, "дерево").is_none());
    assert!(tier(&short, "растение").is_some());
}

#[test]
fn text_alternatives() {
    let w = QWord::new("кирпич", d());
    let alts = w.alternatives(d());
    assert!(w.in_text(d(), &alts, "brick/brickwall031a"));
    assert!(!w.in_text(d(), &alts, "concrete/concretefloor001"));
    let w = QWord::new("дерево", d());
    let alts = w.alternatives(d());
    assert!(w.in_text(d(), &alts, "wood/woodfloor005a"), "for a material «дерево» is wood");
    let w = QWord::new("door", d());
    let alts = w.alternatives(d());
    assert!(w.in_text(d(), &alts, "Дверь, которая открывается"));
}

#[test]
fn dictionary_is_large_and_sound() {
    let d = d();
    assert!(d.len() >= 300, "{} concepts", d.len());
    for n in ["tree", "plant", "bark", "leaf", "wood", "_mod"] {
        assert!(d.id(n).is_some(), "{n}");
    }
    for (tag, c) in TAG_CONCEPTS {
        assert!(d.id(c).is_some(), "{tag} → {c}");
    }
    // a user's line adds to a concept already there
    let more = Dict::parse(&format!("{BUILTIN}\ntree: yolkipalki"));
    let m = more.meaning(&Facts { path: "models/x/yolkipalki.mdl", ..Default::default() });
    let w = QWord::new("дерево", &more);
    assert!(more.tier(&m, &w).is_some());
}

#[test]
fn the_kind_overrules_a_file_word() {
    // Gothic calls a light sword «light»: for «свет» it comes after real lamps, still found
    let sword = model("models/batrexus/gothic/g1/static/itmw_2h_sword_light_01.mdl", "меч", &["kind_gear"]);
    let lamp = model("models/props_c17/lamp_standard_off01.mdl", "торшер", &["kind_light"]);
    let (s, l) = (tier(&sword, "свет").unwrap(), tier(&lamp, "свет").unwrap());
    assert!(l < s, "lamp {l}, sword {s}");
    // a texture named after a thing does not make a model that thing; bark and stone do count
    let tags: Vec<String> = Vec::new();
    let look = vec!["car".to_string(), "door".to_string(), "stone".to_string()];
    let m = d().meaning(&Facts { path: "models/x/sign01.mdl", look: &look, tags: &tags, ..Default::default() });
    assert!(tier(&m, "машина").is_none() && tier(&m, "дверь").is_none());
    assert!(tier(&m, "камень").is_some());
}
