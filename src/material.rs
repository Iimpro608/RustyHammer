//! VMT resolution: the few parameters a flat-lit preview needs.

use crate::kv::{self, Node};
use crate::vfs::{Vfs, normalize};

/// Where the per-texel reflection mask comes from when `shine > 0`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ShineMask {
    /// Whole surface reflects evenly.
    #[default]
    None,
    /// Alpha channel of `$bumpmap` (`$normalmapalphaenvmapmask 1` or model `$phong 1`).
    BumpAlpha,
    /// Alpha channel of `$basetexture` (`VertexLit*` `$basealphaenvmapmask 1` or `$basemapalphaphongmask 1`).
    BaseAlpha,
    /// Inverted alpha (`1 - a`) of `$basetexture` (map surface `$basealphaenvmapmask 1`).
    BaseAlphaInv,
    /// Separate `$envmapmask` texture.
    EnvmapMask,
}

/// Editor-only material preview look (never alters stock resolution, game files, VMF or packing).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MaterialPreview {
    #[default]
    Ordinary,
    Dx12,
}

impl MaterialPreview {
    pub fn code(self) -> &'static str {
        match self {
            MaterialPreview::Ordinary => "ordinary",
            MaterialPreview::Dx12 => "dx12",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            MaterialPreview::Ordinary => "Обычные",
            MaterialPreview::Dx12 => "DX12-мод",
        }
    }
}

/// Default `$parallaxdepth` in shaderapidx12's PBR shaders when `$parallax 1` omits `$parallaxdepth`.
pub const DEFAULT_DX12_PARALLAX_DEPTH: f32 = 0.0030;
/// Default `$parallaxcenter` when `$parallax 1` omits `$parallaxcenter`.
pub const DEFAULT_DX12_PARALLAX_CENTER: f32 = 0.5;
/// Upper bound on authored `$parallaxdepth` (dimensionless in material UV); larger values are rejected.
pub const MAX_DX12_PARALLAX_DEPTH: f32 = 0.25;

/// Validated parallax height parameters for an eligible opaque DX12 PBR companion (one layer or a two-layer blend).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dx12Parallax {
    pub depth: f32,
    pub center: f32,
}

/// Resolved DX12-mod preview description for a supported lit `PBR_Brush` / `PBR_Model` material.
#[derive(Clone, Debug, PartialEq)]
pub struct Dx12MatDesc {
    /// Normalized companion material name (or the material itself when directly `PBR_Brush` / `PBR_Model`).
    pub companion: String,
    /// Lowercase shader name: `"pbr_brush"` or `"pbr_model"`.
    pub shader: String,
    /// Layer 1 base texture VTF path (validated inside VFS).
    pub base: String,
    /// Layer 2 base texture VTF path for 2-layer `PBR_Brush` blends (validated inside VFS).
    pub base2: Option<String>,
    pub xf1: Option<[f32; 6]>,
    pub xf2: Option<[f32; 6]>,
    pub alphatest: Option<f32>,
    pub translucent: bool,
    pub nofog: bool,
    pub tint: [f32; 3],
    pub alpha: f32,
    /// Layer 1 tangent-space normal map VTF path (validated inside VFS).
    pub bump: Option<String>,
    /// Layer 2 tangent-space normal map VTF path for 2-layer `PBR_Brush` (validated inside VFS).
    pub bump2: Option<String>,
    /// Layer 1 linear MRAO VTF path (`dev/default_mrao` resolves to `None` -> neutral default).
    pub mrao: Option<String>,
    /// Layer 2 linear MRAO VTF path for 2-layer `PBR_Brush` (`dev/default_mrao` resolves to `None`).
    pub mrao2: Option<String>,
    /// Validated parallax height controls when at least one layer's height is eligible.
    pub parallax: Option<Dx12Parallax>,
    /// Which layers carry a usable height in their normal map alpha; a layer without one reads as flat at the center.
    pub parallax_layers: [bool; 2],
}

/// Sentinel MRAO path shipped by shaderapidx12 and absent from map/project files.
pub(crate) const DEFAULT_MRAO: &str = "dev/default_mrao";

/// Fixed modest shine used for DX12 PBR shaders whose MRAO map is not loaded by the viewport.
const PBR_DEFAULT_SHINE: f32 = 0.22;

#[derive(Clone, Debug, Default)]
pub struct MatDesc {
    pub shader: String,
    pub base: Option<String>,
    pub base2: Option<String>,
    /// The second texture multiplies the first (UnlitTwoTexture) instead of blending by vertex alpha.
    pub multiply2: bool,
    pub nofog: bool,
    /// uv' = rot*scale*(uv - center) + center + translate, packed as [a b tx; c d ty]
    pub xf1: Option<[f32; 6]>,
    pub xf2: Option<[f32; 6]>,
    /// `$blendmodulatetexture` of a two-texture blend (`heightmix`) and its `$blendmasktransform`.
    pub blendmod: Option<String>,
    pub xfm: Option<[f32; 6]>,
    pub alphatest: Option<f32>,
    pub translucent: bool,
    pub additive: bool,
    pub tint: [f32; 3],
    pub alpha: f32,
    pub found: bool,
    pub parse_failed: bool,
    /// `$bumpmap` / `$normalmap`: a tangent-space normal map (self-shadowed bump maps are left out, they store three light directions, not a normal).
    pub bump: Option<String>,
    /// Separate `$envmapmask` reflection mask texture.
    pub envmap_mask: Option<String>,
    /// `$detail` in the plain multiply mode, its `$detailscale` and `$detailblendfactor`.
    pub detail: Option<(String, f32, f32)>,
    /// `$envmap` or model `$phong`: how strongly it reflects; 0 when it does not.
    pub shine: f32,
    pub shine_mask: ShineMask,
    /// `$selfillum`: the picture lights itself where its alpha is opaque (all of it without an alpha).
    pub selfillum: bool,
    /// How the base picture moves (TextureScroll, or a LinearRamp turning it through TextureTransform):
    /// texture widths a second along u and v, and degrees a second about its middle.
    pub motion: Option<[f32; 3]>,
    /// Frames a second of an AnimatedTexture on the base picture.
    pub anim_fps: Option<f32>,
    /// `$seamless_scale`: world-space triplanar projection scale (repeats every `1 / scale` world units).
    pub seamless_scale: Option<f32>,
    /// See-through glass: translucent with `$surfaceprop` glass or an `$envmap`, or a `Refract` pane.
    pub glass: bool,
}

/// Least opacity of a glass pane in the view. Clean window textures carry an alpha near zero, and the game
/// makes them out by the cubemap reflection the view does not have.
pub const GLASS_MIN_ALPHA: f32 = 0.18;
/// Opacity of a `Refract` pane, which has no picture of its own.
const REFRACT_ALPHA: f32 = 0.3;

/// Frames a second of an AnimatedTexture that steps the base picture's frames.
pub fn parse_animation(proxies: &Node) -> Option<f32> {
    proxies.children().iter().filter(|p| p.key.eq_ignore_ascii_case("animatedtexture")).find_map(|p| {
        let var = p.get("animatedtexturevar")?;
        if !var.trim().eq_ignore_ascii_case("$basetexture") {
            return None;
        }
        p.get("animatedtextureframerate").and_then(|v| v.trim().parse::<f32>().ok()).filter(|f| *f > 0.0)
    })
}
/// The movement of `$basetexturetransform` the material's proxies make, in the forms the editor writes and the
/// usual hand-made ones: a scroll at a rate and angle, or a turn at a steady rate.
pub fn parse_motion(proxies: &Node) -> Option<[f32; 3]> {
    let num = |n: &Node, k: &str| n.get(k).and_then(|v| v.trim().parse::<f32>().ok());
    let is_base = |v: Option<&str>| v.is_some_and(|v| v.trim().eq_ignore_ascii_case("$basetexturetransform"));
    let mut m = [0.0f32; 3];
    for p in proxies.children() {
        if p.key.eq_ignore_ascii_case("texturescroll") && is_base(p.get("texturescrollvar")) {
            let rate = num(p, "texturescrollrate").unwrap_or(0.0);
            let angle = num(p, "texturescrollangle").unwrap_or(0.0).to_radians();
            m[0] += rate * angle.cos();
            m[1] += rate * angle.sin();
        }
        if p.key.eq_ignore_ascii_case("texturetransform") && is_base(p.get("resultvar")) {
            let Some(var) = p.get("rotatevar").map(|v| v.trim().to_ascii_lowercase()) else { continue };
            let ramp = proxies.children().iter().find(|r| r.key.eq_ignore_ascii_case("linearramp") && r.get("resultvar").is_some_and(|v| v.trim().eq_ignore_ascii_case(&var)));
            m[2] += ramp.and_then(|r| num(r, "rate")).unwrap_or(0.0);
        }
    }
    (m != [0.0; 3] && m.iter().all(|v| v.is_finite())).then_some(m)
}

/// Shaders the engine draws without lighting.
pub fn is_unlit(d: &MatDesc) -> bool {
    let s = d.shader.to_ascii_lowercase();
    d.additive || s.contains("unlit") || s.starts_with("sprite") || s == "sky" || s.contains("monitorscreen")
}

fn is_true(v: Option<&str>) -> bool {
    match v {
        Some(s) => {
            let s = s.trim();
            s == "1" || s.eq_ignore_ascii_case("true") || s.parse::<f32>().map(|f| f != 0.0).unwrap_or(false)
        }
        None => false,
    }
}

pub(crate) fn parse_color(v: &str) -> Option<[f32; 3]> {
    let t = v.trim();
    let (inner, div) = if let Some(s) = t.strip_prefix('[') {
        (s.trim_end_matches(']'), 1.0)
    } else if let Some(s) = t.strip_prefix('{') {
        (s.trim_end_matches('}'), 255.0)
    } else {
        (t, 1.0)
    };
    let p: Vec<f32> = inner.split_whitespace().filter_map(|x| x.parse().ok()).collect();
    match p.len() {
        1 => Some([p[0] / div; 3]),
        n if n >= 3 => Some([p[0] / div, p[1] / div, p[2] / div]),
        _ => None,
    }
}

const IDENT_XF: [f32; 6] = [1.0, 0.0, 0.0, 0.0, 1.0, 0.0];

fn parse_transform_matrix(v: &str) -> Option<[f32; 6]> {
    let num = |s: &str| s.parse::<f32>().ok().filter(|x| x.is_finite());
    let trimmed = v.trim();
    if let Some(inner) = trimmed.strip_prefix('[').and_then(|s| s.strip_suffix(']')) {
        let m: Vec<f32> = inner.split_whitespace().map(num).collect::<Option<Vec<_>>>()?;
        return (m.len() == 16).then(|| [m[0], m[1], m[3], m[4], m[5], m[7]]);
    }
    let toks: Vec<&str> = trimmed.split_whitespace().collect();
    let mut center = [0.5f32, 0.5];
    let mut scale = [1.0f32, 1.0];
    let mut rot = 0.0f32;
    let mut tr = [0.0f32, 0.0];
    let mut any = false;
    let mut i = 0;
    while i < toks.len() {
        let k = toks[i].to_ascii_lowercase();
        match k.as_str() {
            "center" if i + 2 < toks.len() => {
                center = [num(toks[i + 1])?, num(toks[i + 2])?];
                any = true;
                i += 3;
            }
            "scale" if i + 2 < toks.len() => {
                scale = [num(toks[i + 1])?, num(toks[i + 2])?];
                any = true;
                i += 3;
            }
            "rotate" if i + 1 < toks.len() => {
                rot = num(toks[i + 1])?;
                any = true;
                i += 2;
            }
            "translate" if i + 2 < toks.len() => {
                tr = [num(toks[i + 1])?, num(toks[i + 2])?];
                any = true;
                i += 3;
            }
            _ => i += 1,
        }
    }
    if !any {
        return None;
    }
    let (s, c) = rot.to_radians().sin_cos();
    let a = c * scale[0];
    let b = -s * scale[1];
    let cc = s * scale[0];
    let d = c * scale[1];
    let tx = center[0] - (a * center[0] + b * center[1]) + tr[0];
    let ty = center[1] - (cc * center[0] + d * center[1]) + tr[1];
    let xf = [a, b, tx, cc, d, ty];
    xf.iter().all(|x| x.is_finite()).then_some(xf)
}

pub fn parse_transform(v: &str) -> Option<[f32; 6]> {
    let m = parse_transform_matrix(v)?;
    if m.iter().zip(IDENT_XF.iter()).all(|(x, y)| (x - y).abs() < 1e-6) {
        return None;
    }
    Some(m)
}

/// True when `$bumptransform` is set and does not match `$basetexturetransform`.
pub(crate) fn transform_differs(val: Option<&str>, base_xf: Option<[f32; 6]>) -> bool {
    let Some(v) = val.map(str::trim).filter(|s| !s.is_empty()) else {
        return false;
    };
    let Some(m) = parse_transform_matrix(v) else {
        return true;
    };
    let base = base_xf.unwrap_or(IDENT_XF);
    m.iter().zip(base.iter()).any(|(x, y)| (x - y).abs() > 1e-4)
}

/// True when a separate `$envmapmask` transform does not match `$basetexturetransform`.
/// An omitted `$envmapmasktransform` is identity, so it differs whenever the base has a transform of its own.
fn mask_transform_differs(val: Option<&str>, base_xf: Option<[f32; 6]>) -> bool {
    match val.map(str::trim).filter(|s| !s.is_empty()) {
        None => base_xf.is_some(),
        Some(v) => {
            let Some(m) = parse_transform_matrix(v) else {
                return true;
            };
            let base = base_xf.unwrap_or(IDENT_XF);
            m.iter().zip(base.iter()).any(|(x, y)| (x - y).abs() > 1e-4)
        }
    }
}

/// True when a frame parameter selects a non-zero frame or an AnimatedTexture proxy animates it.
pub(crate) fn nonzero_frame(val: Option<&str>, proxies: Option<&Node>, var: &str) -> bool {
    if let Some(v) = val.map(str::trim).filter(|s| !s.is_empty()) {
        if v.parse::<f32>().map_or(true, |f| !f.is_finite() || f != 0.0) {
            return true;
        }
    }
    proxies.is_some_and(|pr| {
        pr.children().iter().any(|p| {
            p.key.eq_ignore_ascii_case("animatedtexture")
                && p.get("animatedtexturevar").is_some_and(|v| v.trim().eq_ignore_ascii_case(var))
        })
    })
}

