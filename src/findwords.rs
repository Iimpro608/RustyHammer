//! Search by meaning: a word finds what it names in any language the dictionary knows, and the kinds of that
//! thing («дерево» finds oak_large.mdl, «tree» finds «Дерево лиственное»).
//!
//! The dictionary is `findwords.txt`, compiled in; `search_words.txt` in the program's data folder adds lines
//! of the same form. A line is one concept: `name > parent, parent: word word ~word !word`. The name is a word
//! of the concept too. `~word` means the concept only secondarily («дерево» is a tree first, wood second);
//! `!word` is matched only as a whole token: never as half of a glued name, never through a typo. A word with
//! `_` in it is an id, not a word.
//!
//! Words are compared by a key: lower case, ё as е, Latin accents dropped, Russian endings cut
//! (дерево / деревья / деревьев → дерев), English plurals cut (boxes → box). Model names are split on `_`, `/`,
//! digits and camelCase; a glued token the dictionary does not know is tried as two known words (pinetree).

use std::collections::{HashMap, HashSet};
use std::sync::OnceLock;

pub const BUILTIN: &str = include_str!("findwords.txt");

/// What a query word means for one concept, best first.
const DIRECT: u8 = 1;
const NARROW: u8 = 2;
const WEAK: u8 = 3;
const LOOSE: u8 = 4;

#[derive(Clone, Copy, Debug)]
struct Sense {
    c: u16,
    weak: bool,
}

pub struct Dict {
    names: Vec<String>,
    /// Every concept under each one, itself excluded: «tree» holds oak, pine, palm…
    below: Vec<Vec<u16>>,
    keys: HashMap<String, Vec<Sense>>,
    /// Keys of each concept, for matching plain text.
    of: Vec<Vec<String>>,
    /// Words as written (normalised), for typos and words still being typed; true when strict.
    words: Vec<(String, bool)>,
    strict: HashSet<String>,
    /// Describing words (big, old, red), under `_mod`.
    mods: Vec<bool>,
}

static DICT: OnceLock<Dict> = OnceLock::new();

/// The built-in dictionary with the user's own lines after it.
pub fn dict() -> &'static Dict {
    DICT.get_or_init(|| {
        let mut text = BUILTIN.to_string();
        if let Ok(own) = std::fs::read_to_string(crate::app::data::dir().join("search_words.txt")) {
            text.push('\n');
            text.push_str(&own);
        }
        let d = Dict::parse(&text);
        crate::wlog!("поиск по смыслу: понятий {}, слов {}", d.len(), d.word_count());
        d
    })
}

