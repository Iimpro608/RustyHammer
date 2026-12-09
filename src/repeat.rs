//! Many copies at once. «Ещё так же» repeats what was done to a fresh copy (Ctrl+D): each next copy stands as far
//! on from the one before as the copy stands from its original, turned as much more about its own middle.
//! «Копии по кругу» sets copies around a clicked centre. Both are one undo step and work on blocks (with what
//! they carry and built parts) and on things.

use crate::actions::ActionResult;
use crate::brush::V3;
use crate::brushedit::Rigid;
use crate::scene::{to_bevy32, to_source};
use bevy::prelude::*;
use serde_json::json;
use std::collections::BTreeSet;
use std::sync::Mutex;

/// More than this at one press is a slip of the hand.
pub const MAX_COPIES: u32 = 64;

type M3 = [[f64; 3]; 3];

/// A copy of blocks and how it stands to its original: `from` is the original's middle, `at` the copy's,
/// `r` the turn between them.
#[derive(Clone)]
struct Chain {
    ids: BTreeSet<u64>,
    from: V3,
    at: V3,
    r: M3,
}

impl Chain {
    /// The motion from the `k`-th copy on (0: the copy as it stands) to the next one.
    fn step(&self, k: u32) -> Rigid {
        let d = [self.at[0] - self.from[0], self.at[1] - self.from[1], self.at[2] - self.from[2]];
        let c = [self.at[0] + d[0] * k as f64, self.at[1] + d[1] * k as f64, self.at[2] + d[2] * k as f64];
        let rc = mul(&self.r, c);
        Rigid { r: self.r, t: [c[0] + d[0] - rc[0], c[1] + d[1] - rc[1], c[2] + d[2] - rc[2]], lock: true }
    }
}

#[derive(Default)]
struct State {
    brushes: Option<Chain>,
    /// Things: the originals and their copies, pairwise.
    things: Option<(Vec<u64>, Vec<u64>)>,
    /// «Копии по кругу» is waiting for its centre, or has it.
    ring: Option<Option<[f64; 3]>>,
    /// How many more copies the chip makes; how many in all the ring holds.
    more: u32,
    round: u32,
    /// Whether «Ещё так же» applies to the selection, as of the last frame.
    again: bool,
}

static STATE: Mutex<State> = Mutex::new(State { brushes: None, things: None, ring: None, more: 3, round: 6, again: false });

fn state() -> std::sync::MutexGuard<'static, State> {
    STATE.lock().unwrap_or_else(|e| e.into_inner())
}

/// The most ghost boxes drawn at once.
const GHOSTS: usize = 1500;

/// Another map is open: nothing to repeat, no ring waiting for its centre.
pub fn forget() {
    let mut s = state();
    s.brushes = None;
    s.things = None;
    s.ring = None;
    s.again = false;
}

fn mul(r: &M3, p: V3) -> V3 {
    [0, 1, 2].map(|i| r[i][0] * p[0] + r[i][1] * p[1] + r[i][2] * p[2])
}

fn mat_mul(a: &M3, b: &M3) -> M3 {
    let mut out = [[0.0; 3]; 3];
    for i in 0..3 {
        for j in 0..3 {
            out[i][j] = (0..3).map(|k| a[i][k] * b[k][j]).sum();
        }
    }
    out
}

/// What the cards show: whether «Ещё так же» applies to the selection, and where the ring stands.
#[derive(Clone, Copy, Default)]
pub struct Shown {
    pub again: bool,
    pub ring: Option<Option<[f64; 3]>>,
    pub more: u32,
    pub round: u32,
}

pub fn shown(world: &World) -> Shown {
    let s = state();
    Shown { again: again_ready(world, &s), ring: s.ring, more: s.more, round: s.round }
}

