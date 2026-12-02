//! Picking many things at once with a frame dragged over the 3D view or the top view. A frame drawn to the
//! right takes what lies wholly inside it, one drawn to the left everything it touches, as CAD programs do;
//! the frame itself is drawn differently and says which. Shift adds to what is selected, Ctrl takes away.
//! A built house is one thing: a frame that takes any of it takes all of it.

use std::collections::{HashMap, HashSet};
use std::time::Instant;

use bevy::prelude::*;
use bevy_egui::egui;

use super::{Action, UiState, theme};
use crate::actions::Actions;
use crate::editor::{self, Ents, Selection, ViewState};
use crate::modes::{self, Thing};
use crate::scene;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Op {
    #[default]
    Set,
    Add,
    Take,
}

impl Op {
    pub fn of(shift: bool, ctrl: bool) -> Op {
        if ctrl {
            Op::Take
        } else if shift {
            Op::Add
        } else {
            Op::Set
        }
    }

    fn code(self) -> &'static str {
        match self {
            Op::Set => "set",
            Op::Add => "add",
            Op::Take => "take",
        }
    }
}

/// What a frame caught, after the work mode had its say.
#[derive(Clone, Default, Debug)]
pub struct Caught {
    pub ents: Vec<u64>,
    pub blocks: Vec<u64>,
    /// Houses among `blocks`, each counted once, and the blocks that are no part of one.
    pub houses: usize,
    pub loose: usize,
    /// Kinds in the frame the mode does not pick.
    pub other: Vec<Thing>,
}

/// Where a frame is drawn: over the 3D view (window pixels) or over the top view (map units across the ground).
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Over {
    View,
    Top,
}

/// A frame being dragged, and what it would take, counted again as it changes.
#[derive(Default)]
pub struct Live {
    pub over: Option<Over>,
    /// The press and the pointer now: window pixels, or map units for the top view.
    pub a: Vec2,
    pub b: Vec2,
    pub op: Op,
    pub caught: Caught,
    key: Option<(Over, [i32; 4])>,
    at: Option<Instant>,
    /// How long the last count took: a slow one is not redone every frame.
    cost: f32,
    /// A top-view frame, set by that view each frame of the drag, and once it is let go: the corners in map
    /// units and what to do. The view draws without the world; the count and the selecting wait for it.
    pub top_req: Option<(Vec2, Vec2, Op)>,
    pub top_done: Option<(Vec2, Vec2, Op)>,
}

/// Counts or applies a frame the top view drew since the last frame.
pub fn top(world: &mut World) {
    let (req, done) = {
        let mut u = world.resource_mut::<UiState>();
        (u.frame.top_req.take(), u.frame.top_done.take())
    };
    if let Some((a, b, op)) = done {
        apply(world, Over::Top, a, b, op);
    } else if let Some((a, b, op)) = req {
        live(world, Over::Top, a, b, op);
    } else if world.resource::<UiState>().frame.over == Some(Over::Top) {
        end(world);
    }
}

impl Live {
    /// The drag went left of the press: everything touched is taken.
    pub fn touch(&self) -> bool {
        touch(self.over, self.a, self.b)
    }

    pub fn json(&self) -> serde_json::Value {
        match self.over {
            None => serde_json::Value::Null,
            Some(o) => serde_json::json!({
                "over": if o == Over::Top { "top" } else { "view" },
                "a": [self.a.x, self.a.y], "b": [self.b.x, self.b.y],
                "touch": self.touch(), "op": self.op.code(),
                "ents": self.caught.ents.len(), "blocks": self.caught.blocks.len(), "houses": self.caught.houses, "loose": self.caught.loose,
                "label": label(&self.caught, self.op, self.touch()),
                "cost_ms": self.cost * 1000.0,
            }),
        }
    }
}

fn touch(over: Option<Over>, a: Vec2, b: Vec2) -> bool {
    // the top view's x runs the same way as the screen's
    let _ = over;
    b.x < a.x
}