impl Dict {
    pub fn parse(text: &str) -> Dict {
        let mut d = Dict { names: Vec::new(), below: Vec::new(), keys: HashMap::new(), of: Vec::new(), words: Vec::new(), strict: HashSet::new(), mods: Vec::new() };
        let mut index: HashMap<String, u16> = HashMap::new();
        let mut parents: Vec<Vec<u16>> = Vec::new();
        let mut intern = |name: &str, d: &mut Dict, parents: &mut Vec<Vec<u16>>| -> u16 {
            let name = norm(name.trim());
            *index.entry(name.clone()).or_insert_with(|| {
                d.names.push(name);
                d.of.push(Vec::new());
                parents.push(Vec::new());
                (d.names.len() - 1) as u16
            })
        };
        let mut seen: HashSet<(String, u16)> = HashSet::new();
        for line in text.lines() {
            let line = line.split('#').next().unwrap_or("").trim();
            let Some((head, words)) = line.split_once(':') else { continue };
            let (name, ups) = head.split_once('>').unwrap_or((head, ""));
            if name.trim().is_empty() {
                continue;
            }
            let c = intern(name, &mut d, &mut parents);
            for p in ups.split(',').map(str::trim).filter(|p| !p.is_empty()) {
                let p = intern(p, &mut d, &mut parents);
                if p != c && !parents[c as usize].contains(&p) {
                    parents[c as usize].push(p);
                }
            }
            let own = d.names[c as usize].clone();
            for raw in std::iter::once(own.as_str()).chain(words.split_whitespace()) {
                let weak = raw.starts_with('~');
                let strict = raw.contains('!');
                let w = norm(raw.trim_start_matches(['~', '!']));
                // names with `_` are ids only: no model token or typed word holds one
                if w.is_empty() || !w.chars().all(char::is_alphabetic) {
                    continue;
                }
                let k = key(&w);
                if strict {
                    d.strict.insert(k.clone());
                }
                if seen.insert((k.clone(), c)) {
                    d.keys.entry(k.clone()).or_default().push(Sense { c, weak });
                    d.of[c as usize].push(k);
                }
                d.words.push((w, strict));
            }
        }
        let n = d.names.len();
        let mut kids: Vec<Vec<u16>> = vec![Vec::new(); n];
        for (c, ps) in parents.iter().enumerate() {
            for p in ps {
                kids[*p as usize].push(c as u16);
            }
        }
        d.below = (0..n)
            .map(|c| {
                let mut out = Vec::new();
                let mut seen = vec![false; n];
                seen[c] = true;
                let mut stack: Vec<u16> = kids[c].clone();
                while let Some(k) = stack.pop() {
                    if !std::mem::replace(&mut seen[k as usize], true) {
                        out.push(k);
                        stack.extend(&kids[k as usize]);
                    }
                }
                out
            })
            .collect();
        d.words.sort();
        d.words.dedup();
        d.mods = vec![false; n];
        if let Some(m) = d.id("_mod") {
            for c in d.below[m as usize].clone() {
                d.mods[c as usize] = true;
            }
        }
        d
    }

    pub fn len(&self) -> usize {
        self.names.len()
    }

    /// Number of distinct words.
    pub fn word_count(&self) -> usize {
        self.words.len()
    }

    pub fn id(&self, name: &str) -> Option<u16> {
        self.names.iter().position(|n| n == name).map(|k| k as u16)
    }

    /// `c` is `of` or a kind of it.
    fn is(&self, c: u16, of: u16) -> bool {
        c == of || self.below[of as usize].contains(&c)
    }

    fn is_mod(&self, c: u16) -> bool {
        self.mods.get(c as usize).copied().unwrap_or(false)
    }

    fn known(&self, w: &str) -> bool {
        self.keys.contains_key(&key(w))
    }

    /// Concepts of one token of a name: the token itself, else two known words glued («pinetree», «itrwcrossbow»).
    fn senses(&self, tok: &str) -> Vec<Sense> {
        let k = key(tok);
        if let Some(s) = self.keys.get(&k) {
            return s.clone();
        }
        if tok.len() < 6 || !tok.is_ascii() {
            return Vec::new();
        }
        // the longest known start wins, so «woodpillar» is wood + pillar and not woo + dpillar
        for i in (3..=tok.len() - 3).rev() {
            let (a, b) = tok.split_at(i);
            let (ka, kb) = (key(a), key(b));
            if self.strict.contains(&ka) || self.strict.contains(&kb) {
                continue;
            }
            if let (Some(x), Some(y)) = (self.keys.get(&ka), self.keys.get(&kb)) {
                // the last word is the thing (pinetree is a tree, baumsaege a saw), unless it only describes it
                // (chestbig is a chest); the other one counts as a hint
                let describes = |s: &[Sense]| s.iter().all(|s| self.is_mod(s.c));
                let (head, other) = if describes(y) && !describes(x) { (x, y) } else { (y, x) };
                return head.iter().copied().chain(other.iter().map(|s| Sense { weak: true, ..*s })).collect();
            }
        }
        Vec::new()
    }
}

