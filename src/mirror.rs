//! «Зеркало»: a func_reflective_glass panel hung on a wall, its card, and the limits the game puts on mirrors
//! told where a person runs into them. The game draws one reflection at a time (mirrors and water share it),
//! so two mirrors not in one plane, or a mirror and water, seen together reflect wrong in one of them.

use std::collections::BTreeSet;

use bevy::prelude::*;
use bevy_egui::egui;
use serde_json::{Value, json};

use crate::actions::{Action, ActionResult};
use crate::brushes::Brushes;
use crate::doc::{Doc, SolidOwner};
use crate::editor::{self, Editor};
use crate::icons::{Icon, IconSet};
use crate::ui::theme;

type V3 = [f64; 3];

pub const CLASS: &str = "func_reflective_glass";
/// The game's own mirror surface: reflects the view, nothing to pack.
pub const GLASS: &str = "GLASS/REFLECTIVEGLASS001";
const NODRAW: &str = "TOOLS/TOOLSNODRAW";
/// A new mirror, wide × high: about 0.9 × 1.5 m.
pub const SIZE: [f32; 2] = [48.0, 80.0];
const THICK: f64 = 2.0;
/// One press of «шире» / «выше».
pub const STEP: f64 = 8.0;
pub const MIN: f64 = 16.0;
pub const MAX: f64 = 1024.0;
/// Mirrors and water nearer than this are taken as seen together (about 30 m).
const SEEN: f64 = 1536.0;

fn add(a: V3, b: V3, s: f64) -> V3 {
    [a[0] + b[0] * s, a[1] + b[1] * s, a[2] + b[2] * s]
}
fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn neg(a: V3) -> V3 {
    [-a[0], -a[1], -a[2]]
}

/// A wall's outward direction, set on an axis when it is within float noise of one: a mirror on a plain wall
/// keeps whole-unit corners. A wall leaning more than a few degrees is refused: the mirror stands upright and
/// would sink into it at one edge.
pub fn level(n: V3) -> Option<V3> {
    let l = n[0].hypot(n[1]);
    if n[2].abs() > 0.02 || l < 0.99 {
        return None;
    }
    let mut n = [n[0] / l, n[1] / l, 0.0];
    for k in 0..2 {
        if n[k].abs() > 0.99999 {
            let s = n[k].signum();
            n = [0.0; 3];
            n[k] = s;
        }
    }
    Some(n)
}

/// Across the mirror, to the right of one looking at it from the room is the other way: any fixed choice will do.
fn right(n: V3) -> V3 {
    cross([0.0, 0.0, 1.0], n)
}

/// The brush of a mirror: its back on the wall at `at` (the middle of the mirror), the face that reflects out
/// along `n`, the other five not drawn. `ids` gives the solid's id first, then one per side.
pub fn solid_text(at: V3, n: V3, w: f64, h: f64, ids: impl FnMut() -> u64) -> String {
    panel_text(at, n, w, h, GLASS, None, ids)
}

