//! What a built brush entity is, kept in its own keyvalue so it survives the file, Hammer and the
//! generator's replay of add_solid records (which copy the entity's keyvalues). vbsp merges func_detail
//! brushes into the world and drops the entity with its keys.
//!
//! `rh_part` holds space-separated `key=value` tokens after a kind word:
//!   wall1 a=x,y b=x,y z=bottom,base,top t=8 mo=MAT mi=MAT me=MAT [g=GROUP] [o=kind,at,w,z0,h,arch[,leaf]|...]
//!   slab1 k=floor|ceiling p=x,y;x,y;... z=z0,z1 mt=MAT mb=MAT mr=MAT [h=x,y;...|x,y;...] [g=GROUP]
//!         (h: convex holes, a stairwell or a hatch)
//!   roof1 k=gable|hip|shed|flat p=x,y;... s=SIDE z=ZB a=PITCH ov=OVER th=THICK wt=WALL f=0|1 [at=shut|open]
//!         mr=ROOF mu=UNDER me=EDGE mo=GABLE_OUT mi=GABLE_IN [mg=GLASS] [mf=FRAME] [g=GROUP]
//!   stair1 a=x,y b=x,y w=WIDTH z=bottom,z0,z1 mt=TREAD ms=SIDE [g=GROUP]
//!   fence1 k=rail|stake a=x,y b=x,y z=bottom,base h=HEIGHT m=MAT [o=AT,W|...] [gz=Z,Z,...] [sl=1] [g=GROUP]  (o: gates; sl: stakes slant the other way round; gz: ground at stations evenly from a to b)
//!   ramp1 a=x,y b=x,y w=WIDTH z=bottom,z0,z1 mt=TOP ms=SIDE [g=GROUP]
//! An opening's leaf field is 1 for a leaf, 2 for a leaf turned round (hinge at the other side). A reader that knows only 1 takes 2 for no leaf and keeps the wall; an eighth field would make it drop the whole recipe.
//! A wall's bt=H puts battlements H high on its top.
//! A slab of kind `found` is a foundation.

use super::geom::{Mats, Opening, V2, Wall, fmt};
use super::roof::Roof;
use super::site::{Fence, Ramp, Stair};

pub const KEY: &str = "rh_part";

#[derive(Clone, Debug, PartialEq)]
pub struct Slab {
    /// floor, ceiling or found
    pub kind: String,
    pub poly: Vec<V2>,
    pub z0: f64,
    pub z1: f64,
    pub top: String,
    pub bottom: String,
    pub rim: String,
    /// Convex counter-clockwise holes through it.
    pub holes: Vec<Vec<V2>>,
    /// Ladders up through holes.
    pub ladders: Vec<HatchLadder>,
}