/// Lower case, ё as е, Latin letters without accents.
pub fn norm(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars().flat_map(char::to_lowercase) {
        match ch {
            'ё' => out.push('е'),
            'á' | 'à' | 'â' | 'ä' | 'ã' | 'å' | 'ą' => out.push('a'),
            'é' | 'è' | 'ê' | 'ë' | 'ę' => out.push('e'),
            'í' | 'ì' | 'î' | 'ï' | 'ı' => out.push('i'),
            'ó' | 'ò' | 'ô' | 'ö' | 'õ' => out.push('o'),
            'ú' | 'ù' | 'û' | 'ü' => out.push('u'),
            'ç' | 'ć' => out.push('c'),
            'ñ' | 'ń' => out.push('n'),
            'ś' | 'ş' => out.push('s'),
            'ż' | 'ź' => out.push('z'),
            'ł' => out.push('l'),
            'ğ' => out.push('g'),
            'ß' => out.push_str("ss"),
            c => out.push(c),
        }
    }
    out
}

fn cyrillic(w: &str) -> bool {
    w.chars().any(|c| matches!(c, 'а'..='я' | 'ё' | 'і' | 'ї' | 'є' | 'ґ'))
}

/// The comparison key of a normalised word.
pub fn key(w: &str) -> String {
    if cyrillic(w) { ru_stem(w) } else { en_stem(w) }
}

const RU_ENDINGS: &[&str] = &[
    "иями", "ьями", "ями", "ами", "ьев", "иях", "ьях", "ого", "его", "ому", "ему", "ыми", "ими", "ях", "ах", "ой", "ей", "ий", "ый", "ая", "яя", "ое", "ее",
    "ые", "ие", "ых", "их", "ым", "им", "ую", "юю", "ом", "ем", "ам", "ям", "ов", "ев", "ья", "ье", "ьи", "ью", "ия", "ии", "ию", "а", "я", "о", "е", "ы",
    "и", "у", "ю", "ь", "й",
];

/// A Russian word without its ending: дерево, деревья, деревьев → дерев; бочка, бочек → бочк.
fn ru_stem(w: &str) -> String {
    let chars: Vec<char> = w.chars().collect();
    let mut stem: &[char] = &chars;
    for e in RU_ENDINGS {
        let n = e.chars().count();
        if chars.len() >= n + 2 && chars[chars.len() - n..].iter().copied().eq(e.chars()) {
            stem = &chars[..chars.len() - n];
            break;
        }
    }
    let mut s: Vec<char> = stem.to_vec();
    // the vowel that drops out: бочек → бочк (бочка), мешок → мешк (мешка), замок → замк
    let l = s.len();
    if stem.len() == chars.len() && l >= 5 && matches!(s[l - 2], 'о' | 'е') && s[l - 1] == 'к' && !"аеиоуыэюя".contains(s[l - 3]) {
        s.remove(l - 2);
    }
    s.into_iter().collect()
}

/// An English word without its plural: boxes → box, trees → tree; glass and bus stay.
fn en_stem(w: &str) -> String {
    let n = w.len();
    if n > 4 && w.ends_with("ies") {
        return format!("{}y", &w[..n - 3]);
    }
    if n > 4 && (w.ends_with("xes") || w.ends_with("ches") || w.ends_with("shes") || w.ends_with("sses") || w.ends_with("zes")) {
        return w[..n - 2].to_string();
    }
    if n > 3 && w.ends_with('s') && !w.ends_with("ss") && !w.ends_with("us") && !w.ends_with("is") {
        return w[..n - 1].to_string();
    }
    w.to_string()
}

/// Words of a name: letters only, split on everything else and on camelCase, normalised.
pub fn tokens(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut prev_lower = false;
    for ch in s.chars() {
        if ch.is_alphabetic() {
            if ch.is_uppercase() && prev_lower && !cur.is_empty() {
                out.push(norm(&std::mem::take(&mut cur)));
            }
            prev_lower = ch.is_lowercase();
            cur.push(ch);
        } else {
            prev_lower = false;
            if !cur.is_empty() {
                out.push(norm(&std::mem::take(&mut cur)));
            }
        }
    }
    if !cur.is_empty() {
        out.push(norm(&cur));
    }
    out
}

const EN_KEYS: &str = "qwertyuiop[]asdfghjkl;'zxcvbnm,.`";
const RU_KEYS: &str = "йцукенгшщзхъфывапролджэячсмитьбюё";