/// A thin panel on a wall like [solid_text], its front face of `front`. With `fit` (a square picture's size in
/// texels) the picture is laid across the face's width once, upright and not mirrored for one looking at it, its
/// texels square and its middle on the face's middle: a face lower than wide shows a band of it; without, the
/// texture tiles at the usual scale.
pub fn panel_text(at: V3, n: V3, w: f64, h: f64, front: &str, fit: Option<f64>, mut ids: impl FnMut() -> u64) -> String {
    let up = [0.0, 0.0, 1.0];
    let r = right(n);
    let c = add(at, n, THICK / 2.0);
    let half = |a: V3| if a == n || a == neg(n) { THICK / 2.0 } else if a == r || a == neg(r) { w / 2.0 } else { h / 2.0 };
    // outward normal, then two directions in the face whose cross product is that normal
    let faces = [(n, r, up), (neg(n), up, r), (r, up, n), (neg(r), n, up), (up, n, r), (neg(up), r, n)];
    let f = |v: f64| crate::brushedit::fmt(v, 3);
    let p = |v: V3| format!("({} {} {})", f(v[0]), f(v[1]), f(v[2]));
    let mut t = format!("\tsolid\n\t{{\n\t\t\"id\" \"{}\"\n", ids());
    for (k, (o, e1, e2)) in faces.into_iter().enumerate() {
        let a = add(c, o, half(o));
        // (c − a) × (b − a) is the side's outward normal in the file's way of writing a plane
        let plane = format!("{} {} {}", p(a), p(add(a, e2, 64.0)), p(add(a, e1, 64.0)));
        let material = if k == 0 { front } else { NODRAW };
        let (u, v) = if o[2].abs() > 0.5 { (r, neg(n)) } else if o == n || o == neg(n) { (r, neg(up)) } else { (n, neg(up)) };
        let axis = |a: V3, shift: f64, scale: f64, nd: usize| {
            let g = |v: f64| crate::brushedit::fmt(v, nd);
            format!("[{} {} {} {}] {}", g(a[0]), g(a[1]), g(a[2]), g(shift), g(scale))
        };
        let (ua, va) = match fit.filter(|_| k == 0) {
            Some(size) => {
                // a picture is laid to the texel: the axes as written (six places) give the shifts, so a slanted
                // wall far from the map's middle does not slide it
                let six = |a: V3| a.map(|x| (x * 1e6).round() / 1e6);
                let (u6, v6) = (six(u), six(v));
                let face = add(c, n, THICK / 2.0);
                let corners = [add(add(face, r, -w / 2.0), up, h / 2.0), add(add(face, r, w / 2.0), up, h / 2.0), add(add(face, r, -w / 2.0), up, -h / 2.0), add(add(face, r, w / 2.0), up, -h / 2.0)];
                let lo = |a: V3| corners.iter().map(|q| dot(*q, a)).fold(f64::MAX, f64::min);
                let mid = |a: V3| corners.iter().map(|q| dot(*q, a)).sum::<f64>() / 4.0;
                // texel = p·axis / scale + shift: the left edge at 0, the middle of the height at size / 2
                let s = w / size;
                (axis(u6, -lo(u6) / s, s, 6), axis(v6, size / 2.0 - mid(v6) / s, s, 6))
            }
            None => (axis(u, 0.0, 0.25, 3), axis(v, 0.0, 0.25, 3)),
        };
        t += &format!(
            "\t\tside\n\t\t{{\n\t\t\t\"id\" \"{}\"\n\t\t\t\"plane\" \"{plane}\"\n\t\t\t\"material\" \"{material}\"\n\t\t\t\"uaxis\" \"{ua}\"\n\t\t\t\"vaxis\" \"{va}\"\n\t\t\t\"rotation\" \"0\"\n\t\t\t\"lightmapscale\" \"16\"\n\t\t\t\"smoothing_groups\" \"0\"\n\t\t}}\n",
            ids(),
        );
    }
    t += "\t\teditor\n\t\t{\n\t\t\t\"color\" \"0 180 0\"\n\t\t\t\"visgroupshown\" \"1\"\n\t\t\t\"visgroupautoshown\" \"1\"\n\t\t}\n\t}\n";
    t
}

/// A mirror on the map, read back from its brush.
#[derive(Clone, Debug, PartialEq)]
pub struct Mirror {
    pub ent: u64,
    pub solid: u64,
    /// The middle of the face that reflects.
    pub centre: V3,
    pub n: V3,
    pub w: f64,
    pub h: f64,
}

impl Mirror {
    /// The middle of its back, on the wall.
    pub fn at(&self) -> V3 {
        add(self.centre, self.n, -THICK)
    }
}

fn is_mirror(doc: &Doc, owner: &SolidOwner) -> bool {
    doc.owner_kv(owner).is_some_and(|kv| kv.iter().any(|(k, v)| k.eq_ignore_ascii_case("classname") && v.eq_ignore_ascii_case(CLASS)))
}

/// Marks a mirror hung here: a panel of the known shape, which the card may rebuild at another size. Not in the
/// FGD; the engine ignores it.
const OWN: &str = "rh_mirror";

fn is_own(doc: &Doc, owner: &SolidOwner) -> bool {
    doc.owner_kv(owner).is_some_and(|kv| kv.iter().any(|(k, _)| k.eq_ignore_ascii_case(OWN)))
}

/// [read_exact] to a thousandth, as the cards and the checks show it.
pub fn read(ent: u64, solid: u64, text: &str) -> Option<Mirror> {
    let m = read_exact(ent, solid, text)?;
    Some(rounded(m))
}

/// To a thousandth of a unit, as the card shows and the checks compare.
pub fn rounded(m: Mirror) -> Mirror {
    let r3 = |v: f64| (v * 1000.0).round() / 1000.0;
    Mirror { centre: m.centre.map(r3), n: m.n.map(r3), w: r3(m.w), h: r3(m.h), ..m }
}

