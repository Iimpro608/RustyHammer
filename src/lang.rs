//! The interface language. The Russian text stays in the code as written and is the source; English comes
//! from `assets/lang/en.json`, keyed by the Russian string as the editor builds it. A string the dictionary
//! does not know yet shows in Russian, so new text from any branch compiles and works before it is translated.
//!
//! Text is caught in three places: where egui lays out any text (a hook in the vendored epaint), where hint
//! tokens `{key:…}` / `{mouse:…}` are filled (so a sentence is translated whole, with its tokens), and in
//! [`plural`]. A dictionary key with `{}` is a pattern: a laid-out line built by `format!` matches it and the
//! filled parts are translated on their own (a number stays, a name the dictionary knows is translated).
//!
//! In Russian every entry point returns at once: the editor behaves exactly as without this module.
//! `scripts/i18n.py` lists the Russian strings of the code that have no entry yet.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock};

use bevy_egui::egui::epaint::text::{ByteIndex, LayoutJob, LayoutSection};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    Ru,
    En,
}

impl Lang {
    pub fn code(self) -> &'static str {
        match self {
            Lang::Ru => "ru",
            Lang::En => "en",
        }
    }

    pub fn parse(s: &str) -> Option<Lang> {
        match s.trim().to_ascii_lowercase().as_str() {
            "ru" | "rus" | "russian" => Some(Lang::Ru),
            "en" | "eng" | "english" => Some(Lang::En),
            _ => None,
        }
    }
}

static LANG: AtomicU8 = AtomicU8::new(0);

#[inline]
pub fn en() -> bool {
    LANG.load(Ordering::Relaxed) == 1
}

pub fn set(l: Lang) {
    if l == Lang::En {
        dict();
    }
    LANG.store(if l == Lang::En { 1 } else { 0 }, Ordering::Relaxed);
}

/// The language a run starts in. The saved choice wins; then `WF_LANG`. Without either: Russian when the
/// editor is driven through the control port (checks read Russian text) or when it was used before this
/// setting existed (its settings file is there); on a first start, English unless Windows speaks Russian.
pub fn initial(saved: Option<&str>, settings_existed: bool) -> (Lang, bool) {
    if let Some(l) = saved.and_then(Lang::parse) {
        return (l, false);
    }
    if let Some(l) = std::env::var("WF_LANG").ok().as_deref().and_then(Lang::parse) {
        return (l, false);
    }
    if settings_existed || std::env::args().any(|a| a == "--control") {
        return (Lang::Ru, false);
    }
    (if system_is_russian() { Lang::Ru } else { Lang::En }, true)
}

#[cfg(windows)]
fn system_is_russian() -> bool {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetUserDefaultUILanguage() -> u16;
    }
    // primary language id of the display language; 0x19 is Russian
    (unsafe { GetUserDefaultUILanguage() } & 0x3ff) == 0x19
}

#[cfg(not(windows))]
fn system_is_russian() -> bool {
    std::env::var("LANG").map(|l| l.starts_with("ru")).unwrap_or(false)
}

// ---------------------------------------------------------------------------------------------------------

struct Pat {
    /// Literal text around the `{}` of the key: one more than there are blanks.
    pieces: Vec<String>,
    en: String,
    /// Letters of the key outside its blanks: the most specific of several matching patterns wins.
    weight: usize,
    /// Russian letters of the key: a key like «{} из {}» matches far too much, so it counts only when the
    /// whole line comes out English.
    cyr: usize,
}

#[derive(Default)]
struct Dict {
    exact: HashMap<String, Option<String>>,
    pats: Vec<Pat>,
    plural: HashMap<String, (String, String)>,
}

#[derive(serde::Deserialize, Default)]
struct File {
    #[serde(default)]
    plural: HashMap<String, String>,
    #[serde(default)]
    text: serde_json::Map<String, serde_json::Value>,
}

const BUILT_IN: &str = include_str!("../assets/lang/en.json");