/// The same keys pressed in the other keyboard layout: «lthtdj» → «дерево», «,jxrf» → «бочка», «екуу» → «tree».
pub fn other_layout(w: &str) -> Option<String> {
    let en: Vec<char> = EN_KEYS.chars().collect();
    let ru: Vec<char> = RU_KEYS.chars().collect();
    let to_ru = w.chars().all(|c| en.contains(&c));
    let to_en = w.chars().all(|c| ru.contains(&c));
    if to_ru == to_en {
        return None;
    }
    let (from, to) = if to_ru { (&en, &ru) } else { (&ru, &en) };
    Some(w.chars().map(|c| from.iter().position(|x| *x == c).map_or(c, |k| to[k])).collect())
}

/// Russian typed in Latin letters: bochka → бочка, derevo → дерево, yashchik → ящик.
fn translit(w: &str) -> Option<String> {
    if !w.chars().all(|c| c.is_ascii_lowercase() || c == '\'') {
        return None;
    }
    const PAIRS: &[(&str, &str)] = &[
        ("shch", "щ"), ("sch", "щ"), ("sh", "ш"), ("ch", "ч"), ("zh", "ж"), ("kh", "х"), ("ts", "ц"), ("yu", "ю"), ("ya", "я"), ("yo", "е"), ("ye", "е"), ("ju", "ю"),
        ("ja", "я"), ("jo", "е"), ("a", "а"), ("b", "б"), ("v", "в"), ("g", "г"), ("d", "д"), ("e", "е"), ("z", "з"), ("i", "и"), ("j", "й"), ("y", "ы"), ("k", "к"),
        ("l", "л"), ("m", "м"), ("n", "н"), ("o", "о"), ("p", "п"), ("r", "р"), ("s", "с"), ("t", "т"), ("u", "у"), ("f", "ф"), ("h", "х"), ("c", "ц"), ("w", "в"),
        ("x", "кс"), ("q", "к"), ("'", "ь"),
    ];
    let mut out = String::new();
    let mut rest = w;
    'next: while !rest.is_empty() {
        for (l, c) in PAIRS {
            if let Some(r) = rest.strip_prefix(l) {
                out.push_str(c);
                rest = r;
                continue 'next;
            }
        }
        return None;
    }
    Some(out)
}

/// At most one letter wrong, missing, extra or two letters swapped.
pub fn one_edit(a: &[char], b: &[char]) -> bool {
    let (n, m) = (a.len(), b.len());
    if n.abs_diff(m) > 1 {
        return false;
    }
    let mut i = 0;
    while i < n.min(m) && a[i] == b[i] {
        i += 1;
    }
    if i == n.min(m) {
        return true;
    }
    if n == m {
        a[i + 1..] == b[i + 1..] || (i + 1 < n && a[i] == b[i + 1] && a[i + 1] == b[i] && a[i + 2..] == b[i + 2..])
    } else if n > m {
        a[i + 1..] == b[i..]
    } else {
        a[i..] == b[i + 1..]
    }
}

/// One word of a query, with what it means.
pub struct QWord {
    /// As typed, only in lower case: the plain search compares it so.
    pub typed: String,
    /// As typed, normalised.
    pub raw: String,
    /// What it is taken for: itself, and the word another keyboard layout or transliteration makes of it.
    pub forms: Vec<String>,
    keys: Vec<String>,
    /// Per concept: 0, or how the word names it (`DIRECT`…`LOOSE`).
    grade: Vec<u8>,
    /// «lthtdj = дерево», «дервео ≈ дерево»: what the word was read as, when not as typed.
    pub read_as: Option<String>,
}

