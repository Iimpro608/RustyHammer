//! «Применить всё равно» for a terrain record the generator outran: the stored shape is laid over the ground the
//! generator makes now, after a confirm that says what goes.

use bevy::prelude::*;
use bevy_egui::egui;
use serde_json::Value;

use crate::actions::{Action, Actions};
use crate::brushes::{BrushReq, Brushes, Stale};
use crate::editor::Editor;
use crate::ui::theme;

const ASK: &str = "disp_stale_ask";

/// The terrain brush the record was made on: same sides and textures, centre where the record left it.
fn target(b: &Brushes, st: &Stale) -> Option<u64> {
    let m = st.missing.first()?;
    let mut mats = m.mats.clone();
    mats.sort();
    b.info
        .iter()
        .filter(|(_, i)| i.geo.disp && i.key.sides == m.sides && i.key.mats == mats)
        .map(|(id, i)| (*id, (0..3).map(|k| (i.key.center[k] - m.center[k]).powi(2)).sum::<f64>().sqrt()))
        .filter(|(_, d)| *d <= 2.0)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(id, _)| id)
}

pub fn can_apply(b: &Brushes, st: &Stale) -> bool {
    !st.sides.is_empty() && target(b, st).is_some()
}

fn kv(line: &str) -> Option<(&str, &str)> {
    let t = line.trim();
    let t = t.strip_prefix('"')?;
    let (k, rest) = t.split_once('"')?;
    let v = rest.trim().strip_prefix('"')?.strip_suffix('"')?;
    Some((k, v))
}

/// Material and plane points to 0.01, as owner_edits.side_ref writes them.
fn side_ref(material: &str, plane: &str) -> (String, String) {
    let nums: Vec<String> = plane
        .replace(['(', ')'], " ")
        .split_whitespace()
        .filter_map(|c| c.parse::<f64>().ok())
        .map(|c| format!("{}", (c * 100.0 + 0.5).floor() as i64))
        .collect();
    (material.to_uppercase(), nums.join(","))
}

fn render(name: &str, rec: &Value, depth: usize, nl: &str, out: &mut String) -> Option<()> {
    let t = "\t".repeat(depth);
    out.push_str(&format!("{t}{name}{nl}{t}{{{nl}"));
    for p in rec.get("kv")?.as_array()? {
        out.push_str(&format!("{t}\t\"{}\" \"{}\"{nl}", p.get(0)?.as_str()?, p.get(1)?.as_str()?));
    }
    for s in rec.get("subs")?.as_array()? {
        render(s.get("name")?.as_str()?, s, depth + 1, nl, out)?;
    }
    out.push_str(&format!("{t}}}{nl}"));
    Some(())
}

/// A side of the brush text: its material, plane and the line span of its dispinfo block.
struct Side {
    material: String,
    plane: String,
    disp: Option<(usize, usize)>,
    power: Option<String>,
}

fn sides(lines: &[&str]) -> Vec<Side> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < lines.len() {
        if lines[i].trim() != "side" {
            i += 1;
            continue;
        }
        let mut s = Side { material: String::new(), plane: String::new(), disp: None, power: None };
        let mut depth = 0i32;
        let mut j = i + 1;
        let mut disp_at = None;
        while j < lines.len() {
            let l = lines[j].trim();
            if l == "{" {
                depth += 1;
            } else if l == "}" {
                depth -= 1;
                if depth == 1 {
                    if let Some(a) = disp_at.take() {
                        s.disp = Some((a, j));
                    }
                }
                if depth == 0 {
                    break;
                }
            } else if depth == 1 {
                if l == "dispinfo" {
                    disp_at = Some(j);
                } else if let Some((k, v)) = kv(l) {
                    match k {
                        "material" => s.material = v.to_string(),
                        "plane" => s.plane = v.to_string(),
                        _ => {}
                    }
                }
            } else if depth == 2 && disp_at.is_some() {
                if let Some(("power", v)) = kv(l) {
                    s.power = Some(v.to_string());
                }
            }
            j += 1;
        }
        out.push(s);
        i = j + 1;
    }
    out
}

