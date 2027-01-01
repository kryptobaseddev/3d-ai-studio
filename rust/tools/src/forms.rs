//! Reading what a person or an agent filled in. Twin of `Param.read` and `numbers` in `tools/core.py` and `shapes.py`,
//! and of `read` in `tools/onto.py`. A setting is described by the same words as in Python: name, type, label, min, max.

use crate::{Said, short};
use serde_json::{Map, Value, json};

type Words = Map<String, Value>;

const FONTS: [&str; 25] = [
    "bold",
    "rounded",
    "script",
    "serif",
    "chunky",
    "plain",
    "typewriter",
    "bubble",
    "chewy",
    "comic",
    "retro",
    "groovy",
    "poster",
    "elegant",
    "fancy",
    "roman",
    "brush",
    "marker",
    "space",
    "pixel",
    "army",
    "stencil",
    "western",
    "spooky",
    "gothic",
];
const SIDES: [&str; 6] = ["front", "back", "left", "right", "top", "bottom"];
const STYLES: [&str; 3] = ["raised", "cut", "level"];
const LOOKS: [&str; 3] = ["dark", "shape", "relief"];
const MOST_ITEMS: usize = 24;

/// The files each kind of upload takes.
pub fn endings(kind: &str) -> Option<&'static [&'static str]> {
    Some(match kind {
        "image" => &[".png", ".jpg", ".jpeg", ".webp", ".bmp"],
        "svg" => &[".svg"],
        "logo" => &[".svg", ".png", ".jpg", ".jpeg", ".webp"],
        "audio" => &[".wav"],
        "model" => &[".stl", ".3mf", ".obj", ".ply", ".glb"],
        _ => return None,
    })
}

/// A value as Python writes it, which is how people see it in a message.
fn shown(v: &Value, quoted: bool) -> String {
    match v {
        Value::Null => "None".into(),
        Value::Bool(b) => if *b { "True" } else { "False" }.into(),
        Value::Number(n) => n.to_string(),
        Value::String(s) if !quoted => s.clone(),
        Value::String(s) => {
            let q = if s.contains('\'') && !s.contains('"') {
                '"'
            } else {
                '\''
            };
            let mut out = String::from(q);
            for c in s.chars() {
                match c {
                    '\\' => out.push_str("\\\\"),
                    '\n' => out.push_str("\\n"),
                    '\t' => out.push_str("\\t"),
                    '\r' => out.push_str("\\r"),
                    c if c == q => out.extend(['\\', c]),
                    c => out.push(c),
                }
            }
            out.push(q);
            out
        }
        Value::Array(a) => format!("[{}]", a.iter().map(|v| shown(v, true)).collect::<Vec<_>>().join(", ")),
        Value::Object(d) => {
            let one = |(k, v): (&String, &Value)| format!("{}: {}", shown(&json!(k), true), shown(v, true));
            format!("{{{}}}", d.iter().map(one).collect::<Vec<_>>().join(", "))
        }
    }
}

/// Neither missing, empty, zero nor no.
fn some(v: Option<&Value>) -> bool {
    match v {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64() != Some(0.0),
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Array(a)) => !a.is_empty(),
        Some(Value::Object(d)) => !d.is_empty(),
    }
}

fn number(v: &Value) -> Option<f64> {
    match v {
        Value::Bool(b) => Some(f64::from(u8::from(*b))),
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.trim().parse().ok(),
        _ => None,
    }
}

fn words<'a>(p: &'a Words, k: &str) -> &'a str {
    p.get(k).and_then(Value::as_str).unwrap_or_default()
}