impl QWord {
    pub fn new(raw: &str, d: &Dict) -> QWord {
        let typed = raw.trim().to_lowercase();
        let raw = norm(raw.trim());
        let mut forms = vec![raw.clone()];
        let mut read_as = None;
        let letters = !raw.is_empty() && raw.chars().all(char::is_alphabetic);
        let mut grade = vec![0u8; d.len()];
        let mark = |grade: &mut Vec<u8>, w: &str, loose: bool| {
            for s in d.keys.get(&key(w)).into_iter().flatten() {
                let g = if loose { LOOSE } else if s.weak { WEAK } else { DIRECT };
                let c = s.c as usize;
                if grade[c] == 0 || g < grade[c] {
                    grade[c] = g;
                }
                let under = if loose { LOOSE } else if s.weak { WEAK } else { NARROW };
                for b in &d.below[c] {
                    let b = *b as usize;
                    if grade[b] == 0 || under < grade[b] {
                        grade[b] = under;
                    }
                }
            }
        };
        if !raw.is_empty() && !d.known(&raw) {
            // another layout first: «lthtdj» is no word in any language, «дерево» is
            let other = other_layout(&raw).filter(|w| d.known(w.trim_matches(|c: char| !c.is_alphabetic())));
            let other = other.map(|w| w.trim_matches(|c: char| !c.is_alphabetic()).to_string());
            let alt = other.or_else(|| if letters { translit(&raw).filter(|w| d.known(w)) } else { None });
            if let Some(a) = alt {
                read_as = Some(format!("{raw} = {a}"));
                forms.push(a);
            }
        }
        for f in &forms {
            if f.chars().all(char::is_alphabetic) {
                mark(&mut grade, f, false);
            }
        }
        let n = raw.chars().count();
        if letters && forms.len() == 1 && !d.known(&raw) {
            let q: Vec<char> = raw.chars().collect();
            let mut typo: Option<&str> = None;
            if n >= 5 {
                for (w, strict) in &d.words {
                    let wc: Vec<char> = w.chars().collect();
                    if !strict && wc.len() >= 5 && one_edit(&q, &wc) {
                        mark(&mut grade, w, true);
                        typo.get_or_insert(w);
                    }
                }
            }
            // a word still being typed: «дере» is on its way to «дерево»
            if typo.is_none() && n >= 3 {
                let mut first = None;
                for (w, strict) in &d.words {
                    if !strict && w.len() > raw.len() && w.starts_with(raw.as_str()) {
                        mark(&mut grade, w, true);
                        first.get_or_insert(w.as_str());
                    }
                }
                if let Some(w) = first {
                    read_as = Some(format!("{raw}… = {w}"));
                }
            } else if let Some(w) = typo {
                read_as = Some(format!("{raw} ≈ {w}"));
            }
        }
        let keys = forms.iter().map(|f| key(f)).collect();
        QWord { typed, raw, forms, keys, grade, read_as }
    }

    /// Whether the word means anything to the dictionary.
    pub fn has_meaning(&self) -> bool {
        self.grade.iter().any(|g| *g > 0)
    }

    /// Keys of every word naming what this word names or a kind of it, for matching plain text.
    pub fn alternatives(&self, d: &Dict) -> HashSet<String> {
        let mut out: HashSet<String> = self.keys.iter().cloned().collect();
        for (c, g) in self.grade.iter().enumerate() {
            if matches!(*g, DIRECT | NARROW | WEAK) {
                out.extend(d.of[c].iter().cloned());
            }
        }
        out
    }

    /// Plain text (a material name, a description) has this word or one meaning the same.
    pub fn in_text(&self, d: &Dict, alts: &HashSet<String>, text: &str) -> bool {
        tokens(text).iter().any(|t| {
            alts.contains(&key(t)) || (t.len() >= 6 && t.is_ascii() && d.senses(t).iter().any(|s| matches!(self.grade[s.c as usize], DIRECT | NARROW | WEAK)))
        })
    }
}

/// Whether `text` has a word meaning what `word` means («door» in «Дверь, которая открывается»). The reading
/// of each word is kept: lists that filter every frame ask for the same few words again and again.
pub fn text_means(text: &str, word: &str) -> bool {
    type Read = std::sync::Arc<(QWord, HashSet<String>)>;
    static SEEN: std::sync::Mutex<Option<HashMap<String, Read>>> = std::sync::Mutex::new(None);
    let d = dict();
    let r: Read = {
        let mut seen = SEEN.lock().unwrap_or_else(|e| e.into_inner());
        let map = seen.get_or_insert_with(HashMap::new);
        if map.len() > 64 {
            map.clear();
        }
        map.entry(word.to_string())
            .or_insert_with(|| {
                let w = QWord::new(word, d);
                let a = w.alternatives(d);
                std::sync::Arc::new((w, a))
            })
            .clone()
    };
    r.0.has_meaning() && r.0.in_text(d, &r.1, text)
}

