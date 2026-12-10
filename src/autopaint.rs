//! «Авто-краска»: textures laid by the lie of the land: rock on steep ground, grass on flat, mud near water.
//! Hovering shows the result over the ground; a click paints the brush circle, «Покрасить выделенную землю»
//! paints the terrain faces selected with «Грани» after the same preview. Each is one undo step. A face shows
//! two textures only, so every face takes the blend of the map that covers most of what its vertices want.

use std::collections::{BTreeSet, HashMap};

use bevy::prelude::*;
use bevy_egui::egui;
use serde_json::{json, Value};

use crate::brush::V3;
use crate::paint::{Pair, Palette};
use crate::scene::to_bevy;
use crate::terrain::{Patch, Terrain};
use crate::ui::UiState;

/// The roles, in the order of the card: steep, flat, by the water, high ground.
pub const ROLES: [&str; 4] = ["Склоны", "Ровное", "У воды", "Вершины"];

/// The slope (degrees) where ground turns to rock: half rock there, all rock SPREAD degrees steeper, none SPREAD
/// degrees flatter. 34 gives the first version's 26°…42°.
pub const SLOPE: std::ops::RangeInclusive<f32> = 15.0..=60.0;
const SPREAD: f64 = 8.0;
/// «Вершины» fade in over this many units below and above their height.
const HIGH_FADE: f64 = 64.0;

/// What the owner set on the card: where slopes begin and how high «Вершины» start (None: the role is off).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rules {
    pub slope: f64,
    pub high: Option<f64>,
}

impl Default for Rules {
    fn default() -> Self {
        Rules { slope: 34.0, high: None }
    }
}
/// Mud reaches this far from the water's edge, in units, and this far above or below its surface.
const SHORE: f64 = 192.0;
const SHORE_Z: f64 = 64.0;
const LIFT: f64 = 2.0;
/// Alpha changes below this (of 255) do not show: a face that would change no more is left as it is.
const SAME: f64 = 3.0;
/// An alpha this close to an end shows that texture alone.
const PURE: f64 = 8.0;

#[derive(Clone, Debug)]
pub struct Change {
    pub patch: usize,
    pub mat: String,
    pub alpha: Vec<f64>,
    /// How much each vertex is painted, for the preview.
    pub inside: Vec<f64>,
}

#[derive(Resource, Default)]
pub struct AutoPaint {
    /// What a click (or «Применить») writes.
    pub plan: Vec<Change>,
    /// The plan covers the selection rather than the brush circle.
    pub for_selection: bool,
    /// Brush centre, radius and terrain revision the plan was made for.
    made_at: Option<(V3, f64, u64)>,
    /// The roles and rules it was made with.
    made_with: Option<(Rules, [Option<String>; 4])>,
    rev: u64,
    shown: Option<u64>,
    ents: Vec<Entity>,
    mat: Option<Handle<StandardMaterial>>,
    /// Faces left as they were and why, for the card.
    pub skipped: usize,
    pub applied: u32,
    /// Said on the card after a click that changed nothing; a new plan or a write takes it away.
    pub said: Option<String>,
    /// The plan for the selection is for the whole ground.
    pub whole: bool,
    /// The faces of that plan, planned again when a role or a rule changes.
    sel_list: Vec<(usize, Vec<f64>)>,
}

#[derive(Component)]
struct AutoPreview;

pub fn add(app: &mut App) {
    app.init_resource::<AutoPaint>().add_systems(Update, (requests, preview).chain());
}

