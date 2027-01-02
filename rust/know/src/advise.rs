//! Which rules fit this model, printer, filament and goal. What a person chose always wins.

use crate::{facts, has, list, read};
use serde_json::{Map, Value, json};
use studio3d_spools::{
    Ctx, Res,
    py::{Obj, at, or_text, truthy},
};

/// The most ideas to show at once. More is a list nobody reads.
const IDEAS: usize = 3;

/// `file` is the part as it lies. `chosen` are the settings a person or design set, `skip` the rules a person turned off ("*" is all),
/// `own` are the rules a person or their agent wrote down, which come before what ships.
/// `measured` are the settings a test print found.
/// `dropped` settings chosen that are the usual value: a plan doesn't keep those, so the rules about them are turned off for good.
pub fn advise(ctx: &Ctx, a: &Obj) -> Res {
    let mut known = facts::of_file(at(a, "file"))?;
    let more = json!({"printer": or_text(at(a, "printer")).to_uppercase(), "material": or_text(at(a, "material")).to_uppercase(),
        "goal": at(a, "goal"), "brand": or_text(at(a, "brand")).to_lowercase(), "supports": truthy(at(a, "supports")), "braced": truthy(at(a, "braced"))});
    if let (Some(k), Value::Object(m)) = (known.as_object_mut(), more) {
        k.extend(m);
    }
    let mut rules: Vec<Value> = list(at(a, "own")).cloned().collect();
    let own = rules.len();
    rules.extend(list(&read(ctx, "rules")?).cloned());
    let sources = read(ctx, "sources")?;
    let (chosen, dropped) = (at(a, "chosen"), at(a, "dropped"));
    let mut skip: Vec<Value> = list(at(a, "skip")).cloned().collect();
    for r in &rules {
        if !skip.contains(&r["id"]) && list(&r["leave"]).any(|k| list(dropped).any(|d| d == k)) {
            skip.push(r["id"].clone());
        }
    }
    let off = Value::from(skip.clone());
    let (mut used, mut ideas, mut turned_off, mut set) = (vec![], vec![], vec![], Map::new());
    for (i, r) in rules.iter().enumerate().filter(|(_, r)| fits(&r["when"], &known)) {
        // a test print knows better than a rule for everyone, but not better than what this person wrote down
        if i >= own && list(&r["leave"]).any(|k| list(at(a, "measured")).any(|m| m == k)) {
            continue;
        }
        if list(&r["leave"]).any(|k| list(chosen).any(|c| c == k) && !list(dropped).any(|d| d == k)) {
            continue;
        }
        // the first rule about a setting wins
        let taken = |set: &Map<String, Value>| {
            pairs(&r["set"]).any(|(kind, k, _)| set.get(kind).is_some_and(|s| !s[k].is_null()))
        };
        if taken(&set) {
            continue;
        }
        let mut said = json!({"id": r["id"], "name": r["name"], "say": r["say"], "why": r["why"], "sure": r["sure"], "set": r["set"],
            "sources": list(&r["sources"]).map(|s| named(&sources, s)).collect::<Vec<_>>()});
        if r["mine"] == true {
            said["mine"] = true.into();
        }
        let stopped = has(&off, "*") || has(&off, r["id"].as_str().unwrap_or_default());
        if r["apply"] != true {
            if !stopped && ideas.len() < IDEAS {
                ideas.push(said);
            }
        } else if stopped {
            turned_off.push(said);
        } else {
            for (kind, k, v) in pairs(&r["set"]) {
                set.entry(kind).or_insert_with(|| json!({}))[k] = v.clone();
            }
            said["on"] = true.into();
            used.push(said);
        }
    }
    Ok(json!({"used": used, "off": turned_off, "ideas": ideas, "set": set, "skip": skip, "facts": known}))
}

/// {"process": {"wall_loops": "6"}} as ("process", "wall_loops", "6")
fn pairs(set: &Value) -> impl Iterator<Item = (&str, &str, &Value)> {
    let kinds = set.as_object().into_iter().flatten();
    kinds.flat_map(|(kind, d)| {
        d.as_object()
            .into_iter()
            .flatten()
            .map(move |(k, v)| (kind.as_str(), k.as_str(), v))
    })
}

/// A source with its name and address.
pub fn named(sources: &Value, id: &Value) -> Value {
    sources
        .get(id.as_str().unwrap_or_default())
        .cloned()
        .unwrap_or_else(|| json!({"name": id, "url": null}))
}

/// Every condition must hold: a list means one of these, {"min", "max"} a range, {"has"} a word in it, anything else the same value. Unknown is no.
fn fits(when: &Value, known: &Value) -> bool {
    when.as_object().into_iter().flatten().all(|(k, want)| {
        let is = &known[k];
        match want {
            Value::Array(any) => any.contains(is),
            Value::Object(part) if part.contains_key("has") => is
                .as_str()
                .is_some_and(|s| s.contains(part["has"].as_str().unwrap_or("\n"))),
            Value::Object(range) => is.as_f64().is_some_and(|x| {
                let edge = |k: &str, none: f64| range.get(k).and_then(Value::as_f64).unwrap_or(none);
                x >= edge("min", f64::MIN) && x <= edge("max", f64::MAX)
            }),
            same => is == same,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_condition_must_hold() {
        let known = json!({"goal": "fast", "supports": true, "tall": 3.0, "brand": "sunlu silk pla"});
        for (when, yes) in [
            (json!({}), true),
            (json!({"goal": ["fast", "strong"], "tall": {"min": 2, "max": 3}}), true),
            (json!({"goal": ["fast"], "tall": {"min": 4}}), false),
            (json!({"supports": false}), false),
            (json!({"brand": {"has": "silk"}}), true),
            (json!({"goal": {"has": "silk"}}), false),
            (json!({"nobody": {"min": 0}}), false),
        ] {
            assert_eq!(fits(&when, &known), yes, "{when}");
        }
    }
}
