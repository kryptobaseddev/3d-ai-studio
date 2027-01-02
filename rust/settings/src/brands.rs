//! What each maker says about printing its filament, and what a spool in the printer is called.
//!
//! A filament is named in words, brand first: "SUNLU PETG", "ELEGOO PLA PRO", "Bambu PLA Palette". Bambu's own have an exact
//! profile in Bambu Studio, so those are used as they are.

use crate::profiles::{Tables, given, own};
use serde_json::{Value, json};
use studio3d_spools::{
    Ctx, Fail, Res, catalog,
    py::{Obj, at, int, or_text, text, truthy},
    store,
};

/// The maker's numbers for a filament. "…, spool 7" means what a person typed off that spool's box.
pub fn find(ctx: &Ctx, name: &str, material: &str) -> Res<Option<Obj>> {
    if let Some((name, n)) = name.rsplit_once(", spool ")
        && let Ok(n) = n.parse::<u64>()
    {
        return from_box(ctx, name, material, n);
    }
    let cat = catalog::open(ctx)?;
    Ok(cat.advice_for(name, material).and_then(Value::as_object).cloned())
}

/// What a person typed off the box wins over the table, part by part.
fn from_box(ctx: &Ctx, name: &str, material: &str, spool: u64) -> Res<Option<Obj>> {
    let base = find(ctx, name, material)?;
    let label = match store::get(ctx, &json!(spool)) {
        Ok(s) => s["label"].as_object().cloned().unwrap_or_default(),
        Err(Fail::Value(_)) => return Ok(base),
        Err(e) => return Err(e),
    };
    let mut steps: Vec<Value> = at(&label, "nozzle")
        .as_array()
        .into_iter()
        .flatten()
        .filter(|s| pair(&s["c"]).is_some() && (!truthy(&s["speed"]) || pair(&s["speed"]).is_some()))
        .map(|s| json!({"speed": s["speed"], "c": s["c"]}))
        .collect();
    if steps.len() > 1 && steps.iter().any(|s| !truthy(&s["speed"])) {
        let (lo, hi) = range(&steps);
        steps = vec![json!({"speed": null, "c": [lo, hi]})];
    }
    if base.is_none() && steps.is_empty() {
        return Ok(None);
    }
    let (brand, line) = name.split_once(' ').unwrap_or((name, ""));
    let mut out = base.unwrap_or_else(|| {
        let line = if line.is_empty() { material } else { line };
        let d = json!({"brand": brand, "line": line, "material": material.to_uppercase(), "bed_c": null, "dry": null});
        d.as_object().cloned().unwrap_or_default()
    });
    if !steps.is_empty() {
        let speeds = |s: &Value| pair(&s["speed"]).unwrap_or((0.0, 0.0));
        steps.sort_by(|a, b| speeds(a).partial_cmp(&speeds(b)).unwrap_or(std::cmp::Ordering::Equal));
        out.insert("nozzle".into(), json!(steps));
    }
    if pair(at(&label, "bed_c")).is_some() {
        out.insert("bed_c".into(), label["bed_c"].clone());
    }
    let dry = at(&label, "dry");
    if truthy(&dry["temp_c"]) {
        out.insert("dry".into(), json!({"temp_c": dry["temp_c"], "hours": dry["hours"]}));
    }
    out.insert("source".into(), json!("the label on the spool"));
    Ok(Some(out))
}

pub fn pair(v: &Value) -> Option<(f64, f64)> {
    match v.as_array()?.as_slice() {
        [a, b] => Some((a.as_f64()?, b.as_f64()?)).filter(|(a, b)| 0.0 < *a && a <= b && *b <= 1000.0),
        _ => None,
    }
}

/// The coolest and hottest of all steps, as they were written.
pub fn range(steps: &[Value]) -> (Value, Value) {
    let (mut lo, mut hi) = (steps[0]["c"][0].clone(), steps[0]["c"][1].clone());
    for s in steps {
        if s["c"][0].as_f64() < lo.as_f64() {
            lo = s["c"][0].clone();
        }
        if s["c"][1].as_f64() > hi.as_f64() {
            hi = s["c"][1].clone();
        }
    }
    (lo, hi)
}

/// Bambu's stock profile that behaves like this line does.
pub fn kin<'a>(t: &'a Tables, material: &str, line: &str) -> Option<&'a str> {
    let low = line.to_lowercase();
    let rows = t.print["kin"].as_array()?;
    let hit = rows
        .iter()
        .find(|r| low.contains(r[0].as_str().unwrap_or("?")) && r[1] == material)?;
    hit[2].as_str()
}

