//! «Превратить в модель»: the selected blocks become one model of the project's own folder, standing where they
//! stood. The faces seen from outside go into it with their materials and texture layout, each block becomes one
//! convex piece of its collision, and studiomdl builds it in a folder of its own under the system's temporary
//! folder, so nothing is written into the game. The blocks can be kept beside the model as a VMF and put back
//! with «Вернуть блоки»; the map itself never holds them, so a build never sees them.

use std::collections::{BTreeMap, HashSet};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bevy::prelude::*;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::brush::{self, V3};
use crate::brushedit::Rigid;
use crate::doc::{Doc, Ent, SolidOwner};
use crate::editor::{Editor, Selection};
use crate::vfs::{Vfs, normalize};

/// Beside `models/` and `materials/` of the project folder: the blocks each model was made of. Not a game folder,
/// so neither the build nor «Онлайн» takes it.
pub const BLOCKS_DIR: &str = "model_blocks";

// studiomdl's own ceilings are higher (65536 vertices of a model), but a mesh past ~32k vertices splits into
// strips the older renderers refuse; a model of blocks that big is a mistake anyway.
const MAX_VERTS: usize = 32_000;
pub(crate) const MAX_TRIS: usize = 32_000;
/// Materials of one model (MAXSTUDIOSKINS).
pub(crate) const MAX_MATS: usize = 32;
/// Past this many convex pieces the collision is still built, but the person is told it is heavy.
pub(crate) const MANY_PIECES: usize = 40;
/// `$modelname` lands in the 64-byte name of studiohdr_t.
pub(crate) const MAX_MODELNAME: usize = 63;
const STUDIOMDL_TIMEOUT: Duration = Duration::from_secs(180);
/// A face lying this close to another block's side counts as on it, units.
const EPS: f64 = 0.05;

// ------------------------------------------------------------------------------------------ geometry

/// A side of a block as the model needs it: the polygon, the outward normal, the material and the texture
/// coordinates of each corner in texels.
#[derive(Clone, Debug)]
pub struct Face {
    pub verts: Vec<V3>,
    pub normal: V3,
    pub mat: String,
    pub uv: Vec<[f64; 2]>,
}

/// One block: its sides and the planes that bound it (inside is n·x <= d).
#[derive(Clone, Debug)]
pub struct Block {
    pub faces: Vec<Face>,
    pub planes: Vec<(V3, f64)>,
}

fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

pub fn block_of(text: &str) -> Option<Block> {
    let solid = crate::brushedit::parse(text)?;
    let (faces, planes) = brush::solid_faces(&solid);
    let faces = faces
        .into_iter()
        .map(|f| {
            let side = &solid.sides[f.side_index];
            let uv = f.verts.iter().map(|p| brush::texel_uv(side, *p)).collect();
            Face { verts: f.verts, normal: f.normal, mat: side.material.clone(), uv }
        })
        .collect::<Vec<_>>();
    let planes = planes.into_iter().flatten().map(|p| (p.n, p.d)).collect();
    (!faces.is_empty()).then_some(Block { faces, planes })
}

/// nodraw, clip, skip, hint, sky and the like: never drawn, so never in the model.
pub fn is_tool(m: &str) -> bool {
    let l = m.trim().to_ascii_lowercase().replace('\\', "/");
    l.starts_with("tools/")
}

/// The face lies inside `o` or flat against one of its sides, facing into it: nobody sees it. A face on the same
/// side facing the same way is a copy of `o`'s own, not hidden by it, or two equal blocks would lose both.
fn covered(o: &Block, f: &Face) -> bool {
    if o.planes.iter().any(|(n, d)| dot(*n, f.normal) > 0.999 && (dot(*n, f.verts[0]) - d).abs() < EPS) {
        return false;
    }
    f.verts.iter().all(|p| o.planes.iter().all(|(n, d)| dot(*n, *p) - d <= EPS))
}

/// The faces that go into the model, as (block, face): not a tool material, not covered by another block.
pub fn visible(blocks: &[Block]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    for (i, b) in blocks.iter().enumerate() {
        for (k, f) in b.faces.iter().enumerate() {
            if is_tool(&f.mat) {
                continue;
            }
            if blocks.iter().enumerate().any(|(j, o)| j != i && covered(o, f)) {
                continue;
            }
            out.push((i, k));
        }
    }
    out
}

/// Bottom middle of what the blocks fill, on whole units: the model's own origin.
pub fn anchor(blocks: &[Block]) -> V3 {
    let mut lo = [f64::MAX; 3];
    let mut hi = [f64::MIN; 3];
    for p in blocks.iter().flat_map(|b| b.faces.iter()).flat_map(|f| f.verts.iter()) {
        for k in 0..3 {
            lo[k] = lo[k].min(p[k]);
            hi[k] = hi[k].max(p[k]);
        }
    }
    if lo[0] > hi[0] {
        return [0.0; 3];
    }
    [((lo[0] + hi[0]) / 2.0).round(), ((lo[1] + hi[1]) / 2.0).round(), lo[2].round()]
}

#[derive(Clone, Debug, PartialEq)]
pub struct Tri {
    pub mat: usize,
    pub p: [V3; 3],
    pub n: V3,
    /// Texture coordinates with v going down the picture, as the map has them.
    pub uv: [[f64; 2]; 3],
}

#[derive(Clone, Debug, Default)]
pub struct Mesh {
    /// Materials as the map names them, in order of first use.
    pub mats: Vec<String>,
    /// Area each material covers, square units: the main one gives the model its surface.
    pub area: Vec<f64>,
    pub tris: Vec<Tri>,
    /// Corners of the polygons: what studiomdl ends up with as vertices.
    pub verts: usize,
}

/// The visible faces as triangles about `anchor`. Texture coordinates are divided by the texture's size and moved
/// by whole repeats toward 0 on each face: the same picture, smaller numbers.
pub fn mesh(blocks: &[Block], keep: &[(usize, usize)], anchor: V3, size: impl Fn(&str) -> (u32, u32)) -> Mesh {
    let mut m = Mesh::default();
    let mut index: BTreeMap<String, usize> = BTreeMap::new();
    for &(i, k) in keep {
        let f = &blocks[i].faces[k];
        let key = normalize(&f.mat);
        let mi = *index.entry(key).or_insert_with(|| {
            m.mats.push(f.mat.clone());
            m.area.push(0.0);
            m.mats.len() - 1
        });
        let (w, h) = size(&f.mat);
        let (w, h) = (w.max(1) as f64, h.max(1) as f64);
        let uv: Vec<[f64; 2]> = f.uv.iter().map(|t| [t[0] / w, t[1] / h]).collect();
        let du = uv.iter().map(|t| t[0]).fold(f64::MAX, f64::min).floor();
        let dv = uv.iter().map(|t| t[1]).fold(f64::MAX, f64::min).floor();
        let uv: Vec<[f64; 2]> = uv.iter().map(|t| [t[0] - du, t[1] - dv]).collect();
        let p: Vec<V3> = f.verts.iter().map(|v| sub(*v, anchor)).collect();
        m.verts += p.len();
        for j in 1..p.len() - 1 {
            let (a, b, c) = (0, j, j + 1);
            let cr = cross(sub(p[b], p[a]), sub(p[c], p[a]));
            m.area[mi] += dot(cr, cr).sqrt() / 2.0;
            // counter-clockwise about the outward normal, as studiomdl takes a front face
            let t = if dot(cr, f.normal) >= 0.0 { [a, b, c] } else { [a, c, b] };
            m.tris.push(Tri { mat: mi, p: t.map(|x| p[x]), n: f.normal, uv: t.map(|x| uv[x]) });
        }
    }
    m
}

/// One convex piece of the collision: a block's every side, tool ones too, as triangles about `anchor`.
pub fn hull(b: &Block, anchor: V3) -> Vec<[V3; 3]> {
    let mut out = Vec::new();
    for f in &b.faces {
        let p: Vec<V3> = f.verts.iter().map(|v| sub(*v, anchor)).collect();
        for j in 1..p.len() - 1 {
            let cr = cross(sub(p[j], p[0]), sub(p[j + 1], p[0]));
            out.push(if dot(cr, f.normal) >= 0.0 { [p[0], p[j], p[j + 1]] } else { [p[0], p[j + 1], p[j]] });
        }
    }
    out
}

// ------------------------------------------------------------------------------------------ SMD and QC

fn num(v: f64) -> String {
    let s = format!("{v:.6}");
    if s == "-0.000000" { "0.000000".into() } else { s }
}

/// A point of the map as the SMD of a `$staticprop` must give it: studiomdl turns a static prop a quarter about
/// the vertical, so (x, y) goes in as (y, -x) and the model comes out with the map's own axes.
pub(crate) fn smd_vert(p: V3, n: V3, uv: [f64; 2]) -> String {
    // SMD's v goes up the picture
    format!("0 {} {} {} {} {} {} {} {}\n", num(p[1]), num(-p[0]), num(p[2]), num(n[1]), num(-n[0]), num(n[2]), num(uv[0]), num(1.0 - uv[1]))
}

pub(crate) fn smd_head() -> String {
    "version 1\nnodes\n0 \"root\" -1\nend\nskeleton\ntime 0\n0 0 0 0 0 0 0\nend\ntriangles\n".to_string()
}

/// The names the model gives its materials: short, plain and different from each other.
pub fn smd_names(mats: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for m in mats {
        let base: String = normalize(m).chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
        let base = base.trim_matches('_');
        // the end of the path tells materials apart best
        let base: String = if base.len() > 40 { base[base.len() - 40..].trim_start_matches('_').to_string() } else { base.to_string() };
        let base = if base.is_empty() { "mat".to_string() } else { base };
        let name = (1..).map(|k| if k == 1 { base.clone() } else { format!("{base}_{k}") }).find(|n| !out.contains(n)).unwrap();
        out.push(name);
    }
    out
}