/// A mirror brush: its reflecting face is the largest side of a reflective glass, else the largest side not of a
/// tool texture (a mirror made elsewhere with a glass of its own). Unrounded, for rebuilding it in its place.
pub fn read_exact(ent: u64, solid: u64, text: &str) -> Option<Mirror> {
    read_face(ent, solid, text, None)
}

/// As [read_exact], the front being side `front` when it is known (a panel made by [panel_text]: side 0),
/// whatever the materials of the others.
pub fn read_face(ent: u64, solid: u64, text: &str, front: Option<usize>) -> Option<Mirror> {
    let s = crate::brushedit::parse(text)?;
    let (faces, _) = crate::brush::solid_faces(&s);
    let area = |f: &crate::brush::Face| {
        let v = &f.verts;
        let mut a = [0.0; 3];
        for k in 1..v.len().saturating_sub(1) {
            let c = cross(sub(v[k], v[0]), sub(v[k + 1], v[0]));
            a = add(a, c, 1.0);
        }
        dot(a, a).sqrt() / 2.0
    };
    let mat = |f: &&crate::brush::Face| s.sides[f.side_index].material.to_ascii_uppercase();
    let largest = |keep: &dyn Fn(&str) -> bool| faces.iter().filter(|f| keep(&mat(f))).max_by(|a, b| area(a).total_cmp(&area(b)));
    let front = match front {
        Some(k) => faces.iter().find(|f| f.side_index == k)?,
        None => largest(&|m| m.contains("REFLECTIVE")).or_else(|| largest(&|m| !m.starts_with("TOOLS/")))?,
    };
    let n = front.normal;
    let centre = front.verts.iter().fold([0.0; 3], |a, v| add(a, *v, 1.0 / front.verts.len() as f64));
    let (r, up) = (right(n), [0.0, 0.0, 1.0]);
    let span = |a: V3| {
        let (lo, hi) = front.verts.iter().map(|v| dot(*v, a)).fold((f64::MAX, f64::MIN), |(l, h), x| (l.min(x), h.max(x)));
        hi - lo
    };
    Some(Mirror { ent, solid, centre, n, w: span(r), h: span(up) })
}

pub fn mirrors(doc: &Doc) -> Vec<Mirror> {
    doc.solids()
        .filter(|(_, o)| is_mirror(doc, o))
        .filter_map(|(id, o)| read(o.entity()?, id, doc.solid(id)?))
        .collect()
}

fn metres(u: f64) -> String {
    format!("{} м", crate::names::num(u / crate::tools::UNITS_PER_M as f64, 1))
}

/// What the game will do wrong with this mirror, in plain words: another mirror or water seen with it.
pub fn warnings(this: &Mirror, all: &[Mirror], water: &[(V3, V3)]) -> Vec<String> {
    let mut out = Vec::new();
    let mut facing: Option<f64> = None;
    let mut beside: Option<f64> = None;
    for o in all.iter().filter(|o| o.solid != this.solid) {
        let d = sub(o.centre, this.centre);
        // one plane: the game draws them with one reflection
        if dot(this.n, o.n) > 0.999 && dot(this.n, d).abs() < 1.0 {
            continue;
        }
        let dist = dot(d, d).sqrt();
        if dist > SEEN {
            continue;
        }
        let opposite = dot(this.n, o.n) < -0.999;
        let ahead = dot(d, this.n) > 1.0;
        // two half-spaces in front of the mirrors meet unless they turn their backs on each other; whether a
        // wall stands between them is not looked at
        if opposite && !ahead {
            continue;
        }
        if opposite || (dot(this.n, o.n) < -0.5 && ahead && dot(neg(d), o.n) > 1.0) {
            facing = Some(facing.map_or(dist, |f| f.min(dist)));
        } else {
            beside = Some(beside.map_or(dist, |f| f.min(dist)));
        }
    }
    if let Some(d) = facing {
        out.push(format!("Напротив висит другое зеркало ({} отсюда). Игра рисует одно отражение за раз: когда видно оба, верно отразит только одно, а зеркало в зеркале не отражается. Повесьте их в одну стену или уберите одно.", metres(d)));
    } else if let Some(d) = beside {
        out.push(format!("Рядом другое зеркало не в этой стене ({} отсюда). Когда их видно вместе, верно отразит только одно: игра рисует одно отражение за раз. Зеркала в одной стене работают вместе.", metres(d)));
    }
    // any corner of the water's top in front of the mirror
    let near_water = water
        .iter()
        .filter(|(lo, hi)| [lo[0], hi[0]].iter().any(|x| [lo[1], hi[1]].iter().any(|y| dot(sub([*x, *y, hi[2]], this.centre), this.n) > 1.0)))
        .map(|(lo, hi)| {
            let q = [0, 1, 2].map(|k| this.centre[k].clamp(lo[k], hi[k]));
            let d = sub(q, this.centre);
            dot(d, d).sqrt()
        })
        .filter(|d| *d <= SEEN)
        .fold(None, |m: Option<f64>, d| Some(m.map_or(d, |m| m.min(d))));
    if let Some(d) = near_water {
        out.push(format!("Перед зеркалом вода ({} отсюда). Вода и зеркало делят одно отражение: когда в кадре и вода, и зеркало, зеркало может ничего не отразить.", metres(d)));
    }
    out
}