pub fn gritty(t: &Tables, line: &str) -> bool {
    let low = line.to_lowercase();
    t.print["gritty"]
        .as_array()
        .is_some_and(|w| w.iter().filter_map(Value::as_str).any(|w| low.contains(w)))
}

/// The temperature for a speed. Without speeds from the maker, the usual one, kept inside the maker's range.
pub fn nozzle_c(steps: &[Value], speed: f64, usual: f64) -> i64 {
    let ends = |s: &Value, k: &str| (s[k][0].as_f64().unwrap_or(0.0), s[k][1].as_f64().unwrap_or(0.0));
    if steps[0]["speed"].is_null() {
        let (lo, hi) = ends(&steps[0], "c");
        return usual.max(lo).min(hi).round_ties_even() as i64;
    }
    let s = steps
        .iter()
        .find(|s| speed <= ends(s, "speed").1)
        .unwrap_or(&steps[steps.len() - 1]);
    let ((a, b), (lo, hi)) = (ends(s, "speed"), ends(s, "c"));
    let share = if b > a {
        ((speed - a) / (b - a)).clamp(0.0, 1.0)
    } else {
        1.0
    };
    (lo + (hi - lo) * share).round_ties_even() as i64
}

/// The filament in a printer's slot, in words, from our own spool list first and then from what the printer read.
pub fn in_slot(ctx: &Ctx, tag: &str, also: Option<&str>, slot: &Obj, spool: Option<&Obj>) -> Res<Option<String>> {
    let own = ctx.bambu.as_ref().map(|b| own(b, tag, also)).transpose()?;
    let own = own.as_deref();
    let material = or_text(at(slot, "material"));
    let exact = |name: &str| own.and_then(|o| o.profile(name, &material));
    let by_id = |id: &Value| own.and_then(|o| o.by_id.get(id.as_str()?)?.as_str()).map(String::from);
    let Some(spool) = spool.filter(|s| !s.is_empty()) else {
        return Ok(by_id(at(slot, "filament_id")));
    };
    let line = or_text(at(spool, "line"));
    // Bambu's own profile is better than the range on its box
    if let Some(n) = exact(&format!("{} {line}", text(at(spool, "brand")))) {
        return Ok(n.split(" @").next().map(String::from));
    }
    if !truthy(at(spool, "brand")) {
        return Ok(None);
    }
    let brand = text(at(spool, "brand"));
    let kind = if line.is_empty() { &material } else { &line };
    if truthy(&at(spool, "label")["nozzle"]) {
        return Ok(Some(format!("{brand} {kind}, spool {}", text(at(spool, "id")))));
    }
    if let Some(n) = by_id(at(spool, "bambu_id")) {
        return Ok(Some(n));
    }
    let named = if line.is_empty() {
        String::new()
    } else {
        format!("{brand} {line}")
    };
    for name in [named, line.clone(), format!("{brand} {material}")] {
        if !name.is_empty() && (find(ctx, &name, &material)?.is_some() || exact(&name).is_some()) {
            return Ok(Some(name.trim().into()));
        }
    }
    Ok(Some(format!("{brand} {kind}").trim().into()))
}

/// Add `filament` to each slot we can name. Spools a person has not confirmed don't count.
pub fn on_printer(ctx: &Ctx, t: &Tables, name: &Value, model: &Value, slots: &Value) -> Res {
    let p = &t.print["printers"][or_text(model)];
    let tag = p["tag"].as_str().ok_or_else(|| Fail::Missing(text(model)))?;
    let sure = store::in_slots(ctx, name)?;
    let mut out = vec![];
    for s in slots.as_array().into_iter().flatten().filter_map(Value::as_object) {
        let mut s = s.clone();
        let (unit, slot) = (at(&s, "unit"), at(&s, "slot"));
        let place = if int(unit) >= Some(254) {
            format!("ext:{unit}")
        } else {
            format!("{unit}:{slot}")
        };
        let filament = if truthy(at(&s, "loaded")) {
            let spool = sure.get(&place).map(|n| store::get(ctx, n)).transpose()?;
            in_slot(
                ctx,
                tag,
                p["alias"].as_str(),
                &s,
                spool.as_ref().and_then(Value::as_object),
            )?
        } else {
            None
        };
        s.insert("filament".into(), json!(filament));
        out.push(s);
    }
    Ok(json!(out))
}

pub fn dry(maker: Option<&Obj>, usual: &Value) -> Value {
    let theirs = maker
        .map(|m| at(m, "dry"))
        .and_then(given)
        .filter(|d| truthy(&d["hours"]));
    if truthy(usual) {
        theirs.unwrap_or(usual).clone()
    } else {
        Value::Null
    }
}