/// Reads `materials/<name>.vmt` and follows `patch` includes, resolving DirectX blocks for this hardware.
fn load_vmt(vfs: &Vfs, path: &str, depth: u32) -> Option<(String, Vec<Node>)> {
    if depth > 8 {
        return None;
    }
    let bytes = vfs.read(path)?;
    let text = String::from_utf8_lossy(&bytes);
    let nodes = kv::parse(&text);
    let root = nodes.into_iter().find(|n| matches!(n.value, kv::Value::Block(_)))?;
    let shader = root.key.to_ascii_lowercase();
    if shader == "patch" {
        let inc = root.get("include")?;
        let (sh, mut params) = load_vmt(vfs, &vmt_path(inc), depth + 1)?;
        if let Some(b) = root.block("insert") {
            let ins = for_this_hardware(b.children().to_vec());
            merge(&mut params, &ins, true);
        }
        if let Some(b) = root.block("replace") {
            let rep = for_this_hardware(b.children().to_vec());
            merge(&mut params, &rep, false);
        }
        return Some((sh, params));
    }
    Some((shader, for_this_hardware(root.children().to_vec())))
}

/// The shader block with patches applied, DirectX blocks still as written.
fn load_raw(vfs: &Vfs, path: &str, depth: u32) -> Option<(String, Vec<Node>)> {
    load_raw_with(&|p| vfs.read(p), path, depth)
}

fn load_raw_with(read: &impl Fn(&str) -> Option<Vec<u8>>, path: &str, depth: u32) -> Option<(String, Vec<Node>)> {
    if depth > 8 {
        return None;
    }
    let bytes = read(path)?;
    let text = String::from_utf8_lossy(&bytes);
    let nodes = kv::parse(&text);
    let root = nodes.into_iter().find(|n| matches!(n.value, kv::Value::Block(_)))?;
    let shader = root.key.to_ascii_lowercase();
    if shader == "patch" {
        let inc = root.get("include")?;
        let (sh, mut params) = load_raw_with(read, &vmt_path(inc), depth + 1)?;
        apply_patch(&mut params, &root);
        return Some((sh, params));
    }
    Some((shader, root.children().to_vec()))
}

/// A patch as the game applies it: `insert` sets a key, adding it when missing; `replace` changes only keys the
/// included material has.
fn apply_patch(params: &mut Vec<Node>, patch: &Node) {
    if let Some(b) = patch.block("insert") {
        merge(params, b.children(), true);
    }
    if let Some(b) = patch.block("replace") {
        merge(params, b.children(), false);
    }
}

/// A block of a patch onto the material's: a block meets a block key by key (vbsp patches one line of a DirectX
/// block and leaves the rest), a line takes the place of the line.
fn merge(params: &mut Vec<Node>, with: &[Node], add: bool) {
    for n in with {
        let mut found = false;
        for p in params.iter_mut().filter(|p| p.key.eq_ignore_ascii_case(&n.key)) {
            found = true;
            match (&mut p.value, &n.value) {
                (kv::Value::Block(mine), kv::Value::Block(theirs)) => merge(mine, theirs, add),
                _ => *p = n.clone(),
            }
        }
        if !found && add {
            params.push(n.clone());
        }
    }
}

/// The DirectX level the editor draws as: today's cards run the dx9 path with shader model 2.0b and up.
const DX_LEVEL: u32 = 95;

/// Whether a block like `">=dx90_20b"` or `"<dx90"` applies at [`DX_LEVEL`]; None when the key is no such test.
fn dx_test(key: &str) -> Option<bool> {
    let k = key.trim().to_ascii_lowercase();
    let (op, rest) = ["<=", ">=", "==", "<", ">"].iter().find_map(|o| k.strip_prefix(o).map(|r| (*o, r))).unwrap_or(("==", k.as_str()));
    let digits = rest.strip_prefix("dx")?;
    let (num, b20) = match digits.strip_suffix("_20b") {
        Some(n) => (n, true),
        None => (digits, false),
    };
    let level: u32 = num.parse().ok()?;
    // dx90_20b sits between dx90 and dx95
    let level = if b20 { level + 2 } else { level };
    Some(match op {
        "<=" => DX_LEVEL <= level,
        ">=" => DX_LEVEL >= level,
        "<" => DX_LEVEL < level,
        ">" => DX_LEVEL > level,
        _ => DX_LEVEL == level,
    })
}

/// Parameters as the game reads them on this hardware: what a fitting DirectX block sets wins over the
/// plain ones, a later fitting block over an earlier one, blocks for other levels are dropped. Blocks
/// inside a fitting block are read the same way.
fn for_this_hardware(params: Vec<Node>) -> Vec<Node> {
    within(params, 0)
}

fn within(params: Vec<Node>, depth: u32) -> Vec<Node> {
    let mut plain = Vec::new();
    let mut over = Vec::new();
    for n in params {
        match (dx_test(&n.key), &n.value) {
            // no real material nests these more than a level or two
            (Some(true), kv::Value::Block(b)) if depth < 8 => over.extend(within(b.clone(), depth + 1)),
            (Some(_), kv::Value::Block(_)) => {}
            _ => plain.push(n),
        }
    }
    for n in over {
        plain.retain(|p| !p.key.eq_ignore_ascii_case(&n.key));
        plain.push(n);
    }
    plain
}

pub fn vmt_path(name: &str) -> String {
    let n = normalize(name);
    let n = n.strip_suffix(".vmt").unwrap_or(&n).to_string();
    if n.starts_with("materials/") { format!("{n}.vmt") } else { format!("materials/{n}.vmt") }
}

pub fn vtf_path(name: &str) -> String {
    let n = normalize(name);
    let n = n.strip_suffix(".vtf").unwrap_or(&n).to_string();
    if n.starts_with("materials/") { format!("{n}.vtf") } else { format!("materials/{n}.vtf") }
}

/// A material as the game reads it here: its shader and parameters, patches followed and DirectX blocks resolved.
pub fn expanded(vfs: &Vfs, name: &str) -> Option<(String, Vec<Node>)> {
    load_vmt(vfs, &vmt_path(name), 0)
}

/// Like [`expanded`], skipping the project's own overlay.
pub fn expanded_without_project(vfs: &Vfs, name: &str) -> Option<(String, Vec<Node>)> {
    load_raw_with(&|p| vfs.read_without_project(p), &vmt_path(name), 0).map(|(s, p)| (s, for_this_hardware(p)))
}

/// A material with its patches applied and its blocks for other DirectX levels kept: to be written out again.
pub fn as_written(vfs: &Vfs, name: &str) -> Option<(String, Vec<Node>)> {
    load_raw(vfs, &vmt_path(name), 0)
}

/// Like [`as_written`], skipping the project's own overlay.
pub fn as_written_without_project(vfs: &Vfs, name: &str) -> Option<(String, Vec<Node>)> {
    load_raw_with(&|p| vfs.read_without_project(p), &vmt_path(name), 0)
}

/// One parameter of a material, as written (patches and includes followed).
pub fn param(vfs: &Vfs, name: &str, key: &str) -> Option<String> {
    let (_, params) = load_vmt(vfs, &vmt_path(name), 0)?;
    params.iter().rev().find(|n| n.key.eq_ignore_ascii_case(key)).and_then(|n| n.str()).map(|s| s.to_string())
}

/// The shader (lower case) and the plain parameters of a material, patches followed; blocks (proxies) left out.
pub fn shader_params(vfs: &Vfs, name: &str) -> Option<(String, Vec<(String, String)>)> {
    let (shader, params) = load_vmt(vfs, &vmt_path(name), 0)?;
    Some((shader, params.iter().filter_map(|n| n.str().map(|v| (n.key.to_ascii_lowercase(), v.to_string()))).collect()))
}

pub fn resolve(vfs: &Vfs, name: &str) -> MatDesc {
    let path = vmt_path(name);
    let mut d = MatDesc { tint: [1.0; 3], alpha: 1.0, ..Default::default() };
    if !vfs.exists(&path) {
        return d;
    }
    d.found = true;
    let Some((shader, params)) = load_vmt(vfs, &path, 0) else {
        d.parse_failed = true;
        return d;
    };
    let get = |k: &str| {
        params
            .iter()
            .rev()
            .find(|n| n.key.eq_ignore_ascii_case(k))
            .and_then(|n| n.str())
    };
    d.shader = shader;
    d.base = get("$basetexture").filter(|s| !s.is_empty()).map(vtf_path);
    if d.shader.contains("worldvertextransition") || d.shader.contains("lightmapped_4wayblend") || d.shader == "pbr_brush" {
        d.base2 = get("$basetexture2").filter(|s| !s.is_empty()).map(vtf_path);
    }
    if d.shader.contains("worldvertextransition") && d.base2.is_some() {
        d.blendmod = get("$blendmodulatetexture").filter(|s| !s.trim().is_empty()).map(vtf_path);
        d.xfm = get("$blendmasktransform").and_then(parse_transform);
    }
    d.xf1 = get("$basetexturetransform").and_then(parse_transform);
    d.xf2 = get("$basetexturetransform2").and_then(parse_transform);
    d.seamless_scale = get("$seamless_scale").and_then(|v| v.trim().parse::<f32>().ok()).filter(|v| v.is_finite() && *v > 0.0);
    if d.shader == "unlittwotexture" {
        // base × texture2, as the sky room clouds are made; a TextureScroll proxy on the second sets its tiling
        d.base2 = get("$texture2").filter(|s| !s.is_empty()).map(vtf_path);
        d.multiply2 = true;
        let scroll = params.iter().rev().find(|n| n.key.eq_ignore_ascii_case("proxies")).and_then(|p| p.block("texturescroll"));
        let scale = scroll.filter(|s| s.get("texturescrollvar").is_some_and(|v| v.trim().eq_ignore_ascii_case("$texture2transform"))).and_then(|s| s.get("texturescale"));
        d.xf2 = get("$texture2transform").and_then(parse_transform).or_else(|| scale.and_then(|s| parse_transform(&format!("center .5 .5 scale {s} {s}"))));
    }
    if is_true(get("$alphatest")) {
        d.alphatest = Some(get("$alphatestreference").and_then(|v| v.trim().parse::<f32>().ok()).unwrap_or(0.5).clamp(0.01, 0.99));
    }
    d.translucent = is_true(get("$translucent"));
    d.additive = is_true(get("$additive"));
    d.nofog = is_true(get("$nofog"));
    if let Some(a) = get("$alpha").and_then(|v| v.trim().parse::<f32>().ok()) {
        if a < 1.0 {
            d.alpha = a.clamp(0.0, 1.0);
            d.translucent = true;
        }
    }
    let tint_key = if d.shader.contains("vertexlit") { "$color2" } else { "$color" };
    if let Some(c) = get(tint_key).and_then(parse_color) {
        d.tint = c;
    }
    if d.shader == "water" {
        // the water $basetexture is usually a flow or normal map; the fog colour is what reads as water
        d.base = None;
        d.translucent = true;
        d.alpha = 0.85;
        let fog = get("$fogcolor").and_then(parse_color).unwrap_or([0.05, 0.07, 0.08]);
        d.tint = [(fog[0] * 4.0).min(1.0), (fog[1] * 4.0).min(1.0), (fog[2] * 4.0).min(1.0)];
        return d;
    }
    // a camera's picture exists only in the game: the stand-in the game's own tools show for it
    let live = |p: &String| {
        let p = p.to_ascii_lowercase().replace('\\', "/");
        p == "materials/_rt_camera.vtf" || p == "materials/engine/camerarendertarget.vtf"
    };
    if d.base.as_ref().is_some_and(live) {
        d.base = get("%tooltexture").filter(|s| !s.is_empty()).map(vtf_path);
        d.base2 = None;
        d.multiply2 = false;
        d.xf2 = None;
        return d;
    }
    if d.shader == "lightmappedreflective" && d.base.is_none() {
        // a mirror draws what is in front of it, which the view cannot: a silvery sheen stands for it
        d.tint = [0.78, 0.84, 0.9];
        d.shine = 0.6;
        return d;
    }
    if d.shader == "refract" && d.base.is_none() {
        // the game bends what is behind it, which the view cannot: a pane tinted by $refracttint stands for it
        d.tint = get("$refracttint").and_then(parse_color).map(|c| c.map(|x| x.clamp(0.0, 1.0))).unwrap_or([0.85, 0.9, 0.95]);
        d.alpha = d.alpha.min(REFRACT_ALPHA);
        d.translucent = true;
        d.glass = true;
        d.shine = if get("$envmap").is_some_and(|v| !v.trim().is_empty()) {
            get("$envmaptint").and_then(parse_color).map_or(1.0, |t| ((t[0] + t[1] + t[2]) / 3.0).clamp(0.0, 1.0))
        } else {
            0.5
        };
        return d;
    }
    let wvt = d.shader.contains("worldvertextransition");
    let lit_brush = d.shader == "lightmappedgeneric" || wvt;
    let model_shader = d.shader.contains("vertexlit");
    let pbr_shader = d.shader == "pbr_brush" || d.shader == "pbr_model";
    let alpha_surface = d.translucent || d.alphatest.is_some();
    let proxies = params.iter().rev().find(|n| n.key.eq_ignore_ascii_case("proxies"));
    // The viewport samples relief at the base UV and frame 0; drop relief rather than misplace it.
    let bump_mismatch = transform_differs(get("$bumptransform"), d.xf1) || nonzero_frame(get("$bumpframe"), proxies, "$bumpframe");
    if (lit_brush || model_shader || pbr_shader) && !is_true(get("$ssbump")) && !bump_mismatch {
        let bump_key = get("$bumpmap")
            .filter(|s| !s.trim().is_empty())
            .or_else(|| get("$normalmap").filter(|s| !s.trim().is_empty()))
            .or_else(|| pbr_shader.then(|| get("$normaltexture").filter(|s| !s.trim().is_empty())).flatten());
        d.bump = bump_key.map(vtf_path);
    }
    // blend mode 0 is the plain «twice the detail» multiply; the others mix in ways the view does not copy
    let mode = get("$detailblendmode").and_then(|v| v.trim().parse::<i32>().ok()).unwrap_or(0);
    if let Some(t) = get("$detail").filter(|s| !s.trim().is_empty() && mode == 0) {
        let scale = get("$detailscale").and_then(|v| v.split_whitespace().next()?.trim_matches(['[', ']']).parse::<f32>().ok()).unwrap_or(4.0);
        let factor = get("$detailblendfactor").and_then(|v| v.trim().parse::<f32>().ok()).unwrap_or(1.0);
        d.detail = Some((vtf_path(t), scale.max(0.01), factor.clamp(0.0, 1.0)));
    }
    if get("$envmap").is_some_and(|v| !v.trim().is_empty()) {
        let t = get("$envmaptint").and_then(parse_color).unwrap_or([1.0; 3]);
        let mut s = ((t[0] + t[1] + t[2]) / 3.0).clamp(0.0, 1.0);
        let mask = if is_true(get("$normalmapalphaenvmapmask")) {
            if d.bump.is_some() {
                ShineMask::BumpAlpha
            } else {
                // Normal map unavailable or skipped: do not fall back to unmasked whole-surface shine.
                s = 0.0;
                ShineMask::None
            }
        } else if is_true(get("$basealphaenvmapmask")) {
            // Blends (WorldVertexTransition) and translucent/alpha-tested surfaces do not take shine from base alpha.
            // LightmappedGeneric and non-bumped VertexLitGeneric invert base alpha; bumped VertexLitGeneric uses it directly.
            if wvt || alpha_surface {
                s = 0.0;
                ShineMask::None
            } else if d.shader == "lightmappedgeneric" || (model_shader && d.bump.is_none()) {
                ShineMask::BaseAlphaInv
            } else {
                ShineMask::BaseAlpha
            }
        } else if let Some(m) = get("$envmapmask").filter(|v| !v.trim().is_empty()) {
            let mask_mismatch = mask_transform_differs(get("$envmapmasktransform"), d.xf1)
                || nonzero_frame(get("$envmapmaskframe"), proxies, "$envmapmaskframe");
            if mask_mismatch {
                s = 0.0;
                ShineMask::None
            } else {
                d.envmap_mask = Some(vtf_path(m));
                ShineMask::EnvmapMask
            }
        } else {
            ShineMask::None
        };
        d.shine = s;
        d.shine_mask = mask;
    }
    if model_shader && is_true(get("$phong")) {
        // Map Source's $phongboost (default 1) and $phongexponent (default 5) into the shader's 0..0.85 shine range:
        // boost saturates via boost/(boost+1.5) and exponent scales gloss via ln(exp)/4 clamped to 0.35..1.0.
        let boost = get("$phongboost").and_then(|v| v.trim().parse::<f32>().ok()).unwrap_or(1.0).max(0.0);
        let exp = get("$phongexponent").and_then(|v| v.trim().parse::<f32>().ok()).unwrap_or(5.0).max(1.0);
        let phong_shine = (0.7 * (boost / (boost + 1.5)) * (exp.ln() / 4.0).clamp(0.35, 1.0)).clamp(0.0, 0.85);
        let base_mask = is_true(get("$basemapalphaphongmask"));
        let mask_ok = if base_mask { !alpha_surface } else { !bump_mismatch };
        if phong_shine > d.shine && mask_ok {
            d.shine = phong_shine;
            d.envmap_mask = None;
            d.shine_mask = if base_mask {
                ShineMask::BaseAlpha
            } else if d.bump.is_some() {
                ShineMask::BumpAlpha
            } else {
                ShineMask::None
            };
        }
    }
    if pbr_shader && d.shine < PBR_DEFAULT_SHINE {
        d.shine = PBR_DEFAULT_SHINE;
        d.envmap_mask = None;
        d.shine_mask = ShineMask::None;
    }
    d.glass = d.translucent
        && !d.additive
        && (get("$surfaceprop").is_some_and(|s| s.to_ascii_lowercase().contains("glass")) || get("$envmap").is_some_and(|v| !v.trim().is_empty()));
    d.selfillum = lit_brush && is_true(get("$selfillum"));
    d.motion = proxies.and_then(parse_motion);
    d.anim_fps = proxies.and_then(parse_animation);
    d
}