fn water_boxes(b: &Brushes) -> Vec<(V3, V3)> {
    b.info.values().filter(|i| i.geo.water && !i.geo.disp).map(|i| (i.geo.lo, i.geo.hi)).collect()
}

/// What the card shows of a selected mirror.
#[derive(Clone, Debug)]
pub struct MirrorView {
    pub mirror: Mirror,
    /// Hung here: the card may change its size.
    pub own: bool,
    pub warnings: Vec<String>,
}

/// The selection is one mirror's brush.
pub fn view(ed: &Editor, b: &Brushes, ids: &BTreeSet<u64>) -> Option<MirrorView> {
    let [id] = ids.iter().copied().collect::<Vec<_>>()[..] else { return None };
    let owner = ed.doc.solid_owner(id)?;
    if !is_mirror(&ed.doc, owner) {
        return None;
    }
    let mirror = read(owner.entity()?, id, ed.doc.solid(id)?)?;
    let all = mirrors(&ed.doc);
    let warnings = warnings(&mirror, &all, &water_boxes(b));
    Some(MirrorView { mirror, own: is_own(&ed.doc, owner), warnings })
}

// ------------------------------------------------------------------------------------------ actions

/// A new mirror hung on the wall at `at` (Source), facing `normal`.
pub fn place(world: &mut World, at: V3, normal: V3, w: Option<f64>, h: Option<f64>) -> ActionResult {
    let n = level(normal).ok_or("Зеркало вешают на стену, не на пол и не на потолок")?;
    let (w, h) = (w.unwrap_or(SIZE[0] as f64).clamp(MIN, MAX), h.unwrap_or(SIZE[1] as f64).clamp(MIN, MAX));
    for m in [GLASS, NODRAW] {
        if !crate::brushes::ensure_material(world, m) {
            return Err(format!("нет материала {m}"));
        }
    }
    // whole units keep a mirror on a wall along an axis flush with it; on a slanted wall only the height is
    // rounded, so its back stays on the wall
    let square = n[0] == 0.0 || n[1] == 0.0;
    let at = if square { at.map(|v| v.round()) } else { [at[0], at[1], at[2].round()] };
    // a click on a marker standing in the room gives a level "wall" in the air
    let behind = world.get_resource::<Brushes>().and_then(|b| b.pick_ray(add(at, n, 4.0), neg(n)));
    if !behind.is_some_and(|(_, t)| t <= 6.0) {
        return Err("Здесь нет стены: зеркало вешают на стену".into());
    }
    let (sid, text, eid) = {
        let mut ed = world.resource_mut::<Editor>();
        let text = solid_text(at, n, w, h, || ed.doc.alloc_id());
        let sid = crate::brushedit::key_id(&text).ok_or("mirror: no id")?;
        (sid, text, ed.doc.alloc_id())
    };
    let owner = SolidOwner::New { id: eid, kv: vec![("classname".into(), CLASS.into()), (OWN.into(), "1".into())], conn: String::new() };
    editor::apply_mixed(world, "Зеркало", vec![], vec![(sid, Some(text), owner)])?;
    crate::brushes::select(world, vec![sid], false, Some(sid), None);
    // its card at once: what the game will do with it is said the moment it is hung
    if let Some(mut u) = world.get_resource_mut::<crate::ui::UiState>() {
        if u.tool == crate::ui::Tool::Thing {
            u.tool = crate::ui::Tool::Move;
        }
    }
    crate::ui::open_card(world);
    Ok(json!({"id": eid, "brush": sid}))
}