fn dict() -> &'static Dict {
    static D: OnceLock<Dict> = OnceLock::new();
    D.get_or_init(|| {
        // WF_LANG_FILE: a dictionary being edited, read without a rebuild
        let text = std::env::var_os("WF_LANG_FILE").and_then(|p| std::fs::read_to_string(p).ok());
        parse(text.as_deref().unwrap_or(BUILT_IN))
    })
}

fn parse(text: &str) -> Dict {
    let f: File = match serde_json::from_str(text) {
        Ok(f) => f,
        Err(e) => {
            crate::wlog!("словарь языка не прочитан: {e}");
            File::default()
        }
    };
    let mut d = Dict::default();
    for (k, v) in f.plural {
        let mut it = v.split('|');
        if let (Some(one), Some(other)) = (it.next(), it.next()) {
            d.plural.insert(k, (one.to_string(), other.to_string()));
        }
    }
    for (k, v) in f.text {
        let v = v.as_str().map(str::to_string);
        if k.contains("{}") {
            let Some(en) = v else { continue };
            // a key of blanks only would match anything
            let Some((pieces, en)) = has_cyrillic(&k).then(|| side_by_side(&k, &en)).flatten() else { continue };
            let weight = pieces.iter().map(|p| p.chars().count()).sum();
            let cyr = k.chars().filter(|c| ('\u{0400}'..='\u{04FF}').contains(c)).count();
            d.pats.push(Pat { pieces, en, weight, cyr });
        } else {
            d.exact.insert(k, v);
        }
    }
    // a key written with its joiner, «яркость как в игре · », also answers for its bare words when the English
    // carries the same joiner: the line it is glued into is split at that joiner
    let bare: Vec<(String, String)> = d
        .exact
        .iter()
        .filter_map(|(k, v)| {
            let (pre, core, post) = split_decor(k);
            let v = v.as_ref()?;
            let en = v.strip_prefix(pre)?.strip_suffix(post)?;
            (!core.is_empty() && core.len() < k.len() && !en.is_empty()).then(|| (core.to_string(), en.to_string()))
        })
        .collect();
    for (k, v) in bare {
        d.exact.entry(k).or_insert(Some(v));
    }
    d.pats.sort_by(|a, b| b.weight.cmp(&a.weight));
    d
}

/// The pieces of a pattern key around its blanks. Two blanks side by side cannot be told apart in the text,
/// so they become one when the English also keeps them together, `{1}{2}`; the blanks after it move down.
fn side_by_side(key: &str, en: &str) -> Option<(Vec<String>, String)> {
    let mut pieces: Vec<String> = key.split("{}").map(str::to_string).collect();
    let mut en = en.to_string();
    while let Some(m) = (1..pieces.len() - 1).rev().find(|&m| pieces[m].is_empty()) {
        let blanks = pieces.len() - 1;
        let (a, b) = (m - 1, m);
        let pair = format!("{{{a}}}{{{b}}}");
        if en.contains("{}") || en.matches(&pair).count() != 1 {
            return None;
        }
        en = en.replace(&pair, &format!("{{{a}}}"));
        if en.contains(&format!("{{{b}}}")) || en.contains(&format!("{{{b}|")) {
            return None;
        }
        for j in b + 1..blanks {
            en = en.replace(&format!("{{{j}}}"), &format!("{{{}}}", j - 1)).replace(&format!("{{{j}|"), &format!("{{{}|", j - 1));
        }
        pieces.remove(m);
    }
    Some((pieces, en))
}

pub fn has_cyrillic(s: &str) -> bool {
    s.chars().any(|c| ('\u{0400}'..='\u{04FF}').contains(&c))
}

fn memo() -> &'static Mutex<HashMap<String, Option<String>>> {
    static M: OnceLock<Mutex<HashMap<String, Option<String>>>> = OnceLock::new();
    M.get_or_init(Default::default)
}