/// What lies in the frame from `a` to `b`. `proj` puts a point of the scene (Bevy coordinates) where the frame
/// is measured; `eye`, for the 3D view, lets only what is not hidden under the ground or behind walls count.
fn pick_with(world: &mut World, proj: &dyn Fn(Vec3) -> Option<Vec2>, a: Vec2, b: Vec2, touch: bool, eye: Option<Vec3>) -> Caught {
    crate::build::refresh(world);
    let (lo, hi) = (a.min(b), a.max(b));
    let screen = |l: Vec3, h: Vec3| -> Option<(Vec2, Vec2)> {
        let mut s0 = Vec2::splat(f32::MAX);
        let mut s1 = Vec2::splat(f32::MIN);
        for c in 0..8 {
            let p = Vec3::new(if c & 1 == 1 { h.x } else { l.x }, if c & 2 == 2 { h.y } else { l.y }, if c & 4 == 4 { h.z } else { l.z });
            let s = proj(p)?;
            s0 = s0.min(s);
            s1 = s1.max(s);
        }
        Some((s0, s1))
    };
    let takes = |s: Option<(Vec2, Vec2)>| match s {
        Some((s0, s1)) if touch => s0.x <= hi.x && s1.x >= lo.x && s0.y <= hi.y && s1.y >= lo.y,
        Some((s0, s1)) => s0.x >= lo.x && s1.x <= hi.x && s0.y >= lo.y && s1.y <= hi.y,
        None => false,
    };
    let mode = modes::current(world);
    let mut out = Caught::default();

    // things
    let mut cand: Vec<(u64, Vec3)> = Vec::new();
    {
        let view = world.resource::<ViewState>();
        let ents = world.resource::<Ents>();
        let ed = world.resource::<editor::Editor>();
        for (id, p) in &ents.pick {
            if view.hidden.contains(id) || view.culled.contains(id) {
                continue;
            }
            if ents.roots.get(id).and_then(|e| world.get::<InheritedVisibility>(*e)).is_some_and(|v| !v.get()) {
                continue;
            }
            if !takes(screen(p.lo, p.hi)) {
                continue;
            }
            if ed.doc.get(*id).is_some_and(|e| e.class().eq_ignore_ascii_case("sky_camera")) {
                continue;
            }
            cand.push((*id, (p.lo + p.hi) * 0.5));
        }
    }
    if let Some(eye) = eye {
        let none = HashSet::new();
        cand.retain(|(_, at)| {
            let to = *at - eye;
            let dist = to.length();
            // the middle of a prop on the ground may lie a little in it: a hit this close still counts as seen
            dist < 1.0 || editor::cast(world, eye, to / dist, &none, false).is_none_or(|h| h.t > dist - 24.0)
        });
    }
    {
        let ents = world.resource::<Ents>();
        for (id, _) in cand {
            match ents.thing.get(&id) {
                Some(t) if !mode.picks(*t) => {
                    if !out.other.contains(t) {
                        out.other.push(*t);
                    }
                }
                _ => out.ents.push(id),
            }
        }
    }
    out.ents.sort_unstable();

    // blocks; the ground and blocks as big as the map are left out, so a frame over a house takes the house
    let Some(brushes) = world.get_resource::<crate::brushes::Brushes>() else { return out };
    let ed = world.resource::<editor::Editor>();
    let bevy_box = |i: &crate::brushes::Info| {
        let (l, h) = (Vec3::from(scene::to_bevy(i.geo.lo)), Vec3::from(scene::to_bevy(i.geo.hi)));
        (l.min(h), l.max(h))
    };
    let passed: HashSet<u64> = brushes
        .info
        .iter()
        .filter(|(id, i)| !i.geo.disp && !i.geo.tools && !i.huge() && brushes.pickable(**id))
        .filter(|(_, i)| {
            let (l, h) = bevy_box(i);
            takes(screen(l, h))
        })
        .map(|(id, _)| *id)
        .collect();
    let terrain = brushes.terrain();
    // a block the ground hides on every side (the 3D sky room under the map, a cellar under a hill) is not
    // taken; one hidden only by other blocks is, as walls under a roof are part of the house
    let seen = |id: &u64| -> bool {
        let (Some(eye), Some(i)) = (eye, brushes.info.get(id)) else { return true };
        let (lo, hi) = (i.geo.lo, i.geo.hi);
        (0..6).any(|f| {
            let (k, up) = (f / 2, f % 2 == 1);
            (0..9).any(|n| {
                let mut p = [0.0f64; 3];
                for a in 0..3 {
                    let at = [0.1, 0.5, 0.9][if a == (k + 1) % 3 { n % 3 } else { n / 3 }];
                    p[a] = lo[a] + (hi[a] - lo[a]) * at;
                }
                p[k] = if up { hi[k] - 0.01 } else { lo[k] + 0.01 };
                let to = Vec3::from(scene::to_bevy(p)) - eye;
                let dist = to.length();
                dist < 1.0 || terrain.as_ref().is_none_or(|t| t.ray(eye, to / dist, dist).is_none_or(|h| h.t > dist - 1.0))
            })
        })
    };
    let parts = &world.resource::<crate::build::BuiltCache>().parts;
    let part_of: HashMap<u64, u64> = parts.iter().filter(|f| !crate::build::adopt::is_plain(f.ent)).flat_map(|f| f.solids.iter().map(move |s| (*s, f.ent))).collect();
    let mut taken: HashSet<u64> = HashSet::new();
    let mut houses_seen: HashSet<u64> = HashSet::new();
    let mut ids: Vec<&u64> = passed.iter().collect();
    ids.sort_unstable();
    for id in ids {
        if taken.contains(id) || !seen(id) {
            continue;
        }
        let kind = modes::thing_of_brush_in(Some(brushes), ed, *id);
        if !mode.picks(kind) {
            if !out.other.contains(&kind) {
                out.other.push(kind);
            }
            continue;
        }
        match part_of.get(id) {
            Some(ent) if !houses_seen.contains(ent) => {
                let house = crate::build::house::house_of(parts, *ent);
                houses_seen.extend(house.iter().copied());
                let solids: Vec<u64> = parts.iter().filter(|f| house.contains(&f.ent)).flat_map(|f| f.solids.iter().copied()).filter(|s| brushes.info.contains_key(s)).collect();
                // drawn to the right, the whole house has to be inside
                if touch || solids.iter().all(|s| passed.contains(s)) {
                    out.houses += 1;
                    taken.extend(solids);
                }
            }
            Some(_) => {}
            None => {
                out.loose += 1;
                taken.insert(*id);
            }
        }
    }
    out.blocks = taken.into_iter().collect();
    out.blocks.sort_unstable();
    out
}