fn again_ready(world: &World, s: &State) -> bool {
    let bsel = world.get_resource::<crate::brushes::BrushSel>().map(|b| b.ids.clone()).unwrap_or_default();
    if !bsel.is_empty() {
        // a copy that has not been moved or turned yet would only pile copies on its original
        return s.brushes.as_ref().is_some_and(|c| c.ids == bsel && moved(c));
    }
    let sel = &world.resource::<crate::editor::Selection>().ids;
    let ed = world.resource::<crate::editor::Editor>();
    s.things.as_ref().is_some_and(|(orig, copies)| !sel.is_empty() && copies.iter().copied().collect::<BTreeSet<u64>>() == *sel && orig.iter().all(|id| ed.doc.get(*id).is_some()))
}

fn moved(c: &Chain) -> bool {
    (0..3).any(|k| (c.at[k] - c.from[k]).abs() > 0.5) || (c.r[0][0] - 1.0).abs() > 1e-6 || (c.r[1][1] - 1.0).abs() > 1e-6
}

/// A fresh copy of blocks, made by `m` from their originals; `mid` is the middle of the copy.
pub fn copied_brushes(ids: &[u64], m: Rigid, mid: V3) {
    // the original's middle: the copy's taken back by m
    let p = [mid[0] - m.t[0], mid[1] - m.t[1], mid[2] - m.t[2]];
    let rt = [[m.r[0][0], m.r[1][0], m.r[2][0]], [m.r[0][1], m.r[1][1], m.r[2][1]], [m.r[0][2], m.r[1][2], m.r[2][2]]];
    let mut s = state();
    s.brushes = Some(Chain { ids: ids.iter().copied().collect(), from: mul(&rt, p), at: mid, r: m.r });
    s.things = None;
}

/// The selected blocks moved by `m` from `before` to `after`: a fresh copy remembers where it went.
pub fn moved_brushes(before: &BTreeSet<u64>, after: &BTreeSet<u64>, m: &Rigid) {
    let mut s = state();
    if let Some(c) = s.brushes.as_mut() {
        if c.ids == *before {
            c.at = m.point(c.at);
            c.r = mat_mul(&m.r, &c.r);
            c.ids = after.clone();
        }
    }
}

/// A fresh copy of things.
pub fn copied_things(orig: Vec<u64>, copies: Vec<u64>) {
    let mut s = state();
    s.things = Some((orig, copies));
    s.brushes = None;
}

pub fn set_counts(more: Option<u32>, round: Option<u32>) {
    let mut s = state();
    if let Some(n) = more {
        s.more = n.clamp(1, MAX_COPIES);
    }
    if let Some(n) = round {
        s.round = n.clamp(2, MAX_COPIES);
    }
}

/// The motions of a thing copy, in Bevy space: from the copy (k = 0) to the next one and on.
fn thing_steps(world: &World, orig: &[u64], copies: &[u64], n: u32) -> Option<Vec<Transform>> {
    let ed = world.resource::<crate::editor::Editor>();
    let (a, b) = (ed.doc.get(*orig.first()?)?, ed.doc.get(*copies.first()?)?);
    let (ta, tb) = (crate::editor::ent_transform(a), crate::editor::ent_transform(b));
    let d = tb.translation - ta.translation;
    let q = (tb.rotation * ta.rotation.inverse()).normalize();
    if d.length() < 0.5 && q.angle_between(Quat::IDENTITY) < 1e-4 {
        return None;
    }
    Some((0..n).map(|k| {
        let c = tb.translation + d * k as f32;
        Transform::from_translation(c + d) * Transform::from_rotation(q) * Transform::from_translation(-c)
    }).collect())
}

/// A turn about the vertical through `c` (Source), as the blocks take it and as Bevy draws it.
fn ring_step(c: [f64; 3], deg: f64) -> (Rigid, Transform) {
    let m = Rigid::rot_z(deg, c);
    (m, rigid_bevy(&m))
}