/// The English of `s` in English, `s` itself otherwise or when the dictionary has nothing for it.
pub fn tr(s: &str) -> Cow<'_, str> {
    if !en() || !has_cyrillic(s) {
        return Cow::Borrowed(s);
    }
    match lookup(s) {
        Some(t) => Cow::Owned(t),
        None => Cow::Borrowed(s),
    }
}

/// [`tr`] for a word that means something else here than elsewhere: «Отменить» is “Undo” on the toolbar and
/// “Cancel” on a running build. The dictionary holds it as «Отменить@сборка»; without that entry, plain [`tr`].
pub fn tr_in<'a>(s: &'a str, place: &str) -> Cow<'a, str> {
    if !en() {
        return Cow::Borrowed(s);
    }
    match dict().exact.get(&format!("{s}@{place}")) {
        Some(Some(t)) => Cow::Owned(t.clone()),
        _ => tr(s),
    }
}

/// [`tr`] that says whether anything was found.
fn lookup(s: &str) -> Option<String> {
    if let Some(v) = memo().lock().ok().and_then(|m| m.get(s).cloned()) {
        return v;
    }
    let r = translate(s, 0);
    if let Ok(mut m) = memo().lock() {
        // texts with a changing number (a counter, a distance while dragging) are new each frame
        if m.len() > 40_000 {
            m.clear();
        }
        m.insert(s.to_string(), r.clone());
    }
    r
}

/// The Russian form after a number in Russian; in English the dictionary's pair for these three forms,
/// singular for exactly one. A triple not in the dictionary stays Russian.
pub fn plural<'a>(n: usize, one: &'a str, few: &'a str, many: &'a str) -> &'a str {
    if en() {
        if let Some((s, p)) = dict().plural.get(&format!("{one}|{few}|{many}")) {
            return if n == 1 { s.as_str() } else { p.as_str() };
        }
    }
    let (d, h) = (n % 10, n % 100);
    if d == 1 && h != 11 {
        one
    } else if (2..=4).contains(&d) && !(12..=14).contains(&h) {
        few
    } else {
        many
    }
}

const DEPTH: u8 = 4;

fn upper_first(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

fn lower_first(s: &str) -> String {
    let mut c = s.chars();
    c.next().map(|f| f.to_lowercase().chain(c).collect()).unwrap_or_default()
}

/// An exact entry, also for the same words in another case: the code lowercases a title to put it inside a
/// sentence, or uppercases a section heading. The English gets the same change.
fn exact(d: &Dict, s: &str) -> Option<Option<String>> {
    if let Some(v) = d.exact.get(s) {
        return Some(v.clone());
    }
    let first = s.chars().next()?;
    let letters = || s.chars().filter(|c| c.is_alphabetic());
    if letters().count() > 1 && letters().all(|c| c.is_uppercase()) {
        let low = s.to_lowercase();
        return d.exact.get(&upper_first(&low)).or_else(|| d.exact.get(&low)).map(|v| v.as_ref().map(|t| t.to_uppercase()));
    }
    if first.is_lowercase() {
        return d.exact.get(&upper_first(s)).map(|v| v.as_ref().map(|t| lower_first(t)));
    }
    if first.is_uppercase() {
        return d.exact.get(&lower_first(s)).map(|v| v.as_ref().map(|t| upper_first(t)));
    }
    None
}

fn kept() -> &'static std::sync::RwLock<std::collections::HashSet<String>> {
    static K: OnceLock<std::sync::RwLock<std::collections::HashSet<String>>> = OnceLock::new();
    K.get_or_init(Default::default)
}

/// A name the person typed (a bookmark, a building): shown as written, alone or inside a sentence, instead of
/// being read as dictionary words with a number or brackets around them. A name that is itself a dictionary
/// entry («Стена») is still translated: it may be the editor's own word in the same place.
pub fn keep(name: &str) {
    let n = name.trim();
    if !en() || n.is_empty() || !has_cyrillic(n) || exact(dict(), n).is_some() || kept().read().unwrap().contains(n) {
        return;
    }
    kept().write().unwrap().insert(n.to_string());
    // texts with the name may already be remembered translated
    if let Ok(mut m) = memo().lock() {
        m.clear();
    }
}