fn camera(world: &mut World) -> Option<(Camera, GlobalTransform)> {
    let mut q = world.query_filtered::<(&Camera, &GlobalTransform), With<crate::MainCam>>();
    q.single(world).ok().map(|(c, g)| (c.clone(), *g))
}

/// What the frame from `a` to `b` takes; window pixels for the 3D view, map units for the top view.
pub fn pick(world: &mut World, over: Over, a: Vec2, b: Vec2) -> Caught {
    let t = touch(Some(over), a, b);
    match over {
        Over::View => {
            let Some((cam, gt)) = camera(world) else { return Caught::default() };
            let proj = |p: Vec3| cam.world_to_viewport(&gt, p).ok();
            pick_with(world, &proj, a, b, t, Some(gt.translation()))
        }
        Over::Top => {
            let proj = |p: Vec3| {
                let s = scene::to_source(p);
                Some(Vec2::new(s[0], s[1]))
            };
            pick_with(world, &proj, a, b, t, None)
        }
    }
}

/// Keeps the count of a frame being dragged current; a count that took long is redone less often.
pub fn live(world: &mut World, over: Over, a: Vec2, b: Vec2, op: Op) {
    let key = (over, [a.x.round() as i32, a.y.round() as i32, b.x.round() as i32, b.y.round() as i32]);
    let due = {
        let l = &world.resource::<UiState>().frame;
        l.key != Some(key) && l.at.is_none_or(|t| t.elapsed().as_secs_f32() >= (l.cost * 3.0).max(0.05))
    };
    {
        let mut u = world.resource_mut::<UiState>();
        u.frame.over = Some(over);
        u.frame.a = a;
        u.frame.b = b;
        u.frame.op = op;
        // the name of what is under the pointer would sit over the count
        u.overlay.hover.clear();
    }
    if !due {
        return;
    }
    let t0 = Instant::now();
    let caught = pick(world, over, a, b);
    let mut u = world.resource_mut::<UiState>();
    u.frame.caught = caught;
    u.frame.key = Some(key);
    u.frame.cost = t0.elapsed().as_secs_f32();
    u.frame.at = Some(Instant::now());
}