/// One setting as it is used, or what is wrong with it.
pub fn read(p: &Words, v: &Value) -> Said<Value> {
    let (kind, label) = (words(p, "type"), words(p, "label"));
    let bad = |why: String| Err(format!("{label}: {why}"));
    let (lo, hi) = (
        p.get("min").and_then(Value::as_f64),
        p.get("max").and_then(Value::as_f64),
    );
    if v.is_null() || v.as_str() == Some("") {
        let default = p.get("default");
        if some(p.get("required")) && !(v.is_null() && some(p.get("filled")) && some(default)) {
            return bad("this is needed".into());
        }
        if v.is_null() || !matches!(kind, "text" | "list") {
            return Ok(default.cloned().unwrap_or_default());
        }
    }
    if let Some(ends) = endings(kind) {
        let path = shown(v, false);
        let path = match (path.strip_prefix("~/"), std::env::var("HOME")) {
            (Some(rest), Ok(home)) => format!("{home}/{rest}"),
            _ => path,
        };
        let low = path.to_lowercase();
        if !ends.iter().any(|e| low.ends_with(e)) {
            return bad(format!("use a {} file", ends.join(", ")));
        }
        if !std::path::Path::new(&path).is_file() {
            return bad("that file was not found".into());
        }
        return Ok(path.into());
    }
    match kind {
        "number" | "integer" => {
            let Some(x) = number(v) else {
                return bad(format!("{} is not a number", shown(v, true)));
            };
            if !x.is_finite() || v.is_boolean() {
                return bad("give a number".into());
            }
            if lo.is_some_and(|lo| x < lo) || hi.is_some_and(|hi| x > hi) {
                let unit = words(p, "unit");
                let gap = if unit.is_empty() { "" } else { " " };
                let [lo, hi] = [lo, hi].map(|v| v.map(short).unwrap_or_default());
                return bad(format!("must be from {lo} to {hi}{gap}{unit}"));
            }
            Ok(if kind == "integer" {
                json!(x.round_ties_even() as i64)
            } else {
                json!(x)
            })
        }
        "bool" => match v.as_str().map(str::to_lowercase).as_deref() {
            None => Ok(some(Some(v)).into()),
            Some("true" | "yes" | "on" | "1") => Ok(true.into()),
            Some("false" | "no" | "off" | "0") => Ok(false.into()),
            Some(_) => bad("say yes or no".into()),
        },
        "choice" => {
            let v = shown(v, false);
            let all: Vec<&str> = p
                .get("choices")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|c| c["value"].as_str())
                .collect();
            if all.contains(&v.as_str()) {
                Ok(v.into())
            } else {
                bad(format!("pick one of {}", all.join(", ")))
            }
        }
        "color" => {
            let v = shown(v, false);
            let known = v
                .strip_prefix('#')
                .is_some_and(|h| h.len() == 6 && h.chars().all(|c| c.is_ascii_hexdigit()));
            if known {
                Ok(v.to_lowercase().into())
            } else {
                bad("use a color like #3a86ff".into())
            }
        }
        "list" => numbers(v, label, lo, hi).map(Value::from),
        "items" => items(v, label),
        _ => {
            let v = shown(v, false);
            let most = hi.filter(|h| *h != 0.0).unwrap_or(200.0) as usize;
            if v.chars().count() > most {
                bad(format!("use at most {most} characters"))
            } else {
                Ok(v.into())
            }
        }
    }
}

fn numbers(v: &Value, label: &str, lo: Option<f64>, hi: Option<f64>) -> Said<Vec<f64>> {
    let text = match v {
        Value::Array(a) => a.iter().map(|v| shown(v, false)).collect::<Vec<_>>().join(","),
        v if some(Some(v)) => shown(v, false),
        _ => String::new(),
    };
    let all: Option<Vec<f64>> = text
        .split(|c: char| c == ',' || c == ';' || c.is_whitespace())
        .filter(|x| !x.is_empty())
        .map(|x| x.parse().ok())
        .collect();
    let all = all.ok_or_else(|| format!("{label}: write numbers with commas between them, like 20, 30, 40"))?;
    if all.len() > 60 {
        return Err(format!("{label}: use at most 60 numbers"));
    }
    if all
        .iter()
        .any(|x| !x.is_finite() || lo.is_some_and(|lo| *x < lo) || hi.is_some_and(|hi| *x > hi))
    {
        let [lo, hi] = [lo, hi].map(|v| v.map(short).unwrap_or_default());
        return Err(format!("{label}: each number must be from {lo} to {hi}"));
    }
    Ok(all)
}

/// Every setting of a design, in the order of its form. `name` is what the design is called in a message.
pub fn read_all(name: &str, params: &[Words], given: &Words) -> Said<Words> {
    let mut extra: Vec<&str> = given
        .keys()
        .map(String::as_str)
        .filter(|k| params.iter().all(|p| words(p, "name") != *k))
        .collect();
    if !extra.is_empty() {
        extra.sort_unstable();
        let has: Vec<&str> = params.iter().map(|p| words(p, "name")).collect();
        return Err(format!(
            "{name} has no setting called {}. It has: {}",
            extra.join(", "),
            has.join(", ")
        ));
    }
    let one = |p: &Words| {
        let k = words(p, "name");
        Ok((k.to_string(), read(p, given.get(k).unwrap_or(&Value::Null))?))
    };
    params.iter().map(one).collect()
}

/// The words and pictures to put on a model.
fn items(v: &Value, label: &str) -> Said<Value> {
    if !some(Some(v)) {
        return Ok(json!([]));
    }
    let all = v.as_array().filter(|a| a.len() <= MOST_ITEMS);
    let all = all.ok_or_else(|| format!("{label}: give a list of at most {MOST_ITEMS}"))?;
    all.iter()
        .zip(1..)
        .map(|(x, i)| item(x, &format!("Item {i}")))
        .collect::<Said<Vec<_>>>()
        .map(Value::from)
}