fn is_kept(s: &str) -> bool {
    let k = kept().read().unwrap();
    !k.is_empty() && k.contains(s.trim())
}

fn translate(s: &str, depth: u8) -> Option<String> {
    let d = dict();
    if is_kept(s) {
        return None;
    }
    if let Some(v) = exact(d, s) {
        return v;
    }
    if depth > DEPTH {
        return None;
    }
    // hint chips laid out as glyphs: translate the sentence with its tokens, then draw English chips
    if let Some(tokens) = crate::mouse::unfill(s) {
        return translate(&tokens, depth + 1).map(|t| crate::mouse::fill(&t));
    }
    // a pattern of the whole text first: it may span lines, and its own words outrank a bare word inside it
    if let Some(t) = by_pattern(d, s, depth) {
        return Some(t);
    }
    if s.contains('\n') {
        let mut any = false;
        let lines: Vec<String> = s
            .split('\n')
            .map(|l| match has_cyrillic(l).then(|| translate(l, depth + 1)).flatten() {
                Some(t) => {
                    any = true;
                    t
                }
                None => l.to_string(),
            })
            .collect();
        return any.then(|| lines.join("\n"));
    }
    // decoration around the words: icons, bullets, a colon, an ellipsis, spaces
    let (pre, core, post) = split_decor(s);
    if !core.is_empty() && core.len() < s.len() {
        if let Some(t) = exact(d, core) {
            return t.map(|t| format!("{pre}{t}{post}"));
        }
    }
    if !core.is_empty() && core.len() < s.len() {
        if let Some(t) = by_pattern(d, core, depth) {
            return Some(format!("{pre}{t}{post}"));
        }
    }
    // a name with a count or a note in brackets after it: «Блоки (12)»
    if let Some(open) = s.rfind(" (").filter(|_| s.ends_with(')')) {
        let (head, tail) = (&s[..open], &s[open + 2..s.len() - 1]);
        let h = translate(head, depth + 1);
        let t = has_cyrillic(tail).then(|| translate(tail, depth + 1)).flatten();
        if h.is_some() || t.is_some() {
            return Some(format!("{} ({})", h.unwrap_or_else(|| head.to_string()), t.unwrap_or_else(|| tail.to_string())));
        }
    }
    // text put together from sentences or parts: each part alone
    for sep in [" · ", ". ", " — ", "; ", ": ", ", "] {
        let parts = split_outside_quotes(s, sep);
        if parts.len() < 2 {
            continue;
        }
        let mut any = false;
        let out: Vec<String> = parts
            .iter()
            .map(|p| match has_cyrillic(p).then(|| translate(p, depth + 1)).flatten() {
                Some(t) => {
                    any = true;
                    t
                }
                None => p.to_string(),
            })
            .collect();
        if any {
            return Some(out.join(sep));
        }
    }
    None
}

/// `s` cut at every `sep` that is not inside «…» or “…”; empty pieces stay with their neighbour.
fn split_outside_quotes<'a>(s: &'a str, sep: &str) -> Vec<&'a str> {
    let mut out = Vec::new();
    let (mut level, mut from) = (0u32, 0usize);
    // past this nothing but spaces: no part may start there
    let end = s.trim_end().len();
    for (i, c) in s.char_indices() {
        match c {
            '«' | '“' => level = level.saturating_add(1),
            '»' | '”' => level = level.saturating_sub(1),
            _ => {}
        }
        if level == 0 && i >= from && i + sep.len() < end && s[i..].starts_with(sep) && !s[from..i].trim().is_empty() {
            out.push(&s[from..i]);
            from = i + sep.len();
        }
    }
    out.push(&s[from..]);
    out
}