pub fn end(world: &mut World) {
    let mut u = world.resource_mut::<UiState>();
    let (req, done) = (u.frame.top_req.take(), u.frame.top_done.take());
    u.frame = Live { top_req: req, top_done: done, ..Default::default() };
}

/// Selects by the frame: things when it caught any, else blocks and houses (the two are never selected
/// together). Shift adds to what is selected, Ctrl takes away from it.
pub fn apply(world: &mut World, over: Over, a: Vec2, b: Vec2, op: Op) {
    let c = pick(world, over, a, b);
    end(world);
    let have_things = !world.resource::<Selection>().ids.is_empty();
    let held_blocks: Vec<u64> = world.get_resource::<crate::brushes::BrushSel>().map(|s| s.ids.iter().copied().collect()).unwrap_or_default();
    let things = match op {
        Op::Take => have_things,
        Op::Add if !held_blocks.is_empty() && !have_things => false,
        Op::Add if have_things => true,
        _ => !c.ents.is_empty(),
    };
    let mut acts: Vec<Action> = Vec::new();
    if things {
        let ids = c.ents.clone();
        acts.push(match op {
            Op::Set => Action::Select { ids: Some(ids), add: false, remove: false, toggle: false, clear: true, min: None, max: None, exact: false },
            Op::Add => Action::Select { ids: Some(ids), add: true, remove: false, toggle: false, clear: false, min: None, max: None, exact: false },
            Op::Take => Action::Select { ids: Some(ids), add: false, remove: true, toggle: false, clear: false, min: None, max: None, exact: false },
        });
    } else if op == Op::Take {
        let mut gone: HashSet<u64> = c.blocks.iter().copied().collect();
        // a road or river by points leaves the selection whole, as it came in
        let caught: std::collections::BTreeSet<u64> = gone.iter().copied().collect();
        gone.extend(crate::shape::wholes(world.resource::<crate::editor::Editor>(), &caught).into_iter().flat_map(|(_, own)| own));
        let left: Vec<u64> = held_blocks.iter().copied().filter(|b| !gone.contains(b)).collect();
        if left.len() != held_blocks.len() {
            let op = if left.is_empty() { "clear" } else { "select" };
            acts.push(Action::Brush(crate::brushes::BrushReq { op: op.into(), ids: (!left.is_empty()).then_some(left), ..Default::default() }));
        }
    } else if !c.blocks.is_empty() {
        acts.push(Action::Brush(crate::brushes::BrushReq { op: "select".into(), ids: Some(c.blocks.clone()), add: op == Op::Add, ..Default::default() }));
    } else if op == Op::Set {
        // an empty frame drops the selection, as a click on empty ground does
        acts.push(Action::Select { ids: Some(vec![]), add: false, remove: false, toggle: false, clear: true, min: None, max: None, exact: false });
    }
    if c.ents.is_empty() && c.blocks.is_empty() && !c.other.is_empty() {
        // a frame in a mode that caught only other kinds says so, instead of doing nothing
        let m = modes::home_of(&c.other);
        super::modebar::say(world, format!("В рамке только {} — они выбираются в режиме «{}»", modes::words_of(&c.other), m.def().label), Some(m));
    }
    let mut q = world.resource_mut::<Actions>();
    for a in acts {
        q.push(a);
    }
}

/// «7 вещей», «1 дом и 3 блока».
fn words(c: &Caught, things: bool) -> String {
    let n = |k: usize, a: &str, b: &str, d: &str| crate::names::count(k, a, b, d);
    if things {
        return n(c.ents.len(), "вещь", "вещи", "вещей");
    }
    match (c.houses, c.loose) {
        (0, 0) => "ничего".into(),
        (h, 0) => n(h, "дом", "дома", "домов"),
        (0, l) => n(l, "блок", "блока", "блоков"),
        (h, l) => format!("{} и {}", n(h, "дом", "дома", "домов"), n(l, "блок", "блока", "блоков")),
    }
}

/// The two lines by the frame: what a release does, and which rule the frame's direction picks.
pub fn label(c: &Caught, op: Op, touch: bool) -> [String; 2] {
    let things = !c.ents.is_empty() || (c.blocks.is_empty() && op != Op::Take);
    let what = words(c, things);
    let mut first = match op {
        _ if c.ents.is_empty() && c.blocks.is_empty() => "в рамке пусто".to_string(),
        Op::Set => format!("выбрано {what}"),
        Op::Add => format!("добавить {what}"),
        Op::Take => format!("убрать {what}"),
    };
    if things && !c.blocks.is_empty() {
        first.push_str(" · блоки — отдельной рамкой");
    }
    let rule = if touch { "← всё, что задето рамкой" } else { "→ только то, что целиком внутри" };
    [first, format!("{rule} · Shift — добавить, Ctrl — убрать")]
}