/// A query split into words: every word must match (AND).
pub struct Query {
    pub words: Vec<QWord>,
}

impl Query {
    pub fn new(q: &str, d: &Dict) -> Query {
        Query { words: q.split_whitespace().map(|w| QWord::new(w, d)).collect() }
    }
}

/// Where a model's meaning came from, which decides how much it counts.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Src {
    /// A word of the shown name (the owner's name, the game's Russian name, the tagger's noun).
    Title,
    /// The kind tag or the pack's category.
    Kind,
    /// The file name.
    File,
    /// A folder of the path.
    Folder,
    /// The pack or addon the model comes from.
    Pack,
    /// A material (texture) the model uses.
    Look,
    /// A guess from where the model lies and what it looks like.
    Guess,
    /// What it is made of (a material tag).
    Made,
}

#[derive(Clone, Debug)]
pub struct Hit {
    c: u16,
    src: Src,
    /// Only a hint: the first half of a glued name, a secondary sense.
    weak: bool,
    /// The word that said it, for «найдено по».
    tok: Box<str>,
}

/// What the dictionary makes of one model, kept per catalogue revision.
#[derive(Default, Clone, Debug)]
pub struct Meaning {
    hits: Vec<Hit>,
    file: Vec<Box<str>>,
    dirs: Vec<Box<str>>,
}

/// What the catalogue knows of a model.
#[derive(Default)]
pub struct Facts<'a> {
    pub path: &'a str,
    /// The shown name's words (Russian).
    pub title: &'a str,
    /// Tag ids: kind, materials.
    pub tags: &'a [String],
    pub cat_label: &'a str,
    pub pack_title: &'a str,
    /// Words of the textures it uses.
    pub look: &'a [String],
    /// Height in units, 0 when not known.
    pub tall: f32,
}

/// Concepts of the tagger's kinds and materials.
const TAG_CONCEPTS: &[(&str, &str)] = &[
    ("kind_tree", "tree"),
    ("kind_stump", "_stumps"),
    ("kind_plant", "plant"),
    ("kind_rock", "rock"),
    ("kind_building", "structure"),
    ("kind_furniture", "furniture"),
    ("kind_ware", "ware"),
    ("kind_gear", "gear"),
    ("kind_light", "light"),
    ("kind_grave", "_death"),
    ("kind_camp", "camp"),
    ("kind_paper", "paper"),
    ("mat_wood", "wood"),
    ("mat_metal", "metal"),
    ("mat_stone", "stone"),
    ("mat_cloth", "cloth"),
    ("mat_leather", "leather"),
    ("mat_bone", "bone"),
    ("mat_plant", "straw"),
    ("mat_glass", "glass"),
    ("mat_ceramic", "clay"),
    ("mat_earth", "earth"),
    ("mat_flesh", "flesh"),
    ("mat_paper", "paper"),
    ("mat_wax", "wax"),
];

/// Folder words that say nothing of the thing.
const NOISE: &[&str] = &["models", "props", "prop", "static", "phys", "shared", "custom", "misc", "new", "old"];