/// A ladder from the floor below up through a hole, standing against one edge of it.
#[derive(Clone, Debug, PartialEq)]
pub struct HatchLadder {
    pub hole: usize,
    /// The edge it leans on: from corner `edge` of the hole to the next.
    pub edge: usize,
    /// Where its foot stands.
    pub z0: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Part {
    Wall(Wall),
    Slab(Slab),
    Roof(Roof),
    Stair(Stair),
    Fence(Fence),
    Ramp(Ramp),
}

#[derive(Clone, Debug, PartialEq)]
pub struct Built {
    pub part: Part,
    /// Parts drawn together (a room) share it.
    pub group: Option<String>,
}

fn v2(s: &str) -> Option<V2> {
    let mut it = s.split(',').map(|x| x.trim().parse::<f64>());
    let a = it.next()?.ok()?;
    let b = it.next()?.ok()?;
    Some([a, b])
}

fn nums(s: &str) -> Option<Vec<f64>> {
    s.split(',').map(|x| x.trim().parse::<f64>().ok()).collect()
}

/// A share of a length: kept to a hundredth of a unit on a room of a thousand.
fn frac(v: f64) -> String {
    let s = format!("{v:.5}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.into() }
}

fn clean(m: &str) -> String {
    m.chars().filter(|c| !c.is_whitespace() && *c != '"' && *c != '|').collect()
}

pub fn format(b: &Built) -> String {
    let mut t = match &b.part {
        Part::Wall(w) => {
            let mut t = format!(
                "wall1 a={},{} b={},{} z={},{},{} t={} mo={} mi={} me={}",
                fmt(w.a[0]),
                fmt(w.a[1]),
                fmt(w.b[0]),
                fmt(w.b[1]),
                fmt(w.bottom),
                fmt(w.base),
                fmt(w.top),
                fmt(w.t),
                clean(&w.mats.out),
                clean(&w.mats.inn),
                clean(&w.mats.edge)
            );
            if !w.openings.is_empty() {
                let o: Vec<String> = w
                    .openings
                    .iter()
                    .map(|o| format!("{},{},{},{},{},{}{}", clean(&o.kind).replace(',', ""), fmt(o.at), fmt(o.w), fmt(o.z0), fmt(o.h), o.arch as u8, match (o.leaf, o.flip) {
                        (true, true) => ",2",
                        (true, false) => ",1",
                        _ => "",
                    }))
                    .collect();
                t.push_str(&format!(" o={}", o.join("|")));
            }
            if w.crenel >= 1.0 {
                t.push_str(&format!(" bt={}", fmt(w.crenel)));
            }
            t
        }
        Part::Slab(s) => {
            let p: Vec<String> = s.poly.iter().map(|p| format!("{},{}", fmt(p[0]), fmt(p[1]))).collect();
            let mut t = format!("slab1 k={} p={} z={},{} mt={} mb={} mr={}", s.kind, p.join(";"), fmt(s.z0), fmt(s.z1), clean(&s.top), clean(&s.bottom), clean(&s.rim));
            if !s.holes.is_empty() {
                let h: Vec<String> = s.holes.iter().map(|h| h.iter().map(|p| format!("{},{}", fmt(p[0]), fmt(p[1]))).collect::<Vec<_>>().join(";")).collect();
                t.push_str(&format!(" h={}", h.join("|")));
            }
            if !s.ladders.is_empty() {
                let l: Vec<String> = s.ladders.iter().map(|l| format!("{},{},{}", l.hole, l.edge, fmt(l.z0))).collect();
                t.push_str(&format!(" l={}", l.join("|")));
            }
            t
        }
        Part::Stair(s) => format!(
            "stair1 a={},{} b={},{} w={} z={},{},{} mt={} ms={}",
            fmt(s.a[0]),
            fmt(s.a[1]),
            fmt(s.b[0]),
            fmt(s.b[1]),
            fmt(s.w),
            fmt(s.bottom),
            fmt(s.z0),
            fmt(s.z1),
            clean(&s.tread),
            clean(&s.side)
        ),
        Part::Fence(f) => {
            let mut t = format!(
                "fence1 k={} a={},{} b={},{} z={},{} h={} m={}",
                clean(&f.kind),
                fmt(f.a[0]),
                fmt(f.a[1]),
                fmt(f.b[0]),
                fmt(f.b[1]),
                fmt(f.bottom),
                fmt(f.base),
                fmt(f.h),
                clean(&f.mat)
            );
            if !f.gates.is_empty() {
                t.push_str(&format!(" o={}", f.gates.iter().map(|(at, w)| format!("{},{}", fmt(*at), fmt(*w))).collect::<Vec<_>>().join("|")));
            }
            if !f.ground.is_empty() {
                t.push_str(&format!(" gz={}", f.ground.iter().map(|g| fmt(*g)).collect::<Vec<_>>().join(",")));
            }
            if f.turn {
                t.push_str(" sl=1");
            }
            t
        }
        Part::Ramp(r) => format!(
            "ramp1 a={},{} b={},{} w={} z={},{},{} mt={} ms={}",
            fmt(r.a[0]),
            fmt(r.a[1]),
            fmt(r.b[0]),
            fmt(r.b[1]),
            fmt(r.w),
            fmt(r.bottom),
            fmt(r.z0),
            fmt(r.z1),
            clean(&r.top),
            clean(&r.side)
        ),
        Part::Roof(r) => {
            let p: Vec<String> = r.rect.iter().map(|p| format!("{},{}", fmt(p[0]), fmt(p[1]))).collect();
            format!(
                "roof1 k={} p={} s={} z={} a={} ov={} th={} wt={} f={} mr={} mu={} me={} mo={} mi={}",
                clean(&r.shape),
                p.join(";"),
                r.side,
                fmt(r.zb),
                fmt(r.pitch),
                fmt(r.over),
                fmt(r.thick),
                fmt(r.wt),
                r.fill as u8,
                clean(&r.roof),
                clean(&r.under),
                clean(&r.edge),
                clean(&r.out),
                clean(&r.inn)
            ) + &if r.stop.is_empty() { String::new() } else { format!(" st={}", r.stop.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(",")) }
                + &if r.attic.is_empty() { String::new() } else { format!(" at={}", clean(&r.attic)) }
                + &if r.holes.is_empty() {
                    String::new()
                } else {
                    format!(" ho={}", r.holes.iter().map(|h| format!("{},{},{},{},{}", clean(&h.kind).replace(',', ""), frac(h.fx), frac(h.fy), fmt(h.w), fmt(h.l))).collect::<Vec<_>>().join("|"))
                }
                + &if r.glass.is_empty() { String::new() } else { format!(" mg={}", clean(&r.glass)) }
                + &if r.frame.is_empty() { String::new() } else { format!(" mf={}", clean(&r.frame)) }
                + &if r.tops.is_empty() { String::new() } else { format!(" wz={}", r.tops.iter().map(|t| fmt(*t)).collect::<Vec<_>>().join(",")) }
        }
    };
    if let Some(g) = &b.group {
        t.push_str(&format!(" g={}", clean(g)));
    }
    t
}

pub fn parse(s: &str) -> Option<Built> {
    let mut it = s.split_whitespace();
    let kind = it.next()?;
    let kv: Vec<(&str, &str)> = it.filter_map(|t| t.split_once('=')).collect();
    let get = |k: &str| kv.iter().find(|(a, _)| *a == k).map(|(_, b)| *b);
    let group = get("g").map(str::to_string);
    let part = match kind {
        "wall1" => {
            let z = nums(get("z")?)?;
            if z.len() != 3 {
                return None;
            }
            let mut openings = Vec::new();
            if let Some(o) = get("o") {
                for x in o.split('|') {
                    let f: Vec<&str> = x.split(',').collect();
                    if f.len() != 6 && f.len() != 7 {
                        return None;
                    }
                    let n = |i: usize| f[i].parse::<f64>().ok();
                    openings.push(Opening { kind: f[0].to_string(), at: n(1)?, w: n(2)?, z0: n(3)?, h: n(4)?, arch: f[5] == "1", leaf: matches!(f.get(6), Some(&"1") | Some(&"2")), flip: f.get(6) == Some(&"2") });
                }
            }
            Part::Wall(Wall {
                a: v2(get("a")?)?,
                b: v2(get("b")?)?,
                bottom: z[0],
                base: z[1],
                top: z[2],
                t: get("t")?.parse().ok()?,
                mats: Mats { out: get("mo")?.into(), inn: get("mi")?.into(), edge: get("me")?.into() },
                openings,
                crenel: match get("bt") {
                    Some(v) => v.parse().ok()?,
                    None => 0.0,
                },
            })
        }
        "slab1" => {
            let z = nums(get("z")?)?;
            if z.len() != 2 {
                return None;
            }
            let poly: Option<Vec<V2>> = get("p")?.split(';').map(v2).collect();
            // a hole or ladder that does not read is dropped on its own; ladders are renumbered to the holes kept
            let read: Vec<Option<Vec<V2>>> = match get("h") {
                Some(h) => h.split('|').map(|x| x.split(';').map(v2).collect::<Option<Vec<V2>>>().filter(|p| p.len() >= 3)).collect(),
                None => Vec::new(),
            };
            let kept: Vec<Option<usize>> = read.iter().scan(0, |n, h| Some(h.as_ref().map(|_| { *n += 1; *n - 1 }))).collect();
            let holes: Vec<Vec<V2>> = read.into_iter().flatten().collect();
            let ladders = match get("l") {
                Some(l) => l
                    .split('|')
                    .filter_map(|x| {
                        let f: Vec<&str> = x.split(',').collect();
                        (f.len() == 3).then_some(())?;
                        let hole = (*kept.get(f[0].parse::<usize>().ok()?)?)?;
                        let z0 = f[2].parse::<f64>().ok().filter(|z| z.is_finite())?;
                        Some(HatchLadder { hole, edge: f[1].parse().ok()?, z0 })
                    })
                    .collect(),
                None => Vec::new(),
            };
            Part::Slab(Slab { kind: get("k")?.into(), poly: poly?, z0: z[0], z1: z[1], top: get("mt")?.into(), bottom: get("mb")?.into(), rim: get("mr")?.into(), holes, ladders })
        }
        "stair1" => {
            let z = nums(get("z")?)?;
            if z.len() != 3 {
                return None;
            }
            Part::Stair(Stair { a: v2(get("a")?)?, b: v2(get("b")?)?, w: get("w")?.parse().ok()?, bottom: z[0], z0: z[1], z1: z[2], tread: get("mt")?.into(), side: get("ms")?.into() })
        }
        "fence1" => {
            let z = nums(get("z")?)?;
            if z.len() != 2 {
                return None;
            }
            let gates = match get("o") {
                Some(o) => o.split('|').map(|g| v2(g).map(|v| (v[0], v[1]))).collect::<Option<Vec<_>>>()?,
                None => Vec::new(),
            };
            Part::Fence(Fence { kind: get("k")?.into(), a: v2(get("a")?)?, b: v2(get("b")?)?, bottom: z[0], base: z[1], h: get("h")?.parse().ok()?, mat: get("m")?.into(), gates, ground: get("gz").map(nums).unwrap_or(Some(Vec::new()))?, turn: get("sl") == Some("1") })
        }
        "ramp1" => {
            let z = nums(get("z")?)?;
            if z.len() != 3 {
                return None;
            }
            Part::Ramp(Ramp { a: v2(get("a")?)?, b: v2(get("b")?)?, w: get("w")?.parse().ok()?, bottom: z[0], z0: z[1], z1: z[2], top: get("mt")?.into(), side: get("ms")?.into() })
        }
        "roof1" => {
            let n = |k: &str| get(k).and_then(|v| v.parse::<f64>().ok());
            let rect: Option<Vec<V2>> = get("p")?.split(';').map(v2).collect();
            Part::Roof(Roof {
                shape: get("k")?.into(),
                rect: rect?,
                side: get("s")?.parse().ok()?,
                zb: n("z")?,
                pitch: n("a")?,
                over: n("ov")?,
                thick: n("th")?,
                wt: n("wt")?,
                fill: get("f")? == "1",
                stop: match get("st") {
                    Some(v) => v.split(',').map(|i| i.parse().ok()).collect::<Option<Vec<usize>>>()?,
                    None => Vec::new(),
                },
                roof: get("mr")?.into(),
                under: get("mu")?.into(),
                edge: get("me")?.into(),
                out: get("mo")?.into(),
                inn: get("mi")?.into(),
                attic: get("at").unwrap_or("").into(),
                // an opening that does not read is dropped on its own: the roof itself stays editable
                holes: match get("ho") {
                    Some(v) => v
                        .split('|')
                        .filter_map(|x| {
                            let f: Vec<&str> = x.split(',').collect();
                            if f.len() != 5 || f[0].is_empty() {
                                return None;
                            }
                            let n = |i: usize| f[i].parse::<f64>().ok().filter(|v| v.is_finite());
                            let h = super::roof::RoofHole { kind: f[0].into(), fx: n(1)?, fy: n(2)?, w: n(3)?, l: n(4)? };
                            (h.w > 0.0 && h.l > 0.0).then_some(h)
                        })
                        .collect(),
                    None => Vec::new(),
                },
                glass: get("mg").unwrap_or("").into(),
                frame: get("mf").unwrap_or("").into(),
                // tops of the walls under each side, when they are not all at the roof's foot
                tops: match get("wz") {
                    Some(v) => nums(v).filter(|t| t.iter().all(|x| x.is_finite())).unwrap_or_default(),
                    None => Vec::new(),
                },
            })
        }
        _ => return None,
    };
    Some(Built { part, group })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip() {
        let w = Wall {
            a: [0.0, 16.5],
            b: [256.0, 16.5],
            bottom: -24.0,
            base: 0.0,
            top: 144.0,
            t: 12.0,
            mats: Mats { out: "CS_ITALY/STONEWALL02".into(), inn: "WOOD/WOOD_INT_04".into(), edge: "WOOD/MILBEAMS002".into() },
            openings: vec![
                Opening { kind: "door".into(), at: 64.0, w: 48.0, z0: 0.0, h: 96.0, arch: true, leaf: false, flip: false },
                Opening { kind: "window".into(), at: 160.0, w: 40.0, z0: 48.0, h: 48.0, arch: false, leaf: true, flip: false },
                Opening { kind: "door".into(), at: 220.0, w: 32.0, z0: 0.0, h: 80.0, arch: false, leaf: true, flip: true },
            ],
            crenel: 24.0,
        };
        let b = Built { part: Part::Wall(w), group: Some("r3".into()) };
        let t = format(&b);
        assert!(t.len() < 1000);
        assert_eq!(parse(&t), Some(b));
        let s = Built { part: Part::Slab(Slab { kind: "floor".into(), poly: vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0]], z0: -8.0, z1: 0.0, top: "A".into(), bottom: "B".into(), rim: "C".into(), holes: vec![], ladders: vec![] }), group: None };
        assert_eq!(parse(&format(&s)), Some(s));
        let s = Built { part: Part::Slab(Slab { kind: "ceiling".into(), poly: vec![[0.0, 0.0], [100.0, 0.0], [100.0, 100.0], [0.0, 100.0]], z0: 136.0, z1: 144.0, top: "A".into(), bottom: "B".into(), rim: "C".into(), holes: vec![vec![[10.0, 10.0], [40.0, 10.0], [40.0, 30.0], [10.0, 30.0]], vec![[60.0, 60.0], [70.0, 60.0], [65.0, 70.0]]], ladders: vec![HatchLadder { hole: 0, edge: 1, z0: 8.5 }] }), group: Some("r1".into()) };
        assert_eq!(parse(&format(&s)), Some(s));
        assert_eq!(parse("wall1 a=0,0"), None);
        let r = Built {
            part: Part::Roof(Roof {
                shape: "hip".into(),
                rect: vec![[0.0, 0.0], [10.0, 0.0], [10.0, 8.0], [0.0, 8.0]],
                side: 1,
                zb: 144.0,
                pitch: 35.0,
                over: 16.0,
                thick: 8.0,
                wt: 12.0,
                fill: true,
                stop: vec![1, 3],
                roof: "WOOD/SHINGLES004".into(),
                under: "U".into(),
                edge: "E".into(),
                out: "O".into(),
                inn: "I".into(),
                attic: "shut".into(),
                holes: vec![crate::build::roof::RoofHole { kind: "window".into(), fx: 0.25, fy: 0.5, w: 40.0, l: 48.0 }, crate::build::roof::RoofHole { kind: "dormer".into(), fx: 0.75, fy: 0.3125, w: 72.0, l: 56.0 }],
                glass: "GLASS/GLASSWINDOW001A".into(),
                frame: String::new(),
                tops: vec![144.0, 120.0, 144.0, 130.5],
            }),
            group: Some("r2".into()),
        };
        assert_eq!(parse(&format(&r)), Some(r.clone()));
        assert!(format(&r).contains(" mg=GLASS/GLASSWINDOW001A"));
        // with the ready glass and front the recipe is what it always was
        let mut plain = r.clone();
        if let Part::Roof(x) = &mut plain.part {
            x.glass.clear();
        }
        let t = format(&plain);
        assert!(!t.contains(" mg=") && !t.contains(" mf="), "{t}");
        assert_eq!(parse(&t), Some(plain));
        // a roof saved before the choice is an attic
        let old = format(&r).replace(" at=shut", "");
        assert!(matches!(parse(&old).map(|b| b.part), Some(Part::Roof(x)) if x.attic.is_empty()));
        let s = Built {
            part: Part::Stair(Stair { a: [0.0, 8.0], b: [160.0, 8.0], w: 48.0, bottom: -8.0, z0: 4.0, z1: 148.0, tread: "T".into(), side: "S".into() }),
            group: None,
        };
        assert_eq!(parse(&format(&s)), Some(s));
        let f = Built {
            part: Part::Fence(Fence { kind: "stake".into(), a: [0.0, 0.0], b: [96.0, 32.0], bottom: -16.0, base: 0.0, h: 56.0, mat: "M".into(), gates: vec![(40.0, 48.0)], ground: vec![-4.0, 0.0, 6.0, 10.0], turn: true }),
            group: Some("r1".into()),
        };
        assert_eq!(parse(&format(&f)), Some(f));
        let r = Built { part: Part::Ramp(Ramp { a: [0.0, 0.0], b: [64.0, 0.0], w: 48.0, bottom: 0.0, z0: 0.0, z1: 32.0, top: "T".into(), side: "S".into() }), group: None };
        assert_eq!(parse(&format(&r)), Some(r));
    }