pub fn reference_smd(m: &Mesh, names: &[String]) -> String {
    let mut s = smd_head();
    for t in &m.tris {
        s.push_str(&names[t.mat]);
        s.push('\n');
        for k in 0..3 {
            s.push_str(&smd_vert(t.p[k], t.n, t.uv[k]));
        }
    }
    s.push_str("end\n");
    s
}

/// The collision pieces. studiomdl's `$concave` splits the mesh into pieces by vertices welded on position,
/// normal and texture point: a corner of a piece gets one normal (away from the piece's middle) and one texture
/// point whichever side it is on, so the sides hold together, and a texture point of each piece's own keeps
/// touching blocks apart.
pub fn physics_smd(hulls: &[Vec<[V3; 3]>], name: &str) -> String {
    let mut s = smd_head();
    let cols = (hulls.len() as f64).sqrt().ceil().max(1.0) as usize;
    let rows = hulls.len().div_ceil(cols).max(1);
    for (i, h) in hulls.iter().enumerate() {
        let uv = [((i % cols) as f64 + 0.5) / cols as f64, 1.0 - ((i / cols) as f64 + 0.5) / rows as f64];
        let k = (h.len() * 3).max(1) as f64;
        let mid = h.iter().flatten().fold([0.0; 3], |a, p| [a[0] + p[0] / k, a[1] + p[1] / k, a[2] + p[2] / k]);
        for p in h {
            s.push_str(name);
            s.push('\n');
            for q in p {
                let d = sub(*q, mid);
                let l = dot(d, d).sqrt().max(1e-9);
                s.push_str(&smd_vert(*q, [d[0] / l, d[1] / l, d[2] / l], uv));
            }
        }
    }
    s.push_str("end\n");
    s
}

/// A word of QC or KeyValues text stays one quoted word: quotes and line breaks would end it and start a command
/// of their own.
pub(crate) fn plain_word(s: &str) -> bool {
    !s.chars().any(|c| c == '"' || c.is_control())
}

/// A surface for `$surfaceprop`: one name of the surfaces list (latin letters, digits, `_`).
pub fn surface_name(s: &str) -> Result<String, String> {
    let t = s.trim();
    if t.is_empty() || t.len() > 64 || !t.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err(format!("surface `{}`: one name of the surfaces list, such as concrete, wood, metal, dirt, glass", s.chars().take(40).collect::<String>()));
    }
    Ok(t.to_ascii_lowercase())
}

pub fn qc(modelname: &str, cdmaterials: &str, surfaceprop: &str, pieces: Option<usize>) -> String {
    let surfaceprop = surface_name(surfaceprop).unwrap_or_else(|_| "default".into());
    let surfaceprop = surfaceprop.as_str();
    let clean = |s: &str| s.chars().filter(|c| *c != '"' && !c.is_control()).collect::<String>();
    let (modelname, cdmaterials) = (clean(modelname), clean(cdmaterials));
    let mut s = format!("$modelname \"{modelname}\"\n$staticprop\n$scale 1\n$body \"body\" \"ref.smd\"\n$surfaceprop \"{surfaceprop}\"\n$cdmaterials \"{cdmaterials}\"\n$sequence \"idle\" \"ref.smd\" fps 1\n");
    if let Some(n) = pieces {
        s.push_str(&format!("$collisionmodel \"phys.smd\"\n{{\n\t$concave\n\t$maxconvexpieces {}\n}}\n", n.max(1)));
    }
    s
}

// ------------------------------------------------------------------------------------------ materials

/// A material's top-level keys (lower case) and the `>=DX120` fallback it names, `include` of a patch applied.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Vmt {
    pub shader: String,
    pub keys: Vec<(String, String)>,
    pub dx12: Option<String>,
}

impl Vmt {
    pub fn get(&self, k: &str) -> Option<&str> {
        self.keys.iter().rev().find(|(x, _)| x == k).map(|(_, v)| v.as_str())
    }

    fn set(&mut self, k: &str, v: &str) {
        self.keys.retain(|(x, _)| x != k);
        self.keys.push((k.to_string(), v.to_string()));
    }
}

fn is_dx12_block(k: &str) -> bool {
    let k = k.trim().to_ascii_lowercase();
    k.starts_with(">=dx12") || k == ">dx110" || k == ">dx11"
}

/// The text of a .vmt read flat; `include` names another material's text, read by `read`.
pub fn read_vmt(text: &str, read: &dyn Fn(&str) -> Option<String>, depth: u32) -> Option<Vmt> {
    let nodes = crate::kv::parse(text);
    let root = nodes.iter().find(|n| matches!(n.value, crate::kv::Value::Block(_)))?;
    if root.key.eq_ignore_ascii_case("patch") && depth < 4 {
        let inc = root.get("include")?;
        let inc = normalize(inc).trim_start_matches("materials/").trim_end_matches(".vmt").to_string();
        let mut v = read_vmt(&read(&inc)?, read, depth + 1)?;
        for b in ["replace", "insert"] {
            if let Some(blk) = root.block(b) {
                for c in blk.children() {
                    if let Some(s) = c.str() {
                        v.set(&c.key.to_ascii_lowercase(), s);
                    }
                }
            }
        }
        return Some(v);
    }
    let mut v = Vmt { shader: root.key.clone(), ..Default::default() };
    for c in root.children() {
        match c.str() {
            Some(s) => v.set(&c.key.to_ascii_lowercase(), s),
            None if is_dx12_block(&c.key) => {
                if let Some(f) = c.get("$fallbackmaterial").filter(|f| !f.trim().is_empty()) {
                    v.dx12 = Some(normalize(f).trim_start_matches("materials/").trim_end_matches(".vmt").to_string());
                }
            }
            None => {}
        }
    }
    Some(v)
}

/// Keys a model material keeps of a block's: its picture, bumps, shine, cut-outs and look.
const MODEL_KEYS: &[&str] = &[
    "$basetexture", "$basetexturetransform", "$bumpmap", "$bumptransform", "$normalmapalphaenvmapmask", "$basealphaenvmapmask",
    "$envmap", "$envmaptint", "$envmapmask", "$envmapcontrast", "$envmapsaturation", "$surfaceprop", "$alphatest",
    "$alphatestreference", "$translucent", "$additive", "$nocull", "$color", "$color2", "$detail", "$detailscale",
    "$detailblendmode", "$detailblendfactor", "$detailtint", "$selfillum", "$selfillummask",
];

/// Keys of the mod's `PBR_Brush` that `PBR_Model` reads the same way; the second layer of a blend has no place
/// on a model.
const PBR_KEYS: &[&str] = &[
    "$basetexture", "$bumpmap", "$normaltexture", "$mraotexture", "$envmap", "$envmaptint", "$surfaceprop", "$parallax",
    "$parallaxdepth", "$parallaxcenter", "$alphatest", "$alphatestreference", "$nocull", "$color2",
];

fn vmt_text(shader: &str, keys: &[(String, String)], dx12: Option<&str>) -> String {
    let mut s = format!("\"{shader}\"\r\n{{\r\n");
    for (k, v) in keys.iter().filter(|(k, v)| plain_word(k) && plain_word(v)) {
        s.push_str(&format!("\t\"{k}\" \"{v}\"\r\n"));
    }
    if let Some(f) = dx12.filter(|f| plain_word(f)) {
        s.push_str(&format!("\t\">=DX120\"\r\n\t{{\r\n\t\t\"$fallbackmaterial\" \"{f}\"\r\n\t}}\r\n"));
    }
    s.push_str("}\r\n");
    s
}

/// The model's own material for block material `name` (read as `src`, none when the game has no such file): the
/// same pictures through VertexLitGeneric, which a model needs; `dx12` names the model's PBR companion.
pub fn model_vmt(name: &str, src: Option<&Vmt>, dx12: Option<&str>) -> String {
    let unlit = src.is_some_and(|v| v.shader.eq_ignore_ascii_case("unlitgeneric"));
    let mut keys: Vec<(String, String)> = Vec::new();
    if let Some(v) = src {
        // a self-shadowed bump is not a normal map: VertexLitGeneric would light it wrong
        let ssbump = v.get("$ssbump").is_some_and(|s| s.trim() != "0");
        for k in MODEL_KEYS {
            if ssbump && matches!(*k, "$bumpmap" | "$bumptransform" | "$normalmapalphaenvmapmask") {
                continue;
            }
            if let Some(val) = v.get(k) {
                keys.push((k.to_string(), val.to_string()));
            }
        }
    }
    if !keys.iter().any(|(k, _)| k == "$basetexture") {
        keys.insert(0, ("$basetexture".into(), normalize(name)));
    }
    vmt_text(if unlit { "UnlitGeneric" } else { "VertexLitGeneric" }, &keys, dx12)
}

/// `PBR_Model` from a block's `PBR_Brush` companion; none for any other shader.
pub fn model_pbr_vmt(src: &Vmt) -> Option<String> {
    if !src.shader.eq_ignore_ascii_case("pbr_brush") {
        return None;
    }
    let keys: Vec<(String, String)> = PBR_KEYS.iter().filter_map(|k| src.get(k).map(|v| (k.to_string(), v.to_string()))).collect();
    keys.iter().any(|(k, _)| k == "$basetexture").then(|| vmt_text("PBR_Model", &keys, None))
}

// ------------------------------------------------------------------------------------------ what is chosen

/// Words for a brush entity that is not a plain block, for the refusal.
fn kind_words(class: &str) -> String {
    let w = crate::brushes::plain_kind(class).0;
    if w == class { format!("«{class}»") } else { format!("«{w}»") }
}

