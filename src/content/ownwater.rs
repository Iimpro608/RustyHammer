//! «Свой вид воды»: the map's water made from one of the game's waters, with its own colour, how far one sees
//! into it, a flow and a ripple picture. Two materials, as the engine wants them: the surface seen from above and
//! its `$bottommaterial`, seen from under the water. Every other line of the game's water stays.

use crate::kv::{Node, Value};

/// How far one sees into the water, game units (`$fogend`).
pub const SEE_RANGE: std::ops::RangeInclusive<f32> = 48.0..=2048.0;
/// Ripples running with the flow, picture widths a second; the game's still waters drift at about 0.05.
pub const SPEED_RANGE: std::ops::RangeInclusive<f32> = 0.05..=1.0;
pub const SPEED_DEFAULT: f32 = 0.3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flow {
    /// Compass degrees the ripples run toward: 0 east, 90 north.
    pub toward: f32,
    pub speed: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WaterLook {
    /// The game's water it is made from.
    pub from: String,
    /// The colour as the window shows the water.
    pub colour: [u8; 3],
    pub see: f32,
    /// None: the ripples drift as in the water it is made from.
    pub flow: Option<Flow>,
    /// The ripples are drawn from a picture of «Мои текстуры».
    pub picture: bool,
}

/// The materials of one own water.
#[derive(Clone, Debug)]
pub struct Names {
    pub top: String,
    pub bottom: String,
    pub normal: String,
}

impl Names {
    pub fn of(top: &str) -> Names {
        Names { top: top.to_string(), bottom: format!("{top}_beneath"), normal: format!("{top}_normal") }
    }
}

/// The window shows water in its fog colour made four times brighter (material.rs): the card's colour is that one.
pub fn shown(fog: [f32; 3]) -> [u8; 3] {
    fog.map(|c| ((c * 4.0).clamp(0.0, 1.0) * 255.0).round() as u8)
}

/// The `$fogcolor` that the window shows as `colour`.
pub fn fog_for(colour: [u8; 3]) -> [u8; 3] {
    colour.map(|c| (c as f32 / 4.0).round() as u8)
}

/// TextureScroll angle for ripples running toward compass `toward`. The surface's u runs east and v south (as
/// `water::box_text` lays it), and a scroll moves the picture the other way.
pub fn scroll_angle(toward: f32) -> f32 {
    (180.0 - toward).rem_euclid(360.0)
}

fn is(n: &Node, k: &str) -> bool {
    n.key.eq_ignore_ascii_case(k)
}

fn set(params: &mut Vec<Node>, key: &str, v: String) {
    match params.iter_mut().find(|n| is(n, key)) {
        Some(n) => n.value = Value::Str(v),
        None => params.push(Node { key: key.into(), value: Value::Str(v) }),
    }
}

fn block_mut<'a>(params: &'a mut Vec<Node>, key: &str) -> &'a mut Vec<Node> {
    let k = match params.iter().position(|n| is(n, key) && matches!(n.value, Value::Block(_))) {
        Some(k) => k,
        None => {
            params.push(Node { key: key.into(), value: Value::Block(Vec::new()) });
            params.len() - 1
        }
    };
    match &mut params[k].value {
        Value::Block(c) => c,
        Value::Str(_) => unreachable!(),
    }
}

/// Every `key` in the material and its blocks for other DirectX levels set to `v`; the gamma-space variants
/// (`srgb?$fogcolor`) go, or they would win over the new colour.
fn set_everywhere(params: &mut Vec<Node>, key: &str, v: &str) {
    params.retain(|n| !n.key.to_ascii_lowercase().ends_with(&format!("?{key}")));
    for n in params.iter_mut() {
        let (this, proxies) = (is(n, key), is(n, "proxies"));
        match &mut n.value {
            Value::Str(s) if this => *s = v.to_string(),
            Value::Block(c) if !proxies => set_everywhere(c, key, v),
            _ => {}
        }
    }
}

