//! Outputs of an entity (the `connections` block): rows read and written in the file's own form, and the
//! `io` command that edits keyvalues and outputs of any entity, brush entities included, as one undo step.

use bevy::prelude::*;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::actions::ActionResult;
use crate::doc::Head;
use crate::editor::Editor;

/// One output row: `"OnPressed" "door1,Open,,0,-1"`.
#[derive(Clone, Debug, PartialEq)]
pub struct Output {
    pub event: String,
    pub target: String,
    pub input: String,
    pub param: String,
    /// Seconds as written (`0`, `1.5`).
    pub delay: String,
    /// How many times it fires; `-1` without end.
    pub times: String,
    /// Hammer of Source 2013 separates with commas; later Hammers with the escape character.
    pub sep: char,
}

impl Output {
    pub fn new(event: &str, target: &str, input: &str) -> Output {
        Output { event: event.into(), target: target.into(), input: input.into(), param: String::new(), delay: "0".into(), times: "-1".into(), sep: ',' }
    }

    pub fn value(&self) -> String {
        let s = self.sep;
        format!("{}{s}{}{s}{}{s}{}{s}{}", self.target, self.input, self.param, self.delay, self.times)
    }

    /// The value part of a row. A parameter may hold the separator itself (`AddOutput` strings): the first
    /// two fields and the last two are fixed, the rest is the parameter.
    pub fn parse(event: &str, value: &str) -> Option<Output> {
        let sep = if value.contains('\u{1b}') { '\u{1b}' } else { ',' };
        let parts: Vec<&str> = value.split(sep).collect();
        if parts.len() < 5 {
            return None;
        }
        let n = parts.len();
        Some(Output {
            event: event.into(),
            target: parts[0].into(),
            input: parts[1].into(),
            param: parts[2..n - 2].join(&sep.to_string()),
            delay: parts[n - 2].into(),
            times: parts[n - 1].into(),
            sep,
        })
    }

    pub fn delay_s(&self) -> f32 {
        self.delay.trim().parse().unwrap_or(0.0)
    }
}

/// Rows of a connections block, in file order. Lines that are not outputs are skipped.
pub fn rows(conn: &str) -> Vec<Output> {
    conn.lines()
        .filter_map(|l| {
            let t = l.trim();
            let rest = t.strip_prefix('"')?;
            let ke = rest.find('"')?;
            let v = rest[ke + 1..].trim_start().strip_prefix('"')?;
            Output::parse(&rest[..ke], &v[..v.rfind('"')?])
        })
        .collect()
}

/// A connections block for these rows, as Hammer writes it inside an entity; empty for none.
pub fn block(rows: &[Output], nl: &str) -> String {
    if rows.is_empty() {
        return String::new();
    }
    let mut s = format!("\tconnections{nl}\t{{{nl}");
    for o in rows {
        s.push_str(&format!("\t\t\"{}\" \"{}\"{nl}", o.event, o.value()));
    }
    s.push_str(&format!("\t}}{nl}"));
    s
}

/// The block for `rows`, keeping `old` as written when the rows did not change.
pub fn block_keep(old: &str, rows_now: &[Output], nl: &str) -> String {
    if rows(old) == rows_now { old.to_string() } else { block(rows_now, nl) }
}

pub fn row_json(o: &Output) -> Value {
    json!({"event": o.event, "target": o.target, "input": o.input, "param": o.param, "delay": o.delay, "times": o.times})
}

/// Whether a target field names this entity: names match without case, and `name*` matches by its start.
pub fn names(target: &str, name: &str) -> bool {
    if name.is_empty() {
        return false;
    }
    match target.strip_suffix('*') {
        Some(p) => name.to_ascii_lowercase().starts_with(&p.to_ascii_lowercase()),
        None => target.eq_ignore_ascii_case(name),
    }
}

// ------------------------------------------------------------------------------------------ undo

/// Keyvalues and outputs of several entities as one undo step. A point entity goes through the usual
/// change of its whole state; a brush entity changes only its own part, its brushes stay.
pub fn apply_heads(world: &mut World, label: &str, heads: Vec<(u64, Head)>, stroke: Option<u64>) -> Result<(), String> {
    let mut points = Vec::new();
    let mut others = Vec::new();
    {
        let ed = world.resource::<Editor>();
        for (id, h) in heads {
            if ed.doc.is_point(id) {
                let mut e = ed.doc.get(id).cloned().ok_or_else(|| format!("no entity {id}"))?;
                e.kv = h.kv;
                e.set_conn(&h.conn);
                points.push((id, Some(e)));
            } else {
                let before = ed.doc.head(id).ok_or_else(|| format!("no entity {id}"))?;
                if before != h {
                    others.push((id, before, h));
                }
            }
        }
    }
    crate::editor::apply_full(world, label, points, others, stroke).map(|_| ())
}

// ------------------------------------------------------------------------------------------ the command

/// The entity goes in `ent`: `id` on the port numbers the request itself.
#[derive(Deserialize, Debug, Clone)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub enum IoReq {
    /// Keyvalues and outputs of an entity (a point or a brush entity), and the outputs aimed at it.
    Get {
        #[serde(rename = "ent")]
        id: u64,
    },
    /// Sets keyvalues; a null value removes the key.
    Set {
        #[serde(rename = "ent")]
        id: u64,
        kv: Map<String, Value>,
    },
    /// Adds an output row.
    Add {
        #[serde(rename = "ent")]
        id: u64,
        event: String,
        target: String,
        input: String,
        #[serde(default)]
        param: String,
        #[serde(default)]
        delay: Option<f32>,
        #[serde(default)]
        times: Option<i32>,
    },
    /// Removes the output row at `index` (as `get` lists them).
    Remove {
        #[serde(rename = "ent")]
        id: u64,
        index: usize,
    },
    /// Every entity with outputs or a name: id, class, name, rows.
    List,
}