/// The selected blocks as they are, or what has to be taken out of the selection first.
pub fn chosen(world: &World) -> Result<Vec<(u64, String, SolidOwner)>, String> {
    let ed = world.get_resource::<Editor>().ok_or("Карта не открыта")?;
    let ids: Vec<u64> = world.resource::<crate::brushes::BrushSel>().ids.iter().copied().collect();
    if ids.is_empty() {
        return Err("Выберите блоки, которые станут моделью".into());
    }
    let mut out = Vec::new();
    for id in ids {
        let (Some(t), Some(o)) = (ed.doc.solid(id), ed.doc.solid_owner(id)) else { continue };
        if crate::brushedit::has_disp(t) {
            return Err("Среди выбранного есть земля с рельефом — её в модель не превратить. Уберите её из выбора".into());
        }
        if o.entity().is_some() {
            let class = ed.doc.owner_kv(o).and_then(|kv| kv.into_iter().find(|(k, _)| k.eq_ignore_ascii_case("classname")).map(|(_, v)| v)).unwrap_or_default();
            if !class.eq_ignore_ascii_case("func_detail") {
                return Err(format!("Среди выбранного есть {} — в модель превращаются только обычные блоки и детали. Уберите это из выбора", kind_words(&class.to_ascii_lowercase())));
            }
        }
        if !crate::brushedit::side_values(t, "material").iter().any(|m| !is_tool(m)) {
            return Err("Среди выбранного есть служебный блок (невидимая стенка, зона или подсказка) — уберите его из выбора".into());
        }
        if crate::wallpaint::painted_sides(world, t) > 0 {
            return Err("На выбранном блоке есть краска поверх стороны — в модель она не попадёт. Уберите краску («Убрать краску» в карточке блока) или уберите этот блок из выбора".into());
        }
        out.push((id, t.to_string(), o.clone()));
    }
    if out.is_empty() {
        return Err("Выберите блоки, которые станут моделью".into());
    }
    Ok(out)
}

/// A material that is water: a model cannot be water.
fn is_water(v: &Vmt) -> bool {
    v.shader.eq_ignore_ascii_case("water")
}

// ------------------------------------------------------------------------------------------ requests

#[derive(Deserialize, Debug, Clone)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum ToModelReq {
    /// What the selection would give, or why it cannot.
    Check,
    /// Builds the model of the selected blocks and puts it in their place.
    Make {
        #[serde(default)]
        name: Option<String>,
        /// `false`: the model has no collision.
        #[serde(default)]
        solid: Option<bool>,
        /// Keep the blocks beside the model for «Вернуть блоки».
        #[serde(default)]
        keep: Option<bool>,
    },
    /// Where the build is and what studiomdl said.
    Status,
    /// The blocks a model was made of, back in its place; `id` the prop, else the one selected.
    Back {
        #[serde(default)]
        id: Option<u64>,
    },
}

/// The brush card and the command search ask for the window here: they have no hold of its state.
pub static ASK: AtomicBool = AtomicBool::new(false);

pub fn ask() {
    ASK.store(true, Ordering::Relaxed);
}

pub fn asked() -> bool {
    ASK.swap(false, Ordering::Relaxed)
}

pub fn action(world: &mut World, r: ToModelReq) -> crate::actions::ActionResult {
    match r {
        ToModelReq::Check => Ok(match prepare(world, None) {
            Ok(p) => json!({"ok": true, "blocks": p.solids.len(), "triangles": p.tris, "materials": p.mats, "pieces": p.pieces, "name": p.name}),
            Err(e) => json!({"ok": false, "why": e}),
        }),
        ToModelReq::Make { name, solid, keep } => make(world, name, solid.unwrap_or(true), keep.unwrap_or(true)),
        ToModelReq::Status => Ok(status()),
        ToModelReq::Back { id } => back(world, id),
    }
}

// ------------------------------------------------------------------------------------------ the build

/// What is written before studiomdl runs: the game-relative path and the text.
struct Prepared {
    solids: Vec<(u64, String, SolidOwner)>,
    anchor: V3,
    tris: usize,
    mats: usize,
    pieces: usize,
    /// File stem in the project folder.
    name: String,
    pack: String,
    root: PathBuf,
    files: Vec<(String, String)>,
    reference: String,
    physics: Option<String>,
    qc: String,
    notes: Vec<String>,
}

pub(crate) fn model_rel(pack: &str, name: &str) -> String {
    format!("models/{pack}/{name}.mdl")
}

/// The VMF of the blocks a model of the project folder was made of.
pub fn blocks_file(root: &Path, model: &str) -> Option<PathBuf> {
    let m = normalize(model);
    let rest = m.strip_prefix("models/")?.strip_suffix(".mdl")?;
    crate::vfs::safe_rel(&m).then(|| root.join(BLOCKS_DIR).join(format!("{rest}.vmf")))
}

/// Files studiomdl makes beside the .mdl.
pub(crate) const MODEL_PARTS: [&str; 6] = ["mdl", "vvd", "dx90.vtx", "dx80.vtx", "sw.vtx", "phy"];

/// Whether anything of model `name` is already in the project folder: its files, its materials' folder or the
/// blocks kept for it. A name of a Windows device (`con`, `com1`) counts as taken: it cannot be a file.
pub(crate) fn taken_in_root(root: &Path, pack: &str, name: &str) -> bool {
    let rel = model_rel(pack, name);
    let stem = format!("models/{pack}/{name}");
    !crate::vfs::safe_rel(&rel)
        || MODEL_PARTS.iter().any(|p| root.join(format!("{stem}.{p}")).exists())
        || root.join("materials").join(&stem).exists()
        || blocks_file(root, &rel).is_some_and(|p| p.exists())
}

pub(crate) fn free_name(root: &Path, pack: &str, base: &str) -> String {
    free_name_with(base, &|n| taken_in_root(root, pack, n))
}

pub(crate) fn free_name_with(base: &str, taken: &dyn Fn(&str) -> bool) -> String {
    (1..100_000)
        .map(|k| if k == 1 && !base.ends_with(|c: char| c.is_ascii_digit()) { base.to_string() } else { format!("{base}_{k}") })
        .find(|n| !taken(n))
        .unwrap_or_else(|| format!("{base}_{}", std::process::id()))
}

fn prepare(world: &World, name: Option<&str>) -> Result<Prepared, String> {
    let solids = chosen(world)?;
    let lib = world.get_resource::<crate::assets::Lib>().ok_or("Содержимое игры ещё не прочитано")?;
    let vfs: Arc<Vfs> = lib.vfs.clone();
    let root = vfs.project_root().ok_or("У карты нет папки своих ресурсов: сохраните карту и попробуйте снова")?;
    let map = world.resource::<Editor>().doc.path.clone();
    let l = world.get_resource::<crate::app::project::ProjectState>().and_then(|p| p.get()).ok_or("Карта не открыта")?;
    let pack = crate::content::own_name(&l, &map);
    let blocks: Vec<Block> = solids.iter().filter_map(|(_, t, _)| block_of(t)).collect();
    if blocks.len() != solids.len() {
        return Err("Один из выбранных блоков не читается — поправьте его или уберите из выбора".into());
    }
    let keep = visible(&blocks);
    if keep.is_empty() {
        return Err("У выбранных блоков не видно ни одной грани — в модели нечего показать".into());
    }
    let anchor = anchor(&blocks);
    let m = mesh(&blocks, &keep, anchor, |mat| crate::brushes::tex_size(world, mat));
    if m.tris.len() > MAX_TRIS || m.verts > MAX_VERTS {
        return Err(format!("Слишком много для одной модели: {} треугольников и {} точек при пределе {MAX_TRIS}. Выберите меньше блоков", m.tris.len(), m.verts));
    }
    if m.mats.len() > MAX_MATS {
        return Err(format!("Слишком много разных материалов: {} при пределе {MAX_MATS}. Выберите меньше блоков", m.mats.len()));
    }
    let read = |mat: &str| vfs.read(&format!("materials/{mat}.vmt")).map(|b| String::from_utf8_lossy(&b).into_owned());
    let vmts: Vec<Option<Vmt>> = m.mats.iter().map(|mat| read(&normalize(mat)).and_then(|t| read_vmt(&t, &read, 0))).collect();
    if let Some(i) = vmts.iter().position(|v| v.as_ref().is_some_and(is_water)) {
        return Err(format!("Среди выбранного есть вода ({}) — её в модель не превратить. Уберите её из выбора", m.mats[i]));
    }
    let typed = name.map(str::trim).filter(|n| !n.is_empty());
    let base = match typed {
        Some(n) => crate::content::import::slug(n),
        None => format!("{}_model", crate::content::import::slug(&map.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default())),
    };
    let room = MAX_MODELNAME.saturating_sub(pack.len() + "/.mdl".len() + 4);
    if room < 4 {
        return Err("Слишком длинное имя проекта для имени модели".into());
    }
    let base: String = base.chars().take(room).collect::<String>().trim_end_matches('_').to_string();
    let name = free_name(&root, &pack, &base);
    let names = smd_names(&m.mats);
    let cd = format!("models/{pack}/{name}/");
    let mut files: Vec<(String, String)> = Vec::new();
    for (i, mat) in m.mats.iter().enumerate() {
        let src = vmts[i].as_ref();
        let pbr = src.and_then(|v| v.dx12.as_ref()).and_then(|f| read(f)).and_then(|t| read_vmt(&t, &read, 0)).and_then(|v| model_pbr_vmt(&v));
        let pbr_name = pbr.as_ref().map(|_| format!("{cd}{}_pbr", names[i]));
        files.push((format!("materials/{cd}{}.vmt", names[i]), model_vmt(mat, src, pbr_name.as_deref())));
        if let Some(t) = pbr {
            files.push((format!("materials/{cd}{}_pbr.vmt", names[i]), t));
        }
    }
    // the material covering the most gives the model its sound and dust when hit
    let main = (0..m.mats.len()).max_by(|a, b| m.area[*a].total_cmp(&m.area[*b])).unwrap_or(0);
    let surface = vmts.get(main).and_then(|v| v.as_ref()).and_then(|v| v.get("$surfaceprop")).map(str::to_string).unwrap_or_else(|| "default".into());
    let hulls: Vec<Vec<[V3; 3]>> = blocks.iter().map(|b| hull(b, anchor)).collect();
    let mut notes = Vec::new();
    if hulls.len() > MANY_PIECES {
        notes.push(format!("Столкновение из {} кусков — модель тяжелее для игры. Если в неё не упираются, выберите «без столкновения»", hulls.len()));
    }
    let reference = reference_smd(&m, &names);
    let physics = physics_smd(&hulls, &names[main]);
    let qc = qc(&format!("{pack}/{name}.mdl"), &cd, &surface, Some(hulls.len()));
    Ok(Prepared { tris: m.tris.len(), mats: m.mats.len(), pieces: hulls.len(), solids, anchor, name, pack, root, files, reference, physics: Some(physics), qc, notes })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Running,
    Done,
    Failed,
}