fn rigid_bevy(m: &Rigid) -> Transform {
    let b = crate::scene::src_basis();
    let r = Mat3::from_cols(
        Vec3::new(m.r[0][0] as f32, m.r[1][0] as f32, m.r[2][0] as f32),
        Vec3::new(m.r[0][1] as f32, m.r[1][1] as f32, m.r[2][1] as f32),
        Vec3::new(m.r[0][2] as f32, m.r[1][2] as f32, m.r[2][2] as f32),
    );
    let rb = b * r * b.transpose();
    Transform { translation: Vec3::from_array(to_bevy32([m.t[0] as f32, m.t[1] as f32, m.t[2] as f32])), rotation: Quat::from_mat3(&rb).normalize(), scale: Vec3::ONE }
}

/// Folds the steps pushed since `from` into one.
fn one_step(world: &mut World, from: usize, label: &str) {
    let mut h = world.resource_mut::<crate::editor::History>();
    if h.undo.len() <= from {
        return;
    }
    let mut rest: Vec<crate::editor::Group> = h.undo.drain(from..).collect();
    let mut g = rest.remove(0);
    for x in rest {
        g.changes.extend(x.changes);
        g.solids.extend(x.solids);
        g.forget.extend(x.forget);
        g.world.extend(x.world);
        g.heads.extend(x.heads);
    }
    g.label = label.to_string();
    g.stroke = None;
    h.undo.push(g);
}

/// `n` more copies of the selected blocks, the k-th by `step(k)` from the one before, as one undo step.
fn brushes_by(world: &mut World, n: u32, step: impl Fn(u32) -> Rigid, label: &str) -> ActionResult {
    let from = world.resource::<crate::editor::History>().undo.len();
    let mut made = 0;
    let mut last = json!(null);
    for k in 0..n {
        let m = step(k);
        let r = crate::brushes::op(world, crate::brushes::BrushReq { op: "duplicate".into(), r: Some(m.r), t: Some(m.t), ..Default::default() });
        match r {
            Ok(v) => {
                made += 1;
                last = v;
            }
            Err(e) if made == 0 => return Err(e),
            Err(_) => break,
        }
    }
    one_step(world, from, label);
    last["made"] = json!(made);
    Ok(last)
}

/// `n` more copies of the things, the k-th by `steps[k]` (Bevy) from the one before, as one undo step. Named
/// things get names of their own. Gives the last copies and those before them.
fn things_by(world: &mut World, ids: &[u64], steps: &[Transform], label: &str) -> Result<(serde_json::Value, Vec<u64>, Vec<u64>), String> {
    let mut names = crate::mech::Names::of(&world.resource::<crate::editor::Editor>().doc);
    let mut states = Vec::new();
    let ids = crate::rope::copy_set(&world.resource::<crate::editor::Editor>().doc, ids);
    let mut cur: Vec<(u64, crate::doc::Ent)> = ids.iter().map(|id| (*id, crate::actions::get_ent(world, *id))).collect();
    // each copy is named after the first one: «Ящик 3», «Ящик 4», not «Ящик 2 2»; rope nodes are named by
    // the rope from the copy before, whose links they carry
    let first: Vec<(Option<String>, Option<String>)> =
        cur.iter().map(|(_, e)| (e.get("targetname").map(str::to_string), e.get(crate::mech::NAME_KEY).map(str::to_string))).collect();
    let mut last: Vec<u64> = ids.clone();
    let mut prev = Vec::new();
    for step in steps {
        prev = std::mem::take(&mut last);
        let made = crate::rope::copy_batch(world, &mut names, &cur, |k, c| {
            let tf = *step * crate::editor::ent_transform(c);
            crate::editor::set_transform(c, &tf);
            if crate::rope::is_node(c) {
                return;
            }
            if let Some(t) = &first[k].0 {
                c.set("targetname", t.clone());
            }
            if let Some(p) = &first[k].1 {
                c.set(crate::mech::NAME_KEY, p.clone());
            }
        });
        cur = made.iter().filter_map(|(i, e)| e.clone().map(|e| (*i, e))).collect();
        last.extend(made.iter().map(|s| s.0));
        states.extend(made);
    }
    let mut r = crate::actions::edited(world, label, states)?;
    world.resource_mut::<crate::editor::Selection>().ids = last.iter().copied().collect();
    r["made"] = json!(steps.len());
    Ok((r, prev, last))
}

