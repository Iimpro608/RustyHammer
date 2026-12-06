//! The number or name being typed into a card. Its text lives here, owned by the editor and kept from frame to frame,
//! not inside the widget: whatever comes next (a press in the view, save, build, open, another thing picked,
//! the card going away) writes it at once for the thing it was typed for.

use std::sync::Mutex;

use bevy::prelude::World;
use bevy_egui::egui;

use crate::actions::Action;

/// What a typed number belongs to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Owner {
    /// An entity (a point thing or a brush thing).
    Ent(u64),
    /// One brush.
    Brush(u64),
    /// The map as a whole: its areas, its world settings.
    Map,
}

type Write = Box<dyn FnOnce(&str) -> Option<Action> + Send>;

struct Field {
    id: egui::Id,
    owner: Owner,
    text: String,
    /// The text when typing began: unchanged, nothing is written.
    first: String,
    /// What writing the text does, made when typing began, for that thing; None writes nothing.
    write: Write,
    width: f32,
    fresh: bool,
    /// The ui pass the field was last drawn in.
    seen: u64,
    /// Enter, or the focus went elsewhere: to be written before anything else runs.
    done: bool,
}

static FIELD: Mutex<Option<Field>> = Mutex::new(None);

/// A number field drawn by `num`: the response, and whether it is the typed text (the caller's own drag and
/// commit handling is then off).
pub struct Typed {
    pub resp: egui::Response,
    pub typing: bool,
}

/// A number of `owner`: the drag value `dv` as it is, or, once it is clicked or tabbed into, a text field over
/// the editor's own text. `text` is what the field shows, `parse` reads what was typed (None: not a number),
/// `write` makes the action that writes the number for `owner` (clamping it to its range).
pub fn num(
    ui: &mut egui::Ui,
    owner: Owner,
    id: egui::Id,
    dv: egui::DragValue<'_>,
    text: impl FnOnce() -> String,
    parse: impl Fn(&str) -> Option<f64> + Send + 'static,
    write: impl FnOnce(f64) -> Option<Action> + Send + 'static,
) -> Typed {
    let pass = ui.ctx().cumulative_pass_nr();
    let mut g = FIELD.lock().unwrap();
    if let Some(f) = g.as_mut().filter(|f| f.id == id && f.owner == owner && !f.done) {
        f.seen = pass;
        let te = id.with("typed");
        let resp = ui.add_sized([f.width, 22.0], egui::TextEdit::singleline(&mut f.text).id(te));
        if f.fresh {
            f.fresh = false;
            resp.request_focus();
            let mut st = egui::TextEdit::load_state(ui.ctx(), te).unwrap_or_default();
            st.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::default(), egui::text::CCursor::new(f.text.chars().count()))));
            st.store(ui.ctx(), te);
        } else if resp.lost_focus() {
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                *g = None;
            } else {
                f.done = true;
            }
        }
        return Typed { resp, typing: true };
    }
    let resp = ui.add(dv);
    if g.is_none() && resp.has_focus() && !resp.dragged() {
        let t = text();
        let write = move |t: &str| parse(t).filter(|v| v.is_finite()).and_then(write);
        *g = Some(Field { id, owner, first: t.clone(), text: t, write: Box::new(write), width: resp.rect.width(), fresh: true, seen: pass, done: false });
    }
    Typed { resp, typing: false }
}

/// A line of text of `owner` (a name), kept as `num` keeps a number: the field shows `shown` until it is typed
/// into, then the editor's own text; `write` makes the action for `owner` from what was typed. `look` sets the
/// field's width, hint and the like. Escape drops the text.
pub fn text(
    ui: &mut egui::Ui,
    owner: Owner,
    id: egui::Id,
    shown: &str,
    look: impl FnOnce(egui::TextEdit<'_>) -> egui::TextEdit<'_>,
    write: impl FnOnce(&str) -> Option<Action> + Send + 'static,
) -> Typed {
    let pass = ui.ctx().cumulative_pass_nr();
    let te = id.with("typed");
    let mut g = FIELD.lock().unwrap();
    if let Some(f) = g.as_mut().filter(|f| f.id == id && f.owner == owner && !f.done) {
        f.seen = pass;
        let resp = ui.add(look(egui::TextEdit::singleline(&mut f.text).id(te)));
        if resp.lost_focus() {
            if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                *g = None;
            } else {
                f.done = true;
            }
        }
        return Typed { resp, typing: true };
    }
    let mut t = shown.to_string();
    let resp = ui.add(look(egui::TextEdit::singleline(&mut t).id(te)));
    if g.is_none() && resp.has_focus() {
        *g = Some(Field { id, owner, first: shown.to_string(), text: t, write: Box::new(write), width: resp.rect.width(), fresh: false, seen: pass, done: false });
    }
    Typed { resp, typing: false }
}

/// After the cards: a field whose card was not drawn (another thing picked by any way, the card closed) is done.
pub fn end_pass(ctx: &egui::Context) {
    let pass = ctx.cumulative_pass_nr();
    if let Some(f) = FIELD.lock().unwrap().as_mut() {
        if f.seen != pass {
            f.done = true;
        }
    }
}