fn is_decor(c: char) -> bool {
    c.is_whitespace()
        || ('\u{E000}'..='\u{F8FF}').contains(&c)
        || c.is_ascii_digit()
        || matches!(c, '≈' | '±' | '%' | '(' | ')' | '[' | ']' | '•' | '·' | '—' | '–' | '-' | ':' | '…' | '.' | ',' | ';' | '!' | '?' | '›' | '‹' | '→' | '←' | '↑' | '↓' | '▸' | '▾' | '▴' | '▶' | '◀' | '✓' | '✔' | '✗' | '✕' | '×' | '★' | '☆' | '⚠' | '●' | '○' | '■' | '□' | '+' | '*' | '#' | '>' | '<' | '=' | '|' | '/')
}

fn split_decor(s: &str) -> (&str, &str, &str) {
    let start = s.char_indices().find(|(_, c)| !is_decor(*c)).map_or(s.len(), |(i, _)| i);
    let end = s.char_indices().rev().find(|(_, c)| !is_decor(*c)).map_or(start, |(i, c)| i + c.len_utf8());
    if end <= start {
        return (s, "", "");
    }
    (&s[..start], &s[start..end], &s[end..])
}

fn by_pattern(d: &Dict, s: &str, depth: u8) -> Option<String> {
    for p in &d.pats {
        // the first and the last place a short piece between two blanks can be: «Лимиты: {} {}%» over
        // «Лимиты: размер карты 97%» splits right only at the last space
        let mut found = None;
        for greedy in [false, true] {
            if let Some(caps) = match_pieces(&p.pieces, s, greedy) {
                let t = fill_en(&p.en, &caps, depth);
                if !has_cyrillic(&t) {
                    return Some(t);
                }
                found.get_or_insert(t);
            }
        }
        if let Some(t) = found.filter(|_| p.cyr >= 6) {
            return Some(t);
        }
    }
    None
}

fn match_pieces<'a>(pieces: &[String], s: &'a str, greedy: bool) -> Option<Vec<&'a str>> {
    let first = &pieces[0];
    let last = &pieces[pieces.len() - 1];
    if !s.starts_with(first.as_str()) || s.len() < first.len() + last.len() || !s.ends_with(last.as_str()) {
        return None;
    }
    let (lo, hi) = (first.len(), s.len() - last.len());
    let mids = &pieces[1..pieces.len() - 1];
    let mut spans = Vec::with_capacity(mids.len());
    if greedy {
        let mut end = hi;
        for mid in mids.iter().rev() {
            let at = lo + s.get(lo..end)?.rfind(mid.as_str())?;
            spans.push((at, at + mid.len()));
            end = at;
        }
        spans.reverse();
    } else {
        let mut at = lo;
        for mid in mids {
            let st = at + s.get(at..hi)?.find(mid.as_str())?;
            spans.push((st, st + mid.len()));
            at = st + mid.len();
        }
    }
    let mut caps = Vec::with_capacity(pieces.len() - 1);
    let mut prev = lo;
    for (a, b) in spans {
        if a < prev {
            return None;
        }
        caps.push(&s[prev..a]);
        prev = b;
    }
    if prev > hi {
        return None;
    }
    caps.push(&s[prev..hi]);
    // a blank holds something: an empty capture means the literal around it matched by chance
    if caps.iter().any(|c| c.is_empty()) {
        return None;
    }
    Some(caps)
}

/// `{0}`, `{1}` — the captures by place; `{}` — the next one; `{0|one|other}` — the word for the number in
/// capture 0.
fn fill_en(en: &str, caps: &[&str], depth: u8) -> String {
    let sub = |i: usize| -> String {
        let c = caps.get(i).copied().unwrap_or("");
        if has_cyrillic(c) && !is_kept(c) { translate(c, depth + 1).unwrap_or_else(|| c.to_string()) } else { c.to_string() }
    };
    let mut out = String::with_capacity(en.len() + 16);
    let mut next = 0usize;
    let mut rest = en;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let tail = &rest[open + 1..];
        let Some(close) = tail.find('}') else {
            out.push_str(&rest[open..]);
            rest = "";
            break;
        };
        let inner = &tail[..close];
        let mut parts = inner.split('|');
        let head = parts.next().unwrap_or("");
        let idx = if head.is_empty() {
            let i = next;
            next += 1;
            Some(i)
        } else {
            head.parse::<usize>().ok()
        };
        match (idx, inner.contains('|')) {
            (Some(i), false) => out.push_str(&sub(i)),
            (Some(i), true) => {
                let (one, other) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
                out.push_str(if number_is_one(caps.get(i).copied().unwrap_or("")) { one } else { other });
            }
            // `{key:…}` and anything else that is not a blank stays as written
            (None, _) => {
                out.push('{');
                out.push_str(inner);
                out.push('}');
            }
        }
        rest = &tail[close + 1..];
    }
    out.push_str(rest);
    out
}

