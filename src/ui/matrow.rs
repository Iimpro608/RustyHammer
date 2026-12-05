//! One row for a part's material: the ready choices as chips and «Свой материал…», which opens the editor's
//! material window. Every tool with ready materials uses it, so a choice looks and works the same everywhere.
//!
//! The window is shared with the faces tool: the row asks for it, and the choice comes back as the request the
//! row was given, pushed once the window picks (see [`take`]).

use std::sync::Mutex;

use bevy_egui::egui;

use crate::actions::{Action, Actions};
use crate::faces::FaceUi;
use crate::ui::theme;

type Then = Box<dyn FnOnce(String) -> Action + Send>;

/// The row (by mark) waiting for the material window, what its choice becomes, and whether the window is yet
/// to be opened.
static ASK: Mutex<Option<(String, Then, bool)>> = Mutex::new(None);
/// The window was asked for a model's material: it offers materials made for models too.
static FOR_MODEL: Mutex<bool> = Mutex::new(false);

/// Opens the material window for `mark`; the picked material becomes `then(name)`.
pub fn ask(mark: &str, then: impl FnOnce(String) -> Action + Send + 'static) {
    *FOR_MODEL.lock().unwrap_or_else(|e| e.into_inner()) = false;
    *ASK.lock().unwrap_or_else(|e| e.into_inner()) = Some((mark.to_string(), Box::new(then), true));
}

/// [`ask`] for a material that goes on a model.
pub fn ask_model(mark: &str, then: impl FnOnce(String) -> Action + Send + 'static) {
    ask(mark, then);
    *FOR_MODEL.lock().unwrap_or_else(|e| e.into_inner()) = true;
}

/// After the material window is drawn: opens it for a row that asked, and hands a pick to that row's request.
/// Runs before the other users of the window's pick.
pub fn take(f: &mut FaceUi, actions: &mut Actions) {
    let mut g = ASK.lock().unwrap_or_else(|e| e.into_inner());
    let Some((_, _, open)) = g.as_mut() else { return };
    if *open {
        *open = false;
        f.picked = None;
        f.replace_pick = false;
        f.target = true;
        f.browser = true;
        f.for_model = *FOR_MODEL.lock().unwrap_or_else(|e| e.into_inner());
        return;
    }
    if let Some(n) = f.picked.take() {
        if let Some((_, then, _)) = g.take() {
            actions.push(then(n));
        }
    } else if !f.browser {
        // closed without a choice
        *g = None;
        f.target = false;
    }
}

/// A short name for a material: its file name.
pub fn short(name: &str) -> String {
    let n = name.rsplit('/').next().unwrap_or(name).to_lowercase();
    crate::content::material_title(name).unwrap_or(n)
}

/// `label`, the ready `(name, material)` choices, and «Свой материал…». The chip of the material `cur` is lit;
/// one not among the ready ones lights the own chip, which then shows its name. Returns the ready choice
/// clicked; an own material is asked for in the window and sent as `then(name)`.
pub fn row(ui: &mut egui::Ui, label: &str, mark: &str, ready: &[(&str, &str)], cur: &str, tip: &str, then: impl FnOnce(String) -> Action + Send + 'static) -> Option<usize> {
    let mut out = None;
    let same = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
    let lit = ready.iter().position(|(_, m)| same(m, cur));
    ui.horizontal_wrapped(|ui| {
        ui.label(label);
        for (k, (name, _)) in ready.iter().enumerate() {
            let b = ui.selectable_label(lit == Some(k), *name).on_hover_text(tip);
            theme::mark(ui.ctx(), format!("{mark}:{k}"), b.rect);
            if b.clicked() && lit != Some(k) {
                out = Some(k);
            }
        }
        let text = match lit {
            None if !cur.is_empty() => format!("Свой: {}", short(cur)),
            // short, so a row of four ready ones and this one stays on one line in the narrow drawing panel
            _ => "Свой…".to_string(),
        };
        let hint = match lit {
            None if !cur.is_empty() => format!("{cur}\nНажмите — выбрать другой в окне материалов"),
            _ => "Свой материал: любой из окна материалов — игры, наборов или свой".to_string(),
        };
        let b = ui.selectable_label(lit.is_none() && !cur.is_empty(), text).on_hover_text(hint);
        theme::mark(ui.ctx(), format!("{mark}:own"), b.rect);
        if b.clicked() {
            ask(mark, then);
        }
    });
    out
}