fn not_ready() -> String {
    crate::cmds::fill("«Ещё так же» — после {key:sel.duplicate}: сдвиньте или поверните копию, потом повторите")
}

/// The port and the cards: `pick` starts or drops choosing a ring's centre; `centre` sets it; `ring` makes the
/// ring of `count` in all; otherwise `count` more copies «Ещё так же».
pub fn op(world: &mut World, count: Option<u32>, ring: bool, pick: Option<bool>, centre: Option<[f64; 3]>) -> ActionResult {
    set_counts(if ring { None } else { count }, if ring { count } else { None });
    if let Some(p) = pick {
        state().ring = p.then_some(None);
        return Ok(status(world));
    }
    if let Some(c) = centre {
        state().ring = Some(Some(c));
        return Ok(status(world));
    }
    let has_brushes = world.get_resource::<crate::brushes::BrushSel>().is_some_and(|b| !b.ids.is_empty());
    if ring {
        let (c, n) = {
            let s = state();
            (s.ring.flatten().ok_or_else(|| crate::cmds::fill("Сначала задайте середину круга: {mouse:left} по карте"))?, s.round)
        };
        let (m, tf) = ring_step(c, 360.0 / n as f64);
        let r = if has_brushes {
            brushes_by(world, n - 1, |_| m, "Копии по кругу")?
        } else {
            let ids: Vec<u64> = world.resource::<crate::editor::Selection>().ids.iter().copied().collect();
            if ids.is_empty() {
                return Err("Сначала выберите, что повторить по кругу".into());
            }
            things_by(world, &ids, &vec![tf; (n - 1) as usize], "Копии по кругу")?.0
        };
        let mut s = state();
        s.ring = None;
        s.brushes = None;
        s.things = None;
        return Ok(r);
    }
    let n = state().more;
    again(world, n, has_brushes)
}

/// One more copy the way the last one was moved, when the outlines of the next copies are on screen: the same
/// key that made the copy goes on with the row.
pub fn again_once(world: &mut World) -> Option<ActionResult> {
    let ready = again_ready(world, &state());
    let has_brushes = world.get_resource::<crate::brushes::BrushSel>().is_some_and(|b| !b.ids.is_empty());
    ready.then(|| again(world, 1, has_brushes))
}

fn again(world: &mut World, n: u32, has_brushes: bool) -> ActionResult {
    if has_brushes {
        let chain = {
            let s = state();
            if !again_ready(world, &s) {
                return Err(not_ready());
            }
            s.brushes.clone().ok_or_else(not_ready)?
        };
        let r = brushes_by(world, n, |k| chain.step(k), "Ещё так же")?;
        // the next press goes on from the last copy
        let made = r["made"].as_u64().unwrap_or(0) as f64;
        let d = [0, 1, 2].map(|k| chain.at[k] - chain.from[k]);
        let ids = world.resource::<crate::brushes::BrushSel>().ids.clone();
        state().brushes = Some(Chain { ids, from: [0, 1, 2].map(|k| chain.at[k] + d[k] * (made - 1.0)), at: [0, 1, 2].map(|k| chain.at[k] + d[k] * made), r: chain.r });
        return Ok(r);
    }
    let (orig, copies) = {
        let s = state();
        if !again_ready(world, &s) {
            return Err(not_ready());
        }
        s.things.clone().ok_or_else(not_ready)?
    };
    let steps = thing_steps(world, &orig, &copies, n).ok_or_else(not_ready)?;
    let (r, prev, last) = things_by(world, &copies, &steps, "Ещё так же")?;
    copied_things(prev, last);
    Ok(r)
}