/// Draws the frame and its count. `r` is the frame in interface points; `clip` keeps it inside its view.
pub fn paint(painter: &egui::Painter, r: egui::Rect, live: &Live) {
    let touch = live.touch();
    let col = if touch { egui::Color32::from_rgb(120, 200, 140) } else { theme::ACCENT };
    let fill = if touch { egui::Color32::from_rgba_unmultiplied(120, 200, 140, 22) } else { egui::Color32::from_rgba_unmultiplied(226, 176, 92, 26) };
    painter.rect_filled(r, 0.0, fill);
    if touch {
        // dashed, as a crossing frame is drawn in drawing programs
        let c = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
        for w in c.windows(2) {
            painter.add(egui::Shape::dashed_line(&[w[0], w[1]], egui::Stroke::new(1.5, col), 6.0, 4.0));
        }
    } else {
        painter.rect_stroke(r, 0.0, egui::Stroke::new(1.5, col), egui::StrokeKind::Middle);
    }
    let [a, b] = label(&live.caught, live.op, touch);
    let font = egui::FontId::proportional(13.0);
    let small = egui::FontId::proportional(11.0);
    let ga = painter.layout_no_wrap(a, font, theme::TEXT);
    let gb = painter.layout_no_wrap(b, small, theme::TEXT_DIM);
    let w = ga.size().x.max(gb.size().x) + 12.0;
    let h = ga.size().y + gb.size().y + 8.0;
    let clip = painter.clip_rect();
    // under the pointer's corner, kept inside the view
    let corner = egui::pos2(if touch { r.left() } else { r.right() }, r.bottom());
    let mut at = corner + egui::vec2(if touch { -w } else { 0.0 }, 6.0);
    at.x = at.x.clamp(clip.left() + 4.0, (clip.right() - w - 4.0).max(clip.left() + 4.0));
    if at.y + h > clip.bottom() - 4.0 {
        at.y = r.top() - h - 6.0;
    }
    at.y = at.y.max(clip.top() + 4.0);
    let bg = egui::Rect::from_min_size(at, egui::vec2(w, h));
    painter.rect(bg, 4.0, theme::OVER_VIEW.gamma_multiply(0.92), egui::Stroke::new(1.0, col), egui::StrokeKind::Inside);
    let ha = ga.size().y;
    painter.galley(at + egui::vec2(6.0, 4.0), ga, theme::TEXT);
    painter.galley(at + egui::vec2(6.0, 4.0 + ha), gb, theme::TEXT_DIM);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_label_says_the_rule() {
        let c = Caught { ents: vec![1, 2, 3], ..Default::default() };
        let [a, b] = label(&c, Op::Set, false);
        assert_eq!(a, "выбрано 3 вещи");
        assert!(b.contains("целиком"));
        let [a, b] = label(&c, Op::Take, true);
        assert_eq!(a, "убрать 3 вещи");
        assert!(b.contains("задето"));
        let h = Caught { blocks: vec![5, 6, 7], houses: 1, loose: 2, ..Default::default() };
        assert_eq!(label(&h, Op::Add, false)[0], "добавить 1 дом и 2 блока");
        let both = Caught { ents: vec![1], blocks: vec![5], loose: 1, ..Default::default() };
        assert!(label(&both, Op::Set, false)[0].contains("блоки — отдельной рамкой"));
        assert_eq!(label(&Caught::default(), Op::Set, true)[0], "в рамке пусто");
    }

    #[test]
    fn direction_picks_the_rule() {
        assert!(touch(Some(Over::View), Vec2::new(100.0, 0.0), Vec2::new(10.0, 50.0)));
        assert!(!touch(Some(Over::View), Vec2::new(10.0, 0.0), Vec2::new(100.0, 50.0)));
        assert_eq!(Op::of(true, false), Op::Add);
        assert_eq!(Op::of(true, true), Op::Take);
        assert_eq!(Op::of(false, false), Op::Set);
    }
}