/// The model being built, for the window and the control port.
pub struct Job {
    pub title: String,
    pub phase: Phase,
    pub lines: Vec<String>,
    pub text: String,
    pub started: Instant,
    pub secs: f32,
    applied: bool,
    plan: Option<Plan>,
    result: Option<Result<(), String>>,
}

/// What the map change needs once the files are in place.
struct Plan {
    epoch: u64,
    solids: Vec<(u64, String, SolidOwner)>,
    anchor: V3,
    solid: bool,
    keep: bool,
    rel: String,
    root: PathBuf,
    title: String,
    notes: Vec<String>,
}

static JOB: Mutex<Option<Job>> = Mutex::new(None);

pub fn job<R>(f: impl FnOnce(Option<&mut Job>) -> R) -> R {
    let mut g = JOB.lock().unwrap_or_else(|e| e.into_inner());
    f(g.as_mut())
}

/// The window was closed: a finished build is forgotten.
pub fn dismiss() {
    let mut g = JOB.lock().unwrap_or_else(|e| e.into_inner());
    if g.as_ref().is_some_and(|j| j.phase != Phase::Running) {
        *g = None;
    }
}

fn status() -> Value {
    job(|j| match j {
        None => json!({"phase": "none"}),
        Some(j) => json!({"phase": j.phase, "title": j.title, "text": j.text, "lines": j.lines, "applied": j.applied, "secs": j.secs}),
    })
}

fn make(world: &mut World, name: Option<String>, solid: bool, keep: bool) -> crate::actions::ActionResult {
    if job(|j| j.is_some_and(|j| j.phase == Phase::Running)) {
        return Err("Модель уже собирается — дождитесь конца".into());
    }
    let l = world.get_resource::<crate::app::project::ProjectState>().and_then(|p| p.get()).ok_or("Карта не открыта")?;
    let Some(exe) = crate::plainbuild::tool_path(&l, "studiomdl") else {
        return Err(NO_STUDIOMDL.into());
    };
    let mut p = prepare(world, name.as_deref())?;
    if !solid {
        p.physics = None;
        p.qc = qc(&format!("{}/{}.mdl", p.pack, p.name), &format!("models/{}/{}/", p.pack, p.name), qc_surface(&p.qc), None);
    }
    let rel = model_rel(&p.pack, &p.name);
    let title = name.map(|n| n.trim().to_string()).filter(|n| !n.is_empty()).unwrap_or_else(|| format!("Из блоков: {}", p.name));
    let game = l.game_dir();
    let plan = Plan { epoch: world.resource::<Editor>().doc.epoch, solids: p.solids.clone(), anchor: p.anchor, solid, keep, rel: rel.clone(), root: p.root.clone(), title: title.clone(), notes: p.notes.clone() };
    let reply = json!({"model": rel, "blocks": p.solids.len(), "triangles": p.tris, "materials": p.mats, "pieces": if solid { p.pieces } else { 0 }, "studiomdl": exe.display().to_string()});
    *JOB.lock().unwrap_or_else(|e| e.into_inner()) = Some(Job { title, phase: Phase::Running, lines: Vec::new(), text: "Собирается модель…".into(), started: Instant::now(), secs: 0.0, applied: false, plan: Some(plan), result: None });
    crate::wlog!("модель из блоков: {rel}, {} блоков, studiomdl {}", p.solids.len(), exe.display());
    std::thread::spawn(move || {
        let r = run(&exe, &p, game.as_deref());
        if let Err(e) = &r {
            crate::wlog!("модель из блоков {rel} не собрана: {e}");
        }
        job(|j| {
            if let Some(j) = j {
                j.result = Some(r);
            }
        });
    });
    Ok(reply)
}

pub(crate) fn qc_surface(qc: &str) -> &str {
    qc.lines().find_map(|l| l.strip_prefix("$surfaceprop \"")).and_then(|s| s.strip_suffix('"')).unwrap_or("default")
}

pub const NO_STUDIOMDL: &str = "Не найдена программа, которая собирает модели (studiomdl.exe). Она идёт вместе с Garry's Mod, в папке игры bin: проверьте, что папка игры указана в настройках проекта";

fn push_line(s: String) {
    job(|j| {
        if let Some(j) = j {
            if j.lines.len() < 4000 {
                j.lines.push(s);
            }
        }
    });
}

/// A short folder of ours whose path is plain ASCII: the 32-bit studiomdl reads nothing else.
fn work_dir() -> Result<crate::gameview::Owned, String> {
    const MARK: &str = ".rh_tomodel";
    let mut roots = vec![std::env::temp_dir()];
    for k in ["ProgramData", "PUBLIC"] {
        if let Some(d) = std::env::var_os(k) {
            roots.push(PathBuf::from(d));
        }
    }
    for r in roots.into_iter().map(|d| d.join("rh_tomodel")).filter(|d| crate::mapname::compiler_safe(d)) {
        if std::fs::create_dir_all(&r).is_err() || !crate::gameview::plain_dir(&r) {
            continue;
        }
        crate::gameview::sweep_named(&r, MARK, |n| n.starts_with('m') && n[1..].split('-').all(|x| x.parse::<u64>().is_ok()));
        for k in 0..50 {
            match crate::gameview::Owned::create(&r, &format!("m{}-{k}", std::process::id()), MARK) {
                Ok(o) => return Ok(o),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(_) => break,
            }
        }
    }
    Err("не удалось создать рабочую папку для сборки модели".into())
}

fn write(p: &Path, text: &str) -> Result<(), String> {
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    std::fs::write(p, text).map_err(|e| format!("{}: {e}", p.display()))
}

/// What studiomdl is given: files of the game folder of its own (materials), copied into the project with the
/// model; the sources beside `model.qc`; and where the model lands.
pub struct Sources {
    pub files: Vec<(String, Vec<u8>)>,
    pub smds: Vec<(String, String)>,
    pub qc: String,
    /// `models/<pack>/<name>`, no extension.
    pub stem: String,
    pub phy: bool,
    pub root: PathBuf,
    /// The files may take the place of a model of the same name; else a file already there stops the copy.
    pub replace: bool,
}

fn run(exe: &Path, p: &Prepared, game: Option<&Path>) -> Result<(), String> {
    let mut smds = vec![("ref.smd".to_string(), p.reference.clone())];
    if let Some(ph) = &p.physics {
        smds.push(("phys.smd".to_string(), ph.clone()));
    }
    let s = Sources {
        files: p.files.iter().map(|(r, t)| (r.clone(), t.as_bytes().to_vec())).collect(),
        smds,
        qc: p.qc.clone(),
        stem: format!("models/{}/{}", p.pack, p.name),
        phy: p.physics.is_some(),
        root: p.root.clone(),
        replace: false,
    };
    studiomdl(exe, &s, game, &push_line).map(|_| ())
}

fn write_bytes(p: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    std::fs::write(p, bytes).map_err(|e| format!("{}: {e}", p.display()))
}

