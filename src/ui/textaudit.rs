//! Text that runs out of its box or lies over other text, read off the shapes egui is about to paint. Only with
//! `--control`: the `ui` report carries what the last frame found, and the walker check opens every menu,
//! window and card and asserts it is empty.

use std::sync::{Mutex, OnceLock};

use bevy::prelude::*;
use bevy_egui::{EguiFullOutput, EguiPostUpdateSet, egui};
use serde_json::{Value, json};

/// Past the edge or over each other by more than this, in points: antialiasing and italics stay quiet.
const SLACK: f32 = 2.0;

#[derive(Clone, Debug)]
struct Text {
    clip: egui::Rect,
    rect: egui::Rect,
    /// Each painted line apart: a wrapped label's bounding box also covers the free end of its last line,
    /// where the next label of a wrapped row goes on.
    rows: Vec<egui::Rect>,
    text: String,
    /// Paint order among texts and covers.
    at: usize,
}

/// What is painted, in order: texts, and opaque boxes that hide what was painted before them (a menu or a
/// window over a panel).
#[derive(Default)]
struct Painted {
    texts: Vec<Text>,
    covers: Vec<(usize, egui::Rect)>,
    n: usize,
    /// Every text of the frame, longer than `Text::text`: a check reads what a tooltip or a hint says. Kept only
    /// once a check asks for it ([`want_lines`]); `full` says the frame had more than [`LINES`].
    lines: Vec<String>,
    full: bool,
}

/// Texts of a frame kept for the report at most.
const LINES: usize = 2000;

static WANT_LINES: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// `ui` with `lines: true`: from now on the report carries every painted text in `texts.lines`.
pub fn want_lines(on: bool) {
    WANT_LINES.store(on, std::sync::atomic::Ordering::Relaxed);
}

fn found() -> &'static Mutex<Value> {
    static F: OnceLock<Mutex<Value>> = OnceLock::new();
    F.get_or_init(|| Mutex::new(Value::Null))
}

/// What the last painted frame got wrong: `{"texts": n, "cut": [...], "overlap": [...]}`.
pub fn report() -> Value {
    found().lock().unwrap().clone()
}

pub fn add(app: &mut App) {
    if std::env::args().any(|a| a == "--control") {
        app.add_systems(PostUpdate, grab.after(EguiPostUpdateSet::EndPass).before(EguiPostUpdateSet::ProcessOutput));
    }
}

fn grab(q: Query<&EguiFullOutput>) {
    let mut p = Painted::default();
    let want = WANT_LINES.load(std::sync::atomic::Ordering::Relaxed);
    for o in &q {
        let Some(f) = &o.0 else { continue };
        for cs in &f.shapes {
            walk(&cs.shape, cs.clip_rect, want, &mut p);
        }
    }
    *found().lock().unwrap() = audit_painted(&p);
}

fn walk(s: &egui::Shape, clip: egui::Rect, want: bool, out: &mut Painted) {
    match s {
        egui::Shape::Vec(v) => {
            for x in v {
                walk(x, clip, want, out);
            }
        }
        egui::Shape::Text(t) => {
            let text: String = t.galley.text().chars().take(48).collect();
            if want && !text.trim().is_empty() {
                if out.lines.len() < LINES {
                    out.lines.push(t.galley.text().chars().take(200).collect());
                } else {
                    out.full = true;
                }
            }
            if !text.trim().is_empty() {
                out.n += 1;
                // a label that goes on mid-row is laid out from the row's start with a leading space
                let rows = t.galley.rows.iter().filter(|r| !r.glyphs.is_empty()).map(|r| r.rect_without_leading_space().translate(t.pos.to_vec2())).collect();
                out.texts.push(Text { clip, rect: t.visual_bounding_rect(), rows, text, at: out.n });
            }
        }
        egui::Shape::Rect(r) if r.fill.a() >= 230 && r.rect.width() > 40.0 && r.rect.height() > 20.0 => {
            out.n += 1;
            out.covers.push((out.n, r.rect.intersect(clip)));
        }
        _ => {}
    }
}

static SCREEN: Mutex<Option<(egui::Rect, f32)>> = Mutex::new(None);

/// The window in points, as the pass that painted the texts laid it out, and its window pixels per point: the
/// report gives rects in window pixels, as the marks.
pub fn set_screen(r: egui::Rect, zoom: f32) {
    *SCREEN.lock().unwrap() = Some((r, zoom));
}

fn zoom() -> f32 {
    SCREEN.lock().unwrap().map_or(1.0, |s| s.1)
}

/// Shown text running past the window: a box drawn bigger than the window (a window taller than the work area,
/// a hint at the edge) clips it to itself, not to the screen, so the side audit never sees it.
fn offscreen(texts: &[Text], screen: egui::Rect) -> Vec<Value> {
    texts
        .iter()
        .filter(|t| t.clip.is_finite() && t.rect.is_finite())
        .map(|t| (t, t.rect.intersect(t.clip)))
        .filter(|(_, v)| v.width() > SLACK && v.height() > SLACK)
        .filter(|(_, v)| v.right() > screen.right() + SLACK || v.bottom() > screen.bottom() + SLACK || v.left() < screen.left() - SLACK || v.top() < screen.top() - SLACK)
        .map(|(t, v)| json!({"text": t.text, "rect": r4(v), "screen": r4(screen)}))
        .collect()
}