/// The mirror of brush `brush` made `w` × `h`, its middle where it was.
pub fn resize(world: &mut World, brush: u64, w: f64, h: f64) -> ActionResult {
    let (text, owner) = {
        let ed = world.resource::<Editor>();
        let owner = ed.doc.solid_owner(brush).cloned().ok_or("нет такого блока")?;
        if !is_mirror(&ed.doc, &owner) {
            return Err("это не зеркало".into());
        }
        // a mirror made elsewhere may be any shape and texture: rebuilt as a plain panel it would lose them
        if !is_own(&ed.doc, &owner) {
            return Err("это зеркало сделано не в редакторе: его размер меняют, как у блока".into());
        }
        let old = ed.doc.solid(brush).ok_or("нет такого блока")?;
        let m = read_exact(owner.entity().unwrap_or(0), brush, old).ok_or("зеркало не читается")?;
        let mut keep = crate::doc::text_ids(old).into_iter();
        let mut ed_ids = Vec::new();
        let text = solid_text(m.at(), level(m.n).unwrap_or(m.n), w.clamp(MIN, MAX).round(), h.clamp(MIN, MAX).round(), || {
            let id = keep.next().unwrap_or(0);
            ed_ids.push(id);
            id
        });
        if ed_ids.contains(&0) {
            return Err("зеркало не читается".into());
        }
        (text, owner)
    };
    editor::apply_mixed(world, "Размер зеркала", vec![], vec![(brush, Some(text), owner)])?;
    Ok(json!({"brush": brush}))
}

/// Every mirror with what its card would say, for the checks.
pub fn info(world: &World) -> Value {
    let ed = world.resource::<Editor>();
    let water = world.get_resource::<Brushes>().map(water_boxes).unwrap_or_default();
    let all = mirrors(&ed.doc);
    let own = |m: &Mirror| ed.doc.solid_owner(m.solid).is_some_and(|o| is_own(&ed.doc, o));
    json!({"mirrors": all.iter().map(|m| json!({"ent": m.ent, "brush": m.solid, "own": own(m), "centre": m.centre, "normal": m.n, "w": m.w, "h": m.h, "warnings": warnings(m, &all, &water)})).collect::<Vec<_>>()})
}

// ------------------------------------------------------------------------------------------ card