/// Writes the sources into a folder of ours, runs studiomdl on it and copies what it made into the project folder.
/// Every line studiomdl prints goes to `line` as well; they come back on success.
pub fn studiomdl(exe: &Path, p: &Sources, game: Option<&Path>, line: &(dyn Fn(String) + Sync)) -> Result<Vec<String>, String> {
    let dir = work_dir()?;
    if let Some(g) = game {
        if crate::content::same_path(dir.path(), g) || dir.path().starts_with(g) {
            return Err("рабочая папка оказалась внутри папки игры".into());
        }
    }
    let g = dir.path().join("g");
    let s = dir.path().join("s");
    // a game of its own with no other search path: studiomdl writes only here
    write(&g.join("gameinfo.txt"), "\"GameInfo\"\n{\n\tgame\t\"RustyHammerModel\"\n\tFileSystem\n\t{\n\t\tSteamAppId\t4000\n\t\tSearchPaths\n\t\t{\n\t\t\tGame\t|gameinfo_path|.\n\t\t}\n\t}\n}\n")?;
    for (rel, bytes) in &p.files {
        write_bytes(&g.join(rel), bytes)?;
    }
    for (name, text) in &p.smds {
        write(&s.join(name), text)?;
    }
    let qc_path = s.join("model.qc");
    write(&qc_path, &p.qc)?;
    let mut cmd = std::process::Command::new(exe);
    cmd.arg("-game").arg(&g).arg("-nop4").arg(&qc_path).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
    if let Some(d) = exe.parent() {
        cmd.current_dir(d);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // no window, below normal priority
        cmd.creation_flags(0x0800_0000 | 0x0000_4000);
    }
    let mut child = cmd.spawn().map_err(|e| format!("studiomdl не запустился: {e}"))?;
    let lines: Mutex<Vec<String>> = Mutex::new(Vec::new());
    let pipes: Vec<Box<dyn Read + Send>> = [child.stdout.take().map(|o| Box::new(o) as Box<dyn Read + Send>), child.stderr.take().map(|e| Box::new(e) as Box<dyn Read + Send>)].into_iter().flatten().collect();
    let code = std::thread::scope(|sc| {
        for r in pipes {
            let lines = &lines;
            sc.spawn(move || {
                for raw in BufReader::new(r).split(b'\n').map_while(Result::ok) {
                    let l = String::from_utf8_lossy(&raw).trim_end().to_string();
                    if !l.trim().is_empty() {
                        if let Ok(mut v) = lines.lock() {
                            if v.len() < 4000 {
                                v.push(l.clone());
                            }
                        }
                        line(l);
                    }
                }
            });
        }
        let t0 = Instant::now();
        loop {
            match child.try_wait() {
                Ok(Some(st)) => break Ok(st.code().unwrap_or(-1)),
                Ok(None) if t0.elapsed() > STUDIOMDL_TIMEOUT => {
                    let _ = child.kill();
                    let _ = child.wait();
                    break Err("studiomdl не закончил за три минуты и остановлен".to_string());
                }
                Ok(None) => std::thread::sleep(Duration::from_millis(50)),
                Err(e) => break Err(format!("studiomdl: {e}")),
            }
        }
    })?;
    let lines = lines.into_inner().unwrap_or_else(|e| e.into_inner());
    if let Some(bad) = lines.iter().find(|l| studiomdl_error(l)) {
        return Err(format!("studiomdl сообщил об ошибке: {}", bad.trim()));
    }
    if code != 0 {
        return Err(format!("studiomdl закончил с кодом {code}"));
    }
    let stem = &p.stem;
    let mut parts = vec!["mdl", "vvd", "dx90.vtx"];
    if p.phy {
        parts.push("phy");
    }
    for part in &parts {
        if !g.join(format!("{stem}.{part}")).is_file() {
            return Err(format!("studiomdl не сделал файл .{part} модели"));
        }
    }
    let mut seen = HashSet::new();
    let mut plan: Vec<(PathBuf, String)> = p.files.iter().filter(|(rel, _)| seen.insert(normalize(rel))).map(|(rel, _)| (g.join(rel), rel.clone())).collect();
    for part in &MODEL_PARTS[1..] {
        let f = g.join(format!("{stem}.{part}"));
        if f.is_file() {
            plan.push((f, format!("{stem}.{part}")));
        }
    }
    // the main file last: a model is listed only once all of it is there
    plan.push((g.join(format!("{stem}.mdl")), format!("{stem}.mdl")));
    // a model taking the place of one of its name loses the old one's parts it does not make anew
    let stale: Vec<String> = if p.replace { MODEL_PARTS.iter().map(|x| format!("{stem}.{x}")).filter(|r| !plan.iter().any(|(_, o)| o == r)).collect() } else { Vec::new() };
    put_files(&p.root, &plan, &stale, p.replace)?;
    Ok(lines)
}

/// Copies `plan` (from, project-relative to) into `root`, all or nothing. Without `replace` a file already there
/// stops it before anything is written; with it the files there are set aside and come back when a copy fails,
/// and `stale` ones go. Only what this call wrote is ever removed.
pub(crate) fn put_files(root: &Path, plan: &[(PathBuf, String)], stale: &[String], replace: bool) -> Result<(), String> {
    if !replace {
        if let Some((_, rel)) = plan.iter().find(|(_, rel)| root.join(rel).exists()) {
            return Err(format!("{rel} is already in the project folder: nothing was written"));
        }
    }
    let mut made: Vec<PathBuf> = Vec::new();
    let mut aside: Vec<(PathBuf, PathBuf)> = Vec::new();
    let set_aside = |to: &Path, aside: &mut Vec<(PathBuf, PathBuf)>| -> Result<(), String> {
        if to.exists() {
            let mut keep = to.as_os_str().to_owned();
            keep.push(".rh_old");
            let keep = PathBuf::from(keep);
            let _ = std::fs::remove_file(&keep);
            std::fs::rename(to, &keep).map_err(|e| format!("{}: {e}", to.display()))?;
            aside.push((to.to_path_buf(), keep));
        }
        Ok(())
    };
    let done = (|| {
        for rel in stale {
            set_aside(&root.join(rel), &mut aside)?;
        }
        for (from, rel) in plan {
            let to = root.join(rel);
            if let Some(d) = to.parent() {
                std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
            }
            set_aside(&to, &mut aside)?;
            std::fs::copy(from, &to).map_err(|e| format!("{}: {e}", to.display()))?;
            made.push(to);
        }
        Ok::<(), String>(())
    })();
    match &done {
        Ok(()) => {
            for (_, keep) in &aside {
                let _ = std::fs::remove_file(keep);
            }
        }
        Err(_) => {
            for f in &made {
                let _ = std::fs::remove_file(f);
            }
            for (to, keep) in &aside {
                let _ = std::fs::rename(keep, to);
            }
        }
    }
    done
}

/// A line of studiomdl's that means the model is not right. A missing texture is not: the model's materials point
/// at pictures the game or the map brings, which the folder studiomdl looks in does not have.
pub(crate) fn studiomdl_error(l: &str) -> bool {
    let low = l.to_ascii_lowercase();
    (low.contains("error") || low.contains("fatal")) && !low.contains("material") && !low.contains("texture")
}

/// What the window says the selection would give.
pub fn check_line(world: &World) -> Result<String, String> {
    let p = prepare(world, None)?;
    let n = p.solids.len();
    let plural = crate::names::plural;
    Ok(format!(
        "{n} {} → модель: {} {}, {} {}",
        plural(n, "блок", "блока", "блоков"),
        p.tris,
        plural(p.tris, "треугольник", "треугольника", "треугольников"),
        p.mats,
        plural(p.mats, "материал", "материала", "материалов")
    ))
}

/// Puts the finished model on the map in one step of undo, once its files are in place.
pub fn drive(world: &mut World, mut frame: Local<u64>) {
    *frame += 1;
    crate::ui::tomodel::refresh(world, *frame);
    let finished = job(|j| {
        let j = j?;
        if j.phase == Phase::Running {
            j.secs = j.started.elapsed().as_secs_f32();
        }
        let r = j.result.take()?;
        Some((r, j.plan.take()))
    });
    let Some((r, plan)) = finished else { return };
    let outcome = match (r, plan) {
        (Err(e), _) => Err(e),
        (Ok(()), None) => Err("модель собрана, но поставить её некуда".into()),
        (Ok(()), Some(plan)) => apply(world, plan),
    };
    let text = match &outcome {
        Ok(t) | Err(t) => t.clone(),
    };
    job(|j| {
        if let Some(j) = j {
            j.phase = if outcome.is_ok() { Phase::Done } else { Phase::Failed };
            j.applied = outcome.is_ok();
            j.secs = j.started.elapsed().as_secs_f32();
            j.text = if outcome.is_ok() { text.clone() } else { format!("Модель не сделана: {text}") };
        }
    });
    if let Some(mut a) = world.get_resource_mut::<crate::actions::Actions>() {
        a.last_ui = Some(if outcome.is_ok() { text } else { format!("Модель не сделана: {text}") });
    }
}

/// Blocks `ids` written beside model `rel` as a VMF about `anchor`, so «Вернуть блоки» puts them back.
pub fn keep_blocks(world: &World, ids: &[u64], anchor: V3, root: &Path, rel: &str) -> Result<(), String> {
    let (parts, nl) = {
        let ed = world.resource::<Editor>();
        (crate::prefab::Parts::of(&ed.doc, &[], ids), ed.doc.line_break().to_string())
    };
    let a = anchor;
    let text = parts.moved(&Rigid::translate([-a[0], -a[1], -a[2]]), None).text(&nl);
    let f = blocks_file(root, rel).ok_or("неверное имя модели")?;
    Doc::from_text(f.clone(), text.clone()).map_err(|e| format!("блоки не записались: {e}"))?;
    if let Some(d) = f.parent() {
        std::fs::create_dir_all(d).map_err(|e| format!("{}: {e}", d.display()))?;
    }
    crate::doc::write_atomic(&f, &text, None).map(|_| ())
}

/// Prop `e` in place of blocks `solids`, in one undo step named `label`, the decals lying only on them gone
/// too; the prop ends up selected. Returns its id and how many decals went.
pub fn swap_for_prop(world: &mut World, label: &str, mut e: Ent, solids: &[(u64, String, SolidOwner)]) -> Result<(u64, usize), String> {
    let id = world.resource_mut::<Editor>().doc.alloc_id();
    e.set("id", id.to_string());
    let ids: Vec<u64> = solids.iter().map(|(id, _, _)| *id).collect();
    let gone_solids: Vec<(u64, Option<String>, SolidOwner)> = solids.iter().map(|(id, _, o)| (*id, None, o.clone())).collect();
    // a decal lying only on these blocks has nothing left to lie on
    let mut ents: Vec<(u64, Option<Ent>)> = vec![(id, Some(e))];
    let (decals, trimmed) = {
        let ed = world.resource::<Editor>();
        let gone: HashSet<u64> = solids.iter().flat_map(|(_, t, _)| crate::carry::side_ids(t)).collect();
        overlays_after(ed.doc.points(), &gone)
    };
    ents.extend(decals.iter().map(|i| (*i, None)));
    ents.extend(trimmed.into_iter().map(|(i, e)| (i, Some(e))));
    let (gone_solids, ents, _, _) = crate::build::follow::follow(world, None, gone_solids, ents);
    crate::editor::apply_mixed(world, label, ents, gone_solids)?;
    crate::brushes::deselect(world, &ids);
    world.resource_mut::<Selection>().ids = [id].into_iter().collect();
    Ok((id, decals.len()))
}

