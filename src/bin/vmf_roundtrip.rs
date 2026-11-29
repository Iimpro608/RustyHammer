//! VMF round trip through source-vmf: parse, write to a temp file, then compare the two files
//! block by block with an independent KeyValues reader. The input file is only read.
//!
//! usage: vmf_roundtrip <map.vmf> [<out.vmf>]
//!        vmf_roundtrip --compare <a.vmf> <b.vmf>

#[allow(dead_code)]
#[path = "../kv.rs"]
mod kv;

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::time::Instant;

use kv::{Node, Value};

#[derive(Default)]
struct Diffs {
    counts: BTreeMap<&'static str, usize>,
    examples: BTreeMap<&'static str, Vec<String>>,
}

impl Diffs {
    fn add(&mut self, cat: &'static str, msg: String) {
        *self.counts.entry(cat).or_default() += 1;
        let e = self.examples.entry(cat).or_default();
        if e.len() < 12 {
            e.push(msg);
        }
    }
}

fn kvs(n: &[Node]) -> Vec<(String, &str)> {
    n.iter().filter_map(|c| c.str().map(|v| (c.key.to_ascii_lowercase(), v))).collect()
}

fn blocks(n: &[Node]) -> Vec<&Node> {
    n.iter().filter(|c| matches!(c.value, Value::Block(_))).collect()
}

fn numeric_equal(a: &str, b: &str) -> bool {
    let pa: Vec<&str> = a.split(|c: char| c.is_whitespace() || "()[]{}".contains(c)).filter(|s| !s.is_empty()).collect();
    let pb: Vec<&str> = b.split(|c: char| c.is_whitespace() || "()[]{}".contains(c)).filter(|s| !s.is_empty()).collect();
    if pa.len() != pb.len() || pa.is_empty() {
        return false;
    }
    pa.iter().zip(&pb).all(|(x, y)| match (x.parse::<f64>(), y.parse::<f64>()) {
        (Ok(p), Ok(q)) => (p - q).abs() <= 1e-6 * p.abs().max(1.0),
        _ => x == y,
    })
}

fn id_of(n: &Node) -> Option<&str> {
    n.get("id")
}

fn cmp_block(path: &str, a: &[Node], b: &[Node], d: &mut Diffs) {
    let ka = kvs(a);
    let kb = kvs(b);
    if ka != kb {
        let mut ma: HashMap<&str, Vec<&str>> = HashMap::new();
        let mut mb: HashMap<&str, Vec<&str>> = HashMap::new();
        for (k, v) in &ka {
            ma.entry(k.as_str()).or_default().push(v);
        }
        for (k, v) in &kb {
            mb.entry(k.as_str()).or_default().push(v);
        }
        let mut differs = false;
        for (k, va) in &ma {
            match mb.get(k) {
                None => {
                    differs = true;
                    d.add("key missing after round trip", format!("{path}: \"{k}\" = {:?}", va));
                }
                Some(vb) if va != vb => {
                    differs = true;
                    if va.len() == vb.len() && va.iter().zip(vb).all(|(x, y)| numeric_equal(x, y)) {
                        d.add("value reformatted (same number)", format!("{path}: \"{k}\" {:?} -> {:?}", va, vb));
                    } else {
                        d.add("value changed", format!("{path}: \"{k}\" {:?} -> {:?}", va, vb));
                    }
                }
                _ => {}
            }
        }
        for (k, vb) in &mb {
            if !ma.contains_key(k) {
                differs = true;
                d.add("key added by round trip", format!("{path}: \"{k}\" = {:?}", vb));
            }
        }
        if !differs {
            d.add("key order changed", format!("{path}"));
        }
    }

    let ba = blocks(a);
    let bb = blocks(b);
    let mut ga: BTreeMap<String, Vec<&Node>> = BTreeMap::new();
    let mut gb: BTreeMap<String, Vec<&Node>> = BTreeMap::new();
    for n in &ba {
        ga.entry(n.key.to_ascii_lowercase()).or_default().push(n);
    }
    for n in &bb {
        gb.entry(n.key.to_ascii_lowercase()).or_default().push(n);
    }
    let order_a: Vec<String> = ba.iter().map(|n| n.key.to_ascii_lowercase()).collect();
    let order_b: Vec<String> = bb.iter().map(|n| n.key.to_ascii_lowercase()).collect();
    if order_a != order_b && ga.keys().eq(gb.keys()) && ga.iter().all(|(k, v)| gb[k].len() == v.len()) {
        d.add("child block order changed", format!("{path}"));
    }
    for (name, la) in &ga {
        let empty = Vec::new();
        let lb = gb.get(name).unwrap_or(&empty);
        if la.len() != lb.len() {
            d.add("block count differs", format!("{path}/{name}: {} -> {}", la.len(), lb.len()));
        }
        let all_ids = la.iter().all(|n| id_of(n).is_some()) && lb.iter().all(|n| id_of(n).is_some());
        if all_ids {
            let mb: HashMap<&str, &Node> = lb.iter().map(|n| (id_of(n).unwrap(), *n)).collect();
            let pos_a: Vec<&str> = la.iter().map(|n| id_of(n).unwrap()).collect();
            let pos_b: Vec<&str> = lb.iter().map(|n| id_of(n).unwrap()).collect();
            let ma: std::collections::HashSet<&str> = pos_a.iter().copied().collect();
            let same_set = la.len() == lb.len() && pos_b.iter().all(|id| ma.contains(id));
            if pos_a != pos_b && same_set {
                d.add("same blocks, different order", format!("{path}/{name}"));
            }
            for id in pos_b.iter().filter(|id| !ma.contains(*id)) {
                d.add("block added", format!("{path}/{name}[id={id}]"));
            }
            for n in la {
                let id = id_of(n).unwrap();
                match mb.get(id) {
                    Some(m) => cmp_block(&format!("{path}/{name}[id={id}]"), n.children(), m.children(), d),
                    None => d.add("block lost", format!("{path}/{name}[id={id}]")),
                }
            }
        } else {
            for (i, (x, y)) in la.iter().zip(lb.iter()).enumerate() {
                cmp_block(&format!("{path}/{name}[{i}]"), x.children(), y.children(), d);
            }
        }
    }
    for name in gb.keys() {
        if !ga.contains_key(name) {
            d.add("block added by round trip", format!("{path}/{name} x{}", gb[name].len()));
        }
    }
}