/// A number is being typed.
pub fn active() -> bool {
    FIELD.lock().unwrap().is_some()
}

/// The typed text written now for its own thing, the field closed. Nothing is written when the text was not
/// changed, is not a number, or the thing is gone.
pub fn flush(world: &mut World) {
    // while things fall the map takes no edits (drop.rs): the text waits and is written once they are down
    if world.get_resource::<crate::drop::Dropping>().is_some_and(|d| d.active()) {
        return;
    }
    let Some(f) = FIELD.lock().unwrap().take() else { return };
    // a field still typed into gives up the keys; one already left must not take them from where they went
    if !f.done {
        if let Some(mut u) = world.get_resource_mut::<crate::ui::UiState>() {
            u.drop_focus();
        }
    }
    if f.text.trim() == f.first.trim() {
        return;
    }
    let there = world.get_resource::<crate::editor::Editor>().is_some_and(|ed| match f.owner {
        Owner::Ent(id) => ed.doc.head(id).is_some(),
        Owner::Brush(id) => ed.doc.solid(id).is_some(),
        Owner::Map => true,
    });
    if !there {
        return;
    }
    if let Some(a) = (f.write)(&f.text) {
        crate::actions::run_now(world, a);
    }
}

/// Written when Enter was pressed or the field was left.
pub fn flush_done(world: &mut World) {
    let done = FIELD.lock().unwrap().as_ref().is_some_and(|f| f.done);
    if done {
        flush(world);
    }
}

/// A number with a decimal comma, as the cards show it.
pub fn comma(v: f64, decimals: usize, suffix: &str) -> String {
    let t = format!("{v:.decimals$}");
    let t = if t.contains('.') { t.trim_end_matches('0').trim_end_matches('.').to_string() } else { t };
    format!("{}{suffix}", t.replace('.', ","))
}

/// Reads a number with a comma or a dot, the suffix allowed after it.
pub fn parse_comma(suffix: &'static str) -> impl Fn(&str) -> Option<f64> + Send + 'static {
    move |t: &str| {
        let t = t.trim();
        let s = suffix.trim();
        let t = if s.is_empty() { t } else { t.trim_end_matches(s) };
        super::prop::finite(&t.trim().replace(',', "."))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commas_read_and_shown() {
        assert_eq!(comma(2.5, 1, " с"), "2,5 с");
        assert_eq!(comma(30.0, 1, ""), "30");
        let p = parse_comma(" об/мин");
        assert_eq!(p("2,5"), Some(2.5));
        assert_eq!(p("30.0 об/мин"), Some(30.0));
        assert_eq!(p("NaN"), None);
        assert_eq!(p("inf"), None);
    }

    /// Fields that take what was typed when they are left, outside `num` and `text`: none of them writes the map.
    /// A field of the map taking its text on `lost_focus` loses it to Ctrl+S, a click in the view or another
    /// thing picked; it goes through `num` or `text` instead.
    const NOT_THE_MAP: &[(&str, &str, &str)] = &[
        ("brushes.rs", "Button::new(\"Запомнить\")", "a structure's name in the catalogue"),
        ("nav.rs", "n.path_edit", "the path of the navigation tool, a setting"),
        ("browser.rs", "let enter = r.lost_focus()", "a search, run on Enter"),
        ("card.rs", "|| (r.lost_focus() && ui.input", "a new key needs its name and value: added by Enter or the button"),
        ("extra.rs", "Сохранить вариант", "a saved version's name"),
        ("files_win.rs", "if r.lost_focus() {", "the project's paths, not the map"),
        ("foliage.rs", "let enter = r.lost_focus()", "a plant set's name"),
        ("packs.rs", "packs:rename_ok", "a content pack's name"),
        ("newmap.rs", "num_focus |=", "the size of a map not made yet: Enter only keeps «Создать» from firing"),
        ("prefabs.rs", "lost_focus() && ui.input", "a prefab's name in the catalogue"),
        ("gate.rs", "let enter = resp.lost_focus()", "the access key, sent on Enter"),
    ];

    #[test]
    fn map_fields_go_through_the_buffer() {
        fn scan(dir: &std::path::Path, out: &mut Vec<String>) {
            for e in std::fs::read_dir(dir).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    scan(&p, out);
                    continue;
                }
                let name = p.file_name().and_then(|n| n.to_str()).unwrap_or_default().to_string();
                if !name.ends_with(".rs") || name == "typing.rs" {
                    continue;
                }
                let text = std::fs::read_to_string(&p).unwrap();
                let code = text.split("#[cfg(test)]").next().unwrap_or_default();
                for (i, line) in code.lines().enumerate() {
                    if line.contains("lost_focus()") && !NOT_THE_MAP.iter().any(|(f, piece, _)| *f == name && line.contains(piece)) {
                        out.push(format!("{}:{}: {}", p.display(), i + 1, line.trim()));
                    }
                }
            }
        }
        let mut bad = Vec::new();
        scan(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut bad);
        assert!(bad.is_empty(), "fields taking typed text on lost_focus outside typing::num / typing::text ({}):
{}", bad.len(), bad.join("
"));
    }
}