/// The brush text with the record's dispinfo blocks laid in, and how many sides took one.
fn lay(text: &str, rec_sides: &[Value], nl: &str) -> Result<(String, usize), String> {
    let lines: Vec<&str> = text.split(nl).collect();
    let found = sides(&lines);
    let mut repl: Vec<(usize, usize, String)> = Vec::new();
    for rs in rec_sides {
        let want = rs.get("side").ok_or("record side")?;
        let (Some(m), Some(p)) = (want.get("material").and_then(|v| v.as_str()), want.get("plane").and_then(|v| v.as_str())) else {
            return Err("в правке повреждена запись стороны".into());
        };
        let s = found
            .iter()
            .find(|s| s.disp.is_some() && side_ref(&s.material, &s.plane) == (m.to_uppercase(), p.to_string()))
            .ok_or("этой стороны земли больше нет — рельеф наложить некуда")?;
        let d = rs.get("dispinfo").ok_or("record dispinfo")?;
        let power = d.get("kv").and_then(|k| k.as_array()).and_then(|a| a.iter().find(|p| p.get(0).and_then(|v| v.as_str()) == Some("power"))).and_then(|p| p.get(1)?.as_str());
        if power.is_some() && power != s.power.as_deref() {
            return Err("генератор сменил густоту этой земли — рельеф из правки на неё не ложится".into());
        }
        let (a, b) = s.disp.unwrap();
        let depth = lines[a].len() - lines[a].trim_start_matches('\t').len();
        let mut t = String::new();
        render("dispinfo", d, depth, nl, &mut t).ok_or("в правке повреждён рельеф")?;
        repl.push((a, b, t.trim_end_matches(nl).to_string()));
    }
    repl.sort_by_key(|r| std::cmp::Reverse(r.0));
    let mut out: Vec<String> = lines.iter().map(|s| s.to_string()).collect();
    let n = repl.len();
    for (a, b, t) in repl {
        out.splice(a..=b, [t]);
    }
    Ok((out.join(nl), n))
}

/// stale_apply for a disp_edit record: (solid, new text, its owner) or why not, in Russian.
pub fn apply(world: &World, st: &Stale) -> Result<(u64, String, crate::doc::SolidOwner), String> {
    let b = world.resource::<Brushes>();
    let ed = world.resource::<Editor>();
    if st.sides.is_empty() {
        return Err("в правке нет сохранённого рельефа".into());
    }
    let id = target(b, st).ok_or("земли, на которой делали правку, больше нет")?;
    let (Some(text), Some(owner)) = (ed.doc.solid(id), ed.doc.solid_owner(id)) else {
        return Err("земли, на которой делали правку, больше нет".into());
    };
    let (new, _) = lay(text, &st.sides, ed.doc.line_break())?;
    Ok((id, new, owner.clone()))
}

pub fn ask(ctx: &egui::Context, key: &str) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::new(ASK), key.to_string()));
}

pub fn modal(ctx: &egui::Context, b: &Brushes, actions: &mut Actions) {
    let Some(key) = ctx.data(|d| d.get_temp::<String>(egui::Id::new(ASK))) else { return };
    let Some(st) = b.stale.iter().find(|s| s.id == key) else {
        ctx.data_mut(|d| d.remove::<String>(egui::Id::new(ASK)));
        return;
    };
    let n = st.sides.len();
    let mut done = false;
    egui::Modal::new(egui::Id::new("disp_stale_modal")).show(ctx, |ui| {
        ui.set_max_width(420.0);
        ui.label(egui::RichText::new("Наложить рельеф из правки?").strong().size(16.0));
        ui.label(format!(
            "Генератор переделал эту землю после вашей правки. Если наложить, на {} ляжут ваш сохранённый рельеф и краска: \
             всё, что генератор сделал здесь заново, пропадёт, а края могут не сойтись с соседней землёй.",
            match (n % 10, n % 100) {
                (1, x) if x != 11 => format!("{n} участок земли"),
                (2..=4, x) if !(12..=14).contains(&x) => format!("{n} участка земли"),
                _ => format!("{n} участков земли"),
            }
        ));
        ui.label("Отменить можно Ctrl+Z.");
        ui.horizontal(|ui| {
            let y = ui.button(egui::RichText::new("Наложить").color(theme::WARN));
            theme::mark(ui.ctx(), "disp_stale:yes", y.rect);
            if y.clicked() {
                actions.push(Action::Brush(BrushReq { op: "stale_apply".into(), rec: Some(key.clone()), ..Default::default() }));
                done = true;
            }
            let c = ui.button("Отмена");
            theme::mark(ui.ctx(), "disp_stale:no", c.rect);
            if c.clicked() || ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                done = true;
            }
        });
    });
    if done {
        ctx.data_mut(|d| d.remove::<String>(egui::Id::new(ASK)));
    }
}