fn number_is_one(s: &str) -> bool {
    // thousands are grouped with a space or a narrow no-break space: «1 000» is not one
    let digits: String = s
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(|c| c.is_ascii_digit() || matches!(c, ',' | '.' | ' ' | '\u{a0}' | '\u{202f}'))
        .filter(|c| !matches!(c, ' ' | '\u{a0}' | '\u{202f}'))
        .collect();
    digits == "1"
}

// ---------------------------------------------------------------------------------------------------------

fn span(a: usize, b: usize) -> std::ops::Range<ByteIndex> {
    ByteIndex(a)..ByteIndex(b)
}

fn bytes(s: &LayoutSection) -> std::ops::Range<usize> {
    s.byte_range.start.0..s.byte_range.end.0
}

/// The epaint hook: every text egui lays out. A text field's own text (laid out keeping its trailing spaces,
/// which only `TextEdit` does) is the user's and stays as typed.
pub fn hook(job: &LayoutJob) -> Option<LayoutJob> {
    if !en() || job.keep_trailing_whitespace || !has_cyrillic(&job.text) {
        return None;
    }
    // sections that do not cover the text in order, end to end, on letter boundaries: the text is laid out
    // whole in the format of its first section
    let whole = |t: String| {
        let mut j = job.clone();
        let first = visible_section(job).cloned().unwrap_or(LayoutSection { leading_space: 0.0, byte_range: span(0, 0), format: Default::default() });
        j.sections = vec![LayoutSection { byte_range: span(0, t.len()), ..first }];
        j.text = t;
        Some(j)
    };
    if job.sections.len() <= 1 || !partition(job) {
        return whole(lookup(&job.text)?);
    }
    // several formats in one text: each part alone when every part is known, else the whole sentence in the
    // first part's format
    let parts: Vec<Option<String>> = job.sections.iter().map(|s| job.text.get(bytes(s)).filter(|p| has_cyrillic(p)).map(|p| lookup(p))).map(|o| o.flatten()).collect();
    let all = job.sections.iter().zip(&parts).all(|(s, p)| p.is_some() || !has_cyrillic(job.text.get(bytes(s)).unwrap_or("")));
    if !all {
        if let Some(t) = lookup(&job.text) {
            return whole(t);
        }
        if parts.iter().all(Option::is_none) {
            return None;
        }
    }
    let mut j = job.clone();
    j.text = String::with_capacity(job.text.len());
    j.sections.clear();
    for (s, p) in job.sections.iter().zip(parts) {
        let piece = p.unwrap_or_else(|| job.text.get(bytes(s)).unwrap_or("").to_string());
        let start = j.text.len();
        j.text.push_str(&piece);
        j.sections.push(LayoutSection { byte_range: span(start, j.text.len()), ..s.clone() });
    }
    Some(j)
}

/// Whether the sections run over the whole text one after another, each starting where the last ended.
fn partition(job: &LayoutJob) -> bool {
    let mut at = 0;
    for s in &job.sections {
        let r = bytes(s);
        if r.start != at || r.end < r.start || !job.text.is_char_boundary(r.end) {
            return false;
        }
        at = r.end;
    }
    at == job.text.len()
}