/// Decals once sides `gone` are gone: those lying only on them go (ids), those lying on them and on other
/// sides keep only the others.
pub(crate) fn overlays_after<'a>(points: impl Iterator<Item = (u64, &'a Ent)>, gone: &HashSet<u64>) -> (Vec<u64>, Vec<(u64, Ent)>) {
    let mut drop = Vec::new();
    let mut trim = Vec::new();
    for (i, e) in points.filter(|(_, e)| crate::carry::is_overlay(e)) {
        let s = crate::carry::overlay_sides(e);
        if s.is_empty() || !s.iter().any(|x| gone.contains(x)) {
            continue;
        }
        let left: Vec<String> = s.iter().filter(|x| !gone.contains(x)).map(u64::to_string).collect();
        if left.is_empty() {
            drop.push(i);
        } else {
            let mut e = e.clone();
            e.set("sides", left.join(" "));
            trim.push((i, e));
        }
    }
    (drop, trim)
}

/// Blocks kept for «Вернуть блоки» and the swap after them: the blocks file stays only when the map took
/// the change, so a refused one leaves nothing that would stop the next try.
pub(crate) fn keep_and_swap(world: &mut World, label: &str, e: Ent, solids: &[(u64, String, SolidOwner)], keep: Option<(V3, &Path, &str)>) -> Result<(u64, usize), String> {
    let ids: Vec<u64> = solids.iter().map(|(id, _, _)| *id).collect();
    let file = match keep {
        Some((anchor, root, rel)) => {
            keep_blocks(world, &ids, anchor, root, rel)?;
            blocks_file(root, rel)
        }
        None => None,
    };
    let r = swap_for_prop(world, label, e, solids);
    if r.is_err() {
        if let Some(f) = file {
            let _ = std::fs::remove_file(f);
        }
    }
    r
}

fn apply(world: &mut World, plan: Plan) -> Result<String, String> {
    let name = plan.rel.trim_start_matches("models/").trim_end_matches(".mdl").to_string();
    crate::content::set_title(&plan.root, &plan.rel, &plan.title);
    crate::content::remount(world);
    let same = {
        let Some(ed) = world.get_resource::<Editor>() else { return Err("карта закрыта".into()) };
        ed.doc.epoch == plan.epoch && plan.solids.iter().all(|(id, t, _)| ed.doc.solid(*id) == Some(t.as_str()))
    };
    if !same {
        return Ok(format!("Модель «{}» готова и лежит в каталоге, в «Свои»; блоки за это время изменились, поэтому на карте ничего не заменено", plan.title));
    }
    let mut e = crate::editor::new_prop("prop_static", &plan.rel, [plan.anchor[0] as f32, plan.anchor[1] as f32, plan.anchor[2] as f32], [0.0; 3], 0);
    if !plan.solid {
        e.set("solid", "0");
    }
    let keep = plan.keep.then_some((plan.anchor, plan.root.as_path(), plan.rel.as_str()));
    let (id, decals) = keep_and_swap(world, "Блоки → модель", e, &plan.solids, keep)?;
    crate::wlog!("модель из блоков {name} поставлена (№{id})");
    let mut said = format!("Блоки стали моделью «{}»: она в каталоге, в «Свои»", plan.title);
    if plan.keep {
        said.push_str(". Вернуть блоки — кнопка «Вернуть блоки» в её свойствах");
    }
    if decals > 0 {
        said.push_str(&format!(". Наклеек на этих блоках убрано: {decals}"));
    }
    for n in &plan.notes {
        said.push_str(". ");
        said.push_str(n);
    }
    Ok(said)
}

// ------------------------------------------------------------------------------------------ back to blocks

/// The selected prop whose blocks are kept: (id, blocks file).
pub fn back_of(world: &World, id: Option<u64>) -> Result<(u64, PathBuf), String> {
    let ed = world.get_resource::<Editor>().ok_or("Карта не открыта")?;
    let id = match id {
        Some(i) => i,
        None => {
            let sel = &world.resource::<Selection>().ids;
            if sel.len() != 1 {
                return Err("Выберите одну модель, сделанную из блоков".into());
            }
            *sel.iter().next().unwrap()
        }
    };
    let e = ed.doc.get(id).ok_or("Такой вещи нет на карте")?;
    let model = e.get("model").map(normalize).filter(|m| m.ends_with(".mdl")).ok_or("Это не модель")?;
    let root = world.get_resource::<crate::assets::Lib>().and_then(|l| l.vfs.project_root()).ok_or("У карты нет папки своих ресурсов")?;
    let f = blocks_file(&root, &model).filter(|f| f.is_file()).ok_or("Блоков этой модели не сохранилось: её сделали без «оставить блоки» или на другом компьютере")?;
    Ok((id, f))
}

/// Whether the card should offer «Вернуть блоки» for `model`.
pub fn has_blocks(root: Option<&Path>, model: &str) -> bool {
    root.and_then(|r| blocks_file(r, model)).is_some_and(|f| f.is_file())
}

fn back(world: &mut World, id: Option<u64>) -> crate::actions::ActionResult {
    let (id, f) = back_of(world, id)?;
    let e = world.resource::<Editor>().doc.get(id).cloned().ok_or("Такой вещи нет на карте")?;
    for k in ["uniformscale", "modelscale"] {
        if e.get(k).and_then(|v| v.trim().parse::<f64>().ok()).is_some_and(|s| (s - 1.0).abs() > 1e-3) {
            return Err("У модели изменён размер — верните ему 100 %, тогда блоки встанут на её место".into());
        }
    }
    let text = std::fs::read_to_string(&f).map_err(|e| format!("{}: {e}", f.display()))?;
    let src = Doc::from_text(f.clone(), text).map_err(|e| format!("Файл блоков повреждён: {e}"))?;
    let tf = crate::editor::ent_transform(&e);
    let o = crate::scene::to_source(tf.translation);
    let m = Rigid { r: crate::brushes::bevy_quat_to_src_m3(tf.rotation), t: [o[0] as f64, o[1] as f64, o[2] as f64], lock: true };
    let next = crate::build::follow::free_group(world);
    let placed = crate::prefab::plan(&mut world.resource_mut::<Editor>().doc, &src, &m, next, true);
    if placed.solids.is_empty() {
        return Err("В файле блоков пусто".into());
    }
    let crate::prefab::Placed { mut ents, solids, new_points, new_solids, .. } = placed;
    ents.push((id, None));
    crate::editor::apply_mixed(world, "Вернуть блоки", ents, solids)?;
    world.resource_mut::<Selection>().ids.clear();
    crate::prefab::select_placed(world, &new_points, &new_solids);
    world.resource_mut::<crate::actions::Actions>().last_ui = Some(format!("Модель снова блоки: {} шт.", new_solids.len()));
    Ok(json!({"brushes": new_solids, "removed": id}))
}