/// One of them. `name` is what it is called in a message.
pub fn item(x: &Value, name: &str) -> Said<Value> {
    let x = x.as_object().ok_or_else(|| format!("{name}: this is not an item"))?;
    let at = |k: &str| x.get(k).unwrap_or(&Value::Null);
    let picture = some(x.get("picture"));
    let mut known = vec![
        "side", "across", "up", "at", "out", "size", "depth", "turn", "style", "color",
    ];
    known.extend(if picture {
        &["picture", "look", "invert"][..]
    } else {
        &["text", "font"]
    });
    known.sort_unstable();
    let empty = |v: &Value| v.is_null() || v == "" || number(v) == Some(0.0) && !v.is_string();
    let mut extra: Vec<&str> = x
        .iter()
        .filter(|(k, v)| !known.contains(&k.as_str()) && !empty(v))
        .map(|(k, _)| k.as_str())
        .collect();
    if !extra.is_empty() {
        extra.sort_unstable();
        return Err(format!(
            "{name} can't have {}. It takes {}",
            extra.join(", "),
            known.join(", ")
        ));
    }
    let ask = |k: &str, more: Value| {
        let mut p = json!({"name": k, "label": format!("{name}, {k}")});
        if let (Some(p), Value::Object(more)) = (p.as_object_mut(), more) {
            p.extend(more);
            return read(p, at(k));
        }
        Ok(Value::Null)
    };
    let number = |k: &str, default: f64, lo: f64, hi: f64| {
        ask(k, json!({"type": "number", "default": default, "min": lo, "max": hi}))
    };
    let one_of = |k: &str, default: &str, all: &[&str]| {
        let all: Vec<Value> = all.iter().map(|v| json!({"value": v})).collect();
        ask(k, json!({"type": "choice", "default": default, "choices": all}))
    };
    let mut out = Words::new();
    out.insert(
        "size".into(),
        number("size", if picture { 30.0 } else { 10.0 }, 0.5, 1000.0)?,
    );
    out.insert("depth".into(), number("depth", 1.0, 0.1, 50.0)?);
    out.insert("turn".into(), number("turn", 0.0, -360.0, 360.0)?);
    out.insert("style".into(), one_of("style", "raised", &STYLES)?);
    out.insert(
        "color".into(),
        ask("color", json!({"type": "color", "default": "#023047"}))?,
    );
    if picture {
        let svg = shown(at("picture"), false).to_lowercase().ends_with(".svg");
        out.insert(
            "picture".into(),
            ask("picture", json!({"type": if svg { "svg" } else { "image" }}))?,
        );
        let look = one_of("look", "dark", &LOOKS)?;
        out.insert("look".into(), if svg { json!("shape") } else { look });
        out.insert("invert".into(), some(x.get("invert")).into());
        if out["look"] == "relief" && out["style"] == "level" {
            return Err(format!("{name}: a relief can be raised or cut in, not level"));
        }
    } else {
        let p = json!({"type": "text", "label": format!("{name}, text"), "default": "", "max": 200});
        let given = if some(x.get("text")) {
            at("text").clone()
        } else {
            json!("")
        };
        let text = read(p.as_object().unwrap_or(&Words::new()), &given)?;
        if text.as_str().unwrap_or_default().replace('|', "").trim().is_empty() {
            return Err(format!("{name}: type some words first"));
        }
        out.insert("text".into(), text);
        out.insert("font".into(), one_of("font", "bold", &FONTS)?);
    }
    if at("at").is_null() {
        out.insert("side".into(), one_of("side", "front", &SIDES)?);
        out.insert("across".into(), number("across", 0.0, -2000.0, 2000.0)?);
        out.insert("up".into(), number("up", 0.0, -2000.0, 2000.0)?);
    } else {
        let place = three(at("at"), &format!("{name}, at"))?;
        let way = three(at("out"), &format!("{name}, out"))?;
        if crate::space::len(way) < 1e-6 {
            return Err(format!("{name}, out: give a direction"));
        }
        out.insert("at".into(), json!(place));
        out.insert("out".into(), json!(way));
    }
    Ok(out.into())
}

fn three(v: &Value, label: &str) -> Said<[f64; 3]> {
    let all: Option<Vec<f64>> = v.as_array().and_then(|a| a.iter().map(number).collect());
    let all = all.filter(|a| a.iter().all(|q| q.is_finite() && q.abs() < 1e4));
    all.and_then(|a| a.try_into().ok())
        .ok_or_else(|| format!("{label}: give three numbers"))
}
