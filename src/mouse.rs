//! Mouse actions in hints: `{mouse:left}` in a text becomes a small chip, a mouse with the pressed button lit
//! and its short name beside it, «ЛКМ».
//!
//! The emblems are glyphs of `assets/MouseHints.ttf` (built by `scripts/mouse_font.py` from
//! `assets/mouse/*.svg`), a fallback font behind Fira, so every place egui draws text shows them at text
//! height on the text's baseline and wraps and measures them like letters. A chip is: an empty end glyph, the
//! whole mouse, its pressed part with zero advance over it, the name in the text's own letters, the other end.
//! [`tint`] paints the pressed part in the accent and the chip's rounded box behind it after the frame is laid
//! out. Where no picture can go (a window title, a log line, a search) [`words`] gives «ЛКМ», «ПКМ», «колесо».

/// One mouse action a hint can show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Act {
    pub id: &'static str,
    /// The word for plain text and for the `ui` report.
    pub words: &'static str,
    /// The name inside the chip, beside the mouse.
    pub label: &'static str,
    words_en: &'static str,
    label_en: &'static str,
    base: char,
    press: char,
}

const fn act(id: &'static str, words: &'static str, label: &'static str, words_en: &'static str, label_en: &'static str, n: u32) -> Act {
    // the font maps the emblems at U+E000 + n and their pressed parts at U+E010 + n
    let base = match char::from_u32(0xE000 + n) {
        Some(c) => c,
        None => ' ',
    };
    let press = match char::from_u32(0xE010 + n) {
        Some(c) => c,
        None => ' ',
    };
    Act { id, words, label, words_en, label_en, base, press }
}

pub const ACTS: &[Act] = &[
    act("left", "ЛКМ", "ЛКМ", "LMB", "LMB", 0),
    act("right", "ПКМ", "ПКМ", "RMB", "RMB", 1),
    act("middle", "средняя кнопка", "средняя", "middle button", "middle", 2),
    act("wheel", "колесо", "колесо", "wheel", "wheel", 3),
    act("double", "двойной щелчок ЛКМ", "2×ЛКМ", "double-click LMB", "2×LMB", 4),
    act("drag", "тянуть с ЛКМ", "ЛКМ", "drag with LMB", "LMB", 5),
    act("rdrag", "тянуть с ПКМ", "ПКМ", "drag with RMB", "RMB", 6),
];

/// The empty glyphs that open and close a chip: they take the room of its padding.
const CHIP_L: char = '\u{E020}';
const CHIP_R: char = '\u{E021}';

pub fn by_id(id: &str) -> Option<&'static Act> {
    ACTS.iter().find(|a| a.id == id)
}

impl Act {
    /// The words for plain text in the interface language.
    pub fn word(&self) -> &'static str {
        if crate::lang::en() { self.words_en } else { self.words }
    }

    /// The characters of the chip.
    pub fn glyphs(&self) -> String {
        let mut s = String::with_capacity(16);
        s.push(CHIP_L);
        s.push(self.base);
        s.push(self.press);
        s.push_str(if crate::lang::en() { self.label_en } else { self.label });
        s.push(CHIP_R);
        s
    }
}

fn of_char(c: char) -> Option<&'static Act> {
    ACTS.iter().find(|a| a.base == c)
}

fn is_press(c: char) -> bool {
    ACTS.iter().any(|a| a.press == c)
}

fn is_ours(c: char) -> bool {
    ('\u{E000}'..='\u{E02F}').contains(&c)
}

/// `{mouse:left}` → the chip; an unknown name stays as written.
pub fn fill(text: &str) -> String {
    replace(text, |a| a.glyphs())
}