pub fn add(app: &mut App) {
    app.add_systems(Update, drive.after(crate::actions::run_actions));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn side(id: u32, plane: &str, mat: &str, u: &str, v: &str) -> String {
        format!("\t\tside\n\t\t{{\n\t\t\t\"id\" \"{id}\"\n\t\t\t\"plane\" \"{plane}\"\n\t\t\t\"material\" \"{mat}\"\n\t\t\t\"uaxis\" \"{u}\"\n\t\t\t\"vaxis\" \"{v}\"\n\t\t\t\"rotation\" \"0\"\n\t\t}}\n")
    }

    /// An axis-aligned box as Hammer writes it; `top` is the material of its top, the rest `mat`.
    fn cube(id: u32, lo: [f64; 3], hi: [f64; 3], mat: &str, top: &str) -> String {
        let [x0, y0, z0] = lo;
        let [x1, y1, z1] = hi;
        let (ux, vy) = ("[1 0 0 0] 0.25", "[0 -1 0 0] 0.25");
        let (uy, vz, uxs) = ("[0 1 0 0] 0.25", "[0 0 -1 0] 0.25", "[1 0 0 0] 0.25");
        let mut s = format!("\tsolid\n\t{{\n\t\t\"id\" \"{id}\"\n");
        s += &side(id + 1, &format!("({x0} {y1} {z1}) ({x1} {y1} {z1}) ({x1} {y0} {z1})"), top, ux, vy);
        s += &side(id + 2, &format!("({x0} {y0} {z0}) ({x1} {y0} {z0}) ({x1} {y1} {z0})"), mat, ux, vy);
        s += &side(id + 3, &format!("({x0} {y1} {z1}) ({x0} {y0} {z1}) ({x0} {y0} {z0})"), mat, uy, vz);
        s += &side(id + 4, &format!("({x1} {y1} {z0}) ({x1} {y0} {z0}) ({x1} {y0} {z1})"), mat, uy, vz);
        s += &side(id + 5, &format!("({x1} {y1} {z1}) ({x0} {y1} {z1}) ({x0} {y1} {z0})"), mat, uxs, vz);
        s += &side(id + 6, &format!("({x1} {y0} {z0}) ({x0} {y0} {z0}) ({x0} {y0} {z1})"), mat, uxs, vz);
        s += "\t}\n";
        s
    }

    fn up(f: &Face) -> bool {
        f.normal[2] > 0.9
    }

    #[test]
    fn faces_inside_and_between_and_of_tools_are_left_out() {
        // two boxes standing side by side, a third on the first, a nodraw bottom on the second
        let a = block_of(&cube(10, [0.0, 0.0, 0.0], [64.0, 64.0, 64.0], "BRICK/A", "BRICK/A")).unwrap();
        let b = block_of(&cube(20, [64.0, 0.0, 0.0], [128.0, 64.0, 64.0], "BRICK/A", "WOOD/B").replace("\"id\" \"22\"\n\t\t\t\"plane\" \"(64 0 0) (128 0 0) (128 64 0)\"\n\t\t\t\"material\" \"BRICK/A\"", "\"id\" \"22\"\n\t\t\t\"plane\" \"(64 0 0) (128 0 0) (128 64 0)\"\n\t\t\t\"material\" \"TOOLS/TOOLSNODRAW\"")).unwrap();
        let c = block_of(&cube(30, [16.0, 16.0, 64.0], [48.0, 48.0, 96.0], "BRICK/A", "BRICK/A")).unwrap();
        let blocks = vec![a, b, c];
        let keep = visible(&blocks);
        let of = |i: usize| keep.iter().filter(|k| k.0 == i).count();
        // a: the side against b goes, its top stays (c covers only part of it)
        assert_eq!(of(0), 5);
        // b: the side against a and the nodraw bottom go
        assert_eq!(of(1), 4);
        // c: its bottom lies on a's top, facing into it
        assert_eq!(of(2), 5);
        assert!(!keep.iter().any(|(i, k)| *i == 2 && blocks[2].faces[*k].normal[2] < -0.9));
        // two equal boxes keep their faces: one hides nothing of the other
        let twin = vec![blocks[0].clone(), blocks[0].clone()];
        assert_eq!(visible(&twin).len(), 12);
        assert!(blocks[0].faces.iter().any(up));
    }

    #[test]
    fn the_model_stands_on_the_middle_of_its_bottom() {
        let a = block_of(&cube(10, [0.0, 0.0, 8.0], [64.0, 32.0, 72.0], "BRICK/A", "BRICK/A")).unwrap();
        let b = block_of(&cube(20, [64.0, 0.0, 8.0], [129.0, 32.0, 40.0], "BRICK/A", "BRICK/A")).unwrap();
        assert_eq!(anchor(&[a, b]), [65.0, 16.0, 8.0]);
    }

    #[test]
    fn texture_layout_follows_the_axes_of_a_turned_block() {
        // a box turned 45° about the vertical: its side's u axis runs along the turned edge
        let s = 45f64.to_radians();
        let (c, n) = (s.cos(), s.sin());
        let p = |x: f64, y: f64| [x * c - y * n, x * n + y * c];
        let q = |x: f64, y: f64, z: f64| {
            let r = p(x, y);
            format!("({} {} {z})", r[0], r[1])
        };
        let ua = format!("[{c} {n} 0 0] 0.25");
        let va = "[0 0 -1 0] 0.25";
        let mut t = String::from("\tsolid\n\t{\n\t\t\"id\" \"1\"\n");
        t += &side(2, &format!("{} {} {}", q(0.0, 64.0, 64.0), q(64.0, 64.0, 64.0), q(64.0, 0.0, 64.0)), "A/TOP", "[1 0 0 0] 0.25", "[0 -1 0 0] 0.25");
        t += &side(3, &format!("{} {} {}", q(0.0, 0.0, 0.0), q(64.0, 0.0, 0.0), q(64.0, 64.0, 0.0)), "A/TOP", "[1 0 0 0] 0.25", "[0 -1 0 0] 0.25");
        t += &side(4, &format!("{} {} {}", q(0.0, 64.0, 64.0), q(0.0, 0.0, 64.0), q(0.0, 0.0, 0.0)), "A/TOP", "[0 1 0 0] 0.25", va);
        t += &side(5, &format!("{} {} {}", q(64.0, 64.0, 0.0), q(64.0, 0.0, 0.0), q(64.0, 0.0, 64.0)), "A/TOP", "[0 1 0 0] 0.25", va);
        t += &side(6, &format!("{} {} {}", q(64.0, 64.0, 64.0), q(0.0, 64.0, 64.0), q(0.0, 64.0, 0.0)), "A/TOP", "[1 0 0 0] 0.25", va);
        t += &side(7, &format!("{} {} {}", q(64.0, 0.0, 0.0), q(0.0, 0.0, 0.0), q(0.0, 0.0, 64.0)), "A/SIDE", &ua, va);
        t += "\t}\n";
        let b = block_of(&t).unwrap();
        let f = b.faces.iter().find(|f| f.mat == "A/SIDE").unwrap();
        // along the 64-unit edge at scale 0.25 the picture runs 256 texels: a whole 256 texture once
        let us: Vec<f64> = f.uv.iter().map(|u| u[0]).collect();
        let span = us.iter().copied().fold(f64::MIN, f64::max) - us.iter().copied().fold(f64::MAX, f64::min);
        assert!((span - 256.0).abs() < 1e-6, "{us:?}");
        let m = mesh(&[b.clone()], &[(0, b.faces.iter().position(|f| f.mat == "A/SIDE").unwrap())], [0.0; 3], |_| (256, 256));
        assert_eq!(m.tris.len(), 2);
        for t in &m.tris {
            for uv in t.uv {
                assert!((-1e-9..=1.0 + 1e-9).contains(&uv[0]) && (-1e-9..=1.0 + 1e-9).contains(&uv[1]), "{uv:?}");
            }
            // front faces turn counter-clockwise about the outward normal
            let cr = cross(sub(t.p[1], t.p[0]), sub(t.p[2], t.p[0]));
            assert!(dot(cr, t.n) > 0.0);
            assert!((t.n[2]).abs() < 1e-9 && dot(t.n, [c, n, 0.0]).abs() < 1e-9);
        }
    }

    #[test]
    fn smd_and_qc_of_a_small_box() {
        let b = block_of(&cube(10, [0.0, 0.0, 0.0], [16.0, 16.0, 16.0], "BRICK/A", "Wood/B")).unwrap();
        let keep = visible(std::slice::from_ref(&b));
        let m = mesh(std::slice::from_ref(&b), &keep, anchor(std::slice::from_ref(&b)), |_| (64, 64));
        assert_eq!(m.mats, vec!["Wood/B".to_string(), "BRICK/A".to_string()]);
        assert_eq!(m.tris.len(), 12);
        let names = smd_names(&m.mats);
        assert_eq!(names, vec!["wood_b".to_string(), "brick_a".to_string()]);
        let r = reference_smd(&m, &names);
        assert!(r.starts_with("version 1\nnodes\n0 \"root\" -1\nend\nskeleton\ntime 0\n0 0 0 0 0 0 0\nend\ntriangles\nwood_b\n"));
        assert!(r.ends_with("end\n"));
        assert_eq!(r.lines().filter(|l| *l == "wood_b").count(), 2);
        assert_eq!(r.lines().filter(|l| *l == "brick_a").count(), 10);
        // the top of a 16-box about its bottom middle: z 16, map (8, 8) given as (8, -8), normal up, v flipped
        let top: Vec<&str> = r.lines().skip_while(|l| *l != "wood_b").skip(1).take(3).collect();
        assert!(top.iter().all(|l| l.contains(" 16.000000 0.000000 0.000000 1.000000 ")), "{top:?}");
        let ph = physics_smd(&[hull(&b, [8.0, 8.0, 0.0])], "brick_a");
        assert_eq!(ph.lines().filter(|l| *l == "brick_a").count(), 12);
        assert_eq!(
            qc("rh_test/box.mdl", "models/rh_test/box/", "rock", Some(3)),
            "$modelname \"rh_test/box.mdl\"\n$staticprop\n$scale 1\n$body \"body\" \"ref.smd\"\n$surfaceprop \"rock\"\n$cdmaterials \"models/rh_test/box/\"\n$sequence \"idle\" \"ref.smd\" fps 1\n$collisionmodel \"phys.smd\"\n{\n\t$concave\n\t$maxconvexpieces 3\n}\n"
        );
        assert!(!qc("a/b.mdl", "models/a/b/", "default", None).contains("$collisionmodel"));
        assert_eq!(qc_surface(&qc("a/b.mdl", "models/a/b/", "metal", None)), "metal");
    }

    #[test]
    fn a_block_material_becomes_a_model_one() {
        let read = |_: &str| None;
        let own = "\"LightmappedGeneric\"\n{\n\t\"$basetexture\" \"mytex/bricks\"\n\t\"$surfaceprop\" \"rock\"\n\t\"$bumpmap\" \"mytex/bricks_normal\"\n\t\"$normalmapalphaenvmapmask\" \"1\"\n\t\"$envmap\" \"env_cubemap\"\n\t\"$envmaptint\" \"[0.20 0.20 0.20]\"\n\t\"%keywords\" \"x\"\n\t\">=DX120\"\n\t{\n\t\t\"$fallbackmaterial\" \"mytex/bricks_pbr\"\n\t}\n}\n";
        let v = read_vmt(own, &read, 0).unwrap();
        assert_eq!(v.dx12.as_deref(), Some("mytex/bricks_pbr"));
        assert_eq!(
            model_vmt("mytex/bricks", Some(&v), Some("models/rh_t/m/mytex_bricks_pbr")),
            "\"VertexLitGeneric\"\r\n{\r\n\t\"$basetexture\" \"mytex/bricks\"\r\n\t\"$bumpmap\" \"mytex/bricks_normal\"\r\n\t\"$normalmapalphaenvmapmask\" \"1\"\r\n\t\"$envmap\" \"env_cubemap\"\r\n\t\"$envmaptint\" \"[0.20 0.20 0.20]\"\r\n\t\"$surfaceprop\" \"rock\"\r\n\t\">=DX120\"\r\n\t{\r\n\t\t\"$fallbackmaterial\" \"models/rh_t/m/mytex_bricks_pbr\"\r\n\t}\r\n}\r\n"
        );
        let pbr = "\"PBR_Brush\"\n{\n\t\"$basetexture\" \"mytex/bricks\"\n\t\"$bumpmap\" \"mytex/bricks_normalh\"\n\t\"$mraotexture\" \"mytex/bricks_mrao\"\n\t\"$basetexture2\" \"x/y\"\n\t\"$parallax\" \"1\"\n}\n";
        let p = model_pbr_vmt(&read_vmt(pbr, &read, 0).unwrap()).unwrap();
        assert_eq!(p, "\"PBR_Model\"\r\n{\r\n\t\"$basetexture\" \"mytex/bricks\"\r\n\t\"$bumpmap\" \"mytex/bricks_normalh\"\r\n\t\"$mraotexture\" \"mytex/bricks_mrao\"\r\n\t\"$parallax\" \"1\"\r\n}\r\n");
        assert!(model_pbr_vmt(&v).is_none());
        // a self-shadowed bump is dropped, a patch reads through its include, a missing file still gives a picture
        let ss = read_vmt("\"LightmappedGeneric\" { \"$basetexture\" \"a/b\" \"$bumpmap\" \"a/b_ssbump\" \"$ssbump\" \"1\" }", &read, 0).unwrap();
        assert!(!model_vmt("a/b", Some(&ss), None).contains("$bumpmap"));
        let inc = |m: &str| (m == "base/wall").then(|| "\"LightmappedGeneric\" { \"$basetexture\" \"base/wall\" \"$surfaceprop\" \"concrete\" }".to_string());
        let patched = read_vmt("\"patch\" { \"include\" \"materials/base/wall.vmt\" \"replace\" { \"$surfaceprop\" \"metal\" } }", &inc, 0).unwrap();
        assert_eq!((patched.get("$basetexture"), patched.get("$surfaceprop")), (Some("base/wall"), Some("metal")));
        assert!(model_vmt("Dev/Dev_Measure", None, None).contains("\"$basetexture\" \"dev/dev_measure\""));
        assert!(model_vmt("u/x", Some(&read_vmt("\"UnlitGeneric\" { \"$basetexture\" \"u/x\" }", &read, 0).unwrap()), None).starts_with("\"UnlitGeneric\""));
        assert!(is_water(&read_vmt("\"Water\" { \"$normalmap\" \"w\" }", &read, 0).unwrap()));
    }

    #[test]
    fn names_and_blocks_files() {
        assert_eq!(smd_names(&["A/B".into(), "a_b".into(), "TOOLS/x".into()]), vec!["a_b", "a_b_2", "tools_x"]);
        let long = format!("{}/end", "x".repeat(60));
        assert!(smd_names(&[long])[0].ends_with("_end") && smd_names(&["/".into()])[0] == "mat");
        let root = Path::new("C:/p/content");
        assert_eq!(blocks_file(root, "models/rh_map/box.mdl"), Some(root.join(BLOCKS_DIR).join("rh_map/box.vmf")));
        assert_eq!(blocks_file(root, "models/../x.mdl"), None);
        assert_eq!(blocks_file(root, "props/x.mdl"), None);
        assert!(is_tool("tools/toolsnodraw") && is_tool("TOOLS\\TOOLSCLIP") && !is_tool("brick/tools"));
    }

    #[test]
    fn only_plain_blocks_are_taken() {
        use crate::brushes::BrushSel;
        let box_ = cube(2, [0.0, 0.0, 0.0], [64.0, 64.0, 64.0], "BRICK/A", "BRICK/A");
        let clip = cube(20, [0.0, 0.0, 64.0], [64.0, 64.0, 128.0], "TOOLS/TOOLSCLIP", "TOOLS/TOOLSCLIP");
        let door = cube(40, [100.0, 0.0, 0.0], [164.0, 64.0, 64.0], "BRICK/A", "BRICK/A");
        let detail = cube(60, [200.0, 0.0, 0.0], [264.0, 64.0, 64.0], "BRICK/A", "BRICK/A");
        let text = format!(
            "versioninfo\n{{\n\t\"editorversion\" \"400\"\n}}\nworld\n{{\n\t\"id\" \"1\"\n\t\"classname\" \"worldspawn\"\n{box_}{clip}}}\nentity\n{{\n\t\"id\" \"39\"\n\t\"classname\" \"func_door\"\n{door}}}\nentity\n{{\n\t\"id\" \"59\"\n\t\"classname\" \"func_detail\"\n{detail}}}\n"
        );
        let doc = Doc::from_text(PathBuf::from("m.vmf"), text).unwrap();
        let mut world = World::new();
        let bvh = std::sync::Arc::new(crate::pick::Bvh::new(Vec::new()));
        world.insert_resource(Editor {
            doc,
            world_bvh: bvh.clone(),
            water_bvh: bvh,
            revision: 1,
            saved_revision: 1,
            touched: Default::default(),
            found: Default::default(),
        });
        world.insert_resource(BrushSel::default());
        let pick = |w: &mut World, ids: &[u64]| w.resource_mut::<BrushSel>().ids = ids.iter().copied().collect();
        assert!(chosen(&world).unwrap_err().contains("Выберите блоки"));
        pick(&mut world, &[2, 60]);
        assert_eq!(chosen(&world).unwrap().len(), 2);
        pick(&mut world, &[2, 20]);
        assert!(chosen(&world).unwrap_err().contains("служебный"));
        pick(&mut world, &[2, 40]);
        let e = chosen(&world).unwrap_err();
        assert!(e.contains("«дверь»"), "{e}");
    }

    #[test]
    fn qc_and_vmt_words_stay_one_word() {
        assert_eq!(surface_name(" Metal_Box ").unwrap(), "metal_box");
        for bad in ["", "metal\"\n$include \"x", "a b", "dirt;", &"x".repeat(65)] {
            assert!(surface_name(bad).is_err(), "{bad}");
        }
        let q = qc("p/a.mdl", "models/p/a/", "x\"\n$collisionjoints \"y", None);
        assert!(q.contains("$surfaceprop \"default\"") && !q.contains("collisionjoints"), "{q}");
        let q = qc("p/a\".mdl", "models/p/a/\n$x", "wood", None);
        assert_eq!(q.lines().count(), 7, "{q}");
        assert_eq!(qc_surface(&q), "wood");
        let v = Vmt { shader: "LightmappedGeneric".into(), keys: vec![("$basetexture".into(), "a/b".into()), ("$envmap".into(), "x\"\r\n\"$bad\" \"1".into())], dx12: None };
        let t = model_vmt("a/b", Some(&v), Some("q\"r"));
        assert!(t.contains("\"$basetexture\" \"a/b\"") && !t.contains("$bad") && !t.contains("fallbackmaterial"), "{t}");
    }

    #[test]
    fn a_name_is_taken_by_any_part_of_a_model() {
        let root = std::env::temp_dir().join(format!("rh_tomodel_taken_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("models/p")).unwrap();
        assert!(!taken_in_root(&root, "p", "a"));
        std::fs::write(root.join("models/p/a.phy"), b"x").unwrap();
        assert!(taken_in_root(&root, "p", "a"));
        std::fs::create_dir_all(root.join("materials/models/p/b")).unwrap();
        assert!(taken_in_root(&root, "p", "b"));
        assert!(taken_in_root(&root, "p", "nul"));
        assert_eq!(free_name(&root, "p", "a"), "a_2");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_copy_never_overwrites_and_takes_back_only_its_own() {
        let dir = std::env::temp_dir().join(format!("rh_tomodel_put_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (src, root) = (dir.join("src"), dir.join("root"));
        std::fs::create_dir_all(&src).unwrap();
        std::fs::create_dir_all(root.join("models/p")).unwrap();
        std::fs::write(src.join("new.vvd"), b"new").unwrap();
        std::fs::write(src.join("new.mdl"), b"new").unwrap();
        std::fs::write(root.join("models/p/a.mdl"), b"theirs").unwrap();
        let plan = vec![(src.join("new.vvd"), "models/p/a.vvd".to_string()), (src.join("new.mdl"), "models/p/a.mdl".to_string())];
        // somebody else's file there: nothing is written, theirs stays
        assert!(put_files(&root, &plan, &[], false).is_err());
        assert!(!root.join("models/p/a.vvd").exists());
        assert_eq!(std::fs::read(root.join("models/p/a.mdl")).unwrap(), b"theirs");
        // a copy failing half way takes back what it wrote and puts back what it set aside
        std::fs::write(root.join("models/p/a.phy"), b"old phy").unwrap();
        let broken = vec![plan[0].clone(), (src.join("missing.mdl"), "models/p/a.mdl".to_string())];
        assert!(put_files(&root, &broken, &["models/p/a.phy".to_string()], true).is_err());
        assert!(!root.join("models/p/a.vvd").exists());
        assert_eq!(std::fs::read(root.join("models/p/a.mdl")).unwrap(), b"theirs");
        assert_eq!(std::fs::read(root.join("models/p/a.phy")).unwrap(), b"old phy");
        // replacing: new files in, the stale part gone, nothing set aside left over
        put_files(&root, &plan, &["models/p/a.phy".to_string()], true).unwrap();
        assert_eq!(std::fs::read(root.join("models/p/a.mdl")).unwrap(), b"new");
        assert!(!root.join("models/p/a.phy").exists());
        let left: Vec<_> = std::fs::read_dir(root.join("models/p")).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".rh_old")).collect();
        assert!(left.is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn decals_keep_the_sides_still_there() {
        let decal = |id: &str, sides: &str| {
            let mut e = Ent { kv: Vec::new(), subs: String::new() };
            e.set("classname", "info_overlay");
            e.set("id", id);
            e.set("sides", sides);
            e
        };
        let (a, b, c) = (decal("1", "11 12"), decal("2", "11 30"), decal("3", "40"));
        let gone: HashSet<u64> = [11, 12].into_iter().collect();
        let (drop, trim) = overlays_after([(1, &a), (2, &b), (3, &c)].into_iter(), &gone);
        assert_eq!(drop, vec![1]);
        assert_eq!(trim.len(), 1);
        assert_eq!(trim[0].0, 2);
        assert_eq!(trim[0].1.get("sides"), Some("30"));
    }
}