impl Dict {
    pub fn meaning(&self, f: &Facts) -> Meaning {
        let mut m = Meaning::default();
        let push = |m: &mut Meaning, toks: &[String], src: Src| {
            for t in toks {
                for s in self.senses(t) {
                    match m.hits.iter_mut().find(|h| h.c == s.c && h.src == src) {
                        Some(h) if h.weak && !s.weak => {
                            h.weak = false;
                            h.tok = t.as_str().into();
                        }
                        Some(_) => {}
                        None => m.hits.push(Hit { c: s.c, src, weak: s.weak, tok: t.as_str().into() }),
                    }
                }
            }
        };
        let p = f.path.to_ascii_lowercase();
        let parts: Vec<&str> = p.split('/').collect();
        let file = parts.last().copied().unwrap_or("").trim_end_matches(".mdl");
        let file_toks: Vec<String> = tokens(file).into_iter().filter(|t| t.len() > 1).collect();
        let dir_toks: Vec<String> = parts[..parts.len().saturating_sub(1)].iter().flat_map(|d| tokens(d)).filter(|t| t.len() > 1 && !NOISE.contains(&t.as_str())).collect();
        push(&mut m, &tokens(f.title), Src::Title);
        for t in f.tags {
            if let Some(c) = TAG_CONCEPTS.iter().find(|(k, _)| k == t).and_then(|(_, n)| self.id(n)) {
                let src = if t.starts_with("mat_") { Src::Made } else { Src::Kind };
                m.hits.push(Hit { c, src, weak: false, tok: crate::tagger::label(t).into() });
            }
        }
        // a group such as «Утварь, бочки, ящики» names what may be in it, not what each model is
        let label = tokens(f.cat_label);
        let named: HashSet<u16> = label.iter().flat_map(|t| self.senses(t)).filter(|s| !s.weak && !self.is_mod(s.c)).map(|s| s.c).collect();
        if named.len() <= 1 {
            push(&mut m, &label, Src::Kind);
        }
        push(&mut m, &file_toks, Src::File);
        push(&mut m, &dir_toks, Src::Folder);
        push(&mut m, &tokens(f.pack_title), Src::Pack);
        // texture names say what a thing is made of (bark and leaves only feed the tree guess); «car» or «door» in a texture name is
        // as often a pack's sheet shared by unrelated models
        let look_ok: Vec<u16> = ["_material"].iter().filter_map(|n| self.id(n)).collect();
        for t in f.look {
            if self.strict.contains(&key(t)) {
                continue;
            }
            for s in self.senses(t) {
                if !s.weak && look_ok.iter().any(|&o| self.is(s.c, o)) && !m.hits.iter().any(|h| h.c == s.c && h.src == Src::Look) {
                    m.hits.push(Hit { c: s.c, src: Src::Look, weak: false, tok: t.as_str().into() });
                }
            }
        }
        self.guess(&mut m, f);
        m.file = file_toks.iter().map(|t| key(t).into()).collect();
        m.dirs = dir_toks.iter().map(|t| key(t).into()).collect();
        m
    }

    /// A tree named by nothing but its place: green stuff that is tall, or bark and leaves on it.
    fn guess(&self, m: &mut Meaning, f: &Facts) {
        let (Some(tree), Some(plant), Some(bark), Some(leaf)) = (self.id("tree"), self.id("plant"), self.id("bark"), self.id("leaf")) else { return };
        let is = |c: u16, of: u16| self.is(c, of);
        let named = |of: u16| m.hits.iter().any(|h| matches!(h.src, Src::Title | Src::File) && is(h.c, of));
        if named(tree) || m.hits.iter().any(|h| h.src == Src::Kind && is(h.c, tree)) {
            return;
        }
        let green = m.hits.iter().any(|h| matches!(h.src, Src::Folder | Src::Pack | Src::Kind) && is(h.c, plant));
        // a tall rock or basket in a nature folder stays what its name says
        let other = m.hits.iter().any(|h| matches!(h.src, Src::Title | Src::Kind | Src::File) && !h.weak && !self.is_mod(h.c) && !is(h.c, plant) && !is(plant, h.c));
        // its own name says bush, grass or flower: then it is that
        let small = m.hits.iter().any(|h| matches!(h.src, Src::Title | Src::File) && h.c != plant && is(h.c, plant));
        let look = |c: u16| f.look.iter().any(|t| self.senses(t).iter().any(|s| !s.weak && is(s.c, c)));
        let why = if green && !small && !other && f.tall >= 256.0 {
            Some(format!("{} {} {}", say("высокое растение,", "a tall plant,"), crate::opt::lod::metres(f.tall as f64), say("м", "m")))
        } else if look(bark) && look(leaf) && !small {
            Some(say("кора и листья", "bark and leaves").to_string())
        } else {
            None
        };
        if let Some(w) = why {
            m.hits.push(Hit { c: tree, src: Src::Guess, weak: false, tok: w.into() });
        }
    }