    #[test]
    fn a_bad_opening_or_ladder_is_dropped_and_the_part_stays() {
        let roof = "roof1 k=gable p=0,0;256,0;256,192;0,192 s=0 z=128 a=40 ov=12 th=8 wt=8 f=1 mr=R mu=U me=E mo=O mi=I";
        let Some(Built { part: Part::Roof(r), .. }) = parse(&format!("{roof} ho=window,0.3,0.2,32,40|hatch,0.5,x,32,32|dormer,0.1,0.2|window,0.6,0.7,0,40")) else {
            panic!("the roof is lost")
        };
        assert_eq!(r.holes.len(), 1);
        assert_eq!((r.holes[0].kind.as_str(), r.holes[0].fx), ("window", 0.3));

        let slab = "slab1 k=ceiling p=0,0;256,0;256,192;0,192 z=120,128 mt=T mb=B mr=R";
        // the first hole does not read: the ladder on the second goes over to it as hole 0, the one on the bad
        // hole and the one past the end are dropped
        let Some(Built { part: Part::Slab(s), .. }) = parse(&format!("{slab} h=1,2|100,80;148,80;148,120;100,120 l=0,1,0|1,1,0|5,0,0|1,x,0")) else {
            panic!("the ceiling is lost")
        };
        assert_eq!(s.holes.len(), 1);
        assert_eq!(s.ladders, vec![HatchLadder { hole: 0, edge: 1, z0: 0.0 }]);
        // an empty hole never reaches the ladder's maths
        let mut bad = s.clone();
        bad.holes[0].clear();
        assert!(super::super::hatch::brushes(&bad, &bad.ladders[0]).is_empty());
        assert!(super::super::hatch::fits(&bad, &bad.ladders[0]).is_err());
    }
}