/// Smooth 0..1 between `a` (0) and `b` (1); `a` may be above `b`.
fn ramp(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Rock, grass, mud and high-ground weight of a vertex from its normal's z, its nearness to water and its height.
pub fn weights(nz: f64, shore: f64, z: f64, rules: Rules) -> [f64; 4] {
    let deg = |d: f64| d.clamp(0.0, 89.0).to_radians().cos();
    let rock = ramp(deg(rules.slope - SPREAD), deg(rules.slope + SPREAD), nz);
    let top = rules.high.map_or(0.0, |h| ramp(h - HIGH_FADE, h + HIGH_FADE, z)) * (1.0 - rock);
    let mud = (1.0 - rock - top) * shore;
    [rock, 1.0 - rock - top - mud, mud, top]
}

/// Nearness to water, 1 at the edge, 0 from SHORE on. `water`: (lo, hi) boxes of the water brushes.
fn shore(water: &[(V3, V3)], v: V3) -> f64 {
    let mut best: f64 = 0.0;
    for (lo, hi) in water {
        let dx = (lo[0] - v[0]).max(v[0] - hi[0]).max(0.0);
        let dy = (lo[1] - v[1]).max(v[1] - hi[1]).max(0.0);
        let d = (dx * dx + dy * dy).sqrt();
        // the bed under the water counts however deep it lies
        let under = d == 0.0 && v[2] >= lo[2] - SHORE_Z;
        if v[2] > hi[2] + SHORE_Z || (!under && v[2] < hi[2] - SHORE_Z) {
            continue;
        }
        best = best.max(1.0 - ramp(0.0, SHORE, d));
    }
    best
}

fn vertex_normals(p: &Patch) -> Vec<V3> {
    let mut nrm = vec![[0.0f64; 3]; p.pos.len()];
    for t in &p.tris {
        let n = crate::brush::tri_normal(p.pos[t[0] as usize], p.pos[t[1] as usize], p.pos[t[2] as usize]);
        for &k in t {
            for a in 0..3 {
                nrm[k as usize][a] += n[a];
            }
        }
    }
    nrm.into_iter().map(crate::brush::normalize3).collect()
}

/// The alpha a vertex of blend `from` keeps under blend `to`, or None when what it shows is not in `to`. A vertex
/// showing both textures of `from` keeps its look only under the same pair: under another it would turn to one of
/// them, and the whole face would change up to its square border.
fn remap(from: &Pair, a: f64, to: &Pair) -> Option<f64> {
    if from.a == to.a && from.b == to.b {
        return Some(a);
    }
    if from.a == to.b && from.b == to.a {
        return Some(255.0 - a);
    }
    let shown = if a <= PURE {
        &from.a
    } else if a >= 255.0 - PURE {
        &from.b
    } else {
        return None;
    };
    if *shown == to.a {
        Some(0.0)
    } else if *shown == to.b {
        Some(255.0)
    } else {
        None
    }
}

/// The plan for one face. `inside[k]`: 0..1, how much vertex k is painted (1 in the circle's middle or for a
/// selected face, 0 outside the circle). `want[k]`: the weight each texture of the palette wants there.
pub fn plan_face(pairs: &[Pair], p: &Patch, inside: &[f64], want: &[HashMap<String, f64>]) -> Option<Change> {
    let cur = crate::paint::pair_of(pairs, &p.material)?.clone();
    let mut best: Option<(f64, &Pair, Vec<f64>)> = None;
    for q in pairs.iter() {
        let mut score = if q.mat.eq_ignore_ascii_case(&cur.mat) { 1e-3 } else { 0.0 };
        let mut alpha = Vec::with_capacity(p.alpha.len());
        let mut ok = true;
        for k in 0..p.alpha.len() {
            let old = remap(&cur, p.alpha[k], q);
            let f = inside[k];
            if f <= 0.0 {
                match old {
                    Some(o) => alpha.push(o),
                    None => {
                        ok = false;
                        break;
                    }
                }
                continue;
            }
            let wa = want[k].get(&q.a).copied().unwrap_or(0.0);
            let wb = want[k].get(&q.b).copied().unwrap_or(0.0);
            score += (wa + wb) * f;
            let target = if wa + wb > 1e-6 { 255.0 * wb / (wa + wb) } else { old.unwrap_or(127.5) };
            // a vertex at the rim whose old texture is not in this blend still has to show one of its two
            alpha.push(match old {
                Some(o) => o + (target - o) * f,
                None => target,
            });
        }
        if ok && best.as_ref().is_none_or(|b| score > b.0) {
            best = Some((score, q, alpha));
        }
    }
    let (_, q, alpha) = best?;
    let same = q.mat.eq_ignore_ascii_case(&cur.mat) && alpha.iter().zip(&p.alpha).all(|(x, y)| (x - y).abs() < SAME);
    (!same).then(|| Change { patch: usize::MAX, mat: q.mat.clone(), alpha, inside: inside.to_vec() })
}

/// What each texture is wanted at each vertex of `p`, from the roles.
fn wants(p: &Patch, roles: &[Option<String>; 4], rules: Rules, water: &[(V3, V3)]) -> Vec<HashMap<String, f64>> {
    let nrm = vertex_normals(p);
    p.pos
        .iter()
        .zip(&nrm)
        .map(|(v, n)| {
            let w = weights(n[2], shore(water, *v), v[2], Rules { high: rules.high.filter(|_| roles[3].is_some()), ..rules });
            let mut m: HashMap<String, f64> = HashMap::new();
            for (r, x) in roles.iter().zip(w) {
                if let Some(t) = r {
                    *m.entry(t.clone()).or_default() += x;
                }
            }
            m
        })
        .collect()
}

fn water_boxes(world: &World) -> Vec<(V3, V3)> {
    world.get_resource::<crate::brushes::Brushes>().map_or(vec![], |b| b.info.values().filter(|i| i.geo.water).map(|i| (i.geo.lo, i.geo.hi)).collect())
}

/// Plans the given faces; `inside` gives each face's per-vertex paint amount.
fn make_plan(world: &mut World, faces: Vec<(usize, Vec<f64>)>) -> (Vec<Change>, usize) {
    crate::paint::build(world);
    let roles = world.resource::<UiState>().terrain.auto_roles.clone();
    let rules = world.resource::<UiState>().terrain.auto_rules;
    let pairs = world.resource::<Palette>().pairs.clone();
    let water = water_boxes(world);
    let t = world.resource::<Terrain>();
    let mut out = Vec::new();
    let mut skipped = 0;
    for (pi, inside) in faces {
        let p = &t.patches[pi];
        if crate::paint::pair_of(&pairs, &p.material).is_none() {
            skipped += 1;
            continue;
        }
        let want = wants(p, &roles, rules, &water);
        match plan_face(&pairs, p, &inside, &want) {
            Some(mut c) => {
                c.patch = pi;
                out.push(c);
            }
            None => {}
        }
    }
    (out, skipped)
}

/// The brush circle at `c`: the patches it reaches and how much of each vertex it paints.
fn circle(world: &mut World, under: usize, c: V3, r: f64) -> Vec<(usize, Vec<f64>)> {
    let band = r + 64.0;
    let walls = crate::blockwall::near(world, [c[0] - r, c[1] - r], [c[0] + r, c[1] + r]);
    world.resource_scope(|_, mut t: Mut<Terrain>| {
        let surf = t.surface(under, c, r);
        surf.iter()
            .filter_map(|&pi| {
                let p = &t.patches[pi];
                let f: Vec<f64> = p
                    .pos
                    .iter()
                    .map(|v| {
                        let d = ((v[0] - c[0]).powi(2) + (v[1] - c[1]).powi(2)).sqrt();
                        if d < r && (v[2] - c[2]).abs() <= band && !crate::sculpt::covered(&t, &surf, pi, *v, c[2]) && walls.as_ref().is_none_or(|w| w.open(c, *v)) {
                            // full strength over the inner half, fading to the rim
                            1.0 - ramp(r * 0.5, r, d)
                        } else {
                            0.0
                        }
                    })
                    .collect();
                f.iter().any(|&x| x > 0.0).then_some((pi, f))
            })
            .collect()
    })
}

/// Called by the «Рельеф» tool's viewport while «Авто-краска» is the brush.
pub fn viewport(world: &mut World, under: Option<usize>, at: Option<V3>, over_ui: bool, just_pressed: bool) {
    if world.resource::<AutoPaint>().for_selection {
        return;
    }
    let r = world.resource::<UiState>().terrain.radius as f64;
    let (Some(under), Some(c)) = (under, at) else {
        let mut a = world.resource_mut::<AutoPaint>();
        if !a.plan.is_empty() {
            a.plan.clear();
            a.made_at = None;
            a.rev += 1;
        }
        return;
    };
    let alt = world.get_resource::<ButtonInput<KeyCode>>().is_some_and(|k| k.pressed(KeyCode::AltLeft) || k.pressed(KeyCode::AltRight));
    if alt && just_pressed && !over_ui {
        // Alt+click takes the height where «Вершины» begin
        let mut u = world.resource_mut::<UiState>();
        if u.terrain.auto_roles[3].is_some() {
            u.terrain.auto_rules.high = Some(c[2].round());
        }
        return;
    }
    let trev = world.resource::<Terrain>().rev;
    let with = {
        let t = &world.resource::<UiState>().terrain;
        (t.auto_rules, t.auto_roles.clone())
    };
    let stale = world.resource::<AutoPaint>().made_at.is_none_or(|(m, mr, tr)| ((m[0] - c[0]).powi(2) + (m[1] - c[1]).powi(2)).sqrt() > r * 0.05 || (mr - r).abs() > 0.5 || tr != trev)
        || world.resource::<AutoPaint>().made_with.as_ref() != Some(&with);
    if stale {
        let faces = circle(world, under, c, r);
        let (plan, skipped) = make_plan(world, faces);
        let mut a = world.resource_mut::<AutoPaint>();
        if !plan.is_empty() {
            a.said = None;
        }
        a.plan = plan;
        a.skipped = skipped;
        a.made_at = Some((c, r, trev));
        a.made_with = Some(with);
        a.rev += 1;
    }
    if just_pressed && !over_ui {
        // the rim fades into what was there, so every click would creep it a little further; when the middle of
        // the circle already shows what the rules want, the click is taken as changing nothing
        let settled = {
            let a = world.resource::<AutoPaint>();
            let t = world.resource::<Terrain>();
            a.plan.iter().all(|c| {
                let p = &t.patches[c.patch];
                let same_mat = c.mat.eq_ignore_ascii_case(&p.material);
                same_mat && (0..p.alpha.len()).all(|k| c.inside[k] < 0.999 || (c.alpha[k] - p.alpha[k]).abs() < SAME)
            }) && !a.plan.is_empty()
        };
        if settled {
            let mut a = world.resource_mut::<AutoPaint>();
            a.plan.clear();
            a.rev += 1;
        }
        let a = world.resource::<AutoPaint>();
        if a.plan.is_empty() {
            let said = if a.skipped > 0 { "Эту землю авто-краска не красит: у неё нет смеси текстур" } else { "Здесь уже так — земля покрашена по этим правилам" };
            world.resource_mut::<AutoPaint>().said = Some(said.into());
        }
        apply(world);
    }
}

/// Writes the plan as one undo step.
pub fn apply(world: &mut World) {
    let plan = std::mem::take(&mut world.resource_mut::<AutoPaint>().plan);
    if plan.is_empty() {
        return;
    }
    let pairs = world.resource::<Palette>().pairs.clone();
    for c in &plan {
        crate::brushes::ensure_material(world, &c.mat);
    }
    let touched = world.resource_scope(|_, mut t: Mut<Terrain>| {
        let mut changed = BTreeSet::new();
        for c in &plan {
            let p = &mut t.patches[c.patch];
            p.material = c.mat.clone();
            p.alpha = c.alpha.clone();
            changed.insert(c.patch);
        }
        let of = |m: &str| crate::paint::pair_of(&pairs, m).map(|q| (q.a.clone(), q.b.clone()));
        t.weld_alpha(&changed, &of)
    });
    crate::sculpt::write_as(world, &touched, Some(crate::tools::seed_now()), "Авто-краска");
    let mut a = world.resource_mut::<AutoPaint>();
    a.made_at = None;
    a.for_selection = false;
    a.whole = false;
    a.sel_list.clear();
    a.said = None;
    a.applied += 1;
    a.rev += 1;
}

/// The card's buttons: plan the selected faces, apply, cancel.
fn requests(world: &mut World) {
    let (sel, ok, cancel, all) = {
        let Some(mut u) = world.get_resource_mut::<UiState>() else { return };
        let t = &mut u.terrain;
        let all = std::mem::take(&mut t.auto_all);
        (std::mem::take(&mut t.auto_sel), std::mem::take(&mut t.auto_apply), std::mem::take(&mut t.auto_cancel), all)
    };
    if !world.contains_resource::<Terrain>() {
        return;
    }
    if sel || all {
        let faces: Vec<(u64, usize)> = world.get_resource::<crate::faces::FaceSel>().map_or(vec![], |s| s.faces.iter().copied().collect());
        let list: Vec<(usize, Vec<f64>)> = {
            let t = world.resource::<Terrain>();
            // the whole ground: floors only, so cave ceilings and walls keep their paint
            (0..t.patches.len())
                .filter(|&i| if all { t.patches[i].normal[2] >= 0.5 } else { faces.contains(&(t.patches[i].solid, t.patches[i].side)) })
                .map(|i| (i, vec![1.0; t.patches[i].pos.len()]))
                .collect()
        };
        let with = {
            let t = &world.resource::<UiState>().terrain;
            (t.auto_rules, t.auto_roles.clone())
        };
        let (plan, skipped) = make_plan(world, list.clone());
        let mut a = world.resource_mut::<AutoPaint>();
        a.plan = plan;
        a.skipped = skipped;
        a.sel_list = list;
        a.made_with = Some(with);
        a.for_selection = true;
        a.whole = all;
        a.said = None;
        a.rev += 1;
    }
    if world.resource::<AutoPaint>().for_selection && !sel && !all {
        let with = {
            let t = &world.resource::<UiState>().terrain;
            (t.auto_rules, t.auto_roles.clone())
        };
        if world.resource::<AutoPaint>().made_with.as_ref() != Some(&with) {
            let list = world.resource::<AutoPaint>().sel_list.clone();
            let (plan, skipped) = make_plan(world, list);
            let mut a = world.resource_mut::<AutoPaint>();
            a.plan = plan;
            a.skipped = skipped;
            a.made_with = Some(with);
            a.rev += 1;
        }
    }
    if ok && world.resource::<AutoPaint>().for_selection {
        apply(world);
    }
    if cancel {
        let mut a = world.resource_mut::<AutoPaint>();
        a.plan.clear();
        a.for_selection = false;
        a.whole = false;
        a.sel_list.clear();
        a.made_at = None;
        a.rev += 1;
    }
}

/// The plan drawn over the ground in the colours of the textures it lays.
fn preview(world: &mut World) {
    if world.contains_resource::<UiState>() {
        let (n, said, whole) = {
            let a = world.resource::<AutoPaint>();
            ((a.plan.len(), a.for_selection), a.said.clone(), a.whole)
        };
        if world.resource::<UiState>().terrain.auto_whole != whole {
            world.resource_mut::<UiState>().terrain.auto_whole = whole;
        }
        if world.resource::<UiState>().terrain.auto_planned != n {
            world.resource_mut::<UiState>().terrain.auto_planned = n;
        }
        if world.resource::<UiState>().terrain.auto_said != said {
            world.resource_mut::<UiState>().terrain.auto_said = said;
        }
    }
    let on = world.get_resource::<UiState>().is_some_and(|u| u.tool == crate::ui::Tool::Terrain && u.terrain.brush == crate::sculpt::Brush::Auto);
    let (rev, shown) = {
        let a = world.resource::<AutoPaint>();
        (a.rev, a.shown)
    };
    let want = if on { Some(rev) } else { None };
    if want == shown {
        return;
    }
    let old = std::mem::take(&mut world.resource_mut::<AutoPaint>().ents);
    for e in old {
        if let Ok(e) = world.get_entity_mut(e) {
            e.despawn();
        }
    }
    world.resource_mut::<AutoPaint>().shown = want;
    if !on || world.resource::<AutoPaint>().plan.is_empty() || !world.contains_resource::<Terrain>() {
        return;
    }
    let mut acc = crate::scene::Acc::default();
    {
        let a = world.resource::<AutoPaint>();
        let pal = world.resource::<Palette>();
        let roles = world.resource::<UiState>().terrain.auto_roles.clone();
        // the roles in map colours, so rock, grass and mud read apart at a glance; other textures by their own colour
        let rgb = |tex: &str| match roles.iter().position(|r| r.as_deref() == Some(tex)) {
            Some(0) => [0.70, 0.70, 0.74],
            Some(1) => [0.38, 0.78, 0.26],
            Some(2) => [0.55, 0.34, 0.16],
            Some(3) => [0.92, 0.94, 1.0],
            _ => pal.swatches.iter().find(|s| s.tex == tex).map_or([0.5; 3], |s| s.rgb),
        };
        let t = world.resource::<Terrain>();
        for c in &a.plan {
            let p = &t.patches[c.patch];
            let Some(q) = crate::paint::pair_of(&pal.pairs, &c.mat) else { continue };
            let (ca, cb) = (rgb(&q.a), rgb(&q.b));
            let nrm = vertex_normals(p);
            let base = acc.pos.len() as u32;
            for (k, v) in p.pos.iter().enumerate() {
                let n = nrm[k];
                acc.pos.push(to_bevy([v[0] + n[0] * LIFT, v[1] + n[1] * LIFT, v[2] + n[2] * LIFT]));
                acc.nrm.push(to_bevy(n));
                acc.uv.push([0.0, 0.0]);
                let f = (c.alpha[k] / 255.0) as f32;
                let col: Vec<f32> = (0..3).map(|i| ca[i] + (cb[i] - ca[i]) * f).collect();
                acc.col.push([col[0], col[1], col[2], 0.7 * c.inside[k] as f32]);
            }
            for tr in &p.tris {
                acc.idx.extend_from_slice(&[base + tr[0], base + tr[1], base + tr[2]]);
            }
        }
    }
    let mat = match world.resource::<AutoPaint>().mat.clone() {
        Some(m) => m,
        None => {
            let m = world.resource_mut::<Assets<StandardMaterial>>().add(StandardMaterial {
                base_color: Color::WHITE,
                unlit: true,
                alpha_mode: AlphaMode::Blend,
                double_sided: true,
                cull_mode: None,
                ..default()
            });
            world.resource_mut::<AutoPaint>().mat = Some(m.clone());
            m
        }
    };
    let (mesh, aabb) = crate::render::make_world_mesh(acc.into_mesh(true));
    let h = world.resource_mut::<Assets<Mesh>>().add(mesh);
    let e = world.spawn((Mesh3d(h), MeshMaterial3d(mat), Transform::IDENTITY, aabb, AutoPreview)).id();
    world.resource_mut::<AutoPaint>().ents = vec![e];
}

/// Default roles from the palette's names: a rock that is not cave rock, something green, dark earth.
pub fn default_roles(sw: &[(String, String)]) -> [Option<String>; 4] {
    let find = |f: &dyn Fn(&str) -> bool| sw.iter().find(|(_, n)| f(n)).map(|(t, _)| t.clone());
    let rock = find(&|n| (n.starts_with("камень") && !n.contains("пещер")) || n.starts_with("скала")).or_else(|| find(&|n| n.starts_with("камень")));
    let grass = find(&|n| n.contains("зелён") || n.starts_with("трава") || n.starts_with("мох"));
    let mud = find(&|n| n.starts_with("грязь") || n.contains("тёмн")).or_else(|| find(&|n| n.starts_with("земля")));
    [rock, grass, mud, None]
}

pub fn report(world: &World) -> Value {
    let a = world.resource::<AutoPaint>();
    json!({
        "plan": a.plan.iter().map(|c| json!({"patch": c.patch, "mat": c.mat})).collect::<Vec<_>>(),
        "for_selection": a.for_selection, "whole": a.whole, "skipped": a.skipped, "applied": a.applied, "said": a.said, "shown": a.shown.is_some() && !a.ents.is_empty(),
    })
}

/// The «Авто-краска» part of the tool card.
pub fn card(ui: &mut egui::Ui, t: &mut crate::sculpt::SculptUi, planned: (usize, bool)) {
    use crate::ui::{prop, theme};
    if t.swatches.is_empty() {
        prop::note(ui, "У земли этой карты нет смесей текстур — красить нечем");
        return;
    }
    if t.auto_roles.iter().all(|r| r.is_none()) {
        t.auto_roles = default_roles(&t.paired);
    }
    let ctx = ui.ctx().clone();
    for (i, role) in ROLES.iter().enumerate() {
        prop::row(ui, role, "", |ui| {
            let tex = t.auto_roles[i].clone();
            let on = t.auto_pick == Some(i);
            let (r, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 34.0), egui::Sense::click());
            let p = ui.painter();
            if resp.hovered() || on {
                p.rect_filled(r, 4.0, theme::SURFACE_HI);
            }
            let img = egui::Rect::from_min_size(r.min + egui::vec2(2.0, 2.0), egui::vec2(30.0, 30.0));
            match tex.as_deref().and_then(|x| t.thumbs.get(&ctx, x)) {
                Some(id) => {
                    p.image(id, img, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
                }
                None => {
                p.rect_filled(img, 4.0, theme::BG);
            }
            }
            p.rect_stroke(img, 4.0, egui::Stroke::new(if on { 2.0 } else { 1.0 }, if on || resp.hovered() { theme::ACCENT } else { theme::LINE }), egui::StrokeKind::Inside);
            let name = tex.as_ref().and_then(|x| t.swatches.iter().find(|(s, _)| s == x)).map_or(if i == 3 { "нет".to_string() } else { "не выбрано".to_string() }, |(_, n)| n.clone());
            p.text(egui::pos2(img.right() + 8.0, r.center().y), egui::Align2::LEFT_CENTER, name, egui::FontId::proportional(13.0), theme::TEXT);
            theme::mark(&ctx, format!("auto:role:{i}"), r);
            if resp.on_hover_text("Выбрать другую текстуру").clicked() {
                t.auto_pick = if on { None } else { Some(i) };
            }
            if t.auto_pick == Some(i) {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(prop::GAP, prop::GAP);
                    if i == 3 {
                        let r = ui.selectable_label(t.auto_roles[3].is_none(), "нет");
                        theme::mark(&ctx, "auto:choose:none", r.rect);
                        if r.clicked() {
                            t.auto_roles[3] = None;
                            t.auto_pick = None;
                        }
                    }
                    for (k, (tex, name)) in t.paired.clone().iter().enumerate() {
                        let (r, resp) = ui.allocate_exact_size(egui::vec2(40.0, 40.0), egui::Sense::click());
                        if let Some(id) = t.thumbs.get(&ctx, tex) {
                            ui.painter().image(id, r, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), egui::Color32::WHITE);
                        }
                        ui.painter().rect_stroke(r, 4.0, egui::Stroke::new(1.0, if resp.hovered() { theme::ACCENT } else { theme::LINE }), egui::StrokeKind::Inside);
                        theme::mark(&ctx, format!("auto:choose:{k}"), r);
                        if resp.on_hover_text(name.as_str()).clicked() {
                            t.auto_roles[i] = Some(tex.clone());
                            t.auto_pick = None;
                        }
                    }
                });
            }
        });
        if i == 3 && t.auto_roles[3].is_some() {
            prop::row(ui, "Выше чем", "Высота, с которой начинаются вершины; Alt + {mouse:left} по земле — взять её", |ui| {
                let mut h = t.auto_rules.high.unwrap_or(512.0);
                let r = prop::field(ui, "auto:high", &mut h, -65536.0..=65536.0, 4.0, prop::Unit::Units, true);
                if r.changed() || t.auto_rules.high.is_none() {
                    t.auto_rules.high = Some(h);
                }
            });
        }
    }
    prop::row(ui, "Склон от", "Круче этого — текстура склонов", |ui| {
        let mut deg = t.auto_rules.slope as f32;
        let r = prop::slider(ui, "auto:slope", &mut deg, *SLOPE.start()..=*SLOPE.end(), 1.0, "°");
        if r.changed() {
            t.auto_rules.slope = deg as f64;
        }
    });
    let (n, for_sel) = planned;
    if for_sel {
        let what = if t.auto_whole { "Вся земля" } else { "Выделенная земля" };
        ui.add_space(prop::GAP);
        ui.colored_label(theme::ACCENT, if n == 0 { format!("{what}: здесь уже так — менять нечего") } else { format!("{what}: перекрасится {n} кв.") });
        prop::buttons(ui, |ui| {
            let r = ui.button("Применить");
            theme::mark(&ctx, "auto:apply", r.rect);
            if r.clicked() {
                t.auto_apply = true;
            }
            let r = ui.button("Отмена");
            theme::mark(&ctx, "auto:cancel", r.rect);
            if r.clicked() {
                t.auto_cancel = true;
            }
        });
    } else {
        if let Some(s) = &t.auto_said {
            let r = ui.colored_label(theme::ACCENT, s.as_str());
            theme::mark(&ctx, "auto:said", r.rect);
        }
        prop::note(ui, "Наведите — на земле видно, что получится; {mouse:left} — покрасить круг");
        prop::buttons(ui, |ui| {
            let r = ui.button("Покрасить выделенную землю…").on_hover_text("Земля, выделенная в «Гранях»: сначала будет видно, что получится");
            theme::mark(&ctx, "auto:selection", r.rect);
            if r.clicked() {
                t.auto_sel = true;
            }
            let r = ui.button("Покрасить всю землю…").on_hover_text("Все склоны, низины и вершины карты по этим правилам: сначала будет видно, что получится");
            theme::mark(&ctx, "auto:all", r.rect);
            if r.clicked() {
                t.auto_all = true;
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pairs() -> Vec<Pair> {
        let p = |m: &str, a: &str, b: &str| Pair { mat: m.into(), a: a.into(), b: b.into() };
        vec![p("ROCK_G", "rock", "ground"), p("FIELD_G", "dirt", "ground"), p("ROCK_GRASS", "rock", "grass")]
    }

    #[test]
    fn roles_by_slope_and_water() {
        let r = Rules::default();
        assert_eq!(weights(1.0, 0.0, 0.0, r), [0.0, 1.0, 0.0, 0.0]);
        assert_eq!(weights(0.5, 0.0, 0.0, r), [1.0, 0.0, 0.0, 0.0]);
        assert_eq!(weights(1.0, 1.0, 0.0, r), [0.0, 0.0, 1.0, 0.0]);
        // high ground: flat and above the height, unless steep
        let hi = Rules { high: Some(500.0), ..r };
        assert_eq!(weights(1.0, 0.0, 700.0, hi), [0.0, 0.0, 0.0, 1.0]);
        assert_eq!(weights(0.5, 0.0, 700.0, hi)[0], 1.0);
        assert_eq!(weights(1.0, 0.0, 300.0, hi), [0.0, 1.0, 0.0, 0.0]);
        // a steeper threshold leaves a 35° slope green
        let nz = 35f64.to_radians().cos();
        assert!(weights(nz, 0.0, 0.0, r)[0] > 0.5);
        assert_eq!(weights(nz, 0.0, 0.0, Rules { slope: 50.0, ..r })[0], 0.0);
        assert_eq!(shore(&[([0.0, 0.0, -10.0], [100.0, 100.0, 0.0])], [50.0, 300.0, 4.0]), 0.0);
        assert!(shore(&[([0.0, 0.0, -10.0], [100.0, 100.0, 0.0])], [50.0, 110.0, 4.0]) > 0.9);
        assert_eq!(shore(&[([0.0, 0.0, -300.0], [100.0, 100.0, 0.0])], [50.0, 50.0, -250.0]), 1.0);
    }

    #[test]
    fn remaps_keep_what_shows() {
        let ps = pairs();
        assert_eq!(remap(&ps[1], 250.0, &ps[0]), Some(255.0));
        assert_eq!(remap(&ps[1], 200.0, &ps[0]), None);
        assert_eq!(remap(&ps[1], 10.0, &ps[0]), None);
        assert_eq!(remap(&ps[0], 30.0, &ps[0]), Some(30.0));
    }

    #[test]
    fn a_face_takes_the_blend_its_vertices_want() {
        let ps = pairs();
        let p = Patch { material: "FIELD_G".into(), alpha: vec![255.0; 4], pos: vec![[0.0; 3]; 4], ..Default::default() };
        let want: Vec<HashMap<String, f64>> = (0..4).map(|k| HashMap::from([((if k < 2 { "rock" } else { "ground" }).to_string(), 1.0)])).collect();
        let c = plan_face(&ps, &p, &[1.0; 4], &want).unwrap();
        assert_eq!((c.mat.as_str(), c.alpha.clone()), ("ROCK_G", vec![0.0, 0.0, 255.0, 255.0]));
        // outside the circle a vertex that shows dirt can not take a blend without dirt
        let p2 = Patch { alpha: vec![0.0, 0.0, 255.0, 255.0], ..p };
        let c = plan_face(&ps, &p2, &[0.0, 0.0, 1.0, 1.0], &want);
        assert!(c.is_none_or(|c| c.mat == "FIELD_G"));
    }

    #[test]
    fn a_mixed_vertex_outside_the_circle_keeps_the_face_on_its_blend() {
        let ps = pairs();
        let p = Patch { material: "FIELD_G".into(), alpha: vec![140.0, 200.0, 255.0, 255.0], pos: vec![[0.0; 3]; 4], ..Default::default() };
        let want: Vec<HashMap<String, f64>> = (0..4).map(|_| HashMap::from([("rock".to_string(), 1.0)])).collect();
        let c = plan_face(&ps, &p, &[0.0, 0.0, 1.0, 1.0], &want);
        assert!(c.as_ref().is_none_or(|c| c.mat == "FIELD_G" && c.alpha[..2] == [140.0, 200.0]), "{:?}", c.map(|c| (c.mat, c.alpha)));
    }
}