    /// How well a model answers one query word, lower is better, with what said it; `None` when it does not.
    pub fn tier(&self, m: &Meaning, w: &QWord) -> Option<(u8, Reason)> {
        let mut best: Option<(u8, Reason)> = None;
        let mut take = |t: u8, r: Reason| {
            if best.is_none_or(|b| t < b.0) {
                best = Some((t, r));
            }
        };
        for k in &w.keys {
            if let Some(i) = m.file.iter().position(|f| **f == **k) {
                take(0, Reason::File(i));
            }
            if let Some(i) = m.dirs.iter().position(|f| **f == **k) {
                take(3, Reason::Dir(i));
            }
        }
        // a file name word that the kind contradicts («light» in a light sword) counts as a folder word
        let kinds: Vec<u16> = m.hits.iter().filter(|h| matches!(h.src, Src::Kind | Src::Title) && !h.weak && !self.is_mod(h.c)).map(|h| h.c).collect();
        for (i, h) in m.hits.iter().enumerate() {
            let g = w.grade[h.c as usize];
            if g == 0 {
                continue;
            }
            let g = if h.weak { g.max(WEAK) } else { g };
            let agrees = h.src != Src::File || kinds.is_empty() || kinds.iter().any(|&k| self.is(h.c, k) || self.is(k, h.c));
            let src = if agrees { h.src } else { Src::Folder };
            let near = matches!(src, Src::Title | Src::Kind | Src::File);
            let t = match (g, src) {
                (DIRECT, _) if near => 2,
                (DIRECT, Src::Folder | Src::Pack) => 3,
                (NARROW, _) if near => 4,
                (DIRECT, Src::Look | Src::Guess) | (NARROW, Src::Folder | Src::Pack) => 5,
                (NARROW, Src::Look | Src::Guess) | (DIRECT | NARROW | WEAK, Src::Made) => 6,
                (WEAK, _) => 7,
                // after the old search's loose path matches (9): a typo or an unfinished word only adds
                (LOOSE, _) if near => 10,
                _ => 11,
            };
            take(t, Reason::Hit(i));
        }
        best
    }

    /// «oak_large.mdl», «папка foliage», «вид «Деревья»»: what a reason points at, in a few words.
    pub fn reason_text(&self, m: &Meaning, r: Reason, path: &str) -> String {
        let file = path.rsplit('/').next().unwrap_or(path);
        match r {
            Reason::File(_) => file.to_string(),
            Reason::Dir(i) => format!("{} {}", say("папка", "folder"), m.dirs.get(i).map_or("", |s| s)),
            Reason::Hit(i) => {
                let h = &m.hits[i];
                // the tags' and guesses' words are Russian: the English interface translates them whole
                let tok = crate::lang::tr(&h.tok);
                match h.src {
                    Src::Title => format!("«{tok}»"),
                    Src::Kind => format!("{} «{tok}»", say("вид", "kind")),
                    Src::File => file.to_string(),
                    Src::Folder => format!("{} {tok}", say("папка", "folder")),
                    Src::Pack => format!("{} {tok}", say("набор", "pack")),
                    Src::Look => format!("{} {tok}", say("текстура", "texture")),
                    Src::Guess => format!("{}: {tok}", say("похоже на дерево", "looks like a tree")),
                    Src::Made => format!("{} «{tok}»", say("материал", "material")),
                }
            }
        }
    }
}

/// Words of the «найдено по» line in the interface language; the line is built from parts, so no one entry of
/// the English dictionary would match it whole.
pub fn say(ru: &'static str, en: &'static str) -> &'static str {
    if crate::lang::en() { en } else { ru }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reason {
    File(usize),
    Dir(usize),
    Hit(usize),
}

#[cfg(test)]
mod tests;