fn shape(params: &mut Vec<Node>, look: &WaterLook, names: &Names) {
    let [r, g, b] = fog_for(look.colour);
    let fog = format!("{{{r} {g} {b}}}");
    set_everywhere(params, "$fogcolor", &fog);
    set(params, "$fogcolor", fog);
    let far = look.see.clamp(*SEE_RANGE.start(), *SEE_RANGE.end());
    let see = format!("{far:.0}");
    set_everywhere(params, "$fogend", &see);
    set(params, "$fogend", see);
    // the fog must begin before it ends: a game water starting it at 100 would turn a short view inside out
    let start = params.iter().rev().find(|n| is(n, "$fogstart")).and_then(|n| n.str()).and_then(|v| v.trim().parse::<f32>().ok()).unwrap_or(0.0);
    if start > far * 0.25 {
        let s = format!("{:.0}", far * 0.25);
        set_everywhere(params, "$fogstart", &s);
        set(params, "$fogstart", s);
    }
    if look.picture {
        set_everywhere(params, "$normalmap", &names.normal);
        set(params, "$normalmap", names.normal.clone());
        // one picture, no frames to step through
        let proxies = block_mut(params, "Proxies");
        proxies.retain(|p| !(is(p, "animatedtexture") && p.get("animatedtexturevar").is_some_and(|v| v.trim().eq_ignore_ascii_case("$normalmap"))));
    }
    if let Some(f) = look.flow {
        let proxies = block_mut(params, "Proxies");
        proxies.retain(|p| !(is(p, "texturescroll") && p.get("texturescrollvar").is_some_and(|v| v.trim().eq_ignore_ascii_case("$bumptransform"))));
        proxies.push(Node {
            key: "TextureScroll".into(),
            value: Value::Block(vec![
                Node { key: "texturescrollvar".into(), value: Value::Str("$bumptransform".into()) },
                Node { key: "texturescrollrate".into(), value: Value::Str(format!("{:.3}", f.speed.clamp(*SPEED_RANGE.start(), *SPEED_RANGE.end()))) },
                Node { key: "texturescrollangle".into(), value: Value::Str(format!("{:.1}", scroll_angle(f.toward))) },
            ]),
        });
    }
    set(params, "%rh_from", look.from.clone());
    set(params, "%rh_flow", look.flow.map_or("0".to_string(), |f| format!("{:.0} {:.3}", f.toward.rem_euclid(360.0), f.speed)));
    set(params, "%rh_picture", if look.picture { "1" } else { "0" }.into());
}

/// The surface and the underside of an own water from the game's (`top`, `bottom`: shader and lines as written).
pub fn make(top: (&str, &[Node]), bottom: (&str, &[Node]), look: &WaterLook, names: &Names) -> (String, String) {
    let mut t = top.1.to_vec();
    shape(&mut t, look, names);
    set(&mut t, "$bottommaterial", names.bottom.clone());
    let mut b = bottom.1.to_vec();
    shape(&mut b, look, names);
    (write(top.0, &t), write(bottom.0, &b))
}

/// The look an own water was made with, back from its surface material; None for any other material.
pub fn read(text: &str) -> Option<WaterLook> {
    let nodes = crate::kv::parse(text);
    let root = nodes.first()?;
    let from = root.get("%rh_from")?.trim().to_string();
    let fog = root.children().iter().rev().find(|n| is(n, "$fogcolor")).and_then(|n| n.str()).and_then(crate::material::parse_color).unwrap_or([0.05, 0.07, 0.08]);
    let see = root.children().iter().rev().find(|n| is(n, "$fogend")).and_then(|n| n.str()).and_then(|v| v.trim().parse::<f32>().ok()).unwrap_or(500.0);
    let flow = root.get("%rh_flow").and_then(|v| {
        let p: Vec<f32> = v.split_whitespace().filter_map(|x| x.parse().ok()).collect();
        (p.len() == 2).then(|| Flow { toward: p[0], speed: p[1] })
    });
    Some(WaterLook { from, colour: shown(fog), see, flow, picture: root.get("%rh_picture").is_some_and(|v| v.trim() == "1") })
}

/// The look a game water starts the card at.
pub fn start(from: &str, params: &[Node]) -> WaterLook {
    let get = |k: &str| params.iter().rev().find(|n| is(n, k)).and_then(|n| n.str());
    let fog = get("$fogcolor").and_then(crate::material::parse_color).unwrap_or([0.05, 0.07, 0.08]);
    let see = get("$fogend").and_then(|v| v.trim().parse::<f32>().ok()).unwrap_or(500.0);
    WaterLook { from: from.to_string(), colour: shown(fog), see, flow: None, picture: false }
}

fn write(shader: &str, params: &[Node]) -> String {
    let mut out = format!("\"{shader}\"\r\n{{\r\n");
    for n in params {
        node(&mut out, n, 1);
    }
    out + "}\r\n"
}