pub fn status(world: &World) -> serde_json::Value {
    let s = state();
    json!({"again": again_ready(world, &s), "ring": s.ring.map(|c| json!({"centre": c})), "more": s.more, "round": s.round})
}

/// A click in the view while the ring waits for its centre sets it; Esc drops the ring.
pub fn viewport(world: &mut World, hit: Option<(Vec3, Vec3)>, over_ui: bool, click: bool, esc: bool) -> bool {
    let waiting = state().ring;
    let Some(c) = waiting else { return false };
    if esc {
        state().ring = None;
        return true;
    }
    if c.is_none() && click && !over_ui {
        if let Some((p, _)) = hit {
            let s = to_source(p);
            state().ring = Some(Some([s[0].round() as f64, s[1].round() as f64, s[2].round() as f64]));
            let _ = world;
            return true;
        }
    }
    false
}

#[derive(Default, Reflect, GizmoConfigGroup)]
struct Ghosts;

/// Ghosts of the copies the chip or the ring would make, while either is offered.
fn draw(world: &mut World) {
    if !world.contains_resource::<crate::editor::Editor>() || !world.contains_resource::<crate::editor::Selection>() {
        return;
    }
    let shown = shown(world);
    state().again = shown.again;
    let (ring_c, brushes, things) = {
        let s = state();
        (s.ring.flatten(), s.brushes.clone(), s.things.clone())
    };
    let bsel: Vec<u64> = world.get_resource::<crate::brushes::BrushSel>().map(|b| b.ids.iter().copied().collect()).unwrap_or_default();
    let tsel: Vec<u64> = world.resource::<crate::editor::Selection>().ids.iter().copied().collect();
    // the motions from one copy to the next, in Bevy space
    let steps: Vec<Transform> = match (ring_c, shown.again) {
        (Some(c), _) => vec![ring_step(c, 360.0 / shown.round as f64).1; (shown.round - 1) as usize],
        (None, true) if !bsel.is_empty() => match &brushes {
            Some(ch) => (0..shown.more).map(|k| rigid_bevy(&ch.step(k))).collect(),
            None => Vec::new(),
        },
        (None, true) => match &things {
            Some((o, c)) => thing_steps(world, o, c, shown.more).unwrap_or_default(),
            None => Vec::new(),
        },
        _ => Vec::new(),
    };
    if steps.is_empty() {
        let mut g = world.resource_mut::<GizmoStorageHack>();
        g.0.clear();
        g.1 = ring_c.map(|c| Vec3::from_array(to_bevy32([c[0] as f32, c[1] as f32, c[2] as f32])));
        return;
    }
    let mut boxes: Vec<Transform> = Vec::new();
    if !bsel.is_empty() {
        if let Some(b) = world.get_resource::<crate::brushes::Brushes>() {
            for id in bsel.iter().take(200) {
                let Some(i) = b.info.get(id) else { continue };
                let (lo, hi) = (i.geo.lo, i.geo.hi);
                let a = Vec3::from_array(to_bevy32([lo[0] as f32, lo[1] as f32, lo[2] as f32]));
                let z = Vec3::from_array(to_bevy32([hi[0] as f32, hi[1] as f32, hi[2] as f32]));
                boxes.push(Transform::from_translation((a + z) * 0.5).with_scale((z - a).abs().max(Vec3::splat(1.0))));
            }
        }
    } else {
        let Some(ents) = world.get_resource::<crate::editor::Ents>() else { return };
        for id in tsel.iter().take(200) {
            let Some(p) = ents.pick.get(id) else { continue };
            let (lo, hi) = if p.model.is_some() { (p.local_min, p.local_max) } else { (Vec3::splat(-8.0), Vec3::splat(8.0)) };
            let local = Transform::from_translation((lo + hi) * 0.5).with_scale((hi - lo).abs().max(Vec3::splat(2.0)));
            boxes.push(Transform::from_matrix(p.world_from_local) * local);
        }
    }
    // a big selection shows the outline of its first pieces only: the ghosts are a hint, not the copies
    boxes.truncate((GHOSTS / steps.len()).max(1));
    let mut g = world.resource_mut::<GizmoStorageHack>();
    g.0.clear();
    let mut k_step = Transform::IDENTITY;
    for step in &steps {
        k_step = *step * k_step;
        for b in &boxes {
            g.0.push(k_step * *b);
        }
    }
    if let Some(c) = ring_c {
        g.1 = Some(Vec3::from_array(to_bevy32([c[0] as f32, c[1] as f32, c[2] as f32])));
    } else {
        g.1 = None;
    }
}

