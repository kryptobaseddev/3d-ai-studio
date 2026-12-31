//! What is known, to read: filaments with their makers' numbers, what sticks to what, and settings.

use crate::{advise::named, list, read};
use serde_json::{Value, json};
use std::fs;
use studio3d_spools::{Ctx, Res, no, py::or_text};

/// The makers' numbers. They live in one place, where the settings also read them.
fn lines(ctx: &Ctx) -> Value {
    let said = fs::read(ctx.data.join("data").join("filament_lines.json")).unwrap_or_default();
    serde_json::from_slice(&said).unwrap_or_default()
}

/// The coolest and hottest any speed asks for.
fn span(line: &Value) -> Value {
    let ends = |i: usize| list(&line["nozzle"]).filter_map(move |s| s["c"][i].as_f64());
    json!([ends(0).reduce(f64::min), ends(1).reduce(f64::max)])
}

pub fn guide(ctx: &Ctx) -> Res {
    let (mut materials, sources, all) = (read(ctx, "materials.json")?, read(ctx, "sources.json")?, lines(ctx));
    let sourced = |x: &mut Value| x["sources"] = list(&x["sources"]).map(|s| named(&sources, s)).collect();
    for m in materials["materials"].as_array_mut().into_iter().flatten() {
        sourced(m);
        let mine = list(&all).filter(|l| l["material"] == m["id"]);
        m["makers"] = mine
            .map(|l| json!({"brand": l["brand"], "line": l["line"], "nozzle_c": span(l), "bed_c": l["bed_c"], "dry": l["dry"], "source": l["source"]}))
            .collect();
    }
    let every = |name: &str| -> Res {
        let mut v = read(ctx, name)?;
        v.as_array_mut().into_iter().flatten().for_each(sourced);
        Ok(v)
    };
    materials["pairs"] = every("pairs.json")?;
    materials["settings"] = every("guide.json")?;
    Ok(materials)
}

/// Carbon fiber in it doesn't change what it sticks to.
pub fn family(m: &str) -> String {
    let m = m.trim().to_uppercase();
    m.split(['-', ' ', '+']).next().unwrap_or_default().to_string()
}

pub fn pair(ctx: &Ctx, a: &Value, b: &Value) -> Res {
    let (a, b) = (family(&or_text(a)), family(&or_text(b)));
    if a.is_empty() || b.is_empty() {
        return no("name two filaments");
    }
    if a == b {
        return Ok(
            json!({"a": a, "b": b, "stick": "well", "say": "The same plastic, so they stick as one part.", "support": false, "sources": []}),
        );
    }
    let (all, sources) = (read(ctx, "pairs.json")?, read(ctx, "sources.json")?);
    let hit = list(&all).find(|p| (p["a"] == a && p["b"] == b) || (p["a"] == b && p["b"] == a));
    Ok(hit.cloned().map_or_else(
        || json!({"a": a, "b": b, "stick": null, "say": "We have no tests of these two together. Print them apart.", "support": false, "sources": []}),
        |mut p| {
            p["sources"] = list(&p["sources"]).map(|s| named(&sources, s)).collect();
            p
        },
    ))
}