/// The material lives in the map's project or a library pack: one the person made or brought.
pub fn is_own(vfs: &Vfs, name: &str) -> bool {
    // a recoloured variant is drawn the way its original is
    if let Some((src, _)) = crate::tone::split(name) {
        return is_own(vfs, &src);
    }
    let p = vmt_path(name);
    vfs.is_project(&p) || vfs.is_library(&p)
}

fn is_dx12_block(key: &str) -> bool {
    let k = key.trim();
    k.eq_ignore_ascii_case(">=dx120")
        || k.eq_ignore_ascii_case("==dx120")
        || k.eq_ignore_ascii_case("dx120")
        || k.eq_ignore_ascii_case(">=dx110")
}

/// Validates a VMT or VTF reference relative to `materials/` without allowing traversal or external paths.
pub(crate) fn safe_rel_ref(raw: &str, ext: &str) -> Option<String> {
    let t = raw.trim();
    if t.is_empty()
        || t.starts_with('/')
        || t.starts_with('\\')
        || t.contains(':')
        || t.chars().any(|c| c.is_control() || c == '"')
    {
        return None;
    }
    let n = t.replace('\\', "/").to_ascii_lowercase();
    let n = n.strip_prefix("materials/").unwrap_or(&n);
    let n = n.strip_suffix(ext).unwrap_or(n);
    if n.is_empty() || n.split('/').any(|seg| seg.is_empty() || seg == "." || seg == "..") {
        return None;
    }
    Some(n.to_string())
}

fn patch_changes_surface(patch: &Node) -> bool {
    const KEYS: [&str; 10] = [
        "$basetexture",
        "$basetexture2",
        "$basetexturetransform",
        "$basetexturetransform2",
        "$color",
        "$color2",
        "$alpha",
        "$translucent",
        "$alphatest",
        "$additive",
    ];
    ["insert", "replace"].into_iter().filter_map(|k| patch.block(k)).any(|b| {
        b.children()
            .iter()
            .any(|n| KEYS.iter().any(|k| n.key.eq_ignore_ascii_case(k)))
    })
}

fn patch_has_dx12_block(patch: &Node) -> bool {
    ["insert", "replace"].into_iter().filter_map(|k| patch.block(k)).any(|b| {
        b.children()
            .iter()
            .any(|n| matches!(n.value, kv::Value::Block(_)) && is_dx12_block(&n.key))
    })
}

/// Loads a VMT preserving DX blocks, following safe `Patch` includes with cycle and depth protection.
fn load_raw_dx12_safe(vfs: &Vfs, path: &str, visited: &mut Vec<String>) -> Option<(String, Vec<Node>)> {
    if visited.len() > 8 || visited.iter().any(|v| v == path) {
        return None;
    }
    visited.push(path.to_string());
    let bytes = vfs.read(path)?;
    let text = String::from_utf8_lossy(&bytes);
    let nodes = kv::parse(&text);
    let root = nodes.into_iter().find(|n| matches!(n.value, kv::Value::Block(_)))?;
    let shader = root.key.to_ascii_lowercase();
    if shader == "patch" {
        let inc = root.get("include")?;
        let inc_rel = safe_rel_ref(inc, ".vmt")?;
        let inc_path = format!("materials/{inc_rel}.vmt");
        let (sh, mut params) = load_raw_dx12_safe(vfs, &inc_path, visited)?;
        // A Patch overriding base textures/transforms/tint/alpha without its own DX12 branch must not
        // inherit a stale companion from the included material.
        if patch_changes_surface(&root) && !patch_has_dx12_block(&root) {
            params.retain(|n| !(matches!(n.value, kv::Value::Block(_)) && is_dx12_block(&n.key)));
        }
        apply_patch(&mut params, &root);
        return Some((sh, params));
    }
    Some((shader, root.children().to_vec()))
}

/// Loads a companion VMT for DX12 preview, resolving safe `Patch` includes with cycle protection.
fn load_vmt_dx12_safe(vfs: &Vfs, path: &str, visited: &mut Vec<String>) -> Option<(String, Vec<Node>)> {
    if visited.len() > 8 || visited.iter().any(|v| v == path) {
        return None;
    }
    visited.push(path.to_string());
    let bytes = vfs.read(path)?;
    let text = String::from_utf8_lossy(&bytes);
    let nodes = kv::parse(&text);
    let root = nodes.into_iter().find(|n| matches!(n.value, kv::Value::Block(_)))?;
    let shader = root.key.to_ascii_lowercase();
    if shader == "patch" {
        let inc = root.get("include")?;
        let inc_rel = safe_rel_ref(inc, ".vmt")?;
        let inc_path = format!("materials/{inc_rel}.vmt");
        let (sh, mut params) = load_vmt_dx12_safe(vfs, &inc_path, visited)?;
        if let Some(b) = root.block("insert") {
            let ins = for_this_hardware(b.children().to_vec());
            merge(&mut params, &ins, true);
        }
        if let Some(b) = root.block("replace") {
            let rep = for_this_hardware(b.children().to_vec());
            merge(&mut params, &rep, false);
        }
        return Some((sh, params));
    }
    Some((shader, for_this_hardware(root.children().to_vec())))
}

/// Safely resolved raw DX12 PBR source for a material before VTF validation.
pub(crate) struct Dx12RawCompanion {
    pub base_shader: String,
    pub companion: String,
    pub shader: String,
    pub params: Vec<Node>,
}

/// Resolves a material's DX12 PBR source (direct `PBR_Brush` / `PBR_Model`, or a single-hop
/// `>=DX120` / `==DX120` / `DX120` / `>=DX110` `$fallbackmaterial` from a lit stock shader),
/// following safe `Patch` includes with cycle/depth protection and dropping stale inherited DX12
/// blocks when a `Patch` overrides surface keys without its own DX12 branch.
pub(crate) fn load_dx12_companion(vfs: &Vfs, name: &str) -> Option<Dx12RawCompanion> {
    let self_norm = safe_rel_ref(name, ".vmt")?;
    let self_path = format!("materials/{self_norm}.vmt");
    let mut visited = Vec::new();
    let (base_shader, raw) = load_raw_dx12_safe(vfs, &self_path, &mut visited)?;

    let (companion, shader, params) = if base_shader == "pbr_brush" || base_shader == "pbr_model" {
        let (sh, params) = load_vmt_dx12_safe(vfs, &self_path, &mut Vec::new())?;
        (self_norm, sh, params)
    } else if base_shader == "lightmappedgeneric"
        || base_shader.starts_with("lightmappedgeneric_")
        || base_shader.contains("worldvertextransition")
        || base_shader.contains("vertexlit")
    {
        let fallback_raw = raw
            .iter()
            .rev()
            .filter(|n| matches!(n.value, kv::Value::Block(_)) && is_dx12_block(&n.key))
            .find_map(|b| {
                b.children()
                    .iter()
                    .rev()
                    .find(|c| c.key.eq_ignore_ascii_case("$fallbackmaterial"))
                    .and_then(|c| c.str())
            })?;
        let fallback = safe_rel_ref(fallback_raw, ".vmt")?;
        if fallback == self_norm {
            return None;
        }
        let fb_path = format!("materials/{fallback}.vmt");
        let (sh, params) = load_vmt_dx12_safe(vfs, &fb_path, &mut visited)?;
        if sh != "pbr_brush" && sh != "pbr_model" {
            return None;
        }
        (fallback, sh, params)
    } else {
        return None;
    };

    Some(Dx12RawCompanion { base_shader, companion, shader, params })
}

fn parse_dx12_parallax_enabled(val: Option<&str>) -> bool {
    let Some(s) = val.map(str::trim).filter(|s| !s.is_empty()) else {
        return false;
    };
    if s.eq_ignore_ascii_case("true") {
        return true;
    }
    if s.eq_ignore_ascii_case("false") {
        return false;
    }
    s.parse::<f32>().ok().is_some_and(|v| v.is_finite() && v == 1.0)
}

pub(crate) fn parse_dx12_parallax_controls(
    parallax: Option<&str>,
    depth: Option<&str>,
    center: Option<&str>,
) -> Option<Dx12Parallax> {
    if !parse_dx12_parallax_enabled(parallax) {
        return None;
    }
    let depth = match depth {
        None => DEFAULT_DX12_PARALLAX_DEPTH,
        Some(raw) => {
            let v = raw.trim().parse::<f32>().ok()?;
            if !v.is_finite() || v <= 0.0 || v > MAX_DX12_PARALLAX_DEPTH {
                return None;
            }
            v
        }
    };
    let center = match center {
        None => DEFAULT_DX12_PARALLAX_CENTER,
        Some(raw) => {
            let v = raw.trim().parse::<f32>().ok()?;
            if !v.is_finite() || !(0.0..=1.0).contains(&v) {
                return None;
            }
            v
        }
    };
    Some(Dx12Parallax { depth, center })
}