fn head_json(id: u64, h: &Head, doc: &crate::doc::Doc) -> Value {
    let name = h.get("targetname").unwrap_or("").to_string();
    let incoming: Vec<Value> = if name.is_empty() {
        Vec::new()
    } else {
        doc.heads()
            .into_iter()
            .flat_map(|(from, fh)| rows(&fh.conn).into_iter().filter(|o| names(&o.target, &name)).map(move |o| json!({"from": from, "event": o.event, "input": o.input})))
            .collect()
    };
    json!({
        "id": id,
        "class": h.class(),
        "brush": doc.is_brush_ent(id),
        "kv": h.kv.iter().map(|(k, v)| json!([k, v])).collect::<Vec<_>>(),
        "outputs": rows(&h.conn).iter().map(row_json).collect::<Vec<_>>(),
        "incoming": incoming,
    })
}

pub fn action(world: &mut World, r: IoReq) -> ActionResult {
    let head = |world: &World, id: u64| world.get_resource::<Editor>().ok_or("Карта не открыта".to_string()).and_then(|ed| ed.doc.head(id).ok_or(format!("no entity {id}")));
    match r {
        IoReq::Get { id } => {
            let h = head(world, id)?;
            Ok(head_json(id, &h, &world.resource::<Editor>().doc))
        }
        IoReq::List => {
            let doc = &world.get_resource::<Editor>().ok_or("Карта не открыта")?.doc;
            Ok(json!(doc
                .heads()
                .into_iter()
                .filter(|(_, h)| !h.conn.is_empty() || h.get("targetname").is_some_and(|n| !n.is_empty()))
                .map(|(id, h)| json!({"id": id, "class": h.class(), "name": h.get("targetname").unwrap_or(""), "outputs": rows(&h.conn).iter().map(row_json).collect::<Vec<_>>()}))
                .collect::<Vec<_>>()))
        }
        IoReq::Set { id, kv } => {
            let mut h = head(world, id)?;
            for (k, v) in kv {
                if k.eq_ignore_ascii_case("id") || k.eq_ignore_ascii_case("classname") && v.is_null() {
                    return Err(format!("«{k}» не меняется так"));
                }
                match v {
                    Value::Null => h.remove(&k),
                    Value::String(s) => h.set(&k, s),
                    other => h.set(&k, other.to_string()),
                }
            }
            apply_heads(world, "Свойства", vec![(id, h)], None)?;
            Ok(head_json(id, &head(world, id)?, &world.resource::<Editor>().doc))
        }
        IoReq::Add { id, event, target, input, param, delay, times } => {
            let mut h = head(world, id)?;
            let nl = world.resource::<Editor>().doc.line_break();
            let mut all = rows(&h.conn);
            let mut o = Output::new(&event, &target, &input);
            o.param = param;
            if let Some(d) = delay {
                o.delay = crate::doc::fmt_num(d.max(0.0));
            }
            if let Some(t) = times {
                o.times = t.to_string();
            }
            if [&o.event, &o.target, &o.input, &o.param].iter().any(|s| s.contains([',', '\u{1b}', '"', '\n'])) {
                return Err("запятые и кавычки в связи не допускаются".into());
            }
            all.push(o);
            h.conn = block(&all, nl);
            apply_heads(world, "Связь", vec![(id, h)], None)?;
            Ok(head_json(id, &head(world, id)?, &world.resource::<Editor>().doc))
        }
        IoReq::Remove { id, index } => {
            let mut h = head(world, id)?;
            let nl = world.resource::<Editor>().doc.line_break();
            let mut all = rows(&h.conn);
            if index >= all.len() {
                return Err(format!("нет связи {index}"));
            }
            all.remove(index);
            h.conn = block(&all, nl);
            apply_heads(world, "Связь убрана", vec![(id, h)], None)?;
            Ok(head_json(id, &head(world, id)?, &world.resource::<Editor>().doc))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rows_read_back_as_written() {
        let conn = "\tconnections\n\t{\n\t\t\"OnPressed\" \"door1,Open,,0,-1\"\n\t\t\"OnPressed\" \"x,AddOutput,OnUser1 y:Kill::0:1,2.5,1\"\n\t\t\"OnTrigger\" \"lamp\u{1b}TurnOn\u{1b}\u{1b}0\u{1b}-1\"\n\t}\n";
        let r = rows(conn);
        assert_eq!(r.len(), 3);
        assert_eq!((r[0].target.as_str(), r[0].input.as_str(), r[0].delay.as_str(), r[0].times.as_str()), ("door1", "Open", "0", "-1"));
        assert_eq!(r[1].param, "OnUser1 y:Kill::0:1");
        assert_eq!(r[1].delay_s(), 2.5);
        assert_eq!(r[2].sep, '\u{1b}');
        assert_eq!(block(&r, "\n"), conn);
        assert_eq!(block_keep(conn, &r, "\r\n"), conn);
        assert_eq!(block(&[], "\n"), "");
    }

    #[test]
    fn target_names() {
        assert!(names("Door_A", "door_a"));
        assert!(names("door*", "door_a"));
        assert!(!names("door", "door_a"));
        assert!(!names("door", ""));
    }
}
