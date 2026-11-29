//! `--light-check <bsp> [shots dir]`: reads the light of a compiled map and compares it with the light
//! value the game reported at the positions of in-game screenshots (render.GetLightColor in the shot
//! sidecar json). Offline; prints a table.

use std::path::Path;

use crate::litbsp::{self as bsp, Bsp, LightType};

pub fn run(args: &[String]) {
    let Some(bsp_path) = args.first() else {
        eprintln!("usage: --light-check <map.bsp> [shots dir]");
        std::process::exit(2)
    };
    let t = std::time::Instant::now();
    let b = match Bsp::open(Path::new(bsp_path)) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(1)
        }
    };
    println!("read in {:.2} s: v{} rev {} flags {:#x}", t.elapsed().as_secs_f32(), b.version, b.map_revision, b.flags);
    println!(
        "planes {} texinfo {} verts {} disps {} models {} nodes {} leafs {} ents {} static props {} vhv {}",
        b.planes.len(),
        b.texinfo.len(),
        b.verts.len(),
        b.disps.len(),
        b.models.len(),
        b.nodes.len(),
        b.leafs.len(),
        b.entities.len(),
        b.static_props.len(),
        b.vhv.len()
    );
    for (name, s) in [("ldr", &b.ldr), ("hdr", &b.hdr)] {
        if let Some(s) = s {
            let kinds = s.worldlights.iter().fold(std::collections::BTreeMap::new(), |mut m, l| {
                *m.entry(format!("{:?}", l.kind)).or_insert(0) += 1;
                m
            });
            println!(
                "{name}: faces {} lighting {} B, worldlights {} {:?}, ambient leafs {} samples {}",
                s.faces.len(),
                s.lighting.len(),
                s.worldlights.len(),
                kinds,
                s.leaf_ambient_index.len(),
                s.ambient.len()
            );
            for l in s.worldlights.iter().filter(|l| matches!(l.kind, LightType::Sky | LightType::SkyAmbient | LightType::Spot)).take(4) {
                println!("  {:?}: intensity {:?} normal {:?} @{:?}", l.kind, l.intensity, l.normal, l.origin);
            }
            for l in s.worldlights.iter().filter(|l| l.kind == LightType::Point).take(3) {
                println!(
                    "  point @{:?}: intensity {:?} c {} l {} q {} radius {} flags {}",
                    l.origin, l.intensity, l.constant, l.linear, l.quadratic, l.radius, l.flags
                );
            }
        }
    }
    if let Some(set) = b.set(false) {
        // which way do faces point: plane normal (with side) against the winding of their corners
        let mut agree = [0usize; 2];
        let mut disagree = [0usize; 2];
        for f in set.faces.iter().take(20000) {
            let v = b.face_verts(f);
            if v.len() < 3 {
                continue;
            }
            let a = bevy::math::Vec3::from_array(v[0]);
            let mut w = bevy::math::Vec3::ZERO;
            for k in 1..v.len() - 1 {
                w += (bevy::math::Vec3::from_array(v[k]) - a).cross(bevy::math::Vec3::from_array(v[k + 1]) - a);
            }
            let n = bevy::math::Vec3::from_array(b.planes[f.plane as usize].n);
            let s = (f.side != 0) as usize;
            if w.dot(n) > 0.0 { agree[s] += 1 } else { disagree[s] += 1 }
        }
        println!("winding·plane > 0 (side 0, side 1): {agree:?}; < 0: {disagree:?}");
    }
    if let Some(set) = b.set(false) {
        // light entities read the way vrad reads them, against the world lights vrad wrote
        let (mut n, mut worst_i, mut worst_a) = (0, 0.0f32, 0.0f32);
        for (k, e) in b.entities.iter().enumerate() {
            let get = |key: &str| bsp::kv_get(e, key).map(|s| s.to_string());
            let cls = get("classname").unwrap_or_default();
            let Some(l) = crate::litbake::parse_light(k as u64, &cls, &get) else { continue };
            let Some(w) = set.worldlights.iter().find(|w| (bevy::math::Vec3::from_array(w.origin) - l.origin).length() < 1.0) else { continue };
            n += 1;
            let di = (bevy::math::Vec3::from_array(w.intensity) - l.intensity).abs().max_element() / l.intensity.max_element().max(1e-6);
            let da = (w.constant - l.attn[0]).abs().max((w.linear - l.attn[1]).abs()).max((w.quadratic - l.attn[2]).abs());
            worst_i = worst_i.max(di);
            worst_a = worst_a.max(da);
        }
        println!("light entities vs world lights: {n} matched, worst intensity error {:.2e} (relative), worst attenuation error {worst_a:.2e}", worst_i);
    }
    let Some(dir) = args.get(1) else { return };
    let set = b.set(false).expect("no light set");
    {
        let p = [-11264.0, -4608.0, -20.0];
        let li = b.leaf_at(p);
        let leaf = b.leafs[li];
        let (n, first) = set.leaf_ambient_index[li];
        println!("probe leaf {li} contents {} cluster {} box {:?}-{:?} samples {n} @{first}", leaf.contents, leaf.cluster, leaf.mins, leaf.maxs);
        for s in set.ambient.iter().skip(first as usize).take(n.min(3) as usize) {
            println!("  pos {:?} cube {:?}", s.pos, s.cube);
        }
        let nz = set.ambient.iter().filter(|s| s.cube.iter().any(|c| c[0] + c[1] + c[2] > 0.01)).count();
        println!("ambient samples brighter than 0.01: {nz} of {}", set.ambient.len());
        let raw_max = set.ambient.iter().flat_map(|s| s.cube.iter()).fold(0.0f32, |m, c| m.max(c[0]).max(c[1]).max(c[2]));
        println!("ambient max {raw_max}");
        let mut l: Vec<f32> = set.lighting.chunks_exact(4).map(|c| {
            let v = bsp::rgbe(c);
            0.2126 * v[0] + 0.7152 * v[1] + 0.0722 * v[2]
        }).collect();
        l.sort_by(|a, b| a.partial_cmp(b).unwrap());
        let q = |f: f32| l[((l.len() - 1) as f32 * f) as usize];
        println!("luxel luminance (/255): p10 {} p50 {} p90 {} p99 {} max {}", q(0.1), q(0.5), q(0.9), q(0.99), q(1.0));
        let exps: std::collections::BTreeMap<i8, usize> = set.lighting.chunks_exact(4).fold(Default::default(), |mut m, c| {
            *m.entry(c[3] as i8).or_insert(0) += 1;
            m
        });
        println!("luxel exponents {exps:?}");
    }
    let mut rows = Vec::new();
    let mut files: Vec<_> = std::fs::read_dir(dir).map(|r| r.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    files.sort();
    for p in files {
        if p.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let Ok(txt) = std::fs::read_to_string(&p) else { continue };
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&txt) else { continue };
        let num3 = |k: &str| -> Option<[f32; 3]> {
            let a = v.get(k)?.as_array()?;
            Some([a.first()?.as_f64()? as f32, a.get(1)?.as_f64()? as f32, a.get(2)?.as_f64()? as f32])
        };
        let (Some(pos), Some(light)) = (num3("position"), num3("light")) else { continue };
        if v.get("fullbright").and_then(|f| f.as_i64()).unwrap_or(0) != 0 {
            continue;
        }
        for (tag, dz) in [("feet", 0.0f32), ("eye", 64.0)] {
            let q = [pos[0], pos[1], pos[2] + dz];
            let cube = b.ambient_cube(set, q).unwrap_or([[0.0; 3]; 6]);
            let mut avg = [0.0f32; 3];
            for c in &cube {
                for k in 0..3 {
                    avg[k] += c[k] / 6.0;
                }
            }
            let mut direct = [0.0f32; 3];
            for l in &set.worldlights {
                if l.kind == LightType::Sky {
                    continue;
                }
                if let Some((r, _)) = bsp::light_at(l, q) {
                    for k in 0..3 {
                        direct[k] += l.intensity[k] * r;
                    }
                }
            }
            let name = p.file_stem().unwrap().to_string_lossy().to_string();
            if tag == "eye" { println!("{name}: game {light:?} cube {:?}", cube.iter().map(|c| [c[0] * 255.0, c[1] * 255.0, c[2] * 255.0]).collect::<Vec<_>>()); }
            rows.push((name, tag, light, avg, direct));
        }
    }
    let lum = |c: [f32; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
    println!("{:<22} {:>4} {:>8} {:>8} {:>8} {:>8}", "shot", "at", "game", "amb", "direct", "sum");
    for (name, tag, g, a, d) in &rows {
        let s = [a[0] + d[0], a[1] + d[1], a[2] + d[2]];
        println!("{:<22} {:>4} {:>8.4} {:>8.4} {:>8.4} {:>8.4}", name, tag, lum(*g), lum(*a), lum(*d), lum(s));
    }
}