/// Resolves an editor-only DX12-mod PBR preview branch when the material is directly `PBR_Brush` / `PBR_Model`
/// or a lit stock shader with a safe `>=DX120` / `==DX120` / `>=DX110` `$fallbackmaterial` pointing to one.
/// Fails closed (`None`) on missing companions, unsupported shaders, unsafe paths, cycles, broken includes,
/// or missing required VTF files so callers keep the ordinary appearance.
pub fn resolve_dx12(vfs: &Vfs, name: &str) -> Option<Dx12MatDesc> {
    let Dx12RawCompanion { base_shader, companion, shader, params } = load_dx12_companion(vfs, name)?;
    let expect_blend = base_shader.contains("worldvertextransition");

    let get = |k: &str| {
        params
            .iter()
            .rev()
            .find(|n| n.key.eq_ignore_ascii_case(k))
            .and_then(|n| n.str())
    };
    if is_true(get("$additive")) {
        return None;
    }

    let is_live_rt = |rel: &str| rel == "_rt_camera" || rel == "engine/camerarendertarget";
    let base_rel = safe_rel_ref(get("$basetexture")?, ".vtf")?;
    if is_live_rt(&base_rel) {
        return None;
    }
    let base = format!("materials/{base_rel}.vtf");
    if !vfs.exists(&base) {
        return None;
    }

    let base2 = if shader == "pbr_brush" {
        match get("$basetexture2").map(str::trim).filter(|s| !s.is_empty()) {
            Some(v) => {
                let rel = safe_rel_ref(v, ".vtf")?;
                if is_live_rt(&rel) {
                    return None;
                }
                let p = format!("materials/{rel}.vtf");
                if !vfs.exists(&p) {
                    return None;
                }
                Some(p)
            }
            None => None,
        }
    } else {
        None
    };
    if expect_blend && base2.is_none() {
        return None;
    }

    let xf1 = get("$basetexturetransform").and_then(parse_transform);
    let xf2 = base2.as_ref().and_then(|_| get("$basetexturetransform2").and_then(parse_transform));

    let alphatest = is_true(get("$alphatest")).then(|| {
        get("$alphatestreference")
            .and_then(|v| v.trim().parse::<f32>().ok())
            .unwrap_or(0.5)
            .clamp(0.01, 0.99)
    });
    let mut translucent = is_true(get("$translucent"));
    let nofog = is_true(get("$nofog"));
    let mut alpha = 1.0f32;
    if let Some(a) = get("$alpha").and_then(|v| v.trim().parse::<f32>().ok()) {
        if a < 1.0 {
            alpha = a.clamp(0.0, 1.0);
            translucent = true;
        }
    }
    let tint = if shader == "pbr_model" {
        get("$color2").or_else(|| get("$color")).and_then(parse_color).unwrap_or([1.0; 3])
    } else {
        get("$color").and_then(parse_color).unwrap_or([1.0; 3])
    };

    let proxies = params.iter().rev().find(|n| n.key.eq_ignore_ascii_case("proxies"));
    let ssbump = is_true(get("$ssbump"));
    let bump1_mismatch = transform_differs(get("$bumptransform"), xf1) || nonzero_frame(get("$bumpframe"), proxies, "$bumpframe");
    let bump = if !ssbump && !bump1_mismatch {
        let raw_b = get("$bumpmap")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| get("$normalmap").map(str::trim).filter(|s| !s.is_empty()))
            .or_else(|| get("$normaltexture").map(str::trim).filter(|s| !s.is_empty()));
        match raw_b {
            Some(v) => {
                let rel = safe_rel_ref(v, ".vtf")?;
                let p = format!("materials/{rel}.vtf");
                if !vfs.exists(&p) {
                    return None;
                }
                Some(p)
            }
            None => None,
        }
    } else {
        None
    };

    let bump2_mismatch = transform_differs(get("$bumptransform2"), xf2) || nonzero_frame(get("$bumpframe2"), proxies, "$bumpframe2");
    let bump2 = if base2.is_some() && !ssbump && !bump2_mismatch {
        let raw_b2 = get("$bumpmap2")
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .or_else(|| get("$normalmap2").map(str::trim).filter(|s| !s.is_empty()))
            .or_else(|| get("$normaltexture2").map(str::trim).filter(|s| !s.is_empty()));
        match raw_b2 {
            Some(v) => {
                let rel = safe_rel_ref(v, ".vtf")?;
                let p = format!("materials/{rel}.vtf");
                if !vfs.exists(&p) {
                    return None;
                }
                Some(p)
            }
            None => None,
        }
    } else {
        None
    };

    let read_mrao = |key: &str| -> Option<Option<String>> {
        let Some(v) = get(key).map(str::trim).filter(|s| !s.is_empty()) else {
            return Some(None);
        };
        let rel = safe_rel_ref(v, ".vtf")?;
        if rel.eq_ignore_ascii_case(DEFAULT_MRAO) {
            return Some(None);
        }
        let p = format!("materials/{rel}.vtf");
        if !vfs.exists(&p) {
            return None;
        }
        Some(Some(p))
    };
    let mrao = read_mrao("$mraotexture")?;
    let mrao2 = if base2.is_some() { read_mrao("$mraotexture2")? } else { None };

    let has_nonempty = |k: &str| get(k).map(str::trim).is_some_and(|s| !s.is_empty());
    let has_multilayer_keys = base2.is_some()
        || [
            "$basetexture2",
            "$basetexture3",
            "$basetexture4",
            "$bumpmap2",
            "$bumpmap3",
            "$bumpmap4",
            "$normalmap2",
            "$normaltexture2",
            "$mraotexture2",
            "$mraotexture3",
            "$mraotexture4",
            "$basetexturetransform2",
            "$basetexturetransform3",
            "$basetexturetransform4",
            "$bumptransform2",
            "$bumptransform3",
            "$bumptransform4",
        ]
        .iter()
        .any(|k| has_nonempty(k));

    let xf1_valid_for_parallax = match get("$basetexturetransform").map(str::trim).filter(|s| !s.is_empty()) {
        None => true,
        Some(raw) => parse_transform_matrix(raw).is_some_and(|m| {
            let det = m[0] * m[4] - m[1] * m[3];
            det.is_finite() && det.abs() > 1e-6
        }),
    };

    let xf2_valid_for_parallax = match get("$basetexturetransform2").map(str::trim).filter(|s| !s.is_empty()) {
        None => true,
        Some(raw) => parse_transform_matrix(raw).is_some_and(|m| {
            let det = m[0] * m[4] - m[1] * m[3];
            det.is_finite() && det.abs() > 1e-6
        }),
    };

    // `sfx` is "" for layer 1 and "2" for layer 2
    let bump_animated_proxy = |sfx: &str| {
        let is = |v: &str, key: &str| {
            v.len() == key.len() + sfx.len()
                && v.get(..key.len()).is_some_and(|h| h.eq_ignore_ascii_case(key))
                && v.get(key.len()..) == Some(sfx)
        };
        proxies.is_some_and(|pr| {
            pr.children().iter().any(|p| {
                if p.key.eq_ignore_ascii_case("animatedtexture") {
                    let target_var = p.get("animatedtexturevar").map(str::trim);
                    let frame_var = p.get("animatedtextureframenumvar").map(str::trim);
                    target_var.is_some_and(|v| {
                        is(v, "$bumpmap") || is(v, "$normalmap") || is(v, "$normaltexture") || is(v, "$bumpframe")
                    }) || frame_var.is_some_and(|v| is(v, "$bumpframe"))
                } else if p.key.eq_ignore_ascii_case("texturescroll") {
                    p.get("texturescrollvar").map(str::trim).is_some_and(|v| is(v, "$bumptransform"))
                } else if p.key.eq_ignore_ascii_case("texturetransform") {
                    p.get("resultvar").map(str::trim).is_some_and(|v| is(v, "$bumptransform"))
                } else {
                    false
                }
            })
        })
    };

    let alpha_raw_ok = match get("$alpha").map(str::trim).filter(|s| !s.is_empty()) {
        None => true,
        Some(raw) => raw.parse::<f32>().ok().is_some_and(|a| a.is_finite() && a >= 1.0),
    };

    // The game's PBR_Brush keeps $parallax on its two-layer pixel shader and drops it only for the four-way blend,
    // so a blend of two layers is eligible; stray layer-2 keys without $basetexture2 keep the old flat look.
    let has_layer34_keys = [
        "$basetexture3",
        "$basetexture4",
        "$bumpmap3",
        "$bumpmap4",
        "$mraotexture3",
        "$mraotexture4",
        "$basetexturetransform3",
        "$basetexturetransform4",
        "$bumptransform3",
        "$bumptransform4",
    ]
    .iter()
    .any(|k| has_nonempty(k));
    let layers_ok = if base2.is_some() { !has_layer34_keys } else { !has_multilayer_keys };
    let varying_height = |path: Option<&str>| {
        path.is_some_and(|p| vfs.read(p).is_some_and(|bytes| crate::texture::has_varying_height_alpha(&bytes)))
    };
    let opaque_ok = !translucent && alphatest.is_none() && alpha >= 1.0 && alpha_raw_ok && !ssbump;
    let (parallax, parallax_layers) = if layers_ok && opaque_ok {
        let controls = parse_dx12_parallax_controls(get("$parallax"), get("$parallaxdepth"), get("$parallaxcenter"));
        let layers = if controls.is_some() {
            [
                !bump1_mismatch && !bump_animated_proxy("") && xf1_valid_for_parallax && varying_height(bump.as_deref()),
                base2.is_some()
                    && !bump_animated_proxy("2")
                    && xf2_valid_for_parallax
                    && varying_height(bump2.as_deref()),
            ]
        } else {
            [false; 2]
        };
        match controls {
            Some(c) if layers.iter().any(|&l| l) => (Some(c), layers),
            _ => (None, [false; 2]),
        }
    } else {
        (None, [false; 2])
    };

    Some(Dx12MatDesc {
        companion,
        shader,
        base,
        base2,
        xf1,
        xf2,
        alphatest,
        translucent,
        nofog,
        tint,
        alpha,
        bump,
        bump2,
        mrao,
        mrao2,
        parallax,
        parallax_layers,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_directx_level_block_gives_the_base_texture() {
        let text = "\"VertexLitGeneric\"\n{\n\t\"$bumpmap\" \"a_normal\"\n\t\">=dx90_20b\"\n\t{\n\t\t\"$baseTexture\" \"Models/a_noalpha\"\n\t}\n\t\"<dx90_20b\"\n\t{\n\t\t\"$baseTexture\" \"Models/a_sheet\"\n\t}\n\t\"dx80\"\n\t{\n\t\t\"$bumpmap\" \"\"\n\t}\n}\n";
        let root = kv::parse(text).into_iter().find(|n| matches!(n.value, kv::Value::Block(_))).unwrap();
        let p = for_this_hardware(root.children().to_vec());
        let get = |k: &str| p.iter().rev().find(|n| n.key.eq_ignore_ascii_case(k)).and_then(|n| n.str()).map(str::to_string);
        assert_eq!(get("$basetexture").as_deref(), Some("Models/a_noalpha"));
        assert_eq!(get("$bumpmap").as_deref(), Some("a_normal"));
        assert_eq!((dx_test(">=dx90"), dx_test("<dx90"), dx_test("dx95"), dx_test("$color")), (Some(true), Some(false), Some(true), None));
    }

    #[test]
    fn a_patch_inserts_and_replaces_as_the_game_does() {
        let mut params = kv::parse("\"LightmappedGeneric\" { \"$basetexture\" \"a\" \"$envmap\" \"env_cubemap\" }")[0].children().to_vec();
        let patch = kv::parse("\"patch\" { \"include\" \"materials/x.vmt\" \"insert\" { \"$envmaptint\" \".5 .5 .5\" } \"replace\" { \"$envmap\" \"maps/m/c\" \"$bumpmap\" \"a_normal\" } }");
        apply_patch(&mut params, &patch[0]);
        assert_eq!(value(&params, "$envmaptint").as_deref(), Some(".5 .5 .5"));
        assert_eq!(value(&params, "$envmap").as_deref(), Some("maps/m/c"));
        // replace changes only what the included material has
        assert_eq!(value(&params, "$bumpmap"), None);
        // one line of a DirectX block patched, its other lines kept
        let mut params = kv::parse("\"LightmappedGeneric\" { \">=dx90\" { \"$envmap\" \"env_cubemap\" \"$detail\" \"d\" } }")[0].children().to_vec();
        let patch = kv::parse("\"patch\" { \"replace\" { \">=dx90\" { \"$envmap\" \"maps/m/c\" } } }");
        apply_patch(&mut params, &patch[0]);
        let b = params.iter().find(|n| n.key == ">=dx90").unwrap();
        assert_eq!((b.get("$envmap"), b.get("$detail")), (Some("maps/m/c"), Some("d")));
    }

    fn read(text: &str) -> Vec<Node> {
        let root = kv::parse(text).into_iter().find(|n| matches!(n.value, kv::Value::Block(_))).unwrap();
        for_this_hardware(root.children().to_vec())
    }

    fn value(p: &[Node], k: &str) -> Option<String> {
        p.iter().rev().find(|n| n.key.eq_ignore_ascii_case(k)).and_then(|n| n.str()).map(str::to_string)
    }

    #[test]
    fn directx_blocks_inside_a_fitting_block_are_read_too() {
        let p = read("\"VertexLitGeneric\"\n{\n\t\"$basetexture\" \"plain\"\n\t\">=dx90\"\n\t{\n\t\t\"$envmap\" \"env_cubemap\"\n\t\t\">=dx90_20b\"\n\t\t{\n\t\t\t\"$basetexture\" \"deep\"\n\t\t\t\"<dx95\"\n\t\t\t{\n\t\t\t\t\"$basetexture\" \"too_old\"\n\t\t\t}\n\t\t}\n\t}\n}\n");
        assert_eq!(value(&p, "$basetexture").as_deref(), Some("deep"));
        assert_eq!(value(&p, "$envmap").as_deref(), Some("env_cubemap"));
        // no block is left over for the shader to stumble on
        assert!(p.iter().all(|n| dx_test(&n.key).is_none()));
    }

    #[test]
    fn of_several_fitting_blocks_the_later_one_wins() {
        let p = read("\"LightmappedGeneric\"\n{\n\t\"$basetexture\" \"plain\"\n\t\"$surfaceprop\" \"metal\"\n\t\">=dx80\"\n\t{\n\t\t\"$basetexture\" \"first\"\n\t\t\"$detail\" \"d1\"\n\t}\n\t\"dx95\"\n\t{\n\t\t\"$BaseTexture\" \"second\"\n\t}\n}\n");
        assert_eq!(value(&p, "$basetexture").as_deref(), Some("second"));
        assert_eq!(value(&p, "$detail").as_deref(), Some("d1"));
        assert_eq!(value(&p, "$surfaceprop").as_deref(), Some("metal"));
        assert_eq!(p.iter().filter(|n| n.key.eq_ignore_ascii_case("$basetexture")).count(), 1);
    }

    #[test]
    fn blocks_for_older_or_newer_cards_change_nothing() {
        // each pair is a test and its opposite, as materials write them; case does not matter
        let p = read("\"VertexLitGeneric\"\n{\n\t\"$basetexture\" \"plain\"\n\t\"<dx90\"\n\t{\n\t\t\"$basetexture\" \"dx8\"\n\t}\n\t\"<DX90_20B\"\n\t{\n\t\t\"$basetexture\" \"sm2\"\n\t}\n\t\">dx95\"\n\t{\n\t\t\"$basetexture\" \"future\"\n\t}\n\t\"DX80\"\n\t{\n\t\t\"$bumpmap\" \"\"\n\t}\n\t\">=DX90_20B\"\n\t{\n\t\t\"$phong\" \"1\"\n\t}\n}\n");
        assert_eq!(value(&p, "$basetexture").as_deref(), Some("plain"));
        assert_eq!(value(&p, "$bumpmap"), None);
        assert_eq!(value(&p, "$phong").as_deref(), Some("1"));
        assert_eq!((dx_test("<=DX95"), dx_test(">Dx90"), dx_test(" >=dx90_20b "), dx_test("dx9x")), (Some(true), Some(true), Some(true), None));
    }

    #[test]
    fn parse_transform_supports_keywords_and_4x4_matrix() {
        assert_eq!(parse_transform("center .5 .5 scale 1 1 rotate 0 translate 0 0"), None);
        assert_eq!(parse_transform("[1 0 0 0 0 1 0 0 0 0 1 0 0 0 0 1]"), None);
        let s = parse_transform("scale 2 0.5").unwrap();
        assert!((s[0] - 2.0).abs() < 1e-6 && (s[4] - 0.5).abs() < 1e-6);
        assert!((s[2] + 0.5).abs() < 1e-6 && (s[5] - 0.25).abs() < 1e-6);
        let m = parse_transform("[ 2 0 0 0.25  0 0.5 0 -0.1  0 0 1 0  0 0 0 1 ]").unwrap();
        assert_eq!(m, [2.0, 0.0, 0.25, 0.0, 0.5, -0.1]);
    }

    #[test]
    fn patch_inherits_and_overrides_dx9_basetexture_and_transform() {
        use std::sync::atomic::{AtomicU64, Ordering};
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!("wf_mat_patch_{}_{}", std::process::id(), SEQ.fetch_add(1, Ordering::Relaxed)));
        let mats = dir.join("materials").join("test");
        std::fs::create_dir_all(&mats).unwrap();
        std::fs::write(
            mats.join("base.vmt"),
            "\"LightmappedGeneric\"\n{\n\t\"$basetexture\" \"test/fallback\"\n\t\">=dx90\"\n\t{\n\t\t\"$basetexture\" \"test/dx9_tex\"\n\t\t\"$basetexturetransform\" \"center .5 .5 scale 1 1 rotate 0 translate 0 0\"\n\t\t\"$envmap\" \"env_cubemap\"\n\t}\n}\n",
        )
        .unwrap();
        // include without materials/ and .vmt; top-level insert/replace must win over base's >=dx90 block
        std::fs::write(
            mats.join("patched_insert.vmt"),
            "\"Patch\"\n{\n\t\"include\" \"test/base\"\n\t\"insert\"\n\t{\n\t\t\"$basetexture\" \"test/override_tex\"\n\t\t\"$basetexturetransform\" \"center .5 .5 scale 2 2 rotate 0 translate 0 0\"\n\t}\n}\n",
        )
        .unwrap();
        std::fs::write(
            mats.join("patched_replace.vmt"),
            "\"Patch\"\n{\n\t\"include\" \"materials/test/base.vmt\"\n\t\"replace\"\n\t{\n\t\t\"$basetexture\" \"test/replaced_tex\"\n\t\t\">=dx90\"\n\t\t{\n\t\t\t\"$envmap\" \"maps/m/c\"\n\t\t}\n\t}\n}\n",
        )
        .unwrap();
        std::fs::write(
            mats.join("wvt_seamless.vmt"),
            "\"WorldVertexTransition\"\n{\n\t\"$basetexture\" \"test/a\"\n\t\"$basetexture2\" \"test/b\"\n\t\"$basetexturetransform\" \"[2 0 0 0 0 2 0 0 0 0 1 0 0 0 0 1]\"\n\t\"$basetexturetransform2\" \"center .5 .5 scale 0.5 0.5 rotate 0 translate 0 0\"\n\t\"$seamless_scale\" \"0.005\"\n}\n",
        )
        .unwrap();
        let vfs = Vfs::build(&[crate::vfs::Source::Folder(dir.clone())]);

        let d_ins = resolve(&vfs, "test/patched_insert");
        assert!(d_ins.found && !d_ins.parse_failed);
        assert_eq!(d_ins.base.as_deref(), Some("materials/test/override_tex.vtf"));
        let xf = d_ins.xf1.expect("patch insert transform must win over base >=dx90");
        assert!((xf[0] - 2.0).abs() < 1e-6 && (xf[4] - 2.0).abs() < 1e-6);

        let d_rep = resolve(&vfs, "test/patched_replace");
        assert!(d_rep.found && !d_rep.parse_failed);
        assert_eq!(d_rep.base.as_deref(), Some("materials/test/replaced_tex.vtf"));
        assert_eq!(param(&vfs, "test/patched_replace", "$envmap").as_deref(), Some("maps/m/c"));

        let d_wvt = resolve(&vfs, "test/wvt_seamless");
        assert_eq!(d_wvt.base.as_deref(), Some("materials/test/a.vtf"));
        assert_eq!(d_wvt.base2.as_deref(), Some("materials/test/b.vtf"));
        assert_eq!(d_wvt.xf1, Some([2.0, 0.0, 0.0, 0.0, 2.0, 0.0]));
        assert!((d_wvt.xf2.unwrap()[0] - 0.5).abs() < 1e-6);
        assert_eq!(d_wvt.seamless_scale, Some(0.005));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dx110_and_dx120_mod_blocks_are_ignored_as_in_stock_game() {
        let p = read(
            "\"LightmappedGeneric\"\n{\n\
            \t\"$basetexture\" \"my/brick\"\n\
            \t\"$bumpmap\" \"my/brick_normal\"\n\
            \t\">=DX120\"\n\t{\n\t\t\"$fallbackmaterial\" \"my/brick_pbr\"\n\t\t\"$basetexture\" \"my/wrong\"\n\t}\n\
            \t\"==DX120\"\n\t{\n\t\t\"$basetexture\" \"my/wrong2\"\n\t}\n\
            \t\">=DX110\"\n\t{\n\t\t\"$basetexture\" \"my/wrong3\"\n\t}\n\
            }\n",
        );
        assert_eq!(value(&p, "$basetexture").as_deref(), Some("my/brick"));
        assert_eq!(value(&p, "$bumpmap").as_deref(), Some("my/brick_normal"));
        assert_eq!(value(&p, "$fallbackmaterial"), None);
        assert_eq!((dx_test("==DX120"), dx_test(">=DX120"), dx_test(">=DX110")), (Some(false), Some(false), Some(false)));
        assert!(p.iter().all(|n| dx_test(&n.key).is_none()));
    }

    #[test]
    fn patch_load_raw_with_uses_closure_and_vmt_path_for_includes() {
        let base_vmt = "\"LightmappedGeneric\"\n{\n\t\"$basetexture\" \"test/base\"\n\t\">=dx90\"\n\t{\n\t\t\"$envmap\" \"env_cubemap\"\n\t}\n\t\">=DX120\"\n\t{\n\t\t\"$fallbackmaterial\" \"test/base_pbr\"\n\t}\n}\n";
        let patch_vmt = "\"Patch\"\n{\n\t\"include\" \"test/base\"\n\t\"insert\"\n\t{\n\t\t\"$surfaceprop\" \"brick\"\n\t}\n\t\"replace\"\n\t{\n\t\t\">=dx90\"\n\t\t{\n\t\t\t\"$envmap\" \"maps/m/c\"\n\t\t}\n\t}\n}\n";
        let (sh, raw) = load_raw_with(
            &|p| match p {
                "materials/test/child.vmt" => Some(patch_vmt.as_bytes().to_vec()),
                "materials/test/base.vmt" => Some(base_vmt.as_bytes().to_vec()),
                _ => None,
            },
            "materials/test/child.vmt",
            0,
        )
        .expect("patch include must resolve via vmt_path through the same read closure");
        assert_eq!(sh, "lightmappedgeneric");
        assert_eq!(value(&raw, "$basetexture").as_deref(), Some("test/base"));
        assert_eq!(value(&raw, "$surfaceprop").as_deref(), Some("brick"));
        let dx90 = raw.iter().find(|n| n.key.eq_ignore_ascii_case(">=dx90")).unwrap();
        assert_eq!(dx90.get("$envmap"), Some("maps/m/c"));
        let dx120 = raw.iter().find(|n| n.key.eq_ignore_ascii_case(">=dx120")).unwrap();
        assert_eq!(dx120.get("$fallbackmaterial"), Some("test/base_pbr"));

        use std::sync::atomic::{AtomicU64, Ordering};
        static SEQ: AtomicU64 = AtomicU64::new(0);
        let dir = std::env::temp_dir().join(format!("wf_mat_patch_noproj_{}_{}", std::process::id(), SEQ.fetch_add(1, Ordering::Relaxed)));
        let game = dir.join("game");
        let proj = dir.join("proj");
        std::fs::create_dir_all(game.join("materials/test")).unwrap();
        std::fs::create_dir_all(proj.join("materials/test")).unwrap();
        std::fs::write(game.join("materials/test/base.vmt"), base_vmt).unwrap();
        std::fs::write(game.join("materials/test/child.vmt"), patch_vmt).unwrap();
        std::fs::write(
            proj.join("materials/test/base.vmt"),
            "\"LightmappedGeneric\"\n{\n\t\"$basetexture\" \"proj/override\"\n}\n",
        )
        .unwrap();

        let vfs = Vfs::build(&[crate::vfs::Source::Folder(game)]);
        vfs.set_project(Some(proj));

        let (_, with_proj) = as_written(&vfs, "test/child").unwrap();
        assert_eq!(value(&with_proj, "$basetexture").as_deref(), Some("proj/override"));

        let (_, without_proj) = as_written_without_project(&vfs, "test/child").unwrap();
        assert_eq!(value(&without_proj, "$basetexture").as_deref(), Some("test/base"));
        assert_eq!(value(&without_proj, "$surfaceprop").as_deref(), Some("brick"));
        assert_eq!(
            without_proj.iter().find(|n| n.key.eq_ignore_ascii_case(">=dx120")).and_then(|n| n.get("$fallbackmaterial")),
            Some("test/base_pbr")
        );

        let (_, exp_without_proj) = expanded_without_project(&vfs, "test/child").unwrap();
        assert_eq!(value(&exp_without_proj, "$basetexture").as_deref(), Some("test/base"));
        assert_eq!(value(&exp_without_proj, "$envmap").as_deref(), Some("maps/m/c"));
        assert!(exp_without_proj.iter().all(|n| dx_test(&n.key).is_none()));

        let _ = std::fs::remove_dir_all(&dir);
    }

    fn resolve_vmt(vmt: &str) -> MatDesc {
        use std::sync::atomic::{AtomicU64, Ordering};
        static SEQ: AtomicU64 = AtomicU64::new(1);
        let id = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("rh_mat_test_{}_{}", std::process::id(), id));
        let mats = dir.join("materials");
        std::fs::create_dir_all(&mats).unwrap();
        std::fs::write(mats.join("sample.vmt"), vmt).unwrap();
        let vfs = Vfs::build(&[crate::vfs::Source::Folder(dir.clone())]);
        let desc = resolve(&vfs, "sample");
        let _ = std::fs::remove_dir_all(&dir);
        desc
    }

    #[test]
    fn blend_reads_its_joint_mask() {
        let d = resolve_vmt("\"WorldVertexTransition\"\n{\n\t\"$basetexture\" \"m/a\"\n\t\"$basetexture2\" \"m/b\"\n\t\"$blendmodulatetexture\" \"rh_m/seams_a_4_a1b2c3\"\n\t\"$blendmasktransform\" \"center .5 .5 scale 2 2 rotate 0 translate 0 0\"\n}\n");
        assert_eq!(d.blendmod.as_deref(), Some("materials/rh_m/seams_a_4_a1b2c3.vtf"));
        assert!(d.xfm.is_some_and(|x| (x[0] - 2.0).abs() < 1e-6));
        let plain = resolve_vmt("\"LightmappedGeneric\"\n{\n\t\"$basetexture\" \"m/a\"\n\t\"$blendmodulatetexture\" \"rh_m/x\"\n}\n");
        assert!(plain.blendmod.is_none(), "only a two-texture blend has one");
    }

    #[test]
    fn brush_bump_reads_normalmap_synonym_and_skips_ssbump() {
        let a = resolve_vmt("\"LightmappedGeneric\" { \"$basetexture\" \"brick/a\" \"$bumpmap\" \"brick/a_n\" }");
        assert_eq!(a.bump.as_deref(), Some("materials/brick/a_n.vtf"));

        let b = resolve_vmt("\"LightmappedGeneric\" { \"$basetexture\" \"brick/b\" \"$normalmap\" \"brick/b_n\" }");
        assert_eq!(b.bump.as_deref(), Some("materials/brick/b_n.vtf"));

        let c = resolve_vmt("\"LightmappedGeneric\" { \"$basetexture\" \"brick/c\" \"$bumpmap\" \"brick/c_n\" \"$ssbump\" \"1\" }");
        assert_eq!(c.bump, None);
    }

    #[test]
    fn model_shader_reads_bump_and_approximates_phong_shine() {
        let a = resolve_vmt("\"VertexLitGeneric\" { \"$basetexture\" \"models/a\" \"$bumpmap\" \"models/a_n\" \"$phong\" \"1\" \"$phongboost\" \"2\" \"$phongexponent\" \"30\" }");
        assert_eq!(a.bump.as_deref(), Some("materials/models/a_n.vtf"));
        assert!(a.shine > 0.25 && a.shine < 0.6, "shine={}", a.shine);
        assert_eq!(a.shine_mask, ShineMask::BumpAlpha);

        let b = resolve_vmt("\"VertexLitGeneric\" { \"$basetexture\" \"models/b\" \"$bumpmap\" \"models/b_n\" \"$phong\" \"1\" \"$basemapalphaphongmask\" \"1\" }");
        assert!(b.shine > 0.05);
        assert_eq!(b.shine_mask, ShineMask::BaseAlpha);
    }

    #[test]
    fn see_through_glass_is_told_from_other_translucent_surfaces() {
        let pane = resolve_vmt("\"LightmappedGeneric\" { \"$basetexture\" \"Glass/w\" \"$surfaceprop\" \"glass\" \"$translucent\" 1 \"$envmapmask\" \"glass/w_mask\" \"$envmap\" \"env_cubemap\" }");
        assert!(pane.translucent && pane.glass);
        assert_eq!((pane.shine, pane.shine_mask), (1.0, ShineMask::EnvmapMask));
        assert_eq!(pane.envmap_mask.as_deref(), Some("materials/glass/w_mask.vtf"));
        for vmt in [
            "\"LightmappedGeneric\" { \"$basetexture\" \"glass/dirty\" \"$surfaceprop\" \"Glass\" \"$translucent\" \"1\" }",
            "\"LightmappedGeneric\" { \"$basetexture\" \"glass/combine\" \"$translucent\" 1 \"$envmap\" \"env_cubemap\" }",
            "\"LightmappedGeneric\" { \"$basetexture\" \"glass/faded\" \"$alpha\" \".5\" \"$surfaceprop\" \"glass\" }",
            "\"VertexLitGeneric\" { \"$basetexture\" \"models/car/window\" \"$translucent\" 1 \"$envmap\" \"env_cubemap\" }",
        ] {
            assert!(resolve_vmt(vmt).glass, "{vmt}");
        }
        for vmt in [
            "\"LightmappedGeneric\" { \"$basetexture\" \"decals/x\" \"$translucent\" \"1\" \"$decal\" \"1\" }",
            "\"VertexLitGeneric\" { \"$basetexture\" \"models/leaf\" \"$translucent\" \"1\" \"$surfaceprop\" \"foliage\" }",
            "\"LightmappedGeneric\" { \"$basetexture\" \"metal/grate\" \"$alphatest\" \"1\" \"$envmap\" \"env_cubemap\" }",
            "\"UnlitGeneric\" { \"$basetexture\" \"sprites/glow\" \"$additive\" \"1\" \"$translucent\" \"1\" \"$surfaceprop\" \"glass\" }",
            "\"Water\" { \"$surfaceprop\" \"water\" \"$envmap\" \"env_cubemap\" \"$fogcolor\" \"{20 30 40}\" }",
            "\"LightmappedGeneric\" { \"$basetexture\" \"glass/painted\" \"$surfaceprop\" \"glass\" }",
        ] {
            assert!(!resolve_vmt(vmt).glass, "{vmt}");
        }

        let refract = resolve_vmt("\"Refract\" { \"$refractamount\" \".025\" \"$REFRACTTINT\" \"{183 204 218}\" \"$normalmap\" \"glass/glass_normal\" \"$dudvmap\" \"glass/glass_normal\" \"$envmap\" \"env_cubemap\" \"$envmaptint\" \"[.71 .79 .85]\" }");
        assert!(refract.translucent && refract.glass && refract.base.is_none() && refract.bump.is_none());
        assert!((refract.alpha - REFRACT_ALPHA).abs() < 1e-6);
        assert!((refract.tint[0] - 183.0 / 255.0).abs() < 1e-4 && (refract.tint[2] - 218.0 / 255.0).abs() < 1e-4);
        assert!((refract.shine - (0.71 + 0.79 + 0.85) / 3.0).abs() < 1e-4);
        let bare = resolve_vmt("\"Refract\" { \"$normalmap\" \"glass/glass_normal\" }");
        assert!(bare.glass && bare.shine > 0.0 && bare.tint.iter().all(|c| *c > 0.8));

        // a mirror stays solid, with a sheen
        let mirror = resolve_vmt("\"LightmappedReflective\" { \"$normalmap\" \"dev/flat_normal\" \"$surfaceprop\" \"glass\" }");
        assert!(!mirror.translucent && !mirror.glass && mirror.shine > 0.0);
    }

    #[test]
    fn envmap_picks_mask_source_per_shader_and_separate_mask() {
        let whole = resolve_vmt("\"LightmappedGeneric\" { \"$basetexture\" \"t/a\" \"$envmap\" \"env_cubemap\" \"$envmaptint\" \"[.6 .6 .6]\" }");
        assert!((whole.shine - 0.6).abs() < 1e-4);
        assert_eq!(whole.shine_mask, ShineMask::None);

        let bump_mask = resolve_vmt("\"LightmappedGeneric\" { \"$basetexture\" \"t/b\" \"$bumpmap\" \"t/b_n\" \"$envmap\" \"env_cubemap\" \"$normalmapalphaenvmapmask\" \"1\" }");
        assert_eq!(bump_mask.shine_mask, ShineMask::BumpAlpha);

        // Opaque LightmappedGeneric inverts base alpha for $basealphaenvmapmask.
        let brush_base = resolve_vmt("\"LightmappedGeneric\" { \"$basetexture\" \"t/c\" \"$envmap\" \"env_cubemap\" \"$basealphaenvmapmask\" \"1\" }");
        assert_eq!(brush_base.shine_mask, ShineMask::BaseAlphaInv);
        assert!(brush_base.shine > 0.9);
        assert!(!brush_base.translucent && brush_base.alphatest.is_none());

        // WorldVertexTransition does not take shine from base alpha.
        let wvt_base = resolve_vmt("\"WorldVertexTransition\" { \"$basetexture\" \"t/c\" \"$basetexture2\" \"t/c2\" \"$envmap\" \"env_cubemap\" \"$basealphaenvmapmask\" \"1\" }");
        assert_eq!(wvt_base.shine, 0.0);
        assert_eq!(wvt_base.shine_mask, ShineMask::None);

        // Translucent and alpha-tested surfaces do not take shine from base alpha (envmap or phong).
        let trans_base = resolve_vmt("\"LightmappedGeneric\" { \"$basetexture\" \"t/c\" \"$translucent\" \"1\" \"$envmap\" \"env_cubemap\" \"$basealphaenvmapmask\" \"1\" }");
        assert_eq!(trans_base.shine, 0.0);
        assert_eq!(trans_base.shine_mask, ShineMask::None);

        let atest_base = resolve_vmt("\"LightmappedGeneric\" { \"$basetexture\" \"t/c\" \"$alphatest\" \"1\" \"$envmap\" \"env_cubemap\" \"$basealphaenvmapmask\" \"1\" }");
        assert_eq!(atest_base.shine, 0.0);
        assert_eq!(atest_base.shine_mask, ShineMask::None);

        let trans_phong = resolve_vmt("\"VertexLitGeneric\" { \"$basetexture\" \"models/c\" \"$translucent\" \"1\" \"$phong\" \"1\" \"$basemapalphaphongmask\" \"1\" }");
        assert_eq!(trans_phong.shine, 0.0);
        assert_eq!(trans_phong.shine_mask, ShineMask::None);

        let atest_phong = resolve_vmt("\"VertexLitGeneric\" { \"$basetexture\" \"models/c\" \"$alphatest\" \"1\" \"$phong\" \"1\" \"$basemapalphaphongmask\" \"1\" }");
        assert_eq!(atest_phong.shine, 0.0);
        assert_eq!(atest_phong.shine_mask, ShineMask::None);

        // VertexLitGeneric inverts base alpha without a bump map, and uses it directly with a bump map.
        let model_nobump = resolve_vmt("\"VertexLitGeneric\" { \"$basetexture\" \"models/c\" \"$envmap\" \"env_cubemap\" \"$basealphaenvmapmask\" \"1\" }");
        assert_eq!(model_nobump.shine_mask, ShineMask::BaseAlphaInv);
        assert!(model_nobump.shine > 0.9);

        let model_bumped = resolve_vmt("\"VertexLitGeneric\" { \"$basetexture\" \"models/c\" \"$bumpmap\" \"models/c_n\" \"$envmap\" \"env_cubemap\" \"$basealphaenvmapmask\" \"1\" }");
        assert_eq!(model_bumped.shine_mask, ShineMask::BaseAlpha);
        assert!(model_bumped.shine > 0.9);

        let separate = resolve_vmt("\"LightmappedGeneric\" { \"$basetexture\" \"t/d\" \"$envmap\" \"env_cubemap\" \"$envmaptint\" \"[.8 .8 .8]\" \"$envmapmask\" \"t/d_mask\" }");
        assert!((separate.shine - 0.8).abs() < 1e-4);
        assert_eq!(separate.shine_mask, ShineMask::EnvmapMask);
        assert_eq!(separate.envmap_mask.as_deref(), Some("materials/t/d_mask.vtf"));

        // Separate mask with a transformed base and no matching $envmapmasktransform drops shine; matching keeps it.
        let base_xf_only = resolve_vmt("\"LightmappedGeneric\" { \"$basetexture\" \"t/d\" \"$basetexturetransform\" \"center .5 .5 scale 2 2\" \"$envmap\" \"env_cubemap\" \"$envmapmask\" \"t/d_mask\" }");
        assert_eq!(base_xf_only.shine, 0.0);
        assert_eq!(base_xf_only.shine_mask, ShineMask::None);
        assert_eq!(base_xf_only.envmap_mask, None);

        let mask_xf_match = resolve_vmt("\"LightmappedGeneric\" { \"$basetexture\" \"t/d\" \"$basetexturetransform\" \"center .5 .5 scale 2 2\" \"$envmap\" \"env_cubemap\" \"$envmapmask\" \"t/d_mask\" \"$envmapmasktransform\" \"center .5 .5 scale 2 2 rotate 0 translate 0 0\" }");
        assert!(mask_xf_match.shine > 0.9);
        assert_eq!(mask_xf_match.shine_mask, ShineMask::EnvmapMask);
        assert_eq!(mask_xf_match.envmap_mask.as_deref(), Some("materials/t/d_mask.vtf"));

        let mask_xf_only = resolve_vmt("\"LightmappedGeneric\" { \"$basetexture\" \"t/d\" \"$envmap\" \"env_cubemap\" \"$envmapmask\" \"t/d_mask\" \"$envmapmasktransform\" \"center .5 .5 scale 2 2\" }");
        assert_eq!(mask_xf_only.shine, 0.0);
        assert_eq!(mask_xf_only.shine_mask, ShineMask::None);
        assert_eq!(mask_xf_only.envmap_mask, None);
    }

    #[test]
    fn mismatched_bump_transform_or_nonzero_bumpframe_disables_bump_and_bump_mask() {
        // Differing $bumptransform drops bump and $normalmapalphaenvmapmask shine.
        let diff_xf = resolve_vmt("\"LightmappedGeneric\" { \"$basetexture\" \"t/a\" \"$bumpmap\" \"t/a_n\" \"$bumptransform\" \"center .5 .5 scale 2 2 rotate 0 translate 0 0\" \"$envmap\" \"env_cubemap\" \"$normalmapalphaenvmapmask\" \"1\" }");
        assert_eq!(diff_xf.bump, None);
        assert_eq!(diff_xf.shine, 0.0);
        assert_eq!(diff_xf.shine_mask, ShineMask::None);

        // Matching $bumptransform and $basetexturetransform keeps bump.
        let same_xf = resolve_vmt("\"LightmappedGeneric\" { \"$basetexture\" \"t/a\" \"$basetexturetransform\" \"center .5 .5 scale 2 2\" \"$bumpmap\" \"t/a_n\" \"$bumptransform\" \"center .5 .5 scale 2 2 rotate 0 translate 0 0\" \"$envmap\" \"env_cubemap\" \"$normalmapalphaenvmapmask\" \"1\" }");
        assert_eq!(same_xf.bump.as_deref(), Some("materials/t/a_n.vtf"));
        assert_eq!(same_xf.shine_mask, ShineMask::BumpAlpha);

        // Explicit identity $bumptransform matches absent $basetexturetransform, but differs from scaled base.
        let ident_ok = resolve_vmt("\"LightmappedGeneric\" { \"$basetexture\" \"t/a\" \"$bumpmap\" \"t/a_n\" \"$bumptransform\" \"center .5 .5 scale 1 1 rotate 0 translate 0 0\" }");
        assert_eq!(ident_ok.bump.as_deref(), Some("materials/t/a_n.vtf"));

        let ident_vs_scaled = resolve_vmt("\"LightmappedGeneric\" { \"$basetexture\" \"t/a\" \"$basetexturetransform\" \"center .5 .5 scale 2 2\" \"$bumpmap\" \"t/a_n\" \"$bumptransform\" \"center .5 .5 scale 1 1 rotate 0 translate 0 0\" }");
        assert_eq!(ident_vs_scaled.bump, None);

        // Non-zero $bumpframe drops bump and bump-alpha mask; frame 0 keeps it.
        let frame1 = resolve_vmt("\"LightmappedGeneric\" { \"$basetexture\" \"t/a\" \"$bumpmap\" \"t/a_n\" \"$bumpframe\" \"2\" \"$envmap\" \"env_cubemap\" \"$normalmapalphaenvmapmask\" \"1\" }");
        assert_eq!(frame1.bump, None);
        assert_eq!(frame1.shine, 0.0);
        assert_eq!(frame1.shine_mask, ShineMask::None);

        let frame0 = resolve_vmt("\"LightmappedGeneric\" { \"$basetexture\" \"t/a\" \"$bumpmap\" \"t/a_n\" \"$bumpframe\" \"0\" }");
        assert_eq!(frame0.bump.as_deref(), Some("materials/t/a_n.vtf"));
    }

    #[test]
    fn matrix_transform_equivalence_and_invalid_matrices_in_bump_and_mask_checks() {
        assert_eq!(parse_transform_matrix("[1 0 0 0 0 1 0 0 0 0 1 0 0 0 0 1]"), Some(IDENT_XF));
        assert_eq!(parse_transform("[1 0 0 0 0 1 0 0 0 0 1 0 0 0 0 1]"), None);
        assert_eq!(parse_transform_matrix("[1 0 0]"), None);
        assert_eq!(parse_transform_matrix("[1 0 0 0 0 1 0 0 0 0 1 0 0 0 0 NaN]"), None);

        let kw_vs_mat = resolve_vmt(
            "\"LightmappedGeneric\" { \"$basetexture\" \"t/a\" \"$basetexturetransform\" \"center .5 .5 scale 2 2\" \"$bumpmap\" \"t/a_n\" \"$bumptransform\" \"[2 0 0 -0.5 0 2 0 -0.5 0 0 1 0 0 0 0 1]\" \"$envmap\" \"env_cubemap\" \"$normalmapalphaenvmapmask\" \"1\" }",
        );
        assert_eq!(kw_vs_mat.bump.as_deref(), Some("materials/t/a_n.vtf"));
        assert_eq!(kw_vs_mat.shine_mask, ShineMask::BumpAlpha);

        let mat_vs_kw_mask = resolve_vmt(
            "\"LightmappedGeneric\" { \"$basetexture\" \"t/d\" \"$basetexturetransform\" \"[2 0 0 -0.5 0 2 0 -0.5 0 0 1 0 0 0 0 1]\" \"$envmap\" \"env_cubemap\" \"$envmapmask\" \"t/d_mask\" \"$envmapmasktransform\" \"center .5 .5 scale 2 2\" }",
        );
        assert!(mat_vs_kw_mask.shine > 0.9);
        assert_eq!(mat_vs_kw_mask.shine_mask, ShineMask::EnvmapMask);
        assert_eq!(mat_vs_kw_mask.envmap_mask.as_deref(), Some("materials/t/d_mask.vtf"));

        let ident_mat_ok = resolve_vmt(
            "\"LightmappedGeneric\" { \"$basetexture\" \"t/a\" \"$bumpmap\" \"t/a_n\" \"$bumptransform\" \"[1 0 0 0 0 1 0 0 0 0 1 0 0 0 0 1]\" }",
        );
        assert_eq!(ident_mat_ok.bump.as_deref(), Some("materials/t/a_n.vtf"));

        let ident_mat_vs_scaled = resolve_vmt(
            "\"LightmappedGeneric\" { \"$basetexture\" \"t/a\" \"$basetexturetransform\" \"center .5 .5 scale 2 2\" \"$bumpmap\" \"t/a_n\" \"$bumptransform\" \"[1 0 0 0 0 1 0 0 0 0 1 0 0 0 0 1]\" }",
        );
        assert_eq!(ident_mat_vs_scaled.bump, None);

        let bad_bump_mat = resolve_vmt(
            "\"LightmappedGeneric\" { \"$basetexture\" \"t/a\" \"$bumpmap\" \"t/a_n\" \"$bumptransform\" \"[1 0 0]\" }",
        );
        assert_eq!(bad_bump_mat.bump, None);

        let bad_mask_mat = resolve_vmt(
            "\"LightmappedGeneric\" { \"$basetexture\" \"t/d\" \"$envmap\" \"env_cubemap\" \"$envmapmask\" \"t/d_mask\" \"$envmapmasktransform\" \"[1 0 0 0 0 1 0 0 0 0 1 0 0 0 0 NaN]\" }",
        );
        assert_eq!(bad_mask_mat.shine, 0.0);
        assert_eq!(bad_mask_mat.shine_mask, ShineMask::None);
        assert_eq!(bad_mask_mat.envmap_mask, None);
    }

    #[test]
    fn pbr_shaders_resolve_as_lit_with_bump_and_modest_shine() {
        let b = resolve_vmt("\"PBR_Brush\" { \"$basetexture\" \"p/wall\" \"$bumpmap\" \"p/wall_n\" \"$mraotexture\" \"p/wall_mrao\" }");
        assert!(!is_unlit(&b));
        assert_eq!(b.bump.as_deref(), Some("materials/p/wall_n.vtf"));
        assert!((b.shine - PBR_DEFAULT_SHINE).abs() < 1e-4);
        assert_eq!(b.shine_mask, ShineMask::None);

        let m = resolve_vmt("\"PBR_Model\" { \"$basetexture\" \"p/prop\" \"$normaltexture\" \"p/prop_n\" \"$mraotexture\" \"p/prop_mrao\" }");
        assert!(!is_unlit(&m));
        assert_eq!(m.bump.as_deref(), Some("materials/p/prop_n.vtf"));
        assert!((m.shine - PBR_DEFAULT_SHINE).abs() < 1e-4);
    }

    #[test]
    fn dx12_conditional_blocks_are_ignored() {
        assert_eq!(
            (dx_test("==DX120"), dx_test("==dx120"), dx_test(">=DX120"), dx_test(">=dx120"), dx_test(">=DX110"), dx_test(">=dx110")),
            (Some(false), Some(false), Some(false), Some(false), Some(false), Some(false))
        );
        let vmt = "\"LightmappedGeneric\"\n{\n\t\"$basetexture\" \"wall/brick\"\n\t\"$bumpmap\" \"wall/brick_normal\"\n\t\">=DX120\"\n\t{\n\t\t\"$fallbackmaterial\" \"wall/brick_pbr\"\n\t\t\"$basetexture\" \"wall/brick_alt\"\n\t}\n\t\"==dx120\"\n\t{\n\t\t\"$basetexture\" \"wall/brick_eq120\"\n\t}\n\t\">=dx110\"\n\t{\n\t\t\"$basetexture\" \"wall/brick_ge110\"\n\t}\n}\n";
        let p = read(vmt);
        assert_eq!(value(&p, "$basetexture").as_deref(), Some("wall/brick"));
        assert_eq!(value(&p, "$bumpmap").as_deref(), Some("wall/brick_normal"));
        assert_eq!(value(&p, "$fallbackmaterial"), None);
        assert!(p.iter().all(|n| dx_test(&n.key).is_none()));
        assert_eq!(p.len(), 2);

        let d = resolve_vmt(vmt);
        assert!(d.found && !d.parse_failed);
        assert_eq!(d.shader, "lightmappedgeneric");
        assert_eq!(d.base.as_deref(), Some("materials/wall/brick.vtf"));
        assert_eq!(d.bump.as_deref(), Some("materials/wall/brick_normal.vtf"));
    }

    fn temp_vfs(tag: &str, files: &[(&str, &[u8])]) -> (std::path::PathBuf, Vfs) {
        use std::sync::atomic::{AtomicU64, Ordering};
        static SEQ: AtomicU64 = AtomicU64::new(1);
        let id = SEQ.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("rh_dx12_{tag}_{}_{}", std::process::id(), id));
        let _ = std::fs::remove_dir_all(&dir);
        for (rel, bytes) in files {
            let p = dir.join(rel);
            if let Some(parent) = p.parent() {
                std::fs::create_dir_all(parent).unwrap();
            }
            std::fs::write(&p, bytes).unwrap();
        }
        let vfs = Vfs::build(&[crate::vfs::Source::Folder(dir.clone())]);
        (dir, vfs)
    }

    #[test]
    fn dx12_preview_resolves_wall_and_ground_while_stock_resolve_stays_unchanged() {
        let stub = b"VTF\0";
        let (dir, vfs) = temp_vfs(
            "wall_ground",
            &[
                ("materials/my/brick.vtf", stub),
                ("materials/my/brick_normal.vtf", stub),
                ("materials/my/brick_normalh.vtf", stub),
                ("materials/my/brick_mrao.vtf", stub),
                (
                    "materials/my/brick.vmt",
                    b"\"LightmappedGeneric\"\n{\n\t\"$basetexture\" \"my/brick\"\n\t\"$bumpmap\" \"my/brick_normal\"\n\t\"$envmap\" \"env_cubemap\"\n\t\">=DX120\"\n\t{\n\t\t\"$fallbackmaterial\" \"my/brick_pbr\"\n\t}\n}\n",
                ),
                (
                    "materials/my/brick_pbr.vmt",
                    b"\"PBR_Brush\"\n{\n\t\"$basetexture\" \"my/brick\"\n\t\"$bumpmap\" \"my/brick_normalh\"\n\t\"$mraotexture\" \"my/brick_mrao\"\n\t\"$envmap\" \"env_cubemap\"\n\t\"$parallax\" \"1\"\n}\n",
                ),
                // Two-layer ground blend where layer 1 has real MRAO and layer 2 uses shaderapidx12's dev/default_mrao.
                ("materials/my/dirt.vtf", stub),
                ("materials/my/grass.vtf", stub),
                ("materials/my/dirt_n.vtf", stub),
                ("materials/my/grass_n.vtf", stub),
                ("materials/my/dirt_mrao.vtf", stub),
                (
                    "materials/my/ground.vmt",
                    b"\"WorldVertexTransition\"\n{\n\t\"$basetexture\" \"my/dirt\"\n\t\"$basetexture2\" \"my/grass\"\n\t\"$bumpmap\" \"my/dirt_n\"\n\t\">=DX120\"\n\t{\n\t\t\"$fallbackmaterial\" \"my/ground_pbr\"\n\t}\n}\n",
                ),
                (
                    "materials/my/ground_pbr.vmt",
                    b"\"PBR_Brush\"\n{\n\t\"$basetexture\" \"my/dirt\"\n\t\"$basetexture2\" \"my/grass\"\n\t\"$basetexturetransform2\" \"center .5 .5 scale 2 2 rotate 0 translate 0 0\"\n\t\"$bumpmap\" \"my/dirt_n\"\n\t\"$bumpmap2\" \"my/grass_n\"\n\t\"$mraotexture\" \"my/dirt_mrao\"\n\t\"$mraotexture2\" \"dev/default_mrao\"\n}\n",
                ),
                // Model material using VertexLitGeneric -> >=DX120 PBR_Model.
                ("materials/models/my/prop.vtf", stub),
                ("materials/models/my/prop_n.vtf", stub),
                ("materials/models/my/prop_mrao.vtf", stub),
                (
                    "materials/models/my/prop.vmt",
                    b"\"VertexLitGeneric\"\n{\n\t\"$basetexture\" \"models/my/prop\"\n\t\">=DX120\"\n\t{\n\t\t\"$fallbackmaterial\" \"models/my/prop_pbr\"\n\t}\n}\n",
                ),
                (
                    "materials/models/my/prop_pbr.vmt",
                    b"\"PBR_Model\"\n{\n\t\"$basetexture\" \"models/my/prop\"\n\t\"$normaltexture\" \"models/my/prop_n\"\n\t\"$mraotexture\" \"models/my/prop_mrao\"\n}\n",
                ),
                // Ordinary control without any DX12 branch.
                ("materials/my/plain.vtf", stub),
                ("materials/my/plain.vmt", b"\"LightmappedGeneric\" { \"$basetexture\" \"my/plain\" }\n"),
            ],
        );

        // Stock resolver ignores >=DX120 and keeps stock bump/shader.
        let stock_wall = resolve(&vfs, "my/brick");
        assert_eq!(stock_wall.shader, "lightmappedgeneric");
        assert_eq!(stock_wall.bump.as_deref(), Some("materials/my/brick_normal.vtf"));

        let dx_wall = resolve_dx12(&vfs, "my/brick").expect("wall companion should resolve");
        assert_eq!(dx_wall.companion, "my/brick_pbr");
        assert_eq!(dx_wall.shader, "pbr_brush");
        assert_eq!(dx_wall.base, "materials/my/brick.vtf");
        assert_eq!(dx_wall.bump.as_deref(), Some("materials/my/brick_normalh.vtf"));
        assert_eq!(dx_wall.mrao.as_deref(), Some("materials/my/brick_mrao.vtf"));

        let dx_ground = resolve_dx12(&vfs, "my/ground").expect("2-layer ground companion should resolve");
        assert_eq!(dx_ground.companion, "my/ground_pbr");
        assert_eq!(dx_ground.base, "materials/my/dirt.vtf");
        assert_eq!(dx_ground.base2.as_deref(), Some("materials/my/grass.vtf"));
        assert_eq!(dx_ground.bump.as_deref(), Some("materials/my/dirt_n.vtf"));
        assert_eq!(dx_ground.bump2.as_deref(), Some("materials/my/grass_n.vtf"));
        assert_eq!(dx_ground.mrao.as_deref(), Some("materials/my/dirt_mrao.vtf"));
        assert_eq!(dx_ground.mrao2, None, "dev/default_mrao resolves to None (neutral default)");
        assert!(dx_ground.xf2.is_some_and(|xf| (xf[0] - 2.0).abs() < 1e-5));

        let dx_model = resolve_dx12(&vfs, "models/my/prop").expect("PBR_Model companion should resolve");
        assert_eq!(dx_model.shader, "pbr_model");
        assert_eq!(dx_model.bump.as_deref(), Some("materials/models/my/prop_n.vtf"));
        assert_eq!(dx_model.mrao.as_deref(), Some("materials/models/my/prop_mrao.vtf"));

        assert_eq!(resolve_dx12(&vfs, "my/plain"), None);

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dx12_preview_fails_closed_on_missing_unsupported_cycle_unsafe_and_broken_patch() {
        let stub = b"VTF\0";
        let (dir, vfs) = temp_vfs(
            "fail_closed",
            &[
                ("materials/t/a.vtf", stub),
                ("materials/t/b.vtf", stub),
                ("materials/t/a_mrao.vtf", stub),
                // Missing companion VMT
                (
                    "materials/t/missing_comp.vmt",
                    b"\"LightmappedGeneric\" { \"$basetexture\" \"t/a\" \">=DX120\" { \"$fallbackmaterial\" \"t/does_not_exist\" } }\n",
                ),
                // Unsupported companion shader
                (
                    "materials/t/bad_shader.vmt",
                    b"\"LightmappedGeneric\" { \"$basetexture\" \"t/a\" \">=DX120\" { \"$fallbackmaterial\" \"t/unlit_comp\" } }\n",
                ),
                ("materials/t/unlit_comp.vmt", b"\"UnlitGeneric\" { \"$basetexture\" \"t/a\" }\n"),
                // Missing companion MRAO file (not dev/default_mrao)
                (
                    "materials/t/missing_mrao.vmt",
                    b"\"LightmappedGeneric\" { \"$basetexture\" \"t/a\" \">=DX120\" { \"$fallbackmaterial\" \"t/missing_mrao_pbr\" } }\n",
                ),
                (
                    "materials/t/missing_mrao_pbr.vmt",
                    b"\"PBR_Brush\" { \"$basetexture\" \"t/a\" \"$mraotexture\" \"t/no_such_mrao\" }\n",
                ),
                // Self-cycle fallback
                (
                    "materials/t/self_cycle.vmt",
                    b"\"LightmappedGeneric\" { \"$basetexture\" \"t/a\" \">=DX120\" { \"$fallbackmaterial\" \"t/self_cycle\" } }\n",
                ),
                // Chained fallback (must not recurse past 1 hop)
                (
                    "materials/t/chain1.vmt",
                    b"\"LightmappedGeneric\" { \"$basetexture\" \"t/a\" \">=DX120\" { \"$fallbackmaterial\" \"t/chain2\" } }\n",
                ),
                (
                    "materials/t/chain2.vmt",
                    b"\"LightmappedGeneric\" { \"$basetexture\" \"t/a\" \">=DX120\" { \"$fallbackmaterial\" \"t/real_pbr\" } }\n",
                ),
                ("materials/t/real_pbr.vmt", b"\"PBR_Brush\" { \"$basetexture\" \"t/a\" \"$mraotexture\" \"t/a_mrao\" }\n"),
                // Unsafe traversal path
                (
                    "materials/t/unsafe_fb.vmt",
                    b"\"LightmappedGeneric\" { \"$basetexture\" \"t/a\" \">=DX120\" { \"$fallbackmaterial\" \"../outside\" } }\n",
                ),
                // Companion Patch cycle back to base
                (
                    "materials/t/patch_cycle.vmt",
                    b"\"LightmappedGeneric\" { \"$basetexture\" \"t/a\" \">=DX120\" { \"$fallbackmaterial\" \"t/patch_cycle_pbr\" } }\n",
                ),
                (
                    "materials/t/patch_cycle_pbr.vmt",
                    b"\"Patch\" { \"include\" \"materials/t/patch_cycle.vmt\" }\n",
                ),
                // Broken Patch include
                ("materials/t/broken_patch.vmt", b"\"Patch\" { \"include\" \"materials/t/missing.vmt\" }\n"),
                // Safe Patch inheriting DX12 (surfaceprop only) vs Patch overriding $basetexture without DX12
                (
                    "materials/t/base.vmt",
                    b"\"LightmappedGeneric\" { \"$basetexture\" \"t/a\" \">=DX120\" { \"$fallbackmaterial\" \"t/real_pbr\" } }\n",
                ),
                (
                    "materials/t/patch_inherit_ok.vmt",
                    b"\"Patch\" { \"include\" \"materials/t/base.vmt\" \"insert\" { \"$surfaceprop\" \"brick\" } }\n",
                ),
                (
                    "materials/t/patch_recolor_drops_dx12.vmt",
                    b"\"Patch\" { \"include\" \"materials/t/base.vmt\" \"replace\" { \"$basetexture\" \"t/b\" } }\n",
                ),
                // WVT base whose companion lacks $basetexture2 fails closed
                (
                    "materials/t/wvt_missing_l2.vmt",
                    b"\"WorldVertexTransition\" { \"$basetexture\" \"t/a\" \"$basetexture2\" \"t/b\" \">=DX120\" { \"$fallbackmaterial\" \"t/real_pbr\" } }\n",
                ),
            ],
        );

        assert_eq!(resolve_dx12(&vfs, "t/missing_comp"), None);
        assert_eq!(resolve_dx12(&vfs, "t/bad_shader"), None);
        assert_eq!(resolve_dx12(&vfs, "t/missing_mrao"), None);
        assert_eq!(resolve_dx12(&vfs, "t/self_cycle"), None);
        assert_eq!(resolve_dx12(&vfs, "t/chain1"), None);
        assert_eq!(resolve_dx12(&vfs, "t/unsafe_fb"), None);
        assert_eq!(resolve_dx12(&vfs, "t/patch_cycle"), None);
        assert_eq!(resolve_dx12(&vfs, "t/broken_patch"), None);
        assert_eq!(resolve_dx12(&vfs, "t/patch_recolor_drops_dx12"), None);
        assert_eq!(resolve_dx12(&vfs, "t/wvt_missing_l2"), None);

        let ok_patch = resolve_dx12(&vfs, "t/patch_inherit_ok").expect("surfaceprop patch inherits DX12");
        assert_eq!(ok_patch.companion, "t/real_pbr");
        assert_eq!(ok_patch.mrao.as_deref(), Some("materials/t/a_mrao.vtf"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dx12_parallax_parses_defaults_authored_and_rejects_bad_controls() {
        // Disabled or invalid $parallax flag
        assert_eq!(parse_dx12_parallax_controls(None, None, None), None);
        assert_eq!(parse_dx12_parallax_controls(Some("0"), None, None), None);
        assert_eq!(parse_dx12_parallax_controls(Some("false"), None, None), None);
        assert_eq!(parse_dx12_parallax_controls(Some("-1"), None, None), None);
        assert_eq!(parse_dx12_parallax_controls(Some("2"), None, None), None);
        assert_eq!(parse_dx12_parallax_controls(Some("NaN"), None, None), None);
        assert_eq!(parse_dx12_parallax_controls(Some("abc"), None, None), None);

        // Enabled with omitted depth/center uses safe defaults (0.0030 and 0.5)
        assert_eq!(
            parse_dx12_parallax_controls(Some("1"), None, None),
            Some(Dx12Parallax { depth: DEFAULT_DX12_PARALLAX_DEPTH, center: DEFAULT_DX12_PARALLAX_CENTER })
        );
        assert_eq!(
            parse_dx12_parallax_controls(Some("true"), Some("0.03"), Some(".5")),
            Some(Dx12Parallax { depth: 0.03, center: 0.5 })
        );
        assert_eq!(
            parse_dx12_parallax_controls(Some("1"), Some("0.05"), Some("0")),
            Some(Dx12Parallax { depth: 0.05, center: 0.0 })
        );
        assert_eq!(
            parse_dx12_parallax_controls(Some("1"), Some("0.25"), Some("1")),
            Some(Dx12Parallax { depth: 0.25, center: 1.0 })
        );

        // Malformed, zero/negative, non-finite or unreasonably large values reject without surprise substitution
        for bad_depth in ["", "0", "-0.01", "0.5", "10", "NaN", "inf", "abc"] {
            assert_eq!(
                parse_dx12_parallax_controls(Some("1"), Some(bad_depth), Some("0.5")),
                None,
                "bad depth {bad_depth:?} must disable parallax"
            );
        }
        for bad_center in ["", "-0.01", "1.01", "NaN", "inf", "abc"] {
            assert_eq!(
                parse_dx12_parallax_controls(Some("1"), Some("0.03"), Some(bad_center)),
                None,
                "bad center {bad_center:?} must disable parallax"
            );
        }
    }

    #[test]
    fn dx12_parallax_eligibility_requires_opaque_aligned_varying_vtf_per_layer() {
        let flat_n = image::RgbaImage::from_pixel(4, 4, image::Rgba([128, 128, 255, 255]));
        let varying_h = [24u8, 232, 24, 232, 24, 232, 24, 232, 24, 232, 24, 232, 24, 232, 24, 232];
        let const_h = [128u8; 16];
        let base_vtf = crate::content::vtf::encode(&image::RgbaImage::from_pixel(4, 4, image::Rgba([140, 110, 90, 255]))).bytes;
        let mrao_vtf = crate::content::vtf::encode_data(&image::RgbaImage::from_pixel(4, 4, image::Rgba([0, 200, 255, 255]))).bytes;
        let normalh_var = crate::content::vtf::encode_normal_map(&flat_n, false, Some(&varying_h)).bytes;
        let normalh_const = crate::content::vtf::encode_normal_map(&flat_n, false, Some(&const_h)).bytes;
        let normal_noalpha = crate::content::vtf::encode_normal(&flat_n, 2.0).bytes;

        let (dir, vfs) = temp_vfs(
            "parallax_elig",
            &[
                ("materials/p/base.vtf", &base_vtf),
                ("materials/p/base2.vtf", &base_vtf),
                ("materials/p/mrao.vtf", &mrao_vtf),
                ("materials/p/nh_var.vtf", &normalh_var),
                ("materials/p/nh_const.vtf", &normalh_const),
                ("materials/p/n_noalpha.vtf", &normal_noalpha),
                // Default depth/center on eligible PBR_Brush
                ("materials/p/def.vmt", b"\"LightmappedGeneric\" { \"$basetexture\" \"p/base\" \">=DX120\" { \"$fallbackmaterial\" \"p/def_pbr\" } }\n"),
                ("materials/p/def_pbr.vmt", b"\"PBR_Brush\" { \"$basetexture\" \"p/base\" \"$bumpmap\" \"p/nh_var\" \"$mraotexture\" \"p/mrao\" \"$parallax\" \"1\" }\n"),
                // Authored depth/center (as generated by content::import)
                ("materials/p/auth_pbr.vmt", b"\"PBR_Brush\" { \"$basetexture\" \"p/base\" \"$bumpmap\" \"p/nh_var\" \"$mraotexture\" \"p/mrao\" \"$parallax\" \"1\" \"$parallaxdepth\" \"0.03\" \"$parallaxcenter\" \"0.5\" }\n"),
                // Eligible PBR_Model with legacy $normaltexture and matching transform
                ("materials/models/p/prop_pbr.vmt", b"\"PBR_Model\" { \"$basetexture\" \"p/base\" \"$basetexturetransform\" \"center .5 .5 scale 2 2\" \"$normaltexture\" \"p/nh_var\" \"$bumptransform\" \"center .5 .5 scale 2 2\" \"$mraotexture\" \"p/mrao\" \"$parallax\" \"1\" \"$parallaxdepth\" \"0.02\" \"$parallaxcenter\" \"0.4\" }\n"),
                // Invalid depth keeps companion active but flat
                ("materials/p/bad_depth_pbr.vmt", b"\"PBR_Brush\" { \"$basetexture\" \"p/base\" \"$bumpmap\" \"p/nh_var\" \"$parallax\" \"1\" \"$parallaxdepth\" \"0\" }\n"),
                ("materials/p/huge_depth_pbr.vmt", b"\"PBR_Brush\" { \"$basetexture\" \"p/base\" \"$bumpmap\" \"p/nh_var\" \"$parallax\" \"1\" \"$parallaxdepth\" \"2.0\" }\n"),
                // Constant alpha and no-alpha bump stay flat
                ("materials/p/const_a_pbr.vmt", b"\"PBR_Brush\" { \"$basetexture\" \"p/base\" \"$bumpmap\" \"p/nh_const\" \"$parallax\" \"1\" \"$parallaxdepth\" \"0.03\" }\n"),
                ("materials/p/no_a_pbr.vmt", b"\"PBR_Brush\" { \"$basetexture\" \"p/base\" \"$bumpmap\" \"p/n_noalpha\" \"$parallax\" \"1\" \"$parallaxdepth\" \"0.03\" }\n"),
                // Translucent, alpha-tested, ssbump, mismatched/degenerate transform, animated bump, multi-layer stay flat
                ("materials/p/trans_pbr.vmt", b"\"PBR_Brush\" { \"$basetexture\" \"p/base\" \"$bumpmap\" \"p/nh_var\" \"$translucent\" \"1\" \"$parallax\" \"1\" \"$parallaxdepth\" \"0.03\" }\n"),
                ("materials/p/alpha_pbr.vmt", b"\"PBR_Brush\" { \"$basetexture\" \"p/base\" \"$bumpmap\" \"p/nh_var\" \"$alpha\" \"0.5\" \"$parallax\" \"1\" \"$parallaxdepth\" \"0.03\" }\n"),
                ("materials/p/cutout_pbr.vmt", b"\"PBR_Brush\" { \"$basetexture\" \"p/base\" \"$bumpmap\" \"p/nh_var\" \"$alphatest\" \"1\" \"$parallax\" \"1\" \"$parallaxdepth\" \"0.03\" }\n"),
                ("materials/p/ssbump_pbr.vmt", b"\"PBR_Brush\" { \"$basetexture\" \"p/base\" \"$bumpmap\" \"p/nh_var\" \"$ssbump\" \"1\" \"$parallax\" \"1\" \"$parallaxdepth\" \"0.03\" }\n"),
                ("materials/p/xf_mismatch_pbr.vmt", b"\"PBR_Brush\" { \"$basetexture\" \"p/base\" \"$bumpmap\" \"p/nh_var\" \"$bumptransform\" \"scale 2 2\" \"$parallax\" \"1\" \"$parallaxdepth\" \"0.03\" }\n"),
                ("materials/p/xf_degen_pbr.vmt", b"\"PBR_Brush\" { \"$basetexture\" \"p/base\" \"$basetexturetransform\" \"scale 0 1\" \"$bumpmap\" \"p/nh_var\" \"$parallax\" \"1\" \"$parallaxdepth\" \"0.03\" }\n"),
                ("materials/p/anim_bump_pbr.vmt", b"\"PBR_Brush\" { \"$basetexture\" \"p/base\" \"$bumpmap\" \"p/nh_var\" \"$parallax\" \"1\" \"$parallaxdepth\" \"0.03\" \"Proxies\" { \"AnimatedTexture\" { \"animatedtexturevar\" \"$bumpmap\" \"animatedtextureframenumvar\" \"$bumpframe\" \"animatedtextureframerate\" \"10\" } } }\n"),
                ("materials/p/two_layer_pbr.vmt", b"\"PBR_Brush\" { \"$basetexture\" \"p/base\" \"$basetexture2\" \"p/base2\" \"$bumpmap\" \"p/nh_var\" \"$parallax\" \"1\" \"$parallaxdepth\" \"0.03\" }\n"),
                ("materials/p/layer3_pbr.vmt", b"\"PBR_Brush\" { \"$basetexture\" \"p/base\" \"$basetexture3\" \"p/base2\" \"$bumpmap\" \"p/nh_var\" \"$parallax\" \"1\" \"$parallaxdepth\" \"0.03\" }\n"),
                ("materials/p/layer_xf_pbr.vmt", b"\"PBR_Brush\" { \"$basetexture\" \"p/base\" \"$basetexturetransform2\" \"scale 2 2\" \"$bumpmap\" \"p/nh_var\" \"$parallax\" \"1\" \"$parallaxdepth\" \"0.03\" }\n"),
                // Two-layer blends: each layer's height counts on its own; four layers stay flat as in the game
                ("materials/p/blend_both_pbr.vmt", b"\"PBR_Brush\" { \"$basetexture\" \"p/base\" \"$basetexture2\" \"p/base2\" \"$bumpmap\" \"p/nh_var\" \"$bumpmap2\" \"p/nh_var\" \"$parallax\" \"1\" \"$parallaxdepth\" \"0.03\" \"$parallaxcenter\" \"0.5\" }\n"),
                ("materials/p/blend_second_pbr.vmt", b"\"PBR_Brush\" { \"$basetexture\" \"p/base\" \"$basetexture2\" \"p/base2\" \"$bumpmap\" \"p/n_noalpha\" \"$bumpmap2\" \"p/nh_var\" \"$parallax\" \"1\" \"$parallaxdepth\" \"0.03\" }\n"),
                ("materials/p/blend_flat_pbr.vmt", b"\"PBR_Brush\" { \"$basetexture\" \"p/base\" \"$basetexture2\" \"p/base2\" \"$bumpmap\" \"p/nh_const\" \"$bumpmap2\" \"p/n_noalpha\" \"$parallax\" \"1\" \"$parallaxdepth\" \"0.03\" }\n"),
                ("materials/p/blend_anim2_pbr.vmt", b"\"PBR_Brush\" { \"$basetexture\" \"p/base\" \"$basetexture2\" \"p/base2\" \"$bumpmap\" \"p/nh_var\" \"$bumpmap2\" \"p/nh_var\" \"$parallax\" \"1\" \"Proxies\" { \"AnimatedTexture\" { \"animatedtexturevar\" \"$bumpmap2\" \"animatedtextureframenumvar\" \"$bumpframe2\" \"animatedtextureframerate\" \"10\" } } }\n"),
                ("materials/p/blend_xf2_degen_pbr.vmt", b"\"PBR_Brush\" { \"$basetexture\" \"p/base\" \"$basetexture2\" \"p/base2\" \"$basetexturetransform2\" \"scale 0 1\" \"$bumpmap\" \"p/n_noalpha\" \"$bumpmap2\" \"p/nh_var\" \"$parallax\" \"1\" }\n"),
                ("materials/p/four_layer_pbr.vmt", b"\"PBR_Brush\" { \"$basetexture\" \"p/base\" \"$basetexture2\" \"p/base2\" \"$basetexture3\" \"p/base2\" \"$bumpmap\" \"p/nh_var\" \"$parallax\" \"1\" }\n"),
            ],
        );

        let def = resolve_dx12(&vfs, "p/def").expect("default parallax brush resolves");
        assert_eq!(def.parallax, Some(Dx12Parallax { depth: DEFAULT_DX12_PARALLAX_DEPTH, center: DEFAULT_DX12_PARALLAX_CENTER }));

        let auth = resolve_dx12(&vfs, "p/auth_pbr").expect("authored parallax brush resolves");
        assert_eq!(auth.parallax, Some(Dx12Parallax { depth: 0.03, center: 0.5 }));

        let prop = resolve_dx12(&vfs, "models/p/prop_pbr").expect("authored parallax model resolves");
        assert_eq!(prop.parallax, Some(Dx12Parallax { depth: 0.02, center: 0.4 }));
        assert_eq!(auth.parallax_layers, [true, false]);

        let two = resolve_dx12(&vfs, "p/two_layer_pbr").expect("two-layer brush resolves");
        assert_eq!(two.parallax, Some(Dx12Parallax { depth: 0.03, center: DEFAULT_DX12_PARALLAX_CENTER }));
        assert_eq!(two.parallax_layers, [true, false], "layer 2 has no normal map, so it reads flat");
        let both = resolve_dx12(&vfs, "p/blend_both_pbr").expect("blend resolves");
        assert_eq!(both.parallax, Some(Dx12Parallax { depth: 0.03, center: 0.5 }));
        assert_eq!(both.parallax_layers, [true, true]);
        let second = resolve_dx12(&vfs, "p/blend_second_pbr").expect("blend resolves");
        assert_eq!(second.parallax_layers, [false, true]);
        assert!(second.parallax.is_some());
        let anim2 = resolve_dx12(&vfs, "p/blend_anim2_pbr").expect("blend resolves");
        assert_eq!(anim2.parallax_layers, [true, false], "an animated layer-2 bump keeps only layer 1 height");
        for flat_name in ["p/blend_flat_pbr", "p/blend_xf2_degen_pbr", "p/four_layer_pbr"] {
            let desc = resolve_dx12(&vfs, flat_name).unwrap_or_else(|| panic!("{flat_name} should stay active companion"));
            assert_eq!(desc.parallax, None, "{flat_name} must remain flat");
            assert_eq!(desc.parallax_layers, [false; 2]);
        }

        for flat_name in [
            "p/bad_depth_pbr",
            "p/huge_depth_pbr",
            "p/const_a_pbr",
            "p/no_a_pbr",
            "p/trans_pbr",
            "p/alpha_pbr",
            "p/cutout_pbr",
            "p/ssbump_pbr",
            "p/xf_mismatch_pbr",
            "p/xf_degen_pbr",
            "p/anim_bump_pbr",
            "p/layer3_pbr",
            "p/layer_xf_pbr",
        ] {
            let desc = resolve_dx12(&vfs, flat_name).unwrap_or_else(|| panic!("{flat_name} should stay active companion"));
            assert_eq!(desc.parallax, None, "{flat_name} must remain flat");
        }

        let _ = std::fs::remove_dir_all(&dir);
    }
}