fn audit_painted(p: &Painted) -> Value {
    let mut v = audit_with(&p.texts, &p.covers);
    let screen = SCREEN.lock().unwrap().map(|s| s.0);
    if let Some(s) = screen {
        v["offscreen"] = json!(offscreen(&p.texts, s));
    }
    v["lines"] = json!(p.lines);
    v["lines_full"] = json!(p.full);
    v
}

#[cfg(test)]
fn audit(texts: &[Text]) -> Value {
    audit_with(texts, &[])
}

/// Text cut at the side of its box (top and bottom are left to scrolling), and two texts of one box over each
/// other with nothing painted between them.
fn audit_with(texts: &[Text], covers: &[(usize, egui::Rect)]) -> Value {
    let shown: Vec<&Text> = texts.iter().filter(|t| t.clip.intersects(t.rect) && t.clip.is_finite() && t.rect.is_finite()).collect();
    let cut: Vec<Value> = shown
        .iter()
        // a one-line field clips to itself and scrolls its text sideways: that is not cut
        .filter(|t| t.clip.height() > t.rect.height() * 1.8)
        .filter(|t| t.rect.right() > t.clip.right() + SLACK || t.rect.left() < t.clip.left() - SLACK)
        .map(|t| json!({"text": t.text, "rect": r4(t.rect), "box": r4(t.clip)}))
        .collect();
    let mut overlap = Vec::new();
    for (i, a) in shown.iter().enumerate() {
        for b in &shown[i + 1..] {
            if a.clip != b.clip {
                continue;
            }
            if a.text == b.text {
                continue;
            }
            // a box painted between the two hides the first: a menu over a window is not text over text
            let (lo, hi) = (a.at.min(b.at), a.at.max(b.at));
            let crosses = a.rows.iter().any(|ra| {
                b.rows.iter().any(|rb| {
                    let x = ra.intersect(*rb);
                    x.width() > SLACK && x.height() > SLACK && !covers.iter().any(|(k, r)| *k > lo && *k < hi && r.contains_rect(x))
                })
            });
            if crosses {
                overlap.push(json!({"a": a.text, "b": b.text, "a_rect": r4(a.rect), "b_rect": r4(b.rect)}));
            }
        }
    }
    json!({"texts": shown.len(), "cut": cut, "overlap": overlap})
}

fn r4(r: egui::Rect) -> [f32; 4] {
    let z = zoom();
    [(r.left() * z).round(), (r.top() * z).round(), (r.right() * z).round(), (r.bottom() * z).round()]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(clip: [f32; 4], rect: [f32; 4], text: &str) -> Text {
        Text { clip: r(clip), rect: r(rect), rows: vec![r(rect)], text: text.into(), at: 0 }
    }

    fn r(v: [f32; 4]) -> egui::Rect {
        egui::Rect::from_min_max(egui::pos2(v[0], v[1]), egui::pos2(v[2], v[3]))
    }

    #[test]
    fn a_label_going_on_after_a_wrapped_one_is_not_over_it() {
        let b = [0.0, 0.0, 400.0, 200.0];
        // «Откуда модели… стандартные / игры 99» wraps; «· пакеты проекта не собраны» goes on after «игры 99»
        let first = Text { clip: r(b), rect: r([0.0, 0.0, 326.0, 31.0]), rows: vec![r([0.0, 0.0, 326.0, 15.0]), r([0.0, 16.0, 46.0, 31.0])], text: "Откуда модели".into(), at: 0 };
        let next = Text { clip: r(b), rect: r([49.0, 16.0, 219.0, 31.0]), rows: vec![r([49.0, 16.0, 219.0, 31.0])], text: "· пакеты".into(), at: 1 };
        assert!(audit(&[first.clone(), next])["overlap"].as_array().unwrap().is_empty());
        // on the wrapped line itself it is still over it
        let over = Text { clip: r(b), rect: r([30.0, 16.0, 200.0, 31.0]), rows: vec![r([30.0, 16.0, 200.0, 31.0])], text: "· пакеты".into(), at: 1 };
        assert_eq!(audit(&[first, over])["overlap"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn finds_cut_and_overlapping_text() {
        let b = [0.0, 0.0, 100.0, 100.0];
        let v = audit(&[t(b, [10.0, 10.0, 90.0, 24.0], "а"), t(b, [10.0, 20.0, 90.0, 34.0], "б"), t(b, [10.0, 40.0, 130.0, 54.0], "в"), t(b, [10.0, 90.0, 60.0, 120.0], "г")]);
        assert_eq!(v["cut"].as_array().unwrap().len(), 1, "{v}");
        assert_eq!(v["overlap"].as_array().unwrap().len(), 1, "{v}");
        // text scrolled half out of a box at the bottom is not cut, and texts of two boxes never overlap
        let v = audit(&[t(b, [10.0, 10.0, 90.0, 24.0], "а"), t([0.0, 0.0, 50.0, 50.0], [10.0, 10.0, 40.0, 24.0], "б")]);
        assert!(v["cut"].as_array().unwrap().is_empty() && v["overlap"].as_array().unwrap().is_empty(), "{v}");
    }
}