fn replace(text: &str, with: impl Fn(&Act) -> String) -> String {
    if !text.contains("{mouse:") {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find("{mouse:") {
        out.push_str(&rest[..at]);
        let tail = &rest[at + 7..];
        match tail.find('}').and_then(|end| by_id(&tail[..end]).map(|a| (end, a))) {
            Some((end, a)) => {
                out.push_str(&with(a));
                rest = &tail[end + 1..];
            }
            None => {
                out.push_str("{mouse:");
                rest = tail;
            }
        }
    }
    out.push_str(rest);
    out
}

/// Chips back to their tokens, `{mouse:left}`: a laid-out hint is translated as the sentence it was written
/// as. `None` when the text has no chip.
pub fn unfill(text: &str) -> Option<String> {
    if !text.chars().any(is_ours) {
        return None;
    }
    Some(words_as(text, |a| format!("{{mouse:{}}}", a.id)))
}

/// Chips and tokens as words: «ЛКМ по стене». For text that cannot carry a picture.
pub fn words(text: &str) -> String {
    words_as(&replace(text, |a| a.glyphs()), |a| a.word().to_string())
}

/// The same with the words in brackets, «[ЛКМ] по стене»: the `ui` report, so a check tells a chip from a
/// written «ЛКМ».
pub fn marked(text: &str) -> String {
    words_as(&replace(text, |a| a.glyphs()), |a| format!("[{}]", a.word()))
}

/// Every chip of `text` as `w` of its action; the chip's own label goes with it.
fn words_as(text: &str, w: impl Fn(&Act) -> String) -> String {
    if !text.chars().any(is_ours) {
        return text.to_string();
    }
    let mut out = String::with_capacity(text.len() + 16);
    let mut chip: Option<Option<&Act>> = None;
    for c in text.chars() {
        match (c, chip) {
            (CHIP_L, _) => chip = Some(None),
            (CHIP_R, Some(a)) => {
                if let Some(a) = a {
                    out.push_str(&w(a));
                }
                chip = None;
            }
            (_, Some(None)) => chip = Some(of_char(c)),
            // the label inside a chip is said by the action's words
            (_, Some(Some(_))) => {}
            _ => match of_char(c) {
                Some(a) => out.push_str(&w(a)),
                None if is_ours(c) => {}
                None => out.push(c),
            },
        }
    }
    out
}

/// Every string of a `ui` report as it reads on screen, chips as bracketed words: a text kept with its tokens
/// (filled only when drawn) gets its keys and chips first.
pub fn mark_json(v: &mut serde_json::Value) {
    match v {
        serde_json::Value::String(s) if s.contains("{mouse:") || s.contains("{key:") => *s = words_as(&crate::cmds::fill(s), |a| format!("[{}]", a.word())),
        serde_json::Value::String(s) if s.chars().any(is_ours) => *s = words_as(s, |a| format!("[{}]", a.word())),
        serde_json::Value::Array(a) => a.iter_mut().for_each(mark_json),
        serde_json::Value::Object(o) => o.values_mut().for_each(mark_json),
        _ => {}
    }
}

/// Painted texts: chips as bracketed words, a token left as written (on screen it is a bug a check must see).
pub fn mark_painted(v: &mut serde_json::Value) {
    match v {
        serde_json::Value::String(s) if s.chars().any(is_ours) => *s = words_as(s, |a| format!("[{}]", a.word())),
        serde_json::Value::Array(a) => a.iter_mut().for_each(mark_painted),
        _ => {}
    }
}
pub const FONT: &[u8] = include_bytes!("../assets/MouseHints.ttf");

/// The emblem font: WF_MOUSE_FONT names another build of it, for comparing drawings in the editor.
pub fn font_data() -> bevy_egui::egui::FontData {
    use bevy_egui::egui::FontData;
    if let Some(b) = std::env::var_os("WF_MOUSE_FONT").and_then(|p| std::fs::read(p).ok()) {
        return FontData::from_owned(b);
    }
    FontData::from_static(FONT)
}

static PAINTED: std::sync::Mutex<Vec<Painted>> = std::sync::Mutex::new(Vec::new());

pub fn add(app: &mut bevy::prelude::App) {
    use bevy::prelude::*;
    use bevy_egui::EguiPostUpdateSet;
    app.add_systems(PostUpdate, tint_frame.after(EguiPostUpdateSet::EndPass).before(EguiPostUpdateSet::ProcessOutput));
}

fn tint_frame(mut q: bevy::prelude::Query<&mut bevy_egui::EguiFullOutput>) {
    static CONTROL: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    let report = *CONTROL.get_or_init(|| std::env::args().any(|a| a == "--control"));
    let mut all = Vec::new();
    for mut o in &mut q {
        let Some(f) = o.0.as_mut() else { continue };
        all.extend(tint(&mut f.shapes, crate::ui::theme::ACCENT, report));
    }
    if report {
        if let Ok(mut p) = PAINTED.lock() {
            *p = all;
        }
    }
}

/// The emblems of the last painted frame: `[{"act", "rect", "baseline", "letters", "height", "accent", "text"}]`.
pub fn report() -> serde_json::Value {
    let r4 = |r: bevy_egui::egui::Rect| [r.left(), r.top(), r.right(), r.bottom()];
    let p = PAINTED.lock().map(|p| p.clone()).unwrap_or_default();
    serde_json::Value::Array(
        p.iter().take(200).map(|e| serde_json::json!({"act": e.act, "rect": r4(e.rect), "baseline": e.baseline, "letters": e.letters, "height": e.text_height, "accent": e.accent, "text": e.text})).collect(),
    )
}

/// An emblem painted in the last frame, for the `ui` report: its action, where it is and the baseline of
/// the text it sits in.
#[derive(Clone, Debug)]
pub struct Painted {
    pub act: &'static str,
    pub rect: bevy_egui::egui::Rect,
    pub baseline: f32,
    /// Baseline of the letters in the same row, when it has any.
    pub letters: Option<f32>,
    pub text_height: f32,
    pub accent: bool,
    pub text: String,
}

/// Paints the pressed part of every emblem of the frame in the accent: the glyph's four vertices get the
/// colour, whatever the text around has. Returns the emblems painted when `report` is set.
pub fn tint(shapes: &mut [bevy_egui::egui::epaint::ClippedShape], accent: bevy_egui::egui::Color32, report: bool) -> Vec<Painted> {
    let mut out = Vec::new();
    for cs in shapes {
        walk(&mut cs.shape, cs.clip_rect, accent, report, &mut out);
    }
    out
}

fn walk(s: &mut bevy_egui::egui::Shape, clip: bevy_egui::egui::Rect, accent: bevy_egui::egui::Color32, report: bool, out: &mut Vec<Painted>) {
    use bevy_egui::egui::{Rect, Shape, pos2};
    use std::sync::Arc;
    let mut chips: Vec<(Rect, bevy_egui::egui::Color32)> = Vec::new();
    match s {
        Shape::Vec(v) => v.iter_mut().for_each(|x| walk(x, clip, accent, report, out)),
        Shape::Text(t) => {
            if !t.galley.job.text.chars().any(is_press) {
                return;
            }
            let pos = t.pos;
            let lit = t.override_text_color.is_none();
            let mut chip_col = t.fallback_color;
            let g = Arc::make_mut(&mut t.galley);
            let text = if report { marked(&g.job.text) } else { String::new() };
            for pr in &mut g.rows {
                let rp = pr.pos;
                let row = Arc::make_mut(&mut pr.row);
                let mut last: Option<(&'static str, Rect, f32, f32)> = None;
                let (glyphs, mesh) = (&row.glyphs, &mut row.visuals.mesh);
                let letters = glyphs.iter().find(|g| !is_ours(g.chr) && !g.chr.is_whitespace()).map(|g| g.pos.y + rp.y + pos.y);
                let mut open: Option<Rect> = None;
                for gl in glyphs {
                    let at = rp.to_vec2() + pos.to_vec2();
                    if gl.chr == CHIP_L {
                        open = Some(Rect::from_min_size(pos2(gl.pos.x, gl.pos.y - gl.font_ascent), bevy_egui::egui::vec2(0.0, gl.font_height)).translate(at));
                    } else if gl.chr == CHIP_R {
                        if let Some(o) = open.take() {
                            let r = Rect::from_x_y_ranges(o.left()..=gl.pos.x + gl.advance_width + at.x, o.y_range());
                            chips.push((r, chip_col));
                        }
                    } else if let Some(a) = of_char(gl.chr) {
                        // text already in the accent (a key column) would swallow the lit button: its mouse goes light
                        let v0 = gl.first_vertex as usize;
                        if let Some(v) = mesh.vertices.get(v0).filter(|_| !gl.uv_rect.is_nothing()) {
                            chip_col = v.color;
                        }
                        if lit && v0 + 4 <= mesh.vertices.len() && !gl.uv_rect.is_nothing() {
                            for v in &mut mesh.vertices[v0..v0 + 4] {
                                if v.color.to_opaque() == accent.to_opaque() {
                                    v.color = crate::ui::theme::TEXT.gamma_multiply(v.color.a() as f32 / 255.0);
                                }
                            }
                        }
                        let r = Rect::from_min_size(pos2(gl.pos.x, gl.pos.y - gl.font_ascent), bevy_egui::egui::vec2(gl.advance_width, gl.font_height));
                        last = Some((a.id, r.translate(rp.to_vec2() + pos.to_vec2()), gl.pos.y + rp.y + pos.y, gl.font_height));
                    } else if is_press(gl.chr) {
                        let v0 = gl.first_vertex as usize;
                        if lit && v0 + 4 <= mesh.vertices.len() && !gl.uv_rect.is_nothing() {
                            for v in &mut mesh.vertices[v0..v0 + 4] {
                                // a placeholder takes the widget's colour when painted; a set colour keeps its fade
                                let fade = if v.color == bevy_egui::egui::Color32::PLACEHOLDER { 1.0 } else { v.color.a() as f32 / 255.0 };
                                v.color = accent.gamma_multiply(fade);
                            }
                        }
                        if report {
                            // one clipped away (a scrolled list) is not on screen
                            if let Some((act, rect, baseline, text_height)) = last.take().filter(|(_, r, _, _)| r.intersects(clip)) {
                                out.push(Painted { act, rect, baseline, letters, text_height, accent: lit, text: text.chars().take(80).collect() });
                            }
                        }
                    }
                }
            }
        }
        _ => {}
    }
    if !chips.is_empty() {
        use bevy_egui::egui::{Color32, CornerRadius, Stroke, StrokeKind, epaint::RectShape};
        let text = std::mem::replace(s, Shape::Noop);
        let mut v: Vec<Shape> = chips
            .into_iter()
            .map(|(r, c)| {
                // the text's own colour, faint: on light and dark rows, in the accent column too
                let c = if c == Color32::PLACEHOLDER { crate::ui::theme::TEXT } else { c };
                Shape::Rect(RectShape::new(r.shrink2(bevy_egui::egui::vec2(0.0, 0.5)), CornerRadius::same(4), c.gamma_multiply(0.10), Stroke::new(1.0, c.gamma_multiply(0.45)), StrokeKind::Inside))
            })
            .collect();
        v.push(text);
        *s = Shape::Vec(v);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_become_emblems_and_words() {
        let t = fill("{mouse:left} по стене — выбрать, {mouse:nope}");
        assert!(t.starts_with(&by_id("left").unwrap().glyphs()));
        assert!(t.ends_with("{mouse:nope}"));
        assert_eq!(words(&t), "ЛКМ по стене — выбрать, {mouse:nope}");
        assert_eq!(marked("Alt + {mouse:left}"), "Alt + [ЛКМ]");
        assert_eq!(words("{mouse:wheel} — размер"), "колесо — размер");
        assert_eq!(fill("без мыши"), "без мыши");
    }

    /// A name is put in after the template is filled: a model called «{mouse:left}» stays its own letters.
    #[test]
    fn user_data_is_not_filled() {
        let name = "ящик {mouse:left} {key:edit.undo}";
        let shown = format!("«{name}» {}", fill("{mouse:right} — ещё"));
        assert!(shown.starts_with("«ящик {mouse:left} {key:edit.undo}» "));
        assert_eq!(shown.chars().filter(|c| *c == CHIP_L).count(), 1);
        let mut v = serde_json::json!([shown]);
        mark_painted(&mut v);
        assert_eq!(v[0], "«ящик {mouse:left} {key:edit.undo}» [ПКМ] — ещё");
    }

    /// Lines that name the mouse in words on purpose: (file, a piece of the line, why).
    const EXCEPTIONS: &[(&str, &str, &str)] = &[
        ("tagger.rs", "колесо", "a cart wheel: a word of the catalogue search"),
        ("mech.rs", "вентилятор, колесо", "a wheel that turns"),
        ("guide.rs", "вентилятор, колесо", "a wheel that turns"),
        ("mech.rs", "колесо мельницы", "a mill wheel"),
        ("mech.rs", "как колесо", "turning like a wheel"),
        ("mech.rs", "Колесо, мост", "a wheel, solid to stand on"),
    ];

    const STEMS: &[&str] = &["щелч", "щёлк", "щелк", "кликн", "пкм", "лкм", "правой кнопк", "правая кнопк", "правую кнопк", "левой кнопк", "левая кнопк", "левую кнопк", "кнопку мыши", "колесо", "колесом"];

    /// The string literals of a Rust source with the line each starts on: plain, byte and raw strings over
    /// several lines, escapes, char literals and comments taken apart properly.
    fn literals(src: &str) -> Vec<(usize, String)> {
        let b: Vec<char> = src.chars().collect();
        let (mut i, mut line, mut out) = (0, 1, Vec::new());
        while i < b.len() {
            let c = b[i];
            if c == '\n' {
                line += 1;
                i += 1;
            } else if c == '/' && b.get(i + 1) == Some(&'/') {
                while i < b.len() && b[i] != '\n' {
                    i += 1;
                }
            } else if c == '/' && b.get(i + 1) == Some(&'*') {
                i += 2;
                while i + 1 < b.len() && !(b[i] == '*' && b[i + 1] == '/') {
                    line += (b[i] == '\n') as usize;
                    i += 1;
                }
                i += 2;
            } else if c == 'r' && (b.get(i + 1) == Some(&'"') || b.get(i + 1) == Some(&'#')) && (i == 0 || !(b[i - 1].is_alphanumeric() || b[i - 1] == '_')) {
                let mut j = i + 1;
                let mut hashes = 0;
                while b.get(j) == Some(&'#') {
                    hashes += 1;
                    j += 1;
                }
                if b.get(j) != Some(&'"') {
                    i += 1;
                    continue;
                }
                let (start, mut s) = (line, String::new());
                j += 1;
                while j < b.len() && !(b[j] == '"' && (0..hashes).all(|h| b.get(j + 1 + h) == Some(&'#'))) {
                    line += (b[j] == '\n') as usize;
                    s.push(b[j]);
                    j += 1;
                }
                out.push((start, s));
                i = j + 1 + hashes;
            } else if c == '"' {
                let (start, mut s) = (line, String::new());
                let mut j = i + 1;
                while j < b.len() && b[j] != '"' {
                    if b[j] == '\\' {
                        // a line continuation swallows the break and the indent after it
                        if b.get(j + 1) == Some(&'\n') {
                            line += 1;
                            j += 2;
                            while b.get(j).is_some_and(|c| c.is_whitespace()) {
                                line += (b[j] == '\n') as usize;
                                j += 1;
                            }
                            continue;
                        }
                        s.push(b[j]);
                        s.push(*b.get(j + 1).unwrap_or(&' '));
                        j += 2;
                        continue;
                    }
                    line += (b[j] == '\n') as usize;
                    s.push(b[j]);
                    j += 1;
                }
                out.push((start, s));
                i = j + 1;
            } else if c == '\'' {
                // a char literal ('"', '\'', '\u{..}') is skipped whole; a lifetime is just a quote
                if b.get(i + 1) == Some(&'\\') {
                    let mut j = i + 2;
                    while j < b.len() && b[j] != '\'' {
                        j += 1;
                    }
                    i = j + 1;
                } else if b.get(i + 2) == Some(&'\'') {
                    i += 3;
                } else {
                    i += 1;
                }
            } else {
                i += 1;
            }
        }
        out
    }

    /// The strings of a lesson file, each with the key path it sits at.
    fn json_strings(v: &serde_json::Value, at: &str, out: &mut Vec<(String, String)>) {
        match v {
            serde_json::Value::String(s) => out.push((at.to_string(), s.clone())),
            serde_json::Value::Array(a) => a.iter().enumerate().for_each(|(i, x)| json_strings(x, &format!("{at}[{i}]"), out)),
            serde_json::Value::Object(o) => o.iter().for_each(|(k, x)| json_strings(x, &format!("{at}.{k}"), out)),
            _ => {}
        }
    }

    /// A text that names the mouse in words outside a token.
    fn bare(s: &str) -> bool {
        let low = replace(s, |_| String::new()).to_lowercase();
        STEMS.iter().any(|w| low.contains(w))
    }

    fn scan(dir: &std::path::Path, ext: &str, out: &mut Vec<String>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                scan(&p, ext, out);
                continue;
            }
            if p.extension().and_then(|x| x.to_str()) != Some(ext) {
                continue;
            }
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_string();
            if name == "mouse.rs" {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&p) else { continue };
            let found: Vec<(String, String)> = if ext == "rs" {
                literals(&text).into_iter().map(|(l, s)| (l.to_string(), s)).collect()
            } else {
                let mut v = Vec::new();
                if let Ok(j) = serde_json::from_str::<serde_json::Value>(&text) {
                    json_strings(&j, "", &mut v);
                }
                v
            };
            for (at, s) in found {
                if !bare(&s) || EXCEPTIONS.iter().any(|(f, piece, _)| *f == name && s.contains(piece)) {
                    continue;
                }
                out.push(format!("{}:{}: {}", p.display(), at, s.chars().take(140).collect::<String>()));
            }
        }
    }

    #[test]
    fn literals_are_read_whole() {
        let src = "let a = '\"'; // \"щелчок\" in a comment\nlet b = \"one\\\n    two\";\nlet c = r#\"raw \"q\" щёлк\"#;\n/* \"кликнуть\" */ let d = \"x\";";
        let l = literals(src);
        let texts: Vec<&str> = l.iter().map(|(_, s)| s.as_str()).collect();
        assert_eq!(texts, vec!["onetwo", "raw \"q\" щёлк", "x"]);
        assert_eq!(l[1].0, 4);
        assert!(bare("Щёлкните по стене") && !bare("{mouse:left} по стене") && bare("{mouse:left} или щелчком"));
    }

    /// A hint that names a mouse action shows the chip: see docs/MOUSE_HINTS.md.
    #[test]
    fn no_bare_mouse_words() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut bad = Vec::new();
        scan(&root.join("src"), "rs", &mut bad);
        scan(&root.join("assets/lessons"), "json", &mut bad);
        assert!(bad.is_empty(), "mouse words without {{mouse:…}} ({}):\n{}", bad.len(), bad.join("\n"));
    }

    /// Texts put together at run time from tables: the rows of «Клавиши сейчас» and «Внутри инструментов».
    #[test]
    fn built_texts_have_no_bare_mouse_words() {
        let mut bad = Vec::new();
        for (title, rows) in crate::ui::keypanel::FIXED {
            for (k, w) in rows.iter() {
                let row = format!("{k} {w}");
                if bare(&row) {
                    bad.push(format!("{title}: {row}"));
                }
            }
        }
        assert!(bad.is_empty(), "{bad:?}");
    }
    /// The chords of commands that can be rebound, as their default keys are written: «Ctrl+Z», «Ctrl+D»…
    /// A key with no modifier (R, M, Delete) and the tools' own keys (Alt, Ctrl, Enter, Backspace, Esc) are not
    /// commands' and stay words.
    fn default_chords() -> Vec<(String, &'static str)> {
        let mut v = Vec::new();
        for d in crate::cmds::DEFS {
            for k in d.keys.iter().filter(|k| k.ctrl || k.alt || k.shift) {
                v.push((crate::cmds::key_name(k), d.id));
            }
        }
        v
    }

    /// `chord` standing on its own in `s`: «Ctrl+Z» but not «Ctrl+Z» inside «Ctrl+Shift+Z» or «Ctrl+ZX».
    fn has_chord(s: &str, chord: &str) -> bool {
        let edge = |c: Option<char>| c.is_none_or(|c| !(c.is_alphanumeric() || c == '+'));
        s.match_indices(chord).any(|(i, _)| edge(s[..i].chars().next_back()) && edge(s[i + chord.len()..].chars().next()))
    }

    /// A hint names a command's key by its token (`{key:edit.undo}`), so it follows the keys set in «Настройки».
    #[test]
    fn hints_name_rebindable_keys_by_token() {
        let chords = default_chords();
        assert!(chords.iter().any(|(c, _)| c == "Ctrl+Z"), "{chords:?}");
        assert!(has_chord("Ctrl+Z — назад", "Ctrl+Z") && !has_chord("Ctrl+Shift+Z", "Ctrl+Z") && !has_chord("{key:edit.undo}", "Ctrl+Z"));
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut bad = Vec::new();
        let mut look = |p: &std::path::Path, found: Vec<(String, String)>| {
            for (at, s) in found {
                // a text about Hammer names Hammer's own keys («Как в Hammer», groups read from a Hammer map)
                if s.contains("Hammer") {
                    continue;
                }
                if let Some((c, id)) = chords.iter().find(|(c, _)| has_chord(&s, c)) {
                    bad.push(format!("{}:{at}: {c} ({id}): {}", p.display(), s.chars().take(120).collect::<String>()));
                }
            }
        };
        fn walk(d: &std::path::Path, ext: &str, out: &mut Vec<std::path::PathBuf>) {
            for e in std::fs::read_dir(d).into_iter().flatten().flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, ext, out);
                } else if p.extension().and_then(|x| x.to_str()) == Some(ext) {
                    out.push(p);
                }
            }
        }
        let mut files = Vec::new();
        walk(&root.join("src"), "rs", &mut files);
        for p in &files {
            // the key table itself, its parser and this guard spell keys out on purpose
            let name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default();
            if matches!(name, "cmds.rs" | "mouse.rs" | "keybind.rs") {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(p) else { continue };
            // unit tests spell keys out to test the key table
            let text = text.split("#[cfg(test)]").next().unwrap_or_default();
            look(p, literals(text).into_iter().map(|(l, s)| (l.to_string(), s)).collect());
        }
        let mut files = Vec::new();
        walk(&root.join("assets/lessons"), "json", &mut files);
        for p in &files {
            let mut v = Vec::new();
            if let Ok(j) = std::fs::read_to_string(p).map(|t| serde_json::from_str::<serde_json::Value>(&t)) {
                if let Ok(j) = j {
                    json_strings(&j, "", &mut v);
                }
            }
            look(p, v);
        }
        for (title, rows) in crate::ui::keypanel::FIXED {
            look(std::path::Path::new("keypanel::FIXED"), rows.iter().map(|(k, w)| (title.to_string(), format!("{k} {w}"))).collect());
        }
        assert!(bad.is_empty(), "keys of commands written out instead of {{key:…}} ({}):\n{}", bad.len(), bad.join("\n"));
    }

    #[test]
    fn font_has_every_emblem() {
        assert!(FONT.starts_with(&[0, 1, 0, 0]), "a TrueType font");
        for a in ACTS {
            assert!(a.base != ' ' && a.press != ' ', "{}", a.id);
        }
    }
}
