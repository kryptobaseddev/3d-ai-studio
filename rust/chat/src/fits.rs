//! Whether what an agent sent is what a tool takes. Only the parts of JSON Schema that our tools use.

use regex::Regex;
use serde_json::Value;
use studio3d_spools::{
    Res, no,
    py::{repr, text},
};

/// Says where it is wrong and why, in the words an agent knows.
pub fn fits(given: &Value, schema: &Value) -> Res<()> {
    match wrong(given, schema, &mut vec![]) {
        None => Ok(()),
        Some((at, why)) => {
            let at = if at.is_empty() {
                "top level".into()
            } else {
                at.join("/")
            };
            no(format!("bad input at {at}: {why}")
                .chars()
                .take(500)
                .collect::<String>())
        }
    }
}

type Wrong = Option<(Vec<String>, String)>;

fn is(v: &Value, kind: &str) -> bool {
    match kind {
        "object" => v.is_object(),
        "array" => v.is_array(),
        "string" => v.is_string(),
        "boolean" => v.is_boolean(),
        "number" => v.is_number(),
        "integer" => v.is_i64() || v.is_u64() || v.as_f64().is_some_and(|x| x.fract() == 0.0),
        _ => false,
    }
}

fn wrong(v: &Value, s: &Value, at: &mut Vec<String>) -> Wrong {
    let said = |why: String, at: &[String]| Some((at.to_vec(), why));
    let kinds: Vec<&str> = match &s["type"] {
        Value::String(k) => vec![k],
        Value::Array(all) => all.iter().filter_map(Value::as_str).collect(),
        _ => vec![],
    };
    if !kinds.is_empty() && !kinds.iter().any(|k| is(v, k)) {
        let all: Vec<String> = kinds.iter().map(|k| format!("'{k}'")).collect();
        return said(format!("{} is not of type {}", repr(v), all.join(", ")), at);
    }
    if let Some(all) = s["enum"].as_array()
        && !all.contains(v)
    {
        return said(format!("{} is not one of {}", repr(v), repr(&s["enum"])), at);
    }
    if let (Some(x), true) = (v.as_f64(), v.is_number()) {
        if s["minimum"].as_f64().is_some_and(|m| x < m) {
            return said(
                format!("{} is less than the minimum of {}", text(v), text(&s["minimum"])),
                at,
            );
        }
        if s["maximum"].as_f64().is_some_and(|m| x > m) {
            return said(
                format!("{} is greater than the maximum of {}", text(v), text(&s["maximum"])),
                at,
            );
        }
    }
    if let (Some(w), Some(p)) = (v.as_str(), s["pattern"].as_str())
        && !Regex::new(p).is_ok_and(|r| r.is_match(w))
    {
        return said(format!("{} does not match {}", repr(v), repr(&s["pattern"])), at);
    }
    if let Some(all) = v.as_array() {
        if s["minItems"].as_u64().is_some_and(|m| (all.len() as u64) < m) {
            return said(format!("{} is too short", repr(v)), at);
        }
        if s["maxItems"].as_u64().is_some_and(|m| all.len() as u64 > m) {
            return said(format!("{} is too long", repr(v)), at);
        }
        for (i, x) in all.iter().enumerate().filter(|_| s["items"].is_object()) {
            at.push(i.to_string());
            if let Some(w) = wrong(x, &s["items"], at) {
                return Some(w);
            }
            at.pop();
        }
    }
    if let Some(d) = v.as_object() {
        let known = s["properties"].as_object();
        for (k, x) in d {
            if let Some(s) = known.and_then(|p| p.get(k)) {
                at.push(k.clone());
                if let Some(w) = wrong(x, s, at) {
                    return Some(w);
                }
                at.pop();
            }
        }
        if s["additionalProperties"] == false {
            let mut new: Vec<&String> = d.keys().filter(|k| known.is_none_or(|p| !p.contains_key(*k))).collect();
            new.sort_unstable();
            if !new.is_empty() {
                let names: Vec<String> = new.iter().map(|k| repr(&k.as_str().into())).collect();
                let were = if new.len() == 1 { "was" } else { "were" };
                return said(
                    format!(
                        "Additional properties are not allowed ({} {were} unexpected)",
                        names.join(", ")
                    ),
                    at,
                );
            }
        }
        for k in s["required"].as_array().into_iter().flatten() {
            if k.as_str().is_some_and(|k| !d.contains_key(k)) {
                return said(format!("{} is a required property", repr(k)), at);
            }
        }
    }
    None
}
