//! «Проём» over a block that is no part of «Строить»: the hole goes straight through the block as it is
//! ([`crate::tunnel`]), or the pointer says why it does not. Nothing stands in for the block while the
//! pointer moves: each frame is a ray pick, and the cut is worked out again only when what it would be
//! changes (the block, its face, the place on it, the card, the map).

use bevy::prelude::*;
use serde_json::{Value, json};

use super::geom::V2;
use super::{BuildUi, BuiltCache, Frame, GhostLines, clear_ghost, fmt_len, ray_src, snap_along};
use crate::actions::{Action, Actions};
use crate::brushes::{BrushReq, Brushes};
use crate::cutout::CutWall;
use crate::editor::Editor;
use crate::scene::to_bevy;
use crate::tunnel::{self, Face, Kind};

/// What the card asks for: a wall opening (a hatch over a level face), or a kind of roof opening.
#[derive(Clone, Copy)]
pub enum Want {
    Wall,
    Roof(&'static str),
}

#[derive(Clone)]
struct Ready {
    req: BrushReq,
    lines: Vec<(Vec3, Vec3)>,
    readout: String,
    kind: Kind,
    leaf: bool,
}

/// A block with holes the pointer was over, with its front face and holes in the axes they were cut in.
#[derive(Clone)]
struct Holed {
    rev: u64,
    wall: CutWall,
    face: Face,
    holes: Vec<Vec<V2>>,
}

/// A hole of a block slid by a drag along its face.
#[derive(Clone, Debug)]
pub struct Slide {
    brush: u64,
    idx: usize,
    press: V2,
    /// The hole reaches the block's foot: it slides along only.
    along_only: bool,
    delta: V2,
}

#[derive(Default, Clone)]
pub struct State {
    face: Option<(String, Result<Face, String>)>,
    cut: Option<(String, Result<Ready, String>)>,
    cut_at: Option<std::time::Instant>,
    holed: Option<Holed>,
    pub slide: Option<Slide>,
    slid: Option<(V2, Result<(), String>)>,
    place: Option<BrushReq>,
    /// For the checks: the block under the pointer, the hole of it under the pointer, the words said.
    over: Option<u64>,
    hole: Option<usize>,
    why: Option<String>,
}

/// What the control port tells about it.
pub fn info(s: &State) -> Value {
    let ready = s.cut.as_ref().filter(|_| s.over.is_some() && s.why.is_none() && s.hole.is_none()).and_then(|c| c.1.as_ref().ok());
    json!({
        "over": s.over,
        "hole": s.hole,
        "why": s.why,
        "ready": ready.map(|r| json!({"kind": r.kind.code(), "leaf": r.leaf, "brush": r.req.brush, "normal": r.req.normal, "at": r.req.t, "size": r.req.size})),
        "slide": s.slide.as_ref().map(|x| json!({"brush": x.brush, "idx": x.idx, "delta": x.delta})),
    })
}

fn line(a: [f64; 3], b: [f64; 3]) -> (Vec3, Vec3) {
    (Vec3::from_array(to_bevy(a)), Vec3::from_array(to_bevy(b)))
}

fn ring(pts: &[[f64; 3]], lift: [f64; 3]) -> Vec<(Vec3, Vec3)> {
    let n = pts.len();
    let up = |p: [f64; 3]| [p[0] + lift[0], p[1] + lift[1], p[2] + lift[2]];
    (0..n).map(|k| line(up(pts[k]), up(pts[(k + 1) % n]))).collect()
}

/// The edges of every face of `texts`.
fn edges(texts: &[String]) -> Vec<(Vec3, Vec3)> {
    let mut out = Vec::new();
    for t in texts {
        let Some(s) = crate::brushedit::parse(t) else { continue };
        for f in crate::brush::solid_faces(&s).0 {
            out.extend(ring(&f.verts, [0.0; 3]));
        }
    }
    out
}

fn tool_words(mat: &str) -> String {
    let m = mat.to_ascii_lowercase();
    let what = if m.contains("nodraw") {
        "грань, которой не видно в игре"
    } else if m.contains("clip") || m.contains("invisible") {
        "невидимая стена: она только не пускает игроков"
    } else if m.contains("trigger") {
        "зона-триггер, её в игре не видно"
    } else if m.contains("skybox") || m.contains("sky") {
        "небо карты"
    } else if m.contains("hint") || m.contains("skip") {
        "служебный блок для сборки карты"
    } else if m.contains("areaportal") {
        "проход-портал для сборки карты"
    } else if m.contains("occluder") {
        "заслонка для скорости игры"
    } else {
        "служебный блок"
    };
    format!("это {what} — в ней проём не режется").replace("в ней проём не режется", if what.ends_with("блок") || what.ends_with("карты") && what.starts_with("служебный") { "в нём проём не режется" } else { "в ней проём не режется" })
}

fn entity_words(class: &str) -> String {
    let c = class.to_ascii_lowercase();
    let what = if c.starts_with("func_door") {
        "дверь"
    } else if c.starts_with("trigger_") {
        "зона-триггер"
    } else if c.starts_with("func_water") {
        "вода"
    } else if c == "func_brush" {
        "подвижный блок"
    } else if c.starts_with("func_breakable") {
        "разбиваемый блок"
    } else if c == "func_illusionary" {
        "блок-призрак, сквозь который ходят"
    } else if c.starts_with("func_physbox") {
        "блок с физикой"
    } else if c.contains("button") {
        "кнопка"
    } else if c == "func_ladder" {
        "лестница для лазанья"
    } else if c.contains("train") || c.contains("rotating") || c.contains("movelinear") {
        "движущийся блок"
    } else {
        "блок особой сущности"
    };
    format!("это {what} ({class}), а не простой блок: проём режется в блоке мира или детали")
}

/// Why the hole does not go into block `sid` through `face`, in the words the pointer shows.
pub(crate) fn refusal(world: &World, sid: u64, face: &Face) -> Option<String> {
    let (b, ed) = (world.resource::<Brushes>(), world.resource::<Editor>());
    let i = b.info.get(&sid)?;
    if world.resource::<BuiltCache>().parts.iter().any(|f| f.solids.contains(&sid)) {
        return Some("это постройка «Строить»: проём ставится в её стену, люк — в её пол, окно в крыше — в её скат".into());
    }
    if i.geo.water || crate::layers::of_world(&face.mat) == crate::layers::Layer::Water {
        return Some("это вода — в ней проём не режется".into());
    }
    if i.geo.tools || face.mat.to_ascii_uppercase().starts_with("TOOLS/") {
        return Some(tool_words(&face.mat));
    }
    if let Some((_, spec, _)) = crate::shape::record_of(ed, sid) {
        use crate::shape::What;
        return Some(match spec.what {
            What::Road => "это дорога: её куски собираются заново по её точкам, и проём бы пропал",
            What::Water => "это вода реки или озера — в ней проём не режется",
            What::Flat => "это ровная площадка по точкам: её куски собираются заново, и проём бы пропал",
            _ => "это вещь по точкам: её куски собираются заново, и проём бы пропал",
        }
        .into());
    }
    if let Some(o) = ed.doc.solid_owner(sid) {
        if o.entity().is_some() {
            let kv = ed.doc.owner_kv(o).unwrap_or_default();
            let class = kv.iter().find(|(k, _)| k == "classname").map(|(_, v)| v.clone()).unwrap_or_default();
            if !class.eq_ignore_ascii_case("func_detail") {
                return Some(entity_words(&class));
            }
        }
    }
    None
}

/// The plane of block `sid` the point `p` lies on, among those facing the ray: the key of its face.
fn plane_at(b: &Brushes, sid: u64, p: [f64; 3], d: [f64; 3]) -> Option<usize> {
    let planes = &b.info.get(&sid)?.geo.planes;
    let off = |pl: &([f64; 3], f64)| (pl.0[0] * p[0] + pl.0[1] * p[1] + pl.0[2] * p[2] - pl.1).abs();
    (0..planes.len()).filter(|i| planes[*i].0[0] * d[0] + planes[*i].0[1] * d[1] + planes[*i].0[2] * d[2] < 0.0).min_by(|a, c| off(&planes[*a]).total_cmp(&off(&planes[*c])))
}

enum Under {
    Nothing,
    /// The ground of displacements.
    Relief,
    Block(u64, f64),
}

fn under(world: &World, o: [f64; 3], d: [f64; 3]) -> Under {
    let hit = world.get_resource::<Brushes>().and_then(|b| b.pick_any(o, d));
    let relief = world.get_resource::<crate::terrain::Terrain>().and_then(|t| t.pick(Vec3::from_array(to_bevy(o)), Vec3::from_array(to_bevy(d)))).map(|x| x.1 as f64);
    match (hit, relief) {
        (Some((_, t)), Some(g)) if g < t - 1.0 => Under::Relief,
        (None, Some(_)) => Under::Relief,
        (Some((id, t)), _) => Under::Block(id, t),
        (None, None) => Under::Nothing,
    }
}

fn forget(u: &mut BuildUi) {
    u.plain.over = None;
    u.plain.hole = None;
    u.plain.why = None;
    u.plain.place = None;
}

/// One frame of «Проём» over a plain block. False when the pointer is over nothing it can speak of: the
/// caller says what to aim at.
pub(super) fn frame(world: &mut World, f: &Frame, want: Want) -> bool {
    if world.resource::<BuildUi>().plain.slide.is_some() {
        slide_frame(world, f);
        return true;
    }
    let Some((_, ray)) = f.ray.filter(|_| !f.over_ui) else {
        forget(&mut world.resource_mut::<BuildUi>());
        return false;
    };
    let (o, d) = ray_src(&ray);
    if let Some(k) = hole_under(world, o, d) {
        hole_frame(world, f, k);
        return true;
    }
    let (sid, t) = match under(world, o, d) {
        Under::Nothing => {
            forget(&mut world.resource_mut::<BuildUi>());
            return false;
        }
        Under::Relief => {
            say(world, f, None, Err("это рельеф — земля из сетки, в ней проём не режется. Её лепят в «Земля»".into()), "relief".into());
            return true;
        }
        Under::Block(sid, t) => (sid, t),
    };
    let p = [o[0] + d[0] * t, o[1] + d[1] * t, o[2] + d[2] * t];
    let rev = world.resource::<Editor>().revision;
    let Some(pi) = plane_at(world.resource::<Brushes>(), sid, p, d) else {
        forget(&mut world.resource_mut::<BuildUi>());
        return false;
    };
    let fkey = format!("{sid}|{pi}|{rev}");
    if world.resource::<BuildUi>().plain.face.as_ref().is_none_or(|x| x.0 != fkey) {
        let face = {
            let ed = world.resource::<Editor>();
            ed.doc.solid(sid).and_then(|t| tunnel::face_at(t, p, d)).ok_or_else(|| "этот блок не читается".to_string())
        };
        let face = face.and_then(|fc| refusal(world, sid, &fc).map_or(Ok(fc), Err));
        // a block with holes: kept for a hole under the pointer when it looks through one
        if let Some(fc) = face.as_ref().ok().filter(|fc| fc.upright()) {
            let w = crate::cutout::wall_of(world.resource::<Brushes>(), world.resource::<Editor>(), sid);
            if let Some(w) = w.filter(|w| (w.frame.n[0] * fc.n[0] + w.frame.n[1] * fc.n[1]).abs() > 0.9999) {
                let face = tunnel::wall_face(&w);
                let holes = tunnel::face_holes(&w, &face);
                world.resource_mut::<BuildUi>().plain.holed = Some(Holed { rev, wall: w, face, holes });
            }
        }
        world.resource_mut::<BuildUi>().plain.face = Some((fkey.clone(), face));
    }
    let face = match world.resource::<BuildUi>().plain.face.clone().map(|x| x.1) {
        Some(Ok(fc)) => fc,
        Some(Err(why)) => {
            say(world, f, Some(sid), Err(why), fkey);
            return true;
        }
        None => return false,
    };
    let (kind, w, h, z0, arch, leaf) = {
        let u = world.resource::<BuildUi>();
        let wall = super::OPENINGS[u.op_kind.min(super::OPENINGS.len() - 1)];
        match want {
            Want::Wall if face.level() => (Ok(Kind::Hatch), u.op_w, u.op_h, 0.0, false, false),
            Want::Wall => (Ok(Kind::of(wall.0).unwrap_or(Kind::Door)), u.op_w, u.op_h, u.op_z0, u.op_arch, u.op_leaf),
            Want::Roof(code) => {
                let (rw, rl) = super::roof_hole_size(code, None, None, &u);
                let k = match code {
                    "window" => Ok(Kind::Roof),
                    "hatch" => Ok(Kind::Hatch),
                    _ => Err("слуховое окно ставится только в скат крыши «Строить»".to_string()),
                };
                (k, rw, rl, 0.0, false, false)
            }
        }
    };
    let kind = match kind.and_then(|k| tunnel::face_refusal(&face, k).map_or(Ok(k), Err)) {
        Ok(k) => k,
        Err(why) => {
            say(world, f, Some(sid), Err(why), format!("{fkey}|kind"));
            return true;
        }
    };
    let uv = face.uv(p);
    let anchor = if kind.upright() { [snap_along(uv[0], f.grid, f.free), 0.0] } else { [snap_along(uv[0], f.grid, f.free), snap_along(uv[1], f.grid, f.free)] };
    let mat = world.get_resource::<crate::ui::UiState>().map(|u| u.block_material.clone()).unwrap_or_else(|| crate::brushes::BOX_MATERIAL.to_string());
    let ckey = format!("{fkey}|{kind:?}|{anchor:?}|{w}|{h}|{z0}|{arch}|{leaf}|{mat}");
    // without the snap every unit of pointer travel is a new cut: on a big map that is redone at most
    // every few frames, the shown one stays till then
    let stale = {
        let st = &world.resource::<BuildUi>().plain;
        let same_face = st.cut.as_ref().is_some_and(|c| c.0.starts_with(&format!("{fkey}|{kind:?}|")));
        f.free && same_face && st.cut_at.is_some_and(|t| t.elapsed() < std::time::Duration::from_millis(60))
    };
    if !stale && world.resource::<BuildUi>().plain.cut.as_ref().is_none_or(|c| c.0 != ckey) {
        let at = face.at(anchor);
        let req = BrushReq {
            op: "tunnel".into(),
            brush: Some(sid),
            normal: Some(face.n),
            t: Some(at),
            class: Some(kind.code().into()),
            size: Some([w, h, z0]),
            shape: Some(if arch { "arch" } else { "rect" }.into()),
            on: Some(leaf),
            ..Default::default()
        };
        let vfs = world.get_resource::<crate::assets::Lib>().map(|l| l.vfs.clone());
        let r = tunnel::Req { sid, n: face.n, at, kind, w, h, z0, arch, leaf };
        let res = tunnel::plan(world.resource::<Brushes>(), world.resource::<Editor>(), vfs.as_deref(), &mat, &r).map(|p| {
            let depth = p
                .gone
                .iter()
                .flat_map(|g| crate::reshape::corners(g))
                .map(|c| face.d - (face.n[0] * c[0] + face.n[1] * c[1] + face.n[2] * c[2]))
                .fold(0.0, f64::max);
            let out = [face.n[0] * 0.6, face.n[1] * 0.6, face.n[2] * 0.6];
            let mut lines = ring(&p.outline, out);
            lines.extend(edges(&p.gone));
            let (lo, hi) = bbox3(&p.outline, &face);
            let with_leaf = p.leaf.is_some();
            let readout = format!("{} {} × {} · насквозь {}{}", kind.name(), fmt_len(hi[0] - lo[0]), fmt_len(hi[1] - lo[1]), fmt_len(depth), if with_leaf { " · со створкой" } else { "" });
            Ready { req, lines, readout, kind, leaf: with_leaf }
        });
        let mut ui = world.resource_mut::<BuildUi>();
        ui.plain.cut = Some((ckey.clone(), res));
        ui.plain.cut_at = Some(std::time::Instant::now());
    }
    let (key, res) = world.resource::<BuildUi>().plain.cut.clone().unwrap_or_else(|| (ckey, Err(String::new())));
    say(world, f, Some(sid), res, key);
    true
}

fn bbox3(pts: &[[f64; 3]], face: &Face) -> (V2, V2) {
    let uv: Vec<V2> = pts.iter().map(|p| face.uv(*p)).collect();
    let lo = [uv.iter().map(|q| q[0]).fold(f64::MAX, f64::min), uv.iter().map(|q| q[1]).fold(f64::MAX, f64::min)];
    let hi = [uv.iter().map(|q| q[0]).fold(f64::MIN, f64::max), uv.iter().map(|q| q[1]).fold(f64::MIN, f64::max)];
    (lo, hi)
}

/// The cut under the pointer shown, or the words why there is none; a click puts it in, or repeats them.
fn say(world: &mut World, f: &Frame, sid: Option<u64>, res: Result<Ready, String>, key: String) {
    let key = format!("plain|{key}");
    if world.resource::<BuildUi>().ghost_key != key {
        world.resource_mut::<BuildUi>().ghost_key = key;
        clear_ghost(world);
        match &res {
            Ok(r) => world.resource_mut::<GhostLines>().lines = r.lines.clone(),
            Err(_) => {
                if let Some((_, ray)) = f.ray {
                    // a red cross where the pointer meets the block
                    let (o, d) = ray_src(&ray);
                    if let Some(t) = world.get_resource::<Brushes>().and_then(|b| b.pick_any(o, d)).map(|x| x.1) {
                        let c = [o[0] + d[0] * (t - 1.0), o[1] + d[1] * (t - 1.0), o[2] + d[2] * (t - 1.0)];
                        let s = 10.0;
                        world.resource_mut::<GhostLines>().bad = vec![line([c[0] - s, c[1], c[2] - s], [c[0] + s, c[1], c[2] + s]), line([c[0], c[1] - s, c[2] + s], [c[0], c[1] + s, c[2] - s])];
                    }
                }
            }
        }
    }
    let mut u = world.resource_mut::<BuildUi>();
    u.hover_op = None;
    u.hover_roof = None;
    u.plain.over = sid;
    u.plain.hole = None;
    match &res {
        Ok(r) => {
            u.error = None;
            u.plain.why = None;
            u.readout = Some(r.readout.clone());
            u.hint = format!("{{mouse:left}} — {} здесь, насквозь через блок{} · Ctrl — без привязки · Esc — выйти", r.kind.name(), if r.leaf { ", со створкой" } else { "" });
        }
        Err(why) => {
            u.error = Some(why.clone());
            u.plain.why = Some(why.clone());
            u.readout = None;
            u.hint = format!("{why} · Esc — выйти");
        }
    }
    if f.left_down {
        u.plain.place = res.as_ref().ok().map(|r| r.req.clone());
    }
    if f.left_up {
        if let (Some(r), Ok(_)) = (u.plain.place.take(), &res) {
            drop(u);
            world.resource_mut::<Actions>().push(Action::Brush(r));
        }
    }
}

/// The hole of the block last looked at under the pointer, when nothing stands in front of it.
fn hole_under(world: &mut World, o: [f64; 3], d: [f64; 3]) -> Option<usize> {
    let rev = world.resource::<Editor>().revision;
    let h = world.resource::<BuildUi>().plain.holed.clone()?;
    if h.rev != rev {
        world.resource_mut::<BuildUi>().plain.holed = None;
        return None;
    }
    let n = h.face.n;
    let dn = n[0] * d[0] + n[1] * d[1] + n[2] * d[2];
    if dn.abs() < 1e-6 {
        return None;
    }
    // the front face seen from in front, the back one from behind
    let plane = if dn < 0.0 { h.wall.frame.front } else { h.wall.frame.back };
    let t = (plane - (n[0] * o[0] + n[1] * o[1] + n[2] * o[2])) / dn;
    if t <= 0.0 {
        return None;
    }
    let p = [o[0] + d[0] * t, o[1] + d[1] * t, o[2] + d[2] * t];
    let q = h.face.uv(p);
    let k = h.holes.iter().position(|hole| {
        let m = hole.len();
        (0..m).all(|i| {
            let (a, c) = (hole[i], hole[(i + 1) % m]);
            (c[0] - a[0]) * (q[1] - a[1]) - (c[1] - a[1]) * (q[0] - a[0]) > 0.0
        })
    })?;
    if let Some((id, tb)) = world.resource::<Brushes>().pick_any(o, d) {
        if tb < t - 1.0 && !h.wall.ids.contains(&id) {
            return None;
        }
    }
    Some(k)
}

fn hole_lines(h: &Holed, hole: &[V2], du: V2) -> Vec<(Vec3, Vec3)> {
    let n = h.face.n;
    let pts: Vec<[f64; 3]> = hole.iter().map(|q| h.face.at([q[0] + du[0], q[1] + du[1]])).collect();
    let back = h.wall.frame.back - h.wall.frame.front;
    let mut l = ring(&pts, [n[0] * 0.6, n[1] * 0.6, n[2] * 0.6]);
    l.extend(ring(&pts, [n[0] * (back - 0.6), n[1] * (back - 0.6), n[2] * (back - 0.6)]));
    l
}

fn hole_frame(world: &mut World, f: &Frame, k: usize) {
    let Some(h) = world.resource::<BuildUi>().plain.holed.clone() else { return };
    let key = format!("plain|hole|{}|{k}|{}", h.wall.ids.first().copied().unwrap_or(0), h.rev);
    if world.resource::<BuildUi>().ghost_key != key {
        world.resource_mut::<BuildUi>().ghost_key = key;
        clear_ghost(world);
        world.resource_mut::<GhostLines>().lines = hole_lines(&h, &h.holes[k], [0.0, 0.0]);
    }
    let mut u = world.resource_mut::<BuildUi>();
    u.hover_op = None;
    u.hover_roof = None;
    u.error = None;
    u.readout = None;
    u.plain.over = h.wall.ids.first().copied();
    u.plain.hole = Some(k);
    u.plain.why = None;
    u.hint = "{mouse:drag} — сдвинуть проём вдоль грани · Esc — выйти".into();
    if f.left_down {
        if let Some((_, ray)) = f.ray {
            let (o, d) = ray_src(&ray);
            if let Some(q) = on_face(&h, o, d) {
                let (lo, _) = h.face.bounds();
                let bottom = h.holes[k].iter().map(|q| q[1]).fold(f64::MAX, f64::min);
                u.plain.slide = Some(Slide { brush: h.wall.ids[0], idx: k, press: q, along_only: bottom - lo[1] < 0.5, delta: [0.0, 0.0] });
                u.plain.slid = None;
            }
        }
    }
}

/// Where the ray meets the plane of the block's front face, in its (u, v).
fn on_face(h: &Holed, o: [f64; 3], d: [f64; 3]) -> Option<V2> {
    let n = h.face.n;
    let dn = n[0] * d[0] + n[1] * d[1] + n[2] * d[2];
    if dn.abs() < 1e-6 {
        return None;
    }
    let plane = if dn < 0.0 { h.wall.frame.front } else { h.wall.frame.back };
    let t = (plane - (n[0] * o[0] + n[1] * o[1] + n[2] * o[2])) / dn;
    (t > 0.0).then(|| h.face.uv([o[0] + d[0] * t, o[1] + d[1] * t, o[2] + d[2] * t]))
}

fn slide_frame(world: &mut World, f: &Frame) {
    let (Some(s), Some(h)) = (world.resource::<BuildUi>().plain.slide.clone(), world.resource::<BuildUi>().plain.holed.clone()) else {
        world.resource_mut::<BuildUi>().plain.slide = None;
        return;
    };
    if world.resource::<ButtonInput<MouseButton>>().just_pressed(MouseButton::Right) {
        let mut u = world.resource_mut::<BuildUi>();
        u.plain.slide = None;
        u.ghost_key.clear();
        return;
    }
    let q = f.ray.and_then(|(_, ray)| {
        let (o, d) = ray_src(&ray);
        on_face(&h, o, d)
    });
    let mut delta = s.delta;
    if let Some(q) = q {
        delta = [snap_along(q[0] - s.press[0], f.grid, f.free), if s.along_only { 0.0 } else { snap_along(q[1] - s.press[1], f.grid, f.free) }];
    }
    if world.resource::<BuildUi>().plain.slid.as_ref().is_none_or(|x| x.0 != delta) {
        let mat = world.get_resource::<crate::ui::UiState>().map(|u| u.block_material.clone()).unwrap_or_else(|| crate::brushes::BOX_MATERIAL.to_string());
        let res = if delta == [0.0, 0.0] { Ok(()) } else { tunnel::plan_move(world.resource::<Brushes>(), world.resource::<Editor>(), &mat, s.brush, s.idx, delta[0], delta[1]).map(|_| ()) };
        let lines = hole_lines(&h, &h.holes[s.idx], delta);
        clear_ghost(world);
        if res.is_ok() {
            world.resource_mut::<GhostLines>().lines = lines;
        } else {
            world.resource_mut::<GhostLines>().bad = lines;
        }
        let mut u = world.resource_mut::<BuildUi>();
        u.ghost_key = format!("plain|slide|{delta:?}");
        u.plain.slid = Some((delta, res));
    }
    let res = world.resource::<BuildUi>().plain.slid.clone().map(|x| x.1).unwrap_or(Ok(()));
    let mut u = world.resource_mut::<BuildUi>();
    if let Some(x) = u.plain.slide.as_mut() {
        x.delta = delta;
    }
    u.readout = Some(format!("сдвиг {}{}", fmt_len(delta[0].abs()), if s.along_only { String::new() } else { format!(" · вверх {}", fmt_len(delta[1])) }));
    match &res {
        Ok(()) => {
            u.error = None;
            u.hint = "отпустите — проём встанет здесь · {mouse:right} — отмена".into();
        }
        Err(e) => {
            u.error = Some(e.clone());
            u.hint = format!("{e} · {{mouse:right}} — отмена");
        }
    }
    if f.left_up {
        u.plain.slide = None;
        u.ghost_key.clear();
        if res.is_ok() && delta != [0.0, 0.0] {
            drop(u);
            world.resource_mut::<Actions>().push(Action::Brush(BrushReq { op: "tunnel_move".into(), brush: Some(s.brush), side: Some(s.idx), delta: Some([delta[0], delta[1], 0.0]), ..Default::default() }));
        }
    }
}
