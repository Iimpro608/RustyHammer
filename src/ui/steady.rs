//! Layout that cannot settle: a mark, a window area or a widget that swings between two places or sizes from
//! frame to frame, or goes from the screen and comes back, while nothing is pressed or moved. Each frame's layout that depends on the last one's result can flip
//! back and forth at a boundary faster than the eye follows; the control port reports the swings (`ui` →
//! `steady`) for scripts/checks/ui_steady.py.

use bevy_egui::egui::{self, Rect};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::Mutex;

/// A swing is A, B, A over the last three frames; a fade or a slide moves one way and is not counted.
const KEEP: usize = 3;
/// Changes under half a point are rounding, not a move.
const SAME: f32 = 0.5;

/// Areas with a name of their own, so a swing reads as more than a hash.
const AREAS: &[&str] = &["keys_now", "daylight", "tool_group_row", "starter_tiles", "lesson_card", "lesson_offer", "toasts", "status_toast"];

#[derive(Default)]
struct Steady {
    seen: HashMap<String, VecDeque<Rect>>,
    /// Name → swings counted, and the two rects of the last one.
    swings: BTreeMap<String, (u32, Rect, Rect)>,
    /// Name → moves well after the last input (fades and slides are over by then), and its last two rects: a
    /// layout going round more than two states shows here rather than as a swing.
    moves: BTreeMap<String, (u32, Rect, Rect)>,
    /// Frames looked at with no input in them.
    still: u64,
    last_input: f64,
    /// Where the repaints asked for in settled frames came from, and how many.
    causes: BTreeMap<String, u32>,
    /// Name → the frame it went from the screen and where it was: one back within [`BLINK`] frames blinked.
    gone: HashMap<String, (u64, Rect)>,
    /// Name → blinks counted, with where it was before and after the last one.
    blinks: BTreeMap<String, (u32, Rect, Rect)>,
}

/// Frames within which a thing that went and came back counts as a blink rather than as closed and reopened.
const BLINK: u64 = 12;

/// Seconds after an input past which a move is the layout's own.
const SETTLED: f64 = 0.6;

static STEADY: Mutex<Option<Steady>> = Mutex::new(None);

fn same(a: Rect, b: Rect) -> bool {
    (a.min - b.min).abs().max_elem() < SAME && (a.max - b.max).abs().max_elem() < SAME
}

/// Whether anything came in this frame that may move the layout on purpose: the pointer, a button, a key, the wheel.
fn input(ctx: &egui::Context) -> bool {
    ctx.input(|i| {
        i.pointer.delta() != egui::Vec2::ZERO
            || i.pointer.any_down()
            || i.events.iter().any(|e| {
                matches!(e, egui::Event::PointerMoved(_) | egui::Event::PointerButton { .. } | egui::Event::Key { .. } | egui::Event::Text(_) | egui::Event::MouseWheel { .. } | egui::Event::Zoom(_) | egui::Event::PointerGone)
            })
    })
}

/// Looks at the marks of the pass just done and the window areas shown, once per frame.
pub fn track(ctx: &egui::Context, marks: &[super::theme::Mark]) {
    let moved_on_purpose = input(ctx);
    let mut now: HashMap<String, Rect> = HashMap::new();
    for (n, r, _) in marks {
        now.insert(n.clone(), *r);
    }
    let known: HashMap<egui::Id, &str> = AREAS.iter().map(|n| (egui::Id::new(*n), *n)).collect();
    let mut layer_name: HashMap<egui::LayerId, String> = HashMap::new();
    ctx.memory(|m| {
        for l in m.areas().visible_layer_ids() {
            let name = known.get(&l.id).map_or_else(|| format!("{:?}", l.id), |n| (*n).to_string());
            if let Some(r) = m.area_rect(l.id) {
                now.insert(format!("area:{name}"), r);
            }
            layer_name.insert(l, name);
        }
    });
    // every widget of the last pass: a row that shifts inside a card that stays put shows only here
    ctx.viewport(|v| {
        for (l, ws) in v.prev_pass.widgets.layers() {
            let Some(ln) = layer_name.get(l) else { continue };
            for w in ws {
                now.insert(format!("widget:{ln}:{:?}", w.id), w.rect);
            }
        }
    });
    let mut g = STEADY.lock().unwrap();
    let st = g.get_or_insert_with(Steady::default);
    let t = ctx.input(|i| i.time);
    if moved_on_purpose {
        // what follows an input is a new layout, not a swing of the old one
        st.seen.clear();
        st.gone.clear();
        st.last_input = t;
        return;
    }
    st.still += 1;
    let settled = t - st.last_input > SETTLED;
    if settled {
        // who keeps the frames coming while nothing happens
        for c in ctx.repaint_causes() {
            *st.causes.entry(c.to_string()).or_default() += 1;
        }
    }
    let frame = st.still;
    let went: Vec<(String, Rect)> = st.seen.iter().filter(|(n, _)| !now.contains_key(*n)).filter_map(|(n, q)| q.back().map(|r| (n.clone(), *r))).collect();
    for (n, r) in went {
        st.gone.insert(n, (frame, r));
    }
    st.gone.retain(|_, (f, _)| frame - *f <= BLINK);
    st.seen.retain(|n, _| now.contains_key(n));
    for (n, r) in now {
        if !st.seen.contains_key(&n) {
            if let Some((_, was)) = st.gone.remove(&n) {
                let b = st.blinks.entry(n.clone()).or_insert((0, was, r));
                b.0 += 1;
                b.1 = was;
                b.2 = r;
            }
        }
        let q = st.seen.entry(n.clone()).or_default();
        if let Some(&p) = q.back().filter(|p| settled && !same(**p, r)) {
            let m = st.moves.entry(n.clone()).or_insert((0, p, r));
            m.0 += 1;
            m.1 = p;
            m.2 = r;
        }
        q.push_back(r);
        while q.len() > KEEP {
            q.pop_front();
        }
        if let (Some(&a), Some(&b), Some(&c)) = (q.front(), q.get(1), q.get(2)) {
            if same(a, c) && !same(a, b) {
                let s = st.swings.entry(n).or_insert((0, a, b));
                s.0 += 1;
                s.1 = a;
                s.2 = b;
            }
        }
    }
}

/// The report for the control port: frames looked at and every name that swung, with its two rects in points.
pub fn json() -> serde_json::Value {
    let g = STEADY.lock().unwrap();
    let Some(st) = g.as_ref() else { return serde_json::json!({"still": 0, "swings": {}, "moves": {}, "blinks": {}}) };
    let r = |r: &Rect| [r.min.x, r.min.y, r.max.x, r.max.y];
    let list = |m: &BTreeMap<String, (u32, Rect, Rect)>| m.iter().map(|(n, (k, a, b))| (n.clone(), serde_json::json!([k, r(a), r(b)]))).collect::<serde_json::Map<_, _>>();
    serde_json::json!({"still": st.still, "swings": list(&st.swings), "moves": list(&st.moves), "blinks": list(&st.blinks), "causes": st.causes})
}