/// The first section that shows something: an empty or see-through one would hide the whole translation.
fn visible_section(job: &LayoutJob) -> Option<&LayoutSection> {
    job.sections
        .iter()
        .find(|s| bytes(s).end > bytes(s).start && s.format.color.a() > 0)
        .or_else(|| job.sections.first())
}

pub fn install() {
    bevy_egui::egui::epaint::text::set_text_hook(hook);
}

/// The word between two keys of one command: «Ctrl+K или F3».
pub fn or() -> &'static str {
    if en() { " or " } else { " или " }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(json: &str) -> Dict {
        parse(json)
    }

    #[test]
    fn patterns_fill_numbers_names_and_plurals() {
        let d = with(r#"{"text": {"Выделено {} из {}": "{0} of {1} {1|thing|things} selected", "Дом": "House", "Группа «{}»": "Group “{0}”"}}"#);
        assert_eq!(by_pattern(&d, "Выделено 3 из 1", 0).unwrap(), "3 of 1 thing selected");
        assert_eq!(by_pattern(&d, "Выделено 3 из 21", 0).unwrap(), "3 of 21 things selected");
        assert!(by_pattern(&d, "Выделено  из 2", 0).is_none());
        assert_eq!(match_pieces(&d.pats.iter().find(|p| p.en.starts_with("Group")).unwrap().pieces, "Группа «Дом»", false).unwrap(), vec!["Дом"]);
        let d = with(r#"{"text": {"Лимиты: {} {}%": "Limits: {0} {1}%", "Размер карты": "Map size"}}"#);
        assert_eq!(by_pattern(&d, "Лимиты: размер карты 97%", 0).unwrap(), "Limits: map size 97%");
    }

    #[test]
    fn blanks_side_by_side_become_one() {
        let d = with(r#"{"text": {"найдено: {}{}": "found: {0}{1}", "{} ступ. по {} · длина {}{}": "{0} {0|step|steps} of {1} · length {2}{3}"}}"#);
        assert_eq!(by_pattern(&d, "найдено: 12 (+3)", 0).unwrap(), "found: 12 (+3)");
        assert_eq!(by_pattern(&d, "1 ступ. по 20 · длина 350", 0).unwrap(), "1 step of 20 · length 350");
        assert!(side_by_side("{}{} ед.", "{1}{0} units").is_none());
    }

    #[test]
    fn a_key_with_its_joiner_answers_for_the_bare_words() {
        let d = with(r#"{"text": {"яркость как в игре · ": "brightness as in game · ", "Тени": "Shadows"}}"#);
        assert_eq!(d.exact.get("яркость как в игре"), Some(&Some("brightness as in game".to_string())));
    }

    #[test]
    fn decoration_is_kept_around_the_words() {
        assert_eq!(split_decor("  • Блоки: "), ("  • ", "Блоки", ": "));
        assert_eq!(split_decor("…"), ("…", "", ""));
        assert_eq!(split_outside_quotes("Окно «А. Б» открыто. Дальше. Ещё", ". "), vec!["Окно «А. Б» открыто", "Дальше", "Ещё"]);
    }

    #[test]
    fn heavy_verdict_sentences_are_in_the_dictionary() {
        let d = parse(BUILT_IN);
        let first = by_pattern(&d, "Больше всего занято: швы — 99 % предела движка.", 0).unwrap();
        assert!(!has_cyrillic(&first), "{first}");
        let top = by_pattern(&d, " Больше всех берёт «Постройка: балки, дерево» — 7,5 %.", 0).unwrap();
        assert!(top.starts_with(' ') && top.ends_with("7,5 %.") && !has_cyrillic(&top), "{top}");
    }

    #[test]
    fn russian_plural_forms_stay_when_russian() {
        assert_eq!(plural(1, "блок", "блока", "блоков"), "блок");
        assert_eq!(plural(3, "блок", "блока", "блоков"), "блока");
        assert_eq!(plural(11, "блок", "блока", "блоков"), "блоков");
        assert!(number_is_one("1") && !number_is_one("11") && !number_is_one("1,5"));
    }
}
