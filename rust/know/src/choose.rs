//! Which filament for what: first the kinds that suit, then the spools of them, in the printer or in storage.

use crate::{list, read};
use serde_json::{Value, json};
use studio3d_spools::{Ctx, Fail, Res, no, py::or_text, store};

/// What this app can get ready to print (easy/settings.py, MATERIALS).
const HERE: [&str; 6] = ["PLA", "PLA-CF", "PETG", "PETG-CF", "ABS", "ASA"];

/// `material` is what they have in mind now, `need_g` how much the print takes. `model` is the kind of printer: the A1 is open, and
/// some filaments need a closed one.
pub fn choose(ctx: &Ctx, want: &Value, printer: &Value, need_g: &Value, material: &Value, model: &Value) -> Res {
    let know = read(ctx, "materials.json")?;
    let Some(purpose) = list(&know["uses"]).find(|u| u["id"] == *want) else {
        let all: Vec<&str> = list(&know["uses"]).filter_map(|u| u["id"].as_str()).collect();
        return no(format!("choose one of {}", all.join(", ")));
    };
    let open = or_text(model).eq_ignore_ascii_case("a1");
    let an_open_printer = json!("an open printer");
    let score = |m: &Value, t: &str| m["traits"][t].as_i64().unwrap_or(0);
    let mut kinds: Vec<Value> = list(&know["materials"])
        .map(|m| {
            let short = |t: &String, least: &Value| score(m, t) < least.as_i64().unwrap_or(0);
            let needs = purpose["needs"].as_object().into_iter().flatten();
            let mut lacks: Vec<&Value> = needs.filter(|(t, least)| short(t, least)).map(|(t, _)| &know["traits"][t]).collect();
            if open && m["closed"] == true {
                lacks.push(&an_open_printer);
            }
            let likes = purpose["likes"].as_object().into_iter().flatten();
            let points: i64 = likes.map(|(t, weight)| score(m, t) * weight.as_i64().unwrap_or(0)).sum();
            let here = m["id"].as_str().is_some_and(|id| HERE.contains(&id));
            json!({"material": m["id"], "suits": lacks.is_empty(), "lacks": lacks, "points": points, "prints_here": here,
                "good_for": m["good_for"], "watch_out": m["watch_out"]})
        })
        .collect();
    kinds.sort_by_key(|k| {
        (
            k["suits"] != true,
            k["prints_here"] != true,
            -k["points"].as_i64().unwrap_or(0),
        )
    });

    let need = need_g.as_f64().unwrap_or(0.0);
    // a filament list that can't be read must not take the advice away with it
    let own = match store::overview(ctx, &Value::Null, &Value::Null, false) {
        Ok(v) => v,
        Err(Fail::Broken(_) | Fail::NoFile(_)) => json!({}),
        Err(e) => return Err(e),
    };
    let name = or_text(printer);
    let place = |material: &Value| kinds.iter().position(|k| k["material"] == *material);
    let mut spools: Vec<(usize, u8, Value)> = vec![];
    for s in list(&own["spools"]) {
        let Some(rank) =
            place(&s["material"]).filter(|i| kinds[*i]["suits"] == true && kinds[*i]["prints_here"] == true)
        else {
            continue;
        };
        let left = s["left_g"].as_f64().unwrap_or(0.0);
        if left <= 0.0 || left < need {
            continue;
        }
        let within = &s["in_printer"];
        let loaded = within["sure"].as_i64() == Some(1) || within["sure"] == true;
        let mine = loaded && (name.is_empty() || within["printer"] == name.as_str());
        let place = match (loaded, s["location"].as_str().filter(|l| !l.is_empty())) {
            (true, _) => {
                let there = list(&own["printers"]).find(|p| p["name"] == within["printer"]);
                let slot = there.and_then(|p| list(&p["slots"]).find(|x| x["slot"] == within["slot"]));
                json!({"printer": within["printer"], "slot": within["slot"], "label": slot.map(|x| &x["label"])})
            }
            (false, Some(l)) => json!({"location": l}),
            (false, None) => json!({}),
        };
        let mut said = json!({"spool": s["id"], "material": s["material"], "brand": s["brand"], "line": s["line"], "name": s["name"],
            "color": s["color"], "left_g": s["left_g"], "loaded": mine});
        if let (Some(said), Value::Object(place)) = (said.as_object_mut(), place) {
            said.extend(place);
        }
        spools.push((rank, u8::from(!mine), said));
    }
    // slots whose filament is known but not which spool it is
    for p in list(&own["printers"]).filter(|p| name.is_empty() || p["name"] == name.as_str()) {
        for s in list(&p["slots"]).filter(|s| s["present"] == true && s["spool"].is_null()) {
            if let Some(rank) =
                place(&s["material"]).filter(|i| kinds[*i]["suits"] == true && kinds[*i]["prints_here"] == true)
            {
                spools.push((rank, 0, json!({"spool": null, "material": s["material"], "color": s["color"], "loaded": true, "printer": p["name"], "slot": s["slot"], "label": s["label"]})));
            }
        }
    }
    spools.sort_by_key(|s| (s.0, s.1));
    let now = place(material);
    let fine = now.is_some_and(|i| kinds[i]["suits"] == true);
    Ok(json!({
        "use": purpose["id"], "label": purpose["label"], "goal": purpose["goal"],
        "now": now.map(|i| kinds[i].clone()), "fine": material.is_null() || fine,
        "best": kinds.iter().filter(|k| k["suits"] == true).collect::<Vec<_>>(),
        "not": kinds.iter().filter(|k| k["suits"] != true).collect::<Vec<_>>(),
        "spools": spools.into_iter().map(|s| s.2).collect::<Vec<_>>(),
    }))
}