fn node(out: &mut String, n: &Node, depth: usize) {
    let tabs = "\t".repeat(depth);
    let q = |s: &str| s.replace('"', "'");
    match &n.value {
        Value::Str(s) => *out += &format!("{tabs}\"{}\" \"{}\"\r\n", q(&n.key), q(s)),
        Value::Block(c) => {
            *out += &format!("{tabs}\"{}\"\r\n{tabs}{{\r\n", q(&n.key));
            for k in c {
                node(out, k, depth + 1);
            }
            *out += &format!("{tabs}}}\r\n");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOP: &str = "\"Water\"\n{\n\"$abovewater\" 1\n\"%compilewater\" 1\n\"$normalmap\" \"dev/water_normal\"\n\"$bottommaterial\" \"nature/water_canals_waterbeneath2\"\n\"$fogcolor\" \"{50 40 25}\"\n\"srgb?$fogcolor\" \"{25 20 12}\"\n\"$fogend\" \"200\"\n\"Water_DX81\" { \"$fogend\" 400.00 }\n\"Proxies\"\n{\n\"AnimatedTexture\" { \"animatedtexturevar\" \"$normalmap\" \"animatedtextureframenumvar\" \"$bumpframe\" \"animatedtextureframerate\" 30.00 }\n\"TextureScroll\" { \"texturescrollvar\" \"$bumptransform\" \"texturescrollrate\" .05 \"texturescrollangle\" 45.00 }\n\"WaterLOD\" { }\n}\n}\n";
    const BOTTOM: &str = "\"Water\"\n{\n\"$abovewater\" 0\n\"%compilewater\" 1\n\"$normalmap\" \"dev/water_normal\"\n\"$fogcolor\" \"{50 40 25}\"\n\"$fogend\" \"512\"\n$underwateroverlay \"effects/water_warp01\"\n}\n";

    #[test]
    fn ripples_run_the_way_the_card_says() {
        // the picture runs against the scroll: 180° in texture space carries it toward +u, the east
        assert_eq!(scroll_angle(0.0), 180.0);
        assert_eq!(scroll_angle(90.0), 90.0);
        assert_eq!(scroll_angle(180.0), 0.0);
        assert_eq!(scroll_angle(270.0), 270.0);
    }

    #[test]
    fn own_water_keeps_the_game_lines_and_takes_its_own_look() {
        let t = crate::kv::parse(TOP);
        let b = crate::kv::parse(BOTTOM);
        let look = WaterLook { from: "nature/water_canals_water_murky".into(), colour: [40, 120, 160], see: 900.0, flow: Some(Flow { toward: 90.0, speed: 0.5 }), picture: true };
        let names = Names::of("mytex_x/water_svoya");
        let (top, bottom) = make(("Water", t[0].children()), ("Water", b[0].children()), &look, &names);
        let r = &crate::kv::parse(&top)[0];
        assert_eq!(r.get("$abovewater"), Some("1"));
        assert_eq!(r.get("%compilewater"), Some("1"));
        assert_eq!(r.get("$fogcolor"), Some("{10 30 40}"));
        assert!(r.children().iter().all(|n| !n.key.to_ascii_lowercase().starts_with("srgb?")), "{top}");
        assert_eq!(r.get("$fogend"), Some("900"));
        assert_eq!(r.block("water_dx81").and_then(|d| d.get("$fogend")), Some("900"));
        assert_eq!(r.get("$bottommaterial"), Some("mytex_x/water_svoya_beneath"));
        assert_eq!(r.get("$normalmap"), Some("mytex_x/water_svoya_normal"));
        let p = r.block("proxies").unwrap();
        assert!(p.block("animatedtexture").is_none(), "one ripple picture has no frames: {top}");
        assert!(p.block("waterlod").is_some());
        let scrolls: Vec<&Node> = p.children().iter().filter(|n| is(n, "texturescroll")).collect();
        assert_eq!(scrolls.len(), 1, "{top}");
        assert_eq!(scrolls[0].get("texturescrollangle"), Some("90.0"));
        assert_eq!(scrolls[0].get("texturescrollrate"), Some("0.500"));
        let u = &crate::kv::parse(&bottom)[0];
        assert_eq!(u.get("$abovewater"), Some("0"));
        assert_eq!(u.get("$fogcolor"), Some("{10 30 40}"));
        assert_eq!(u.get("$underwateroverlay"), Some("effects/water_warp01"));
        assert!(u.get("$bottommaterial").is_none());
        // packing follows the surface to its underside
        assert_eq!(crate::content::import::vmt_materials(&top), vec!["mytex_x/water_svoya_beneath".to_string()]);
        assert!(crate::content::import::vmt_refs(&top).0.contains(&"mytex_x/water_svoya_normal".to_string()));
        // the card opens again as it was left
        let back = read(&top).unwrap();
        assert_eq!(back, look);
        // and the window shows the colour asked for, give or take the rounding to a quarter
        assert!(back.colour.iter().zip(look.colour).all(|(a, b)| (*a as i32 - b as i32).abs() <= 2));
        assert!(read(TOP).is_none(), "the game's water is no own water");
    }

    #[test]
    fn still_water_keeps_the_drift_of_the_game_water() {
        let t = crate::kv::parse(TOP);
        let b = crate::kv::parse(BOTTOM);
        let look = start("nature/water_canals_water_murky", t[0].children());
        assert_eq!(look.colour, [200, 160, 100]);
        assert_eq!(look.see, 200.0);
        let (top, _) = make(("Water", t[0].children()), ("Water", b[0].children()), &look, &Names::of("m/water_a"));
        let p = crate::kv::parse(&top)[0].block("proxies").cloned().unwrap();
        assert!(p.block("animatedtexture").is_some());
        assert_eq!(p.block("texturescroll").and_then(|s| s.get("texturescrollangle")), Some("45.00"));
        assert_eq!(read(&top).unwrap().flow, None);
        // a short view brings the start of the fog in before its end
        let t = crate::kv::parse(&TOP.replace("\"$fogend\" \"200\"", "\"$fogend\" \"200\"\n\"$fogstart\" \"100\""));
        let short = WaterLook { see: 48.0, ..look };
        let (top, _) = make(("Water", t[0].children()), ("Water", b[0].children()), &short, &Names::of("m/water_a"));
        let r = &crate::kv::parse(&top)[0];
        assert_eq!((r.get("$fogstart"), r.get("$fogend")), (Some("12"), Some("48")));
    }
}
