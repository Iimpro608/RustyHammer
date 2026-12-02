//! Mouse actions in hints: `{mouse:left}` in a text becomes a small mouse with the pressed button filled.
//!
//! The emblems are glyphs of `assets/MouseHints.ttf` (built by `scripts/mouse_font.py` from
//! `assets/mouse/*.svg`), a fallback font behind Fira, so every place egui draws text shows them at text
//! height on the text's baseline and wraps and measures them like letters. Each emblem is two characters:
//! the whole mouse, then its pressed part with zero advance over it; [`tint`] paints that part in the accent
//! after the frame is laid out. Where no picture can go (a window title, a log line) [`words`] gives
//! «ЛКМ», «ПКМ», «колесо».

/// One mouse action a hint can show.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Act {
    pub id: &'static str,
    /// The word for plain text and for the `ui` report.
    pub words: &'static str,
    base: char,
    press: char,
}

const fn act(id: &'static str, words: &'static str, n: u32) -> Act {
    // the font maps the emblems at U+E000 + n and their pressed parts at U+E010 + n
    let base = match char::from_u32(0xE000 + n) {
        Some(c) => c,
        None => ' ',
    };
    let press = match char::from_u32(0xE010 + n) {
        Some(c) => c,
        None => ' ',
    };
    Act { id, words, base, press }
}

pub const ACTS: &[Act] = &[
    act("left", "ЛКМ", 0),
    act("right", "ПКМ", 1),
    act("middle", "средняя кнопка", 2),
    act("wheel", "колесо", 3),
    act("double", "двойной щелчок ЛКМ", 4),
    act("drag", "тянуть с ЛКМ", 5),
    act("rdrag", "тянуть с ПКМ", 6),
];

pub fn by_id(id: &str) -> Option<&'static Act> {
    ACTS.iter().find(|a| a.id == id)
}

impl Act {
    /// The two characters of the emblem.
    pub fn glyphs(&self) -> String {
        [self.base, self.press].iter().collect()
    }
}

fn of_char(c: char) -> Option<&'static Act> {
    ACTS.iter().find(|a| a.base == c)
}

fn is_press(c: char) -> bool {
    ACTS.iter().any(|a| a.press == c)
}

/// `{mouse:left}` → the emblem; an unknown name stays as written.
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

/// Emblems and tokens as words: «ЛКМ по стене». For text that cannot carry a picture.
pub fn words(text: &str) -> String {
    words_as(text, |a| a.words.to_string())
}

/// The same with the words in brackets, «[ЛКМ] по стене»: the `ui` report, so a check tells an emblem from
/// a written «ЛКМ».
pub fn marked(text: &str) -> String {
    words_as(text, |a| format!("[{}]", a.words))
}

fn words_as(text: &str, w: impl Fn(&Act) -> String) -> String {
    let text = replace(text, |a| a.glyphs());
    if !text.chars().any(|c| ('\u{E000}'..='\u{E01F}').contains(&c)) {
        return text;
    }
    let mut out = String::with_capacity(text.len() + 16);
    for c in text.chars() {
        if let Some(a) = of_char(c) {
            out.push_str(&w(a));
        } else if !is_press(c) {
            out.push(c);
        }
    }
    out
}

/// Every string of a `ui` report with its emblems as bracketed words. A token still written as `{mouse:…}`
/// stays so: on screen it would be a bug a check has to see.
pub fn mark_json(v: &mut serde_json::Value) {
    match v {
        serde_json::Value::String(s) if s.chars().any(|c| ('\u{E000}'..='\u{E01F}').contains(&c)) => {
            *s = s.chars().filter_map(|c| match of_char(c) {
                Some(a) => Some(format!("[{}]", a.words)),
                None if is_press(c) => None,
                None => Some(c.to_string()),
            }).collect()
        }
        serde_json::Value::Array(a) => a.iter_mut().for_each(mark_json),
        serde_json::Value::Object(o) => o.values_mut().for_each(mark_json),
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
    match s {
        Shape::Vec(v) => v.iter_mut().for_each(|x| walk(x, clip, accent, report, out)),
        Shape::Text(t) => {
            if !t.galley.job.text.chars().any(is_press) {
                return;
            }
            let pos = t.pos;
            let lit = t.override_text_color.is_none();
            let g = Arc::make_mut(&mut t.galley);
            let text = if report { marked(&g.job.text) } else { String::new() };
            for pr in &mut g.rows {
                let rp = pr.pos;
                let row = Arc::make_mut(&mut pr.row);
                let mut last: Option<(&'static str, Rect, f32, f32)> = None;
                let (glyphs, mesh) = (&row.glyphs, &mut row.visuals.mesh);
                let letters = glyphs.iter().find(|g| of_char(g.chr).is_none() && !is_press(g.chr) && !g.chr.is_whitespace()).map(|g| g.pos.y + rp.y + pos.y);
                for gl in glyphs {
                    if let Some(a) = of_char(gl.chr) {
                        // text already in the accent (a key column) would swallow the lit button: its mouse goes light
                        let v0 = gl.first_vertex as usize;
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

    /// Lines that name the mouse in words on purpose: (file, a piece of the line, why).
    const EXCEPTIONS: &[(&str, &str, &str)] = &[
        ("tagger.rs", "колесо", "a cart wheel: a word of the catalogue search"),
    ];

    const STEMS: &[&str] = &["щелч", "щёлк", "щелк", "кликн", "пкм", "лкм", "правой кнопк", "правая кнопк", "правую кнопк", "левой кнопк", "левая кнопк", "левую кнопк", "кнопку мыши", "колесо", "колесом"];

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
            for (i, line) in text.lines().enumerate() {
                let t = line.trim_start();
                if ext == "rs" && t.starts_with("//") {
                    continue;
                }
                // a comment at the end of a code line: the first «//» outside a string
                let code = if ext == "rs" { line.match_indices("//").find(|(at, _)| line[..*at].matches('"').count() % 2 == 0).map_or(line, |(at, _)| &line[..at]) } else { line };
                // each string on its own: a token in one does not excuse a bare word in the next
                let pieces: Vec<&str> = if ext == "rs" { code.split('"').skip(1).step_by(2).collect() } else { vec![code] };
                if !pieces.iter().any(|s| !s.contains("{mouse:") && STEMS.iter().any(|w| s.to_lowercase().contains(w))) {
                    continue;
                }
                if EXCEPTIONS.iter().any(|(f, piece, _)| *f == name && line.contains(piece)) {
                    continue;
                }
                out.push(format!("{}:{}: {}", p.display(), i + 1, t.chars().take(140).collect::<String>()));
            }
        }
    }

    /// A hint that names a mouse action shows the emblem: see docs/MOUSE_HINTS.md.
    #[test]
    fn no_bare_mouse_words() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let mut bad = Vec::new();
        scan(&root.join("src"), "rs", &mut bad);
        scan(&root.join("assets/lessons"), "json", &mut bad);
        assert!(bad.is_empty(), "mouse words without {{mouse:…}} ({}):\n{}", bad.len(), bad.join("\n"));
    }

    #[test]
    fn font_has_every_emblem() {
        assert!(FONT.starts_with(&[0, 1, 0, 0]), "a TrueType font");
        for a in ACTS {
            assert!(a.base != ' ' && a.press != ' ', "{}", a.id);
        }
    }
}