/// The ghost boxes worked out this frame, for the gizmo system.
#[derive(Resource, Default)]
struct GizmoStorageHack(Vec<Transform>, Option<Vec3>);

fn paint(mut g: Gizmos<Ghosts>, store: Res<GizmoStorageHack>) {
    let c = Color::srgba(0.45, 0.85, 1.0, 0.9);
    for tf in &store.0 {
        g.cube(*tf, c);
    }
    if let Some(p) = store.1 {
        let s = 24.0;
        g.line(p - Vec3::X * s, p + Vec3::X * s, c);
        g.line(p - Vec3::Z * s, p + Vec3::Z * s, c);
        g.line(p, p + Vec3::Y * s * 2.0, c);
    }
}

pub fn add(app: &mut App) {
    app.init_gizmo_group::<Ghosts>();
    app.init_resource::<GizmoStorageHack>().add_systems(Update, (draw, paint).chain().after(crate::actions::run_actions));
}

/// The chip and the ring on a card.
pub fn card_ui(ui: &mut bevy_egui::egui::Ui, set: &crate::icons::IconSet, actions: &mut crate::actions::Actions) {
    use crate::ui::theme;
    use bevy_egui::egui;
    let s = {
        let st = state();
        Shown { again: st.again, ring: st.ring, more: st.more, round: st.round }
    };
    if s.again {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
            let b = theme::chip(ui, set, Some(crate::icons::Icon::RepeatAgain), "Ещё так же", None, false)
                .on_hover_text(crate::cmds::fill("Ещё копии с тем же сдвигом и поворотом, что у этой копии от оригинала. Голубые контуры показывают, где они встанут. {key:edit.undo} уберёт все разом"));
            theme::mark(ui.ctx(), "repeat:again", b.rect);
            if b.clicked() {
                actions.push(crate::actions::Action::Repeat { count: None, ring: false, pick: None, centre: None, info: false });
            }
            let mut n = s.more;
            let r = ui.add(egui::DragValue::new(&mut n).range(1..=MAX_COPIES).prefix("× ")).on_hover_text("Сколько копий добавить");
            theme::mark(ui.ctx(), "repeat:more", r.rect);
            if n != s.more {
                set_counts(Some(n), None);
            }
        });
    }
    match s.ring {
        None => {
            let b = theme::chip(ui, set, Some(crate::icons::Icon::RepeatRing), "Копии по кругу…", None, false).on_hover_text(crate::cmds::fill("Копии вокруг точки, на которую нажмёте {mouse:left} на карте: колонны вокруг площади, фонари вокруг фонтана"));
            theme::mark(ui.ctx(), "repeat:ring", b.rect);
            if b.clicked() {
                actions.push(crate::actions::Action::Repeat { count: None, ring: false, pick: Some(true), centre: None, info: false });
            }
        }
        Some(None) => {
            let r = ui.label(egui::RichText::new(crate::cmds::fill("{mouse:left} по карте — середина круга · Esc — отмена")).color(theme::ACCENT));
            theme::mark(ui.ctx(), "repeat:ring_wait", r.rect);
        }
        Some(Some(_)) => {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(6.0, 4.0);
                ui.label(theme::dim("Всего по кругу"));
                let mut n = s.round;
                let r = ui.add(egui::DragValue::new(&mut n).range(2..=MAX_COPIES)).on_hover_text("Сколько будет вместе с выбранным; голубые контуры показывают где");
                theme::mark(ui.ctx(), "repeat:round", r.rect);
                if n != s.round {
                    set_counts(None, Some(n));
                }
                let b = ui.button("Готово");
                theme::mark(ui.ctx(), "repeat:ring_done", b.rect);
                if b.clicked() {
                    actions.push(crate::actions::Action::Repeat { count: None, ring: true, pick: None, centre: None, info: false });
                }
                let b = ui.button("Отмена");
                theme::mark(ui.ctx(), "repeat:ring_cancel", b.rect);
                if b.clicked() {
                    actions.push(crate::actions::Action::Repeat { count: None, ring: false, pick: Some(false), centre: None, info: false });
                }
            });
        }
    }
}