pub fn card(ui: &mut egui::Ui, set: &IconSet, actions: &mut crate::actions::Actions, v: Option<&MirrorView>) -> bool {
    let Some(v) = v else { return false };
    let m = &v.mirror;
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(egui::vec2(32.0, 32.0), egui::Sense::hover());
        crate::icons::paint(ui.painter(), r, Icon::EntMirror, theme::ACCENT, set);
        ui.vertical(|ui| {
            let t = ui.label(egui::RichText::new("Зеркало").size(17.0).strong());
            theme::mark(ui.ctx(), "mirror:title", t.rect);
            let s = ui.label(theme::dim(format!("{} × {} · на стене", metres(m.w), metres(m.h))));
            theme::mark(ui.ctx(), "mirror:size", s.rect);
        });
    });
    ui.add_space(4.0);
    let n = ui.add(egui::Label::new(theme::faint("Отражает комнату, вещи и других игроков — в игре, после сборки. В окне редактора видна серебристая гладь.")).wrap());
    theme::mark(ui.ctx(), "mirror:about", n.rect);
    theme::section(ui, "Размер");
    if !v.own {
        let r = ui.add(egui::Label::new(theme::faint("Это зеркало сделано не в редакторе: его размер меняют, как у блока.")).wrap());
        theme::mark(ui.ctx(), "mirror:foreign", r.rect);
    }
    let brush = m.solid;
    let size = |w: f64, h: f64| Action::Game(crate::gameobj::GameReq::MirrorSize { brush, w, h });
    for (label, mark, cur, grow) in [("Ширина", "mirror:w", m.w, true), ("Высота", "mirror:h", m.h, false)].into_iter().filter(|_| v.own) {
        ui.horizontal(|ui| {
            ui.label(theme::dim(label));
            ui.label(metres(cur));
            for (txt, d, key) in [(if grow { "уже" } else { "ниже" }, -STEP, "less"), (if grow { "шире" } else { "выше" }, STEP, "more")] {
                let next = cur + d;
                let b = ui.add_enabled((MIN..=MAX).contains(&next), egui::Button::new(txt)).on_hover_text(format!("на {}; середина остаётся на месте", metres(STEP)));
                theme::mark(ui.ctx(), format!("{mark}:{key}"), b.rect);
                if b.clicked() {
                    actions.push(if grow { size(next, m.h) } else { size(m.w, next) });
                }
            }
        });
    }
    for (k, w) in v.warnings.iter().enumerate() {
        let r = ui.add(egui::Label::new(egui::RichText::new(format!("⚠ {w}")).color(theme::WARN)).wrap());
        theme::mark(ui.ctx(), format!("mirror:warn:{k}"), r.rect);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids() -> impl FnMut() -> u64 {
        let mut k = 100;
        move || {
            k += 1;
            k
        }
    }

    #[test]
    fn a_mirror_on_a_wall_reads_back_its_place_and_size() {
        for n in [[1.0, 0.0, 0.0], [0.0, -1.0, 0.0], [0.6, 0.8, 0.0]] {
            let t = solid_text([64.0, 32.0, 100.0], n, 48.0, 80.0, ids());
            let m = read(7, 101, &t).expect("a mirror");
            assert_eq!(m.n, n.map(|v| (v * 1000.0_f64).round() / 1000.0), "faces out of the wall");
            assert!((m.w - 48.0).abs() < 0.01 && (m.h - 80.0).abs() < 0.01, "{m:?}");
            let c = add([64.0, 32.0, 100.0], n, THICK);
            assert!((0..3).all(|k| (m.centre[k] - c[k]).abs() < 0.01), "{m:?}");
            assert_eq!(t.matches(GLASS).count(), 1);
            assert_eq!(t.matches(NODRAW).count(), 5);
        }
    }

    #[test]
    fn a_wall_direction_is_level_and_square_when_near_an_axis() {
        assert_eq!(level([0.999999, 0.001, 0.0]), Some([1.0, 0.0, 0.0]));
        assert_eq!(level([0.0, -1.0, 0.0]), Some([0.0, -1.0, 0.0]));
        assert_eq!(level([0.0, 0.1, 0.99]), None, "a floor is not a wall");
        assert_eq!(level([0.995, 0.0, 0.0998]), None, "a leaning wall would swallow an edge of the mirror");
        let d = level([0.995, 0.0998, 0.0]).unwrap();
        assert!(d[1] > 0.09, "a wall a few degrees off an axis keeps its own direction: {d:?}");
    }

    fn at(c: V3, n: V3) -> Mirror {
        Mirror { ent: 1, solid: (c[0] * 7.0 + c[1] * 3.0 + n[0] * 5.0 + n[1] * 11.0) as u64 + 1000, centre: c, n, w: 48.0, h: 80.0 }
    }

    #[test]
    fn mirrors_facing_each_other_or_seen_with_water_are_told() {
        let a = at([0.0, 0.0, 64.0], [1.0, 0.0, 0.0]);
        let b = at([256.0, 0.0, 64.0], [-1.0, 0.0, 0.0]);
        let w = warnings(&a, &[a.clone(), b.clone()], &[]);
        assert!(w.len() == 1 && w[0].contains("Напротив"), "{w:?}");
        // one wall: fine together
        let c = at([0.0, 128.0, 64.0], [1.0, 0.0, 0.0]);
        assert!(warnings(&a, &[a.clone(), c], &[]).is_empty());
        // back to back on two sides of a wall: never seen together
        let d = at([-8.0, 0.0, 64.0], [-1.0, 0.0, 0.0]);
        assert!(warnings(&a, &[a.clone(), d], &[]).is_empty());
        // on the next wall of a corner: seen together, not facing
        let e = at([128.0, -128.0, 64.0], [0.0, 1.0, 0.0]);
        let w = warnings(&a, &[a.clone(), e], &[]);
        assert!(w.len() == 1 && w[0].contains("Рядом другое зеркало"), "{w:?}");
        // round the outside corner of a pillar: each behind the other's plane, yet one can stand before both
        let p = at([-64.0, 64.0, 64.0], [0.0, 1.0, 0.0]);
        let w = warnings(&a, &[a.clone(), p], &[]);
        assert!(w.len() == 1 && w[0].contains("Рядом другое зеркало"), "{w:?}");
        // far away: not seen together
        let f = at([4000.0, 0.0, 64.0], [-1.0, 0.0, 0.0]);
        assert!(warnings(&a, &[a.clone(), f], &[]).is_empty());
        // a pool in front of it; one behind the wall is not
        let w = warnings(&a, &[a.clone()], &[([64.0, -64.0, 0.0], [256.0, 64.0, 16.0])]);
        assert!(w.len() == 1 && w[0].contains("вода"), "{w:?}");
        assert!(warnings(&a, &[a.clone()], &[([-256.0, -64.0, 0.0], [-64.0, 64.0, 16.0])]).is_empty());
    }
}