fn count(n: &[Node], out: &mut BTreeMap<String, usize>) {
    for c in n {
        if let Value::Block(ch) = &c.value {
            *out.entry(c.key.to_ascii_lowercase()).or_default() += 1;
            count(ch, out);
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(input) = args.first() else {
        eprintln!("usage: vmf_roundtrip <map.vmf> [<out.vmf>]");
        std::process::exit(2);
    };
    if input == "--compare" && args.len() == 3 {
        let a = kv::parse(&std::fs::read_to_string(&args[1]).expect("read a"));
        let b = kv::parse(&std::fs::read_to_string(&args[2]).expect("read b"));
        let mut d = Diffs::default();
        cmp_block("", &a, &b, &mut d);
        for (cat, n) in &d.counts {
            println!("  {cat}: {n}");
            for e in &d.examples[cat] {
                println!("      {e}");
            }
        }
        return;
    }
    let input = PathBuf::from(input);
    let out = args
        .get(1)
        .map(PathBuf::from)
        .unwrap_or_else(|| std::env::temp_dir().join("wfedit_roundtrip.vmf"));
    if out.canonicalize().ok() == input.canonicalize().ok() {
        eprintln!("refusing to overwrite the input");
        std::process::exit(2);
    }
    let text = std::fs::read_to_string(&input).expect("read input");

    let t = Instant::now();
    let vmf = match source_vmf::VmfFile::parse(&text) {
        Ok(v) => v,
        Err(e) => {
            println!("source-vmf failed to parse: {e}");
            std::process::exit(1);
        }
    };
    let parse_s = t.elapsed().as_secs_f32();
    let t = Instant::now();
    let written = vmf.to_vmf_string();
    let write_s = t.elapsed().as_secs_f32();
    std::fs::write(&out, &written).expect("write output");
    println!("input:  {} ({} bytes)", input.display(), text.len());
    println!("output: {} ({} bytes)", out.display(), written.len());
    println!("source-vmf parse {:.2} s, write {:.2} s, warnings {} (+{} suppressed)", parse_s, write_s, vmf.warnings.len(), vmf.suppressed_warnings);
    for w in vmf.warnings.iter().take(10) {
        println!("  warning: {w}");
    }
    println!("byte-identical: {}", written == text);

    let a = kv::parse(&text);
    let b = kv::parse(&written);
    let mut ca = BTreeMap::new();
    let mut cb = BTreeMap::new();
    count(&a, &mut ca);
    count(&b, &mut cb);
    println!("\nblock counts (original -> round trip):");
    let names: std::collections::BTreeSet<&String> = ca.keys().chain(cb.keys()).collect();
    for n in names {
        let x = ca.get(n).copied().unwrap_or(0);
        let y = cb.get(n).copied().unwrap_or(0);
        println!("  {:<20} {:>8} -> {:>8}{}", n, x, y, if x != y { "   <-- differs" } else { "" });
    }
    let kv_a: usize = {
        fn k(n: &[Node]) -> usize {
            n.iter().map(|c| match &c.value { Value::Str(_) => 1, Value::Block(ch) => k(ch) }).sum()
        }
        k(&a)
    };
    let kv_b: usize = {
        fn k(n: &[Node]) -> usize {
            n.iter().map(|c| match &c.value { Value::Str(_) => 1, Value::Block(ch) => k(ch) }).sum()
        }
        k(&b)
    };
    println!("  {:<20} {:>8} -> {:>8}", "key-value lines", kv_a, kv_b);

    let mut d = Diffs::default();
    cmp_block("", &a, &b, &mut d);
    if d.counts.is_empty() {
        println!("\nsemantic comparison: no differences");
    } else {
        println!("\nsemantic differences by kind:");
        for (cat, n) in &d.counts {
            println!("  {cat}: {n}");
            for e in &d.examples[cat] {
                println!("      {e}");
            }
        }
    }
}