/// A copy of a thing that drives others by its own links (a door's button) gets a name of its own, and so does
/// a thing copied together with what drives it (the door copied with its button); the copies' links then aim
/// at each other. Things copied together that shared one name keep sharing a new one. A name several things on
/// the map answer to, or one that only receives links from outside the copy (lamps of one switch, a set shown
/// and hidden together), stays: the copy joins that set.
pub fn rename_copies(doc: &crate::doc::Doc, names: &mut crate::mech::Names, ents: &mut [crate::doc::Ent]) {
    let mut users: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for (_, h) in doc.heads() {
        if let Some(n) = h.get("targetname").filter(|n| !n.is_empty()) {
            *users.entry(n.to_ascii_lowercase()).or_default() += 1;
        }
    }
    let aimed: std::collections::HashSet<String> = ents.iter().flat_map(|c| crate::outputs::rows(&c.conn())).map(|r| r.target.to_ascii_lowercase()).collect();
    let mut shared: std::collections::HashMap<String, (String, Option<String>)> = std::collections::HashMap::new();
    for c in ents.iter_mut() {
        let Some(old) = c.get("targetname").filter(|n| !n.is_empty()).map(str::to_ascii_lowercase) else { continue };
        let drives = !crate::outputs::rows(&c.conn()).is_empty();
        if users.get(&old).copied().unwrap_or(0) > 1 || !(drives || aimed.contains(&old)) {
            continue;
        }
        if let Some((t, plain)) = shared.get(&old) {
            c.set("targetname", t.clone());
            if let Some(p) = plain {
                c.set(crate::mech::NAME_KEY, p.clone());
            }
            continue;
        }
        let mut h = crate::doc::Head { kv: std::mem::take(&mut c.kv), conn: c.conn() };
        // a copy of «Ящик 2» is «Ящик 3», not «Ящик 2 2»
        let shown = crate::mech::shown_name(&h);
        if let Some((base, n)) = shown.rsplit_once(' ') {
            if !base.is_empty() && !n.is_empty() && n.chars().all(|ch| ch.is_ascii_digit()) {
                h.set(crate::mech::NAME_KEY, base.to_string());
            }
        }
        names.fresh_copy(&mut h);
        c.kv = h.kv;
        shared.insert(old, (c.get("targetname").unwrap_or("").to_string(), c.get(crate::mech::NAME_KEY).map(str::to_string)));
    }
    let map: std::collections::HashMap<String, String> = shared.into_iter().map(|(old, (new, _))| (old, new)).collect();
    if map.is_empty() {
        return;
    }
    let (nl, sep) = (doc.line_break(), doc.output_sep());
    for c in ents.iter_mut() {
        let conn = c.conn();
        let now = crate::mech::retarget(&conn, &map, nl, sep);
        if now != conn {
            c.set_conn(&now);
        }
        crate::mech::retarget_keys(&mut c.kv, &map);
    }
}
